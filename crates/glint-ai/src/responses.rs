//! OpenAI Responses API (`/v1/responses`) with SSE streaming, vision and function tools.
//! Current OpenAI models call tools only through this API, so provider id `openai` uses it.
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use futures_util::stream::BoxStream;
use serde_json::{Value, json};

use crate::compat::{merge_objects, with_auth};
use crate::defaults::REQUEST_TIMEOUT_SECS;
use crate::error::{Error, Result, status_error};
use crate::stream::{Step, from_events, sse_stream};
use crate::types::{ChatEvent, ChatRequest, Message, Provider, ProviderId, Role, ToolCall};
use crate::url_check::normalize_base_url;

/// Settings for the Responses endpoint.
pub struct ResponsesParams {
    pub base_url: String,
    pub model: String,
    pub key: Option<String>,
    pub extra_headers: Vec<(String, String)>,
    /// JSON object merged into the request body (for example `reasoning`).
    pub extra_body: Value,
}

pub struct OpenAiResponses {
    http: reqwest::Client,
    url: String,
    model: String,
    headers: Vec<(String, String)>,
    extra_body: Value,
}

impl OpenAiResponses {
    pub fn new(p: ResponsesParams) -> Result<Self> {
        let root = normalize_base_url(&p.base_url)?;
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none()) // never forward the key
            .connect_timeout(Duration::from_secs(15))
            .build()?;
        Ok(Self {
            http,
            url: format!("{root}/responses"),
            model: p.model,
            headers: with_auth(p.extra_headers, p.key, None),
            extra_body: p.extra_body,
        })
    }
}

fn image_item(jpeg: &[u8]) -> Value {
    json!({"type": "input_image", "image_url": format!("data:image/jpeg;base64,{}", B64.encode(jpeg))})
}

fn user_item(m: &Message) -> Value {
    if m.images.is_empty() {
        return json!({"role": "user", "content": m.text});
    }
    let mut parts = vec![json!({"type": "input_text", "text": m.text})];
    parts.extend(m.images.iter().map(|i| image_item(i)));
    json!({"role": "user", "content": parts})
}

/// Translate history into Responses `input` items. System messages go to `instructions`.
pub(crate) fn input_items(messages: &[Message]) -> Vec<Value> {
    let mut out = vec![];
    for m in messages {
        match m.role {
            Role::System => {}
            Role::User => out.push(user_item(m)),
            Role::Tool => {
                out.push(json!({"type": "function_call_output", "call_id": m.tool_call_id, "output": m.text}));
                if !m.images.is_empty() {
                    // function_call_output carries text only, so the new screen follows as a user turn.
                    out.push(user_item(&Message {
                        text: String::new(),
                        ..m.clone()
                    }));
                }
            }
            Role::Assistant => {
                // Replay the original output items, including encrypted reasoning, in order.
                let replay = m
                    .tool_calls
                    .iter()
                    .find_map(|c| c.extra.as_ref()?.get("responsesOutput")?.as_array());
                if let Some(items) = replay {
                    out.extend(items.iter().cloned());
                    continue;
                }
                if !m.text.is_empty() {
                    out.push(json!({"role": "assistant", "content": m.text}));
                }
                out.extend(m.tool_calls.iter().map(|c| {
                    json!({"type": "function_call", "call_id": c.id, "name": c.name, "arguments": c.arguments.to_string()})
                }));
            }
        }
    }
    out
}

pub(crate) fn build_body(model: &str, req: &ChatRequest, extra: &Value) -> Value {
    let system: Vec<&str> = req
        .messages
        .iter()
        .filter(|m| m.role == Role::System)
        .map(|m| m.text.as_str())
        .collect();
    let mut body = json!({
        "model": model,
        "stream": true,
        // Ask OpenAI not to keep the screenshots and replies. Encrypted reasoning lets later turns replay it.
        "store": false,
        "include": ["reasoning.encrypted_content"],
        "parallel_tool_calls": true,
        "input": input_items(&req.messages),
    });
    if !system.is_empty() {
        body["instructions"] = json!(system.join("\n"));
    }
    if !req.tools.is_empty() {
        body["tools"] = req
            .tools
            .iter()
            .map(|t| {
                json!({"type": "function", "name": t.name, "description": t.description,
                "parameters": t.parameters, "strict": false})
            })
            .collect();
    }
    merge_objects(body, extra.clone())
}

fn invalid() -> Vec<ChatEvent> {
    vec![ChatEvent::Error(
        "Glint could not read the model's reply.".into(),
    )]
}

/// Turns Responses stream events into chat events.
#[derive(Default)]
pub(crate) struct ResponsesReader {
    streamed_text: bool,
}

impl ResponsesReader {
    /// Returns events and whether the reply is finished.
    pub fn feed(&mut self, ev: &Value) -> (Vec<ChatEvent>, bool) {
        match ev.get("type").and_then(Value::as_str).unwrap_or_default() {
            "response.output_text.delta" => match ev.get("delta").and_then(Value::as_str) {
                Some(d) => {
                    self.streamed_text = true;
                    (vec![ChatEvent::TextDelta(d.into())], false)
                }
                None => (invalid(), true),
            },
            "response.failed" | "response.incomplete" | "error" => (
                vec![ChatEvent::Error(
                    "The reply stopped with a model error.".into(),
                )],
                true,
            ),
            "response.completed" => {
                let n = |k: &str| ev["response"]["usage"][k].as_u64();
                let mut out = self.complete(ev.get("response"));
                if let Some((input, output)) = n("input_tokens").zip(n("output_tokens")) {
                    out.insert(0, ChatEvent::Usage { input, output });
                }
                (out, true)
            }
            _ => (vec![], false),
        }
    }

    fn complete(&self, resp: Option<&Value>) -> Vec<ChatEvent> {
        let Some(resp) =
            resp.filter(|r| r.get("status").and_then(Value::as_str) == Some("completed"))
        else {
            return invalid();
        };
        let Some(output) = resp.get("output").and_then(Value::as_array) else {
            return invalid();
        };
        let is = |i: &Value, t: &str| i.get("type").and_then(Value::as_str) == Some(t);
        let mut out = vec![];
        if !self.streamed_text {
            // Nothing streamed, so read the final message (or a refusal) instead.
            let parts = output.iter().filter(|i| is(i, "message")).flat_map(|i| {
                i.get("content")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
            });
            let text: String = parts
                .filter_map(|p| {
                    p.get("text")
                        .or_else(|| p.get("refusal"))
                        .and_then(Value::as_str)
                })
                .collect();
            if !text.is_empty() {
                out.push(ChatEvent::TextDelta(text));
            }
        }
        for (n, c) in output.iter().filter(|i| is(i, "function_call")).enumerate() {
            if c.get("status")
                .and_then(Value::as_str)
                .is_some_and(|s| s != "completed")
            {
                return invalid();
            }
            let args = c.get("arguments").and_then(Value::as_str).unwrap_or("{}");
            let arguments = if args.trim().is_empty() {
                Ok(json!({}))
            } else {
                serde_json::from_str::<Value>(args)
            };
            let name = c.get("name").and_then(Value::as_str).unwrap_or_default();
            match arguments {
                Ok(a) if a.is_object() && !name.is_empty() => {
                    out.push(ChatEvent::ToolCall(ToolCall {
                        id: c
                            .get("call_id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .into(),
                        name: name.into(),
                        arguments: a,
                        // The first call carries the whole output so the next request can replay it.
                        extra: (n == 0).then(|| json!({"responsesOutput": output})),
                    }))
                }
                _ => {
                    return vec![ChatEvent::Error(
                        "The model asked for a tool Glint does not have.".into(),
                    )];
                }
            }
        }
        out.push(ChatEvent::Done);
        out
    }
}

#[async_trait::async_trait]
impl Provider for OpenAiResponses {
    fn id(&self) -> ProviderId {
        ProviderId::Openai
    }

    fn is_local(&self) -> bool {
        crate::is_local_url(&self.url)
    }
    async fn chat(&self, req: ChatRequest) -> Result<BoxStream<'static, ChatEvent>> {
        let mut rb = self
            .http
            .post(&self.url)
            .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .json(&build_body(&self.model, &req, &self.extra_body));
        for (k, v) in &self.headers {
            rb = rb.header(k, v);
        }
        let resp = rb.send().await?;
        if !resp.status().is_success() {
            return Err(status_error("OpenAI", resp.status().as_u16()));
        }
        let is_sse = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|t| {
                t.trim_start()
                    .to_ascii_lowercase()
                    .starts_with("text/event-stream")
            });
        let mut reader = ResponsesReader::default();
        if !is_sse {
            let v: Value = resp
                .json()
                .await
                .map_err(|_| Error::Stream("Invalid response from the model.".into()))?;
            return Ok(from_events(
                reader
                    .feed(&json!({"type": "response.completed", "response": v}))
                    .0,
            ));
        }
        Ok(sse_stream(resp, move |data| {
            match serde_json::from_str::<Value>(data) {
                Ok(v) => {
                    let (events, stop) = reader.feed(&v);
                    Step { events, stop }
                }
                Err(_) => Step {
                    events: invalid(),
                    stop: true,
                },
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Tool;

    fn completed(output: Value) -> Value {
        json!({"type": "response.completed", "response": {"status": "completed", "output": output}})
    }

    #[test]
    fn body_maps_history() {
        let mut a = Message::assistant("");
        a.tool_calls.push(ToolCall {
            id: "c1".into(),
            name: "desktop".into(),
            arguments: json!({"x": 1}),
            extra: None,
        });
        let req = ChatRequest {
            messages: vec![
                Message::system("s"),
                Message::user("hi").with_image(vec![1, 2, 3]),
                a,
                Message::tool("c1", "ok"),
            ],
            tools: vec![Tool {
                name: "desktop".into(),
                description: "d".into(),
                parameters: json!({"type": "object"}),
            }],
            schema: None,
        };
        let b = build_body("m", &req, &json!({"reasoning": {"effort": "low"}}));
        assert_eq!(b["instructions"], "s");
        assert_eq!(b["store"], false);
        assert_eq!(b["reasoning"]["effort"], "low");
        assert_eq!(
            b["input"][0]["content"][1]["image_url"],
            "data:image/jpeg;base64,AQID"
        );
        assert_eq!(b["input"][1]["type"], "function_call");
        assert_eq!(b["input"][1]["arguments"], "{\"x\":1}");
        assert_eq!(b["input"][2]["call_id"], "c1");
        assert_eq!(b["tools"][0]["name"], "desktop");
    }

    #[test]
    fn replays_original_output() {
        let mut r = ResponsesReader::default();
        let out = json!([{"type": "reasoning", "id": "r1"}, {"type": "function_call", "call_id": "c1", "name": "desktop", "arguments": "{}"}]);
        let (ev, done) = r.feed(&completed(out));
        assert!(done);
        let ChatEvent::ToolCall(call) = ev[0].clone() else {
            panic!("{ev:?}")
        };
        let mut a = Message::assistant("");
        a.tool_calls.push(call);
        let items = input_items(&[a]);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["type"], "reasoning");
    }

    #[test]
    fn streams_text_and_refusal() {
        let mut r = ResponsesReader::default();
        assert_eq!(
            r.feed(&json!({"type": "response.output_text.delta", "delta": "Hi"})),
            (vec![ChatEvent::TextDelta("Hi".into())], false)
        );
        let (ev, done) = r.feed(&completed(json!([])));
        assert_eq!((ev, done), (vec![ChatEvent::Done], true));
        let mut r = ResponsesReader::default();
        let out = json!([{"type": "message", "content": [{"type": "refusal", "refusal": "no"}]}]);
        assert_eq!(
            r.feed(&completed(out)).0[0],
            ChatEvent::TextDelta("no".into())
        );
    }

    #[test]
    fn failures_and_bad_arguments() {
        let mut r = ResponsesReader::default();
        assert!(matches!(
            r.feed(&json!({"type": "response.failed"})).0[0],
            ChatEvent::Error(_)
        ));
        let bad =
            json!([{"type": "function_call", "call_id": "c", "name": "d", "arguments": "{broken"}]);
        assert!(matches!(r.feed(&completed(bad)).0[0], ChatEvent::Error(_)));
        assert!(matches!(
            r.feed(&json!({"type": "response.completed", "response": {"status": "incomplete"}}))
                .0[0],
            ChatEvent::Error(_)
        ));
    }
}
