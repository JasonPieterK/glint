//! Microphone capture to 16 kHz mono f32 chunks.
use crate::{Result, SAMPLE_RATE};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::mpsc::{Receiver, channel};

/// Running capture. Dropping it stops the stream. Not Send: keep it on one thread.
pub struct Mic {
    _stream: cpal::Stream,
}

/// Zero crossings of the sinc on each side.
const LOBES: f64 = 16.0;

/// Streaming windowed-sinc resampler to 16 kHz, mono. The low-pass stops the
/// sound above 8 kHz from folding into the speech band.
pub(crate) struct Resampler {
    step: f64,
    /// Cutoff as a share of the input Nyquist frequency.
    cut: f64,
    half: usize,
    /// Input that the next outputs still need.
    hist: Vec<f32>,
    /// Position of the next output in `hist`.
    pos: f64,
}

impl Resampler {
    pub(crate) fn new(rate: u32) -> Self {
        let step = rate as f64 / SAMPLE_RATE as f64;
        let cut = if step > 1.0 { 0.92 / step } else { 1.0 };
        let half = (LOBES / cut).ceil() as usize;
        Self {
            step,
            cut,
            half,
            hist: vec![0.0; half],
            pos: half as f64,
        }
    }

    /// Mono input at the device rate in, 16 kHz out. Holds back `half` samples.
    pub(crate) fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.step == 1.0 {
            out.extend_from_slice(input);
            return;
        }
        use std::f64::consts::PI;
        self.hist.extend_from_slice(input);
        let half = self.half as f64;
        while self.pos + half < self.hist.len() as f64 {
            let first = (self.pos - half).ceil().max(0.0) as usize;
            let last = (self.pos + half).floor() as usize;
            let (mut sum, mut gain) = (0.0, 0.0);
            for i in first..=last {
                let x = i as f64 - self.pos;
                let a = PI * self.cut * x;
                let sinc = if a.abs() < 1e-9 { 1.0 } else { a.sin() / a };
                let w = sinc * (0.5 + 0.5 * (PI * x / half).cos());
                sum += w * self.hist[i] as f64;
                gain += w;
            }
            out.push((sum / gain) as f32);
            self.pos += self.step;
        }
        let drop = ((self.pos - half).floor().max(0.0) as usize).min(self.hist.len());
        self.hist.drain(..drop);
        self.pos -= drop as f64;
    }
}

fn downmix(data: &[f32], channels: usize) -> Vec<f32> {
    data.chunks(channels)
        .map(|f| f.iter().sum::<f32>() / channels as f32)
        .collect()
}

fn name_of(d: &cpal::Device) -> Option<String> {
    d.description().ok().map(|d| d.name().to_string())
}

/// Names of the microphones Windows offers.
pub fn names() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .map(|all| all.filter_map(|d| name_of(&d)).collect())
        .unwrap_or_default()
}

/// Name and format of the microphone `start_named` opens, for the log.
pub fn describe(name: &str) -> String {
    let Some(device) = pick(name) else {
        return "no microphone".into();
    };
    let called = name_of(&device).unwrap_or_default();
    match device.default_input_config() {
        Ok(c) => format!(
            "{called}, {} Hz, {} channels, {:?}",
            c.sample_rate(),
            c.channels(),
            c.sample_format()
        ),
        Err(e) => format!("{called}, {e}"),
    }
}

fn pick(name: &str) -> Option<cpal::Device> {
    let host = cpal::default_host();
    let picked = (!name.is_empty())
        .then(|| host.input_devices().ok())
        .flatten()
        .and_then(|mut all| all.find(|d| name_of(d).as_deref() == Some(name)));
    picked.or_else(|| host.default_input_device())
}

/// Open the default microphone. Chunks arrive on the returned channel.
pub fn start() -> Result<(Mic, Receiver<Vec<f32>>)> {
    start_named("")
}

/// Open the microphone called `name`. An empty or unplugged name gives the default one.
pub fn start_named(name: &str) -> Result<(Mic, Receiver<Vec<f32>>)> {
    let device = pick(name).ok_or("no microphone")?;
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

    fn tone(hz: f32, rate: u32) -> Vec<f32> {
        (0..rate)
            .map(|i| (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin() * 0.5)
            .collect()
    }

    /// Resample in chunks of `n` and give the RMS of the middle.
    fn run(input: &[f32], rate: u32, n: usize) -> (Vec<f32>, f32) {
        let mut rs = Resampler::new(rate);
        let mut out = Vec::new();
        for c in input.chunks(n) {
            rs.process(c, &mut out);
        }
        let mid = &out[200..out.len() - 200];
        let rms = (mid.iter().map(|s| s * s).sum::<f32>() / mid.len() as f32).sqrt();
        (out, rms)
    }

    #[test]
    fn keeps_speech_and_removes_what_would_alias() {
        for rate in [44_100, 48_000] {
            let (out, rms) = run(&tone(1000.0, rate), rate, 480);
            assert!(out.len().abs_diff(16_000) < 40);
            assert!((rms - 0.354).abs() < 0.01, "{rms}");
            // 12 kHz folds to 4 kHz with a plain resampler
            assert!(run(&tone(12_000.0, rate), rate, 480).1 < 0.005);
        }
    }

    #[test]
    fn chunk_size_does_not_change_the_result() {
        let t = tone(440.0, 48_000);
        assert_eq!(run(&t, 48_000, 441).0, run(&t, 48_000, 48_000).0);
    }

    #[test]
    fn downmixes() {
        assert_eq!(downmix(&[1.0, 0.0, 0.5, 0.5], 2), vec![0.5, 0.5]);
    }
}
