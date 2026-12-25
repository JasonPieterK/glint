//! OpenAI-compatible chat completions with SSE streaming, vision and tools.
//! One type serves OpenAI, OpenRouter, Vercel, DeepSeek, TrustedRouter, custom servers and llama-server.
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use futures_util::stream::BoxStream;
use serde_json::{Map, Value, json};

use crate::error::Result;
use crate::stream::{Endpoint, Reader, Refused, Step};
use crate::types::{ChatEvent, ChatRequest, Message, Provider, ProviderId, Role, ToolCall};
use crate::url_check::normalize_base_url;

/// Settings for one OpenAI-compatible endpoint.
pub struct CompatParams {
    pub id: ProviderId,
    pub label: String,
    pub base_url: String,
    /// Azure `api-version` query value.
    pub api_version: Option<String>,
    pub model: String,
    pub key: Option<String>,
    /// Header that carries the key. Default `Authorization: Bearer <key>`. Azure uses `api-key`.
    pub auth_header: Option<String>,
    pub extra_headers: Vec<(String, String)>,
    /// JSON object merged into the request body.
    pub extra_body: Value,
}

pub struct OpenAiCompat {
    id: ProviderId,
    ep: Endpoint,
    model: String,
    extra_body: Value,
    /// The server refused `stream_options`.
    plain: AtomicBool,
}

/// Full chat endpoint for a normalized root.
pub(crate) fn chat_url(root: &str, api_version: Option<&str>) -> String {
    let azure = root.ends_with(".openai.azure.com") && root.starts_with("https://");
    let path = if azure {
        "/openai/v1/chat/completions"
    } else {
        "/chat/completions"
    };
    match api_version {
        Some(v) => format!("{root}{path}?api-version={v}"),
        None => format!("{root}{path}"),
    }
}

/// Add the key header: `Authorization: Bearer <key>`, or `auth_header` when set (Azure uses `api-key`).
pub(crate) fn with_auth(
    mut headers: Vec<(String, String)>,
    key: Option<String>,
    auth_header: Option<String>,
) -> Vec<(String, String)> {
    if let Some(key) = key.filter(|k| !k.is_empty()) {
        match auth_header {
            Some(name) => headers.push((name, key)),
            None => headers.push(("Authorization".into(), format!("Bearer {key}"))),
        }
    }
    headers
}

/// Model list endpoint for a normalized root.
pub(crate) fn models_url(root: &str, api_version: Option<&str>) -> String {
    chat_url(root, api_version).replace("/chat/completions", "/models")
}

impl OpenAiCompat {
    pub fn new(p: CompatParams) -> Result<Self> {
        let root = normalize_base_url(&p.base_url)?;
        let headers = with_auth(p.extra_headers, p.key, p.auth_header);
        let url = chat_url(&root, p.api_version.as_deref());
        Ok(Self {
            id: p.id,
            ep: Endpoint::new(url, p.label, headers)?,
            model: p.model,
            extra_body: p.extra_body,
            plain: AtomicBool::new(false),
        })
    }
}

fn data_url(jpeg: &[u8]) -> String {
    format!("data:image/jpeg;base64,{}", B64.encode(jpeg))
}

fn message_json(m: &Message) -> Value {
    match m.role {
        Role::System => json!({"role": "system", "content": m.text}),
        Role::Tool => json!({"role": "tool", "tool_call_id": m.tool_call_id, "content": m.text}),
        Role::Assistant => {
            let mut v = json!({"role": "assistant", "content": if m.text.is_empty() { Value::Null } else { json!(m.text) }});
            if !m.tool_calls.is_empty() {
                v["tool_calls"] = m
                    .tool_calls
                    .iter()
                    .map(|c| {
                        let mut t = json!({"id": c.id, "type": "function",
                            "function": {"name": c.name, "arguments": c.arguments.to_string()}});
                        if let Some(x) = &c.extra {
                            t["extra_content"] = x.clone();
                        }
                        t
                    })
                    .collect();
            }
            v
        }
        Role::User if m.images.is_empty() => json!({"role": "user", "content": m.text}),
        Role::User => {
            let mut parts = vec![json!({"type": "text", "text": m.text})];
            parts.extend(
                m.images
                    .iter()
                    .map(|i| json!({"type": "image_url", "image_url": {"url": data_url(i)}})),
            );
            json!({"role": "user", "content": parts})
        }
    }
}

/// Build the request body. `extra` is a JSON object merged on top.
pub(crate) fn build_body(model: &str, req: &ChatRequest, extra: &Value) -> Value {
    let mut body = json!({
        "model": model,
        "stream": true,
        "stream_options": {"include_usage": true},
        "messages": req.messages.iter().map(message_json).collect::<Vec<_>>(),
    });
    if !req.tools.is_empty() {
        body["tools"] = req
            .tools
            .iter()
            .map(|t| {
                json!({"type": "function", "function": {
                "name": t.name, "description": t.description, "parameters": t.parameters}})
            })
            .collect();
    }
    if let Some(schema) = &req.schema {
        // llama-server and Ollama both read this.
        body["response_format"] =
            json!({"type": "json_schema", "json_schema": {"name": "reply", "schema": schema}});
        body["max_tokens"] = json!(512);
        // a pick from a list, so the most likely answer: the default of Ollama adds chance
        body["temperature"] = json!(0);
        // A thinking model would spend the reply before the JSON starts.
        if model.to_lowercase().contains("qwen3") {
            body["chat_template_kwargs"] = json!({"enable_thinking": false});
            body["reasoning_effort"] = json!("none");
        }
    }
    if let (Some(dst), Some(src)) = (body.as_object_mut(), extra.as_object()) {
        for (k, v) in src {
            dst.insert(k.clone(), v.clone());
        }
    }
    body
}

/// Turns streamed chunks into events. Tool call arguments arrive in pieces.
/// id, name, arguments, extra
type Partial = (String, String, String, Option<Value>);

#[derive(Default)]
pub(crate) struct ChunkReader {
    // index -> (id, name, arguments, extra). None once the call was sent on.
    calls: BTreeMap<u64, Option<Partial>>,
    /// The finish reason came. The token counts can follow in a later chunk.
    finished: bool,
    counted: bool,
    done: bool,
}

/// Token counts: OpenAI-style `usage`, or llama-server `timings` in the last chunk.
fn out_usage(v: &Value, out: &mut Vec<ChatEvent>) -> bool {
    let n = |p: &str| v.pointer(p).and_then(Value::as_u64);
    let cached = n("/usage/prompt_tokens_details/cached_tokens")
        .or_else(|| n("/usage/prompt_cache_hit_tokens")) // DeepSeek
        .or_else(|| n("/timings/cache_n"))
        .unwrap_or(0);
    let counts = n("/usage/prompt_tokens")
        .zip(n("/usage/completion_tokens"))
        .or_else(|| {
            let input = n("/timings/prompt_n")? + cached;
            Some((input, n("/timings/predicted_n")?))
        });
    out.extend(counts.map(|(input, output)| ChatEvent::Usage {
        input,
        cached,
        output,
    }));
    counts.is_some()
}

fn fail(msg: &str) -> Vec<ChatEvent> {
    vec![ChatEvent::Error(msg.into())]
}

impl ChunkReader {
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Send the calls that are still open. False when one is unreadable.
    fn flush(&mut self, out: &mut Vec<ChatEvent>) -> bool {
        for (id, name, args, extra) in std::mem::take(&mut self.calls).into_values().flatten() {
            let arguments = if args.trim().is_empty() {
                Ok(json!({}))
            } else {
                serde_json::from_str::<Value>(&args)
            };
            match arguments {
                Ok(a) if a.is_object() && !name.trim().is_empty() => {
                    out.push(ChatEvent::ToolCall(ToolCall {
                        id,
                        name,
                        arguments: a,
                        extra,
                    }))
                }
                _ => {
                    self.done = true;
                    out.extend(fail("The model asked for a tool Glint does not have."));
                    return false;
                }
            }
        }
        true
    }

    /// End of stream marker (`[DONE]`).
    pub fn finish(&mut self) -> Vec<ChatEvent> {
        let mut out = vec![];
        if !self.done && self.flush(&mut out) {
            self.done = true;
            out.push(ChatEvent::Done);
        }
        out
    }

    pub fn feed(&mut self, v: &Value) -> Vec<ChatEvent> {
        if v.get("error").is_some_and(|e| !e.is_null()) {
            self.done = true;
            return fail("The reply stopped with a model error.");
        }
        let mut out = vec![];
        self.counted |= out_usage(v, &mut out);
        let Some(choice) = v.get("choices").and_then(|c| c.get(0)) else {
            // usage only
            if self.finished && self.counted {
                out.extend(self.finish());
            }
            return out;
        };
        let delta = choice.get("delta");
        if let Some(text) = delta.and_then(|d| d.get("content")).and_then(Value::as_str)
            && !text.is_empty()
        {
            out.push(ChatEvent::TextDelta(text.to_string()));
        }
        for part in delta
            .and_then(|d| d.get("tool_calls"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let index = part.get("index").and_then(Value::as_u64).unwrap_or(0);
            let slot = self
                .calls
                .entry(index)
                .or_insert_with(|| Some(Default::default()));
            let Some(call) = slot else { continue };
            if let Some(id) = part.get("id").and_then(Value::as_str) {
                call.0 = id.to_string();
            }
            let f = part.get("function");
            if let Some(n) = f.and_then(|f| f.get("name")).and_then(Value::as_str) {
                call.1.push_str(n);
            }
            if let Some(a) = f.and_then(|f| f.get("arguments")).and_then(Value::as_str) {
                call.2.push_str(a);
            }
            if let Some(x) = part.get("extra_content") {
                call.3 = Some(x.clone());
            }
            // A JSON object parses only once its last brace is in, so the call is complete now.
            if !call.1.is_empty()
                && call.2.trim_end().ends_with('}')
                && let Ok(a @ Value::Object(_)) = serde_json::from_str(&call.2)
                && let Some((id, name, _, extra)) = slot.take()
            {
                out.push(ChatEvent::ToolCall(ToolCall {
                    id,
                    name,
                    arguments: a,
                    extra,
                }));
            }
        }
        if choice.get("finish_reason").is_some_and(|f| !f.is_null()) {
            self.finished = self.flush(&mut out);
        }
        if self.finished && self.counted {
            out.extend(self.finish());
        }
        out
    }
}

impl Reader for ChunkReader {
    fn data(&mut self, data: &str) -> Step {
        let events = if data.trim() == "[DONE]" {
            self.finish()
        } else {
            match serde_json::from_str::<Value>(data) {
                Ok(v) => self.feed(&v),
                Err(_) => {
                    self.done = true;
                    fail("Glint could not read the model's reply.")
                }
            }
        };
        Step {
            events,
            stop: self.is_done(),
        }
    }
    fn whole(v: &Value) -> Vec<ChatEvent> {
        whole_reply(v)
    }
    fn counting(&self) -> bool {
        self.finished
    }
}

/// Events for a reply that came back as one JSON body instead of a stream.
pub(crate) fn whole_reply(v: &Value) -> Vec<ChatEvent> {
    let Some(msg) = v
        .get("choices")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("message"))
    else {
        return fail("Invalid response from the model.");
    };
    let mut out = vec![];
    out_usage(v, &mut out);
    if let Some(t) = msg
        .get("content")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
    {
        out.push(ChatEvent::TextDelta(t.into()));
    }
    let mut reader = ChunkReader::default();
    for (i, c) in msg
        .get("tool_calls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let mut part = c.clone();
        part["index"] = json!(i);
        out.extend(reader.feed(&json!({"choices": [{"delta": {"tool_calls": [part]}}]})));
    }
    out.extend(reader.finish());
    out
}

#[async_trait::async_trait]
impl Provider for OpenAiCompat {
    fn id(&self) -> ProviderId {
        self.id
    }

    fn is_local(&self) -> bool {
        crate::is_local_url(&self.ep.url)
    }
    async fn chat(&self, req: ChatRequest) -> Result<BoxStream<'static, ChatEvent>> {
        let mut body = build_body(&self.model, &req, &self.extra_body);
        // Ollama ignores `enable_thinking` for some models. A closed thinking block does stop them:
        // 13 output tokens in place of 130 for the same answer. llama-server refuses the block.
        if body.get("chat_template_kwargs").is_some()
            && is_ollama(&self.ep.url)
            && let Some(m) = body["messages"].as_array_mut()
        {
            m.push(json!({"role": "assistant", "content": "<think>\n\n</think>\n\n"}));
        }
        let custom = self.id == ProviderId::Custom;
        if custom && self.plain.load(Relaxed) {
            drop_usage(&mut body);
        }
        match self.ep.chat::<ChunkReader>(&body).await {
            // An old custom server can refuse the request for token counts.
            Err(Refused(400 | 422, _)) if custom && drop_usage(&mut body) => {
                let reply = self.ep.chat::<ChunkReader>(&body).await?;
                self.plain.store(true, Relaxed);
                Ok(reply)
            }
            r => Ok(r?),
        }
    }
    async fn warm(&self, _: ChatRequest) {
        self.ep.warm().await;
    }
}

/// The Ollama address on this computer.
pub(crate) fn is_ollama(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| {
        u.port() == Some(11434) && matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
    })
}

fn drop_usage(body: &mut Value) -> bool {
    body.as_object_mut()
        .is_some_and(|b| b.remove("stream_options").is_some())
}

/// Merge helper for `ProviderConfig.extra_body` and defaults.
pub(crate) fn merge_objects(a: Value, b: Value) -> Value {
    let mut m: Map<String, Value> = a.as_object().cloned().unwrap_or_default();
    m.extend(b.as_object().cloned().unwrap_or_default());
    Value::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Tool;

    fn call_chunk(args: &str, finish: Option<&str>) -> Value {
        json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "c1", "function": {"name": "desktop", "arguments": args}}]},
            "finish_reason": finish}]})
    }

    #[test]
    fn body_has_image_tools_and_extra() {
        let req = ChatRequest {
            messages: vec![
                Message::system("s"),
                Message::user("hi").with_image(vec![1, 2, 3]),
            ],
            tools: vec![Tool {
                name: "desktop".into(),
                description: "d".into(),
                parameters: json!({"type": "object"}),
            }],
            schema: None,
        };
        let b = build_body("m", &req, &json!({"thinking": {"type": "disabled"}}));
        assert_eq!(b["model"], "m");
        assert_eq!(b["stream"], true);
        assert_eq!(
            b["messages"][1]["content"][1]["image_url"]["url"],
            "data:image/jpeg;base64,AQID"
        );
        assert_eq!(b["tools"][0]["function"]["name"], "desktop");
        assert_eq!(b["thinking"]["type"], "disabled");
    }

    #[test]
    fn tool_round_trip_messages() {
        let mut a = Message::assistant("");
        a.tool_calls.push(ToolCall {
            id: "c1".into(),
            name: "desktop".into(),
            arguments: json!({"x": 1}),
            extra: None,
        });
        let v = message_json(&a);
        assert!(v["content"].is_null());
        assert_eq!(v["tool_calls"][0]["function"]["arguments"], "{\"x\":1}");
        assert_eq!(
            message_json(&Message::tool("c1", "ok"))["tool_call_id"],
            "c1"
        );
    }

    #[test]
    fn streams_text_then_done() {
        let mut r = ChunkReader::default();
        assert_eq!(
            r.feed(&json!({"choices": [{"delta": {"content": "Hi"}}]})),
            vec![ChatEvent::TextDelta("Hi".into())]
        );
        assert_eq!(
            r.feed(&json!({"choices": [{"delta": {}, "finish_reason": "stop"}]})),
            vec![]
        );
        assert!(r.counting() && !r.is_done());
        let usage = json!({"choices": [], "usage": {"prompt_tokens": 9, "completion_tokens": 2,
            "prompt_tokens_details": {"cached_tokens": 5}}});
        assert_eq!(
            r.feed(&usage),
            vec![
                ChatEvent::Usage {
                    input: 9,
                    cached: 5,
                    output: 2
                },
                ChatEvent::Done
            ]
        );
        assert!(r.is_done());
    }

    #[test]
    fn joins_split_tool_arguments() {
        let mut r = ChunkReader::default();
        assert!(r.feed(&call_chunk("{\"steps\":", None)).is_empty());
        // Sent on as soon as the arguments close, before the finish reason.
        let mut ev = r.feed(&call_chunk("[]}", None));
        assert_eq!(ev.len(), 1);
        ev.extend(r.feed(&json!({"choices": [{"delta": {}, "finish_reason": "tool_calls"}], "timings": {"prompt_n": 2, "cache_n": 3, "predicted_n": 4}})));
        assert_eq!(
            ev.remove(1),
            ChatEvent::Usage {
                input: 5,
                cached: 3,
                output: 4
            }
        );
        assert_eq!(ev.len(), 2);
        match &ev[0] {
            ChatEvent::ToolCall(c) => assert_eq!(
                (c.id.as_str(), c.arguments["steps"].is_array()),
                ("c1", true)
            ),
            e => panic!("{e:?}"),
        }
        assert_eq!(ev[1], ChatEvent::Done);
    }

    #[test]
    fn bad_tool_arguments_error() {
        let mut r = ChunkReader::default();
        let ev = r.feed(&call_chunk("{broken", Some("tool_calls")));
        assert!(matches!(ev[0], ChatEvent::Error(_)));
    }

    #[test]
    fn urls() {
        assert_eq!(
            chat_url("https://api.openai.com/v1", None),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            chat_url("https://x.openai.azure.com", Some("2025-01-01")),
            "https://x.openai.azure.com/openai/v1/chat/completions?api-version=2025-01-01"
        );
    }
}
