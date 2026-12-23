//! Live model catalogs, so a default that no longer exists is replaced at runtime.
use std::cmp::Reverse;
use std::time::Duration;

use serde_json::Value;

use crate::codex::CodexServer;
use crate::compat::{models_url, with_auth};
use crate::defaults::{LOCAL_MODEL, defaults};
use crate::error::{Error, Result, status_error};
use crate::registry::ProviderConfig;
use crate::types::ProviderId;
use crate::url_check::normalize_base_url;

/// One model a provider offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: String,
    /// Accepts audio input.
    pub audio: bool,
    /// Accepts images. Providers that do not say are treated as yes.
    pub vision: bool,
}

/// The model to use. `substituted` is true when `requested` was not in the catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedModel {
    pub model: String,
    pub requested: String,
    pub substituted: bool,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 256 && !id.chars().any(char::is_control)
}

fn has(v: Option<&Value>, name: &str) -> bool {
    v.and_then(Value::as_array)
        .is_some_and(|a| a.iter().any(|x| x == name))
}

fn info(id: &str, audio: bool, vision: bool) -> ModelInfo {
    ModelInfo {
        id: id.into(),
        audio,
        vision,
    }
}

/// Read an OpenAI-style `{data: [...]}` catalog or a Gemini `{models: [...]}` one. Filters follow the original app.
pub(crate) fn parse_catalog(id: ProviderId, v: &Value) -> Vec<ModelInfo> {
    let mut out: Vec<ModelInfo> = vec![];
    if id == ProviderId::Gemini {
        for m in v
            .get("models")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let name = m
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim_start_matches("models/");
            if has(m.get("supportedGenerationMethods"), "generateContent") && valid_id(name) {
                out.push(info(name, false, true));
            }
        }
    }
    for m in v
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(mid) = m.get("id").and_then(Value::as_str).filter(|i| valid_id(i)) else {
            continue;
        };
        let arch_in = m.pointer("/architecture/input_modalities");
        let arch_out = m.pointer("/architecture/output_modalities");
        let found = match id {
            ProviderId::Openrouter | ProviderId::Trustedrouter => {
                let ok = has(m.get("supported_parameters"), "tools")
                    && has(arch_in, "image")
                    && !mid.ends_with(":batch")
                    && (id == ProviderId::Openrouter || has(arch_out, "text"));
                ok.then(|| info(mid, has(arch_in, "audio"), has(arch_in, "image")))
            }
            ProviderId::Vercel => {
                let tools = match m.get("supported_parameters") {
                    Some(p) => has(Some(p), "tools"),
                    None => has(m.get("tags"), "tool-use"),
                };
                let ok = m.get("type").and_then(Value::as_str) == Some("language")
                    && has(m.pointer("/modalities/input"), "image")
                    && has(m.pointer("/modalities/output"), "text")
                    && tools
                    && !mid.ends_with("batch");
                ok.then(|| {
                    info(
                        mid,
                        has(m.pointer("/modalities/input"), "audio"),
                        has(m.pointer("/modalities/input"), "image"),
                    )
                })
            }
            ProviderId::Deepseek => {
                has(m.get("input_modalities"), "image").then(|| info(mid, false, true))
            }
            ProviderId::Custom => {
                let low = mid.to_lowercase();
                let unlikely = [
                    "embed",
                    "whisper",
                    "tts",
                    "rerank",
                    "moderation",
                    "dall-e",
                    "speech",
                    "guard",
                ];
                (!unlikely.iter().any(|o| low.contains(o))).then(|| info(mid, false, true))
            }
            ProviderId::Openai => {
                let other = [
                    "embedding",
                    "whisper",
                    "tts",
                    "dall-e",
                    "moderation",
                    "transcribe",
                    "realtime",
                    "image",
                ];
                (!other.iter().any(|o| mid.contains(o))).then(|| info(mid, false, true))
            }
            _ => Some(info(mid, false, true)),
        };
        out.extend(found);
    }
    out.sort_by(|a, b| b.audio.cmp(&a.audio).then_with(|| a.id.cmp(&b.id)));
    out.dedup_by(|a, b| a.id == b.id);
    out
}

fn tokens(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(['-', '_', '/', ':', ' ', '.'])
        .filter(|t| !t.is_empty())
        .map(String::from)
        .collect()
}

/// Rank a catalog id against the wanted one: shared name parts, then shared prefix, then shorter.
fn score(want: &str, have: &str) -> (usize, usize, Reverse<usize>) {
    let (wt, ht) = (tokens(want), tokens(have));
    let shared = wt.iter().filter(|t| ht.contains(t)).count();
    let (w, h) = (want.to_lowercase(), have.to_lowercase());
    let prefix = w.chars().zip(h.chars()).take_while(|(a, b)| a == b).count();
    (shared, prefix, Reverse(have.len()))
}

/// Keep `requested` when the catalog has it, else take the closest id. `None` for an empty catalog.
pub fn pick_model(requested: &str, catalog: &[ModelInfo]) -> Option<ResolvedModel> {
    let keep = |substituted, model: &str| ResolvedModel {
        model: model.into(),
        requested: requested.into(),
        substituted,
    };
    if catalog.iter().any(|m| m.id == requested) {
        return Some(keep(false, requested));
    }
    let seeing: Vec<&ModelInfo> = catalog.iter().filter(|m| m.vision).collect();
    let pool: Vec<&ModelInfo> = if seeing.is_empty() {
        catalog.iter().collect()
    } else {
        seeing
    };
    let best = pool.into_iter().max_by_key(|m| {
        if requested.is_empty() {
            (0, 0, Reverse(0))
        } else {
            score(requested, &m.id)
        }
    })?;
    Some(keep(true, &best.id))
}

pub(crate) fn http() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(8))
        .build()?)
}

async fn get_json(
    http: &reqwest::Client,
    url: &str,
    headers: &[(String, String)],
    label: &str,
) -> Result<Value> {
    let mut rb = http.get(url);
    for (k, v) in headers {
        rb = rb.header(k, v);
    }
    let resp = rb.send().await?;
    if !resp.status().is_success() {
        return Err(status_error(label, resp.status().as_u16()));
    }
    resp.json()
        .await
        .map_err(|_| Error::Stream(format!("{label} sent an invalid model list.")))
}

/// List models with a key you already have. `local` gives the configured model, `chatgpt` asks Codex.
pub(crate) async fn list(cfg: &ProviderConfig, key: Option<String>) -> Result<Vec<ModelInfo>> {
    let id = cfg.id;
    let d = defaults(id);
    match id {
        ProviderId::Local => Ok(vec![info(
            cfg.model
                .as_deref()
                .filter(|m| !m.is_empty())
                .unwrap_or(LOCAL_MODEL),
            false,
            true,
        )]),
        ProviderId::Chatgpt => {
            let server = CodexServer::spawn(cfg.codex_path.as_deref()).await?;
            if !server.signed_in().await? {
                return Err(Error::Auth(
                    "Sign in with ChatGPT in Glint Settings.".into(),
                ));
            }
            Ok(server
                .models()
                .await?
                .into_iter()
                .map(|m| info(&m.id, m.audio, true))
                .collect())
        }
        ProviderId::Gemini => {
            let root = normalize_base_url(cfg.base_url.as_deref().unwrap_or(d.base_url))?;
            let key = key.filter(|k| !k.is_empty()).ok_or(Error::MissingKey(id))?;
            let headers = vec![("x-goog-api-key".to_string(), key)];
            let (http, mut out, mut token) = (http()?, vec![], None::<String>);
            for _ in 0..10 {
                let mut url = format!("{root}/models?pageSize=1000");
                if let Some(t) = &token {
                    url.push_str(&format!(
                        "&pageToken={}",
                        url::form_urlencoded::byte_serialize(t.as_bytes()).collect::<String>()
                    ));
                }
                let page = get_json(&http, &url, &headers, d.label).await?;
                out.extend(parse_catalog(id, &page));
                token = page
                    .get("nextPageToken")
                    .and_then(Value::as_str)
                    .filter(|t| !t.is_empty())
                    .map(String::from);
                if token.is_none() {
                    break;
                }
            }
            Ok(out)
        }
        _ => {
            let root = normalize_base_url(cfg.base_url.as_deref().unwrap_or(d.base_url))?;
            let key = key.filter(|k| !k.is_empty());
            if key.is_none()
                && matches!(
                    id,
                    ProviderId::Openai | ProviderId::Deepseek | ProviderId::Vercel
                )
            {
                return Err(Error::MissingKey(id));
            }
            let mut headers: Vec<(String, String)> = d
                .extra_headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            headers.extend(cfg.extra_headers.clone());
            let headers = with_auth(headers, key, cfg.auth_header.clone());
            let page = get_json(
                &http()?,
                &models_url(&root, cfg.api_version.as_deref()),
                &headers,
                d.label,
            )
            .await?;
            Ok(parse_catalog(id, &page))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ids(v: &[ModelInfo]) -> Vec<&str> {
        v.iter().map(|m| m.id.as_str()).collect()
    }

    #[test]
    fn parses_each_catalog_shape() {
        let router = json!({"data": [
            {"id": "a/vis", "architecture": {"input_modalities": ["text", "image"]}, "supported_parameters": ["tools"]},
            {"id": "a/notools", "architecture": {"input_modalities": ["image"]}, "supported_parameters": []},
            {"id": "a/vis:batch", "supported_parameters": ["tools"]}]});
        assert_eq!(
            ids(&parse_catalog(ProviderId::Openrouter, &router)),
            ["a/vis"]
        );
        let gem = json!({"models": [
            {"name": "models/gemini-x", "supportedGenerationMethods": ["generateContent"]},
            {"name": "models/embed", "supportedGenerationMethods": ["embedContent"]}]});
        assert_eq!(ids(&parse_catalog(ProviderId::Gemini, &gem)), ["gemini-x"]);
        let oa = json!({"data": [{"id": "gpt-x"}, {"id": "text-embedding-3"}, {"id": "gpt-realtime-2"}]});
        assert_eq!(ids(&parse_catalog(ProviderId::Openai, &oa)), ["gpt-x"]);
        let vc = json!({"data": [{"id": "o/m", "type": "language", "modalities": {"input": ["image"], "output": ["text"]}, "tags": ["tool-use"]}]});
        assert_eq!(ids(&parse_catalog(ProviderId::Vercel, &vc)), ["o/m"]);
    }

    #[test]
    fn keeps_known_and_substitutes_unknown() {
        let cat = vec![
            info("gpt-6.1-terra", false, true),
            info("gpt-6-luna", false, true),
            info("whisper-like", false, false),
        ];
        let kept = pick_model("gpt-6.1-terra", &cat).unwrap();
        assert!(!kept.substituted);
        let sub = pick_model("gpt-6.1-terrax", &cat).unwrap();
        assert_eq!(
            (sub.model.as_str(), sub.substituted),
            ("gpt-6.1-terra", true)
        );
        let sub = pick_model("openai/gpt-6.2-sol", &cat).unwrap();
        assert!(sub.substituted && sub.model.starts_with("gpt-6"));
        assert!(pick_model("x", &[]).is_none());
    }
}
