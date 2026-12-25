//! "Sign in with ChatGPT": the Codex app-server child process over JSON-RPC on stdio.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use futures_util::{FutureExt, StreamExt, stream::BoxStream};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex, broadcast, oneshot};
use url::Url;

use crate::error::{Error, Result};
use crate::stream::{from_channel, within};
use crate::types::{ChatEvent, ChatRequest, Message, Provider, ProviderId, Role, ToolCall};

/// Screens in one thread. More than `defaults::MAX_SCREENS`: the thread is in the cache, and a new
/// one forgets what the model read in the pictures.
const MAX_SCREENS: usize = 24;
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
        self.send_all(std::slice::from_ref(msg)).await
    }

    /// Send the messages in one write.
    async fn send_all(&self, msgs: &[Value]) -> Result<()> {
        let lines: String = msgs.iter().map(|m| format!("{m}\n")).collect();
        self.stdin
            .lock()
            .await
            .write_all(lines.as_bytes())
            .await
            .map_err(|_| Error::Process("The link to Codex dropped.".into()))
    }

    fn next_id(&self) -> u64 {
        self.seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
    }

    /// Send a request and wait for its result.
    pub async fn request(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id();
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
            Ok(Ok(Err(msg))) => Err(Error::Auth(format!("ChatGPT error: {msg}"))),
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

/// Answer for a call that Glint did not run.
const NOT_RUN: &str =
    "Not run: the screen changed after this call. Look at the new screen, then decide.";
/// Codex reports the tokens of a reply right after its last call. Waiting for that also collects parallel calls.
const REPLY_END: Duration = Duration::from_millis(250);

/// One Codex thread. Each task gets its own, so no task pays for the screens of the one before.
struct Thread {
    id: String,
    turn: Option<String>,
    /// Tool `callId` -> JSON-RPC request id waiting for our answer.
    waiting: HashMap<String, Value>,
    /// Kept between `chat` calls, so a call that arrives in between is not lost.
    rx: Option<broadcast::Receiver<Value>>,
    /// Screens in the thread. Each reply pays for all of them.
    screens: usize,
}

#[derive(Default)]
struct State {
    thread: Option<Thread>,
    /// A thread started ahead by `warm`: the prompt and tools it has, and its id.
    ready: Option<(String, String)>,
}

impl State {
    /// The running thread, unless another one took its place.
    fn of(&mut self, id: &str) -> Option<&mut Thread> {
        self.thread.as_mut().filter(|t| t.id == id)
    }
}

fn answer(rpc: &Value, success: bool, items: Vec<Value>) -> Value {
    json!({"id": rpc, "result": {"success": success, "contentItems": items}})
}

fn refuse(rpc: &Value) -> Value {
    answer(
        rpc,
        false,
        vec![json!({"type": "inputText", "text": NOT_RUN})],
    )
}

fn call_key(msg: &Value) -> String {
    msg.pointer("/params/callId")
        .and_then(Value::as_str)
        .map_or_else(|| msg["id"].to_string(), String::from)
}

/// End a thread: stop its turn and answer its open calls. Codex gets this even when the runtime stops right after.
fn abandon(server: &Arc<CodexServer>, t: Thread) {
    let mut lines = vec![];
    let mut ask = |method: &str, params: Value| {
        // No one waits for the reply. The read loop drops it.
        let id = server.next_id();
        lines.push(json!({"id": id, "method": method, "params": params}));
    };
    if let Some(turn) = &t.turn {
        ask("turn/interrupt", json!({"threadId": t.id, "turnId": turn}));
    }
    ask("thread/unsubscribe", json!({"threadId": t.id}));
    lines.splice(1..1, t.waiting.values().map(refuse));
    let Ok(rt) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let server = server.clone();
    let mut write = Box::pin(async move {
        let _ = server.send_all(&lines).await;
    });
    // The first poll hands the bytes to the pipe. The app can leave its runtime before a spawned task runs.
    if (&mut write).now_or_never().is_none() {
        rt.spawn(write);
    }
}

/// What the task did so far, for a new thread in the middle of a task.
fn transcript(messages: &[Message]) -> String {
    let mut out = String::new();
    for m in messages {
        match m.role {
            Role::System => {}
            Role::User if m.text.starts_with("Screen now.") => {}
            Role::User => out.push_str(&format!("{}\n", m.text)),
            Role::Assistant => {
                for c in &m.tool_calls {
                    out.push_str(&format!("You called {} {}\n", c.name, c.arguments));
                }
            }
            Role::Tool => out.push_str(&format!("Result: {}\n", m.text)),
        }
    }
    out
}

/// The reply stream. Dropping it before the reply ends stops the turn.
struct Watched {
    inner: BoxStream<'static, ChatEvent>,
    over: bool,
    thread: String,
    server: Arc<CodexServer>,
    state: Arc<StdMutex<State>>,
}

impl futures_util::Stream for Watched {
    type Item = ChatEvent;
    fn poll_next(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<ChatEvent>> {
        let e = self.inner.poll_next_unpin(cx);
        if matches!(
            e,
            std::task::Poll::Ready(None | Some(ChatEvent::Done | ChatEvent::Error(_)))
        ) {
            self.over = true;
        }
        e
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        if self.over {
            return;
        }
        let mine = |t: &mut Thread| t.id == self.thread;
        let t = self.state.lock().unwrap().thread.take_if(mine);
        if let Some(t) = t {
            abandon(&self.server, t);
        }
    }
}

/// Chat through the signed-in ChatGPT account. Codex keeps the history in its thread,
/// so most `chat` calls send only the tool results and the new screen.
pub struct CodexProvider {
    server: Arc<CodexServer>,
    model: String,
    effort: String,
    tiers: Vec<ServiceTier>,
    speed: Option<String>,
    audio: bool,
    state: Arc<StdMutex<State>>,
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
            effort: "medium".into(),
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
        let t = self.state.lock().unwrap().thread.take();
        if let Some(t) = t {
            abandon(&self.server, t);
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
        let (thread, rx) = match self.go_on(&req).await? {
            Some(t) => t,
            None => self.begin(&req).await?,
        };
        let (tx, out) = tokio::sync::mpsc::channel(64);
        tokio::spawn(read_reply(
            self.server.clone(),
            self.state.clone(),
            thread.clone(),
            rx,
            tx,
        ));
        Ok(Watched {
            inner: from_channel(out),
            over: false,
            thread,
            server: self.server.clone(),
            state: self.state.clone(),
        }
        .boxed())
    }

    async fn warm(&self, req: ChatRequest) {
        let key = thread_key(&req);
        let has = |s: &State| s.ready.as_ref().is_some_and(|(k, _)| *k == key);
        if has(&self.state.lock().unwrap()) {
            return;
        }
        if let Ok(id) = self.start_thread(&req).await {
            self.state.lock().unwrap().ready = Some((key, id));
        }
    }
}

fn thread_key(req: &ChatRequest) -> String {
    let system = req.messages.iter().find(|m| m.role == Role::System);
    let system = system.map_or("", |m| m.text.as_str());
    format!("{system}\n{}", json!(req.tools))
}

fn text_item(text: &str) -> Value {
    json!({"type": "inputText", "text": text})
}

impl CodexProvider {
    /// Answer the open calls of the running turn. None when `req` needs a new thread.
    async fn go_on(
        &self,
        req: &ChatRequest,
    ) -> Result<Option<(String, broadcast::Receiver<Value>)>> {
        // The agent puts the new screen (a user message) after the tool results.
        let screen = req.messages.last().filter(|m| m.role == Role::User);
        let end = req.messages.len() - usize::from(screen.is_some());
        let from = req.messages[..end]
            .iter()
            .rposition(|m| m.role != Role::Tool)
            .map_or(0, |i| i + 1);
        let results = &req.messages[from..end];
        let new = results
            .iter()
            .chain(screen)
            .map(|m| m.images.len())
            .sum::<usize>();
        let (id, turn, rx, lines) = {
            let mut state = self.state.lock().unwrap();
            let Some(t) = &mut state.thread else {
                return Ok(None);
            };
            let open = |m: &Message| {
                m.tool_call_id
                    .as_ref()
                    .is_some_and(|i| t.waiting.contains_key(i))
            };
            if results.is_empty() || !results.iter().all(open) || t.screens + new > MAX_SCREENS {
                return Ok(None);
            }
            let Some(mut rx) = t.rx.take() else {
                return Ok(None);
            };
            let mut lines = vec![];
            // Calls that came after the last reply ended belong to the old screen.
            loop {
                let msg = match rx.try_recv() {
                    Ok(m) => m,
                    Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                    Err(_) => break,
                };
                let method = msg["method"].as_str().unwrap_or_default();
                if method == "glint/closed" {
                    return Ok(None);
                }
                if msg["params"]["threadId"] != t.id.as_str() {
                    continue;
                }
                match method {
                    "item/tool/call" => lines.push(refuse(&msg["id"])),
                    "turn/completed" => return Ok(None),
                    _ => {}
                }
            }
            for (n, m) in results.iter().enumerate() {
                let Some(rpc) = m.tool_call_id.as_ref().and_then(|i| t.waiting.remove(i)) else {
                    continue;
                };
                let mut items = vec![text_item(&m.text)];
                // The controls go with the last result.
                if let Some(u) = screen.filter(|_| n + 1 == results.len()) {
                    items.push(text_item(&u.text));
                }
                lines.push(answer(&rpc, true, items));
            }
            lines.extend(t.waiting.drain().map(|(_, rpc)| refuse(&rpc)));
            t.screens += new;
            (t.id.clone(), t.turn.clone(), rx, lines)
        };
        // Codex passes a picture in a tool result to the model as text: about 27000 tokens, and the
        // model sees nothing. As user input of the turn it is a picture of about 1100 tokens.
        let mut input: Vec<Value> = results
            .iter()
            .chain(screen)
            .flat_map(|m| &m.images)
            .map(|i| json!({"type": "image", "url": image_url(i)}))
            .collect();
        if !input.is_empty() {
            input.push(json!({"type": "text", "text": "The screen now.", "text_elements": []}));
            let steer = json!({"threadId": id, "expectedTurnId": turn, "input": input});
            // before the results: they start the next model call
            if self.server.request("turn/steer", steer).await.is_err() {
                return Ok(None);
            }
        }
        self.server.send_all(&lines).await?;
        Ok(Some((id, rx)))
    }

    /// Start a turn in a new thread. In the middle of a task the thread gets the history as text.
    async fn begin(&self, req: &ChatRequest) -> Result<(String, broadcast::Receiver<Value>)> {
        let at = req
            .messages
            .iter()
            .rposition(|m| m.role == Role::User)
            .ok_or_else(|| Error::Config("No user message to send.".into()))?;
        let user = &req.messages[at];
        let (old, ready) = {
            let mut state = self.state.lock().unwrap();
            let key = thread_key(req);
            let ready = state.ready.take_if(|(k, _)| *k == key);
            (state.thread.take(), ready)
        };
        if let Some(t) = old {
            abandon(&self.server, t);
        }
        let id = match ready {
            Some((_, id)) => id,
            None => self.start_thread(req).await?,
        };
        let mut input: Vec<Value> = user
            .images
            .iter()
            .map(|i| json!({"type": "image", "url": image_url(i)}))
            .collect();
        let done = match req.messages.iter().any(|m| m.role == Role::Assistant) {
            true => transcript(&req.messages[..at]),
            false => String::new(),
        };
        match (&user.audio_wav, self.audio) {
            (Some(wav), true) => input.push(json!({"type": "audio", "url": format!("data:audio/wav;base64,{}", B64.encode(wav))})),
            _ => input.push(json!({"type": "text", "text": format!("{done}{}", user.text), "text_elements": []})),
        }
        let mut params = json!({"threadId": id, "input": input, "effort": self.effort});
        if let Some(t) = &self.speed {
            params["serviceTierForTurn"] = json!(t);
        }
        // Subscribe before sending so no event is missed.
        let rx = self.server.events.subscribe();
        let turn = self.server.request("turn/start", params).await?;
        self.state.lock().unwrap().thread = Some(Thread {
            id: id.clone(),
            turn: turn
                .pointer("/turn/id")
                .and_then(Value::as_str)
                .map(String::from),
            waiting: HashMap::new(),
            rx: None,
            screens: user.images.len(),
        });
        Ok((id, rx))
    }

    async fn start_thread(&self, req: &ChatRequest) -> Result<String> {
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
        r.pointer("/thread/id")
            .and_then(Value::as_str)
            .map(String::from)
            .ok_or_else(|| Error::Auth("Codex did not start a thread.".into()))
    }
}

/// Pass on the events of one reply. It ends with the turn, or once the calls of the reply are in.
async fn read_reply(
    server: Arc<CodexServer>,
    state: Arc<StdMutex<State>>,
    thread: String,
    mut rx: broadcast::Receiver<Value>,
    tx: tokio::sync::mpsc::Sender<ChatEvent>,
) {
    let mut called = false;
    loop {
        let msg = tokio::select! {
            biased;
            // `Watched` stops the turn.
            _ = tx.closed() => return,
            m = within(called.then_some(REPLY_END), rx.recv()) => m,
        };
        let msg = match msg {
            Some(Ok(m)) => m,
            Some(Err(broadcast::error::RecvError::Lagged(_))) => continue,
            Some(Err(_)) => json!({"method": "glint/closed"}),
            None => json!({"method": "glint/reply-end", "params": {"threadId": thread}}),
        };
        let method = msg["method"].as_str().unwrap_or_default();
        let p = &msg["params"];
        if method == "glint/closed" {
            state.lock().unwrap().thread = None;
            let e = "Codex exited. Install the newest Codex CLI, then retry.";
            let _ = tx.send(ChatEvent::Error(e.into())).await;
            return;
        }
        if p["threadId"] != thread.as_str() {
            continue;
        }
        let mut over = method == "glint/reply-end";
        let event = match method {
            "item/agentMessage/delta" => p["delta"]
                .as_str()
                .map(|d| ChatEvent::TextDelta(d.to_string())),
            "item/tool/call" => {
                let id = call_key(&msg);
                if let Some(t) = state.lock().unwrap().of(&thread) {
                    t.waiting.insert(id.clone(), msg["id"].clone());
                }
                called = true;
                Some(ChatEvent::ToolCall(ToolCall {
                    id,
                    name: p["tool"].as_str().unwrap_or_default().into(),
                    arguments: match &p["arguments"] {
                        Value::Null => json!({}),
                        a => a.clone(),
                    },
                    extra: None,
                }))
            }
            "thread/tokenUsage/updated" => {
                over = called;
                let n = |k: &str| p["tokenUsage"]["last"][k].as_u64();
                n("inputTokens")
                    .zip(n("outputTokens"))
                    .map(|(input, output)| ChatEvent::Usage {
                        input,
                        cached: n("cachedInputTokens").unwrap_or(0),
                        output,
                    })
            }
            "turn/completed" => {
                let done = state.lock().unwrap().thread.take_if(|t| t.id == thread);
                if let Some(mut t) = done {
                    t.turn = None;
                    abandon(&server, t);
                }
                Some(match p.pointer("/turn/status").and_then(Value::as_str) {
                    Some("completed") => ChatEvent::Done,
                    _ => ChatEvent::Error(
                        p.pointer("/turn/error/message")
                            .and_then(Value::as_str)
                            .map_or("The ChatGPT reply was cut off.".into(), |m| {
                                format!("ChatGPT error: {m}")
                            }),
                    ),
                })
            }
            _ => None,
        };
        let ended = matches!(event, Some(ChatEvent::Done | ChatEvent::Error(_)));
        if let Some(e) = event {
            let _ = tx.send(e).await;
        }
        if ended {
            return;
        }
        if over {
            // Before `Done`, so the next turn finds the receiver.
            if let Some(t) = state.lock().unwrap().of(&thread) {
                t.rx = Some(rx);
            }
            let _ = tx.send(ChatEvent::Done).await;
            return;
        }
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
