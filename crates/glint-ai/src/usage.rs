//! Time and token figures of each turn, and estimates for logs and the benchmark.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use futures_util::{StreamExt, stream::BoxStream};
use serde_json::json;

use crate::error::Result;
use crate::types::{ChatEvent, ChatRequest, Provider, ProviderId};

/// Figures of one `chat` call. Times run from the call, in milliseconds. Holds no prompt text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TurnStats {
    /// Response headers or first WebSocket message. For ChatGPT, the first event.
    pub first_byte_ms: Option<u64>,
    /// First complete tool call.
    pub first_call_ms: Option<u64>,
    /// Last event read. Includes actions that ran while the reply streamed.
    pub total_ms: u64,
    pub input: u64,
    /// The cached part of `input`. 0 when the counts are estimates.
    pub cached: u64,
    pub output: u64,
    /// The provider sent no token counts for this turn.
    pub estimated: bool,
}

impl std::fmt::Display for TurnStats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ms = |v: Option<u64>| v.map_or("-".into(), |v| v.to_string());
        write!(
            f,
            "first_byte_ms={} first_call_ms={} total_ms={} in={} cached={} out={} counts={}",
            ms(self.first_byte_ms),
            ms(self.first_call_ms),
            self.total_ms,
            self.input,
            self.cached,
            self.output,
            if self.estimated { "estimated" } else { "real" }
        )
    }
}

/// Turns kept until `take_turns`.
const MAX_TURNS: usize = 100;

/// A provider that measures each turn. The registry wraps every provider in one.
pub struct Metered {
    inner: Box<dyn Provider>,
    turns: Mutex<VecDeque<Arc<Mutex<TurnStats>>>>,
}

impl Metered {
    pub fn new(inner: Box<dyn Provider>) -> Self {
        Self {
            inner,
            turns: Mutex::default(),
        }
    }
}

#[async_trait::async_trait]
impl Provider for Metered {
    fn id(&self) -> ProviderId {
        self.inner.id()
    }
    fn is_local(&self) -> bool {
        self.inner.is_local()
    }
    async fn chat(&self, req: ChatRequest) -> Result<BoxStream<'static, ChatEvent>> {
        let start = Instant::now();
        let ms = move || start.elapsed().as_millis() as u64;
        let turn = Arc::new(Mutex::new(TurnStats {
            input: estimate_tokens(&req),
            estimated: true,
            ..Default::default()
        }));
        {
            let mut turns = self.turns.lock().unwrap();
            turns.push_back(turn.clone());
            if turns.len() > MAX_TURNS {
                turns.pop_front();
            }
        }
        let reply = self.inner.chat(req).await;
        turn.lock().unwrap().total_ms = ms();
        let reply = reply?;
        // Codex confirms a request before the model answers, so there only an event counts.
        if self.id() != ProviderId::Chatgpt {
            turn.lock().unwrap().first_byte_ms = Some(ms());
        }
        let mut chars = 0;
        let watched = reply.inspect(move |e| {
            let mut t = turn.lock().unwrap();
            t.total_ms = ms();
            t.first_byte_ms.get_or_insert(ms());
            match e {
                ChatEvent::TextDelta(s) => chars += s.len(),
                ChatEvent::ToolCall(c) => {
                    t.first_call_ms.get_or_insert(ms());
                    chars += c.name.len() + c.arguments.to_string().len();
                }
                ChatEvent::Usage {
                    input,
                    cached,
                    output,
                } => {
                    (t.input, t.cached, t.output) = (*input, *cached, *output);
                    t.estimated = false;
                }
                _ => {}
            }
            if t.estimated {
                t.output = chars as u64 / 4;
            }
        });
        Ok(watched.boxed())
    }
    async fn warm(&self, req: ChatRequest) {
        self.inner.warm(req).await;
    }
    fn take_turns(&self) -> Vec<TurnStats> {
        let turns = std::mem::take(&mut *self.turns.lock().unwrap());
        turns.iter().map(|t| t.lock().unwrap().clone()).collect()
    }
}

/// Width and height from a JPEG header.
pub fn jpeg_size(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    while i + 9 <= b.len() && b[i] == 0xff {
        let marker = b[i + 1];
        if (0xc0..=0xc2).contains(&marker) {
            let be = |n: usize| u32::from(u16::from_be_bytes([b[n], b[n + 1]]));
            return Some((be(i + 7), be(i + 5)));
        }
        i += 2 + usize::from(u16::from_be_bytes([b[i + 2], b[i + 3]]));
    }
    None
}

/// Input tokens of a request: 4 characters per token, one token per 32x32 pixel patch (Qwen3-VL).
pub fn estimate_tokens(req: &ChatRequest) -> u64 {
    let mut chars = 0;
    let mut image = 0;
    for m in &req.messages {
        chars += m.text.len();
        for c in &m.tool_calls {
            chars += c.name.len() + c.arguments.to_string().len();
        }
        for i in &m.images {
            let (w, h) = jpeg_size(i).unwrap_or((0, 0));
            image += u64::from(w.div_ceil(32)) * u64::from(h.div_ceil(32));
        }
    }
    chars += req
        .tools
        .iter()
        .map(|t| json!(t).to_string().len())
        .sum::<usize>();
    chars as u64 / 4 + image
}

/// The request body an OpenAI-compatible server would get.
pub fn wire_body(req: &ChatRequest) -> String {
    crate::compat::build_body("bench", req, &json!({})).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_jpeg_size() {
        // SOI, one APP0 segment, then SOF0 for 640x480.
        let b = [
            0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 11, 8, 1, 0xe0, 2, 0x80, 1,
        ];
        assert_eq!(jpeg_size(&b), Some((640, 480)));
        assert_eq!(jpeg_size(&[0xff, 0xd8]), None);
    }
}
