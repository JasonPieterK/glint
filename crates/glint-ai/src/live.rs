//! Live voice sessions over WebSocket: OpenAI Realtime, Gemini Live and OpenRouter.
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::{Message as Ws, client::IntoClientRequest, http::HeaderValue};
use url::Url;

use crate::defaults::{
    GEMINI_LIVE_MODEL, GEMINI_LIVE_URL, REALTIME_MODEL, REALTIME_URL, ROUTER_LIVE_MODEL,
    ROUTER_LIVE_URL,
};
use crate::error::{Error, Result};
use crate::types::{Tool, ToolCall};

/// Settings for a live session. Empty `model` and `base_url` use the defaults.
#[derive(Debug, Clone, Default)]
pub struct LiveConfig {
    pub api_key: String,
    pub model: String,
    pub base_url: String,
    pub instructions: String,
    pub tools: Vec<Tool>,
    /// Ask for spoken replies. Off gives text only.
    pub audio_out: bool,
}

/// What the app sends into a session.
#[derive(Debug, Clone)]
pub enum LiveInput {
    /// Mic audio, PCM16 little endian mono, at `LiveSession::input_rate`.
    Audio(Vec<u8>),
    /// A screen frame as JPEG bytes.
    Frame(Vec<u8>),
    Text(String),
    ToolResult {
        id: String,
        name: String,
        output: String,
    },
    /// Stop the current reply.
    Cancel,
    /// A tool result that can carry the screen after the action.
    /// `last` closes the batch and asks for the next reply.
    ToolReply {
        id: String,
        name: String,
        output: String,
        frame: Option<Vec<u8>>,
        last: bool,
    },
    /// Ask for a reply to the user turn (OpenAI; Gemini replies on its own).
    Respond,
}

/// What a session sends back.
#[derive(Debug, Clone, PartialEq)]
pub enum LiveEvent {
    /// Reply audio, PCM16 mono at `LiveSession::output_rate`.
    AudioDelta(Vec<u8>),
    TextDelta(String),
    ToolCall(ToolCall),
    /// The user spoke over the reply. Stop playback.
    Interrupted,
    /// The user started to speak (OpenAI direct only).
    SpeechStarted,
    /// The user turn is committed (OpenAI direct only). Send `Respond` to get a reply.
    SpeechStopped,
    TurnDone,
    Error(String),
}

pub struct LiveSession {
    pub input: mpsc::Sender<LiveInput>,
    pub events: mpsc::Receiver<LiveEvent>,
    pub input_rate: u32,
    pub output_rate: u32,
}

#[derive(Clone, Copy)]
enum Wire {
    OpenAi,
    Gemini,
    /// OpenRouter: the OpenAI message format, but the server answers on its own.
    Router,
}

const OPENAI_RATE: u32 = 24000;
const GEMINI_IN_RATE: u32 = 16000;
const GEMINI_OUT_RATE: u32 = 24000;

fn pick<'a>(value: &'a str, default: &'a str) -> &'a str {
    if value.is_empty() { default } else { value }
}

fn jpeg_b64(b: &[u8]) -> String {
    B64.encode(b)
}

/// `wss` always. Plain `ws` only for loopback or private hosts (local test servers).
pub(crate) fn secure_or_local(url: &Url) -> bool {
    url.scheme() == "wss"
        || (url.scheme() == "ws"
            && url
                .host()
                .is_some_and(|h| crate::url_check::private_host(&h)))
}

// ---- OpenAI Realtime ----

pub(crate) fn openai_url(cfg: &LiveConfig) -> Result<Url> {
    let mut url = Url::parse(pick(&cfg.base_url, REALTIME_URL))
        .map_err(|_| Error::Config("Bad Realtime URL.".into()))?;
    if !secure_or_local(&url) {
        return Err(Error::Config(
            "The Realtime URL must start with wss://.".into(),
        ));
    }
    url.query_pairs_mut()
        .append_pair("model", pick(&cfg.model, REALTIME_MODEL));
    Ok(url)
}

pub(crate) fn openai_setup(cfg: &LiveConfig) -> Value {
    let mut audio = json!({"input": {
        "format": {"type": "audio/pcm", "rate": OPENAI_RATE},
        "turn_detection": {"type": "server_vad", "silence_duration_ms": 270, "prefix_padding_ms": 300,
            "create_response": false}}});
    if cfg.audio_out {
        audio["output"] = json!({"format": {"type": "audio/pcm", "rate": OPENAI_RATE}});
    }
    json!({"type": "session.update", "session": {
        "type": "realtime",
        "output_modalities": if cfg.audio_out { ["audio"] } else { ["text"] },
        "instructions": cfg.instructions,
        "tools": cfg.tools.iter().map(|t| json!({"type": "function", "name": t.name,
            "description": t.description, "parameters": t.parameters})).collect::<Vec<_>>(),
        "audio": audio}})
}

fn openai_item(item: Value) -> Value {
    json!({"type": "conversation.item.create", "item": item})
}

pub(crate) fn openai_encode(i: &LiveInput) -> Vec<Value> {
    let respond = json!({"type": "response.create"});
    match i {
        LiveInput::Audio(b) => {
            vec![json!({"type": "input_audio_buffer.append", "audio": B64.encode(b)})]
        }
        LiveInput::Frame(b) => vec![openai_item(
            json!({"type": "message", "role": "user", "content": [
            {"type": "input_image", "image_url": format!("data:image/jpeg;base64,{}", jpeg_b64(b))}]}),
        )],
        LiveInput::Text(t) => vec![
            openai_item(
                json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": t}]}),
            ),
            respond,
        ],
        LiveInput::ToolResult { id, output, .. } => {
            vec![
                openai_item(
                    json!({"type": "function_call_output", "call_id": id, "output": output}),
                ),
                respond,
            ]
        }
        LiveInput::Cancel => vec![json!({"type": "response.cancel"})],
        LiveInput::ToolReply {
            id,
            output,
            frame,
            last,
            ..
        } => {
            let mut out = vec![openai_item(
                json!({"type": "function_call_output", "call_id": id, "output": output}),
            )];
            if let Some(f) = frame {
                out.extend(openai_encode(&LiveInput::Frame(f.clone())));
            }
            if *last {
                out.push(respond);
            }
            out
        }
        LiveInput::Respond => vec![respond],
    }
}

pub(crate) fn openai_decode(e: &Value) -> Vec<LiveEvent> {
    let s = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or_default();
    match s("type") {
        "response.output_audio.delta" => B64
            .decode(s("delta"))
            .map(|b| vec![LiveEvent::AudioDelta(b)])
            .unwrap_or_default(),
        "response.output_text.delta" | "response.output_audio_transcript.delta" => {
            vec![LiveEvent::TextDelta(s("delta").to_string())]
        }
        "input_audio_buffer.speech_started" => {
            vec![LiveEvent::Interrupted, LiveEvent::SpeechStarted]
        }
        "input_audio_buffer.committed" => vec![LiveEvent::SpeechStopped],
        "response.done" => {
            let status = e
                .pointer("/response/status")
                .and_then(Value::as_str)
                .unwrap_or("completed");
            match status {
                "cancelled" => return vec![LiveEvent::Interrupted],
                "completed" => {}
                _ => return vec![LiveEvent::Error("The Realtime response failed.".into())],
            }
            let mut out: Vec<LiveEvent> = e
                .pointer("/response/output")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|i| i.get("type").and_then(Value::as_str) == Some("function_call"))
                .map(|c| {
                    let args = c.get("arguments").and_then(Value::as_str).unwrap_or("{}");
                    match serde_json::from_str::<Value>(args) {
                        Ok(arguments) => LiveEvent::ToolCall(ToolCall {
                            id: c
                                .get("call_id")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .into(),
                            name: c
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .into(),
                            arguments,
                            extra: None,
                        }),
                        Err(_) => LiveEvent::Error(
                            "OpenAI sent tool arguments that Glint cannot read.".into(),
                        ),
                    }
                })
                .collect();
            if out.is_empty() {
                out.push(LiveEvent::TurnDone);
            }
            out
        }
        "error" => {
            // Both are harmless races between a cancel or a reply and the server.
            if matches!(
                e.pointer("/error/code").and_then(Value::as_str),
                Some("response_cancel_not_active" | "conversation_already_has_active_response")
            ) {
                vec![]
            } else {
                vec![LiveEvent::Error(
                    "OpenAI Realtime returned an error.".into(),
                )]
            }
        }
        _ => vec![],
    }
}

/// Model for an OpenAI Realtime session when the config names none.
fn realtime_override(read: impl Fn(&str) -> Option<String>) -> Option<String> {
    read("GLINT_MODEL").filter(|v| !v.trim().is_empty())
}

// ---- OpenRouter Realtime (Gemini Live) ----

fn router_url(cfg: &LiveConfig) -> Result<Url> {
    let mut url = Url::parse(pick(&cfg.base_url, ROUTER_LIVE_URL))
        .map_err(|_| Error::Config("Bad OpenRouter live URL.".into()))?;
    if !secure_or_local(&url) {
        return Err(Error::Config(
            "The OpenRouter live URL must start with wss://.".into(),
        ));
    }
    url.query_pairs_mut()
        .append_pair("model", pick(&cfg.model, ROUTER_LIVE_MODEL));
    Ok(url)
}

fn router_setup(cfg: &LiveConfig) -> Value {
    let mut s = openai_setup(cfg);
    s["session"]["audio"] = json!({"input": {
        "format": {"type": "audio/pcm", "rate": OPENAI_RATE},
        "turn_detection": {"type": "server_vad", "silence_duration_ms": 260}}});
    s
}

/// No speech events: they would make the app send its own frame and reply request.
fn router_decode(e: &Value) -> Vec<LiveEvent> {
    let mut out = openai_decode(e);
    out.retain(|e| !matches!(e, LiveEvent::SpeechStarted | LiveEvent::SpeechStopped));
    out
}

// ---- Gemini Live ----

pub(crate) fn gemini_url(cfg: &LiveConfig) -> Result<Url> {
    let mut url = Url::parse(pick(&cfg.base_url, GEMINI_LIVE_URL))
        .map_err(|_| Error::Config("Bad Gemini Live URL.".into()))?;
    if !secure_or_local(&url) {
        return Err(Error::Config(
            "The Gemini Live URL must start with wss://.".into(),
        ));
    }
    url.query_pairs_mut().append_pair("key", &cfg.api_key);
    Ok(url)
}

pub(crate) fn gemini_setup(cfg: &LiveConfig) -> Value {
    let mut s = json!({"setup": {
        "model": format!("models/{}", pick(&cfg.model, GEMINI_LIVE_MODEL)),
        "generationConfig": {"responseModalities": [if cfg.audio_out { "AUDIO" } else { "TEXT" }]},
        "systemInstruction": {"parts": [{"text": cfg.instructions}]},
        "inputAudioTranscription": {},
        "realtimeInputConfig": {"automaticActivityDetection": {"silenceDurationMs": 260}},
        "contextWindowCompression": {"slidingWindow": {}}}});
    if cfg.audio_out {
        s["setup"]["outputAudioTranscription"] = json!({});
    }
    if !cfg.tools.is_empty() {
        s["setup"]["tools"] = json!([{"functionDeclarations": cfg.tools.iter().map(|t| json!({
            "name": t.name, "description": t.description,
            "parametersJsonSchema": t.parameters, "behavior": "NON_BLOCKING"})).collect::<Vec<_>>()}]);
    }
    s
}

pub(crate) fn gemini_encode(i: &LiveInput) -> Vec<Value> {
    match i {
        LiveInput::Audio(b) => vec![json!({"realtimeInput": {"audio": {
            "mimeType": format!("audio/pcm;rate={GEMINI_IN_RATE}"), "data": B64.encode(b)}}})],
        LiveInput::Frame(b) => vec![
            json!({"realtimeInput": {"video": {"mimeType": "image/jpeg", "data": jpeg_b64(b)}}}),
        ],
        LiveInput::Text(t) => vec![json!({"clientContent": {
            "turns": [{"role": "user", "parts": [{"text": t}]}], "turnComplete": true}})],
        LiveInput::ToolResult { id, name, output } => {
            vec![json!({"toolResponse": {"functionResponses": [
            {"id": id, "name": name, "response": {"output": output}}]}})]
        }
        // Gemini has no cancel message. Speaking over the reply interrupts it.
        LiveInput::Cancel | LiveInput::Respond => vec![],
        LiveInput::ToolReply {
            id,
            name,
            output,
            frame,
            ..
        } => {
            let mut r = json!({"id": id, "name": name, "response": {"output": output}});
            if let Some(f) = frame {
                r["parts"] =
                    json!([{"inlineData": {"mimeType": "image/jpeg", "data": jpeg_b64(f)}}]);
            }
            vec![json!({"toolResponse": {"functionResponses": [r]}})]
        }
    }
}

pub(crate) fn gemini_decode(e: &Value) -> Vec<LiveEvent> {
    let mut out = vec![];
    if let Some(c) = e.get("serverContent") {
        for p in c
            .pointer("/modelTurn/parts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(Ok(b)) = p
                .pointer("/inlineData/data")
                .and_then(Value::as_str)
                .map(|d| B64.decode(d))
            {
                out.push(LiveEvent::AudioDelta(b));
            }
            if let Some(t) = p
                .get("text")
                .and_then(Value::as_str)
                .filter(|_| p.get("thought").is_none())
            {
                out.push(LiveEvent::TextDelta(t.into()));
            }
        }
        if let Some(t) = c
            .pointer("/outputTranscription/text")
            .and_then(Value::as_str)
        {
            out.push(LiveEvent::TextDelta(t.into()));
        }
        if c.get("interrupted").and_then(Value::as_bool) == Some(true) {
            out.push(LiveEvent::Interrupted);
        }
        if c.get("turnComplete").and_then(Value::as_bool) == Some(true) {
            out.push(LiveEvent::TurnDone);
        }
    }
    for f in e
        .pointer("/toolCall/functionCalls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        out.push(LiveEvent::ToolCall(ToolCall {
            id: f
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .into(),
            name: f
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .into(),
            arguments: f.get("args").cloned().unwrap_or_else(|| json!({})),
            extra: None,
        }));
    }
    if e.get("goAway").is_some() {
        out.push(LiveEvent::Error(
            "The Gemini Live session is ending. Reconnect.".into(),
        ));
    }
    if e.get("error").is_some() {
        out.push(LiveEvent::Error("Gemini Live returned an error.".into()));
    }
    out
}

// ---- shared runtime ----

pub(crate) type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn open(url: Url, bearer: Option<&str>, title: Option<&'static str>) -> Result<Socket> {
    let mut req = url
        .as_str()
        .into_client_request()
        .map_err(|_| Error::Config("Bad live URL.".into()))?;
    if let Some(key) = bearer {
        let v = format!("Bearer {key}")
            .parse()
            .map_err(|_| Error::Config("The API key has invalid characters.".into()))?;
        req.headers_mut().insert("Authorization", v);
    }
    if let Some(t) = title {
        req.headers_mut()
            .insert("X-Title", HeaderValue::from_static(t));
    }
    // Errors can quote the URL, which holds a key for Gemini. Show a fixed message.
    let connect = tokio_tungstenite::connect_async(req);
    match tokio::time::timeout(Duration::from_secs(10), connect).await {
        Ok(Ok((ws, _))) => Ok(ws),
        Ok(Err(tokio_tungstenite::tungstenite::Error::Http(r))) => {
            let status = r.status().as_u16();
            let text = match status {
                401 | 403 => "The key was refused for this live model.".into(),
                402 => "The OpenRouter account has no credit left.".into(),
                429 => "Too many requests or quota used up. Wait, then retry.".into(),
                s => format!("The live connection was refused ({s})."),
            };
            Err(Error::Status(status, text))
        }
        Ok(Err(_)) => Err(Error::Http(
            "Glint could not open the live connection. Are you online?".into(),
        )),
        Err(_) => Err(Error::Http(
            "The live connection timed out. Try again.".into(),
        )),
    }
}

pub(crate) fn parse_frame(m: &Ws) -> Option<Value> {
    match m {
        Ws::Text(t) => serde_json::from_str(t.as_str()).ok(),
        // Gemini Live sends JSON in binary frames.
        Ws::Binary(b) => serde_json::from_slice(b).ok(),
        _ => None,
    }
}

async fn run(
    mut ws: Socket,
    wire: Wire,
    mut rx: mpsc::Receiver<LiveInput>,
    tx: mpsc::Sender<LiveEvent>,
) {
    loop {
        tokio::select! {
            input = rx.recv() => {
                let Some(input) = input else { break };
                let msgs = match wire {
                    Wire::OpenAi | Wire::Router => openai_encode(&input),
                    Wire::Gemini => gemini_encode(&input),
                };
                for m in msgs {
                    if ws.send(Ws::text(m.to_string())).await.is_err() {
                        let _ = tx.send(LiveEvent::Error("The session closed. Start it again.".into())).await;
                        return;
                    }
                }
            }
            frame = ws.next() => match frame {
                Some(Ok(Ws::Close(_))) | None => {
                    let _ = tx.send(LiveEvent::Error("The session closed. Start it again.".into())).await;
                    return;
                }
                Some(Err(_)) => {
                    let _ = tx.send(LiveEvent::Error("The live connection dropped.".into())).await;
                    return;
                }
                Some(Ok(m)) => {
                    let Some(v) = parse_frame(&m) else { continue };
                    let events = match wire {
                        Wire::OpenAi => openai_decode(&v),
                        Wire::Gemini => gemini_decode(&v),
                        Wire::Router => router_decode(&v),
                    };
                    for e in events {
                        if tx.send(e).await.is_err() { return; }
                    }
                }
            }
        }
    }
    let _ = ws.close(None).await;
}

fn start(ws: Socket, wire: Wire, input_rate: u32, output_rate: u32) -> LiveSession {
    let (in_tx, in_rx) = mpsc::channel(256);
    let (ev_tx, ev_rx) = mpsc::channel(256);
    tokio::spawn(run(ws, wire, in_rx, ev_tx));
    LiveSession {
        input: in_tx,
        events: ev_rx,
        input_rate,
        output_rate,
    }
}

/// Open an OpenAI Realtime session. Dropping `input` closes it.
pub async fn connect_openai_realtime(cfg: &LiveConfig) -> Result<LiveSession> {
    if cfg.api_key.is_empty() {
        return Err(Error::Config("Add an OpenAI API key in Settings.".into()));
    }
    let mut cfg = cfg.clone();
    if cfg.model.is_empty() {
        cfg.model = realtime_override(|k| std::env::var(k).ok()).unwrap_or_default();
    }
    let cfg = &cfg;
    let mut ws = open(openai_url(cfg)?, Some(&cfg.api_key), None).await?;
    ws.send(Ws::text(openai_setup(cfg).to_string()))
        .await
        .map_err(|_| Error::Http("The live connection failed.".into()))?;
    Ok(start(ws, Wire::OpenAi, OPENAI_RATE, OPENAI_RATE))
}

/// Open a Gemini Live session. Waits for the server setup reply first.
pub async fn connect_gemini_live(cfg: &LiveConfig) -> Result<LiveSession> {
    if cfg.api_key.is_empty() {
        return Err(Error::Config("Add a Gemini API key in Settings.".into()));
    }
    let mut ws = open(gemini_url(cfg)?, None, None).await?;
    ws.send(Ws::text(gemini_setup(cfg).to_string()))
        .await
        .map_err(|_| Error::Http("The live connection failed.".into()))?;
    if wait_for(&mut ws, |v| v.get("setupComplete").is_some()).await {
        Ok(start(ws, Wire::Gemini, GEMINI_IN_RATE, GEMINI_OUT_RATE))
    } else {
        Err(Error::Http(
            "Gemini Live did not accept the setup. Check the model and key.".into(),
        ))
    }
}

/// Read until a message matches. False on an error message, a close or after 10 s.
async fn wait_for(ws: &mut Socket, want: impl Fn(&Value) -> bool) -> bool {
    let found = async {
        while let Some(Ok(m)) = ws.next().await {
            let Some(v) = parse_frame(&m) else { continue };
            if want(&v) {
                return true;
            }
            if v.get("error").is_some() {
                return false;
            }
        }
        false
    };
    tokio::time::timeout(Duration::from_secs(10), found)
        .await
        .unwrap_or(false)
}

/// Open Gemini Live through OpenRouter. The key goes in a header, never in the URL.
pub async fn connect_router_live(cfg: &LiveConfig) -> Result<LiveSession> {
    if cfg.api_key.is_empty() {
        return Err(Error::Config(
            "OpenRouter has no key yet. Save one in Settings.".into(),
        ));
    }
    let mut ws = open(router_url(cfg)?, Some(&cfg.api_key), Some("Glint")).await?;
    let refused =
        || Error::Http("OpenRouter did not accept the live setup. Check the model and key.".into());
    if !wait_for(&mut ws, |v| v["type"] == "session.created").await {
        return Err(refused());
    }
    ws.send(Ws::text(router_setup(cfg).to_string()))
        .await
        .map_err(|_| Error::Http("The live connection failed.".into()))?;
    if !wait_for(&mut ws, |v| v["type"] == "session.updated").await {
        return Err(refused());
    }
    Ok(start(ws, Wire::Router, OPENAI_RATE, OPENAI_RATE))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> LiveConfig {
        LiveConfig {
            api_key: "k".into(),
            instructions: "i".into(),
            audio_out: true,
            ..Default::default()
        }
    }

    #[test]
    fn openai_setup_and_url() {
        let c = cfg();
        assert_eq!(
            openai_url(&c).unwrap().as_str(),
            "wss://api.openai.com/v1/realtime?model=gpt-realtime-2.1"
        );
        let s = openai_setup(&c);
        assert_eq!(s["session"]["output_modalities"][0], "audio");
        assert_eq!(s["session"]["audio"]["input"]["format"]["rate"], 24000);
        assert!(
            openai_url(&LiveConfig {
                base_url: "ws://x".into(),
                ..cfg()
            })
            .is_err()
        );
    }

    #[test]
    fn tool_reply_carries_the_frame() {
        let reply = LiveInput::ToolReply {
            id: "c".into(),
            name: "n".into(),
            output: "o".into(),
            frame: Some(vec![1, 2, 3]),
            last: true,
        };
        let g = gemini_encode(&reply);
        let part = &g[0]["toolResponse"]["functionResponses"][0]["parts"][0];
        assert_eq!(part["inlineData"]["data"], "AQID");
        let o = openai_encode(&reply);
        assert_eq!(o.len(), 3);
        assert_eq!(o[2]["type"], "response.create");
        let committed = json!({"type": "input_audio_buffer.committed"});
        assert_eq!(openai_decode(&committed), vec![LiveEvent::SpeechStopped]);
    }

    #[test]
    fn model_override_order() {
        let named = |k: &str| Some(format!("{k}-m"));
        assert_eq!(realtime_override(named).as_deref(), Some("GLINT_MODEL-m"));
        assert_eq!(realtime_override(|_| Some(" ".into())), None);
    }

    #[test]
    fn router_defaults() {
        assert_eq!(
            router_url(&cfg()).unwrap().as_str(),
            "wss://openrouter.ai/api/alpha/realtime?model=google%2Fgemini-3.8-live"
        );
        let input = &router_setup(&cfg())["session"]["audio"]["input"];
        assert!(input["turn_detection"].get("create_response").is_none());
    }

    #[test]
    fn openai_events() {
        let call = json!({"type": "response.done", "response": {"status": "completed", "output": [
            {"type": "function_call", "call_id": "c1", "name": "desktop", "arguments": "{\"a\":1}"}]}});
        assert!(
            matches!(&openai_decode(&call)[0], LiveEvent::ToolCall(t) if t.id == "c1" && t.arguments["a"] == 1)
        );
        let done =
            json!({"type": "response.done", "response": {"status": "completed", "output": []}});
        assert_eq!(openai_decode(&done), vec![LiveEvent::TurnDone]);
        let audio = json!({"type": "response.output_audio.delta", "delta": "AQID"});
        assert_eq!(
            openai_decode(&audio),
            vec![LiveEvent::AudioDelta(vec![1, 2, 3])]
        );
        assert_eq!(
            openai_encode(&LiveInput::Audio(vec![1, 2, 3]))[0]["audio"],
            "AQID"
        );
    }

    #[test]
    fn gemini_setup_and_events() {
        let mut c = cfg();
        c.tools.push(Tool {
            name: "desktop".into(),
            description: "d".into(),
            parameters: json!({}),
        });
        let s = gemini_setup(&c);
        assert_eq!(s["setup"]["model"], "models/gemini-4-live");
        assert_eq!(
            s["setup"]["tools"][0]["functionDeclarations"][0]["name"],
            "desktop"
        );
        assert!(gemini_url(&c).unwrap().as_str().ends_with("?key=k"));
        let ev = gemini_decode(
            &json!({"serverContent": {"turnComplete": true}, "toolCall": {"functionCalls": [
            {"id": "x", "name": "desktop", "args": {"b": 2}}]}}),
        );
        assert_eq!(ev.len(), 2);
        assert_eq!(
            gemini_encode(&LiveInput::Audio(vec![0]))[0]["realtimeInput"]["audio"]["mimeType"],
            "audio/pcm;rate=16000"
        );
    }
}
