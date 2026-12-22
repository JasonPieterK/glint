//! `glint-cli bench`: a fixed task suite. The mock run uses a fake desktop and a scripted model.
//! The local run uses the real screen and llama-server, and never sends input.
use crate::desktop_win::WinDesktop;
use futures_util::StreamExt;
use futures_util::stream::{self, BoxStream};
use glint_ai::{
    ChatEvent, ChatRequest, Provider, ProviderId, ToolCall, estimate_tokens, wire_body,
};
use glint_core::agent::{Agent, AgentConfig, Status, describe};
use glint_core::desktop::{Badge, Button, Control, DResult, Desktop, Dir, Rect, WindowInfo};
use glint_core::router;
use glint_core::safety::{Risk, StopFlag, UiHooks};
use glint_win::capture;
use image::{Rgba, RgbaImage};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

struct Quiet(StopFlag);

#[async_trait::async_trait]
impl UiHooks for Quiet {
    fn stop(&self) -> &StopFlag {
        &self.0
    }
    fn status(&self, _: &str) {}
    async fn approve(&self, _: &str, _: Risk) -> bool {
        true
    }
    async fn ask(&self, _: &str) -> Option<String> {
        None
    }
}

/// A 1080p screen that exists only in memory. Each input changes the picture and the controls.
struct FakeDesktop {
    log: Mutex<Vec<String>>,
}

const NAMES: [&str; 12] = [
    "Save", "Search", "Settings", "Network", "Wi-Fi", "Next", "Back", "Home", "File", "Edit",
    "View", "Help",
];

impl FakeDesktop {
    fn step(&self) -> usize {
        self.log.lock().unwrap().len()
    }
    fn act(&self, what: String) -> DResult<()> {
        self.log.lock().unwrap().push(what);
        Ok(())
    }
}

impl Desktop for FakeDesktop {
    fn screen_rect(&self, _: usize) -> DResult<Rect> {
        Ok(Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        })
    }
    fn screenshot(&self, _: usize) -> DResult<Vec<u8>> {
        let s = self.step() as u32;
        // Flat panels plus small high-contrast marks, so the JPEG has a size like a real window.
        let img = RgbaImage::from_fn(1920, 1080, |x, y| {
            let text = y % 24 < 12 && x % 640 < 420 && ((x / 3) * 7 + (y / 4) * 13 + s) % 5 < 2;
            let v = if text {
                30
            } else {
                235 - ((x / 640 + y / 360) * 12) as u8
            };
            Rgba([v, v, v, 255])
        });
        capture::encode_jpeg(&img, capture::AGENT_MAX_SIDE, capture::AGENT_QUALITY)
            .map_err(|e| e.message())
    }
    fn crop(&self, _: Rect) -> DResult<Vec<u8>> {
        self.screenshot(0)
    }
    fn foreground(&self) -> DResult<WindowInfo> {
        Ok(WindowInfo {
            app: "fake.exe".into(),
            ..Default::default()
        })
    }
    fn controls(&self) -> DResult<Vec<Control>> {
        let s = self.step();
        Ok((0..48)
            .map(|i| {
                let name = match NAMES.get(i) {
                    Some(n) => n.to_string(),
                    None => format!("Item {i} of page {s}: a long description such as file names and list rows have"),
                };
                let (x, y) = ((i % 8) as i32 * 230 + 20, (i / 8) as i32 * 150 + 40);
                Control {
                    id: i.to_string(),
                    name,
                    role: "Button".into(),
                    rect: Rect { left: x, top: y, right: x + 200, bottom: y + 40 },
                    selected: None,
                }
            })
            .collect())
    }
    fn invoke(&self, id: &str) -> DResult<()> {
        self.act(format!("invoke {id}"))
    }
    fn click(&self, x: i32, y: i32, _: Button, _: bool) -> DResult<()> {
        self.act(format!("click {x},{y}"))
    }
    fn type_text(&self, text: &str) -> DResult<()> {
        self.act(format!("type {text}"))
    }
    fn press_key(&self, chord: &str) -> DResult<()> {
        self.act(format!("press {chord}"))
    }
    fn scroll(&self, dir: Dir, amount: i32) -> DResult<()> {
        self.act(format!("scroll {} {amount}", dir.as_str()))
    }
    fn open_app(&self, name: &str) -> DResult<()> {
        self.act(format!("open {name}"))
    }
    fn open_url(&self, url: &str) -> DResult<()> {
        self.act(format!("url {url}"))
    }
    fn user_active_since(&self, _: u64) -> bool {
        false
    }
    fn show_badges(&self, _: Vec<Badge>) -> DResult<()> {
        Ok(())
    }
    fn hide_badges(&self) {}
    fn point_at(&self, _: i32, _: i32, _: &str) -> DResult<()> {
        Ok(())
    }
    fn record_screen(&self, _: bool) -> DResult<()> {
        Ok(())
    }
}

#[derive(Default)]
struct Seen {
    calls: usize,
    tokens: u64,
    bytes: usize,
    first: Option<ToolCall>,
}

/// Measures every request. Answers from a script, or passes it on to a real provider.
struct Meter<'a> {
    /// One entry per model reply.
    script: Mutex<VecDeque<Vec<ToolCall>>>,
    inner: Option<&'a dyn Provider>,
    seen: std::sync::Arc<Mutex<Seen>>,
}

#[async_trait::async_trait]
impl Provider for Meter<'_> {
    fn id(&self) -> ProviderId {
        // The scripted model stands in for a cloud model.
        self.inner.map_or(ProviderId::Openai, |p| p.id())
    }
    async fn chat(&self, req: ChatRequest) -> glint_ai::Result<BoxStream<'static, ChatEvent>> {
        {
            let mut s = self.seen.lock().unwrap();
            s.calls += 1;
            s.tokens += estimate_tokens(&req);
            s.bytes += wire_body(&req).len();
        }
        let Some(p) = self.inner else {
            let mut evs: Vec<ChatEvent> = self
                .script
                .lock()
                .unwrap()
                .pop_front()
                .into_iter()
                .flatten()
                .map(ChatEvent::ToolCall)
                .collect();
            evs.push(ChatEvent::Done);
            return Ok(stream::iter(evs).boxed());
        };
        let seen = self.seen.clone();
        Ok(p.chat(req)
            .await?
            .inspect(move |e| {
                if let ChatEvent::ToolCall(c) = e {
                    seen.lock().unwrap().first.get_or_insert_with(|| c.clone());
                }
            })
            .boxed())
    }
}

struct Row {
    task: String,
    pass: bool,
    note: String,
    calls: usize,
    tokens: u64,
    bytes: usize,
    ms: f64,
}

fn call(n: usize, name: &str, arguments: Value) -> ToolCall {
    ToolCall {
        id: n.to_string(),
        name: name.into(),
        arguments,
        extra: None,
    }
}

type Task = (
    &'static str,
    &'static str,
    Vec<(&'static str, Value)>,
    Vec<String>,
);

/// (name, goal, tool calls of a perfect model, desktop log that means success)
fn suite() -> Vec<Task> {
    let done = ("done", json!({ "summary": "ok" }));
    let click = |n: &str| ("click", json!({ "target": n }));
    let own = |v: &[&str]| v.iter().map(|s| s.to_string()).collect();
    // Ten different controls: the agent stops on a third identical click.
    let mut long: Vec<_> = NAMES[..10].iter().map(|n| click(n)).collect();
    long.push(done.clone());
    vec![
        (
            "click",
            "save the file",
            vec![click("Save"), done.clone()],
            own(&["invoke 0"]),
        ),
        (
            "search",
            "type cats in the search box and run it",
            vec![
                click("Search"),
                ("type_text", json!({ "text": "cats" })),
                ("press_key", json!({ "keys": "enter" })),
                done.clone(),
            ],
            own(&["invoke 1", "type cats", "press enter"]),
        ),
        (
            "settings",
            "turn on wifi in the settings",
            vec![
                click("Settings"),
                click("Network"),
                click("Wi-Fi"),
                done.clone(),
            ],
            own(&["invoke 2", "invoke 3", "invoke 4"]),
        ),
        (
            "scroll",
            "find the last row on this page",
            vec![
                ("scroll", json!({ "direction": "down" })),
                ("scroll", json!({ "direction": "down" })),
                done.clone(),
            ],
            own(&["scroll down 3", "scroll down 3"]),
        ),
        (
            "named",
            "click Search",
            vec![click("Search"), done.clone()],
            own(&["invoke 1"]),
        ),
        (
            "local",
            "open notepad",
            vec![("open_app", json!({ "name": "notepad" })), done.clone()],
            own(&["open notepad"]),
        ),
        (
            "long",
            "go to the last page of the wizard",
            long,
            (0..10).map(|i| format!("invoke {i}")).collect(),
        ),
    ]
}

/// With `hybrid`, the scripted model sends all its steps in one reply: the best case.
async fn mock(hybrid: bool) -> Vec<Row> {
    let mut rows = Vec::new();
    for (name, goal, script, want) in suite() {
        let desktop = FakeDesktop {
            log: Mutex::default(),
        };
        let seen = std::sync::Arc::<Mutex<Seen>>::default();
        let mut script: VecDeque<Vec<ToolCall>> = script
            .into_iter()
            .enumerate()
            .map(|(i, (n, a))| vec![call(i, n, a)])
            .collect();
        if hybrid {
            script = VecDeque::from([script.into_iter().flatten().collect()]);
        }
        let meter = Meter {
            script: Mutex::new(script),
            inner: None,
            seen: seen.clone(),
        };
        let start = Instant::now();
        let cfg = AgentConfig {
            hybrid,
            ..Default::default()
        };
        let out = Agent::new(cfg)
            .run(goal, &meter, &desktop, &Quiet(StopFlag::default()))
            .await;
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        let log = desktop.log.lock().unwrap().clone();
        let pass = out.status == Status::Done && log == want;
        let s = seen.lock().unwrap();
        rows.push(Row {
            task: name.into(),
            pass,
            note: if pass {
                String::new()
            } else {
                "wrong actions".into()
            },
            calls: s.calls,
            tokens: s.tokens,
            bytes: s.bytes,
            ms: ms / s.calls.max(1) as f64,
        });
    }
    rows
}

/// What the first tool call of a real model has to be.
enum Want {
    /// Click the control at this index.
    Click(usize),
    Tool(&'static str, &'static str, &'static str),
    /// No single click finishes the goal, so the local tier must pass it on.
    Escalate,
}

/// Empty string when the call is right, else the failure cause.
fn grade(want: &Want, got: Option<&ToolCall>, controls: &[Control]) -> &'static str {
    let Some(c) = got else { return "no tool call" };
    let Ok(cmd) = glint_core::tools::parse_call(&c.name, &c.arguments) else {
        return "parse error";
    };
    match want {
        Want::Escalate => "false pick",
        Want::Tool(name, key, value) => {
            let arg = c
                .arguments
                .get(key)
                .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string));
            if c.name != *name {
                "wrong tool"
            } else if arg.is_some_and(|a| a.to_lowercase().contains(value)) {
                ""
            } else {
                "wrong argument"
            }
        }
        Want::Click(i) => {
            if c.name != "click" {
                return "wrong tool";
            }
            let screen = WinDesktop { dry: true };
            match cmd
                .target()
                .map(|t| glint_core::agent::hit_control(t, &screen, controls, 0))
            {
                Some(Some(id)) if id == controls[*i].id => "",
                Some(Some(_)) => "wrong target",
                _ => "target not found",
            }
        }
    }
}

async fn local(provider: &dyn Provider) -> Vec<Row> {
    let desktop = WinDesktop { dry: true };
    let controls = desktop.controls().unwrap_or_default();
    let unique = |c: &Control| {
        let n = c.name.trim().to_lowercase();
        (3..=30).contains(&n.len())
            && controls
                .iter()
                .filter(|o| o.name.to_lowercase().contains(&n))
                .count()
                == 1
    };
    let mut tasks: Vec<(String, String, Want)> = controls
        .iter()
        .enumerate()
        .filter(|(_, c)| unique(c))
        .take(5)
        .enumerate()
        .map(|(n, (i, c))| {
            (
                format!("click-{}", n + 1),
                format!("Click the control named \"{}\".", c.name.trim()),
                Want::Click(i),
            )
        })
        .collect();
    for (task, goal, want) in [
        (
            "launch",
            "I need the Notepad program. Start it.",
            Want::Tool("open_app", "name", "notepad"),
        ),
        (
            "key",
            "Press the keyboard shortcut Ctrl+L.",
            Want::Tool("press_key", "keys", "ctrl+l"),
        ),
        (
            "scroll",
            "Move further down in this window.",
            Want::Tool("scroll", "direction", "down"),
        ),
        (
            "type",
            "Put the word hello into the focused field.",
            Want::Tool("type_text", "text", "hello"),
        ),
        (
            "url",
            "Go to the web address https://example.com now.",
            Want::Tool("open_url", "url", "example.com"),
        ),
    ] {
        tasks.push((task.into(), goal.into(), want));
    }
    // Hybrid tier 3: the same clicks, picked by `router::local_pick` from the text list alone.
    let picks: Vec<_> = tasks
        .iter()
        .filter_map(|(t, _, w)| match w {
            Want::Click(i) => Some((
                t.replace("click", "pick"),
                format!("Press the control named \"{}\".", controls[*i].name.trim()),
                Want::Click(*i),
            )),
            _ => None,
        })
        .collect();
    tasks.extend(picks);
    for (n, goal) in [
        "Write an email to Sam about lunch",
        "Turn on dark mode in the settings",
        "Rename the newest file in this window",
        "Find the total size of these files",
        "Change the wallpaper to a beach photo",
    ]
    .into_iter()
    .enumerate()
    {
        let task = format!("pick-hard-{}", n + 1);
        tasks.push((task, goal.into(), Want::Escalate));
    }
    let mut rows = Vec::new();
    for (task, goal, want) in tasks {
        let seen = std::sync::Arc::<Mutex<Seen>>::default();
        let meter = Meter {
            script: Mutex::default(),
            inner: Some(provider),
            seen: seen.clone(),
        };
        let cfg = AgentConfig {
            max_steps: 1,
            // Grades the first tool call. The desktop is dry, so nothing is sent.
            local_loop: true,
            ..Default::default()
        };
        let start = Instant::now();
        let mut error = String::new();
        let note = match (&want, task.starts_with("pick")) {
            (Want::Click(i), true) => {
                let (list, _) = describe(&controls);
                match router::local_pick(&meter, &goal, &list, &controls).await {
                    Some(n) if n == *i => "",
                    Some(_) => "wrong target",
                    None => "escalated",
                }
            }
            (Want::Escalate, _) => {
                let (list, _) = describe(&controls);
                match router::local_pick(&meter, &goal, &list, &controls).await {
                    Some(_) => "false pick",
                    None => "",
                }
            }
            _ => {
                let out = Agent::new(cfg)
                    .run(&goal, &meter, &desktop, &Quiet(StopFlag::default()))
                    .await;
                if out.status == Status::Failed {
                    error = out.text;
                    "request failed"
                } else {
                    grade(&want, seen.lock().unwrap().first.as_ref(), &controls)
                }
            }
        };
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        let s = seen.lock().unwrap();
        let used = s.first.as_ref().map_or("none", |c| c.name.as_str());
        eprintln!(
            "{task}: {} (tool {used})",
            if note.is_empty() { "pass" } else { note }
        );
        if !error.is_empty() {
            eprintln!("  {error}");
        }
        rows.push(Row {
            task,
            pass: note.is_empty(),
            note: note.into(),
            calls: s.calls,
            tokens: s.tokens,
            bytes: s.bytes,
            ms,
        });
    }
    rows
}

fn report(kind: &str, rows: &[Row], dir: &Path) -> Result<String, String> {
    let mut csv =
        String::from("task,pass,cause,model_calls,est_input_tokens,request_bytes,ms_per_step\n");
    for r in rows {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{:.1}\n",
            r.task, r.pass, r.note, r.calls, r.tokens, r.bytes, r.ms
        ));
    }
    let calls: usize = rows.iter().map(|r| r.calls).sum();
    let summary = format!(
        "{kind}: {}/{} passed, {calls} model calls, {} est. input tokens, {} request bytes, {:.1} ms per step\n",
        rows.iter().filter(|r| r.pass).count(),
        rows.len(),
        rows.iter().map(|r| r.tokens).sum::<u64>(),
        rows.iter().map(|r| r.bytes).sum::<usize>(),
        rows.iter()
            .map(|r| r.ms * r.calls.max(1) as f64)
            .sum::<f64>()
            / calls.max(1) as f64,
    );
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(format!("{kind}.csv")), csv).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(format!("{kind}.txt")), &summary).map_err(|e| e.to_string())?;
    Ok(summary)
}

/// `provider` None runs the mock suite. Returns the summary line.
pub async fn run(provider: Option<&dyn Provider>, dir: &Path) -> Result<(String, Value), String> {
    let (kind, rows) = match provider {
        Some(p) => ("local", local(p).await),
        None => ("mock", mock(false).await),
    };
    let mut summary = report(kind, &rows, dir)?;
    if provider.is_none() {
        summary.push_str(&report("mock-hybrid", &mock(true).await, dir)?);
    }
    let value = json!({ "summary": summary.trim(), "passed": rows.iter().filter(|r| r.pass).count(), "tasks": rows.len() });
    Ok((summary, value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mock_suite_passes() {
        for hybrid in [false, true] {
            let rows = mock(hybrid).await;
            assert!(
                rows.iter().all(|r| r.pass),
                "hybrid {hybrid}: {:?}",
                rows.iter()
                    .filter(|r| !r.pass)
                    .map(|r| &r.task)
                    .collect::<Vec<_>>()
            );
        }
    }
}
