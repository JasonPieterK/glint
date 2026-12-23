//! Shared SSE pump for HTTP chat providers.
use futures_util::{StreamExt, stream::BoxStream};
use tokio::sync::mpsc;

use crate::sse::SseParser;
use crate::types::ChatEvent;

/// What a handler returns for one SSE `data` payload.
pub struct Step {
    pub events: Vec<ChatEvent>,
    /// True once the reply is complete. Reading stops.
    pub stop: bool,
}

pub fn from_channel(rx: mpsc::Receiver<ChatEvent>) -> BoxStream<'static, ChatEvent> {
    futures_util::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|e| (e, rx)) })
        .boxed()
}

/// Read an SSE response and pass each payload to `handle`. A stream that ends early gives an Error event.
pub fn sse_stream(
    resp: reqwest::Response,
    mut handle: impl FnMut(&str) -> Step + Send + 'static,
) -> BoxStream<'static, ChatEvent> {
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move {
        let mut bytes = resp.bytes_stream();
        let mut sse = SseParser::default();
        while let Some(chunk) = bytes.next().await {
            let payloads = match chunk {
                Ok(b) => sse.push(&b),
                Err(_) => break,
            };
            let payloads = match payloads {
                Ok(p) => p,
                Err(e) => {
                    let _ = tx.send(ChatEvent::Error(e.to_string())).await;
                    return;
                }
            };
            for p in payloads {
                let step = handle(&p);
                for e in step.events {
                    if tx.send(e).await.is_err() {
                        return;
                    }
                }
                if step.stop {
                    return;
                }
            }
        }
        let _ = tx
            .send(ChatEvent::Error(
                "The reply was cut off. The network may have dropped.".into(),
            ))
            .await;
    });
    from_channel(rx)
}

/// One-shot stream from a list of events.
pub fn from_events(events: Vec<ChatEvent>) -> BoxStream<'static, ChatEvent> {
    futures_util::stream::iter(events).boxed()
}
