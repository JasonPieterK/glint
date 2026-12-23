//! Gemini native `streamGenerateContent` with vision and tools.
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use futures_util::stream::BoxStream;
use serde_json::{Value, json};

use crate::compat::merge_objects;
use crate::defaults::REQUEST_TIMEOUT_SECS;
use crate::error::{Result, status_error};
use crate::stream::{Step, sse_stream};
use crate::types::{ChatEvent, ChatRequest, Provider, ProviderId, Role, ToolCall};
use crate::url_check::normalize_base_url;

pub struct GeminiParams {
    pub base_url: String,
    pub model: String,
    pub key: String,
    /// JSON object merged into the request body (for example `generationConfig`).
    pub extra_body: Value,
}

pub struct Gemini {
    http: reqwest::Client,
    url: String,
    key: String,
    extra_body: Value,
}

impl Gemini {
    pub fn new(p: GeminiParams) -> Result<Self> {
        let root = normalize_base_url(&p.base_url)?;
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .build()?;
        // The key goes in a header, never in the URL.
        Ok(Self {
            http,
            url: format!("{root}/models/{}:streamGenerateContent?alt=sse", p.model),
            key: p.key,
            extra_body: p.extra_body,
        })
    }
}

fn parts_of(m: &crate::types::Message) -> Vec<Value> {
    let mut parts = vec![];
    if !m.text.is_empty() {
        parts.push(json!({"text": m.text}));
    }
    for i in &m.images {
        parts.push(json!({"inlineData": {"mimeType": "image/jpeg", "data": B64.encode(i)}}));
    }
    for c in &m.tool_calls {
        let mut p = json!({"functionCall": {"name": c.name, "args": c.arguments, "id": c.id}});
        if let Some(sig) = c.extra.as_ref().and_then(|x| x.get("thoughtSignature")) {
            p["thoughtSignature"] = sig.clone();
        }
        parts.push(p);
    }
    parts
}

pub(crate) fn build_body(req: &ChatRequest, extra: &Value) -> Value {
    let mut contents: Vec<Value> = vec![];
    let mut system = vec![];
    for (i, m) in req.messages.iter().enumerate() {
        match m.role {
            Role::System => system.push(json!({"text": m.text})),
            Role::User => contents.push(json!({"role": "user", "parts": parts_of(m)})),
            Role::Assistant => contents.push(json!({"role": "model", "parts": parts_of(m)})),
            Role::Tool => {
                // Gemini wants the function name, so find the call this answers.
                let id = m.tool_call_id.as_deref().unwrap_or_default();
                let name = req.messages[..i]
                    .iter()
                    .flat_map(|p| &p.tool_calls)
                    .find(|c| c.id == id)
                    .map_or("", |c| c.name.as_str());
                let mut parts = vec![
                    json!({"functionResponse": {"name": name, "id": id, "response": {"output": m.text}}}),
                ];
                parts.extend(m.images.iter().map(
                    |i| json!({"inlineData": {"mimeType": "image/jpeg", "data": B64.encode(i)}}),
                ));
                // Answers to one model turn share one user content.
                match contents.last_mut() {
                    Some(last)
                        if last["role"] == "user"
                            && last["parts"][0].get("functionResponse").is_some() =>
                    {
                        last["parts"].as_array_mut().unwrap().extend(parts);
                    }
                    _ => contents.push(json!({"role": "user", "parts": parts})),
                }
            }
        }
    }
    let mut body = json!({"contents": contents});
    if !system.is_empty() {
        body["systemInstruction"] = json!({"parts": system});
    }
    if !req.tools.is_empty() {
        body["tools"] = json!([{"functionDeclarations": req.tools.iter().map(|t| json!({
            "name": t.name, "description": t.description, "parametersJsonSchema": t.parameters})).collect::<Vec<_>>()}]);
    }
    merge_objects(body, extra.clone())
}

/// Turns streamed Gemini chunks into events.
#[derive(Default)]
pub(crate) struct GeminiReader {
    calls: u32,
}

impl GeminiReader {
    /// Returns events and whether the reply is finished.
    pub fn feed(&mut self, v: &Value) -> (Vec<ChatEvent>, bool) {
        if v.get("error").is_some() || v.pointer("/promptFeedback/blockReason").is_some() {
            return (
                vec![ChatEvent::Error(
                    "The reply stopped with a model error.".into(),
                )],
                true,
            );
        }
        let cand = v.pointer("/candidates/0");
        let mut out = vec![];
        for part in cand
            .and_then(|c| c.pointer("/content/parts"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if part.get("thought").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            if let Some(t) = part
                .get("text")
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
            {
                out.push(ChatEvent::TextDelta(t.into()));
            }
            if let Some(f) = part.get("functionCall") {
                self.calls += 1;
                out.push(ChatEvent::ToolCall(ToolCall {
                    id: f
                        .get("id")
                        .and_then(Value::as_str)
                        .map_or_else(|| format!("call_{}", self.calls), String::from),
                    name: f
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .into(),
                    arguments: f.get("args").cloned().unwrap_or_else(|| json!({})),
                    extra: part
                        .get("thoughtSignature")
                        .map(|s| json!({"thoughtSignature": s})),
                }));
            }
        }
        let done = cand
            .and_then(|c| c.get("finishReason"))
            .is_some_and(|f| !f.is_null());
        if done {
            let n = |k: &str| v["usageMetadata"][k].as_u64();
            if let Some(input) = n("promptTokenCount") {
                // Thinking tokens are billed as output.
                let output =
                    n("candidatesTokenCount").unwrap_or(0) + n("thoughtsTokenCount").unwrap_or(0);
                out.push(ChatEvent::Usage { input, output });
            }
            out.push(ChatEvent::Done);
        }
        (out, done)
    }
}

#[async_trait::async_trait]
impl Provider for Gemini {
    fn id(&self) -> ProviderId {
        ProviderId::Gemini
    }

    fn is_local(&self) -> bool {
        crate::is_local_url(&self.url)
    }
    async fn chat(&self, req: ChatRequest) -> Result<BoxStream<'static, ChatEvent>> {
        let resp = self
            .http
            .post(&self.url)
            .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .header("x-goog-api-key", &self.key)
            .json(&build_body(&req, &self.extra_body))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(status_error("Google", resp.status().as_u16()));
        }
        let mut reader = GeminiReader::default();
        Ok(sse_stream(resp, move |data| {
            match serde_json::from_str::<Value>(data) {
                Ok(v) => {
                    let (events, stop) = reader.feed(&v);
                    Step { events, stop }
                }
                Err(_) => Step {
                    events: vec![ChatEvent::Error(
                        "Glint could not read the model's reply.".into(),
                    )],
                    stop: true,
                },
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Message, Tool};

    #[test]
    fn body_maps_roles_tools_and_results() {
        let mut a = Message::assistant("");
        a.tool_calls.push(ToolCall {
            id: "c1".into(),
            name: "desktop".into(),
            arguments: json!({}),
            extra: Some(json!({"thoughtSignature": "sig"})),
        });
        let req = ChatRequest {
            messages: vec![
                Message::system("s"),
                Message::user("hi").with_image(vec![9]),
                a,
                Message::tool("c1", "ok"),
            ],
            tools: vec![Tool {
                name: "desktop".into(),
                description: "d".into(),
                parameters: json!({}),
            }],
            schema: None,
        };
        let b = build_body(&req, &json!({}));
        assert_eq!(b["systemInstruction"]["parts"][0]["text"], "s");
        assert_eq!(
            b["contents"][0]["parts"][1]["inlineData"]["mimeType"],
            "image/jpeg"
        );
        assert_eq!(b["contents"][1]["role"], "model");
        assert_eq!(b["contents"][1]["parts"][0]["thoughtSignature"], "sig");
        assert_eq!(
            b["contents"][2]["parts"][0]["functionResponse"]["name"],
            "desktop"
        );
        assert_eq!(b["tools"][0]["functionDeclarations"][0]["name"], "desktop");
    }

    #[test]
    fn reads_text_call_and_finish() {
        let mut r = GeminiReader::default();
        let (ev, done) = r.feed(&json!({"candidates": [{"content": {"parts": [{"text": "Hi"}, {"thought": true, "text": "hmm"}]}}]}));
        assert_eq!((ev, done), (vec![ChatEvent::TextDelta("Hi".into())], false));
        let (ev, done) = r.feed(&json!({"candidates": [{"content": {"parts": [{"functionCall": {"name": "desktop", "args": {"a": 1}}}]}, "finishReason": "STOP"}]}));
        assert!(done);
        assert!(
            matches!(&ev[0], ChatEvent::ToolCall(c) if c.id == "call_1" && c.arguments["a"] == 1)
        );
        assert_eq!(ev[1], ChatEvent::Done);
    }
}
