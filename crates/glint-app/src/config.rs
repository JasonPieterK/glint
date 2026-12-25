//! Paths and the shared Config. The data folder is %APPDATA%\Glint.
use glint_audio::dictation::WhisperCfg;
use glint_core::config::Config;
use glint_core::errors::GlintError;
use std::path::PathBuf;
use std::sync::Mutex;

/// Problems the pill has not shown yet.
static WARNINGS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn warn(text: impl Into<String>) {
    let text = text.into();
    let mut all = WARNINGS.lock().unwrap_or_else(|e| e.into_inner());
    if !all.contains(&text) {
        all.push(text);
    }
}

/// The new problems. The pill shows them.
pub fn take_warnings() -> Vec<GlintError> {
    std::mem::take(&mut *WARNINGS.lock().unwrap_or_else(|e| e.into_inner()))
        .into_iter()
        .map(Into::into)
        .collect()
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Glint")
}

pub fn path() -> PathBuf {
    data_dir().join("config.json")
}

/// Autonomous mode does not survive a restart unless the user said so.
pub fn load() -> Config {
    let (mut c, warning) = Config::load_checked(&path());
    if let Some(text) = warning {
        warn(text);
    }
    if c.autonomous && !c.keep_autonomous {
        c.autonomous = false;
        save(&c);
    }
    c
}

pub fn save(c: &Config) {
    if let Err(e) = c.save(&path()) {
        warn(format!("The settings were not saved: {e}"));
    }
}

/// The `vendor` folder next to the exe, or two levels up for a cargo build.
pub fn vendor_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [dir.join("vendor"), dir.join("..").join("..").join("vendor")]
        .into_iter()
        .find(|p| p.is_dir())
}

fn or_vendor(set: &str, sub: &str, file: &str) -> PathBuf {
    if !set.is_empty() {
        return set.into();
    }
    vendor_dir()
        .map(|v| v.join(sub).join(file))
        .filter(|p| p.exists())
        .unwrap_or_else(|| format!("REPLACE_ME_{}", file.to_uppercase()).into())
}

pub fn last_audio() -> PathBuf {
    data_dir().join("last-dictation.wav")
}

pub fn whisper(c: &Config) -> WhisperCfg {
    WhisperCfg {
        exe: or_vendor(&c.whisper_exe, "whisper", "whisper-server.exe"),
        model: or_vendor(&c.whisper_model, "whisper", "ggml-base-q5_1.bin"),
        gpu: whisper_gpu(c),
        language: c.speech_language.clone(),
        // `auto` picks between these two only
        preferred: vec!["en".into(), "id".into()],
        save: c.save_dictation_audio.then(last_audio),
        prompt: prompt(),
        mic: c.mic_device.clone(),
    }
}

/// Names Whisper should expect. A plain list, not a sentence that noise could repeat
/// as a command.
fn prompt() -> String {
    let mut names = vec!["Glint".to_string()];
    for w in glint_win::apps::list_windows() {
        let name = w.process_name.trim_end_matches(".exe").to_string();
        if name.len() > 2 && !names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            names.push(name);
        }
    }
    names.truncate(16);
    for n in ["Chrome", "Spotify", "WhatsApp", "YouTube"] {
        if !names.iter().any(|x| x.eq_ignore_ascii_case(n)) {
            names.push(n.to_string());
        }
    }
    format!("{}.", names.join(", "))
}

/// The bundled CUDA server and large model. None when the user set a path of their
/// own, the files are missing, or there is no NVIDIA driver.
fn whisper_gpu(c: &Config) -> Option<(PathBuf, PathBuf)> {
    if !c.whisper_exe.is_empty() || !c.whisper_model.is_empty() {
        return None;
    }
    let driver = PathBuf::from(std::env::var_os("SystemRoot")?).join("System32\\nvcuda.dll");
    let dir = vendor_dir()?.join("whisper");
    let exe = dir.join("cuda").join("whisper-server.exe");
    let model = dir.join("ggml-large-v3-turbo-q5_0.bin");
    (driver.is_file() && exe.is_file() && model.is_file()).then_some((exe, model))
}

/// Paths for the bundled llama-server, as the JSON `LocalConfig` reads. Err when nothing is found.
pub fn local_json(c: &Config) -> Result<serde_json::Value, String> {
    let dir = vendor_dir().map(|v| v.join("llama"));
    let find = |prefix: bool| -> Option<PathBuf> {
        std::fs::read_dir(dir.as_ref()?)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| {
                let n = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                n.ends_with(".gguf") && n.starts_with("mmproj") == prefix
            })
    };
    let server = if c.llama_exe.is_empty() {
        dir.as_ref().map(|d| d.join("llama-server.exe"))
    } else {
        Some(c.llama_exe.clone().into())
    };
    let model = if c.llama_model.is_empty() {
        find(false)
    } else {
        Some(c.llama_model.clone().into())
    };
    match (server, model) {
        (Some(s), Some(m)) if s.exists() && m.exists() => {
            // the vision projector sits beside the model and is optional
            let mm = m
                .parent()
                .and_then(|d| std::fs::read_dir(d).ok())
                .and_then(|r| {
                    r.flatten().map(|e| e.path()).find(|p| {
                        p.file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.to_lowercase().starts_with("mmproj"))
                    })
                });
            Ok(serde_json::json!({ "server_path": s, "model_path": m, "mmproj_path": mm }))
        }
        _ => Err("The local model files were not found. Set them in Settings.".into()),
    }
}
