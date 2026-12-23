//! User settings in `%APPDATA%\Glint\config.json`.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::Path;

/// When Glint asks before it acts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AskBefore {
    /// Never ask.
    Nothing,
    /// Pay, delete and run.
    Costly,
    /// Pay, delete, run, send, move, record.
    #[default]
    Sensitive,
    /// Every click, key and typed line.
    Everything,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// A `glint_ai::ProviderId::as_str` value. A String keeps config free of provider changes.
    pub provider: String,
    pub model: String,
    /// ChatGPT service level: empty, `priority` or `ultrafast`.
    pub speed: String,
    /// `on` lets a local model take single clicks and the cloud model batch steps.
    /// Anything else is off: the local model failed the escalation test, see docs/bench.md.
    pub hybrid: String,
    /// Let a local provider run multi-step tasks. Every click and key then needs approval.
    pub local_loop: bool,
    /// A cloud model may propose one PowerShell line. Each one needs a click.
    pub free_commands: bool,
    pub ask_before: AskBefore,
    /// en, ko, zh-Hans or zh-Hant.
    pub language: String,
    pub open_at_login: bool,
    pub update_check: bool,
    pub hotkey: String,
    pub dictate_hotkey: String,
    pub whisper_exe: String,
    pub whisper_model: String,
    /// Dictation language: `auto` or a Whisper code. Separate from the UI language.
    pub speech_language: String,
    /// Keep the audio of the last spoken line in one local file, to measure accuracy.
    pub save_dictation_audio: bool,
    /// Microphone name. Empty: the Windows default.
    pub mic_device: String,
    pub llama_exe: String,
    pub llama_model: String,
    pub display_index: usize,
    /// First-run window finished.
    pub setup_done: bool,
    /// Pointer glide speed, 0.5 to 3.
    pub mouse_speed: f32,
    /// Act without asking. Cleared at start unless `keep_autonomous` is set.
    pub autonomous: bool,
    pub keep_autonomous: bool,
    /// Do not ask before delete or close, also in autonomous mode and saved workflows.
    pub skip_delete_confirm: bool,
    /// Custom provider address.
    pub base_url: String,
    /// Extra instructions for the model.
    pub instructions: String,
    /// Names of saved secrets. Values live in Credential Manager.
    pub secret_names: Vec<String>,
    pub version: u32,
    /// Fields this build does not know. Kept so a newer or older build loses nothing.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

pub const CONFIG_VERSION: u32 = 2;

impl Default for Config {
    fn default() -> Self {
        Self {
            provider: "openai".into(),
            model: String::new(),
            speed: String::new(),
            hybrid: String::new(),
            local_loop: false,
            free_commands: true,
            ask_before: AskBefore::default(),
            language: "en".into(),
            open_at_login: false,
            update_check: true,
            hotkey: "ctrl+space".into(),
            dictate_hotkey: "ctrl+alt+space".into(),
            whisper_exe: String::new(),
            whisper_model: String::new(),
            speech_language: "auto".into(),
            save_dictation_audio: false,
            mic_device: String::new(),
            llama_exe: String::new(),
            llama_model: String::new(),
            display_index: 0,
            setup_done: false,
            mouse_speed: 1.0,
            autonomous: false,
            keep_autonomous: false,
            skip_delete_confirm: false,
            base_url: String::new(),
            instructions: String::new(),
            secret_names: Vec::new(),
            version: CONFIG_VERSION,
            extra: Map::new(),
        }
    }
}

impl Config {
    pub fn hybrid_on(&self) -> bool {
        self.hybrid == "on"
    }

    /// A missing or broken file gives the defaults.
    pub fn load(path: &Path) -> Config {
        let mut c: Config = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        // 1 -> 2: a cloud provider means cloud only, until hybrid is turned on again
        if c.version < 2 {
            c.hybrid.clear();
        }
        c.version = CONFIG_VERSION;
        c
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(path, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("glint-{name}-{}-{n}", std::process::id()))
    }

    #[test]
    fn round_trip_keeps_unknown_fields() {
        let dir = temp("config");
        let path = dir.join("config.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            &path,
            r#"{"provider":"gemini","ask_before":"costly","future":{"a":1}}"#,
        )
        .unwrap();
        let mut c = Config::load(&path);
        assert_eq!(c.provider, "gemini");
        assert_eq!(c.ask_before, AskBefore::Costly);
        assert!(c.update_check);
        c.skip_delete_confirm = true;
        c.save(&path).unwrap();
        let back = Config::load(&path);
        assert_eq!(back, c);
        assert!(back.extra.contains_key("future"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn old_hybrid_setting_is_turned_off_once() {
        let dir = temp("hybrid");
        let path = dir.join("config.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, r#"{"hybrid":"on","version":1}"#).unwrap();
        let mut c = Config::load(&path);
        assert!(!c.hybrid_on());
        c.hybrid = "on".into();
        c.save(&path).unwrap();
        assert!(Config::load(&path).hybrid_on());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn broken_file_gives_defaults() {
        let dir = temp("broken");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        std::fs::write(&path, "{nope").unwrap();
        assert_eq!(Config::load(&path), Config::default());
        std::fs::remove_dir_all(dir).ok();
    }
}
