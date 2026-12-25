//! A server on 127.0.0.1 that keeps HTTP/1.1 connections open and also takes WebSocket.
#![allow(dead_code)]
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use glint_ai::*;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message as Frame;

/// One step of an answer.
#[derive(Clone)]
pub enum Act {
    /// HTTP status without a body, and the Retry-After value.
    Status(u16, Option<&'static str>),
    /// One event.
    Send(Value),
    Sleep(u64),
    /// Close the connection here.
    Cut,
}

#[derive(Clone, Debug)]
pub struct Seen {
    /// 1 for the first connection.
    pub conn: usize,
    pub ws: bool,
    pub method: String,
    pub bytes: usize,
    pub body: Value,
}

pub struct Server {
    pub root: String,
    pub seen: Arc<Mutex<Vec<Seen>>>,
}

impl Server {
    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
    pub fn provider(&self, id: &str) -> Box<dyn Provider> {
        self.provider_with(json!({"id": id}))
    }
    pub fn provider_with(&self, mut cfg: Value) -> Box<dyn Provider> {
        cfg["base_url"] = json!(format!("{}/v1", self.root));
        cfg["model"] = json!("gpt-6.1-terra");
        let cfg = serde_json::from_value(cfg).unwrap();
        ProviderRegistry::build_http(&cfg, Some("test-key".into())).unwrap()
    }
}

/// `script` gets the number of the request (from 0) and the request. Without `ws`, an upgrade gets a 404.
pub async fn serve(
    ws: bool,
    script: impl Fn(usize, &Seen) -> Vec<Act> + Send + Sync + 'static,
) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let root = format!("http://{}", listener.local_addr().unwrap());
    let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
    let (log, script) = (seen.clone(), Arc::new(script));
    tokio::spawn(async move {
        let mut conn = 0;
        while let Ok((sock, _)) = listener.accept().await {
            let mut head = [0; 2048];
            let n = sock.peek(&mut head).await.unwrap_or(0);
            let upgrade = String::from_utf8_lossy(&head[..n])
                .to_lowercase()
                .contains("upgrade: websocket");
            if upgrade && !ws {
                tokio::spawn(refuse(sock));
                continue;
            }
            conn += 1;
            let (log, script) = (log.clone(), script.clone());
            let run = move |s: Seen| {
                let mut log = log.lock().unwrap();
                log.push(s.clone());
                script(log.len() - 1, &s)
            };
            if upgrade {
                tokio::spawn(web_socket(sock, conn, run));
            } else {
                tokio::spawn(http(sock, conn, run));
            }
        }
    });
    Server { root, seen }
}

async fn refuse(mut sock: TcpStream) {
    let _ = sock.read(&mut [0; 4096]).await;
    let _ = sock
        .write_all(b"HTTP/1.1 404 X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .await;
}

async fn web_socket(sock: TcpStream, conn: usize, run: impl Fn(Seen) -> Vec<Act>) {
    let mut ws = tokio_tungstenite::accept_async(sock).await.unwrap();
    while let Some(Ok(Frame::Text(t))) = ws.next().await {
        let acts = run(Seen {
            conn,
            ws: true,
            method: "WS".into(),
            bytes: t.len(),
            body: serde_json::from_str(t.as_str()).unwrap(),
        });
        for a in acts {
            match a {
                Act::Send(v) => {
                    let _ = ws.send(Frame::text(v.to_string())).await;
                }
                Act::Sleep(ms) => tokio::time::sleep(Duration::from_millis(ms)).await,
                Act::Status(..) | Act::Cut => return,
            }
        }
    }
}

async fn http(mut sock: TcpStream, conn: usize, run: impl Fn(Seen) -> Vec<Act>) {
    loop {
        let mut buf = vec![];
        let (head, at) = loop {
            let mut tmp = [0; 65536];
            match sock.read(&mut tmp).await {
                Ok(n) if n > 0 => buf.extend_from_slice(&tmp[..n]),
                _ => return,
            }
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break (String::from_utf8_lossy(&buf[..i]).to_lowercase(), i + 4);
            }
        };
        let len = head
            .lines()
            .find_map(|l| l.strip_prefix("content-length:")?.trim().parse().ok())
            .unwrap_or(0);
        while buf.len() < at + len {
            let mut tmp = [0; 65536];
            match sock.read(&mut tmp).await {
                Ok(n) if n > 0 => buf.extend_from_slice(&tmp[..n]),
                _ => return,
            }
        }
        if head.starts_with("head ") {
            let _ = sock
                .write_all(b"HTTP/1.1 404 X\r\nContent-Length: 0\r\n\r\n")
                .await;
            continue;
        }
        let acts = run(Seen {
            conn,
            ws: false,
            method: head.split(' ').next().unwrap().to_uppercase(),
            bytes: len,
            body: serde_json::from_slice(&buf[at..]).unwrap_or_default(),
        });
        if let Some(Act::Status(s, after)) = acts.first() {
            let after = after.map_or(String::new(), |a| format!("Retry-After: {a}\r\n"));
            let r = format!("HTTP/1.1 {s} X\r\n{after}Content-Length: 0\r\n\r\n");
            let _ = sock.write_all(r.as_bytes()).await;
            continue;
        }
        let r = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n";
        let _ = sock.write_all(r.as_bytes()).await;
        for a in acts {
            match a {
                Act::Send(v) => {
                    let text = v.as_str().map_or_else(|| v.to_string(), String::from);
                    let e = format!("data: {text}\n\n");
                    let _ = sock
                        .write_all(format!("{:x}\r\n{e}\r\n", e.len()).as_bytes())
                        .await;
                }
                Act::Sleep(ms) => tokio::time::sleep(Duration::from_millis(ms)).await,
                Act::Status(..) | Act::Cut => return,
            }
        }
        let _ = sock.write_all(b"0\r\n\r\n").await;
    }
}

pub fn call_item(id: &str) -> Value {
    json!({"type": "function_call", "id": format!("fc_{id}"), "call_id": id, "name": "click",
        "arguments": "{\"number\":1}", "status": "completed"})
}

/// The events of a Responses reply with one call.
pub fn call_reply(n: usize) -> Vec<Act> {
    let id = format!("resp_{n}");
    let items = [
        json!({"type": "reasoning", "id": format!("rs_{n}"), "encrypted_content": "e".repeat(400)}),
        call_item(&format!("c{n}")),
    ];
    let mut out = vec![Act::Send(
        json!({"type": "response.created", "response": {"id": id}}),
    )];
    out.extend(
        items
            .iter()
            .map(|i| Act::Send(json!({"type": "response.output_item.done", "item": i}))),
    );
    out.push(Act::Send(json!({"type": "response.completed", "response": {
        "id": id, "status": "completed", "output": items,
        "usage": {"input_tokens": 100, "input_tokens_details": {"cached_tokens": 60}, "output_tokens": 7}}})));
    out
}

pub fn goal(text: &str) -> ChatRequest {
    ChatRequest {
        messages: vec![
            Message::system("sys"),
            Message::user(format!("{text}\nControls:\n1. OK")).with_image(vec![1, 2, 3]),
        ],
        tools: vec![Tool {
            name: "click".into(),
            description: "d".into(),
            parameters: json!({"type": "object"}),
        }],
        schema: None,
    }
}

/// Change the history as the agent does: old screens and control lists go, the reply and a new screen come.
pub fn next_turn(req: &mut ChatRequest, events: &[ChatEvent], image: Vec<u8>) {
    for m in &mut req.messages {
        m.images.clear();
        if m.role == Role::User
            && let Some(at) = m.text.rfind("\nControls:")
        {
            m.text.truncate(at);
        }
    }
    let mut reply = Message::assistant("");
    for e in events {
        if let ChatEvent::ToolCall(c) = e {
            reply.tool_calls.push(c.clone());
        }
    }
    let results: Vec<_> = reply
        .tool_calls
        .iter()
        .map(|c| Message::tool(c.id.clone(), "Clicked."))
        .collect();
    req.messages.push(reply);
    req.messages.extend(results);
    let list = "1. OK\n".repeat(60);
    req.messages
        .push(Message::user(format!("Screen now.\n\nControls:\n{list}")).with_image(image));
}

pub async fn collect(p: &dyn Provider, req: &ChatRequest) -> Vec<ChatEvent> {
    let mut s = p.chat(req.clone()).await.expect("refused");
    let mut out = vec![];
    while let Some(e) = tokio::time::timeout(Duration::from_secs(10), s.next())
        .await
        .expect("stream stalled")
    {
        out.push(e);
    }
    out
}
