//! Cuts a 16 kHz stream into spoken utterances. Energy based, with a noise floor
//! that follows the room.
use crate::SAMPLE_RATE;
use std::collections::VecDeque;

const fn ms(m: usize) -> usize {
    SAMPLE_RATE as usize * m / 1000
}
const FRAME: usize = ms(30);
/// Audio kept from before the first loud frame, so the first syllable survives.
const PRE_ROLL: usize = ms(400);
/// Audio kept after the last loud frame.
const TAIL: usize = ms(300);
/// Loud frames needed: less is a click or a knock.
const MIN_LOUD: usize = 6;
const MAX: usize = ms(15_000);

pub struct Utterance {
    pub audio: Vec<f32>,
    /// Mostly silence: Whisper invents text for such clips.
    pub quiet: bool,
    /// Loudest sample as the microphone gave it, before the gain.
    pub peak: f32,
}

pub struct Segmenter {
    end_frames: usize,
    part: Vec<f32>,
    buf: Vec<f32>,
    /// Loud or not, for the latest frames while nobody speaks.
    recent: VecDeque<bool>,
    speaking: bool,
    silent: usize,
    loud: usize,
    floor: f32,
}

fn rms(f: &[f32]) -> f32 {
    (f.iter().map(|s| s * s).sum::<f32>() / f.len().max(1) as f32).sqrt()
}

/// Quiet microphones get up to 10 times gain.
fn peak_of(audio: &[f32]) -> f32 {
    audio.iter().fold(0.0f32, |m, s| m.max(s.abs()))
}

fn normalize(mut audio: Vec<f32>) -> Vec<f32> {
    let peak = peak_of(&audio);
    if peak > 0.0 && peak < 0.3 {
        let gain = (0.5 / peak).min(10.0);
        audio.iter_mut().for_each(|s| *s *= gain);
    }
    audio
}

impl Segmenter {
    /// An utterance ends after `end_ms` of silence.
    pub fn new(end_ms: usize) -> Self {
        Self {
            end_frames: ms(end_ms) / FRAME,
            part: Vec::new(),
            buf: Vec::new(),
            recent: VecDeque::new(),
            speaking: false,
            silent: 0,
            loud: 0,
            floor: f32::MAX,
        }
    }

    pub fn speaking(&self) -> bool {
        self.speaking
    }

    /// The audio of the running utterance, for a live guess.
    pub fn current(&self) -> Option<Vec<f32>> {
        (self.speaking && self.loud >= MIN_LOUD).then(|| normalize(self.buf.clone()))
    }

    pub fn feed(&mut self, chunk: &[f32]) -> Vec<Utterance> {
        self.part.extend_from_slice(chunk);
        let mut done = Vec::new();
        let mut at = 0;
        while at + FRAME <= self.part.len() {
            let frame: [f32; FRAME] = std::array::from_fn(|i| self.part[at + i]);
            done.extend(self.frame(&frame));
            at += FRAME;
        }
        self.part.drain(..at);
        done
    }

    fn frame(&mut self, f: &[f32]) -> Option<Utterance> {
        let level = rms(f);
        // falls at once, rises slowly: pauses between words pull it back down
        self.floor = if self.floor == f32::MAX {
            level.min(0.005)
        } else if level < self.floor {
            level
        } else {
            self.floor * 1.003 + 0.000_002
        };
        let loud = level >= (self.floor * 3.0).clamp(0.002, 0.03);
        self.buf.extend_from_slice(f);
        if !self.speaking {
            self.recent.push_back(loud);
            if self.recent.len() > 6 {
                self.recent.pop_front();
            }
            let n = self.recent.iter().filter(|l| **l).count();
            if n >= 3 {
                self.speaking = true;
                self.loud = n;
                self.silent = 0;
                self.recent.clear();
            } else {
                let extra = self.buf.len().saturating_sub(PRE_ROLL);
                self.buf.drain(..extra);
            }
            return None;
        }
        if loud {
            self.loud += 1;
            self.silent = 0;
        } else {
            self.silent += 1;
        }
        if self.silent >= self.end_frames {
            let cut = self.buf.len() - (self.silent * FRAME).saturating_sub(TAIL);
            let audio: Vec<f32> = self.buf.drain(..cut).collect();
            self.buf.clear();
            self.speaking = false;
            return self.finish(audio);
        }
        if self.buf.len() >= MAX {
            // a long sentence: cut at the quietest point of the last 3 s, not inside a word
            let from = self.buf.len() - ms(3000);
            let cut = from
                + self.buf[from..]
                    .chunks(FRAME)
                    .enumerate()
                    .min_by(|a, b| rms(a.1).total_cmp(&rms(b.1)))
                    .map_or(0, |(i, _)| i * FRAME);
            let audio: Vec<f32> = self.buf.drain(..cut).collect();
            return self.finish(audio);
        }
        None
    }

    fn finish(&mut self, audio: Vec<f32>) -> Option<Utterance> {
        let loud = std::mem::take(&mut self.loud);
        (loud >= MIN_LOUD).then(|| Utterance {
            quiet: loud * FRAME * 4 < audio.len(),
            peak: peak_of(&audio),
            audio: normalize(audio),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feed in 10 ms chunks, as Windows delivers them.
    fn run(s: &mut Segmenter, level: f32, millis: usize) -> Vec<Utterance> {
        let sound: Vec<f32> = (0..ms(millis))
            .map(|i| if i % 2 == 0 { level } else { -level })
            .collect();
        sound.chunks(ms(10)).flat_map(|c| s.feed(c)).collect()
    }

    #[test]
    fn keeps_the_edges_and_ends_at_the_pause() {
        let mut s = Segmenter::new(600);
        assert!(run(&mut s, 0.001, 2000).is_empty());
        assert!(run(&mut s, 0.1, 900).is_empty());
        assert!(run(&mut s, 0.001, 500).is_empty(), "too early");
        let out = run(&mut s, 0.001, 200);
        assert_eq!(out.len(), 1);
        // 400 ms before, 900 ms speech, 300 ms after, give or take the start frames
        let len = out[0].audio.len();
        assert!(len >= ms(1450) && len <= ms(1650), "{len}");
        assert!(!out[0].quiet);
    }

    #[test]
    fn hears_a_quiet_microphone_and_ignores_noise_and_clicks() {
        let mut s = Segmenter::new(600);
        run(&mut s, 0.0005, 1000);
        run(&mut s, 0.008, 900);
        let out = run(&mut s, 0.0005, 900);
        assert_eq!(out.len(), 1);
        assert!(out[0].audio.iter().any(|v| v.abs() > 0.05), "no gain");
        run(&mut s, 0.3, 60);
        assert!(run(&mut s, 0.0005, 1000).is_empty(), "click");
        // a steady fan becomes the floor
        let mut s = Segmenter::new(600);
        assert!(run(&mut s, 0.0035, 5000).is_empty());
        assert!(!s.speaking());
    }

    #[test]
    fn cuts_a_long_sentence_at_a_gap() {
        let mut s = Segmenter::new(600);
        run(&mut s, 0.001, 500);
        let mut out = run(&mut s, 0.1, 13_000);
        out.extend(run(&mut s, 0.001, 90));
        out.extend(run(&mut s, 0.1, 3000));
        assert_eq!(out.len(), 1);
        assert!(out[0].audio.len() < ms(13_700));
        assert!(s.speaking());
    }
}
