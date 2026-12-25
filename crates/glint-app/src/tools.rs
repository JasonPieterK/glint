//! Runs `glint_core::cmd_tools` on this PC.
use crate::runner::{Cached, Hooks, UiEv, ask_level, local_commands, provider_config};
use async_trait::async_trait;
use futures_util::StreamExt;
use glint_ai::{ChatEvent, ChatRequest, Message, ProviderRegistry};
use glint_core::agent::settle;
use glint_core::cmd_tools::{Dirs, Env, Host, Step, Tool, parse_one, run};
use glint_core::config::Config;
use glint_core::desktop::Desktop;
use glint_core::safety::UiHooks;
use glint_win::clipboard;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The text of the last write command, for "save it as".
static DRAFT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Zipping a large folder takes minutes. Longer than this is a hang.
const PROGRAM_LIMIT: Duration = Duration::from_secs(30 * 60);
/// A little more than the time limit that curl gets.
const FETCH_LIMIT: Duration = Duration::from_secs(25);

struct Pc<'a> {
    provider: tokio::sync::Mutex<&'a mut Cached>,
    cfg: &'a Config,
    hooks: &'a Hooks,
}

#[async_trait]
impl Host for Pc<'_> {
    fn clipboard(&self) -> Option<String> {
        clipboard::get()
    }
    fn set_clipboard(&self, text: &str) -> Result<(), String> {
        clipboard::set(text).map_err(|e| e.message())
    }
    fn clipboard_seq(&self) -> u32 {
        clipboard::sequence()
    }
    fn run_program(&self, program: &str, args: &[String]) -> Result<(), String> {
        use std::os::windows::{io::AsHandle, process::CommandExt};
        // the full path: a tar.exe in the current folder must not run
        let exe = PathBuf::from(std::env::var_os("SystemRoot").ok_or("No SystemRoot.")?)
            .join("System32")
            .join(program);
        let mut child = std::process::Command::new(exe)
            .args(args)
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .spawn()
            .map_err(|e| e.to_string())?;
        glint_win::job::kill_with_parent(child.as_handle());
        let status = glint_win::ps::wait(&mut child, PROGRAM_LIMIT, || self.hooks.stop.is_set())
            .map_err(|e| e.message())?;
        status
            .success()
            .then_some(())
            .ok_or_else(|| format!("{program} failed."))
    }
    fn open_path(&self, path: &Path) -> Result<(), String> {
        // explorer opens a file with its default app; its exit code means nothing
        std::process::Command::new("explorer.exe")
            .arg(path)
            .spawn()
            .map(drop)
            .map_err(|e| e.to_string())
    }
    fn start_timer(&self, secs: u64, label: String) {
        let hooks = self.hooks.clone();
        // shortcut: timers live in this process only, save them to disk if users need more
        std::thread::spawn(move || {
            // wall clock, so time asleep counts
            let end = SystemTime::now() + Duration::from_secs(secs);
            while SystemTime::now() < end {
                std::thread::sleep(Duration::from_millis(500));
            }
            let text = if label.is_empty() {
                "Time is up.".to_string()
            } else {
                format!("Reminder: {label}")
            };
            hooks.send(UiEv::Alert(text));
        });
    }
    fn cloud_model(&self) -> Option<String> {
        (self.cfg.provider != glint_ai::ProviderId::Local.as_str())
            .then(|| self.cfg.provider.clone())
    }
    async fn complete(&self, system: &str, user: &str) -> Result<String, String> {
        let pcfg = provider_config(self.cfg)?;
        let key = serde_json::to_string(&pcfg).unwrap_or_default();
        let mut cached = self.provider.lock().await;
        // shared with the agent, so a local server stays loaded
        if cached.as_ref().is_none_or(|(k, _)| *k != key) {
            **cached = None;
            let built = ProviderRegistry::build(&pcfg)
                .await
                .map_err(|e| e.to_string())?;
            **cached = Some((key, built));
        }
        let provider = &cached.as_ref().ok_or("No model.")?.1;
        let request = ChatRequest {
            messages: vec![Message::system(system), Message::user(user)],
            ..Default::default()
        };
        let mut stream = provider.chat(request).await.map_err(|e| e.to_string())?;
        let mut out = String::new();
        while let Some(event) = stream.next().await {
            match event {
                ChatEvent::TextDelta(t) => out.push_str(&t),
                ChatEvent::Error(e) => return Err(e),
                ChatEvent::Done => break,
                _ => {}
            }
        }
        Ok(out)
    }
    fn open_in_notepad(&self, path: &Path) -> Result<(), String> {
        let exe = PathBuf::from(std::env::var_os("SystemRoot").ok_or("No SystemRoot.")?)
            .join(r"System32\notepad.exe");
        std::process::Command::new(exe)
            .arg(path)
            .spawn()
            .map(drop)
            .map_err(|e| e.to_string())
    }
    fn set_draft(&self, text: &str) {
        *DRAFT.lock().unwrap_or_else(|e| e.into_inner()) = Some(text.to_string());
    }
    fn draft(&self) -> Option<String> {
        DRAFT.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    fn ocr(&self, source: &glint_core::cmd_tools::screen::Source) -> Result<String, String> {
        crate::screen::ocr(source)
    }
    fn window_png(&self, area: glint_core::desktop::Rect) -> Result<Vec<u8>, String> {
        crate::screen::window_png(area)
    }
    async fn pause(&self, ms: u64) {
        tokio::time::sleep(Duration::from_millis(ms)).await;
    }
    fn data_dir(&self) -> Option<PathBuf> {
        Some(crate::config::data_dir())
    }
    async fn fetch(&self, url: &str) -> Result<String, String> {
        use std::io::Read;
        use std::os::windows::{io::AsHandle, process::CommandExt};
        let exe = PathBuf::from(std::env::var_os("SystemRoot").ok_or("No SystemRoot.")?)
            .join(r"System32\curl.exe");
        let mut cmd = std::process::Command::new(exe);
        cmd.args([
            "-sf",
            "--max-time",
            "20",
            "--proto",
            "=https",
            "-A",
            "Glint",
            url,
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let stop = self.hooks.stop.clone();
        // Quit waits for this thread, so it must see the stop flag too
        tokio::task::spawn_blocking(move || {
            let mut child = cmd.spawn().map_err(|e| e.to_string())?;
            glint_win::job::kill_with_parent(child.as_handle());
            let mut pipe = child.stdout.take().ok_or("No output.")?;
            let reader = std::thread::spawn(move || {
                let mut page = Vec::new();
                pipe.read_to_end(&mut page).map(|_| page)
            });
            let status = glint_win::ps::wait(&mut child, FETCH_LIMIT, || stop.is_set())
                .map_err(|e| e.message())?;
            match reader.join() {
                Ok(Ok(page)) if status.success() => Ok(String::from_utf8_lossy(&page).into_owned()),
                _ => Err("the page did not load.".into()),
            }
        })
        .await
        .map_err(|e| e.to_string())?
    }
}

fn dirs() -> Result<Dirs, String> {
    let home = std::env::var_os("USERPROFILE").ok_or("No user folder.")?;
    let onedrive = std::env::var_os("OneDrive").map(PathBuf::from);
    let mut dirs = Dirs::new(Path::new(&home), onedrive.as_deref());
    // Windows knows where these are, also when OneDrive or the user moved them
    use glint_win::folders::{Folder, known};
    for (slot, folder) in [
        (&mut dirs.desktop, Folder::Desktop),
        (&mut dirs.documents, Folder::Documents),
        (&mut dirs.downloads, Folder::Downloads),
    ] {
        if let Some(path) = known(folder) {
            if !dirs.all.contains(&path) {
                dirs.all.push(path.clone());
            }
            *slot = path;
        }
    }
    Ok(dirs)
}

pub async fn job(
    tool: Tool,
    cfg: &Config,
    hooks: &Hooks,
    desktop: &dyn Desktop,
    provider: &mut Cached,
) -> Result<String, String> {
    let dirs = dirs()?;
    let pc = Pc {
        cfg,
        hooks,
        provider: tokio::sync::Mutex::new(provider),
    };
    let env = Env {
        desktop,
        host: &pc,
        hooks,
        ask: ask_level(cfg),
        dirs: &dirs,
        extra: &cfg.extra,
    };
    let Tool::Routine(name, steps) = tool else {
        return run(&tool, &env).await;
    };
    // read every step first: a routine never runs half because one line is unknown
    let is_app = glint_win::apps::is_app;
    let plan = steps
        .iter()
        .map(|s| {
            parse_one(s, &cfg.extra, &is_app)
                .ok_or_else(|| format!("Routine \"{name}\": \"{s}\" is not a command."))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut text = String::new();
    let count = plan.len();
    for (i, step) in plan.into_iter().enumerate() {
        if hooks.stop().is_set() {
            break;
        }
        match step {
            Step::Tool(t) => text = run(&t, &env).await?,
            Step::Commands(cmds) => {
                for (j, cmd) in cmds.iter().enumerate() {
                    let before = desktop.foreground().ok();
                    text = local_commands(std::slice::from_ref(cmd), cfg, hooks, desktop).await?;
                    if i + 1 < count || j + 1 < cmds.len() {
                        settle(cmd, desktop, before, hooks.stop()).await?;
                    }
                }
            }
        }
    }
    Ok(text)
}
