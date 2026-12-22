//! Request size and token estimates, for logs and the benchmark.
use serde_json::json;

use crate::types::ChatRequest;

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
