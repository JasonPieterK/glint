//! A tiny HTTP server on 127.0.0.1 for network tests. Replies are written in separate chunks to split events.
#![allow(dead_code)]
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Debug, Clone, Default)]
pub struct Req {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Req {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap_or_default()
    }
}

pub struct Reply {
    pub status: u16,
    pub content_type: &'static str,
    pub chunks: Vec<Vec<u8>>,
}

impl Reply {
    /// An SSE reply. Each item is written and flushed on its own.
    pub fn sse(chunks: &[&str]) -> Self {
        Self {
            status: 200,
            content_type: "text/event-stream",
            chunks: chunks.iter().map(|c| c.as_bytes().to_vec()).collect(),
        }
    }
    pub fn json(v: serde_json::Value) -> Self {
        Self {
            status: 200,
            content_type: "application/json",
            chunks: vec![v.to_string().into_bytes()],
        }
    }
    pub fn status(status: u16) -> Self {
        Self {
            status,
            content_type: "text/plain",
            chunks: vec![],
        }
    }
}

pub struct Mock {
    pub root: String,
    pub requests: Arc<Mutex<Vec<Req>>>,
}

impl Mock {
    pub fn last(&self) -> Req {
        self.requests
            .lock()
            .unwrap()
            .last()
            .cloned()
            .expect("no request seen")
    }
}

const CRLF: &str = "\r\n";

/// Start the server. `handler` decides each reply from the request.
pub async fn serve(handler: impl Fn(&Req) -> Reply + Send + Sync + 'static) -> Mock {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let root = format!("http://{}", listener.local_addr().unwrap());
    let requests: Arc<Mutex<Vec<Req>>> = Arc::default();
    let (seen, handler) = (requests.clone(), Arc::new(handler));
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let (seen, handler) = (seen.clone(), handler.clone());
            tokio::spawn(async move {
                let mut buf = vec![];
                let (head_end, len) = loop {
                    let mut tmp = [0u8; 4096];
                    let n = sock.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    let text = String::from_utf8_lossy(&buf).to_string();
                    if let Some(i) = text.find("\r\n\r\n") {
                        let len = text[..i]
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        break (i + 4, len);
                    }
                };
                while buf.len() < head_end + len {
                    let mut tmp = [0u8; 4096];
                    let n = sock.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                let mut lines = head.lines();
                let mut first = lines.next().unwrap_or_default().split(' ');
                let req = Req {
                    method: first.next().unwrap_or_default().into(),
                    path: first.next().unwrap_or_default().into(),
                    headers: lines
                        .filter_map(|l| l.split_once(':'))
                        .map(|(k, v)| (k.trim().into(), v.trim().into()))
                        .collect(),
                    body: String::from_utf8_lossy(&buf[head_end..]).to_string(),
                };
                seen.lock().unwrap().push(req.clone());
                let r = handler(&req);
                let head = format!(
                    "HTTP/1.1 {} X{CRLF}Content-Type: {}{CRLF}Connection: close{CRLF}{CRLF}",
                    r.status, r.content_type
                );
                let _ = sock.write_all(head.as_bytes()).await;
                for c in r.chunks {
                    let _ = sock.write_all(&c).await;
                    let _ = sock.flush().await;
                    tokio::time::sleep(Duration::from_millis(15)).await;
                }
                let _ = sock.shutdown().await;
            });
        }
    });
    Mock { root, requests }
}

/// Drain a chat stream into a list.
pub async fn collect(
    mut s: futures_util::stream::BoxStream<'static, glint_ai::ChatEvent>,
) -> Vec<glint_ai::ChatEvent> {
    use futures_util::StreamExt;
    let mut out = vec![];
    while let Some(e) = tokio::time::timeout(Duration::from_secs(10), s.next())
        .await
        .expect("stream stalled")
    {
        out.push(e);
    }
    out
}
