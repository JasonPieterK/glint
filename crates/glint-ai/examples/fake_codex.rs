//! A stand-in for `codex app-server --stdio`, used only by `tests/codex_fake.rs`. Speaks the same JSON-RPC lines.
use std::io::{BufRead, Write};

use serde_json::{Value, json};

fn send(v: Value) {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{v}").unwrap();
    out.flush().unwrap();
}

fn main() {
    let mut log = std::env::temp_dir();
    log.push(format!("glint-fake-codex-{}.log", std::process::id()));
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(msg) = serde_json::from_str::<Value>(&line.unwrap()) else {
            continue;
        };
        let (id, method) = (
            msg.get("id").cloned(),
            msg.get("method")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        );
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let reply = |r: Value| send(json!({"id": id, "result": r}));
        match method.as_str() {
            "initialize" => reply(json!({"userAgent": "fake"})),
            "account/read" => reply(json!({"account": {"type": "chatgpt"}})),
            "account/login/start" => {
                reply(
                    json!({"type": "chatgpt", "authUrl": "https://auth.openai.com/oauth/authorize?x=1", "loginId": "L1"}),
                );
                send(
                    json!({"method": "account/login/completed", "params": {"loginId": "L1", "success": true}}),
                );
            }
            "model/list" => reply(json!({"data": [
                {"model": "fake-vision", "inputModalities": ["text", "image", "audio"], "isDefault": true, "hidden": false,
                 "serviceTiers": [{"id": "priority", "name": "Fast"}, {"id": "other", "name": "x"}]},
                {"model": "text-only", "inputModalities": ["text"], "hidden": false}]})),
            "thread/start" => reply(json!({"thread": {"id": "t1"}})),
            "turn/start" => {
                // Report what the client sent so the test can check field names.
                let input = params["input"].to_string();
                std::fs::write(
                    &log,
                    json!({"input": input, "tier": params.get("serviceTierForTurn")}).to_string(),
                )
                .unwrap();
                reply(json!({"turn": {"id": "u1"}}));
                send(
                    json!({"method": "item/agentMessage/delta", "params": {"threadId": "t1", "turnId": "u1", "itemId": "i", "delta": "Working. "}}),
                );
                // The first turn asks for a tool. After the answer, the turn finishes.
                send(
                    json!({"id": 900, "method": "item/tool/call", "params": {"threadId": "t1", "turnId": "u1", "callId": "call-1", "tool": "desktop", "arguments": {"x": 1}}}),
                );
            }
            "turn/interrupt" => reply(json!({})),
            "" if id == Some(json!(900)) => {
                send(
                    json!({"method": "item/agentMessage/delta", "params": {"threadId": "t1", "turnId": "u1", "itemId": "i", "delta": "Done."}}),
                );
                send(
                    json!({"method": "turn/completed", "params": {"threadId": "t1", "turn": {"id": "u1", "status": "completed"}}}),
                );
            }
            _ => {}
        }
    }
}
