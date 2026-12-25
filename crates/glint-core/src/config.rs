//! User settings in `%APPDATA%\Glint\config.json`.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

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

/// How fast Glint acts. It changes waits and the pointer only: no check and no approval reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionSpeed {
    Deliberate,
    #[default]
    Balanced,
    Fast,
}

impl ActionSpeed {
    /// The longest wait for the effect of an action. `ms` is the wait of Balanced.
    pub fn limit(self, ms: u64) -> u64 {
        match self {
            Self::Deliberate => ms * 2,
            Self::Balanced => ms,
            Self::Fast => ms * 2 / 3,
        }
    }

    /// Factor for the pointer glide.
    pub fn glide(self) -> f32 {
        match self {
            Self::Deliberate => 0.5,
            Self::Balanced => 1.0,
            Self::Fast => 2.0,
        }
    }

    /// Deliberate only: time for the user to look at the result. The next action is checked after
    /// it, never before.
    pub async fn rest(self) {
        if self == Self::Deliberate {
            tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// A `glint_ai::ProviderId::as_str` value. A String keeps config free of provider changes.
    pub provider: String,
    pub model: String,
    /// Service level. ChatGPT: empty, `priority` or `ultrafast`. OpenAI: empty or `fast`.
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
    pub action_speed: ActionSpeed,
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
    /// AI services that the user agreed to send data to.
    pub consent: Vec<String>,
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
            action_speed: ActionSpeed::default(),
            autonomous: false,
            keep_autonomous: false,
            skip_delete_confirm: false,
            base_url: String::new(),
            instructions: String::new(),
            secret_names: Vec::new(),
            consent: Vec::new(),
            version: CONFIG_VERSION,
            extra: Map::new(),
        }
    }
}

impl Config {
    pub fn hybrid_on(&self) -> bool {
        self.hybrid == "on"
    }

    /// `load_checked` without the warning.
    pub fn load(path: &Path) -> Config {
        Self::load_checked(path).0
    }

    /// A missing file gives the defaults. A damaged file gives the last saved copy, or the
    /// defaults, and a warning for the user. This only reads: `save` puts a damaged file aside.
    pub fn load_checked(path: &Path) -> (Config, Option<String>) {
        let (mut c, warning) = match std::fs::read_to_string(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Config::default(), None),
            read => match read.ok().and_then(|s| parse(&s)) {
                Some((c, bad)) if bad.is_empty() => (c, None),
                Some((c, bad)) => {
                    let text = format!(
                        "Some settings are not valid and have their default value now: {}.",
                        bad.join(", ")
                    );
                    (c, Some(text))
                }
                None => match std::fs::read_to_string(beside(path, "bak"))
                    .ok()
                    .and_then(|s| parse(&s))
                {
                    Some((c, _)) => (
                        c,
                        Some("The settings file is damaged. Glint uses the last saved copy. Save the settings to repair the file.".into()),
                    ),
                    None => (
                        Config::default(),
                        Some("The settings file is damaged and there is no saved copy. Glint uses the default settings.".into()),
                    ),
                },
            },
        };
        // 1 -> 2: a cloud provider means cloud only, until hybrid is turned on again
        if c.version < 2 {
            c.hybrid.clear();
        }
        c.version = CONFIG_VERSION;
        (c, warning)
    }

    /// Replace the file in one step, so a crash leaves the old or the new settings.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        // two threads of one process share the name of the temporary file
        static SAVING: Mutex<()> = Mutex::new(());
        let _one = SAVING.lock().unwrap_or_else(|e| e.into_inner());
        if std::fs::read(path).is_ok_and(|b| serde_json::from_slice::<Map<_, Value>>(&b).is_err()) {
            std::fs::rename(path, beside(path, "damaged"))?;
        }
        replace(path, &text)?;
        // The copy holds these settings, not the ones before: an old copy could bring back
        // a permission that the user turned off.
        let bak = beside(path, "bak");
        if replace(&bak, &text).is_err() {
            let _ = std::fs::remove_file(bak);
        }
        Ok(())
    }
}

/// `config.json` with one more extension.
fn beside(path: &Path, ext: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(ext);
    name.into()
}

fn replace(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = beside(path, &format!("{}.tmp", std::process::id()));
    let done = std::fs::File::create(&tmp)
        .and_then(|mut f| {
            f.write_all(text.as_bytes())?;
            f.sync_all()
        })
        .and_then(|_| std::fs::rename(&tmp, path));
    if done.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    done
}

/// The settings, and the names of the fields whose value this build cannot read.
fn parse(text: &str) -> Option<(Config, Vec<String>)> {
    let mut map: Map<String, Value> = serde_json::from_str(text).ok()?;
    let mut bad = Vec::new();
    map.retain(|k, v| {
        let one = Map::from_iter([(k.clone(), v.clone())]);
        let good = serde_json::from_value::<Config>(Value::Object(one)).is_ok();
        if !good {
            bad.push(k.clone());
        }
        good
    });
    Some((serde_json::from_value(Value::Object(map)).ok()?, bad))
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
    fn old_files_load_and_only_the_waits_follow_the_action_speed() {
        use ActionSpeed::*;
        let of = |text: &str| parse(text).unwrap();
        assert_eq!(of("{}").0.action_speed, Balanced);
        assert_eq!(of(r#"{"action_speed":"fast"}"#).0.action_speed, Fast);
        let (c, bad) = of(r#"{"action_speed":"warp"}"#);
        assert_eq!(
            (c.action_speed, bad),
            (Balanced, vec!["action_speed".into()])
        );
        assert_eq!(Balanced.limit(1500), 1500);
        assert_eq!(Balanced.glide(), 1.0);
        assert!(Fast.limit(400) < 400 && Deliberate.limit(400) > 400);
        assert!(Fast.glide() > 1.0 && Deliberate.glide() < 1.0);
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
        let (c, warning) = Config::load_checked(&path);
        assert_eq!(c, Config::default());
        assert!(warning.unwrap().contains("no saved copy"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn broken_file_uses_the_saved_copy_and_is_kept() {
        let dir = temp("backup");
        let path = dir.join("config.json");
        assert_eq!(Config::load_checked(&path), (Config::default(), None));
        let good = Config {
            provider: "gemini".into(),
            ..Default::default()
        };
        good.save(&path).unwrap();
        assert_eq!(Config::load_checked(&path), (good.clone(), None));
        std::fs::write(&path, "{\"provider\":\"gem").unwrap();
        let (c, warning) = Config::load_checked(&path);
        assert_eq!(c, good);
        assert!(warning.unwrap().contains("last saved copy"));
        c.save(&path).unwrap();
        assert_eq!(Config::load_checked(&path), (good, None));
        let kept = std::fs::read_to_string(dir.join("config.json.damaged")).unwrap();
        assert_eq!(kept, "{\"provider\":\"gem");
        // config.json, .bak and .damaged: no temporary file stays
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn one_unknown_value_keeps_the_other_settings() {
        let dir = temp("enum");
        let path = dir.join("config.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            &path,
            r#"{"provider":"gemini","ask_before":"later","setup_done":true,"future":1}"#,
        )
        .unwrap();
        let (c, warning) = Config::load_checked(&path);
        assert_eq!(c.ask_before, AskBefore::default());
        assert!(c.provider == "gemini" && c.setup_done && c.extra.contains_key("future"));
        assert!(warning.unwrap().contains("ask_before"));
        std::fs::remove_dir_all(dir).ok();
    }
}
