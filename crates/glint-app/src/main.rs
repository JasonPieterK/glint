#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actionlog;
mod apis;
mod config;
#[cfg(test)]
mod demo;
mod desktop;
mod dict;
mod icons;
mod listen;
mod live;
mod morph;
mod overlay;
mod paint;
mod record;
mod runner;
mod screen;
mod settings;
mod strings;
mod sys;
mod theme;
mod tools;
mod vault;
mod watch;
mod winhost;

use apis::{LiveApi, OverlayApi};
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{self, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use glint_core::agent::{Outcome, Status};
use glint_core::commands::{for_glint, local, parse_chain, parse_message};
use glint_core::errors::{GlintError, HOTKEY_TAKEN};
use glint_core::safety::{UiHooks, is_stop_phrase};
use glint_core::workflows::parse_workflow_cmd;
use icons::Icon;
use runner::{Hooks, Job, Runner, UiEv};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use strings::{s, sf};
use theme::{Kind, Palette};
use tokio::sync::oneshot;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use winhost::{SharedConfig, lock};

const SHOW_EVENT: &str = "Local\\GlintShow";
/// A wait longer than this gets a line that says what is slow.
const SLOW_SECS: u64 = 10;
const TOP_MARGIN: f32 = 8.0;
const PAD: f32 = 30.0;
const MIN_W: f32 = 236.0;
const BASE_H: f32 = 52.0;
/// Fixed: the config has no field for it.
const LIVE_HOTKEY: &str = "ctrl+alt+l";
/// Utterances that may wait for the running task.
const QUEUE_MAX: usize = 5;
const EDGE: f32 = 12.0;
/// Logo, gaps, mic and close around the header label.
const CHROME: f32 = EDGE + 24.0 + 10.0 + 12.0 + 3.0 * 32.0 + 2.0 * 4.0 + 10.0;
const BODY_MAX_H: f32 = 262.0;
/// Up to this height the pill is fully round: one or two header lines.
const ROUND_H: f32 = BASE_H + 16.0;
/// Header and body share this width while a task runs, so step text does not move the pill.
const BUSY_W: f32 = 380.0;
/// Largest pill the window holds from the start. Few views need more.
const CANVAS: Vec2 = Vec2::new(640.0, 460.0);

/// The window sits 1 px above the screen: Windows draws a 1 px line on its top row.
fn win_size(pill: Vec2) -> Vec2 {
    Vec2::new(pill.x + 2.0 * PAD, TOP_MARGIN + pill.y + PAD)
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    if has("--version") {
        glint_win::shell::attach_console();
        println!("glint {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if has("--purge-credentials") {
        for id in glint_ai::ProviderId::ALL {
            let _ = glint_ai::delete_key(id);
        }
        vault::purge();
        return Ok(());
    }
    if !glint_win::shell::single_instance("Local\\GlintApp") {
        // the running one may be hidden: ask it to show the pill
        glint_win::shell::signal(SHOW_EVENT);
        return Ok(());
    }
    actionlog::log_panics();
    let minimized = has("--minimized");
    let viewport = egui::ViewportBuilder::default()
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_taskbar(false)
        .with_resizable(false)
        .with_inner_size(win_size(Vec2::new(MIN_W, BASE_H)))
        .with_position([0.0, -1.0])
        .with_icon(paint::window_icon());
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Glint",
        options,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            Ok(Box::new(Pill::new(&cc.egui_ctx, minimized)))
        }),
    )
}

/// Tried in order when the dictation hotkey belongs to another program.
const DICTATE_FALLBACKS: [&str; 3] = ["ctrl+alt+d", "ctrl+alt+m", "ctrl+alt+shift+space"];

/// A click this soon was meant for what the pill showed before.
fn too_soon(asked: Instant) -> bool {
    asked.elapsed() < std::time::Duration::from_millis(400)
}

/// The view after the bar hotkey, and true when the pill must hide.
fn toggled(view: View) -> (View, bool) {
    match view {
        View::Input => (View::Idle, true),
        // during a task the box takes a new instruction
        View::Idle | View::Busy(_) | View::Reply { .. } | View::Taken { .. } => {
            (View::Input, false)
        }
        other => (other, false),
    }
}

/// The view after Esc or the close button. A running task and its question stay.
fn closed(view: View) -> View {
    match view {
        View::Input => View::Idle,
        other => other,
    }
}

enum Cmd {
    ToggleBar,
    Show,
    /// Glint was started again: show the pill back at its home position.
    Reopen,
    ToggleDictate,
    ToggleLive,
    Settings,
    Voice,
    Autonomous,
    KeepAutonomous,
    Quit,
    /// A newer release exists. Glint only says so.
    Update(String),
}

/// The question before a routine changes. None for every other tool.
fn routine_question(lang: &str, tool: &glint_core::cmd_tools::Tool) -> Option<String> {
    use glint_core::cmd_tools::Tool;
    match tool {
        Tool::SaveRoutine(name, steps) => Some(sf(
            lang,
            "routine_save",
            &[("name", name), ("steps", &steps.join(", "))],
        )),
        Tool::DeleteRoutine(name) => Some(sf(lang, "routine_delete", &[("name", name)])),
        _ => None,
    }
}

fn pill_window() -> Option<isize> {
    glint_win::shell::find_window("Glint")
}

fn show_pill(focus: bool) {
    if let Some(h) = pill_window() {
        if focus {
            glint_win::shell::activate(h);
        } else {
            glint_win::shell::show(h, true);
        }
        glint_win::shell::topmost(h);
    }
}

fn hide_pill() {
    if let Some(h) = pill_window() {
        glint_win::shell::show(h, false);
    }
}

/// Send `cmd` to the app on every press of a global hotkey. Err is the text if another app owns it.
fn bind_hotkey(
    text: &str,
    ctx: egui::Context,
    tx: Sender<Cmd>,
    cmd: fn() -> Cmd,
) -> Result<glint_win::hotkey::Hotkey, String> {
    let mut hk = glint_win::hotkey::register(text).map_err(|_| text.to_string())?;
    let events = hk.events.take();
    std::thread::spawn(move || {
        while events.as_ref().is_some_and(|e| e.recv().is_ok()) {
            // the key press gives this process the right to take focus, so do it here
            if matches!(cmd(), Cmd::ToggleBar) {
                show_pill(true);
            }
            let _ = tx.send(cmd());
            ctx.request_repaint();
        }
    });
    Ok(hk)
}

struct Tray {
    icon: TrayIcon,
    auto: CheckMenuItem,
    keep: CheckMenuItem,
}

/// Tray icon and menu. The handlers only send a command.
fn make_tray(ctx: &egui::Context, tx: Sender<Cmd>, lang: &str) -> Option<Tray> {
    let show = MenuItem::new(s(lang, "tray.show"), true, None);
    let dictate = MenuItem::new(s(lang, "tray.dictate"), true, None);
    let voice = MenuItem::new(s(lang, "voice"), true, None);
    let live = MenuItem::new(s(lang, "live_mode"), true, None);
    let auto = CheckMenuItem::new(s(lang, "tray_auto"), true, false, None);
    let keep = CheckMenuItem::new(s(lang, "tray_keep"), true, false, None);
    let settings = MenuItem::new(s(lang, "open_settings"), true, None);
    let quit = MenuItem::new(s(lang, "tray.quit"), true, None);
    let menu = Menu::new();
    menu.append_items(&[
        &show, &live, &dictate, &voice, &auto, &keep, &settings, &quit,
    ])
    .ok()?;
    let ids: [(_, fn() -> Cmd); 8] = [
        (live.id().clone(), || Cmd::ToggleLive),
        (show.id().clone(), || Cmd::Show),
        (dictate.id().clone(), || Cmd::ToggleDictate),
        (voice.id().clone(), || Cmd::Voice),
        (auto.id().clone(), || Cmd::Autonomous),
        (keep.id().clone(), || Cmd::KeepAutonomous),
        (settings.id().clone(), || Cmd::Settings),
        (quit.id().clone(), || Cmd::Quit),
    ];
    let (c, t) = (ctx.clone(), tx.clone());
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        if let Some((_, cmd)) = ids.iter().find(|(id, _)| *id == e.id) {
            let _ = t.send(cmd());
            c.request_repaint();
        }
    })));
    let c = ctx.clone();
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = e
        {
            let _ = tx.send(Cmd::Show);
            c.request_repaint();
        }
    }));
    let icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("Glint")
        .with_icon(paint::tray_icon_image())
        .build()
        .ok()?;
    Some(Tray { icon, auto, keep })
}

enum View {
    Idle,
    /// The text box is open.
    Input,
    Busy(String),
    Reply {
        text: String,
        /// The code of an error, else empty. Shown in small text.
        code: String,
        need_settings: bool,
        can_save: bool,
    },
    /// The time is when the question came up.
    Approval(String, Option<oneshot::Sender<bool>>, Instant),
    Ask(String, Option<oneshot::Sender<String>>),
    Voice(String),
    /// A hotkey belongs to another program. `fallback` works for dictation meanwhile.
    Taken {
        keys: Vec<String>,
        fallback: Option<&'static str>,
    },
}

/// The open microphone hears the whole room. Only an order for Glint goes on.
fn overheard_is_order(line: &str, extra: &serde_json::Map<String, serde_json::Value>) -> bool {
    let low = line.to_lowercase();
    for_glint(line, &glint_win::apps::is_app)
        || glint_core::cmd_tools::parse(line, extra).is_some()
        || parse_workflow_cmd(line).is_some()
        || matches!(low.as_str(), "voice mode" | "start voice" | "settings")
}

/// Live mode: the open microphone and what it heard.
struct Live {
    ears: listen::Listener,
    ready: bool,
    heard: String,
    queue: std::collections::VecDeque<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Send,
    Stop,
    Allow,
    Deny,
    Skip,
    Dismiss,
    NewTask,
    Settings,
    SaveWorkflow,
    StopWatching,
    Mute,
    EndLive,
}

struct SettingsViewport {
    app: Arc<Mutex<settings::App>>,
    closed: Arc<AtomicBool>,
}

struct Pill {
    cfg: SharedConfig,
    view: View,
    text: String,
    focus_text: bool,
    morph: morph::Morph,
    head_fade: morph::Fade,
    body_fade: morph::Fade,
    update: Option<String>,
    working: bool,
    reduce: bool,
    last_sys: f64,
    anchored: bool,
    dict: Option<dict::Dict>,
    listen: Option<Live>,
    cmds: Receiver<Cmd>,
    cmd_tx: Sender<Cmd>,
    hotkeys: Vec<glint_win::hotkey::Hotkey>,
    /// The hotkey texts last registered, to see a change from Settings.
    bound: (String, String),
    events_tx: Sender<UiEv>,
    events: Receiver<UiEv>,
    live_tx: Sender<live::LiveNote>,
    live_rx: Receiver<live::LiveNote>,
    live: Option<(live::LiveVoice, glint_core::safety::StopFlag)>,
    runner: Runner,
    desktop: Arc<desktop::AppDesktop>,
    /// "Watch me" state, see `watch`.
    watch: watch::Watch,
    /// The running job. None when idle.
    job: Option<Hooks>,
    /// Instructions that a job ended without reading. They run as new tasks.
    late: std::collections::VecDeque<String>,
    /// Progress of the running job: start time, action count, last action in words.
    started: Instant,
    steps: u32,
    history: Vec<String>,
    /// The number of steps, only when it is known before the job runs.
    total: Option<u32>,
    /// The last status is an action that runs now.
    acting: bool,
    /// Time of the last status, to say when something is slow.
    status_at: Instant,
    /// Set when the speech model has loaded or failed to load.
    warm: Arc<AtomicBool>,
    launched: Instant,
    dict_at: Instant,
    voice_at: Instant,
    voice_ready: bool,
    last_outcome: Option<Outcome>,
    last_answer: Option<String>,
    /// A timer that rang while a question was open.
    alert: Option<(String, String)>,
    note: Option<(String, f64)>,
    /// egui time of this pass, for note expiry.
    now: f64,
    settings: Option<SettingsViewport>,
    /// The part of the window that shows and takes clicks, to set only changes.
    region: Option<[i32; 4]>,
    frames: u32,
    minimized: bool,
    tray: Option<Tray>,
}

impl Pill {
    fn new(ctx: &egui::Context, minimized: bool) -> Self {
        let cfg: SharedConfig = Arc::new(Mutex::new(config::load()));
        let c = lock(&cfg).clone();
        // Load the speech model now, so the first dictation does not wait for it.
        let speech = config::whisper(&c);
        let warm = Arc::new(AtomicBool::new(false));
        let (warmed, warm_ctx) = (warm.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = glint_audio::whisper::shared(&speech);
            warmed.store(true, Ordering::SeqCst);
            warm_ctx.request_repaint();
        });
        let (tx, cmds) = channel();
        let (update_tx, update_ctx, check) = (tx.clone(), ctx.clone(), c.update_check);
        std::thread::spawn(move || {
            if let Ok(Some(rel)) = glint_update::check_if_due(check) {
                let _ = update_tx.send(Cmd::Update(rel.version.to_string()));
                update_ctx.request_repaint();
            }
        });
        let (events_tx, events) = channel();
        let (live_tx, live_rx) = channel();
        if !glint_win::keyboard::start() {
            config::warn(
                "Glint cannot see the Esc key. Esc twice does not stop a task. Use the Stop button.",
            );
        }
        let overlay = Arc::new(overlay::Overlay::new(ctx));
        let desktop = Arc::new(desktop::AppDesktop::new(cfg.clone(), overlay));
        let mut pill = Self {
            view: View::Idle,
            text: String::new(),
            focus_text: false,
            morph: morph::Morph::new(Vec2::new(MIN_W, BASE_H), ROUND_H),
            head_fade: Default::default(),
            body_fade: Default::default(),
            update: None,
            working: false,
            watch: Default::default(),
            reduce: false,
            last_sys: f64::NEG_INFINITY,
            anchored: true,
            dict: None,
            listen: None,
            cmds,
            cmd_tx: tx.clone(),
            hotkeys: Vec::new(),
            bound: Default::default(),
            events_tx,
            events,
            live_tx,
            live_rx,
            live: None,
            runner: Runner::start(desktop.clone()),
            desktop,
            job: None,
            late: Default::default(),
            started: Instant::now(),
            steps: 0,
            history: Vec::new(),
            total: None,
            acting: false,
            status_at: Instant::now(),
            warm,
            launched: Instant::now(),
            dict_at: Instant::now(),
            voice_at: Instant::now(),
            voice_ready: false,
            last_outcome: None,
            last_answer: None,
            alert: None,
            note: None,
            now: 0.0,
            settings: None,
            region: None,
            frames: 0,
            minimized,
            tray: make_tray(ctx, tx, &c.language),
            cfg,
        };
        pill.bind_hotkeys(ctx);
        let (tx, c2) = (pill.cmd_tx.clone(), ctx.clone());
        glint_win::shell::on_signal(SHOW_EVENT, move || {
            show_pill(true);
            let _ = tx.send(Cmd::Reopen);
            c2.request_repaint();
        });
        if !c.setup_done && !minimized {
            pill.open_settings(ctx, true);
        }
        pill
    }

    /// Register the hotkeys again when their text changed. A taken one is shown to the user.
    fn bind_hotkeys(&mut self, ctx: &egui::Context) {
        let now = {
            let c = lock(&self.cfg);
            (c.hotkey.clone(), c.dictate_hotkey.clone())
        };
        if now == self.bound {
            return;
        }
        // free the old keys first, so the two can be swapped
        self.hotkeys.clear();
        let mut taken = Vec::new();
        let mut fallback = None;
        let keys = [
            (&now.0, (|| Cmd::ToggleBar) as fn() -> Cmd),
            (&now.1, || Cmd::ToggleDictate),
        ];
        for (i, (text, cmd)) in keys.into_iter().enumerate() {
            match bind_hotkey(text, ctx.clone(), self.cmd_tx.clone(), cmd) {
                Ok(hk) => self.hotkeys.push(hk),
                Err(t) => {
                    taken.push(t);
                    // dictation gets a free key, the setting stays as the user wrote it
                    if i == 1
                        && let Some((key, hk)) = DICTATE_FALLBACKS.iter().find_map(|key| {
                            bind_hotkey(key, ctx.clone(), self.cmd_tx.clone(), cmd)
                                .ok()
                                .map(|hk| (*key, hk))
                        })
                    {
                        self.hotkeys.push(hk);
                        fallback = Some(key);
                    }
                }
            }
        }
        // the user's own keys come first: a clash with them leaves live mode without one
        if let Ok(hk) = bind_hotkey(LIVE_HOTKEY, ctx.clone(), self.cmd_tx.clone(), || {
            Cmd::ToggleLive
        }) {
            self.hotkeys.push(hk);
        }
        let free = matches!(
            self.view,
            View::Idle | View::Reply { .. } | View::Taken { .. }
        );
        if !taken.is_empty() && free {
            self.view = View::Taken {
                keys: taken.clone(),
                fallback,
            };
        } else if matches!(self.view, View::Taken { .. }) {
            self.view = View::Idle;
        }
        *settings::TAKEN.lock().unwrap_or_else(|e| e.into_inner()) = taken;
        *settings::FALLBACK.lock().unwrap_or_else(|e| e.into_inner()) = fallback;
        ctx.request_repaint_of(settings::viewport_id());
        self.bound = now;
    }

    fn lang(&self) -> String {
        lock(&self.cfg).language.clone()
    }

    fn open_settings(&mut self, ctx: &egui::Context, setup: bool) {
        // a hidden pill runs no UI pass, and the settings window is made in that pass
        show_pill(false);
        if self.settings.is_some() {
            ctx.send_viewport_cmd_to(settings::viewport_id(), egui::ViewportCommand::Focus);
            return;
        }
        let app = settings::App::new(self.cfg.clone(), setup, ctx.clone());
        self.settings = Some(SettingsViewport {
            app: Arc::new(Mutex::new(app)),
            closed: Arc::default(),
        });
    }

    /// True when the provider needs a consent first. The page for it opens, and nothing is sent.
    fn needs_consent(&mut self, ctx: &egui::Context) -> bool {
        let cfg = lock(&self.cfg).clone();
        if config::may_send(&cfg) {
            return false;
        }
        let name = config::service_name(&cfg);
        self.show_error(format!(
            "Glint needs your agreement before it sends data to {name}."
        ));
        let opened = self.settings.is_none();
        self.open_settings(ctx, false);
        if let Some(v) = &self.settings {
            let mut app = v.app.lock().unwrap_or_else(|e| e.into_inner());
            app.ask_consent(opened);
        }
        true
    }

    fn show_settings(&mut self, ctx: &egui::Context) {
        if self
            .settings
            .as_ref()
            .is_some_and(|v| v.closed.load(Ordering::SeqCst))
        {
            self.settings = None;
            glint_win::keyboard::record(false);
            let cfg = lock(&self.cfg).clone();
            self.runner.trim(cfg);
        }
        let Some(v) = &self.settings else { return };
        let (app, closed) = (v.app.clone(), v.closed.clone());
        let viewport = egui::ViewportBuilder::default()
            .with_title("Glint Settings")
            .with_inner_size([860.0, 620.0])
            .with_min_inner_size([640.0, 460.0])
            .with_icon(paint::window_icon());
        ctx.show_viewport_deferred(settings::viewport_id(), viewport, move |ui, _| {
            // the window stays while it asks about unsaved edits
            if app.lock().unwrap_or_else(|e| e.into_inner()).draw(ui) {
                closed.store(true, Ordering::SeqCst);
                ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            }
        });
    }

    fn submit(&mut self, ctx: &egui::Context) {
        let line = std::mem::take(&mut self.text).trim().to_string();
        if line.is_empty() {
            return;
        }
        if self.watch_line(ctx, &line) {
            return;
        }
        if is_stop_phrase(&line) {
            self.clear_queue();
            if let Some((voice, _)) = &self.live {
                voice.hear(&line);
            }
            self.stop();
            return;
        }
        if matches!(
            line.to_lowercase().as_str(),
            "settings" | "glint settings" | "open glint settings"
        ) {
            self.view = View::Idle;
            self.open_settings(ctx, false);
            return;
        }
        if matches!(line.to_lowercase().as_str(), "voice mode" | "start voice") {
            self.start_voice(ctx);
            return;
        }
        if let Some(job) = &self.job {
            self.note = Some(tell(job, &self.lang(), line, self.now));
            self.back_to_task();
            return;
        }
        let tool = glint_core::cmd_tools::parse(&line, &lock(&self.cfg).extra);
        if let Some(tool) = &tool
            && let Some(question) = routine_question(&self.lang(), tool)
        {
            self.ask_routine(ctx, tool.clone(), question);
            return;
        }
        let said = crate::actionlog::heard(&line);
        let job = if let Some(mut tool) = tool {
            let saved = {
                let mut c = lock(&self.cfg);
                let text = glint_core::cmd_tools::apply(&tool, &mut c.extra);
                if text.is_some() {
                    config::save(&c);
                }
                text
            };
            if let Some(e) = saved.as_deref().and_then(GlintError::known) {
                self.show_error(e);
                return;
            }
            if let Some(text) = saved {
                self.view = View::Reply {
                    text,
                    code: String::new(),
                    need_settings: false,
                    can_save: false,
                };
                return;
            }
            if let glint_core::cmd_tools::Tool::CopyLast(text) = &mut tool {
                text.clone_from(&self.last_answer);
            }
            Job::Tool(tool)
        } else if let Some(wf) = parse_workflow_cmd(&line) {
            Job::Workflow(wf, self.last_outcome.clone())
        } else if let Some(m) = parse_message(&line) {
            Job::Message(m)
        } else if let Some(cmd) = local(&line, &glint_win::apps::is_app) {
            Job::Local(vec![cmd])
        } else if let Some(cmds) = parse_chain(&line, &glint_win::apps::is_app) {
            Job::Local(cmds)
        } else {
            if self.needs_consent(ctx) {
                // the task waits in the text box
                self.text = line;
                return;
            }
            Job::Agent(line)
        };
        let chosen = match &job {
            Job::Agent(_) => "ai".to_string(),
            Job::Local(cmds) => cmds
                .iter()
                .map(crate::actionlog::kind)
                .collect::<Vec<_>>()
                .join("+"),
            Job::Tool(tool) => crate::actionlog::kind(tool),
            Job::Workflow(..) => "routine".to_string(),
            Job::Message(_) => "message".to_string(),
        };
        crate::actionlog::note(&format!("heard: {said}"), &chosen);
        self.run(ctx, job);
    }

    /// A routine runs later by its name, so saving or deleting one needs a yes on the pill.
    fn ask_routine(
        &mut self,
        ctx: &egui::Context,
        tool: glint_core::cmd_tools::Tool,
        question: String,
    ) {
        // an open question of a running job keeps the pill
        if matches!(self.view, View::Approval(..) | View::Ask(..)) {
            return;
        }
        let (tx, rx) = oneshot::channel();
        let (cfg, events, ctx) = (self.cfg.clone(), self.events_tx.clone(), ctx.clone());
        let lang = self.lang();
        std::thread::spawn(move || {
            if rx.blocking_recv() != Ok(true) {
                return;
            }
            let text = {
                let mut c = lock(&cfg);
                let text = glint_core::cmd_tools::apply(&tool, &mut c.extra);
                config::save(&c);
                text
            };
            if let Some(text) = text {
                let (text, code) = match GlintError::known(&text) {
                    Some(e) => (e.text(&lang), e.id().into()),
                    None => (text, String::new()),
                };
                let _ = events.send(UiEv::Alert(text, code));
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
        });
        self.view = View::Approval(question, Some(tx), Instant::now());
        show_pill(false);
    }

    fn toggle_live(&mut self, ctx: &egui::Context) {
        show_pill(false);
        if self.listen.take().is_some() {
            return;
        }
        // one user of the microphone at a time
        self.dict = None;
        if let Some((voice, _)) = &self.live {
            voice.stop();
        }
        let wake = ctx.clone();
        let cfg = config::whisper(&lock(&self.cfg));
        self.listen = Some(Live {
            ears: listen::Listener::start(cfg, move || {
                wake.request_repaint_of(egui::ViewportId::ROOT)
            }),
            ready: false,
            heard: String::new(),
            queue: Default::default(),
        });
        if matches!(self.view, View::Input | View::Taken { .. }) {
            self.view = View::Idle;
        }
    }

    fn clear_queue(&mut self) {
        if let Some(l) = &mut self.listen {
            l.queue.clear();
        }
    }

    /// Take what the microphone heard.
    fn poll_live(&mut self) {
        let mut failed = None;
        let mut stop = false;
        let Some(l) = &mut self.listen else { return };
        while let Ok(ev) = l.ears.events.try_recv() {
            match ev {
                listen::Ev::Ready => l.ready = true,
                listen::Ev::Partial(t) if !l.ears.muted() => l.heard = t,
                listen::Ev::Partial(_) => {}
                listen::Ev::Failed(e) => failed = Some(e),
                listen::Ev::Log(t, info) => {
                    let said = crate::actionlog::heard(&t);
                    crate::actionlog::note(&format!("transcript: {said}"), &info);
                }
                listen::Ev::Heard(t) => {
                    l.heard.clone_from(&t);
                    match listen::route(&t) {
                        listen::Said::Stop => {
                            l.queue.clear();
                            stop = true;
                        }
                        listen::Said::Ignore => {}
                        listen::Said::Run(line) => {
                            let apps: Vec<String> = glint_win::apps::installed_apps(false)
                                .into_iter()
                                .map(|a| a.name)
                                .collect();
                            let line = listen::fix_app(&line, &apps);
                            // a question of the agent takes the next words as its answer
                            if let View::Ask(_, tx) = &mut self.view
                                && let Some(tx) = tx.take()
                            {
                                let _ = tx.send(line);
                                self.view =
                                    View::Busy(s(&lock(&self.cfg).language, "pill.thinking"));
                            } else if !overheard_is_order(&line, &lock(&self.cfg).extra) {
                                let said = crate::actionlog::heard(&line);
                                crate::actionlog::note(&format!("heard: {said}"), "ignored");
                            } else if let Some(job) = &self.job {
                                let lang = lock(&self.cfg).language.clone();
                                self.note = Some(tell(job, &lang, line, self.now));
                            } else if l.queue.len() < QUEUE_MAX {
                                l.queue.push_back(line);
                            }
                        }
                    }
                }
            }
        }
        let busy = self.job.is_some() || self.watch.watching().is_some();
        if stop && (busy || matches!(self.view, View::Approval(..))) {
            self.stop();
        }
        if let Some(e) = failed {
            self.listen = None;
            self.show_error(e);
        }
    }

    /// Start the next line that waited for the end of a job.
    fn start_waiting(&mut self, ctx: &egui::Context) {
        if self.job.is_some() || matches!(self.view, View::Approval(..) | View::Ask(..)) {
            return;
        }
        let heard = self.listen.as_mut().map(|l| &mut l.queue);
        let next = self.late.pop_front();
        if let Some(line) = next.or_else(|| heard.and_then(|q| q.pop_front())) {
            let typed = std::mem::replace(&mut self.text, line);
            self.submit(ctx);
            // without a consent the line is back in the box: keep all of the user's words there
            let mut kept = vec![std::mem::take(&mut self.text)];
            if !kept[0].is_empty() {
                kept.extend(self.late.drain(..));
            }
            kept.push(typed);
            kept.retain(|t| !t.is_empty());
            self.text = kept.join(" ");
        }
    }

    fn run(&mut self, ctx: &egui::Context, job: Job) {
        self.watch_ran(&job);
        if self.job.is_some() {
            self.show_error("Stop the running task first.");
            return;
        }
        // give the keyboard back to the app the user came from
        let target = self.desktop.target.load(Ordering::Relaxed);
        if target != 0 {
            glint_win::shell::set_foreground(target);
        }
        let cfg = lock(&self.cfg).clone();
        let hooks = Hooks::new(self.events_tx.clone(), ctx.clone());
        self.view = View::Busy(s(&cfg.language, "pill.thinking"));
        self.job = Some(hooks.clone());
        self.started = Instant::now();
        self.steps = 0;
        self.history.clear();
        self.acting = false;
        self.status_at = self.started;
        self.total = match &job {
            Job::Local(cmds) if cmds.len() > 1 => u32::try_from(cmds.len()).ok(),
            _ => None,
        };
        self.runner.run(job, cfg, hooks);
    }

    /// Stop button, "stop", Esc twice: end the job, voice, dictation and overlay.
    fn stop(&mut self) {
        if let Some(h) = &self.job {
            h.stop.request();
            h.told.take();
        }
        self.late.clear();
        if let Some((voice, flag)) = &self.live {
            flag.request();
            voice.stop();
        }
        self.dict = None;
        self.clear_queue();
        self.desktop.overlay.clear();
        // dropping a waiting sender answers "no"
        self.view = if self.job.is_some() {
            View::Busy(s(&self.lang(), "pill.stopped"))
        } else {
            View::Idle
        };
        self.watch_end();
    }

    /// Close the text box. A running task goes on in its app.
    fn close_box(&mut self) {
        let typing = matches!(self.view, View::Input);
        self.view = closed(std::mem::replace(&mut self.view, View::Idle));
        if typing && self.job.is_some() {
            self.back_to_task();
        }
    }

    fn back_to_task(&mut self) {
        self.view = View::Busy(s(&self.lang(), "pill.thinking"));
        let target = self.desktop.target.load(Ordering::Relaxed);
        if target != 0 {
            glint_win::shell::set_foreground(target);
        }
    }

    fn start_voice(&mut self, ctx: &egui::Context) {
        if self.live.as_ref().is_some_and(|(v, _)| v.is_active()) {
            self.stop();
            return;
        }
        if self.needs_consent(ctx) {
            return;
        }
        let hooks = Hooks::new(self.events_tx.clone(), ctx.clone());
        let flag = hooks.stop().clone();
        let voice = live::LiveVoice::new(
            self.cfg.clone(),
            self.desktop.clone(),
            Arc::new(hooks),
            self.live_tx.clone(),
        );
        show_pill(false);
        match voice.start() {
            Ok(()) => {
                self.view = View::Voice(String::new());
                self.voice_at = Instant::now();
                self.voice_ready = false;
                self.live = Some((voice, flag));
            }
            Err(e) => self.show_error(e),
        }
    }

    fn toggle_autonomous(&mut self, ctx: &egui::Context) {
        let (on, lang) = {
            let c = lock(&self.cfg);
            (c.autonomous, c.language.clone())
        };
        if on {
            self.set_autonomous(false);
        } else if self.job.is_none() {
            // turning it on needs a yes on the pill
            let (tx, rx) = oneshot::channel();
            let (cfg, ctx) = (self.cfg.clone(), ctx.clone());
            std::thread::spawn(move || {
                if rx.blocking_recv() == Ok(true) {
                    let mut c = lock(&cfg);
                    c.autonomous = true;
                    config::save(&c);
                    ctx.request_repaint();
                }
            });
            self.view = View::Approval(s(&lang, "auto_q"), Some(tx), Instant::now());
            show_pill(false);
        }
    }

    fn set_autonomous(&mut self, on: bool) {
        let mut c = lock(&self.cfg);
        c.autonomous = on;
        c.keep_autonomous &= on;
        config::save(&c);
    }

    fn cleanup(&mut self) {
        self.listen = None;
        self.stop();
        self.view = View::Idle;
        self.runner.quit();
        self.desktop.overlay.stop_recording();
        self.tray = None;
    }

    fn handle(&mut self, ctx: &egui::Context, cmd: Cmd) {
        match cmd {
            Cmd::Show | Cmd::Reopen => {
                // bring it home: it may sit on a monitor that is gone
                self.anchored = true;
                self.minimized = false;
                show_pill(matches!(cmd, Cmd::Reopen));
            }
            Cmd::ToggleBar if self.job.is_some() && matches!(self.view, View::Input) => {
                self.close_box();
            }
            Cmd::ToggleBar => {
                let (view, hide) = toggled(std::mem::replace(&mut self.view, View::Idle));
                self.view = view;
                if matches!(self.view, View::Input) && self.job.is_none() {
                    self.runner.warm(lock(&self.cfg).clone());
                }
                // the recording indicator cannot be hidden
                if hide && self.watch.watching().is_none() {
                    hide_pill();
                } else {
                    self.focus_text = true;
                }
            }
            Cmd::ToggleLive => self.toggle_live(ctx),
            Cmd::ToggleDictate => {
                show_pill(false);
                self.note = None;
                self.listen = None;
                self.dict = match self.dict {
                    Some(_) => None,
                    None => {
                        self.dict_at = Instant::now();
                        Some(dict::Dict::start(config::whisper(&lock(&self.cfg))))
                    }
                };
            }
            Cmd::Settings => self.open_settings(ctx, false),
            Cmd::Voice => {
                self.listen = None;
                self.start_voice(ctx);
            }
            Cmd::Autonomous => self.toggle_autonomous(ctx),
            Cmd::KeepAutonomous => {
                let mut c = lock(&self.cfg);
                c.keep_autonomous = c.autonomous && !c.keep_autonomous;
                config::save(&c);
            }
            Cmd::Update(version) => self.update = Some(version),
            Cmd::Quit => {
                self.cleanup();
                std::process::exit(0);
            }
        }
    }

    /// Show an error on the pill. A running job or an open question keeps its view: the error then
    /// takes the header for a moment.
    fn show_error(&mut self, e: impl Into<GlintError>) {
        let e = e.into();
        let lang = self.lang();
        crate::actionlog::error("error", &e);
        if self.job.is_some() || matches!(self.view, View::Approval(..) | View::Ask(..)) {
            self.note = Some((format!("{} {}", e.text(&lang), e.id()), self.now + 6.0));
            return;
        }
        self.view = View::Reply {
            text: e.text(&lang),
            code: e.id().into(),
            need_settings: e.in_settings(),
            can_save: false,
        };
    }

    fn event(&mut self, ev: UiEv) {
        match ev {
            UiEv::Status(text) => {
                let action = strings::step_words(&self.lang(), &text);
                self.acting = action.is_some();
                self.status_at = Instant::now();
                let text = match action {
                    Some(words) => {
                        self.steps += 1;
                        self.history.push(words.clone());
                        words
                    }
                    None => text,
                };
                // voice has no Busy view: the step takes the header for a moment
                if matches!(self.view, View::Voice(_)) {
                    self.note = Some((text.clone(), self.now + 3.0));
                }
                if matches!(self.view, View::Busy(_) | View::Idle) && self.job.is_some() {
                    self.view = View::Busy(text);
                }
            }
            UiEv::Approve(q, tx) => {
                self.view = View::Approval(q, Some(tx), Instant::now());
                show_pill(false);
            }
            UiEv::Ask(q, tx) => {
                self.view = View::Ask(q, Some(tx));
                self.text.clear();
                self.focus_text = true;
                show_pill(false);
            }
            UiEv::Alert(text, code) => {
                if matches!(self.view, View::Approval(..) | View::Ask(..)) {
                    self.alert = Some((text, code));
                } else {
                    self.view = View::Reply {
                        text,
                        code,
                        need_settings: false,
                        can_save: false,
                    };
                }
                show_pill(false);
            }
            UiEv::Done {
                text,
                code,
                outcome,
                need_settings,
                failed,
            } => {
                self.last_answer = Some(text.clone());
                let (text, code) = match self.alert.take() {
                    Some((alert, first)) => (
                        format!("{alert}\n\n{text}"),
                        format!("{first} {code}").trim().to_string(),
                    ),
                    None => (text, code),
                };
                let text = if self.job.is_some() && self.steps > 0 {
                    let secs = self.started.elapsed().as_secs();
                    format!(
                        "{text}\n\n{}",
                        after_summary(&self.lang(), &self.history, secs, failed)
                    )
                } else {
                    text
                };
                if let Some(job) = self.job.take() {
                    self.late.extend(job.told.take());
                }
                let can_save = outcome
                    .as_ref()
                    .is_some_and(|o| o.status == Status::Done && !o.steps.is_empty());
                if outcome.is_some() {
                    self.last_outcome = outcome;
                }
                self.view = View::Reply {
                    text,
                    code,
                    need_settings,
                    can_save,
                };
            }
        }
    }

    fn act(&mut self, ctx: &egui::Context, act: Act) {
        match act {
            Act::Send => {
                if let View::Ask(_, tx) = &mut self.view {
                    if let Some(tx) = tx.take() {
                        let _ = tx.send(std::mem::take(&mut self.text));
                    }
                    self.view = View::Busy(s(&self.lang(), "pill.thinking"));
                } else {
                    self.submit(ctx);
                }
            }
            Act::Stop => self.stop(),
            Act::Allow if matches!(self.view, View::Approval(.., asked) if too_soon(asked)) => {}
            Act::Allow | Act::Deny => {
                if let View::Approval(_, tx, _) = &mut self.view
                    && let Some(tx) = tx.take()
                {
                    // the click gave Glint the focus: hand it back before the task goes on
                    let target = self.desktop.target.load(Ordering::Relaxed);
                    if (act == Act::Allow || self.job.is_some()) && target != 0 {
                        glint_win::shell::set_foreground(target);
                    }
                    let _ = tx.send(act == Act::Allow);
                }
                self.view = if self.live.is_some() {
                    View::Voice(String::new())
                } else if self.job.is_some() {
                    View::Busy(s(&self.lang(), "pill.thinking"))
                } else {
                    View::Idle
                };
            }
            Act::Skip => {
                self.view = View::Busy(s(&self.lang(), "pill.thinking"));
            }
            Act::Dismiss => self.view = View::Idle,
            Act::NewTask => {
                self.view = View::Input;
                self.focus_text = true;
                self.runner.warm(lock(&self.cfg).clone());
                show_pill(true);
            }
            Act::Settings => self.open_settings(ctx, false),
            Act::Mute => {
                if let Some(l) = &mut self.listen {
                    l.ears.toggle_mute();
                    l.heard.clear();
                }
            }
            Act::EndLive => self.listen = None,
            Act::SaveWorkflow if self.watch.has_pending() => {
                let secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                self.watch_save(&format!("task-{}", secs % 100_000));
            }
            Act::StopWatching => self.watch_end(),
            Act::SaveWorkflow => {
                // name from the clock: the user can say "run workflow <name>"
                let secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                let name = format!("task-{}", secs % 100_000);
                self.run(
                    ctx,
                    Job::Workflow(
                        glint_core::workflows::WorkflowCmd::Save(name),
                        self.last_outcome.clone(),
                    ),
                );
            }
        }
    }

    fn poll_system(&mut self) {
        self.reduce = !sys::animations_on();
        // another topmost window, a sleep or a monitor change can bury the pill
        if let Some(h) = pill_window() {
            glint_win::shell::topmost(h);
            // the window is wider than the pill, so look for the pill itself
            if let Some(r) = glint_win::shell::window_rect(h) {
                let scale = glint_win::shell::scale_at((r.left + r.right) / 2, r.top);
                let half = (self.morph.size().x / 2.0 * scale.unwrap_or(1.0)) as i32;
                let (mid, y) = ((r.left + r.right) / 2, r.top + 24);
                if [mid - half, mid, mid + half]
                    .iter()
                    .all(|x| glint_win::shell::scale_at(*x, y).is_none())
                {
                    self.anchored = true;
                }
            }
        }
        let c = lock(&self.cfg);
        self.desktop
            .overlay
            .set_speed(c.mouse_speed, c.action_speed);
    }

    /// Header label, body text, text box and buttons of the current view.
    fn content(&self, lang: &str) -> Content {
        let mut c = Content::default();
        // a question that waits for an answer is never covered
        let waiting = matches!(self.view, View::Approval(..) | View::Ask(..));
        // the indicator stays for as long as anything is recorded
        if let Some(n) = self.watch.watching().filter(|_| !waiting) {
            c.label = s(lang, "watching");
            c.body = Some(sf(lang, "watch_body", &[("n", &n.to_string())]));
            c.buttons
                .push((s(lang, "stop_watching"), Act::StopWatching));
            return c;
        }
        if let Some(d) = self.dict.as_ref().filter(|_| !waiting) {
            let text = d.text();
            let key = if d.starting() {
                "dict_start"
            } else {
                "dict_on"
            };
            c.label = s(lang, key);
            c.body = (!text.is_empty()).then_some(text);
            if d.starting() {
                c.progress = Some(None);
                if self.dict_at.elapsed().as_secs() >= SLOW_SECS {
                    c.body = Some(s(lang, "speech_slow_esc"));
                }
            }
            if self.job.is_some() {
                c.buttons.push((s(lang, "pill.stop"), Act::Stop));
            }
            return c;
        }
        match &self.view {
            View::Idle if !self.warm.load(Ordering::SeqCst) => {
                c.label = s(lang, "speech_load");
                c.progress = Some(None);
                if self.launched.elapsed().as_secs() >= SLOW_SECS {
                    c.body = Some(s(lang, "speech_slow"));
                }
            }
            View::Idle => c.label = s(lang, "pill.idle"),
            View::Input => {
                c.label = s(lang, "pill.idle");
                c.input = true;
                if self.job.is_some() {
                    c.buttons.push((s(lang, "pill.stop"), Act::Stop));
                }
            }
            View::Busy(step) => {
                c.label = step.clone();
                if self.job.is_some() {
                    let secs = self.started.elapsed().as_secs();
                    let mut body = live_summary(lang, &self.history, self.total, secs, self.acting);
                    if self.status_at.elapsed().as_secs() >= SLOW_SECS {
                        body.push('\n');
                        body.push_str(&s(lang, slow_line(self.steps, self.acting)));
                    }
                    c.body = Some(body);
                    // the running step is not done yet
                    c.progress = Some(
                        self.total
                            .map(|t| self.steps.saturating_sub(1) as f32 / t as f32),
                    );
                }
                c.buttons.push((s(lang, "pill.stop"), Act::Stop));
            }
            View::Voice(text) => {
                c.label = s(lang, "pill.listening");
                c.body = (!text.is_empty()).then(|| text.clone());
                if !self.voice_ready {
                    c.label = s(lang, "voice_connect");
                    c.progress = Some(None);
                    if self.voice_at.elapsed().as_secs() >= SLOW_SECS {
                        c.body = Some(s(lang, "voice_slow"));
                    }
                }
                c.buttons.push((s(lang, "pill.stop"), Act::Stop));
            }
            View::Reply {
                text,
                code,
                need_settings,
                can_save,
            } => {
                c.label = "Glint".into();
                c.body = Some(text.clone());
                c.code.clone_from(code);
                c.buttons.push((s(lang, "new_task"), Act::NewTask));
                if *need_settings {
                    c.buttons.push((s(lang, "open_settings"), Act::Settings));
                }
                if *can_save {
                    c.buttons.push((s(lang, "save_wf"), Act::SaveWorkflow));
                }
                c.buttons.push((s(lang, "dismiss"), Act::Dismiss));
            }
            View::Approval(q, ..) => {
                c.label = s(lang, "needs_ok");
                c.body = Some(q.clone());
                c.buttons.push((s(lang, "approve.deny"), Act::Deny));
                c.buttons.push((s(lang, "approve.allow"), Act::Allow));
                c.buttons.push((s(lang, "pill.stop"), Act::Stop));
            }
            // filled below, together with its keycaps
            View::Taken { .. } => {}
            View::Ask(q, _) => {
                c.label = s(lang, "asks");
                c.body = Some(q.clone());
                c.input = true;
                c.buttons.push((s(lang, "skip"), Act::Skip));
                c.buttons.push((s(lang, "pill.stop"), Act::Stop));
            }
        }
        if let View::Taken { keys, fallback } = &self.view {
            c.label = s(lang, "hk_title");
            let e = GlintError::new(HOTKEY_TAKEN, "");
            c.body = Some(e.text(lang));
            c.code = e.id().into();
            c.keys = keys
                .iter()
                .map(|k| (k.clone(), s(lang, "hk_taken")))
                .collect();
            if let Some(key) = fallback {
                c.keys.push((key.to_string(), s(lang, "hk_fallback")));
            }
            c.buttons.push((s(lang, "open_settings"), Act::Settings));
            c.buttons.push((s(lang, "dismiss"), Act::Dismiss));
        }
        if let Some(l) = &self.listen
            && !waiting
        {
            let muted = l.ears.muted();
            let key = match (l.ready, muted) {
                (false, _) => "live_start",
                (true, true) => "muted",
                (true, false) => "pill.listening",
            };
            c.label = s(lang, key);
            if !l.ready {
                c.progress = Some(None);
            }
            let mut lines = Vec::new();
            if !l.heard.is_empty() {
                lines.push(sf(lang, "heard", &[("text", &l.heard)]));
            }
            if !l.queue.is_empty() {
                lines.push(sf(lang, "waiting", &[("n", &l.queue.len().to_string())]));
            }
            lines.extend(c.body.take());
            c.body = (!lines.is_empty()).then(|| lines.join("\n"));
            c.buttons
                .retain(|(_, a)| matches!(a, Act::Stop | Act::Settings));
            c.buttons
                .push((s(lang, if muted { "unmute" } else { "mute" }), Act::Mute));
            c.buttons.push((s(lang, "end_live"), Act::EndLive));
        }
        // a note takes over the header only, so it never hides buttons; a question keeps its title
        if let Some((n, _)) = self.note.as_ref().filter(|_| !waiting) {
            c.label = n.clone();
        }
        c
    }
}

/// Hand an instruction to the running job. Gives the header note that says so.
fn tell(job: &Hooks, lang: &str, line: String, now: f64) -> (String, f64) {
    let said = crate::actionlog::heard(&line);
    crate::actionlog::note(&format!("heard: {said}"), "instruction");
    let note = sf(lang, "told", &[("text", &line)]);
    job.told.push(line);
    (note, now + 5.0)
}

/// The text below the header. A transcript follows its last line, until the user scrolls up.
fn scroll_text(
    ui: &mut egui::Ui,
    text: LayoutJob,
    height: f32,
    follow: bool,
) -> egui::containers::scroll_area::ScrollAreaOutput<()> {
    egui::ScrollArea::vertical()
        // its own place: the position in an old reply means nothing here
        .id_salt(follow)
        .max_height(height)
        .stick_to_bottom(follow)
        .show(ui, |ui| {
            ui.add(egui::Label::new(text).selectable(true).wrap());
        })
}

/// The last three steps in words. The newest is "Now" while it runs.
fn step_lines(lang: &str, history: &[String], newest: &str) -> String {
    let skip = history.len().saturating_sub(3);
    history[skip..]
        .iter()
        .enumerate()
        .map(|(i, step)| {
            let mark = if skip + i + 1 == history.len() {
                newest
            } else {
                "pill.done"
            };
            format!("\n{}: {step}", s(lang, mark))
        })
        .collect()
}

/// The body text, with an error code in small text on its own line.
fn body_text(text: &str, code: &str, width: f32, pal: &Palette) -> LayoutJob {
    let mut job = LayoutJob::simple(text.into(), FontId::proportional(14.0), pal.text, width);
    if !code.is_empty() {
        let small = egui::TextFormat::simple(FontId::proportional(11.0), pal.muted);
        job.append(&format!("\n{code}"), 0.0, small);
    }
    job
}

/// The text under the progress bar while a job runs.
fn live_summary(
    lang: &str,
    history: &[String],
    total: Option<u32>,
    secs: u64,
    acting: bool,
) -> String {
    let n = history.len().to_string();
    let secs = sf(lang, "secs", &[("s", &secs.to_string())]);
    let head = match total {
        _ if history.is_empty() => secs,
        Some(t) => {
            let step = sf(lang, "step_of", &[("n", &n), ("t", &t.to_string())]);
            format!("{step} · {secs}")
        }
        None => format!("{} · {secs}", sf(lang, "step_n", &[("n", &n)])),
    };
    head + &step_lines(lang, history, if acting { "now" } else { "pill.done" })
}

/// The text after a job: steps, seconds and the step that failed.
fn after_summary(lang: &str, history: &[String], secs: u64, failed: bool) -> String {
    let (head, newest) = if failed {
        ("not_finished", "failed_at")
    } else {
        ("finished", "pill.done")
    };
    let key = if history.len() == 1 {
        "sum_one"
    } else {
        "sum_many"
    };
    let vars = [
        ("head", s(lang, head)),
        ("n", history.len().to_string()),
        ("s", secs.to_string()),
    ];
    sf(lang, key, &vars.each_ref().map(|(k, v)| (*k, v.as_str())))
        + &step_lines(lang, history, newest)
}

/// Key of the line that says what is slow.
fn slow_line(steps: u32, acting: bool) -> &'static str {
    if steps == 0 {
        "slow_model"
    } else if acting {
        "slow_action"
    } else {
        "slow_read"
    }
}

#[derive(Default)]
struct Content {
    label: String,
    body: Option<String>,
    /// Small text under the body.
    code: String,
    input: bool,
    buttons: Vec<(String, Act)>,
    /// A bar under the header. The inner value is the done share, when known.
    progress: Option<Option<f32>>,
    /// Hotkeys drawn as keycaps, each with a short caption.
    keys: Vec<(String, String)>,
}

impl eframe::App for Pill {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.cleanup();
    }

    /// Runs even while the pill is hidden.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let now = ctx.input(|i| i.time);
        self.now = now;
        if self.note.as_ref().is_some_and(|(_, until)| now > *until) {
            self.note = None;
        }
        // remember where the user was, so actions go there and not to Glint
        if let Some(w) = glint_win::apps::foreground()
            .filter(|w| w.pid != std::process::id() && !desktop::is_flyout(&w.process_name))
        {
            self.desktop.target.store(w.hwnd, Ordering::Relaxed);
        }
        self.bind_hotkeys(ctx);
        while let Ok(cmd) = self.cmds.try_recv() {
            self.handle(ctx, cmd);
        }
        while let Ok(ev) = self.events.try_recv() {
            self.event(ev);
        }
        let warnings = config::take_warnings();
        if !warnings.is_empty() {
            let lang = self.lang();
            warnings
                .iter()
                .for_each(|e| crate::actionlog::error("error", e));
            let text: Vec<_> = warnings.iter().map(|e| e.text(&lang)).collect();
            let codes: Vec<_> = warnings.iter().map(|e| e.id()).collect();
            self.event(UiEv::Alert(text.join("\n"), codes.join(" ")));
        }
        while let Ok(n) = self.live_rx.try_recv() {
            match n {
                live::LiveNote::Started => self.voice_ready = true,
                live::LiveNote::Text(t) => {
                    if let View::Voice(text) = &mut self.view {
                        text.push_str(&t);
                    }
                }
                live::LiveNote::TurnDone => {
                    if let View::Voice(text) = &mut self.view {
                        text.push('\n');
                    }
                }
                live::LiveNote::Error(e) => self.show_error(e),
                live::LiveNote::Ended => {
                    self.live = None;
                    if matches!(self.view, View::Voice(_)) {
                        self.view = View::Idle;
                    }
                }
            }
        }
        if let Some(d) = &mut self.dict {
            let end = d.poll();
            let held = std::mem::take(&mut d.held);
            if !held.is_empty() && matches!(self.view, View::Input) {
                self.text = dict::join(&self.text, &held);
                self.focus_text = true;
            }
            if let dict::Poll::Stopped(why) = end {
                self.dict = None;
                if let Some(why) = why {
                    self.show_error(why);
                }
            }
        }
        if glint_win::keyboard::take_double_esc() {
            // the panic key also closes the microphone
            self.listen = None;
            self.stop();
            // the panic key also ends a screen recording
            self.desktop.overlay.stop_recording();
            hide_pill();
        }
        if matches!(self.view, View::Idle)
            && self.note.is_none()
            && let Some(v) = self.update.take()
        {
            self.note = Some((sf(&self.lang(), "update", &[("version", &v)]), now + 8.0));
        }
        self.poll_live();
        self.start_waiting(ctx);
        if let Some(job) = &self.job {
            let typing = matches!(self.view, View::Input);
            job.told
                .set_open(typing && glint_win::shell::foreground_is_self());
        }
        self.watch_poll();
        let working = self.job.is_some() || self.live.is_some() || self.listen.is_some();
        if working != self.working {
            self.working = working;
            if let Some(t) = &self.tray {
                let tip = if self.listen.is_some() {
                    s(&self.lang(), "hears")
                } else if working {
                    s(&self.lang(), "working")
                } else {
                    "Glint".into()
                };
                let _ = t.icon.set_tooltip(Some(tip));
            }
        }
        if let Some(t) = &self.tray {
            let c = lock(&self.cfg);
            t.auto.set_checked(c.autonomous);
            t.keep.set_checked(c.keep_autonomous);
            t.keep.set_enabled(c.autonomous);
        }
        self.desktop.overlay.frame(ctx);
        // hotkeys and Esc are polled here, also while nothing moves
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let (now, dt) = ctx.input(|i| (i.time, i.stable_dt.min(morph::MAX_DT)));
        if now - self.last_sys > 1.0 {
            self.poll_system();
            self.last_sys = now;
        }
        self.show_settings(&ctx);

        let (lang, auto) = {
            let c = lock(&self.cfg);
            (c.language.clone(), c.autonomous)
        };
        let content = self.content(&lang);
        let dict_on = self.dict.is_some();
        let hearing = self
            .listen
            .as_ref()
            .is_some_and(|l| l.ready && !l.ears.muted());
        let listening = dict_on || hearing || matches!(self.view, View::Voice(_));
        let thinking =
            !listening && !dict_on && matches!(self.view, View::Busy(_)) && self.job.is_some();

        // measure
        let pal = Palette::of(&ctx);
        let monitor = ctx.input(|i| i.viewport().monitor_size);
        let max_w = monitor.map_or(1200.0, |m| m.x - 24.0 - 2.0 * PAD);
        let approval = matches!(self.view, View::Approval(..)) && !dict_on;
        let icon_w = if listening || thinking || approval {
            26.0
        } else {
            0.0
        };
        let chrome = CHROME + icon_w;
        let painter = ui.painter().clone();
        let header_label = if auto {
            format!("{} · {}", content.label, s(&lang, "auto"))
        } else {
            content.label.clone()
        };
        let busy = matches!(self.view, View::Busy(_)) && !dict_on;
        let label_w = if busy { BUSY_W.min(max_w) } else { max_w } - chrome;
        let head_key = (header_label.clone(), listening, thinking, approval);
        let full_label = header_label.clone();
        let mut job = LayoutJob::simple(
            header_label,
            theme::semibold(14.0),
            pal.text,
            label_w.max(40.0),
        );
        // a note must be read at once, so it wraps
        if busy && self.note.is_none() {
            job.wrap = TextWrapping::truncate_at_width(label_w.max(40.0));
        }
        let header = painter.layout_job(job);
        let header_h = (header.size().y + 24.0).max(BASE_H);
        let button_w: Vec<f32> = content
            .buttons
            .iter()
            .map(|(n, _)| theme::button_width(ui, n))
            .collect();
        let row_w = button_w.iter().map(|w| w + 8.0).sum::<f32>() - 8.0 + 2.0 * EDGE;
        let body_w = if content.input {
            420.0
        } else if content.body.is_some() || busy {
            BUSY_W
        } else {
            0.0
        };
        let w = (header.size().x + chrome)
            .max(MIN_W)
            .max(body_w)
            .max(if content.buttons.is_empty() {
                0.0
            } else {
                row_w
            })
            .min(max_w);
        let body_job = content
            .body
            .as_ref()
            .map(|t| body_text(t, &content.code, w - 2.0 * EDGE, &pal));
        let body = body_job.clone().map(|j| painter.layout_job(j));
        // the parts below the header, each followed by an 8 px gap, and the last gap grows to 12 px
        let body_h = body.as_ref().map_or(0.0, |b| b.size().y.min(BODY_MAX_H));
        let extra: f32 = [
            if content.progress.is_some() { 4.0 } else { 0.0 },
            body_h,
            content.keys.len() as f32 * (theme::KEYCAP_H + 6.0),
            if content.input { 36.0 } else { 0.0 },
            if content.buttons.is_empty() {
                0.0
            } else {
                36.0
            },
        ]
        .into_iter()
        .filter(|h| *h > 0.0)
        .map(|h| h + 8.0)
        .sum();
        let target = Vec2::new(
            w,
            header_h + if extra > 0.0 { extra + EDGE - 8.0 } else { 0.0 },
        );

        self.morph.aim(target);
        if self.reduce {
            self.morph.snap();
        }
        let animating = self.morph.step(dt);
        // The window keeps its size while the pill moves in it. It grows only for a target that
        // does not fit, and the pill of this frame is already painted for the new size.
        let ppp = ctx.pixels_per_point();
        let hwnd = pill_window();
        let need = win_size(target.max(CANVAS.min(Vec2::new(max_w, f32::INFINITY)))) * ppp;
        // even, so the center is on a pixel edge
        let need = ((need.x / 2.0).ceil() as i32 * 2, need.y.ceil() as i32);
        let win = hwnd
            .and_then(|h| glint_win::shell::grow(h, need.0, need.1))
            .unwrap_or(need);
        // checked every frame: Windows moves windows after sleep and monitor changes
        if self.anchored
            && let Some(h) = hwnd
        {
            glint_win::shell::anchor_top(h);
        }

        // whole pixels on both sides of the center: the edges move in step and the center rests
        let mid = (win.0 / 2) as f32;
        let half = (self.morph.size().x * ppp / 2.0).round();
        let size = Vec2::new(half * 2.0 / ppp, self.morph.size().y);
        let o = Pos2::new((mid - half) / ppp, TOP_MARGIN);
        let rect = Rect::from_min_size(o, size);
        let radius = self.morph.radius();
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(win.0 as f32, win.1 as f32) / ppp);
        ui.set_clip_rect(canvas);
        let painter = ui.painter().clone();
        paint::draw_pill(&painter, rect, radius, &pal);
        // autonomous mode and watching are always marked in yellow
        if auto || self.watch.watching().is_some() {
            painter.rect_stroke(
                rect,
                radius,
                Stroke::new(2.0, pal.accent_text),
                egui::StrokeKind::Inside,
            );
        }

        // the whole surface drags the pill; a click on the resting pill opens the text box
        // no focus: Tab must not stop on something that shows no ring
        let bg = ui.interact(rect, ui.scope_id().with("bg"), Sense::CLICK | Sense::DRAG);
        if bg.drag_started() {
            self.anchored = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        // parts that do not fit yet stay hidden while the pill grows
        ui.shrink_clip_rect(rect);
        let painter = ui.painter().clone();
        let cy = header_h / 2.0;
        let logo = Rect::from_center_size(o + Vec2::new(EDGE + 12.0, cy), Vec2::splat(24.0));
        icons::image(&ctx, Icon::Logo, 24.0, egui::Color32::WHITE).paint_at(ui, logo);

        let close =
            Rect::from_center_size(o + Vec2::new(size.x - 10.0 - 16.0, cy), Vec2::splat(32.0));
        let mic = close.translate(Vec2::new(-36.0, 0.0));
        let muted = self.listen.as_ref().map(|l| l.ears.muted());
        let (mic_icon, mic_tip, mic_on) = match muted {
            Some(true) => (Icon::MicOff, "unmute", false),
            Some(false) => (Icon::Mic, "mute", true),
            None => (Icon::Mic, "tray.dictate", dict_on),
        };
        // left to right, so Tab follows the picture
        let live_r = theme::icon_button_at(
            ui,
            mic.translate(Vec2::new(-36.0, 0.0)),
            ui.scope_id().with("live"),
            Icon::Voice,
            &format!("{} (Ctrl+Alt+L)", s(&lang, "live_mode")),
            muted.is_some(),
        );
        let mic_r = theme::icon_button_at(
            ui,
            mic,
            ui.scope_id().with("mic"),
            mic_icon,
            &s(&lang, mic_tip),
            mic_on,
        );
        let close_r = theme::icon_button_at(
            ui,
            close,
            ui.scope_id().with("close"),
            Icon::Cancel,
            &s(&lang, "hide"),
            false,
        );

        // state icon (bars, spinner or warning) then label
        let ix = EDGE + 24.0 + 10.0;
        let mut painter = painter.with_clip_rect(rect.with_max_x(close.left() - 74.0));
        let (alpha, rise) = self
            .head_fade
            .begin(&painter, rect, head_key, now, self.reduce);
        painter.set_opacity(alpha);
        let cy = cy + rise;
        let icon = |icon| {
            let at = Rect::from_center_size(o + Vec2::new(ix + 9.0, cy), Vec2::splat(18.0));
            let tex = icons::texture(&ctx, icon).id();
            let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            painter.image(tex, at, uv, pal.accent_text);
        };
        if listening {
            // shortcut: a still icon, until the audio engines report a microphone level
            icon(Icon::Voice);
        } else if thinking {
            for i in 0..3 {
                let a = if self.reduce {
                    1.0
                } else {
                    0.3 + 0.7 * (now as f32 * 5.0 - i as f32 * 0.9).sin().max(0.0)
                };
                painter.circle_filled(
                    o + Vec2::new(ix + 2.0 + i as f32 * 6.0, cy),
                    2.5,
                    pal.accent_text.gamma_multiply(a),
                );
            }
        } else if approval {
            icon(Icon::Alert);
        }
        let at = o + Vec2::new(ix + icon_w, cy - header.size().y / 2.0);
        if header.elided {
            let label = Rect::from_min_size(at, header.size());
            ui.interact(label, ui.scope_id().with("step"), Sense::hover())
                .on_hover_text(full_label);
        }
        painter.galley(at, header, pal.text);
        self.head_fade.end(&painter);

        // Only a change of the parts fades. Text that streams into the same parts does not.
        let fixed = matches!(
            self.view,
            View::Reply { .. } | View::Approval(..) | View::Ask(..)
        ) && self.listen.is_none()
            && !dict_on;
        let body_key = (
            std::mem::discriminant(&self.view),
            (dict_on, self.watch.watching().is_some(), muted),
            (
                content.input,
                content.progress.is_some(),
                content.keys.len(),
            ),
            content.buttons.iter().map(|b| &b.0).collect::<Vec<_>>(),
            (content.body.is_some(), fixed.then_some(&content.body)),
        );
        // The padding stays free while the edge moves. A focus ring is 4 pt outside its widget, so
        // the clip gives it room when the pill comes to rest.
        let inset = EDGE - 5.0 + (self.morph.size() - target).abs().max_elem().min(5.0);
        ui.shrink_clip_rect(Rect::from_min_max(
            rect.min + Vec2::new(inset, 0.0),
            rect.max - Vec2::splat(inset),
        ));
        let (alpha, rise) = self
            .body_fade
            .begin(ui.painter(), rect, body_key, now, self.reduce);
        ui.set_opacity(alpha);
        // a button that is cut by the edge looks broken, so it fades in with its visible part
        let clip = ui.clip_rect();
        let seen = |r: Rect| {
            let v = r.intersect(clip).size() / r.size();
            alpha * v.min_elem().clamp(0.0, 1.0)
        };
        let painter = ui.painter().clone();
        let o = o + Vec2::new(0.0, rise);
        let mut y = header_h;
        if let Some(done) = content.progress {
            let r = Rect::from_min_size(o + Vec2::new(EDGE, y), Vec2::new(w - 2.0 * EDGE, 4.0));
            theme::progress_bar(&painter, r, done, now, &pal);
            y += 12.0;
        }
        if let Some(job) = body_job {
            let r = Rect::from_min_size(o + Vec2::new(EDGE, y), Vec2::new(w - 2.0 * EDGE, body_h));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
            child.set_clip_rect(r.intersect(ui.clip_rect()));
            let follow = matches!(self.view, View::Voice(_));
            scroll_text(&mut child, job, body_h, follow);
            y += body_h + 8.0;
        }
        for (hotkey, caption) in &content.keys {
            let at = o + Vec2::new(EDGE, y);
            let w = theme::keycaps_at(&painter, at, hotkey, &pal);
            painter.text(
                at + Vec2::new(w + 8.0, theme::KEYCAP_H / 2.0),
                egui::Align2::LEFT_CENTER,
                caption,
                FontId::proportional(12.0),
                pal.muted,
            );
            y += theme::KEYCAP_H + 6.0;
        }
        if !content.keys.is_empty() {
            y += 2.0;
        }
        let mut act = None;
        if content.input {
            let r = Rect::from_min_size(
                o + Vec2::new(EDGE, y),
                Vec2::new((w - 2.0 * EDGE - 44.0).max(10.0), 36.0),
            );
            let edit = theme::input(&mut self.text)
                .hint_text(s(&lang, "pill.placeholder"))
                .desired_width(r.width());
            let res = ui.put(r, edit);
            if std::mem::take(&mut self.focus_text) {
                res.request_focus();
            }
            if res.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                act = Some(Act::Send);
            }
            let send = Rect::from_min_size(Pos2::new(r.right() + 8.0, r.top()), Vec2::splat(36.0));
            ui.set_opacity(seen(send));
            if theme::icon_button_at(
                ui,
                send,
                ui.scope_id().with("send"),
                Icon::Send,
                &s(&lang, "send"),
                true,
            )
            .clicked()
            {
                act = Some(Act::Send);
            }
            y += 44.0;
        }
        let mut bx = EDGE;
        for (i, ((name, a), w)) in content.buttons.iter().zip(&button_w).enumerate() {
            let br = Rect::from_min_size(o + Vec2::new(bx, y), Vec2::new(*w, 36.0));
            bx += w + 8.0;
            let icon = match a {
                Act::Send => Icon::Send,
                Act::Stop => Icon::Stop,
                Act::Allow => Icon::Check,
                Act::Deny => Icon::Cancel,
                Act::Skip => Icon::ArrowRight,
                Act::Dismiss => Icon::Check,
                Act::NewTask => Icon::Plus,
                Act::Settings => Icon::Settings,
                Act::SaveWorkflow => Icon::Download,
                Act::StopWatching => Icon::Stop,
                Act::Mute if muted == Some(true) => Icon::Mic,
                Act::Mute => Icon::MicOff,
                Act::EndLive => Icon::Cancel,
            };
            // With a text box the Send button is the primary one, in a question it is Allow.
            let main = if matches!(self.view, View::Approval(..)) {
                *a == Act::Allow
            } else {
                i == 0 && !content.input
            };
            let kind = if main { Kind::Primary } else { Kind::Secondary };
            ui.set_opacity(seen(br));
            // by action: a press that began on Stop must not end as a click on Allow
            let id = ui.scope_id().with(("btn", *a as u8));
            let r = theme::button_at(ui, br, id, icon, name, kind);
            if r.clicked() {
                act = Some(*a);
            }
            // each new question starts on "Do not allow", so a stray Enter allows nothing
            if *a == Act::Deny
                && let View::Approval(.., asked) = &self.view
            {
                let key = egui::Id::unique("asked");
                if ctx.data(|d| d.get_temp::<Instant>(key)) != Some(*asked) {
                    ctx.data_mut(|d| d.insert_temp(key, *asked));
                    r.request_focus();
                }
            }
        }
        self.body_fade.end(ui.painter());

        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.dict.is_some() {
                self.dict = None;
            } else {
                self.close_box();
            }
        }
        if mic_r.clicked() {
            if self.listen.is_some() {
                self.act(&ctx, Act::Mute);
            } else {
                self.handle(&ctx, Cmd::ToggleDictate);
            }
        }
        if live_r.clicked() {
            self.handle(&ctx, Cmd::ToggleLive);
        }
        if close_r.clicked() {
            // a running task goes on; leaving Input makes the next Ctrl+Space open it again
            self.close_box();
            hide_pill();
        }
        // a click on the resting pill opens the text box
        if bg.clicked() && matches!(self.view, View::Idle) && self.dict.is_none() {
            self.view = View::Input;
            self.focus_text = true;
            self.runner.warm(lock(&self.cfg).clone());
        }
        if let Some(a) = act {
            self.act(&ctx, a);
        }

        self.frames = self.frames.saturating_add(1);
        if self.frames == 2
            && let Some(h) = hwnd
        {
            glint_win::shell::remove_dwm_frame(h);
            // screenshots for the model must not show the pill and its Allow button
            let _ = glint_win::window::exclude_from_capture(h);
        }
        // eframe shows the window after its first frames, so hide after that
        if self.frames == 4 && self.minimized {
            hide_pill();
        }
        // Outside this region the window does not exist for Windows, so clicks and window lookups
        // go to the window below. It holds the shadow, and a moving pill never leaves it.
        let tip = ctx.memory(|m| {
            m.areas()
                .visible_layer_ids()
                .iter()
                .any(|l| l.order == egui::Order::Tooltip)
        });
        let end = Rect::from_center_size(rect.center_top(), Vec2::new(target.x, 0.0));
        let full = Rect::from_min_max(
            Pos2::ZERO.max(rect.min.min(end.min) - Vec2::splat(PAD)),
            rect.max.max(Pos2::new(end.max.x, TOP_MARGIN + target.y)) + Vec2::splat(PAD),
        );
        let px = if tip { canvas } else { full } * ppp;
        let mut region = [
            px.left().floor() as i32,
            px.top().floor() as i32,
            px.right().ceil() as i32,
            px.bottom().ceil() as i32,
        ];
        if animating && let Some(r) = self.region {
            region = [
                region[0].min(r[0]),
                region[1].min(r[1]),
                region[2].max(r[2]),
                region[3].max(r[3]),
            ];
        }
        if let Some(h) = hwnd
            && self.region != Some(region)
        {
            glint_win::window::set_region(h, region);
            self.region = Some(region);
        }
        // let clicks fall through the shadow padding; polled because a passthrough window gets no pointer events
        let over = hwnd
            .and_then(glint_win::shell::cursor_in_window)
            .is_none_or(|(x, y)| {
                rect.expand(3.0)
                    .contains(Pos2::new(x as f32, y as f32) / ppp)
            });
        // set directly: a winit passthrough command rewrites the whole style and brings the
        // title bar back. Writes only on a change.
        if let Some(h) = hwnd {
            glint_win::window::set_click_through(h, !over);
        }

        let loops = thinking || content.progress == Some(None);
        let moves = animating || self.head_fade.active() || self.body_fade.active();
        self.desktop.overlay.app_moves(moves);
        if moves || self.frames < 6 || loops && !self.reduce {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_follows_only_from_the_bottom() {
        let ctx = egui::Context::default();
        let frame = |lines: usize, wheel: f32| {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(300.0, 200.0),
                )),
                ..Default::default()
            };
            input
                .events
                .push(egui::Event::PointerMoved(egui::pos2(10.0, 50.0)));
            if wheel != 0.0 {
                input.events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, wheel),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: Default::default(),
                });
            }
            let mut left = 0.0;
            ctx.run_ui(input, |ui| {
                let text = "line\n".repeat(lines);
                let font = FontId::proportional(14.0);
                let job = LayoutJob::simple(text, font, egui::Color32::WHITE, 300.0);
                let out = scroll_text(ui, job, 100.0, true);
                left =
                    out.content_size.y - out.inner_rect.height() - out.state.unclamped_offset().y;
            })
            .textures_delta
            .clear();
            left
        };
        let settle = |lines| (0..20).fold(0.0, |_, _| frame(lines, 0.0));
        settle(20);
        assert!(settle(30).abs() < 1.0, "new text shows");
        frame(30, 60.0);
        let up = settle(30);
        assert!(up > 20.0, "the wheel scrolls up: {up}");
        assert!(settle(40) > up, "new text does not pull the user down");
    }

    #[test]
    fn routines_ask_first() {
        use glint_core::cmd_tools::Tool;
        let save = Tool::SaveRoutine("work".into(), vec!["open notepad".into()]);
        assert!(
            routine_question("en", &save)
                .unwrap()
                .contains("open notepad")
        );
        assert!(routine_question("en", &Tool::DeleteRoutine("work".into())).is_some());
        assert!(routine_question("en", &Tool::ListRoutines).is_none());
    }

    #[test]
    fn summaries_and_paste_feature() {
        let h: Vec<String> = ["a", "b", "c", "d"].map(String::from).into();
        assert_eq!(live_summary("en", &[], None, 2, false), "2 s");
        assert_eq!(
            live_summary("en", &h, Some(5), 9, true),
            "Step 4 of 5 · 9 s\nDone: b\nDone: c\nNow: d"
        );
        assert_eq!(
            live_summary("en", &h[..1], None, 3, false),
            "Step 1 · 3 s\nDone: a"
        );
        assert_eq!(
            after_summary("en", &h[..2], 7, true),
            "Not finished: 2 steps, 7 s\nDone: a\nFailed at: b"
        );
        // without this feature Ctrl+V does nothing in every text box
        assert!(
            include_str!("../Cargo.toml").lines().any(|l| {
                l.starts_with("egui-winit") && l.contains(r#"features = ["clipboard"]"#)
            })
        );
    }

    #[test]
    fn close_and_reopen_keep_the_right_view() {
        let (view, hide) = toggled(View::Idle);
        assert!(matches!(view, View::Input) && !hide);
        let (view, hide) = toggled(view);
        assert!(matches!(view, View::Idle) && hide);
        assert!(matches!(closed(View::Input), View::Idle));
        // closing never answers or drops a question
        let (tx, mut rx) = oneshot::channel();
        let (view, _) = toggled(closed(View::Approval(
            "delete?".into(),
            Some(tx),
            Instant::now(),
        )));
        assert!(matches!(view, View::Approval(..)));
        assert_eq!(rx.try_recv(), Err(oneshot::error::TryRecvError::Empty));
        // a click meant for the view before does not allow anything
        let now = Instant::now();
        assert!(too_soon(now));
        assert!(
            !now.checked_sub(std::time::Duration::from_millis(401))
                .is_some_and(too_soon)
        );
        // Stop replaces the view, and the dropped sender reads as no
        drop(view);
        assert_eq!(rx.try_recv(), Err(oneshot::error::TryRecvError::Closed));
    }
}
