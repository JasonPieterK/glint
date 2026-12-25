//! AI providers: chat, realtime and live streaming.
mod check;
mod codex;
mod compat;
mod defaults;
mod error;
mod gemini;
mod install;
mod keys;
mod live;
mod local;
mod models;
mod registry;
mod responses;
mod secrets;
mod sse;
mod stream;
mod types;
mod url_check;
mod usage;
mod ws;

pub use check::test_connection;
pub use codex::{
    CodexModel, CodexProvider, CodexServer, ServiceTier, SignIn, check_auth_url, find_codex,
};
pub use compat::{CompatParams, OpenAiCompat};
pub use defaults::{Defaults, defaults, model_extra_body};
pub use error::{Error, Result};
pub use gemini::{Gemini, GeminiParams};
pub use install::{install_codex, installed_codex};
pub use keys::{Warning, check_key};
pub use live::{
    LiveConfig, LiveEvent, LiveInput, LiveSession, connect_gemini_live, connect_openai_realtime,
    connect_router_live,
};
pub use local::{LocalConfig, LocalProvider, LocalServer, wait_healthy};
pub use models::{ModelInfo, ResolvedModel, pick_model};
pub use registry::{LazyProvider, ProviderConfig, ProviderRegistry};
pub use responses::{OpenAiResponses, ResponsesParams};
pub use secrets::{SERVICE, delete_key, env_key_name, resolve_key, save_key};
pub use types::{ChatEvent, ChatRequest, Message, Provider, ProviderId, Role, Tool, ToolCall};
pub use url_check::{is_local_url, normalize_base_url};
pub use usage::{Metered, TurnStats, estimate_tokens, jpeg_size, wire_body};
