//! OpenAI Responses API (`/v1/responses`) with SSE streaming, vision and function tools.
//! Current OpenAI models call tools only through this API, so provider id `openai` uses it.
//! `ws.rs` carries the same requests over a WebSocket. HTTP is the fallback.
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use futures_util::stream::BoxStream;
use serde_json::{Value, json};

use crate::compat::{merge_objects, with_auth};
use crate::error::Result;
use crate::stream::{Endpoint, Reader, Step};
use crate::types::{ChatEvent, ChatRequest, Message, Provider, ProviderId, Role, ToolCall};
use crate::url_check::normalize_base_url;
use crate::ws::Channel;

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
    ws: Channel,
    model: String,
    extra_body: Value,
}

impl OpenAiResponses {
    pub fn new(p: ResponsesParams) -> Result<Self> {
        let root = normalize_base_url(&p.base_url)?;
        let headers = with_auth(p.extra_headers, p.key, None);
        let ep = Endpoint::new(format!("{root}/responses"), "OpenAI".into(), headers)?;
        Ok(Self {
            ws: Channel::new(ep),
            model: p.model,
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

/// Translate history into Responses `input` items. The system message becomes a developer message:
/// the newest models put `instructions` after the input, where no cache can hold them.
pub(crate) fn input_items(messages: &[Message]) -> Vec<Value> {
    let mut out = vec![];
    for m in messages {
        match m.role {
            Role::System => out.push(
                json!({"role": "developer", "content": [{"type": "input_text", "text": m.text}]}),
            ),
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
                let replay: Vec<Value> = m
                    .tool_calls
                    .iter()
                    .filter_map(|c| c.extra.as_ref()?.get("responsesOutput")?.as_array())
                    .flatten()
                    .cloned()
                    .collect();
                if !replay.is_empty() {
                    // Text after the last call has no call to carry it.
                    let has_text = replay.iter().any(|i| i["type"] == "message");
                    out.extend(replay);
                    if !m.text.is_empty() && !has_text {
                        out.push(json!({"role": "assistant", "content": m.text}));
                    }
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

/// `gpt-5.6` and later take cache breakpoints and bill 1.25 times the input price for a cache write.
fn has_breakpoints(model: &str) -> bool {
    model
        .strip_prefix("gpt-")
        .and_then(|v| v.split('-').next()?.parse::<f32>().ok())
        .is_some_and(|v| v >= 5.6)
}

/// Mark the end of a part that later requests repeat.
fn mark(item: &mut Value) {
    if let Some(text) = item["content"].as_str().map(String::from) {
        item["content"] = json!([{"type": "input_text", "text": text}]);
    }
    item["content"][0]["prompt_cache_breakpoint"] = json!({"mode": "explicit"});
}

/// `grows`: later turns add to this request on the server. Without it each turn sends the history again
/// with the old screens removed.
pub(crate) fn build_body(model: &str, req: &ChatRequest, extra: &Value, grows: bool) -> Value {
    let mut input = input_items(&req.messages);
    let marks = has_breakpoints(model);
    if marks {
        if let Some(i) = input.first_mut().filter(|i| i["role"] == "developer") {
            mark(i);
        }
        // Old user messages have lost their screen, so they stay the same from now on.
        let old = input.len().saturating_sub(1);
        if !grows && let Some(i) = input[..old].iter_mut().rfind(|i| i["role"] == "user") {
            mark(i);
        }
    }
    let mut body = json!({
        "model": model,
        "stream": true,
        // Ask OpenAI not to keep the screenshots and replies. Encrypted reasoning lets later turns replay it.
        "store": false,
        "include": ["reasoning.encrypted_content"],
        "parallel_tool_calls": true,
        "input": input,
    });
    if marks && !grows {
        // The default also writes the newest screen to the cache, and no later request repeats it.
        body["prompt_cache_options"] = json!({"mode": "explicit"});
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
    /// Id of the response, for `previous_response_id`.
    pub id: String,
    /// Ids of the calls sent on.
    pub calls: Vec<String>,
    streamed_text: bool,
    /// Finished output items so far.
    seen: usize,
    /// Finished items that no call carries yet.
    items: Vec<Value>,
}

impl ResponsesReader {
    /// Returns events and whether the reply is finished.
    pub fn feed(&mut self, ev: &Value) -> (Vec<ChatEvent>, bool) {
        match ev.get("type").and_then(Value::as_str).unwrap_or_default() {
            "response.created" => {
                self.id = ev["response"]["id"].as_str().unwrap_or_default().into();
                (vec![], false)
            }
            "response.output_text.delta" => match ev.get("delta").and_then(Value::as_str) {
                Some(d) => {
                    self.streamed_text = true;
                    (vec![ChatEvent::TextDelta(d.into())], false)
                }
                None => (invalid(), true),
            },
            // A call runs now. The rest of the reply can still stream.
            "response.output_item.done" => {
                let out = self.item(&ev["item"]);
                let failed = matches!(out, Some(ChatEvent::Error(_)));
                (out.into_iter().collect(), failed)
            }
            "response.failed" | "response.incomplete" | "error" => (
                vec![ChatEvent::Error(
                    "The reply stopped with a model error.".into(),
                )],
                true,
            ),
            "response.completed" => (self.complete(&ev["response"]), true),
            _ => (vec![], false),
        }
    }

    /// Take one finished output item. A function call gives an event.
    fn item(&mut self, item: &Value) -> Option<ChatEvent> {
        self.seen += 1;
        self.items.push(item.clone());
        if item["type"] != "function_call" {
            return None;
        }
        if item["status"].as_str().is_some_and(|s| s != "completed") {
            return invalid().pop();
        }
        let args = item["arguments"].as_str().unwrap_or("{}");
        let arguments = if args.trim().is_empty() {
            Ok(json!({}))
        } else {
            serde_json::from_str::<Value>(args)
        };
        let name = item["name"].as_str().unwrap_or_default();
        Some(match arguments {
            Ok(a) if a.is_object() && !name.is_empty() => {
                let id = item["call_id"].as_str().unwrap_or_default().to_string();
                self.calls.push(id.clone());
                ChatEvent::ToolCall(ToolCall {
                    id,
                    name: name.into(),
                    arguments: a,
                    // Each call carries the items since the one before it, so the next request can replay all of them.
                    extra: Some(json!({"responsesOutput": std::mem::take(&mut self.items)})),
                })
            }
            _ => ChatEvent::Error("The model asked for a tool Glint does not have.".into()),
        })
    }

    fn complete(&mut self, resp: &Value) -> Vec<ChatEvent> {
        let output = match resp["output"].as_array() {
            Some(o) if resp["status"] == "completed" => o,
            _ => return invalid(),
        };
        let n = |p: &str| resp["usage"].pointer(p).and_then(Value::as_u64);
        let mut out = vec![];
        if let Some((input, output)) = n("/input_tokens").zip(n("/output_tokens")) {
            out.push(ChatEvent::Usage {
                input,
                cached: n("/input_tokens_details/cached_tokens").unwrap_or(0),
                output,
            });
        }
        if !self.streamed_text {
            // Nothing streamed, so read the final message (or a refusal) instead.
            let text: String = output
                .iter()
                .filter(|i| i["type"] == "message")
                .flat_map(|i| i["content"].as_array().into_iter().flatten())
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
        // Items that got no event of their own.
        for i in output.iter().skip(self.seen) {
            match self.item(i) {
                Some(e @ ChatEvent::Error(_)) => return vec![e],
                e => out.extend(e),
            }
        }
        out.push(ChatEvent::Done);
        out
    }
}

impl Reader for ResponsesReader {
    fn data(&mut self, data: &str) -> Step {
        let (events, stop) = match serde_json::from_str::<Value>(data) {
            Ok(v) => self.feed(&v),
            Err(_) => (invalid(), true),
        };
        Step { events, stop }
    }
    fn whole(v: &Value) -> Vec<ChatEvent> {
        Self::default().complete(v)
    }
}

#[async_trait::async_trait]
impl Provider for OpenAiResponses {
    fn id(&self) -> ProviderId {
        ProviderId::Openai
    }

    fn is_local(&self) -> bool {
        crate::is_local_url(&self.ws.ep.url)
    }
    async fn chat(&self, req: ChatRequest) -> Result<BoxStream<'static, ChatEvent>> {
        let http = build_body(&self.model, &req, &self.extra_body, false);
        let first = build_body(&self.model, &req, &self.extra_body, true);
        match self.ws.chat(req, first, &http).await {
            Some(s) => Ok(s),
            None => Ok(self.ws.ep.chat::<ResponsesReader>(&http).await?),
        }
    }
    async fn warm(&self, req: ChatRequest) {
        let body = build_body(&self.model, &req, &self.extra_body, true);
        if !self.ws.warm(req, body).await {
            self.ws.ep.warm().await;
        }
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
        let b = build_body("m", &req, &json!({"reasoning": {"effort": "low"}}), false);
        assert_eq!(b["input"][0]["role"], "developer");
        assert_eq!(b["input"][0]["content"][0]["text"], "s");
        assert!(b.get("prompt_cache_options").is_none());
        assert_eq!(b["store"], false);
        assert_eq!(b["reasoning"]["effort"], "low");
        assert_eq!(
            b["input"][1]["content"][1]["image_url"],
            "data:image/jpeg;base64,AQID"
        );
        assert_eq!(b["input"][2]["type"], "function_call");
        assert_eq!(b["input"][2]["arguments"], "{\"x\":1}");
        assert_eq!(b["input"][3]["call_id"], "c1");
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
    fn calls_go_out_early_and_replay_every_item_once() {
        let mut r = ResponsesReader::default();
        let call = |id: &str| json!({"type": "function_call", "call_id": id, "name": "click", "arguments": "{}", "status": "completed"});
        let items = [
            json!({"type": "reasoning", "id": "r1", "encrypted_content": "e1"}),
            call("c1"),
            json!({"type": "reasoning", "id": "r2", "encrypted_content": "e2"}),
            call("c2"),
        ];
        let mut a = Message::assistant("");
        for i in &items {
            let (ev, done) = r.feed(&json!({"type": "response.output_item.done", "item": i}));
            assert!(!done);
            for e in ev {
                let ChatEvent::ToolCall(c) = e else {
                    panic!("{e:?}")
                };
                a.tool_calls.push(c);
            }
        }
        assert_eq!(a.tool_calls.len(), 2);
        // The final event repeats the output. No call may run twice.
        assert_eq!(r.feed(&completed(json!(items))).0, vec![ChatEvent::Done]);
        assert_eq!(input_items(&[a]), items);
    }

    #[test]
    fn cache_marks_cover_only_what_repeats() {
        let mut call = Message::assistant("");
        call.tool_calls.push(ToolCall {
            id: "c1".into(),
            name: "click".into(),
            arguments: json!({}),
            extra: None,
        });
        let req = ChatRequest {
            messages: vec![
                Message::system("s"),
                Message::user("Goal: x"),
                call,
                Message::tool("c1", "ok"),
                Message::user("Screen now.").with_image(vec![1]),
            ],
            ..Default::default()
        };
        let b = build_body("gpt-6.1-terra", &req, &json!({}), false);
        let marked = |i: usize| b["input"][i].to_string().contains("breakpoint");
        assert_eq!(b["prompt_cache_options"]["mode"], "explicit");
        assert!(marked(0) && marked(1) && !marked(4));
        let b = build_body("gpt-6.1-terra", &req, &json!({}), true);
        assert!(b.get("prompt_cache_options").is_none());
        assert!(
            !has_breakpoints("gpt-5.5") && !has_breakpoints("gpt-4o") && has_breakpoints("gpt-7")
        );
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
