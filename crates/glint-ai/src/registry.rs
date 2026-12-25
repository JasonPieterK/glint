//! Build a provider from a config struct.
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::codex::CodexProvider;
use crate::compat::{CompatParams, OpenAiCompat, merge_objects};
use crate::defaults::{defaults, model_extra_body};
use crate::error::{Error, Result};
use crate::gemini::{Gemini, GeminiParams};
use crate::local::{LocalConfig, LocalProvider};
use crate::models::{ModelInfo, ResolvedModel, list, pick_model};
use crate::responses::{OpenAiResponses, ResponsesParams};
use crate::secrets::resolve_key;
use crate::types::{ChatEvent, ChatRequest, Provider, ProviderId};
use crate::usage::{Metered, TurnStats};
use futures_util::stream::BoxStream;

/// Settings for one provider. Anything left out uses `defaults()`. Keys are never stored here.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub id: ProviderId,
    pub model: Option<String>,
    pub base_url: Option<String>,
    /// Azure `api-version` query value.
    pub api_version: Option<String>,
    /// Header that carries the key instead of `Authorization: Bearer`. Azure uses `api-key`.
    pub auth_header: Option<String>,
    #[serde(default)]
    pub extra_headers: Vec<(String, String)>,
    /// JSON object merged into every request body.
    pub extra_body: Option<Value>,
    /// Paths for the local llama-server. Needed for `local`.
    pub local: Option<LocalConfig>,
    /// Path to `codex.exe`. Found automatically when left out.
    pub codex_path: Option<PathBuf>,
    /// ChatGPT service level: `priority` or `ultrafast`. Ignored when the model lacks it.
    /// OpenAI: `fast` costs 2 times the standard price.
    #[serde(default)]
    pub speed: Option<String>,
}

pub struct ProviderRegistry;

/// A provider that is built on its first request, so llama-server starts only when needed.
pub struct LazyProvider {
    cfg: ProviderConfig,
    built: tokio::sync::OnceCell<Box<dyn Provider>>,
}

impl LazyProvider {
    pub fn new(cfg: ProviderConfig) -> Self {
        Self {
            cfg,
            built: Default::default(),
        }
    }
}

#[async_trait::async_trait]
impl Provider for LazyProvider {
    fn id(&self) -> ProviderId {
        self.cfg.id
    }
    fn is_local(&self) -> bool {
        self.cfg.id == ProviderId::Local
            || self
                .cfg
                .base_url
                .as_deref()
                .is_some_and(crate::is_local_url)
    }
    async fn chat(&self, req: ChatRequest) -> Result<BoxStream<'static, ChatEvent>> {
        self.built
            .get_or_try_init(|| ProviderRegistry::build(&self.cfg))
            .await?
            .chat(req)
            .await
    }
    async fn warm(&self, req: ChatRequest) {
        let built = self
            .built
            .get_or_try_init(|| ProviderRegistry::build(&self.cfg));
        if let Ok(p) = built.await {
            p.warm(req).await;
        }
    }
    fn take_turns(&self) -> Vec<TurnStats> {
        self.built.get().map_or(vec![], |p| p.take_turns())
    }
}

impl ProviderRegistry {
    /// The nine provider ids.
    pub fn ids() -> [ProviderId; 9] {
        ProviderId::ALL
    }

    /// Build a provider. Looks up the key in the key store, then the env var.
    /// `local` starts the server and `chatgpt` starts Codex, so both wait for their process.
    pub async fn build(cfg: &ProviderConfig) -> Result<Box<dyn Provider>> {
        match cfg.id {
            ProviderId::Local => {
                let local = cfg.local.as_ref().ok_or_else(|| {
                    Error::Config("Local mode needs server and model paths.".into())
                })?;
                let p = LocalProvider::start(local, cfg.model.clone()).await?;
                Ok(Box::new(Metered::new(Box::new(p))))
            }
            ProviderId::Chatgpt => {
                let p = CodexProvider::start(cfg.codex_path.as_deref(), cfg.model.clone()).await?;
                let p = p.with_speed(cfg.speed.as_deref());
                Ok(Box::new(Metered::new(Box::new(p))))
            }
            id => {
                let key = resolve_key(id, cfg.base_url.as_deref())?;
                Self::build_http(cfg, key)
            }
        }
    }

    /// List the models the provider offers now. Uses the saved key.
    pub async fn list_models(cfg: &ProviderConfig) -> Result<Vec<ModelInfo>> {
        let key = match cfg.id {
            ProviderId::Local | ProviderId::Chatgpt => None,
            id => resolve_key(id, cfg.base_url.as_deref())?,
        };
        list(cfg, key).await
    }

    /// Like `list_models` with a key you already have.
    pub async fn list_models_with_key(
        cfg: &ProviderConfig,
        key: Option<String>,
    ) -> Result<Vec<ModelInfo>> {
        list(cfg, key).await
    }

    /// Keep the configured model if the provider lists it, else take the closest one.
    /// Show the user a note when `substituted` is true.
    pub async fn resolve_model(cfg: &ProviderConfig) -> Result<ResolvedModel> {
        Self::resolve_from(cfg, Self::list_models(cfg).await?)
    }

    /// `resolve_model` with a catalog you already have.
    pub fn resolve_from(cfg: &ProviderConfig, catalog: Vec<ModelInfo>) -> Result<ResolvedModel> {
        let wanted = cfg
            .model
            .clone()
            .unwrap_or_else(|| defaults(cfg.id).model.to_string());
        pick_model(&wanted, &catalog)
            .ok_or_else(|| Error::Config("The provider lists no usable models.".into()))
    }

    /// Build a cloud provider with a key you already have. No network, no key store.
    pub fn build_http(cfg: &ProviderConfig, key: Option<String>) -> Result<Box<dyn Provider>> {
        let d = defaults(cfg.id);
        let id = cfg.id;
        let base_url = cfg
            .base_url
            .clone()
            .unwrap_or_else(|| d.base_url.to_string());
        let model = cfg.model.clone().unwrap_or_else(|| d.model.to_string());
        if base_url.is_empty() {
            return Err(Error::Config("Enter a base URL.".into()));
        }
        if model.is_empty() {
            return Err(Error::Config("No model is set. Pick one.".into()));
        }
        if id == ProviderId::Custom && ollama_cloud(&base_url, &model) {
            return Err(Error::Config(
                "Ollama cloud models are disabled. Choose a local model.".into(),
            ));
        }
        let key = key.filter(|k| !k.is_empty());
        let default_body = d
            .extra_body
            .map_or(json!({}), |b| serde_json::from_str(b).unwrap_or_default());
        let tier = match cfg.speed.as_deref() {
            Some("fast") if id == ProviderId::Openai => json!({"service_tier": "fast"}),
            _ => json!({}),
        };
        let extra_body = merge_objects(
            merge_objects(
                merge_objects(default_body, model_extra_body(id, &model)),
                tier,
            ),
            cfg.extra_body.clone().unwrap_or_else(|| json!({})),
        );
        let provider: Box<dyn Provider> = match id {
            ProviderId::Chatgpt | ProviderId::Local => {
                return Err(Error::Config(
                    "Use ProviderRegistry::build for this provider.".into(),
                ));
            }
            ProviderId::Gemini => Box::new(Gemini::new(GeminiParams {
                base_url,
                model,
                key: key.ok_or(Error::MissingKey(id))?,
                extra_body,
            })?),
            ProviderId::Openai => {
                let mut extra_headers: Vec<(String, String)> = d
                    .extra_headers
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect();
                extra_headers.extend(cfg.extra_headers.clone());
                Box::new(OpenAiResponses::new(ResponsesParams {
                    base_url,
                    model,
                    key: Some(key.ok_or(Error::MissingKey(id))?),
                    extra_headers,
                    extra_body,
                })?)
            }
            _ => {
                // A custom server may need no key (Ollama). Every other service does.
                if key.is_none() && id != ProviderId::Custom {
                    return Err(Error::MissingKey(id));
                }
                let mut extra_headers: Vec<(String, String)> = d
                    .extra_headers
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect();
                extra_headers.extend(cfg.extra_headers.clone());
                Box::new(OpenAiCompat::new(CompatParams {
                    id,
                    label: d.label.into(),
                    base_url,
                    api_version: cfg.api_version.clone(),
                    model,
                    key,
                    auth_header: cfg.auth_header.clone(),
                    extra_headers,
                    extra_body,
                })?)
            }
        };
        Ok(Box::new(Metered::new(provider)))
    }
}

/// Local Ollama rule: no `cloud` tag on the Ollama loopback port.
// shortcut: name check on port 11434 only; ask /api/show for `remote_host` if renamed copies matter.
fn ollama_cloud(base_url: &str, model: &str) -> bool {
    url::Url::parse(base_url).is_ok_and(|u| {
        u.port() == Some(11434) && matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
    }) && model
        .split(['-', ':', '/', '.'])
        .any(|p| p.eq_ignore_ascii_case("cloud"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(id: &str) -> ProviderConfig {
        serde_json::from_value(json!({"id": id})).unwrap()
    }

    #[test]
    fn config_parses_with_only_an_id() {
        let c: ProviderConfig = serde_json::from_str(
            r#"{"id":"custom","base_url":"http://localhost:11434/v1","model":"qwen3-vl:2b-instruct","auth_header":"api-key"}"#,
        )
        .unwrap();
        assert_eq!(c.id, ProviderId::Custom);
        assert!(c.extra_headers.is_empty());
        assert!(c.local.is_none());
    }

    #[test]
    fn every_cloud_id_builds() {
        for id in [
            "openai",
            "gemini",
            "openrouter",
            "vercel",
            "deepseek",
            "trustedrouter",
        ] {
            let p = ProviderRegistry::build_http(&cfg(id), Some("test-key".into())).unwrap();
            assert_eq!(p.id().as_str(), id);
        }
        let custom = ProviderConfig {
            base_url: Some("http://localhost:11434/v1".into()),
            model: Some("m".into()),
            ..cfg("custom")
        };
        assert_eq!(
            ProviderRegistry::build_http(&custom, None).unwrap().id(),
            ProviderId::Custom
        );
    }

    #[test]
    fn missing_key_and_custom_errors() {
        assert!(matches!(
            ProviderRegistry::build_http(&cfg("openai"), None),
            Err(Error::MissingKey(_))
        ));
        assert!(ProviderRegistry::build_http(&cfg("custom"), None).is_err()); // no base url or model
        assert!(ProviderRegistry::build_http(&cfg("local"), None).is_err());
    }

    #[test]
    fn ollama_cloud_is_blocked_on_custom() {
        let with = |url: &str, model: &str| ProviderConfig {
            base_url: Some(url.into()),
            model: Some(model.into()),
            ..cfg("custom")
        };
        let ollama = "http://127.0.0.1:11434/v1";
        for m in ["gpt-oss:120b-cloud", "kimi:cloud"] {
            assert!(ProviderRegistry::build_http(&with(ollama, m), None).is_err());
        }
        let ok = [
            (ollama, "cloudy:7b"),
            ("https://gw.example.com/v1", "kimi:cloud"),
        ];
        for (u, m) in ok {
            assert!(ProviderRegistry::build_http(&with(u, m), None).is_ok());
        }
    }

    #[test]
    fn lists_nine_ids() {
        assert_eq!(ProviderRegistry::ids().len(), 9);
    }
}
