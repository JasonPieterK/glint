//! Saved workflows: the steps of a finished run, stored as JSON and replayed without the AI.
use crate::agent::{Outcome, Status, judge, run_local, step_text};
use crate::commands::{Command, parse_step};
use crate::desktop::Desktop;
use crate::i18n::t;
use crate::safety::{Risk, Told, UiHooks, confirm_destructive, secret_names};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const MAX_STEPS: usize = 40;

/// Starts the line of an action that has no line `parse_step` can read.
const NOT_SAVED: &str = "not saved: ";

/// The line of a step that ran. None for a step that changed nothing and cannot be replayed.
pub(crate) fn saved_line(cmd: &Command) -> Option<String> {
    cmd.to_line().or_else(|| {
        let what = match cmd {
            Command::Window(w) => w.question(),
            Command::PowerShell(line, _) => format!("powershell {line}"),
            _ => return None,
        };
        Some(format!("{NOT_SAVED}{what}"))
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Workflow {
    pub name: String,
    /// Local command lines, see `commands::parse_step`.
    pub steps: Vec<String>,
    /// Watched steps. When present they are replayed, and `steps` only describes them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub taught: Vec<crate::teach::Step>,
}

/// A spoken workflow request.
#[derive(Clone, Debug, PartialEq)]
pub enum WorkflowCmd {
    Save(String),
    Run(String),
    List,
    Delete(String),
    /// A taught workflow again, this many list items further down.
    Next(String, usize),
}

/// Lowercase letters, digits and dashes only. Blocks path tricks like `..\x`.
pub fn clean_name(name: &str) -> Option<String> {
    let n: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    let n = n.trim_matches('-').to_string();
    (!n.is_empty() && n.len() <= 48).then_some(n)
}

pub fn parse_workflow_cmd(text: &str) -> Option<WorkflowCmd> {
    let t = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
    if t == "list workflows" {
        return Some(WorkflowCmd::List);
    }
    let name = |p: &str| t.strip_prefix(p).and_then(clean_name);
    if let Some(n) = name("jalankan workflow ")
        .or_else(|| name("jalankan langkah "))
        .or_else(|| name("run steps "))
    {
        return Some(WorkflowCmd::Run(n));
    }
    name("save workflow ")
        .map(WorkflowCmd::Save)
        .or_else(|| name("run workflow ").map(WorkflowCmd::Run))
        .or_else(|| name("delete workflow ").map(WorkflowCmd::Delete))
}

impl Workflow {
    /// Build from a run. None when the run did not finish or had no replayable step.
    pub fn from_outcome(name: &str, out: &Outcome) -> Option<Workflow> {
        let name = clean_name(name)?;
        let steps: Vec<String> = out.steps.iter().take(MAX_STEPS).cloned().collect();
        (out.status == Status::Done && !steps.is_empty()).then_some(Workflow {
            name,
            steps,
            taught: Vec::new(),
        })
    }
}

pub struct Store {
    dir: PathBuf,
}

impl Store {
    /// `dir` is `%APPDATA%\Glint\workflows` in the app, a temp dir in tests.
    pub fn new(dir: &Path) -> Store {
        Store {
            dir: dir.to_path_buf(),
        }
    }

    fn file(&self, name: &str) -> Option<PathBuf> {
        Some(self.dir.join(format!("{}.json", clean_name(name)?)))
    }

    pub fn save(&self, w: &Workflow) -> std::io::Result<()> {
        let bad = || std::io::Error::new(std::io::ErrorKind::InvalidInput, "bad workflow name");
        let path = self.file(&w.name).ok_or_else(bad)?;
        std::fs::create_dir_all(&self.dir)?;
        std::fs::write(
            path,
            serde_json::to_string_pretty(w).map_err(std::io::Error::other)?,
        )
    }

    pub fn load(&self, name: &str) -> Option<Workflow> {
        serde_json::from_str(&std::fs::read_to_string(self.file(name)?).ok()?).ok()
    }

    pub fn list(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                e.path()
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(String::from)
            })
            .collect();
        names.sort();
        names
    }

    pub fn delete(&self, name: &str) -> bool {
        self.file(name)
            .is_some_and(|p| std::fs::remove_file(p).is_ok())
    }
}

/// Replay every step. Stops at the first failed step or on a stop request.
/// Every risky step asks, in every mode. The user can turn off the question for delete and close.
pub async fn replay(
    w: &Workflow,
    d: &dyn Desktop,
    display: usize,
    hooks: &dyn UiHooks,
    skip_delete_confirm: bool,
    lang: &str,
) -> Result<(), String> {
    if !w.taught.is_empty() {
        return crate::teach::replay(&w.taught, 0, d, hooks, lang, crate::teach::TRIES).await;
    }
    let stop = hooks.stop();
    for (i, line) in w.steps.iter().enumerate() {
        // an open text box of Glint would get the keys
        while !stop.is_set() && hooks.told().is_some_and(Told::is_open) {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        if stop.is_set() {
            return Err("Stopped.".into());
        }
        if let Some(what) = line.strip_prefix(NOT_SAVED) {
            let q = format!(
                "Step {} was not saved: {what}. Do it yourself, then allow.",
                i + 1
            );
            if !hooks.approve(&q, Risk::Other).await {
                return Err(t(lang, "error.declined").into());
            }
            continue;
        }
        let cmd = parse_step(line)
            .ok_or_else(|| format!("Step {} is not a known command: {line}", i + 1))?;
        if cmd.is_input() {
            let controls = d.controls().unwrap_or_default();
            let front = d.foreground().unwrap_or_default();
            let (risk, reached) = judge(&cmd, d, &controls, display, &front);
            let secret = matches!(&cmd, Command::Type(t) if !secret_names(t).is_empty());
            let asks = match risk {
                Risk::Delete | Risk::Close => confirm_destructive(risk, skip_delete_confirm),
                _ => risk != Risk::Other,
            };
            let q = format!("{} {}", t(lang, risk.key()), step_text(&cmd, &reached));
            if (cmd.always_asks() || secret || asks) && !hooks.approve(&q, risk).await {
                return Err(t(lang, "error.declined").into());
            }
        }
        run_local(&cmd, d, display)
            .await
            .map_err(|e| format!("Step {} failed: {e}", i + 1))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::{Control, Rect, mock::MockDesktop};
    use crate::safety::StopFlag;

    fn temp() -> PathBuf {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("glint-wf-{}-{n}", std::process::id()))
    }

    #[test]
    fn save_load_list_delete() {
        let dir = temp();
        let store = Store::new(&dir);
        let w = Workflow {
            name: "open-notes".into(),
            steps: vec!["open notepad".into(), "type Hello".into()],
            taught: vec![],
        };
        store.save(&w).unwrap();
        assert_eq!(store.load("Open Notes"), Some(w.clone()));
        assert_eq!(store.list(), vec!["open-notes".to_string()]);
        assert!(store.delete("open-notes"));
        assert_eq!(store.load("open-notes"), None);
        assert!(
            store
                .save(&Workflow {
                    name: "..".into(),
                    steps: vec![],
                    taught: vec![]
                })
                .is_err()
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn names_and_commands() {
        assert_eq!(clean_name(r"..\evil"), Some("evil".into()));
        assert_eq!(clean_name("  "), None);
        assert_eq!(
            parse_workflow_cmd("Save workflow Daily Report"),
            Some(WorkflowCmd::Save("daily-report".into()))
        );
        assert_eq!(
            parse_workflow_cmd("list workflows"),
            Some(WorkflowCmd::List)
        );
        assert_eq!(parse_workflow_cmd("write a poem"), None);
    }

    #[tokio::test]
    async fn replay_runs_steps() {
        let c = Control {
            id: "c1".into(),
            name: "Save".into(),
            role: "button".into(),
            rect: Rect {
                left: 0,
                top: 0,
                right: 10,
                bottom: 10,
            },
            selected: None,
        };
        let d = MockDesktop {
            controls: vec![c],
            ..Default::default()
        };
        let w = Workflow {
            name: "x".into(),
            steps: vec!["type hi".into(), "click Save".into()],
            taught: vec![],
        };
        let h = Answer(false, Default::default(), Default::default());
        replay(&w, &d, 0, &h, false, "en").await.unwrap();
        assert_eq!(
            d.calls(),
            vec!["type hi".to_string(), "invoke c1".to_string()]
        );
        let bad = Workflow {
            name: "x".into(),
            steps: vec!["dance".into()],
            taught: vec![],
        };
        assert!(replay(&bad, &d, 0, &h, false, "en").await.is_err());
    }

    #[tokio::test]
    async fn replay_asks_before_pay_send_and_secret() {
        let found = |role: &str, name: &str| {
            Some(crate::desktop::Found {
                role: role.into(),
                name: name.into(),
            })
        };
        for (app, on, line, asked) in [
            ("chrome.exe", found("Button", "Pay now"), "press enter", 1),
            (
                "chrome.exe",
                found("Button", "Bayar"),
                "click at 500,500",
                1,
            ),
            ("chrome.exe", None, "double_click at 500,500", 1),
            ("slack.exe", found("Edit", "Message"), "type hi\n", 1),
            (
                "notepad.exe",
                found("Document", ""),
                "type {{secret:PW}}",
                1,
            ),
            ("notepad.exe", None, "not saved: window command", 1),
            ("notepad.exe", found("Document", ""), "type one\ntwo", 0),
            ("chrome.exe", found("Edit", "Search"), "press enter", 0),
        ] {
            let d = MockDesktop {
                app: app.into(),
                on,
                ..Default::default()
            };
            let w = Workflow {
                name: "x".into(),
                steps: vec![line.into()],
                taught: vec![],
            };
            // skip_delete_confirm is on: it never covers these
            let h = Answer(false, Default::default(), Default::default());
            let r = replay(&w, &d, 0, &h, true, "en").await;
            assert_eq!(*h.2.lock().unwrap(), asked, "{line:?}");
            assert_eq!((r.is_ok(), d.calls().len()), (asked == 0, 1 - asked));
        }
    }

    #[test]
    fn a_step_without_a_line_is_not_dropped() {
        let ps = Command::PowerShell("Get-Date".into(), String::new());
        let line = saved_line(&ps).unwrap();
        assert_eq!(line, "not saved: powershell Get-Date");
        assert_eq!(saved_line(&Command::Screenshot), None);
    }

    struct Answer(bool, StopFlag, std::sync::Mutex<usize>);

    #[async_trait::async_trait]
    impl UiHooks for Answer {
        fn stop(&self) -> &StopFlag {
            &self.1
        }
        fn status(&self, _: &str) {}
        async fn approve(&self, _: &str, _: crate::safety::Risk) -> bool {
            *self.2.lock().unwrap() += 1;
            self.0
        }
        async fn ask(&self, _: &str) -> Option<String> {
            None
        }
    }

    #[tokio::test]
    async fn replay_asks_each_destructive_step() {
        let w = Workflow {
            name: "x".into(),
            steps: vec!["press ctrl+w".into(), "press alt+f4".into()],
            taught: vec![],
        };
        for (yes, skip, asked, ran) in [
            (true, false, 2, 2),
            (false, false, 1, 0),
            (false, true, 0, 2),
        ] {
            let d = MockDesktop::default();
            let h = Answer(yes, Default::default(), Default::default());
            let r = replay(&w, &d, 0, &h, skip, "en").await;
            assert_eq!((r.is_ok(), *h.2.lock().unwrap()), (ran == 2, asked));
            assert_eq!(d.calls().len(), ran);
        }
    }
}
