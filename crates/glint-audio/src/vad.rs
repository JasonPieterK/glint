//! Energy based voice activity detection.
use crate::SAMPLE_RATE;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VadEvent {
    SpeechStart,
    SpeechEnd,
}

/// Feed chunks of any size; get an event when speech starts or ends.
pub struct Vad {
    threshold: f32,
    start_samples: usize,
    end_samples: usize,
    speaking: bool,
    run: usize,
}

impl Vad {
    /// `threshold` is RMS (0.01 to 0.05 suits most mics). Speech starts after
    /// 150 ms loud and ends after 800 ms quiet.
    pub fn new(threshold: f32) -> Self {
        let ms = |m: usize| SAMPLE_RATE as usize * m / 1000;
        Self {
            threshold,
            start_samples: ms(150),
            end_samples: ms(800),
            speaking: false,
            run: 0,
        }
    }

    pub fn feed(&mut self, chunk: &[f32]) -> Option<VadEvent> {
        if chunk.is_empty() {
            return None;
        }
        let rms = (chunk.iter().map(|s| s * s).sum::<f32>() / chunk.len() as f32).sqrt();
        // A run counts samples that disagree with the current state.
        let flips = (rms >= self.threshold) != self.speaking;
        self.run = if flips { self.run + chunk.len() } else { 0 };
        let need = if self.speaking {
            self.end_samples
        } else {
            self.start_samples
        };
        if self.run >= need {
            self.speaking = !self.speaking;
            self.run = 0;
            return Some(if self.speaking {
                VadEvent::SpeechStart
            } else {
                VadEvent::SpeechEnd
            });
        }
        None
    }
}

/// The speech part of a clip with 200 ms around it, and whether the clip is mostly
/// silence. None when there is under 240 ms of sound in total.
pub fn trim_speech(audio: &[f32]) -> Option<(&[f32], bool)> {
    const FRAME: usize = SAMPLE_RATE as usize * 30 / 1000;
    const PAD: usize = SAMPLE_RATE as usize / 5;
    let loud: Vec<usize> = audio
        .chunks(FRAME)
        .enumerate()
        .filter(|(_, f)| (f.iter().map(|s| s * s).sum::<f32>() / f.len() as f32).sqrt() >= 0.01)
        .map(|(i, _)| i)
        .collect();
    if loud.len() < 8 {
        return None;
    }
    let start = (loud[0] * FRAME).saturating_sub(PAD);
    let end = ((loud[loud.len() - 1] + 1) * FRAME + PAD).min(audio.len());
    let quiet = loud.len() * FRAME * 4 < audio.len();
    Some((&audio[start..end], quiet))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_trims_silence_and_skips_empty_clips() {
        assert!(trim_speech(&[0.0; 16_000]).is_none());
        assert!(trim_speech(&[0.005; 16_000]).is_none());
        let mut clip = vec![0.0f32; 48_000];
        clip[16_000..32_000].fill(0.2);
        let (cut, quiet) = trim_speech(&clip).unwrap();
        assert!(cut.len() < 24_000 && !quiet);
        clip[20_000..].fill(0.0);
        assert!(trim_speech(&clip).unwrap().1);
    }

    #[test]
    fn detects_start_and_end() {
        let mut v = Vad::new(0.02);
        let loud = vec![0.5f32; 1600];
        let quiet = vec![0.0f32; 1600];
        assert_eq!(v.feed(&quiet), None);
        assert_eq!(v.feed(&loud), None); // 100 ms, not enough yet
        assert_eq!(v.feed(&loud), Some(VadEvent::SpeechStart));
        for _ in 0..7 {
            assert_eq!(v.feed(&quiet), None);
        }
        assert_eq!(v.feed(&quiet), Some(VadEvent::SpeechEnd));
    }
}
