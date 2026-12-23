//! Microphone capture to 16 kHz mono f32 chunks.
use crate::{Result, SAMPLE_RATE};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::mpsc::{Receiver, channel};

/// Running capture. Dropping it stops the stream. Not Send: keep it on one thread.
pub struct Mic {
    _stream: cpal::Stream,
}

/// Streaming linear resampler to 16 kHz, mono.
struct Resampler {
    step: f64,
    pos: f64,
    last: f32,
}

impl Resampler {
    fn new(rate: u32) -> Self {
        Self {
            step: rate as f64 / SAMPLE_RATE as f64,
            pos: 0.0,
            last: 0.0,
        }
    }

    /// Mono input at the device rate in, 16 kHz out.
    fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        // `pos` is measured from the sample before `input[0]` (kept in `last`).
        while self.pos < input.len() as f64 {
            let i = self.pos.floor() as isize;
            let frac = (self.pos - i as f64) as f32;
            let a = if i < 0 { self.last } else { input[i as usize] };
            let b = input[(i + 1).clamp(0, input.len() as isize - 1) as usize];
            out.push(a + (b - a) * frac);
            self.pos += self.step;
        }
        self.pos -= input.len() as f64;
        self.last = *input.last().unwrap_or(&self.last);
    }
}

fn downmix(data: &[f32], channels: usize) -> Vec<f32> {
    data.chunks(channels)
        .map(|f| f.iter().sum::<f32>() / channels as f32)
        .collect()
}

/// Open the default microphone. Chunks arrive on the returned channel.
pub fn start() -> Result<(Mic, Receiver<Vec<f32>>)> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or("no microphone")?;
    let config = device.default_input_config()?;
    let (channels, rate) = (config.channels() as usize, config.sample_rate());
    let (tx, rx) = channel();
    let mut rs = Resampler::new(rate);
    let on_error = |e| eprintln!("mic error: {e}");
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => device.build_input_stream(
            config.into(),
            move |data: &[f32], _| {
                let mut out = Vec::new();
                rs.process(&downmix(data, channels), &mut out);
                let _ = tx.send(out);
            },
            on_error,
            None,
        )?,
        cpal::SampleFormat::I16 => device.build_input_stream(
            config.into(),
            move |data: &[i16], _| {
                let f: Vec<f32> = data.iter().map(|s| *s as f32 / 32768.0).collect();
                let mut out = Vec::new();
                rs.process(&downmix(&f, channels), &mut out);
                let _ = tx.send(out);
            },
            on_error,
            None,
        )?,
        other => return Err(format!("unsupported mic format {other:?}").into()),
    };
    stream.play()?;
    Ok((Mic { _stream: stream }, rx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_48k_to_16k() {
        let mut rs = Resampler::new(48_000);
        let mut out = Vec::new();
        rs.process(&vec![0.5; 4800], &mut out);
        assert_eq!(out.len(), 1600);
        assert!(out.iter().skip(1).all(|s| (s - 0.5).abs() < 1e-6));
    }

    #[test]
    fn downmixes() {
        assert_eq!(downmix(&[1.0, 0.0, 0.5, 0.5], 2), vec![0.5, 0.5]);
    }
}
