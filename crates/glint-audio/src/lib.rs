//! Microphone capture, speech detection and the local Whisper server.

pub mod dictation;
pub mod mic;
pub mod vad;
#[cfg(test)]
mod wer;
pub mod whisper;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Sample rate of every chunk this crate emits.
pub const SAMPLE_RATE: u32 = 16_000;

/// One log line for a spoken clip: language, length and microphone level.
pub fn clip_info(language: &str, samples: usize, peak: f32) -> String {
    let secs = samples as f32 / SAMPLE_RATE as f32;
    format!("language={language} secs={secs:.1} peak={peak:.3}")
}

/// Encode 16 kHz mono f32 samples as a 16-bit PCM WAV file.
pub fn wav_from_f32(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut w = Vec::with_capacity(44 + data_len as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data_len).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes()); // PCM
    w.extend_from_slice(&1u16.to_le_bytes()); // mono
    w.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    w.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        w.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header() {
        let w = wav_from_f32(&[0.0, 1.0, -1.0]);
        assert_eq!(w.len(), 44 + 6);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(i16::from_le_bytes([w[46], w[47]]), 32767);
    }
}
