//! Local `whisper-server.exe` child process and its HTTP API.
use crate::Result;
use std::net::TcpListener;
use std::os::windows::io::AsHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Where to find Whisper and how to use it.
#[derive(Clone, Debug, Default)]
pub struct WhisperCfg {
    /// CPU server and model. Also the fallback when the GPU set does not start.
    pub exe: PathBuf,
    pub model: PathBuf,
    /// CUDA server and large model, on a PC with an NVIDIA driver.
    pub gpu: Option<(PathBuf, PathBuf)>,
    /// Speech language: `auto` or a Whisper code such as `en` or `id`.
    pub language: String,
    /// With `auto`: the languages the user speaks, the first one wins a doubt.
    pub preferred: Vec<String>,
    /// Words to expect, such as app names.
    pub prompt: String,
    /// Microphone name. Empty: the Windows default.
    pub mic: String,
    /// Where to keep the audio of the last spoken line. None keeps nothing.
    pub save: Option<PathBuf>,
}

type Key = (PathBuf, PathBuf, Option<(PathBuf, PathBuf)>);
static WARM: Mutex<Option<(Key, Arc<WhisperServer>)>> = Mutex::new(None);

/// The running server for `cfg`. It starts one on the first call and keeps it loaded.
/// Blocks while the model loads.
pub fn shared(cfg: &WhisperCfg) -> Result<Arc<WhisperServer>> {
    let key = (cfg.exe.clone(), cfg.model.clone(), cfg.gpu.clone());
    let mut warm = WARM.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((k, server)) = warm.as_ref()
        && *k == key
        && server.alive()
    {
        return Ok(server.clone());
    }
    *warm = None;
    let gpu = cfg
        .gpu
        .as_ref()
        .and_then(|(exe, model)| WhisperServer::start(exe, model).ok());
    let server = match gpu {
        Some(s) => s,
        None => WhisperServer::start(&cfg.exe, &cfg.model)?,
    };
    // The first inference on a GPU is slow. Spend it on silence.
    let _ = server.infer(crate::wav_from_f32(&[0.0; 16_000]), "en", "");
    let server = Arc::new(server);
    *warm = Some((key, server.clone()));
    Ok(server)
}

/// Stock phrases that Whisper invents from silence.
const HALLUCINATIONS: [&str; 18] = [
    "you",
    "bye",
    "thank you",
    "thank you very much",
    "thanks for watching",
    "thank you for watching",
    "please subscribe",
    "subtitles by the amara org community",
    "terima kasih",
    "terima kasih sudah menonton",
    "terima kasih telah menonton",
    "sampai jumpa di video selanjutnya",
    "thanks",
    "so",
    "um",
    "uh",
    "hmm",
    "oh",
];

/// True for text that Whisper invents from silence and noise.
pub fn is_invented(text: &str) -> bool {
    let words = text
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    words.is_empty() || HALLUCINATIONS.contains(&words.as_str())
}

/// The language of the last accepted clip.
static LAST: Mutex<String> = Mutex::new(String::new());

/// With `auto`, the language to run again in when the guess is not one the user speaks.
/// None keeps the reply.
fn redo(json: &str, preferred: &[String], last: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let probs = v["language_probabilities"].as_object()?;
    let p = |code: &str| probs.get(code).and_then(|p| p.as_f64()).unwrap_or(0.0);
    let top = probs.keys().max_by(|a, b| p(a).total_cmp(&p(b)))?.as_str();
    if preferred.is_empty() || preferred.iter().any(|c| c == top) {
        return None;
    }
    // Indonesian is often heard as Malay
    if top == "ms" && preferred.iter().any(|c| c == "id") {
        return Some("id".into());
    }
    preferred
        .iter()
        .filter(|c| p(c) > 0.05)
        .max_by(|a, b| p(a).total_cmp(&p(b)))
        .or_else(|| preferred.iter().find(|c| *c == last))
        .or_else(|| preferred.first())
        .cloned()
}

/// The most likely language of a `verbose_json` reply.
fn top_language(json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let probs = v["language_probabilities"].as_object()?;
    let p = |code: &str| probs[code].as_f64().unwrap_or(0.0);
    probs.keys().max_by(|a, b| p(a).total_cmp(&p(b))).cloned()
}

/// What was heard, and the language it was read in.
pub struct Heard {
    pub text: String,
    pub language: String,
}

/// The sure part of a `verbose_json` reply. `quiet` marks a clip that is mostly silence.
pub(crate) fn sure_text(json: &str, quiet: bool) -> Result<String> {
    let v: serde_json::Value = serde_json::from_str(json)?;
    let segments = v["segments"].as_array().ok_or("no segments in the reply")?;
    let mut out = String::new();
    for s in segments {
        let text = s["text"].as_str().unwrap_or("");
        let no_speech = s["no_speech_prob"].as_f64().unwrap_or(0.0);
        let logprob = s["avg_logprob"].as_f64().unwrap_or(0.0);
        let t = text.trim();
        // Whisper prints [BLANK_AUDIO] and similar tags for silence
        if t.starts_with('[') || t.starts_with('(') {
            continue;
        }
        // Noise passes both numbers above: its words have a low probability ("So", 0.30).
        let words: Vec<f64> = s["words"]
            .as_array()
            .map(|w| w.iter().filter_map(|w| w["probability"].as_f64()).collect())
            .unwrap_or_default();
        let guessed = !words.is_empty() && words.iter().sum::<f64>() / (words.len() as f64) < 0.4;
        if guessed || logprob < -1.0 || (no_speech > 0.6 && logprob < -0.4) {
            continue;
        }
        if quiet && is_invented(t) {
            continue;
        }
        out.push_str(text);
    }
    Ok(out.split_whitespace().collect::<Vec<_>>().join(" "))
}
pub const MODEL_FILE: &str = "ggml-base-q5_1.bin";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A running whisper server. Dropping it kills the process.
pub struct WhisperServer {
    child: Mutex<Child>,
    base: String,
    http: reqwest::blocking::Client,
}

impl WhisperServer {
    /// Start `exe` with `model` on a free local port and wait up to 60 s until it answers.
    pub fn start(exe: &Path, model: &Path) -> Result<Self> {
        let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        let mut child = Command::new(exe)
            .args(["-m"])
            .arg(model)
            .args(["--host", "127.0.0.1", "--port", &port.to_string()])
            .args(["--language", "auto", "--suppress-nst"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
        glint_win::job::kill_with_parent(child.as_handle());
        let base = format!("http://127.0.0.1:{port}");
        let http = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(120))
            .build()?;
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(status) = child.try_wait()? {
                return Err(format!("whisper-server exited early: {status}").into());
            }
            if http.get(&base).send().is_ok() {
                return Ok(Self {
                    child: Mutex::new(child),
                    base,
                    http,
                });
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                return Err("whisper-server did not become ready in 60 s".into());
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    fn alive(&self) -> bool {
        let mut child = self.child.lock().unwrap_or_else(|e| e.into_inner());
        matches!(child.try_wait(), Ok(None))
    }

    /// Transcribe a WAV file (see [`crate::wav_from_f32`]). Unsure segments are left out.
    pub fn transcribe(&self, wav: Vec<u8>, cfg: &WhisperCfg, quiet: bool) -> Result<Heard> {
        let auto = cfg.language.is_empty() || cfg.language == "auto";
        let language = if auto { "auto" } else { &cfg.language };
        let mut reply = self.infer(wav.clone(), language, &cfg.prompt)?;
        let mut used = language.to_string();
        if auto {
            used = top_language(&reply).unwrap_or(used);
            let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(code) = redo(&reply, &cfg.preferred, &last) {
                reply = self.infer(wav, &code, &cfg.prompt)?;
                used = code;
            } else if let Ok(v) = serde_json::from_str::<serde_json::Value>(&reply)
                && let Some(probs) = v["language_probabilities"].as_object()
                && let Some(code) = cfg.preferred.iter().find(|c| {
                    probs
                        .get(c.as_str())
                        .and_then(|p| p.as_f64())
                        .is_some_and(|p| p > 0.5)
                })
            {
                last.clone_from(code);
            }
        }
        Ok(Heard {
            text: sure_text(&reply, quiet)?,
            language: used,
        })
    }

    fn infer(&self, wav: Vec<u8>, language: &str, prompt: &str) -> Result<String> {
        self.infer_beam(wav, language, prompt, "5")
    }

    pub(crate) fn infer_beam(
        &self,
        wav: Vec<u8>,
        language: &str,
        prompt: &str,
        beam: &str,
    ) -> Result<String> {
        let part = reqwest::blocking::multipart::Part::bytes(wav)
            .file_name("audio.wav")
            .mime_str("audio/wav")?;
        let form = reqwest::blocking::multipart::Form::new()
            .part("file", part)
            .text("response_format", "verbose_json")
            .text("language", language.to_string())
            .text("prompt", prompt.to_string())
            .text("beam_size", beam.to_string())
            .text("temperature", "0");
        let res = self
            .http
            .post(format!("{}/inference", self.base))
            .multipart(form)
            .send()?
            .error_for_status()?;
        Ok(res.text()?)
    }
}

impl Drop for WhisperServer {
    fn drop(&mut self) {
        let child = self.child.get_mut().unwrap_or_else(|e| e.into_inner());
        let _ = child.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(text: &str, no_speech: f64, logprob: f64) -> String {
        serde_json::json!({"segments": [
            {"text": text, "no_speech_prob": no_speech, "avg_logprob": logprob}
        ]})
        .to_string()
    }

    #[test]
    fn drops_unsure_and_invented_text() {
        let keep = |t, n, l, q| sure_text(&reply(t, n, l), q).unwrap();
        assert_eq!(keep(" Open the  file.", 0.0, -0.2, false), "Open the file.");
        assert_eq!(keep(" Hello.", 0.9, -0.8, false), "");
        assert_eq!(keep(" Hello.", 0.0, -1.5, false), "");
        assert_eq!(keep(" [BLANK_AUDIO]", 0.0, -0.1, false), "");
        assert_eq!(keep(" Thank you.", 0.0, -0.2, true), "");
        assert_eq!(keep(" Thank you.", 0.0, -0.2, false), "Thank you.");
        assert_eq!(keep(" Open it.", 0.0, -0.2, true), "Open it.");
        let noise =
            r#"{"segments":[{"text":" So","avg_logprob":-0.4,"words":[{"probability":0.3}]}]}"#;
        assert_eq!(sure_text(noise, false).unwrap(), "");
        assert!(sure_text("{}", false).is_err());
    }

    #[test]
    fn a_wrong_language_guess_is_run_again() {
        let pref = ["en".to_string(), "id".to_string()];
        let r = |p: &str| redo(&format!(r#"{{"language_probabilities":{p}}}"#), &pref, "id");
        assert_eq!(r(r#"{"en":0.9}"#), None);
        assert_eq!(r(r#"{"nl":0.5,"id":0.3}"#), Some("id".into()));
        assert_eq!(r(r#"{"ms":0.8}"#), Some("id".into()));
        assert_eq!(r(r#"{"cy":0.8}"#), Some("id".into()));
        assert_eq!(redo("{}", &pref, ""), None);
    }
}
