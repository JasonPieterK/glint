//! A stand-in for `codex app-server --stdio`, used only by `tests/codex_fake.rs`. Speaks the same JSON-RPC lines.
//! Words in the goal pick the script: `parallel`, `late`, `steps`. `report` ends with what the server saw.
//! `mark=PATH` makes that file when the turn is interrupted.
use std::collections::HashMap;
use std::io::{BufRead, Write};

use serde_json::{Value, json};

fn send(v: Value) {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{v}").unwrap();
    out.flush().unwrap();
}

#[derive(Default)]
struct Turn {
    goal: String,
    images: usize,
    calls: usize,
    /// JSON-RPC ids without an answer.
    open: Vec<Value>,
    refused: usize,
}

struct Fake {
    threads: HashMap<String, Turn>,
    started: usize,
    rpc: u64,
    bytes: usize,
    replies: usize,
    /// Images in the context, summed over all model replies.
    images_read: usize,
    interrupted: Vec<String>,
}

impl Fake {
    fn note(&self, thread: &str, method: &str, extra: Value) {
        let mut p = json!({"threadId": thread, "turnId": format!("u-{thread}")});
        p.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        send(json!({"method": method, "params": p}));
    }
    fn say(&self, thread: &str, text: &str) {
        let delta = json!({"itemId": "i", "delta": text});
        self.note(thread, "item/agentMessage/delta", delta);
    }
    fn call(&mut self, thread: &str) {
        self.rpc += 1;
        let id = json!(899 + self.rpc);
        let t = self.threads.get_mut(thread).unwrap();
        t.calls += 1;
        t.open.push(id.clone());
        send(
            json!({"id": id, "method": "item/tool/call", "params": {"threadId": thread, "turnId": format!("u-{thread}"),
                "callId": format!("call-{}", self.rpc), "tool": "desktop", "arguments": {"x": 1}}}),
        );
    }
    fn usage(&self, thread: &str) {
        let last = json!({"inputTokens": 100, "cachedInputTokens": 60, "outputTokens": 5});
        let usage = json!({"tokenUsage": {"last": last, "total": last}});
        self.note(thread, "thread/tokenUsage/updated", usage);
    }
    /// One model reply: more calls, or the end of the turn.
    fn reply(&mut self, thread: &str) {
        let t = &self.threads[thread];
        let (goal, calls, refused) = (t.goal.clone(), t.calls, t.refused);
        self.replies += 1;
        self.images_read += t.images;
        let has = |w: &str| goal.contains(w);
        if calls == 0 {
            self.say(thread, "Working. ");
            self.call(thread);
            if has("parallel") {
                self.call(thread);
            }
            self.usage(thread);
            if has("late") {
                std::thread::sleep(std::time::Duration::from_millis(100));
                self.call(thread);
            }
            return;
        }
        if has("steps") && self.replies < 26 {
            self.call(thread);
            self.usage(thread);
            return;
        }
        self.say(thread, "Done.");
        if has("report") {
            let r = json!({"threads": self.started, "interrupted": self.interrupted, "refused": refused,
                "calls": calls, "images_read": self.images_read, "bytes": self.bytes, "goal": goal});
            self.say(thread, &r.to_string());
        }
        let turn = json!({"turn": {"id": format!("u-{thread}"), "status": "completed"}});
        self.note(thread, "turn/completed", turn);
    }
}

fn main() {
    let mut f = Fake {
        threads: HashMap::new(),
        started: 0,
        rpc: 0,
        bytes: 0,
        replies: 0,
        images_read: 0,
        interrupted: vec![],
    };
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        f.bytes += line.len();
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = msg["id"].clone();
        let params = &msg["params"];
        let thread = params["threadId"].as_str().unwrap_or_default().to_string();
        let reply = |r: Value| send(json!({"id": id, "result": r}));
        match msg["method"].as_str().unwrap_or_default() {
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
            "thread/start" => {
                f.started += 1;
                let t = format!("t{}", f.started);
                f.threads.insert(t.clone(), Turn::default());
                reply(json!({"thread": {"id": t}}));
            }
            "turn/start" => {
                let input = params["input"].as_array().unwrap();
                let t = f.threads.get_mut(&thread).unwrap();
                t.images += input.iter().filter(|i| i["type"] == "image").count();
                t.goal = input
                    .iter()
                    .find_map(|i| i["text"].as_str())
                    .unwrap_or_default()
                    .into();
                reply(json!({"turn": {"id": format!("u-{thread}")}}));
                f.reply(&thread);
            }
            "turn/steer" => {
                let input = params["input"].as_array().unwrap();
                let t = f.threads.get_mut(&thread).unwrap();
                t.images += input.iter().filter(|i| i["type"] == "image").count();
                reply(json!({"turnId": format!("u-{thread}")}));
            }
            "turn/interrupt" => {
                f.interrupted.push(thread.clone());
                let t = f.threads.get_mut(&thread).unwrap();
                t.open.clear();
                if let Some(path) = t.goal.strip_prefix("mark=") {
                    std::fs::write(path, "").unwrap();
                }
                reply(json!({}));
                let turn = json!({"turn": {"id": format!("u-{thread}"), "status": "interrupted"}});
                f.note(&thread, "turn/completed", turn);
            }
            "" => {
                // An answer to a call. The model goes on once all calls have one.
                let at = |t: &Turn| t.open.iter().position(|o| *o == id);
                let Some((name, i)) = f
                    .threads
                    .iter()
                    .find_map(|(n, t)| Some((n.clone(), at(t)?)))
                else {
                    continue;
                };
                let t = f.threads.get_mut(&name).unwrap();
                t.open.remove(i);
                let items = msg["result"]["contentItems"].as_array().unwrap();
                t.images += items.iter().filter(|i| i["type"] == "inputImage").count();
                t.refused += usize::from(msg["result"]["success"] == false);
                if t.open.is_empty() {
                    f.reply(&name);
                }
            }
            _ => reply(json!({})),
        }
    }
}
