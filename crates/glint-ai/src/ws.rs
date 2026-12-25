//! OpenAI Responses over one WebSocket. The server keeps the last response in the memory of the connection,
//! so a turn sends only its new items. Any problem before the first event goes to the HTTP path.
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt, stream::BoxStream};
use serde_json::{Value, json};
use tokio::sync::{Mutex, OwnedMutexGuard, mpsc};
use tokio_tungstenite::tungstenite::{
    Message as Frame,
    client::IntoClientRequest,
    http::{HeaderName, HeaderValue},
};
use url::Url;

use crate::defaults::MAX_SCREENS;
use crate::live::{Socket, parse_frame, secure_or_local};
use crate::responses::{ResponsesReader, input_items};
use crate::stream::{DRAIN, Endpoint, IDLE, from_channel};
use crate::types::{ChatEvent, ChatRequest, Message, Role};

const CONNECT: Duration = Duration::from_secs(5);
/// Longest wait for the first frame, and for a turn before this one to leave the connection.
const FIRST: Duration = Duration::from_secs(10);
/// OpenAI closes a connection after 60 minutes.
const MAX_AGE: Duration = Duration::from_secs(55 * 60);
/// A router can drop a quiet connection without a word. The first frame would then time out.
const MAX_QUIET: Duration = Duration::from_secs(240);
/// Time on HTTP after a failed connection, so a network that blocks WebSocket costs one wait, not one for each turn.
const OFF: Duration = Duration::from_secs(300);

/// The response that the server holds for this connection.
struct Chain {
    id: String,
    /// The messages that led to it.
    sent: Vec<Message>,
    tools: Value,
    /// Call ids of the reply. None after a warm-up, which has no reply.
    calls: Option<Vec<String>>,
    screens: usize,
}

struct Conn {
    socket: Socket,
    born: Instant,
    /// The end of its last reply.
    used: Option<Instant>,
    chain: Option<Chain>,
}

#[derive(Default)]
struct Slot {
    conn: Option<Conn>,
    off_since: Option<Instant>,
}

impl Slot {
    fn keep(&mut self, mut conn: Conn) {
        conn.used = Some(Instant::now());
        self.conn = Some(conn);
    }
}

pub(crate) struct Channel {
    /// The HTTP path to the same service.
    pub ep: Endpoint,
    url: Option<Url>,
    slot: Arc<Mutex<Slot>>,
}

fn screens(messages: &[Message]) -> usize {
    messages.iter().map(|m| m.images.len()).sum()
}

impl Chain {
    /// The messages of `req` that the server does not have. None when `req` is not the next turn of this chain.
    fn news<'a>(&self, req: &'a ChatRequest, tools: &Value) -> Option<&'a [Message]> {
        let (old, new) = req.messages.split_at_checked(self.sent.len())?;
        // The agent removes screens and control lists from old messages. Any other change is a new history.
        let same = old.iter().zip(&self.sent).all(|(now, was)| {
            now.role == was.role
                && now.tool_call_id == was.tool_call_id
                && was.text.starts_with(&now.text)
                && (now.images.is_empty() || now.images == was.images)
        });
        let new = match (&self.calls, new.split_first()?) {
            (None, _) => new,
            (Some(calls), (reply, rest)) => {
                let ids = reply.tool_calls.iter().map(|c| &c.id);
                if reply.role != Role::Assistant || !ids.eq(calls) {
                    return None;
                }
                rest
            }
        };
        let ok = same
            && *tools == self.tools
            && !new.is_empty()
            && new.iter().all(|m| m.role != Role::Assistant)
            && self.screens + screens(new) <= MAX_SCREENS;
        ok.then_some(new)
    }
}

impl Conn {
    async fn open(url: &Url, headers: &[(String, String)]) -> Option<Self> {
        let mut req = url.as_str().into_client_request().ok()?;
        for (k, v) in headers {
            req.headers_mut().insert(
                HeaderName::from_bytes(k.as_bytes()).ok()?,
                HeaderValue::from_str(v).ok()?,
            );
        }
        let connect = tokio_tungstenite::connect_async_with_config(req, None, true);
        let (socket, _) = tokio::time::timeout(CONNECT, connect).await.ok()?.ok()?;
        Some(Self {
            socket,
            born: Instant::now(),
            used: None,
            chain: None,
        })
    }

    /// The next JSON message. None when the connection is dead or silent for `limit`.
    async fn next(&mut self, limit: Duration) -> Option<Value> {
        loop {
            match tokio::time::timeout(limit, self.socket.next()).await {
                Ok(Some(Ok(Frame::Close(_)) | Err(_)) | None) | Err(_) => return None,
                Ok(Some(Ok(m))) => {
                    if let Some(v) = parse_frame(&m) {
                        return Some(v);
                    }
                }
            }
        }
    }

    /// Ask for a response and wait for the first event. None when the server did not take the request.
    async fn ask(&mut self, body: &Value) -> Option<Value> {
        let sent = self.socket.send(Frame::text(body.to_string()));
        tokio::time::timeout(FIRST, sent).await.ok()?.ok()?;
        self.next(FIRST).await.filter(|v| v["type"] != "error")
    }
}

/// The WebSocket form of an HTTP body.
fn event(mut body: Value) -> Value {
    if let Some(b) = body.as_object_mut() {
        b.remove("stream");
        b.insert("type".into(), json!("response.create"));
    }
    body
}

impl Channel {
    pub fn new(ep: Endpoint) -> Self {
        let url = Url::parse(&ep.url.replacen("http", "ws", 1)).ok();
        Self {
            url: url.filter(secure_or_local),
            ep,
            slot: Arc::default(),
        }
    }

    /// Take the connection, opened when needed. None sends the turn to HTTP.
    async fn take(&self) -> Option<(OwnedMutexGuard<Slot>, Conn)> {
        let url = self.url.as_ref()?;
        let lock = self.slot.clone().lock_owned();
        let mut slot = tokio::time::timeout(FIRST, lock).await.ok()?;
        if slot.off_since.is_some_and(|t| t.elapsed() < OFF) {
            return None;
        }
        // The caller puts the connection back after a complete reply. A turn that ends early drops it.
        let fresh = |c: &Conn| {
            c.born.elapsed() < MAX_AGE && c.used.is_some_and(|t| t.elapsed() < MAX_QUIET)
        };
        if let Some(c) = slot.conn.take().filter(fresh) {
            return Some((slot, c));
        }
        let conn = Conn::open(url, &self.ep.headers).await;
        slot.off_since = conn.is_none().then(Instant::now);
        Some((slot, conn?))
    }

    /// Send the system message and the tools ahead of the first turn. True when the connection is ready.
    pub async fn warm(&self, req: ChatRequest, body: Value) -> bool {
        let Some((mut slot, mut conn)) = self.take().await else {
            return false;
        };
        let tools = body["tools"].clone();
        let mut body = event(body);
        body["generate"] = json!(false);
        let mut reader = ResponsesReader::default();
        let mut next = conn.ask(&body).await;
        while let Some(v) = next {
            let (events, stop) = reader.feed(&v);
            if stop {
                conn.chain = (events.last() == Some(&ChatEvent::Done)).then(|| Chain {
                    id: v["response"]["id"].as_str().map_or(reader.id, String::from),
                    sent: req.messages,
                    tools,
                    calls: None,
                    screens: 0,
                });
                slot.keep(conn);
                return true;
            }
            next = conn.next(FIRST).await;
        }
        false
    }

    /// Run one turn. `first` is the whole request, `http` the same for the fallback.
    /// None when the server took nothing: the caller then uses HTTP.
    pub async fn chat(
        &self,
        req: ChatRequest,
        first: Value,
        http: &Value,
    ) -> Option<BoxStream<'static, ChatEvent>> {
        let tools = first["tools"].clone();
        let whole = event(first);
        let (mut slot, mut conn) = self.take().await?;
        let mut body = whole.clone();
        let mut held = screens(&req.messages);
        // The server forgets a response after an error, so the chain counts only after a complete reply.
        if let Some(c) = conn.chain.take()
            && let Some(news) = c.news(&req, &tools)
        {
            body["previous_response_id"] = json!(c.id);
            body["input"] = json!(input_items(news));
            held = c.screens + screens(news);
        }
        let mut got = conn.ask(&body).await;
        if got.is_none() && conn.used.is_some() {
            // The server can close a quiet connection or lose the response. Start again with the whole request.
            held = screens(&req.messages);
            conn = Conn::open(self.url.as_ref()?, &self.ep.headers).await?;
            got = conn.ask(&whole).await;
        }
        let got = got?;
        let (tx, rx) = mpsc::channel(64);
        let (ep, http) = (self.ep.clone(), http.clone());
        tokio::spawn(async move {
            let mut reader = ResponsesReader::default();
            let mut said = false;
            let mut next = Some(got);
            loop {
                let (mut events, stop) = match &next {
                    Some(v) => reader.feed(v),
                    None => (
                        vec![ChatEvent::Error(
                            "The reply was cut off. The network may have dropped.".into(),
                        )],
                        true,
                    ),
                };
                if matches!(events.last(), Some(ChatEvent::Error(_))) {
                    if !said && !tx.is_closed() {
                        // Nothing ran, so the whole turn can go over HTTP.
                        drop((conn, slot));
                        return forward(ep, http, tx).await;
                    }
                } else if stop {
                    conn.chain = Some(Chain {
                        id: std::mem::take(&mut reader.id),
                        sent: req.messages,
                        tools,
                        calls: Some(std::mem::take(&mut reader.calls)),
                        screens: held,
                    });
                    // Before `Done`, so the next turn finds the connection.
                    slot.keep(conn);
                    drop(slot);
                    for e in events {
                        let _ = tx.send(e).await;
                    }
                    return;
                }
                for e in events.drain(..) {
                    said = true;
                    let _ = tx.send(e).await;
                }
                if stop {
                    return;
                }
                next = tokio::select! {
                    v = conn.next(IDLE) => v,
                    _ = tx.closed() => {
                        // The caller stopped. Keep the connection if the reply ends soon, else close it.
                        let end = async {
                            while let Some(v) = conn.next(DRAIN).await {
                                if reader.feed(&v).1 {
                                    return true;
                                }
                            }
                            false
                        };
                        if tokio::time::timeout(DRAIN, end).await == Ok(true) {
                            slot.keep(conn);
                        }
                        return;
                    }
                };
            }
        });
        Some(from_channel(rx))
    }
}

async fn forward(ep: Endpoint, body: Value, tx: mpsc::Sender<ChatEvent>) {
    match ep.chat::<ResponsesReader>(&body).await {
        Ok(mut s) => {
            while let Some(e) = s.next().await {
                if tx.send(e).await.is_err() {
                    return;
                }
            }
        }
        Err(r) => {
            let _ = tx.send(ChatEvent::Error(r.1.to_string())).await;
        }
    }
}
