//! "Sign in with ChatGPT": the Codex app-server child process over JSON-RPC on stdio.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use futures_util::stream::BoxStream;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex, broadcast, oneshot};
use url::Url;

use crate::error::{Error, Result};
use crate::stream::from_channel;
use crate::types::{ChatEvent, ChatRequest, Provider, ProviderId, Role, ToolCall};

const RPC_TIMEOUT: Duration = Duration::from_secs(30);
const LOGIN_ORIGIN: &str = "https://auth.openai.com";

type Pending = Arc<StdMutex<HashMap<u64, oneshot::Sender<std::result::Result<Value, String>>>>>;

/// The sign-in page to open in a browser, and the id to wait on.
#[derive(Debug, Clone)]
pub struct SignIn {
    pub auth_url: String,
    pub login_id: String,
}

/// A faster service level a model offers (`priority` or `ultrafast`).
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceTier {
    pub id: String,
    pub name: String,
}

/// A ChatGPT model that accepts images.
#[derive(Debug, Clone, PartialEq)]
pub struct CodexModel {
    pub id: String,
    pub audio: bool,
    pub preferred: bool,
    pub tiers: Vec<ServiceTier>,
}

/// Accept the sign-in URL only when its origin is exactly `https://auth.openai.com`.
pub fn check_auth_url(raw: &str) -> Result<Url> {
    let url = Url::parse(raw)
        .map_err(|_| Error::Auth("The sign-in link points to an unknown site.".into()))?;
    if url.origin().ascii_serialization() != LOGIN_ORIGIN {
        return Err(Error::Auth(
            "The sign-in link points to an unknown site.".into(),
        ));
    }
    Ok(url)
}

/// Find `codex.exe` in the usual places. Pass your own path to skip this.
pub fn find_codex() -> Option<PathBuf> {
    if let Some(p) = crate::install::installed_codex() {
        return Some(p);
    }
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    let mut dirs: Vec<PathBuf> = vec![];
    if let Some(h) = &home {
        dirs.push(h.join(".local").join("bin"));
        dirs.push(
            h.join(".codex")
                .join("packages")
                .join("standalone")
                .join("current")
                .join("bin"),
        );
    }
    dirs.extend(std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("npm")));
    dirs.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    dirs.into_iter()
        .map(|d| d.join("codex.exe"))
        .find(|p| p.is_file())
}

/// Keep only models that take images and are not hidden. Audio models sort first.
pub(crate) fn codex_models(data: &Value) -> Vec<CodexModel> {
    let has = |m: &Value, k: &str, v: &str| {
        m.get(k)
            .and_then(Value::as_array)
            .is_some_and(|a| a.iter().any(|x| x == v))
    };
    let mut out: Vec<CodexModel> = data
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| {
            has(m, "inputModalities", "image")
                && m.get("hidden").and_then(Value::as_bool) != Some(true)
        })
        .filter_map(|m| {
            Some(CodexModel {
                id: m.get("model")?.as_str()?.to_string(),
                audio: has(m, "inputModalities", "audio"),
                preferred: m.get("isDefault").and_then(Value::as_bool) == Some(true),
                tiers: m
                    .get("serviceTiers")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|t| {
                        let id = t
                            .get("id")?
                            .as_str()
                            .filter(|i| matches!(*i, "priority" | "ultrafast"))?;
                        let name = t.get("name").and_then(Value::as_str).unwrap_or(id);
                        Some(ServiceTier {
                            id: id.into(),
                            name: name.into(),
                        })
                    })
                    .collect(),
            })
        })
        .collect();
    out.sort_by_key(|m| (!m.audio, !m.preferred));
    out
}

/// One Codex app-server process.
pub struct CodexServer {
    _child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    pending: Pending,
    seq: std::sync::atomic::AtomicU64,
    events: broadcast::Sender<Value>,
}

impl CodexServer {
    /// Spawn the app-server and run `initialize`. API keys are removed from its environment.
    pub async fn spawn(codex_path: Option<&Path>) -> Result<Self> {
        let path = match codex_path {
            Some(p) => p.to_path_buf(),
            None => find_codex().ok_or_else(|| {
                Error::Process("Sign in with ChatGPT needs the Codex CLI. Install it first.".into())
            })?,
        };
        let mut cmd = Command::new(path);
        cmd.args([
            "app-server",
            "--stdio",
            "-c",
            "model_provider=\"openai\"",
            "-c",
            "web_search=\"disabled\"",
            "-c",
            "features.shell_tool=false",
            "-c",
            "features.apps=false",
        ])
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
        for (k, _) in std::env::vars_os() {
            if k.to_string_lossy()
                .to_ascii_uppercase()
                .ends_with("_API_KEY")
            {
                cmd.env_remove(k);
            }
        }
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = cmd.spawn().map_err(|_| {
            Error::Process("Codex did not start. Is the Codex CLI installed correctly?".into())
        })?;
        #[cfg(windows)]
        if let Some(h) = child.raw_handle() {
            // SAFETY: the handle stays open while `child` lives, which covers this call.
            glint_win::job::kill_with_parent(unsafe {
                std::os::windows::io::BorrowedHandle::borrow_raw(h)
            });
        }
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| Error::Process("Could not open the Codex pipe.".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| Error::Process("Could not open the Codex pipe.".into()))?;
        let pending: Pending = Arc::default();
        let (events, _) = broadcast::channel(1024);
        let stdin = Arc::new(Mutex::new(stdin));
        let server = Self {
            _child: child,
            stdin: stdin.clone(),
            pending: pending.clone(),
            seq: Default::default(),
            events: events.clone(),
        };
        tokio::spawn(read_loop(stdout, stdin, pending, events));
        server
            .request(
                "initialize",
                json!({"clientInfo": {"name": "glint", "title": "Glint", "version": env!("CARGO_PKG_VERSION")},
                       "capabilities": {"experimentalApi": true}}),
            )
            .await?;
        server
            .send(&json!({"method": "initialized", "params": {}}))
            .await?;
        Ok(server)
    }

    async fn send(&self, msg: &Value) -> Result<()> {
        let mut line = msg.to_string();
        line.push('\n');
        self.stdin
            .lock()
            .await
            .write_all(line.as_bytes())
            .await
            .map_err(|_| Error::Process("The link to Codex dropped.".into()))
    }

    /// Send a request and wait for its result.
    pub async fn request(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, tx);
        if let Err(e) = self
            .send(&json!({"id": id, "method": method, "params": params}))
            .await
        {
            self.pending.lock().unwrap().remove(&id);
            return Err(e);
        }
        match tokio::time::timeout(RPC_TIMEOUT, rx).await {
            Ok(Ok(Ok(v))) => Ok(v),
            Ok(Ok(Err(msg))) => Err(Error::Auth(msg)),
            Ok(Err(_)) => Err(Error::Process(
                "Codex exited. Install the newest Codex CLI, then retry.".into(),
            )),
            Err(_) => {
                self.pending.lock().unwrap().remove(&id);
                Err(Error::Process(format!(
                    "Codex gave no reply to {method} in time."
                )))
            }
        }
    }

    /// True when a ChatGPT account is already signed in.
    pub async fn signed_in(&self) -> Result<bool> {
        let r = self
            .request("account/read", json!({"refreshToken": false}))
            .await?;
        Ok(r.pointer("/account/type").and_then(Value::as_str) == Some("chatgpt"))
    }

    /// Start the ChatGPT sign-in. The caller opens `auth_url` in a browser, then calls `wait_login`.
    pub async fn start_sign_in(&self) -> Result<SignIn> {
        let r = self
            .request("account/login/start", json!({"type": "chatgpt"}))
            .await?;
        let auth_url = r.get("authUrl").and_then(Value::as_str).unwrap_or_default();
        check_auth_url(auth_url)?;
        Ok(SignIn {
            auth_url: auth_url.to_string(),
            login_id: r
                .get("loginId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        })
    }

    /// Wait for the browser sign-in to finish. Subscribe happens inside, so call it right after `start_sign_in`.
    pub async fn wait_login(&self, login_id: &str, timeout: Duration) -> Result<()> {
        let mut rx = self.events.subscribe();
        let wait = async {
            loop {
                match rx.recv().await {
                    Ok(m)
                        if m.get("method").and_then(Value::as_str)
                            == Some("account/login/completed")
                            && m.pointer("/params/loginId").and_then(Value::as_str)
                                == Some(login_id) =>
                    {
                        return m.pointer("/params/success").and_then(Value::as_bool) == Some(true);
                    }
                    Err(broadcast::error::RecvError::Closed) => return false,
                    _ => {}
                }
            }
        };
        match tokio::time::timeout(timeout, wait).await {
            Ok(true) => Ok(()),
            Ok(false) => Err(Error::Auth("You cancelled the sign-in.".into())),
            Err(_) => Err(Error::Auth("Sign-in took too long. Start it again.".into())),
        }
    }

    /// Models of the signed-in account that can see the screen.
    pub async fn models(&self) -> Result<Vec<CodexModel>> {
        Ok(codex_models(
            &self.request("model/list", json!({})).await?["data"],
        ))
    }
}

async fn write_line(stdin: &Mutex<ChildStdin>, msg: &Value) -> bool {
    let mut line = msg.to_string();
    line.push('\n');
    stdin.lock().await.write_all(line.as_bytes()).await.is_ok()
}

/// Route each stdout line: responses to waiting requests, the rest to subscribers.
async fn read_loop(
    stdout: tokio::process::ChildStdout,
    stdin: Arc<Mutex<ChildStdin>>,
    pending: Pending,
    events: broadcast::Sender<Value>,
) {
    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let method = msg.get("method").and_then(Value::as_str);
        match (method, msg.get("id")) {
            // Only the dynamic tool call is supported. Refuse every other server request.
            (Some(m), Some(id)) if m != "item/tool/call" => {
                let reply =
                    json!({"id": id, "error": {"code": -32601, "message": "Unsupported request"}});
                write_line(&stdin, &reply).await;
            }
            (Some(_), _) => {
                let _ = events.send(msg);
            }
            (None, Some(id)) => {
                let Some(id) = id.as_u64() else { continue };
                if let Some(tx) = pending.lock().unwrap().remove(&id) {
                    let _ = tx.send(
                        match msg.pointer("/error/message").and_then(Value::as_str) {
                            Some(e) => Err(e.to_string()),
                            None if msg.get("error").is_some() => {
                                Err("Codex returned an error.".into())
                            }
                            None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
                        },
                    );
                }
            }
            _ => {}
        }
    }
    // Process ended: fail every waiting request. Dropping the senders does that.
    pending.lock().unwrap().clear();
    let _ = events.send(json!({"method": "glint/closed"}));
}

#[derive(Default)]
struct State {
    thread_id: Option<String>,
    turn_id: Option<String>,
    /// Tool `callId` -> JSON-RPC request id waiting for our answer.
    waiting: HashMap<String, Value>,
}

/// Chat through the signed-in ChatGPT account. Codex keeps the history in its thread,
/// so each `chat` call sends only the newest user message or the pending tool results.
pub struct CodexProvider {
    server: Arc<CodexServer>,
    model: String,
    effort: String,
    tiers: Vec<ServiceTier>,
    speed: Option<String>,
    audio: bool,
    state: Arc<Mutex<State>>,
}

impl CodexProvider {
    /// Spawn Codex and check the account. With an empty `model`, the first vision model is used.
    pub async fn start(codex_path: Option<&Path>, model: Option<String>) -> Result<Self> {
        let server = CodexServer::spawn(codex_path).await?;
        if !server.signed_in().await? {
            return Err(Error::Auth(
                "Sign in with ChatGPT in Glint Settings.".into(),
            ));
        }
        let models = server.models().await?;
        let picked = match model.filter(|m| !m.is_empty()) {
            Some(m) => models.iter().find(|x| x.id == m).ok_or_else(|| {
                Error::Config("Open Settings and pick a ChatGPT model that reads images.".into())
            })?,
            None => models
                .first()
                .ok_or_else(|| Error::Config("No ChatGPT vision model is available.".into()))?,
        };
        Ok(Self {
            model: picked.id.clone(),
            tiers: picked.tiers.clone(),
            audio: picked.audio,
            speed: None,
            server: Arc::new(server),
            effort: "low".into(),
            state: Arc::default(),
        })
    }

    /// Ask for a faster service level (`priority` or `ultrafast`). Ignored unless the model offers it.
    pub fn with_speed(mut self, tier: Option<&str>) -> Self {
        self.speed = tier
            .and_then(|t| self.tiers.iter().find(|x| x.id == t))
            .map(|t| t.id.clone());
        self
    }

    /// True when the chosen model hears audio, so `Message::with_audio_wav` works.
    pub fn hears_audio(&self) -> bool {
        self.audio
    }

    /// Stop the turn in progress. Does nothing when idle.
    pub async fn interrupt(&self) -> Result<()> {
        let (thread, turn) = {
            let s = self.state.lock().await;
            (s.thread_id.clone(), s.turn_id.clone())
        };
        if let (Some(thread_id), Some(turn_id)) = (thread, turn) {
            self.server
                .request(
                    "turn/interrupt",
                    json!({"threadId": thread_id, "turnId": turn_id}),
                )
                .await?;
        }
        Ok(())
    }

    /// The server, for sign-in and model listing.
    pub fn server(&self) -> &Arc<CodexServer> {
        &self.server
    }
}

fn image_url(jpeg: &[u8]) -> String {
    format!("data:image/jpeg;base64,{}", B64.encode(jpeg))
}

#[async_trait::async_trait]
impl Provider for CodexProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Chatgpt
    }

    async fn chat(&self, req: ChatRequest) -> Result<BoxStream<'static, ChatEvent>> {
        let mut state = self.state.lock().await;
        // Subscribe before sending so no event is missed.
        let mut rx = self.server.events.subscribe();
        // The agent puts the new screen (a user message) after the tool results.
        let screen = req.messages.last().filter(|m| m.role == Role::User);
        let trailing: Vec<_> = req
            .messages
            .iter()
            .rev()
            .skip(usize::from(screen.is_some()))
            .take_while(|m| m.role == Role::Tool)
            .collect();
        if !trailing.is_empty()
            && trailing.iter().all(|m| {
                m.tool_call_id
                    .as_ref()
                    .is_some_and(|i| state.waiting.contains_key(i))
            })
        {
            for m in trailing.iter().rev() {
                let id = state
                    .waiting
                    .remove(m.tool_call_id.as_ref().unwrap())
                    .unwrap();
                let mut items = vec![json!({"type": "inputText", "text": m.text})];
                items.extend(
                    m.images
                        .iter()
                        .map(|i| json!({"type": "inputImage", "imageUrl": image_url(i)})),
                );
                // The screen goes with the last result.
                if let Some(u) = screen.filter(|_| std::ptr::eq(*m, trailing[0])) {
                    items.push(json!({"type": "inputText", "text": u.text}));
                    items.extend(
                        u.images
                            .iter()
                            .map(|i| json!({"type": "inputImage", "imageUrl": image_url(i)})),
                    );
                }
                self.server
                    .send(&json!({"id": id, "result": {"success": true, "contentItems": items}}))
                    .await?;
            }
        } else {
            let thread_id = match state.thread_id.clone() {
                Some(t) => t,
                None => {
                    let system = req
                        .messages
                        .iter()
                        .find(|m| m.role == Role::System)
                        .map(|m| m.text.as_str())
                        .unwrap_or_default();
                    let tools: Vec<Value> = req
                        .tools
                        .iter()
                        .map(|t| json!({"type": "function", "name": t.name, "description": t.description, "inputSchema": t.parameters}))
                        .collect();
                    let r = self
                        .server
                        .request(
                            "thread/start",
                            json!({"model": self.model, "modelProvider": "openai", "ephemeral": true,
                                   "cwd": std::env::temp_dir(), "sandbox": "read-only", "approvalPolicy": "never",
                                   "environments": [],
                                   "baseInstructions": format!("{system} The listed functions are your only tools: no shell, no files, no sub-agents."),
                                   "dynamicTools": tools}),
                        )
                        .await?;
                    let id = r
                        .pointer("/thread/id")
                        .and_then(Value::as_str)
                        .ok_or_else(|| Error::Auth("Codex did not start a thread.".into()))?
                        .to_string();
                    state.thread_id = Some(id.clone());
                    id
                }
            };
            let user = req
                .messages
                .iter()
                .rev()
                .find(|m| m.role == Role::User)
                .ok_or_else(|| Error::Config("No user message to send.".into()))?;
            let mut input: Vec<Value> = user
                .images
                .iter()
                .map(|i| json!({"type": "image", "url": image_url(i)}))
                .collect();
            match (&user.audio_wav, self.audio) {
                (Some(wav), true) => input.push(json!({"type": "audio", "url": format!("data:audio/wav;base64,{}", B64.encode(wav))})),
                _ => input.push(json!({"type": "text", "text": user.text, "text_elements": []})),
            }
            let mut params = json!({"threadId": thread_id, "input": input, "effort": self.effort});
            if let Some(t) = &self.speed {
                params["serviceTierForTurn"] = json!(t);
            }
            let turn = self.server.request("turn/start", params).await?;
            state.turn_id = turn
                .pointer("/turn/id")
                .and_then(Value::as_str)
                .map(String::from);
        }
        let thread_id = state.thread_id.clone().unwrap_or_default();
        drop(state);

        let (tx, out) = tokio::sync::mpsc::channel(64);
        let state = self.state.clone();
        tokio::spawn(async move {
            let send = |e| async { tx.send(e).await.is_ok() };
            loop {
                let msg = match rx.recv().await {
                    Ok(m) => m,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                };
                let method = msg
                    .get("method")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if method == "glint/closed" {
                    break;
                }
                let p = msg.get("params").cloned().unwrap_or(Value::Null);
                if p.get("threadId").and_then(Value::as_str) != Some(thread_id.as_str()) {
                    continue;
                }
                match method {
                    "item/agentMessage/delta" => {
                        if let Some(d) = p.get("delta").and_then(Value::as_str)
                            && !send(ChatEvent::TextDelta(d.to_string())).await
                        {
                            return;
                        }
                    }
                    "item/tool/call" => {
                        let rpc = msg.get("id").cloned().unwrap_or(Value::Null);
                        let key = p
                            .get("callId")
                            .and_then(Value::as_str)
                            .map_or_else(|| rpc.to_string(), String::from);
                        state.lock().await.waiting.insert(key.clone(), rpc);
                        let call = ToolCall {
                            id: key,
                            name: p
                                .get("tool")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .into(),
                            arguments: p.get("arguments").cloned().unwrap_or_else(|| json!({})),
                            extra: None,
                        };
                        send(ChatEvent::ToolCall(call)).await;
                        send(ChatEvent::Done).await;
                        return;
                    }
                    "turn/completed" => {
                        if p.pointer("/turn/status").and_then(Value::as_str) == Some("completed") {
                            send(ChatEvent::Done).await;
                        } else {
                            let m = p
                                .pointer("/turn/error/message")
                                .and_then(Value::as_str)
                                .unwrap_or("The ChatGPT reply was cut off.");
                            send(ChatEvent::Error(m.to_string())).await;
                        }
                        return;
                    }
                    _ => {}
                }
            }
            let _ = tx
                .send(ChatEvent::Error(
                    "Codex exited. Install the newest Codex CLI, then retry.".into(),
                ))
                .await;
        });
        Ok(from_channel(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_openai_auth_origin() {
        assert!(check_auth_url("https://auth.openai.com/oauth/authorize?x=1").is_ok());
        for bad in [
            "http://auth.openai.com/x",
            "https://auth.openai.com.evil.com/x",
            "https://evil.com/https://auth.openai.com",
            "https://auth.openai.com@evil.com/x",
            "https://auth.openai.com:8443/x",
            "https://sub.auth.openai.com/x",
            "javascript:alert(1)",
            "",
        ] {
            assert!(check_auth_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn model_filter_and_order() {
        let data = json!([
            {"model": "a", "inputModalities": ["text", "image"], "isDefault": true},
            {"model": "b", "inputModalities": ["text", "image", "audio"]},
            {"model": "c", "inputModalities": ["text"]},
            {"model": "d", "inputModalities": ["image"], "hidden": true},
        ]);
        let ids: Vec<_> = codex_models(&data).into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["b", "a"]);
    }
}
