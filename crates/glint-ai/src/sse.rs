//! Server-sent events parser. Pure, no I/O.
use crate::error::{Error, Result};

const MAX_BYTES: usize = 1024 * 1024;

/// Collects bytes and returns the `data` payload of each finished event.
#[derive(Default)]
pub struct SseParser {
    buf: Vec<u8>,
    data: Option<String>,
    /// The last line ended in a lone CR. An LF right after it belongs to the same break.
    skip_lf: bool,
}

impl SseParser {
    /// Feed a chunk. Chunks may split a line, a CRLF or a UTF-8 character. LF, CR and CRLF all end a line.
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<String>> {
        self.buf.extend_from_slice(chunk);
        let mut out = vec![];
        loop {
            if self.skip_lf {
                let Some(&first) = self.buf.first() else {
                    break;
                };
                if first == b'\n' {
                    self.buf.drain(..1);
                }
                self.skip_lf = false;
            }
            let Some(pos) = self.buf.iter().position(|&b| b == b'\n' || b == b'\r') else {
                break;
            };
            let line: Vec<u8> = self.buf.drain(..pos).collect();
            self.skip_lf = self.buf.remove(0) == b'\r';
            let line = String::from_utf8(line)
                .map_err(|_| Error::Stream("Glint could not read the model's reply.".into()))?;
            if line.is_empty() {
                out.extend(self.data.take());
            } else if let Some(rest) = line.strip_prefix("data") {
                let rest = rest.strip_prefix(':').unwrap_or(rest);
                let rest = rest.strip_prefix(' ').unwrap_or(rest);
                match &mut self.data {
                    Some(d) => {
                        d.push('\n');
                        d.push_str(rest);
                    }
                    None => self.data = Some(rest.to_string()),
                }
            } else if line.trim().eq_ignore_ascii_case("event: error") {
                return Err(Error::Stream(
                    "The reply stopped with a model error.".into(),
                ));
            }
        }
        if self.buf.len() > MAX_BYTES {
            return Err(Error::Stream(
                "The reply from the model is over the size limit.".into(),
            ));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_events_across_chunks() {
        let mut p = SseParser::default();
        assert!(p.push(b"data: {\"a\"").unwrap().is_empty());
        let out = p.push(b":1}\r\n\r\ndata: [DONE]\n\n").unwrap();
        assert_eq!(out, vec!["{\"a\":1}", "[DONE]"]);
    }

    #[test]
    fn joins_multiline_data_and_splits_utf8() {
        let mut p = SseParser::default();
        let bytes = "data: h\u{e9}\ndata: x\n\n".as_bytes();
        assert!(p.push(&bytes[..8]).unwrap().is_empty()); // cuts inside the 2-byte char
        assert_eq!(p.push(&bytes[8..]).unwrap(), vec!["h\u{e9}\nx"]);
    }

    #[test]
    fn lone_cr_ends_lines() {
        let mut p = SseParser::default();
        assert_eq!(p.push(b"data: a\r\rdata: b\r\r").unwrap(), vec!["a", "b"]);
        // A CRLF split across chunks must not count as two breaks.
        let mut p = SseParser::default();
        assert!(p.push(b"data: c\r").unwrap().is_empty());
        assert_eq!(p.push(b"\n\r\ndata: d\n\n").unwrap(), vec!["c", "d"]);
    }

    #[test]
    fn error_event_fails() {
        assert!(
            SseParser::default()
                .push(b"event: error\ndata: x\n\n")
                .is_err()
        );
    }
}
