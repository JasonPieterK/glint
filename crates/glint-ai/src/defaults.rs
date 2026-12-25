//! Default endpoints and models. Every value can be overridden in `ProviderConfig`.
use crate::types::ProviderId;

/// Most screens one server-side conversation keeps. Each later turn pays for all of them again, so a new
/// conversation then starts from the short history.
pub const MAX_SCREENS: usize = 4;
/// Whole-request timeout for chat calls.
pub const REQUEST_TIMEOUT_SECS: u64 = 90;
/// Local model id shown for the llama-server provider.
pub const LOCAL_MODEL: &str = "qwen3-vl-2b";
pub const LOCAL_CTX_SIZE: u32 = 8192;
pub const LOCAL_READY_TIMEOUT_SECS: u64 = 120;
pub const REALTIME_URL: &str = "wss://api.openai.com/v1/realtime";
pub const REALTIME_MODEL: &str = "gpt-realtime-2.1";
pub const GEMINI_LIVE_URL: &str = "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";
pub const GEMINI_LIVE_MODEL: &str = "gemini-4-live";
pub const ROUTER_LIVE_URL: &str = "wss://openrouter.ai/api/alpha/realtime";
pub const ROUTER_LIVE_MODEL: &str = "google/gemini-3.8-live";

#[derive(Debug, Clone, Copy)]
pub struct Defaults {
    pub label: &'static str,
    pub base_url: &'static str,
    pub model: &'static str,
    /// Env var that supplies the key when no key store entry exists.
    pub key_env: Option<&'static str>,
    pub extra_headers: &'static [(&'static str, &'static str)],
    /// JSON object merged into every request body.
    pub extra_body: Option<&'static str>,
}

const BASE: Defaults = Defaults {
    label: "",
    base_url: "",
    model: "",
    key_env: None,
    extra_headers: &[],
    extra_body: None,
};

/// Defaults for one provider.
pub fn defaults(id: ProviderId) -> Defaults {
    match id {
        ProviderId::Openai => Defaults {
            label: "OpenAI",
            base_url: "https://api.openai.com/v1",
            model: "gpt-6.1-terra",
            key_env: Some("OPENAI_API_KEY"),
            extra_body: Some(r#"{"reasoning":{"effort":"low"},"prompt_cache_key":"glint"}"#),
            ..BASE
        },
        ProviderId::Gemini => Defaults {
            label: "Google",
            base_url: "https://generativelanguage.googleapis.com/v1beta",
            model: "gemini-4-neon",
            key_env: Some("GEMINI_API_KEY"),
            ..BASE
        },
        ProviderId::Openrouter => Defaults {
            label: "OpenRouter",
            base_url: "https://openrouter.ai/api/v1",
            model: "openai/gpt-6.1-terra",
            key_env: Some("OPENROUTER_API_KEY"),
            extra_headers: &[("X-Title", "Glint")],
            // Keeps requests on one upstream service, which holds the prompt cache.
            extra_body: Some(r#"{"session_id":"glint"}"#),
            ..BASE
        },
        ProviderId::Vercel => Defaults {
            label: "Vercel AI Gateway",
            base_url: "https://ai-gateway.vercel.sh/v1",
            model: "openai/gpt-6.1-terra",
            key_env: Some("AI_GATEWAY_API_KEY"),
            ..BASE
        },
        ProviderId::Deepseek => Defaults {
            label: "DeepSeek",
            base_url: "https://api.deepseek.com",
            model: "deepseek-flash",
            key_env: Some("DEEPSEEK_API_KEY"),
            // DeepSeek thinks unless told not to, and then each turn must send that reasoning back.
            extra_body: Some(r#"{"thinking":{"type":"disabled"}}"#),
            ..BASE
        },
        ProviderId::Trustedrouter => Defaults {
            label: "TrustedRouter",
            base_url: "https://api.trustedrouter.com/v1",
            model: "anthropic/claude-haiku-5.5",
            key_env: Some("TRUSTEDROUTER_API_KEY"),
            ..BASE
        },
        ProviderId::Custom => Defaults {
            label: "OpenAI-compatible API",
            key_env: Some("GLINT_CUSTOM_API_KEY"),
            ..BASE
        },
        ProviderId::Local => Defaults {
            label: "Local model",
            model: LOCAL_MODEL,
            ..BASE
        },
        ProviderId::Chatgpt => Defaults {
            label: "ChatGPT",
            ..BASE
        },
    }
}

/// Per-model request tweaks. Short answers beat long thinking for one click at a time.
pub fn model_extra_body(id: ProviderId, model: &str) -> serde_json::Value {
    let quick = matches!(model, "google/gemini-3.5-flash" | "google/gemini-4-neon")
        || model.starts_with("openai/gpt-6");
    // Gemini 3 and later take a thinking level. Earlier models reject it.
    let level = model.starts_with("gemini-3") || model.starts_with("gemini-4");
    match id {
        ProviderId::Openrouter if quick => serde_json::json!({"reasoning": {"effort": "low"}}),
        ProviderId::Gemini if level => {
            serde_json::json!({"generationConfig": {"thinkingConfig": {"thinkingLevel": "low"}}})
        }
        _ => serde_json::json!({}),
    }
}
