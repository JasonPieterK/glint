//! Word error rate of the speech pipeline on generated speech. No microphone.
//! `scripts/wer-audio.ps1 -Out <folder>`, then
//! `GLINT_TEST_WAV=<folder> cargo test -p glint-audio wer -- --ignored --nocapture`
use crate::{SAMPLE_RATE, mic::Resampler, vad::Segmenter, wav_from_f32, whisper};
use std::path::Path;

#[derive(Clone, Copy)]
struct Setup {
    name: &'static str,
    /// The pipeline before the rewrite: linear resampler, fixed energy gate.
    old: bool,
    pause: usize,
    beam: &'static str,
    prompt: &'static str,
    /// The last words typed are added to the prompt.
    context: bool,
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .replace("what's app", "whatsapp")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Word edits between what was said and what was heard.
fn edits(a: &[String], b: &[String]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let next = (diag + usize::from(x != y))
                .min(row[j] + 1)
                .min(row[j + 1] + 1);
            diag = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

fn linear(input: &[f32]) -> Vec<f32> {
    let n = input.len() / 3;
    (0..n).map(|i| input[i * 3]).collect()
}

/// The old gate: 0.02 RMS, 150 ms unbroken to start, 800 ms to end, then a trim at 0.01.
fn old_cut(audio: &[f32]) -> Vec<(Vec<f32>, bool)> {
    let rms = |f: &[f32]| (f.iter().map(|s| s * s).sum::<f32>() / f.len() as f32).sqrt();
    let ms = |m: usize| SAMPLE_RATE as usize * m / 1000;
    let (mut buf, mut speaking, mut run) = (Vec::new(), false, 0);
    let mut out = Vec::new();
    for chunk in audio.chunks(ms(10)) {
        buf.extend_from_slice(chunk);
        run = if (rms(chunk) >= 0.02) != speaking {
            run + chunk.len()
        } else {
            0
        };
        let mut ended = false;
        if run >= ms(if speaking { 800 } else { 150 }) {
            speaking = !speaking;
            ended = !speaking;
            run = 0;
        }
        if !speaking && !ended {
            let extra = buf.len().saturating_sub(ms(300));
            buf.drain(..extra);
        } else if ended || buf.len() >= ms(15_000) {
            let clip: Vec<f32> = std::mem::take(&mut buf);
            let loud: Vec<usize> = clip
                .chunks(ms(30))
                .enumerate()
                .filter(|(_, f)| rms(f) >= 0.01)
                .map(|(i, _)| i)
                .collect();
            if loud.len() >= 8 {
                let start = (loud[0] * ms(30)).saturating_sub(ms(200));
                let end = ((loud[loud.len() - 1] + 1) * ms(30) + ms(200)).min(clip.len());
                out.push((
                    clip[start..end].to_vec(),
                    loud.len() * ms(30) * 4 < clip.len(),
                ));
            }
        }
    }
    out
}

/// A 48 kHz clip with a second of room around it, at `gain`, with noise `snr` dB below.
fn degrade(wav: &[u8], gain: f32, snr: Option<f32>, seed: u32) -> Vec<f32> {
    let speech: Vec<f32> = wav[46..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b) as f32 / 32768.0 * gain)
        .collect();
    let power = speech.iter().map(|s| s * s).sum::<f32>() / speech.len() as f32;
    // uniform noise in -a..a has an RMS of a / sqrt(3)
    let amp = snr.map_or(0.000_3, |db| (power / 10f32.powf(db / 10.0) * 3.0).sqrt());
    let mut x = seed.wrapping_mul(2_654_435_761) | 1;
    let pad = vec![0.0; 48_000];
    [pad.as_slice(), &speech, &pad]
        .concat()
        .into_iter()
        .map(|s| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            s + (x as f32 / u32::MAX as f32 * 2.0 - 1.0) * amp
        })
        .collect()
}

#[test]
#[ignore]
fn wer() {
    let dir = std::path::PathBuf::from(std::env::var("GLINT_TEST_WAV").unwrap());
    let said = std::fs::read_to_string(dir.join("text.txt")).unwrap();
    let said: Vec<&str> = said.trim_start_matches('\u{feff}').lines().collect();
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/whisper");
    let server = whisper::WhisperServer::start(
        &vendor.join("cuda/whisper-server.exe"),
        &vendor.join("ggml-large-v3-turbo-q5_0.bin"),
    )
    .unwrap();
    const APPS: &str = "Glint, Claude, Chrome, Spotify, WhatsApp, Discord, Obsidian, Steam, \
                        Notepad, Visual Studio Code, YouTube.";
    const MIXED: &str = "Glint, Chrome, Spotify, WhatsApp, Discord, Obsidian, Steam, Claude, \
                         Notepad, open, close, minimize, split, screenshot, volume, dark mode, \
                         buka, tutup, cari, berhenti.";
    let base = Setup {
        name: "new, no prompt, beam default",
        old: false,
        pause: 800,
        beam: "-1",
        prompt: "",
        context: false,
    };
    let setups = [
        Setup {
            name: "old",
            old: true,
            ..base
        },
        base,
        Setup {
            name: "new, beam 5",
            beam: "5",
            ..base
        },
        Setup {
            name: "new, beam 5, app names",
            beam: "5",
            prompt: APPS,
            ..base
        },
        Setup {
            name: "new, beam 5, app names and command words",
            beam: "5",
            prompt: MIXED,
            ..base
        },
        Setup {
            name: "new, beam 5, app names, 1200 ms pause",
            beam: "5",
            prompt: APPS,
            pause: 1200,
            ..base
        },
        Setup {
            name: "new, beam 5, app names, previous words",
            beam: "5",
            prompt: APPS,
            context: true,
            ..base
        },
    ];
    let conditions: [(&str, f32, Option<f32>, bool); 4] = [
        ("normal", 1.0, None, false),
        ("quiet (3%)", 0.03, None, false),
        ("noisy (10 dB)", 0.3, Some(10.0), false),
        ("fast", 1.0, None, true),
    ];
    let only = std::env::var("GLINT_WER_SHOW").ok();
    // GLINT_WER_ONLY runs one setup
    let one = std::env::var("GLINT_WER_ONLY").ok();
    for s in setups {
        if one.as_deref().is_some_and(|o| o != s.name) {
            continue;
        }
        let mut line = format!("{:44}", s.name);
        let (mut all_e, mut all_n) = (0, 0);
        for (cond, gain, snr, fast) in conditions {
            let (mut e, mut n) = (0, 0);
            for (i, truth) in said.iter().enumerate() {
                // clips run voice, then rate, then sentence
                if (i / (said.len() / 4)) % 2 != usize::from(fast) {
                    continue;
                }
                let wav = std::fs::read(dir.join(format!("{i}.wav"))).unwrap();
                let input = degrade(&wav, gain, snr, i as u32);
                let clips = if s.old {
                    old_cut(&linear(&input))
                } else {
                    let mut rs = Resampler::new(48_000);
                    let mut seg = Segmenter::new(s.pause);
                    let mut out = Vec::new();
                    for chunk in input.chunks(480) {
                        let mut small = Vec::new();
                        rs.process(chunk, &mut small);
                        out.extend(seg.feed(&small).into_iter().map(|u| (u.audio, u.quiet)));
                    }
                    // the stream ends one second after the speech
                    out.extend(
                        seg.feed(&vec![0.0; 16_000])
                            .into_iter()
                            .map(|u| (u.audio, u.quiet)),
                    );
                    out
                };
                let mut heard = String::new();
                for (audio, quiet) in clips {
                    let prompt = if s.context {
                        format!("{} {heard}", s.prompt)
                    } else {
                        s.prompt.to_string()
                    };
                    let reply = server
                        .infer_beam(wav_from_f32(&audio), "auto", &prompt, s.beam)
                        .unwrap();
                    heard.push_str(&whisper::sure_text(&reply, quiet).unwrap());
                    heard.push(' ');
                }
                let want = words(truth);
                let errors = edits(&want, &words(&heard)).min(want.len());
                if errors > 0 && only.as_deref() == Some(s.name) {
                    println!("  [{cond}] {truth} -> {heard}");
                }
                e += errors;
                n += want.len();
            }
            line += &format!(" {cond}: {:5.1}%", 100.0 * e as f32 / n as f32);
            all_e += e;
            all_n += n;
        }
        println!("{line} | all: {:.1}%", 100.0 * all_e as f32 / all_n as f32);
    }
}

#[test]
fn counts_word_edits() {
    assert_eq!(
        edits(&words("Open the file."), &words("open a the file")),
        1
    );
    assert_eq!(edits(&words("stop"), &words("")), 1);
}
