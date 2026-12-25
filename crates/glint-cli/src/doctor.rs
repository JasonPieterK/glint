//! `doctor`: read-only diagnostics. Nothing here changes settings or sends input.
use glint_core::config::Config;
use glint_core::errors::{GlintError, UNKNOWN};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
pub enum Level {
    Ok,
    Warn,
    Fail,
}

impl Level {
    fn label(self) -> &'static str {
        match self {
            Level::Ok => "OK",
            Level::Warn => "WARN",
            Level::Fail => "FAIL",
        }
    }
}

pub struct Check {
    pub name: &'static str,
    pub level: Level,
    pub detail: String,
}

fn check(name: &'static str, level: Level, detail: impl Into<String>) -> Check {
    Check {
        name,
        level,
        detail: detail.into(),
    }
}

/// An empty value or the REPLACE_ME placeholder counts as not set.
fn is_set(v: &str) -> bool {
    !v.trim().is_empty() && !v.contains("REPLACE_ME")
}

/// Nearest `vendor` folder: next to the exe, or up the tree (repo layout under target\\debug).
fn vendor_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors()
        .skip(1)
        .map(|d| d.join("vendor"))
        .find(|d| d.is_dir())
}

/// The configured path, else the file under `vendor` when it exists, else empty.
pub fn path_or_default(value: &str, rel: &str) -> String {
    if is_set(value) {
        return value.to_string();
    }
    vendor_dir()
        .map(|d| d.join(rel))
        .filter(|p| p.is_file())
        .map(|p| p.display().to_string())
        .unwrap_or_default()
}

pub const WHISPER_EXE: &str = r"whisper\whisper-server.exe";
pub const WHISPER_MODEL: &str = r"whisper\ggml-base-q5_1.bin";
pub const LLAMA_EXE: &str = r"llama\llama-server.exe";
pub const LLAMA_MODEL: &str = r"llama\Qwen3VL-2B-Instruct-Q4_K_M.gguf";

fn windows_version() -> Check {
    let out = std::process::Command::new("cmd")
        .args(["/C", "ver"])
        .output()
        .ok();
    let text = out
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    // "Microsoft Windows [Version 10.0.26300.1234]"
    let build = text
        .split("Version ")
        .nth(1)
        .and_then(|s| s.trim_end_matches(']').split('.').nth(2))
        .and_then(|b| b.parse::<u32>().ok());
    match build {
        // Build 17763 is Windows 10 1809, the oldest the UI Automation and OCR calls need.
        Some(b) if b >= 17763 => check("Windows version", Level::Ok, text),
        Some(_) => check(
            "Windows version",
            Level::Fail,
            format!("{text} (needs Windows 10 1809 or newer)"),
        ),
        None => check("Windows version", Level::Warn, "could not read the version"),
    }
}

fn dpi() -> Check {
    match glint_win::window::set_dpi_aware() {
        Ok(()) => check("DPI awareness", Level::Ok, "per-monitor v2 set"),
        // Already set by a manifest or an earlier call also lands here.
        Err(e) => check(
            "DPI awareness",
            Level::Warn,
            format!("not changed: {}", e.message()),
        ),
    }
}

fn displays() -> Check {
    let n = glint_win::capture::monitors().len();
    if n > 0 {
        check("Displays", Level::Ok, format!("{n} found"))
    } else {
        check("Displays", Level::Fail, "none found")
    }
}

fn mic() -> Check {
    match glint_audio::mic::start() {
        Ok(_) => check("Microphone", Level::Ok, "input device opened"),
        Err(e) => check("Microphone", Level::Warn, format!("no usable mic: {e}")),
    }
}

fn uia() -> Check {
    match glint_win::uia::Uia::new() {
        Ok(_) => check("UI Automation", Level::Ok, "available"),
        Err(e) => check("UI Automation", Level::Fail, e.message()),
    }
}

fn hotkey(c: &Config) -> Check {
    match glint_win::hotkey::register(&c.hotkey) {
        Ok(_) => check("Hotkey", Level::Ok, format!("{} is free", c.hotkey)),
        Err(_) => check(
            "Hotkey",
            Level::Warn,
            format!("{} is taken or invalid (Glint may be running)", c.hotkey),
        ),
    }
}

fn vendor_path(name: &'static str, value: &str) -> Check {
    if !is_set(value) {
        check(name, Level::Warn, "not set (local features off)")
    } else if Path::new(value).is_file() {
        check(name, Level::Ok, value)
    } else {
        check(name, Level::Fail, format!("file not found: {value}"))
    }
}

/// Run `exe --version`, then `--help`, each up to 5 seconds. Any clean exit proves the program starts.
fn start_check(name: &'static str, exe: &str) -> Check {
    if !is_set(exe) || !Path::new(exe).is_file() {
        return check(name, Level::Warn, "skipped (path not usable)");
    }
    let mut last = check(name, Level::Warn, "no clean exit");
    for flag in ["--version", "--help"] {
        let spawned = std::process::Command::new(exe)
            .arg(flag)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        let mut child = match spawned {
            Ok(c) => c,
            Err(e) => return check(name, Level::Fail, format!("does not start: {e}")),
        };
        let start = Instant::now();
        last = loop {
            match child.try_wait() {
                Ok(Some(st)) if st.success() => {
                    return check(name, Level::Ok, format!("starts ({flag})"));
                }
                Ok(Some(st)) => break check(name, Level::Warn, format!("{flag} exited with {st}")),
                Ok(None) if start.elapsed() < Duration::from_secs(5) => {
                    std::thread::sleep(Duration::from_millis(50))
                }
                _ => {
                    let _ = child.kill();
                    break check(
                        name,
                        Level::Warn,
                        format!("{flag} did not exit in 5 seconds"),
                    );
                }
            }
        };
    }
    last
}

fn vc_runtime() -> Check {
    let dir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let missing: Vec<&str> = ["vcruntime140.dll", "msvcp140.dll"]
        .into_iter()
        .filter(|f| !Path::new(&dir).join("System32").join(f).is_file())
        .collect();
    if missing.is_empty() {
        check("VC++ runtime", Level::Ok, "found")
    } else {
        check(
            "VC++ runtime",
            Level::Warn,
            format!(
                "missing {} (install the VC++ 2015-2022 x64 redistributable)",
                missing.join(", ")
            ),
        )
    }
}

fn update(c: &Config, force: bool) -> Check {
    if !c.update_check {
        return check("Update check", Level::Ok, "turned off in config");
    }
    if !force && !glint_update::due() {
        return check(
            "Update check",
            Level::Ok,
            "skipped, checked in the last 24 hours (use --force)",
        );
    }
    let res = if force {
        glint_update::check()
    } else {
        glint_update::check_if_due(true)
    };
    match res {
        Ok(None) => check(
            "Update check",
            Level::Ok,
            format!("v{} is current", glint_update::current_version()),
        ),
        Ok(Some(r)) => check(
            "Update check",
            Level::Warn,
            format!("v{} is available, run `glint-cli update`", r.version),
        ),
        Err(e) => check("Update check", Level::Warn, format!("failed: {e}")),
    }
}

/// Run every check. Blocking: call it outside an async runtime.
pub fn run(cfg_path: &Path, c: &Config, force: bool) -> Vec<Check> {
    let cfg_note = if cfg_path.is_file() {
        cfg_path.display().to_string()
    } else {
        format!("{} (not created yet, defaults in use)", cfg_path.display())
    };
    let (we, wm) = (
        path_or_default(&c.whisper_exe, WHISPER_EXE),
        path_or_default(&c.whisper_model, WHISPER_MODEL),
    );
    let (le, lm) = (
        path_or_default(&c.llama_exe, LLAMA_EXE),
        path_or_default(&c.llama_model, LLAMA_MODEL),
    );
    vec![
        windows_version(),
        dpi(),
        displays(),
        mic(),
        uia(),
        hotkey(c),
        check("Config file", Level::Ok, cfg_note),
        vendor_path("Whisper exe", &we),
        vendor_path("Whisper model", &wm),
        vendor_path("Llama exe", &le),
        vendor_path("Llama model", &lm),
        start_check("Whisper start", &we),
        start_check("Llama start", &le),
        vc_runtime(),
        update(c, force),
    ]
}

/// The error of a failed check.
fn error(c: &Check) -> Option<GlintError> {
    let id = match c.name {
        _ if c.level != Level::Fail => return None,
        "Displays" => "GL-WIN-005",
        "Windows version" => "GL-WIN-017",
        "Whisper exe" | "Whisper model" => "GL-LOC-003",
        "Whisper start" => "GL-LOC-004",
        "Llama exe" | "Llama model" => "GL-LOC-001",
        "Llama start" => "GL-LOC-002",
        _ => UNKNOWN,
    };
    Some(GlintError::new(id, c.detail.as_str()))
}

pub fn table(checks: &[Check], lang: &str) -> String {
    let w = checks.iter().map(|c| c.name.len()).max().unwrap_or(0);
    checks
        .iter()
        .map(|c| {
            let e = error(c).map_or(String::new(), |e| format!(". {} {}", e.next(lang), e.id()));
            format!("{:<4}  {:<w$}  {}{e}\n", c.level.label(), c.name, c.detail)
        })
        .collect()
}

pub fn json(checks: &[Check], lang: &str) -> Value {
    json!(
        checks
            .iter()
            .map(|c| {
                let mut v = json!({"check": c.name, "status": c.level.label(), "detail": c.detail});
                if let Some(e) = error(c) {
                    v["code"] = json!(e.id());
                    v["error"] = json!(e.message(lang));
                    v["next"] = json!(e.next(lang));
                }
                v
            })
            .collect::<Vec<_>>()
    )
}

pub fn has_fail(checks: &[Check]) -> bool {
    checks.iter().any(|c| c.level == Level::Fail)
}
