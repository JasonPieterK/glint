use futures_util::stream::BoxStream;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::Result;
use crate::usage::TurnStats;

/// The nine provider ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderId {
    Chatgpt,
    Openai,
    Gemini,
    Openrouter,
    Vercel,
    Deepseek,
    Trustedrouter,
    Custom,
    Local,
}

impl ProviderId {
    pub const ALL: [ProviderId; 9] = [
        Self::Chatgpt,
        Self::Openai,
        Self::Gemini,
        Self::Openrouter,
        Self::Vercel,
        Self::Deepseek,
        Self::Trustedrouter,
        Self::Custom,
        Self::Local,
    ];

    /// Lowercase id, also the key store user name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Chatgpt => "chatgpt",
            Self::Openai => "openai",
            Self::Gemini => "gemini",
            Self::Openrouter => "openrouter",
            Self::Vercel => "vercel",
            Self::Deepseek => "deepseek",
            Self::Trustedrouter => "trustedrouter",
            Self::Custom => "custom",
            Self::Local => "local",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

/// One chat message. `images` are JPEG bytes.
#[derive(Debug, Clone)]
pub struct Message {
    pub role: Role,
    pub text: String,
    pub images: Vec<Vec<u8>>,
    /// A spoken request as WAV bytes. Only ChatGPT models that hear audio use it.
    pub audio_wav: Option<Vec<u8>>,
    /// Tool calls the assistant made (role Assistant).
    pub tool_calls: Vec<ToolCall>,
    /// Id of the call this answers (role Tool).
    pub tool_call_id: Option<String>,
}

impl Message {
    fn new(role: Role, text: impl Into<String>) -> Self {
        Self {
            role,
            text: text.into(),
            images: vec![],
            audio_wav: None,
            tool_calls: vec![],
            tool_call_id: None,
        }
    }
    pub fn system(text: impl Into<String>) -> Self {
        Self::new(Role::System, text)
    }
    pub fn user(text: impl Into<String>) -> Self {
        Self::new(Role::User, text)
    }
    pub fn assistant(text: impl Into<String>) -> Self {
        Self::new(Role::Assistant, text)
    }
    /// Result of a tool call.
    pub fn tool(call_id: impl Into<String>, text: impl Into<String>) -> Self {
        let mut m = Self::new(Role::Tool, text);
        m.tool_call_id = Some(call_id.into());
        m
    }
    /// Attach a WAV clip.
    pub fn with_audio_wav(mut self, wav: Vec<u8>) -> Self {
        self.audio_wav = Some(wav);
        self
    }
    /// Attach a JPEG image.
    pub fn with_image(mut self, jpeg: Vec<u8>) -> Self {
        self.images.push(jpeg);
        self
    }
}

/// A function the model may call. `parameters` is a JSON schema.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
    /// Provider data to send back with the call (for example a Gemini thought signature).
    pub extra: Option<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ChatEvent {
    TextDelta(String),
    ToolCall(ToolCall),
    /// Token counts from the provider. Comes before `Done`.
    Usage {
        /// All input tokens, with the cached ones.
        input: u64,
        /// The part of `input` that the provider read from its prompt cache.
        cached: u64,
        output: u64,
    },
    Done,
    Error(String),
}

#[derive(Debug, Clone, Default)]
pub struct ChatRequest {
    pub messages: Vec<Message>,
    pub tools: Vec<Tool>,
    /// JSON schema the reply text must follow. Only OpenAI-compatible servers get it.
    pub schema: Option<Value>,
}

/// A chat backend. The stream ends after `Done` or `Error`.
#[async_trait::async_trait]
pub trait Provider: Send + Sync {
    fn id(&self) -> ProviderId;
    /// The model runs on this PC or the private network.
    fn is_local(&self) -> bool {
        self.id() == ProviderId::Local
    }
    async fn chat(&self, req: ChatRequest) -> Result<BoxStream<'static, ChatEvent>>;
    /// Open the connection before the first turn. `req` holds the system message and the tools of the next task.
    /// A failure is silent: the first turn then opens the connection itself.
    async fn warm(&self, _req: ChatRequest) {}
    /// Time and token figures of each `chat` call since the last `take_turns`.
    fn take_turns(&self) -> Vec<TurnStats> {
        vec![]
    }
}
