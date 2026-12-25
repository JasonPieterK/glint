//! Shared HTTP path for the SSE chat providers: one request, one retry, one reader task.
use std::future::Future;
use std::time::Duration;

use futures_util::{StreamExt, stream::BoxStream};
use reqwest::header::{CONTENT_TYPE, HeaderMap, RETRY_AFTER};
use serde_json::Value;
use tokio::sync::mpsc;

use crate::defaults::REQUEST_TIMEOUT_SECS;
use crate::error::{Error, Result, status_error};
use crate::sse::SseParser;
use crate::types::ChatEvent;

/// A cloud reply that sends nothing for this long is dead. Server pings count as data.
pub(crate) const IDLE: Duration = Duration::from_secs(45);
/// How long a complete reply waits for its token counts.
const COUNTS_WAIT: Duration = Duration::from_secs(1);
/// How long the unread end of a reply may keep its connection busy.
pub(crate) const DRAIN: Duration = Duration::from_secs(2);
const RETRY_WAIT: Duration = Duration::from_millis(500);
/// A longer Retry-After goes to the user as an error.
const RETRY_LIMIT: f64 = 10.0;

const CUT_OFF: &str = "The reply was cut off. The network may have dropped.";

/// What a reader returns for one SSE `data` payload.
pub struct Step {
    pub events: Vec<ChatEvent>,
    /// True once the reply is complete. The rest of the body is read and dropped.
    pub stop: bool,
}

/// Turns the payloads of one reply into events.
pub(crate) trait Reader: Default + Send + 'static {
    fn data(&mut self, data: &str) -> Step;
    /// Events for a reply that came back as one JSON body.
    fn whole(v: &Value) -> Vec<ChatEvent>;
    /// True when only the token counts are missing.
    fn counting(&self) -> bool {
        false
    }
}

pub fn from_channel(rx: mpsc::Receiver<ChatEvent>) -> BoxStream<'static, ChatEvent> {
    futures_util::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|e| (e, rx)) })
        .boxed()
}

/// One-shot stream from a list of events.
pub fn from_events(events: Vec<ChatEvent>) -> BoxStream<'static, ChatEvent> {
    futures_util::stream::iter(events).boxed()
}

/// `f`, or None after `limit`.
pub(crate) async fn within<T>(limit: Option<Duration>, f: impl Future<Output = T>) -> Option<T> {
    match limit {
        Some(d) => tokio::time::timeout(d, f).await.ok(),
        None => Some(f.await),
    }
}

/// The wait before the one retry. None when the server asks for more than the limit.
fn retry_wait(h: &HeaderMap) -> Option<Duration> {
    let Some(v) = h.get(RETRY_AFTER) else {
        return Some(RETRY_WAIT);
    };
    let secs: f64 = v.to_str().ok()?.trim().parse().ok()?;
    (0.0..=RETRY_LIMIT)
        .contains(&secs)
        .then(|| Duration::from_secs_f64(secs))
}

/// A refused request: the HTTP status (0 without one) and the message.
pub(crate) struct Refused(pub u16, pub Error);

impl From<Refused> for Error {
    fn from(r: Refused) -> Self {
        r.1
    }
}

/// One chat endpoint and its connection pool.
#[derive(Clone)]
pub(crate) struct Endpoint {
    http: reqwest::Client,
    pub url: String,
    label: String,
    pub headers: Vec<(String, String)>,
    /// None for a model on this network: it can read a long prompt in silence.
    idle: Option<Duration>,
}

impl Endpoint {
    pub fn new(url: String, label: String, headers: Vec<(String, String)>) -> Result<Self> {
        Ok(Self {
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none()) // never forward the key
                .connect_timeout(Duration::from_secs(15))
                .build()?,
            idle: (!crate::is_local_url(&url)).then_some(IDLE),
            url,
            label,
            headers,
        })
    }

    /// Open the connection. Sends no key and no body, so any answer will do.
    pub async fn warm(&self) {
        let _ = self
            .http
            .head(&self.url)
            .timeout(Duration::from_secs(5))
            .send()
            .await;
    }

    /// Send the request. Takes one retry from `left` for a 429, a 5xx or a lost connection.
    async fn open(
        &self,
        body: &str,
        left: &mut u8,
    ) -> std::result::Result<reqwest::Response, Refused> {
        loop {
            let mut rb = self
                .http
                .post(&self.url)
                .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
                .header(CONTENT_TYPE, "application/json")
                .body(body.to_string());
            for (k, v) in &self.headers {
                rb = rb.header(k, v);
            }
            let (wait, refused) = match rb.send().await {
                Ok(r) if r.status().is_success() => return Ok(r),
                Ok(r) => {
                    let s = r.status().as_u16();
                    let again = s == 429 || s >= 500;
                    (
                        again.then(|| retry_wait(r.headers())).flatten(),
                        Refused(s, status_error(&self.label, s)),
                    )
                }
                Err(e) => (
                    (!e.is_timeout() && !e.is_builder()).then_some(RETRY_WAIT),
                    Refused(0, e.into()),
                ),
            };
            match wait {
                Some(w) if *left > 0 => {
                    *left -= 1;
                    tokio::time::sleep(w).await;
                }
                _ => return Err(refused),
            }
        }
    }

    pub async fn chat<R: Reader>(
        &self,
        body: &Value,
    ) -> std::result::Result<BoxStream<'static, ChatEvent>, Refused> {
        let body = body.to_string();
        let mut left = 1;
        let resp = self.open(&body, &mut left).await?;
        let is_sse = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|t| {
                t.trim_start()
                    .to_ascii_lowercase()
                    .starts_with("text/event-stream")
            });
        if !is_sse {
            let v: Value = resp.json().await.map_err(|_| {
                Refused(0, Error::Stream("Invalid response from the model.".into()))
            })?;
            return Ok(from_events(R::whole(&v)));
        }
        let (tx, rx) = mpsc::channel(64);
        tokio::spawn(self.clone().pump::<R>(body, resp, left, tx));
        Ok(from_channel(rx))
    }

    /// Read the reply and pass its events on. A reply that dies before its first event is asked for once more.
    async fn pump<R: Reader>(
        self,
        body: String,
        mut resp: reqwest::Response,
        mut left: u8,
        tx: mpsc::Sender<ChatEvent>,
    ) {
        let mut said = false;
        loop {
            let mut reader = R::default();
            let mut sse = SseParser::default();
            let mut bytes = resp.bytes_stream();
            let problem = 'reply: loop {
                let limit = match reader.counting() {
                    true => Some(COUNTS_WAIT),
                    false => self.idle,
                };
                let next = tokio::select! {
                    n = within(limit, bytes.next()) => n,
                    _ = tx.closed() => break 'reply None,
                };
                let payloads = match next {
                    Some(Some(Ok(b))) => sse.push(&b),
                    _ if reader.counting() => {
                        let _ = tx.send(ChatEvent::Done).await;
                        break None;
                    }
                    Some(Some(Err(e))) if e.is_timeout() => {
                        left = 0;
                        break Some(CUT_OFF);
                    }
                    Some(_) => break Some(CUT_OFF),
                    None => break Some("The model went silent. Try again."),
                };
                let payloads = match payloads {
                    Ok(p) => p,
                    Err(e) => {
                        let _ = tx.send(ChatEvent::Error(e.to_string())).await;
                        return;
                    }
                };
                for p in payloads {
                    let step = reader.data(&p);
                    for e in step.events {
                        said = true;
                        if tx.send(e).await.is_err() {
                            break 'reply None;
                        }
                    }
                    if step.stop {
                        break 'reply None;
                    }
                }
            };
            let Some(problem) = problem else {
                // The caller has its reply. HTTP/1.1 uses a connection again only after the end of the body.
                drop(tx);
                let rest = async { while let Some(Ok(_)) = bytes.next().await {} };
                let _ = tokio::time::timeout(DRAIN, rest).await;
                return;
            };
            if said || left == 0 {
                let _ = tx.send(ChatEvent::Error(problem.into())).await;
                return;
            }
            left -= 1;
            drop(bytes);
            tokio::time::sleep(RETRY_WAIT).await;
            if tx.is_closed() {
                return;
            }
            resp = match self.open(&body, &mut left).await {
                Ok(r) => r,
                Err(r) => {
                    let _ = tx.send(ChatEvent::Error(r.1.to_string())).await;
                    return;
                }
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat::ChunkReader;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn retry_after_has_a_limit() {
        let wait = |v: &str| {
            let mut h = HeaderMap::new();
            h.insert(RETRY_AFTER, v.parse().unwrap());
            retry_wait(&h)
        };
        assert_eq!(retry_wait(&HeaderMap::new()), Some(RETRY_WAIT));
        assert_eq!(wait("2"), Some(Duration::from_secs(2)));
        assert_eq!(wait("60"), None);
        assert_eq!(wait("Wed, 21 Oct 2026 07:28:00 GMT"), None);
    }

    /// Headers and then silence, twice: one retry, then an error.
    #[tokio::test]
    async fn a_silent_stream_ends() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/x", listener.local_addr().unwrap());
        let served = tokio::spawn(async move {
            let mut held = vec![];
            for _ in 0..2 {
                let (mut s, _) = listener.accept().await.unwrap();
                let _ = s.read(&mut [0; 4096]).await;
                let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n";
                s.write_all(head.as_bytes()).await.unwrap();
                held.push(s);
            }
            held
        });
        let mut ep = Endpoint::new(url, "T".into(), vec![]).unwrap();
        ep.idle = Some(Duration::from_millis(100));
        let stream = ep.chat::<ChunkReader>(&serde_json::json!({})).await;
        let events: Vec<_> = stream.ok().unwrap().collect().await;
        assert!(
            matches!(&events[..], [ChatEvent::Error(e)] if e.contains("silent")),
            "{events:?}"
        );
        assert_eq!(served.await.unwrap().len(), 2);
    }
}
