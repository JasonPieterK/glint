//! Settings window: an egui viewport of the app. Saves to `%APPDATA%\Glint\config.json`.
use crate::config::{data_dir, path as config_path};
use crate::icons::{self, Icon};
use crate::strings::s;
use crate::theme::{self, Kind, Palette, button, card, divider, muted, row, stack, toggle};
use crate::winhost::{SharedConfig, lock, open_with_shell};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use glint_ai::{ProviderConfig, ProviderId, ProviderRegistry};
use glint_core::config::{ActionSpeed, AskBefore, Config};
use glint_core::errors::{GlintError, HOTKEY_TAKEN};
use glint_core::i18n::t;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

const LANGS: [(&str, &str); 4] = [
    ("en", "English"),
    ("ko", "한국어"),
    ("zh-Hans", "简体中文"),
    ("zh-Hant", "繁體中文"),
];

/// Dictation languages: Whisper code and label.
const SPEECH_LANGS: [(&str, &str); 5] = [
    ("auto", "Auto"),
    ("en", "English"),
    ("id", "Indonesia"),
    ("ko", "한국어"),
    ("zh", "中文"),
];

/// Hotkeys another program owns, as of the last registration.
pub static TAKEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
/// The key dictation uses when its own is taken.
pub static FALLBACK: std::sync::Mutex<Option<&str>> = std::sync::Mutex::new(None);

// ---- pure logic ----

pub fn provider_id(s: &str) -> Option<ProviderId> {
    ProviderId::ALL.into_iter().find(|p| p.as_str() == s)
}

/// Display name and logo of a provider.
fn provider_choice(id: ProviderId) -> theme::Choice {
    let (label, icon, colored) = match id {
        ProviderId::Chatgpt => ("ChatGPT", Icon::Openai, false),
        ProviderId::Openai => ("OpenAI", Icon::Openai, false),
        ProviderId::Gemini => ("Gemini", Icon::Gemini, true),
        ProviderId::Openrouter => ("OpenRouter", Icon::Openrouter, false),
        ProviderId::Vercel => ("Vercel", Icon::Vercel, false),
        ProviderId::Deepseek => ("DeepSeek", Icon::Deepseek, true),
        ProviderId::Trustedrouter => ("TrustedRouter", Icon::Trustedrouter, true),
        ProviderId::Custom => ("Custom", Icon::AiBrain, false),
        ProviderId::Local => ("Local", Icon::Qwen, true),
    };
    theme::Choice {
        label,
        icon,
        colored,
    }
}

pub fn clamp_speed(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.5, 3.0)
    } else {
        1.0
    }
}

/// An error as Settings shows it: the code stands on its own line.
fn coded(e: &GlintError, lang: &str) -> String {
    format!("{}\n{}", e.text(lang), e.id())
}

/// First problem found, as text for the user. `Ok` means the config can be saved.
pub fn validate(c: &Config) -> Result<(), String> {
    if provider_id(&c.provider).is_none() {
        return Err("Pick a provider.".into());
    }
    if !LANGS.iter().any(|(id, _)| *id == c.language) {
        return Err("Pick a language.".into());
    }
    for (name, v) in [
        ("Hotkey", &c.hotkey),
        ("Dictation hotkey", &c.dictate_hotkey),
    ] {
        if glint_win::hotkey::parse_hotkey(v).is_none() {
            return Err(format!("{name} is not valid. Example: Ctrl+Space."));
        }
    }
    if glint_win::hotkey::parse_hotkey(&c.hotkey)
        == glint_win::hotkey::parse_hotkey(&c.dictate_hotkey)
    {
        return Err("The two hotkeys must differ.".into());
    }
    if !(0.5..=3.0).contains(&c.mouse_speed) {
        return Err("Pointer speed runs from 0.5 to 3.".into());
    }
    if c.provider == "custom" {
        glint_ai::normalize_base_url(&c.base_url).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// A flag the window did not touch keeps the value the app has now.
fn keep_tray_change(work: &mut Config, opened: (bool, bool), now: &Config) {
    if (work.autonomous, work.keep_autonomous) == opened {
        work.autonomous = now.autonomous;
        work.keep_autonomous = now.keep_autonomous;
    }
}

/// A secret name: 1 to 40 chars, no control characters, not a duplicate.
pub fn secret_name_ok(name: &str, existing: &[String]) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 40 || !crate::vault::ok_name(n) {
        return Err("Use 1 to 40 letters, digits, - or _ for the name.".into());
    }
    if existing.iter().any(|e| e.eq_ignore_ascii_case(n)) {
        return Err("That name exists already.".into());
    }
    Ok(n.to_string())
}

pub fn viewport_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("glint-settings")
}

// ---- window ----

#[derive(Clone, Copy, PartialEq)]
enum Section {
    Provider,
    Chatgpt,
    Local,
    Safety,
    Secrets,
    Voice,
    Display,
    General,
    About,
}

const SECTIONS: [(Section, &str, Icon); 9] = [
    (Section::Provider, "settings.nav.provider", Icon::AiBrain),
    (Section::Chatgpt, "settings.nav.chatgpt", Icon::SignIn),
    (Section::Local, "settings.nav.local", Icon::Computer),
    (Section::Safety, "settings.nav.safety", Icon::Shield),
    (Section::Secrets, "settings.nav.secrets", Icon::Key),
    (Section::Voice, "settings.nav.voice", Icon::Voice),
    (Section::Display, "settings.nav.display", Icon::Monitor),
    (Section::General, "settings.nav.general", Icon::Settings),
    (Section::About, "settings.nav.about", Icon::Info),
];

const SETUP_STEPS: [&str; 3] = [
    "setup.step.provider",
    "setup.step.language",
    "setup.step.hotkey",
];

enum Ev {
    Models(Result<(Vec<String>, String), GlintError>),
    SignInUrl(String),
    SignedIn(Result<(), GlintError>),
    Codex(Result<String, GlintError>),
    Local(Result<String, GlintError>),
    /// A passed test carries the typed key (provider, key, base URL) to save.
    Tested(Result<Option<(ProviderId, String, String)>, GlintError>),
}

pub struct App {
    shared: SharedConfig,
    work: Config,
    /// First start: a three step guide. Finish saves and marks setup as done.
    setup: bool,
    step: usize,
    ctx: egui::Context,
    rt: tokio::runtime::Runtime,
    tx: Sender<Ev>,
    rx: Receiver<Ev>,
    section: Section,
    key_input: String,
    key_saved: bool,
    key_warn: Option<String>,
    models: Vec<String>,
    note: String,
    busy: bool,
    /// The running wait: its task and start time, for Cancel and the slow line.
    task: Option<tokio::task::JoinHandle<()>>,
    since: std::time::Instant,
    loading_models: bool,
    confirm_codex: bool,
    codex_done: Arc<AtomicU64>,
    codex_total: Arc<AtomicU64>,
    secret_name: String,
    secret_value: String,
    /// Next in setup waits for the key test, then moves on.
    advance: bool,
    /// The sign-in page, to open it again.
    sign_url: Option<String>,
    codex: Option<std::path::PathBuf>,
    /// Microphones at the time the window opened.
    mics: Vec<String>,
    /// The hotkey row that records key presses, and the last problem of a row.
    recording: Option<usize>,
    record_note: Option<(usize, String)>,
    /// Autonomous flags when the window opened, to see if the user changed them here.
    opened: (bool, bool),
}

impl App {
    pub fn new(shared: SharedConfig, setup: bool, ctx: egui::Context) -> Self {
        let mut work = lock(&shared).clone();
        work.secret_names = crate::vault::list();
        work.open_at_login = crate::sys::opens_at_login();
        let (tx, rx) = channel();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("tokio runtime");
        let opened = (work.autonomous, work.keep_autonomous);
        let mut a = Self {
            opened,
            advance: false,
            sign_url: None,
            codex: None,
            shared,
            work,
            setup,
            step: 0,
            ctx,
            rt,
            tx,
            rx,
            section: Section::Provider,
            key_input: String::new(),
            key_saved: false,
            key_warn: None,
            models: Vec::new(),
            note: String::new(),
            busy: false,
            task: None,
            since: std::time::Instant::now(),
            loading_models: false,
            confirm_codex: false,
            codex_done: Arc::default(),
            codex_total: Arc::default(),
            secret_name: String::new(),
            secret_value: String::new(),
            mics: glint_audio::mic::names(),
            recording: None,
            record_note: None,
        };
        a.refresh_key();
        a
    }

    fn lang(&self) -> String {
        self.work.language.clone()
    }

    fn refresh_key(&mut self) {
        self.codex = glint_ai::installed_codex().or_else(glint_ai::find_codex);
        self.key_saved = provider_id(&self.work.provider)
            .and_then(|id| {
                glint_ai::resolve_key(id, Some(&self.work.base_url))
                    .ok()
                    .flatten()
            })
            .is_some();
    }

    fn provider_cfg(&self) -> Option<ProviderConfig> {
        let opt = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_string());
        let id = provider_id(&self.work.provider)?;
        Some(ProviderConfig {
            id,
            model: opt(&self.work.model),
            // The address belongs to the custom provider. No other key may go there.
            base_url: opt(&self.work.base_url).filter(|_| id == ProviderId::Custom),
            api_version: None,
            auth_header: None,
            extra_headers: vec![],
            extra_body: None,
            local: None,
            codex_path: None,
            speed: opt(&self.work.speed),
        })
    }

    /// Run a future on the worker and send its result to the window.
    fn spawn<F>(&mut self, f: F)
    where
        F: std::future::Future<Output = Ev> + Send + 'static,
    {
        self.busy = true;
        self.since = std::time::Instant::now();
        self.loading_models = false;
        self.codex_total.store(0, Ordering::Relaxed);
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        self.task = Some(self.rt.spawn(async move {
            let _ = tx.send(f.await);
            ctx.request_repaint_of(viewport_id());
        }));
    }

    /// Stop the running wait.
    fn cancel(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        // a result that is already queued belongs to the cancelled task
        while self.rx.try_recv().is_ok() {}
        self.busy = false;
        self.advance = false;
        self.sign_url = None;
    }

    fn drain(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            self.busy = false;
            match ev {
                Ev::Models(Ok((list, picked))) => {
                    self.note = format!("{} models. Using {picked}.", list.len());
                    self.work.model = picked;
                    self.models = list;
                }
                Ev::Models(Err(e)) => self.fail(e),
                Ev::Tested(Ok(None)) => self.note = "The connection works.".into(),
                Ev::Tested(Ok(Some((id, key, url)))) => {
                    let advance = std::mem::take(&mut self.advance);
                    match glint_ai::save_key(id, &key, Some(&url)) {
                        Ok(()) => {
                            self.note = "The connection works. Key saved.".into();
                            self.key_input.clear();
                            self.step += usize::from(advance);
                        }
                        Err(e) => self.fail(e),
                    }
                    self.refresh_key();
                }
                Ev::Tested(Err(e)) => {
                    self.advance = false;
                    self.fail(e);
                }
                Ev::SignInUrl(u) => {
                    open_with_shell(&u);
                    self.sign_url = Some(u);
                    self.busy = true;
                    self.note = "Finish the sign-in in your browser.".into();
                }
                Ev::SignedIn(r) => {
                    self.sign_url = None;
                    match r {
                        Ok(()) => self.note = "Signed in with ChatGPT.".into(),
                        Err(e) => self.fail(e),
                    }
                }
                Ev::Codex(r) => {
                    self.refresh_key();
                    match r {
                        Ok(p) => self.note = format!("Codex installed: {p}"),
                        Err(e) => self.fail(e),
                    }
                }
                Ev::Local(Ok(text)) => self.note = text,
                Ev::Local(Err(e)) => self.fail(e),
            }
        }
    }

    /// Show an error in the note: message, next step and code.
    fn fail(&mut self, e: impl Into<GlintError>) {
        let e = e.into();
        crate::actionlog::error("settings", &e);
        self.note = coded(&e, &self.lang());
    }

    fn save(&mut self) -> bool {
        if let Err(e) = validate(&self.work) {
            self.fail(e);
            return false;
        }
        if !self.work.autonomous {
            self.work.keep_autonomous = false;
        }
        self.work.setup_done = true;
        if !self.work.save_dictation_audio {
            let _ = std::fs::remove_file(crate::config::last_audio());
        }
        {
            // the tray may have changed these while the window was open
            let now = lock(&self.shared);
            keep_tray_change(&mut self.work, self.opened, &now);
        }
        self.work.mouse_speed = clamp_speed(self.work.mouse_speed);
        match self.work.save(&config_path()) {
            Ok(()) => {
                *lock(&self.shared) = self.work.clone();
                self.opened = (self.work.autonomous, self.work.keep_autonomous);
                self.note = t(&self.lang(), "settings.saved").to_string();
                if !self.key_input.trim().is_empty() {
                    self.note =
                        "Saved. The typed API key is not saved yet. Press the key button under it."
                            .into();
                }
                if !crate::sys::set_open_at_login(self.work.open_at_login) {
                    self.fail("Saved, but Windows refused the open at login change.");
                }
                true
            }
            Err(e) => {
                self.fail(format!("Could not save: {e}"));
                false
            }
        }
    }
}

impl App {
    /// Next or Finish in setup.
    fn next(&mut self, ctx: &egui::Context) {
        self.note.clear();
        if self.step == 0 {
            let id = provider_id(&self.work.provider);
            if self.work.provider == "custom"
                && let Err(e) = glint_ai::normalize_base_url(&self.work.base_url)
            {
                self.fail(e);
                return;
            }
            let takes_key = !matches!(id, Some(ProviderId::Chatgpt | ProviderId::Local) | None);
            let env = id.and_then(|i| glint_ai::env_key_name(i, Some(&self.work.base_url)));
            if takes_key && env.is_none() && !self.key_input.trim().is_empty() {
                // a pasted key must not get lost by pressing Next
                if self.key_warn.is_some() {
                    self.fail(
                        "That key is for another service. Fix it, clear the box, or skip setup.",
                    );
                } else {
                    self.advance = true;
                    self.test_key();
                }
                return;
            }
        }
        if self.step + 1 < SETUP_STEPS.len() {
            self.step += 1;
        } else if self.save() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Leave setup with the settings as they were. It does not open again.
    fn skip(&mut self, ctx: &egui::Context) {
        self.cancel();
        let mut c = lock(&self.shared);
        c.setup_done = true;
        c.language = self.work.language.clone();
        match c.save(&config_path()) {
            Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(e) => {
                drop(c);
                self.fail(format!("Could not save: {e}"));
            }
        }
    }

    pub fn draw(&mut self, ui: &mut egui::Ui) {
        self.drain();
        // a click anywhere ends a recording, so no hidden row keeps the keyboard
        if ui.input(|i| i.pointer.any_pressed()) {
            self.stop_recording();
        }
        if self.recording.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(30));
        }
        let lang = self.lang();
        egui::Panel::bottom("bar")
            .frame(bar_frame(ui))
            .show(ui, |ui| self.bar(ui, &lang));
        if self.setup {
            egui::Panel::top("steps")
                .frame(bar_frame(ui))
                .show(ui, |ui| self.steps(ui, &lang));
        } else {
            egui::Panel::left("nav")
                .exact_size(210.0)
                .resizable(false)
                .frame(bar_frame(ui))
                .show(ui, |ui| self.nav(ui, &lang));
        }
        let fill = egui::Frame::new()
            .fill(Palette::of(ui.ctx()).bg)
            .inner_margin(egui::Margin::symmetric(24, 16));
        egui::CentralPanel::default().frame(fill).show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let width = ui.available_width().min(600.0);
                    if self.setup {
                        // the guide has no sidebar, so its column sits in the middle
                        let side = (ui.available_width() - width) / 2.0;
                        ui.horizontal_top(|ui| {
                            ui.add_space(side);
                            ui.vertical(|ui| {
                                ui.set_width(width);
                                self.setup_ui(ui, &lang);
                            });
                        });
                    } else {
                        ui.set_max_width(width);
                        self.section_ui(ui, &lang);
                    }
                });
        });
        self.codex_dialog(ui.ctx());
    }

    fn nav(&mut self, ui: &mut egui::Ui, lang: &str) {
        let p = Palette::of(ui.ctx());
        ui.horizontal(|ui| {
            icons::icon(ui, Icon::Logo, 24.0, Color32::WHITE);
            ui.heading(t(lang, "settings.title"));
        });
        ui.add_space(8.0);
        let top = ui.cursor().top();
        let at = SECTIONS
            .iter()
            .position(|(s, ..)| *s == self.section)
            .unwrap_or(0);
        let y = theme::glide(ui.ctx(), egui::Id::unique("nav-marker"), 40.0 * at as f32);
        let marker = Rect::from_min_size(
            Pos2::new(ui.cursor().left(), top + y),
            Vec2::new(ui.available_width(), 36.0),
        );
        ui.painter().rect_filled(marker, 6.0, p.hover);
        ui.painter().rect_filled(
            Rect::from_min_size(marker.min + Vec2::new(0.0, 8.0), Vec2::new(3.0, 20.0)),
            1.5,
            p.accent,
        );
        ui.spacing_mut().item_spacing.y = 4.0;
        for (section, key, icon) in SECTIONS {
            let (rect, r) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::click());
            r.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::Role::Button,
                    true,
                    self.section == section,
                    t(lang, key),
                )
            });
            if r.clicked() {
                self.section = section;
                self.note.clear();
            }
            if r.has_focus() {
                ui.painter().rect_stroke(
                    rect,
                    6.0,
                    Stroke::new(2.0, p.accent_text),
                    egui::StrokeKind::Inside,
                );
            }
            let color = if self.section == section || r.hovered() {
                p.text
            } else {
                p.muted
            };
            let at = Rect::from_center_size(
                Pos2::new(rect.left() + 21.0, rect.center().y),
                Vec2::splat(18.0),
            );
            icons::image(ui.ctx(), icon, 18.0, color).paint_at(ui, at);
            ui.painter().text(
                Pos2::new(rect.left() + 40.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                t(lang, key),
                egui::FontId::proportional(14.0),
                color,
            );
        }
    }

    /// Setup header: logo, title and the step indicator.
    fn steps(&mut self, ui: &mut egui::Ui, lang: &str) {
        let p = Palette::of(ui.ctx());
        ui.horizontal(|ui| {
            icons::icon(ui, Icon::Logo, 32.0, Color32::WHITE);
            ui.label(RichText::new(t(lang, "setup.welcome")).font(theme::semibold(28.0)));
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            for (i, key) in SETUP_STEPS.iter().enumerate() {
                let (dot, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                let done = i < self.step;
                ui.painter().circle(
                    dot.center(),
                    11.0,
                    if i <= self.step { p.accent } else { p.bg },
                    Stroke::new(1.0, if i <= self.step { p.accent } else { p.off }),
                );
                if done {
                    icons::image(ui.ctx(), Icon::Check, 16.0, p.on_accent)
                        .paint_at(ui, Rect::from_center_size(dot.center(), Vec2::splat(16.0)));
                } else {
                    let color = if i == self.step { p.on_accent } else { p.muted };
                    ui.painter().text(
                        dot.center(),
                        egui::Align2::CENTER_CENTER,
                        (i + 1).to_string(),
                        theme::semibold(12.0),
                        color,
                    );
                }
                ui.label(
                    RichText::new(t(lang, key))
                        .size(12.0)
                        .color(if i == self.step { p.text } else { p.muted }),
                );
                ui.add_space(12.0);
            }
        });
    }

    fn bar(&mut self, ui: &mut egui::Ui, lang: &str) {
        // on its own line: a long error wraps instead of leaving the window
        if !self.note.is_empty() {
            muted(ui, &self.note);
        }
        ui.horizontal(|ui| {
            if !self.setup {
                if button(ui, Icon::Check, t(lang, "settings.save"), Kind::Primary).clicked() {
                    self.save();
                }
                if button(ui, Icon::Cancel, t(lang, "settings.close"), Kind::Secondary).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            } else {
                let (icon, key) = if self.step + 1 == SETUP_STEPS.len() {
                    (Icon::Check, "setup.finish")
                } else {
                    (Icon::ArrowRight, "setup.next")
                };
                // Finish closes the window, which would cut off a sign-in or download
                let last = self.step + 1 == SETUP_STEPS.len();
                ui.add_enabled_ui(!self.advance && !(last && self.busy), |ui| {
                    if button(ui, icon, t(lang, key), Kind::Primary).clicked() {
                        self.next(ui.ctx());
                    }
                });
                if self.step > 0
                    && button(ui, Icon::Home, t(lang, "setup.back"), Kind::Secondary).clicked()
                {
                    self.note.clear();
                    self.step -= 1;
                }
                let skip = crate::strings::s(lang, "skip_setup");
                if button(ui, Icon::Cancel, &skip, Kind::Secondary).clicked() {
                    self.skip(ui.ctx());
                }
            }
        });
        if self.busy {
            self.wait_rows(ui);
        }
    }

    /// Bar, seconds, Cancel and, after 10 s, what is slow. The note above names the task.
    fn wait_rows(&mut self, ui: &mut egui::Ui) {
        let secs = self.since.elapsed().as_secs();
        let (r, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 4.0), egui::Sense::hover());
        let pal = Palette::of(ui.ctx());
        theme::progress_bar(ui.painter(), r, None, ui.input(|i| i.time), &pal);
        ui.horizontal(|ui| {
            if button(ui, Icon::Cancel, "Cancel", Kind::Secondary).clicked() {
                self.cancel();
                self.note = "Cancelled.".into();
            }
            if let Some(u) = &self.sign_url
                && button(ui, Icon::SignIn, "Open sign-in page again", Kind::Secondary).clicked()
            {
                open_with_shell(u);
            }
            if secs >= 10 {
                muted(
                    ui,
                    &format!("{secs} s. The server, download or sign-in above is slow to answer."),
                );
            } else {
                muted(ui, &format!("{secs} s"));
            }
        });
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(
                if theme::reduce_motion() { 500 } else { 16 },
            ));
    }

    fn setup_ui(&mut self, ui: &mut egui::Ui, lang: &str) {
        match self.step {
            0 => {
                self.provider_ui(ui, lang);
                match provider_id(&self.work.provider) {
                    Some(ProviderId::Chatgpt) => self.chatgpt_ui(ui, lang),
                    Some(ProviderId::Local) => self.local_ui(ui, lang),
                    _ => {}
                }
            }
            1 => card(ui, |ui| self.language_row(ui, lang)),
            _ => {
                card(ui, |ui| self.hotkey_rows(ui, lang));
                card(ui, |ui| self.startup_rows(ui, lang));
            }
        }
    }

    fn section_ui(&mut self, ui: &mut egui::Ui, lang: &str) {
        if let Some((_, key, _)) = SECTIONS.iter().find(|(s, ..)| *s == self.section) {
            ui.label(RichText::new(t(lang, key)).font(theme::semibold(28.0)));
            ui.add_space(8.0);
        }
        match self.section {
            Section::Provider => self.provider_ui(ui, lang),
            Section::Chatgpt => self.chatgpt_ui(ui, lang),
            Section::Local => self.local_ui(ui, lang),
            Section::Safety => self.safety_ui(ui, lang),
            Section::Secrets => self.secrets_ui(ui, lang),
            Section::Voice => self.voice_ui(ui, lang),
            Section::Display => self.display_ui(ui, lang),
            Section::General => self.general_ui(ui, lang),
            Section::About => about_ui(ui),
        }
    }

    fn provider_ui(&mut self, ui: &mut egui::Ui, lang: &str) {
        let before = self.work.provider.clone();
        card(ui, |ui| {
            stack(
                ui,
                t(lang, "settings.provider"),
                "The service that runs the model.",
                |ui| {
                    let ids: Vec<ProviderId> = ProviderRegistry::ids().into_iter().collect();
                    let choices: Vec<_> = ids.iter().map(|&id| provider_choice(id)).collect();
                    let was = ids
                        .iter()
                        .position(|id| id.as_str() == self.work.provider)
                        .unwrap_or(0);
                    let mut at = was;
                    theme::dropdown(ui, t(lang, "settings.provider"), &choices, &mut at);
                    if at != was {
                        self.work.provider = ids[at].as_str().to_string();
                    }
                },
            );
        });
        if before != self.work.provider {
            // a running test or model list belongs to the old provider
            self.cancel();
            self.note.clear();
            // a model name of one service means nothing to another
            self.work.model.clear();
            self.work.speed.clear();
            // a newly picked provider does all of the work
            self.work.hybrid = "off".into();
            self.models.clear();
            self.key_input.clear();
            self.key_warn = None;
            self.refresh_key();
        }
        card(ui, |ui| {
            stack(
                ui,
                t(lang, "settings.model"),
                "Leave empty to use the default model.",
                |ui| {
                    ui.horizontal(|ui| {
                        ui.add(theme::input(&mut self.work.model));
                        ui.add_enabled_ui(!self.busy, |ui| {
                            if button(
                                ui,
                                Icon::Refresh,
                                t(lang, "settings.load_models"),
                                Kind::Secondary,
                            )
                            .clicked()
                            {
                                self.load_models();
                            }
                        });
                    });
                    if self.busy && self.loading_models {
                        // skeleton rows where the model names will be
                        for share in [0.7, 0.5, 0.6] {
                            let size = egui::vec2(ui.available_width() * share, 12.0);
                            let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                            ui.painter()
                                .rect_filled(r, 4.0, Palette::of(ui.ctx()).hover);
                        }
                    }
                    let speeds: &[(&str, &str)] = match self.work.provider.as_str() {
                        "chatgpt" => &[
                            ("", "Standard"),
                            ("priority", "Priority"),
                            ("ultrafast", "Ultrafast"),
                        ],
                        "openai" => &[("", "Standard"), ("fast", "Fast (double price)")],
                        _ => &[],
                    };
                    if let Some((_, first)) = speeds.first() {
                        let now = speeds.iter().find(|(v, _)| *v == self.work.speed);
                        egui::ComboBox::from_label("Speed")
                            .selected_text(now.map_or(*first, |(_, name)| name))
                            .show_ui(ui, |ui| {
                                for (value, name) in speeds {
                                    let value = value.to_string();
                                    ui.selectable_value(&mut self.work.speed, value, *name);
                                }
                            });
                    }
                    if !self.models.is_empty() {
                        egui::ComboBox::from_id_salt("models")
                            .selected_text(self.work.model.clone())
                            .width(360.0)
                            .show_ui(ui, |ui| {
                                for m in &self.models {
                                    ui.selectable_value(&mut self.work.model, m.clone(), m);
                                }
                            });
                    }
                },
            );
            if self.work.provider == "custom" {
                divider(ui);
                stack(
                    ui,
                    t(lang, "settings.base_url"),
                    "The address of your gateway.",
                    |ui| {
                        ui.add(
                            theme::input(&mut self.work.base_url)
                                .hint_text("https://gateway.example.com/v1")
                                .desired_width(f32::INFINITY),
                        );
                    },
                );
            }
        });
        let id = provider_id(&self.work.provider);
        if !matches!(id, Some(ProviderId::Chatgpt | ProviderId::Local) | None) {
            card(ui, |ui| self.key_rows(ui, lang, id));
        }
    }

    /// Test the typed key, or the one in use. Only a typed key that passes is saved.
    fn test_key(&mut self) {
        let Some(cfg) = self.provider_cfg() else {
            return;
        };
        let typed = self.key_input.trim().to_string();
        let url = self.work.base_url.clone();
        self.note = "Testing the connection...".into();
        self.spawn(async move {
            let run = async {
                let key = if typed.is_empty() {
                    glint_ai::resolve_key(cfg.id, cfg.base_url.as_deref())?
                } else {
                    Some(typed.clone())
                };
                glint_ai::test_connection(&cfg, key).await?;
                Ok((!typed.is_empty()).then_some((cfg.id, typed, url)))
            };
            Ev::Tested(run.await)
        });
    }

    fn load_models(&mut self) {
        let Some(cfg) = self.provider_cfg() else {
            return;
        };
        self.note = "Loading the model list...".into();
        // a key that is typed but not saved yet works here too
        let typed = Some(self.key_input.trim().to_string())
            .filter(|k| !k.is_empty() && self.key_warn.is_none());
        self.spawn(async move {
            let r = async {
                let list = match typed {
                    Some(k) => ProviderRegistry::list_models_with_key(&cfg, Some(k)).await,
                    None => ProviderRegistry::list_models(&cfg).await,
                }?;
                let ids: Vec<String> = list.iter().map(|m| m.id.clone()).collect();
                let picked = ProviderRegistry::resolve_from(&cfg, list)?;
                Ok((ids, picked.model))
            };
            Ev::Models(r.await)
        });
        self.loading_models = true;
    }

    fn key_rows(&mut self, ui: &mut egui::Ui, lang: &str, id: Option<ProviderId>) {
        stack(
            ui,
            t(lang, "settings.api_key"),
            "Kept in Windows Credential Manager.",
            |ui| {
                let hint = if self.key_saved {
                    "••••••••"
                } else {
                    ""
                };
                let r = ui.add(
                    theme::input(&mut self.key_input)
                        .password(true)
                        .hint_text(hint)
                        .desired_width(f32::INFINITY),
                );
                if r.changed() {
                    self.key_warn = id
                        .and_then(|i| glint_ai::check_key(i, &self.key_input))
                        .map(|w| coded(&w.message.into(), lang));
                }
                // shows that a paste arrived, since the box only shows dots
                let count = self.key_input.chars().count();
                if count > 0 {
                    crate::theme::muted(ui, &format!("{count} characters"));
                }
                if let Some(w) = &self.key_warn {
                    ui.colored_label(Palette::of(ui.ctx()).accent_text, w);
                }
                let env = id.and_then(|i| glint_ai::env_key_name(i, Some(&self.work.base_url)));
                if let Some(name) = &env {
                    ui.label(format!("Glint uses the key in {name}."));
                }
                ui.horizontal(|ui| {
                    let typed = !self.key_input.trim().is_empty();
                    // A key for another service is never sent or saved.
                    let save = typed && !self.busy && self.key_warn.is_none() && env.is_none();
                    ui.add_enabled_ui(save, |ui| {
                        if button(ui, Icon::Key, t(lang, "settings.key_save"), Kind::Secondary)
                            .clicked()
                        {
                            self.test_key();
                        }
                    });
                    // A keyless custom server can be tested too.
                    let test =
                        !typed && !self.busy && (self.key_saved || id == Some(ProviderId::Custom));
                    ui.add_enabled_ui(test, |ui| {
                        if button(ui, Icon::Play, t(lang, "settings.test"), Kind::Secondary)
                            .clicked()
                        {
                            self.test_key();
                        }
                    });
                    ui.add_enabled_ui(self.key_saved, |ui| {
                        if button(
                            ui,
                            Icon::Delete,
                            t(lang, "settings.key_delete"),
                            Kind::Secondary,
                        )
                        .clicked()
                            && let Some(id) = id
                        {
                            self.note.clear();
                            if let Err(e) = glint_ai::delete_key(id) {
                                self.fail(e);
                            }
                            self.refresh_key();
                        }
                    });
                    if self.key_saved {
                        status(ui, true, t(lang, "settings.key_saved"));
                    }
                });
            },
        );
    }

    fn chatgpt_ui(&mut self, ui: &mut egui::Ui, lang: &str) {
        let found = self.codex.clone();
        card(ui, |ui| {
            stack(
                ui,
                t(lang, "settings.signin"),
                "Use your ChatGPT account. Glint opens auth.openai.com in your browser. It needs the Codex command line tool.",
                |ui| {
                    status(
                        ui,
                        found.is_some(),
                        &found.as_ref().map_or("Codex: not found".to_string(), |p| {
                            format!("Codex: {}", p.display())
                        }),
                    );
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(!self.busy && found.is_some(), |ui| {
                            if button(
                                ui,
                                Icon::SignIn,
                                t(lang, "settings.signin"),
                                Kind::Secondary,
                            )
                            .clicked()
                            {
                                self.note = "Starting sign-in...".into();
                                let tx = self.tx.clone();
                                self.spawn(async move {
                                    let run = async {
                                        let s = glint_ai::CodexServer::spawn(None).await?;
                                        let si = s.start_sign_in().await?;
                                        let _ = tx.send(Ev::SignInUrl(si.auth_url));
                                        s.wait_login(&si.login_id, Duration::from_secs(300))
                                            .await
                                            .map_err(GlintError::from)
                                    };
                                    Ev::SignedIn(run.await)
                                });
                            }
                        });
                        if found.is_none() {
                            ui.add_enabled_ui(!self.busy, |ui| {
                                if button(
                                    ui,
                                    Icon::Download,
                                    t(lang, "settings.install_codex"),
                                    Kind::Secondary,
                                )
                                .clicked()
                                {
                                    self.confirm_codex = true;
                                }
                            });
                        }
                    });
                    if self.codex_total.load(Ordering::Relaxed) > 0 && self.busy {
                        let f = self.codex_done.load(Ordering::Relaxed) as f32
                            / self.codex_total.load(Ordering::Relaxed) as f32;
                        ui.add(egui::ProgressBar::new(f).show_percentage());
                    }
                },
            );
        });
    }

    fn codex_dialog(&mut self, ctx: &egui::Context) {
        if !self.confirm_codex {
            return;
        }
        egui::Window::new("Install Codex?").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label("Glint will download the Codex command line tool from the npm registry and put it in your local app data folder (Glint\\codex). The download size shows while it runs. Nothing else is installed.");
            ui.horizontal(|ui| {
                if button(ui, Icon::Download, "Download and install", Kind::Primary).clicked() {
                    self.confirm_codex = false;
                    self.note = "Downloading Codex...".into();
let (done, total) = (self.codex_done.clone(), self.codex_total.clone());
                    self.spawn(async move {
                        let r = glint_ai::install_codex(move |d, t| {
                            done.store(d, Ordering::Relaxed);
                            total.store(t, Ordering::Relaxed);
                        })
                        .await;
                        Ev::Codex(r.map(|p| p.display().to_string()).map_err(Into::into))
                    });
                }
                if button(ui, Icon::Cancel, "Cancel", Kind::Secondary).clicked() {
                    self.confirm_codex = false;
                }
            });
        });
    }

    fn local_ui(&mut self, ui: &mut egui::Ui, lang: &str) {
        card(ui, |ui| {
            let mut hybrid = self.work.hybrid_on();
            row(
                ui,
                t(lang, "settings.hybrid"),
                "Off: a cloud provider does all of the work. On: the model on this PC picks single clicks first. It failed the escalation test: docs/bench.md.",
                |ui| {
                    toggle(ui, &mut hybrid, t(lang, "settings.hybrid"));
                },
            );
            if hybrid != self.work.hybrid_on() {
                self.work.hybrid = if hybrid { "on" } else { "off" }.into();
            }
            divider(ui);
            row(
                ui,
                t(lang, "settings.local_loop"),
                "For a model on this PC or network. Off: a small step by step loop, clicks run, typing and Enter ask. On: the full loop, which asks before every click and key.",
                |ui| {
                    toggle(
                        ui,
                        &mut self.work.local_loop,
                        t(lang, "settings.local_loop"),
                    );
                },
            );
            divider(ui);
            row(
                ui,
                t(lang, "settings.free_commands"),
                "Cloud models only. A model may suggest one PowerShell line. You read it and click to allow it, every time.",
                |ui| {
                    toggle(
                        ui,
                        &mut self.work.free_commands,
                        t(lang, "settings.free_commands"),
                    );
                },
            );
        });
        card(ui, |ui| {
            path_row(
                ui,
                "llama-server.exe",
                "Empty: vendor\\llama next to Glint.",
                &mut self.work.llama_exe,
            );
            divider(ui);
            path_row(
                ui,
                "Vision model (.gguf)",
                "Empty: vendor\\llama next to Glint.",
                &mut self.work.llama_model,
            );
            divider(ui);
            row(
                ui,
                "Local server",
                "Start it once to check the files.",
                |ui| {
                    ui.add_enabled_ui(!self.busy, |ui| {
                        if button(
                            ui,
                            Icon::Play,
                            &format!("{} llama", t(lang, "settings.test")),
                            Kind::Secondary,
                        )
                        .clicked()
                        {
                            self.test_local();
                        }
                    });
                },
            );
        });
    }

    fn test_local(&mut self) {
        let cfg = crate::config::local_json(&self.work).and_then(|v| {
            serde_json::from_value::<glint_ai::LocalConfig>(v).map_err(|e| e.to_string())
        });
        self.note = "Starting the local server...".into();
        self.spawn(async move {
            let cfg = match cfg {
                Ok(c) => c,
                Err(e) => return Ev::Local(Err(e.into())),
            };
            let r = match glint_ai::LocalServer::start(&cfg).await {
                Ok(s) => {
                    let m = s.loaded_model().await.unwrap_or_default();
                    s.stop().await;
                    Ok(format!("Local server works. Model: {m}"))
                }
                Err(e) => Err(e.into()),
            };
            Ev::Local(r)
        });
    }

    fn safety_ui(&mut self, ui: &mut egui::Ui, lang: &str) {
        const LEVELS: [(AskBefore, &str); 4] = [
            (AskBefore::Nothing, "settings.ask.nothing"),
            (AskBefore::Costly, "settings.ask.costly"),
            (AskBefore::Sensitive, "settings.ask.sensitive"),
            (AskBefore::Everything, "settings.ask.everything"),
        ];
        card(ui, |ui| {
            let mut at = LEVELS
                .iter()
                .position(|(l, _)| *l == self.work.ask_before)
                .unwrap_or(2);
            let labels: Vec<String> = (0..4).map(|i| s(lang, &format!("ask.{i}"))).collect();
            stack(
                ui,
                t(lang, "settings.ask_before"),
                t(lang, LEVELS[at].1),
                |ui| theme::segmented(ui, "ask", &labels, &mut at),
            );
            self.work.ask_before = LEVELS[at].0;
        });
        card(ui, |ui| {
            row(
                ui,
                t(lang, "settings.autonomous"),
                t(lang, "settings.autonomous_warn"),
                |ui| {
                    toggle(
                        ui,
                        &mut self.work.autonomous,
                        t(lang, "settings.autonomous"),
                    );
                },
            );
            divider(ui);
            row(
                ui,
                t(lang, "settings.skip_delete"),
                "Off: delete, discard and close ask first, also in autonomous mode and workflows.",
                |ui| {
                    toggle(
                        ui,
                        &mut self.work.skip_delete_confirm,
                        t(lang, "settings.skip_delete"),
                    );
                },
            );
            divider(ui);
            row(
                ui,
                t(lang, "settings.keep_autonomous"),
                "Without this, autonomous mode turns off when Glint restarts.",
                |ui| {
                    ui.add_enabled_ui(self.work.autonomous, |ui| {
                        toggle(
                            ui,
                            &mut self.work.keep_autonomous,
                            t(lang, "settings.keep_autonomous"),
                        )
                    });
                },
            );
        });
    }

    fn secrets_ui(&mut self, ui: &mut egui::Ui, lang: &str) {
        let mut gone = None;
        card(ui, |ui| {
            if self.work.secret_names.is_empty() {
                muted(ui, "No saved secrets yet.");
            }
            for n in &self.work.secret_names {
                row(ui, n, "", |ui| {
                    if button(
                        ui,
                        Icon::Delete,
                        t(lang, "settings.secret_delete"),
                        Kind::Secondary,
                    )
                    .clicked()
                    {
                        gone = Some(n.clone());
                    }
                });
            }
        });
        if let Some(n) = gone {
            match crate::vault::delete(&n) {
                Ok(()) => {
                    self.work.secret_names.retain(|x| *x != n);
                    self.save();
                }
                Err(e) => self.fail(e),
            }
        }
        card(ui, |ui| {
            stack(
                ui,
                t(lang, "settings.secret_name"),
                "Letters, digits, - or _.",
                |ui| {
                    ui.add(theme::input(&mut self.secret_name));
                },
            );
            stack(
                ui,
                t(lang, "settings.secret_value"),
                "Saved in Windows Credential Manager. Never shown again.",
                |ui| {
                    ui.add(theme::input(&mut self.secret_value).password(true));
                },
            );
            ui.add_enabled_ui(!self.secret_value.is_empty(), |ui| {
                if button(
                    ui,
                    Icon::Plus,
                    t(lang, "settings.secret_add"),
                    Kind::Secondary,
                )
                .clicked()
                {
                    match secret_name_ok(&self.secret_name, &self.work.secret_names) {
                        Err(e) => self.fail(e),
                        Ok(n) => match crate::vault::save(&n, &self.secret_value) {
                            Ok(()) => {
                                self.work.secret_names.push(n);
                                self.secret_name.clear();
                                self.secret_value.clear();
                                self.save();
                            }
                            Err(e) => self.fail(e),
                        },
                    }
                }
            });
        });
    }

    fn hotkey_rows(&mut self, ui: &mut egui::Ui, lang: &str) {
        let defaults = Config::default();
        for (i, (key, help, default)) in [
            ("settings.hotkey", "Shows the Glint bar.", &defaults.hotkey),
            (
                "settings.dictate_hotkey",
                "Starts and stops dictation.",
                &defaults.dictate_hotkey,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if i > 0 {
                divider(ui);
            }
            self.poll_recorder(i);
            let v = if i == 0 {
                &self.work.hotkey
            } else {
                &self.work.dictate_hotkey
            }
            .clone();
            let other = if i == 0 {
                &self.work.dictate_hotkey
            } else {
                &self.work.hotkey
            };
            let parse = glint_win::hotkey::parse_hotkey;
            let recording = self.recording == Some(i);
            let taken = TAKEN.lock().unwrap_or_else(|e| e.into_inner()).contains(&v);
            let problem = if let Some((at, text)) = &self.record_note
                && *at == i
            {
                Some(coded(&text.as_str().into(), lang))
            } else if parse(&v).is_none() {
                Some(coded(
                    &"This combination is not allowed. Record a new one.".into(),
                    lang,
                ))
            } else if parse(&v) == parse(other) {
                Some(coded(
                    &"Both hotkeys are the same. Change one.".into(),
                    lang,
                ))
            } else if taken {
                let mut text = coded(&GlintError::new(HOTKEY_TAKEN, ""), lang);
                if let Some(active) = *FALLBACK.lock().unwrap_or_else(|e| e.into_inner())
                    && i == 1
                {
                    text = format!("{}: {active}. {text}", t(lang, key));
                }
                Some(text)
            } else {
                None
            };
            let help = if recording {
                "Press the keys now. Esc cancels."
            } else {
                help
            };
            let mut clicked = false;
            let mut reset = false;
            row(ui, t(lang, key), help, |ui| {
                // right to left: the reset button sits at the edge
                if v != *default {
                    reset = theme::button(ui, Icon::Refresh, "Reset", Kind::Secondary).clicked();
                }
                clicked = recorder(ui, t(lang, key), &v, recording);
            });
            if let Some(text) = problem {
                let red = Palette::of(ui.ctx()).red;
                ui.add(egui::Label::new(RichText::new(text).size(12.0).color(red)).wrap());
            }
            if reset {
                self.set_hotkey(i, default.clone());
                self.stop_recording();
            }
            if clicked && !recording {
                glint_win::keyboard::record(true);
                self.recording = Some(i);
                self.record_note = None;
            }
        }
    }

    fn set_hotkey(&mut self, i: usize, v: String) {
        if i == 0 {
            self.work.hotkey = v;
        } else {
            self.work.dictate_hotkey = v;
        }
        self.record_note = None;
    }

    fn stop_recording(&mut self) {
        if self.recording.take().is_some() {
            glint_win::keyboard::record(false);
        }
    }

    fn poll_recorder(&mut self, i: usize) {
        use glint_win::keyboard::Recorded;
        if self.recording != Some(i) {
            return;
        }
        match glint_win::keyboard::take_recorded() {
            None => return,
            Some(Recorded::Cancel) => {}
            Some(Recorded::Unsupported) => {
                self.record_note = Some((
                    i,
                    "That key cannot be used. Use a letter, digit, F key, Space, Enter or Tab."
                        .into(),
                ));
                return;
            }
            Some(Recorded::Keys(keys)) => {
                if glint_win::hotkey::parse_hotkey(&keys).is_none() {
                    self.record_note = Some((i, "Hold Ctrl, Alt or Win with that key.".into()));
                    return;
                }
                let free = self.is_free(&keys);
                self.set_hotkey(i, keys);
                if !free {
                    self.record_note =
                        Some((i, "Another app uses this hotkey. Pick another one.".into()));
                }
            }
        }
        self.stop_recording();
    }

    /// True when Windows would give the hotkey to Glint, or Glint has it now.
    fn is_free(&self, keys: &str) -> bool {
        let parse = glint_win::hotkey::parse_hotkey;
        let ours = {
            let c = lock(&self.shared);
            [c.hotkey.clone(), c.dictate_hotkey.clone()]
        };
        ours.iter().any(|o| parse(o) == parse(keys)) || glint_win::hotkey::register(keys).is_ok()
    }

    fn voice_ui(&mut self, ui: &mut egui::Ui, lang: &str) {
        card(ui, |ui| self.hotkey_rows(ui, lang));
        card(ui, |ui| {
            row(
                ui,
                "Microphone",
                "Used by dictation, live mode and voice.",
                |ui| {
                    let now = &mut self.work.mic_device;
                    let shown = if now.is_empty() {
                        "Windows default".to_string()
                    } else {
                        now.clone()
                    };
                    egui::ComboBox::from_id_salt("mic")
                        .selected_text(shown)
                        .width(220.0)
                        .truncate()
                        .show_ui(ui, |ui| {
                            ui.selectable_value(now, String::new(), "Windows default");
                            for name in &self.mics {
                                ui.selectable_value(now, name.clone(), name);
                            }
                        });
                },
            );
            divider(ui);
            row(
                ui,
                "Speech language",
                "The language you speak when you dictate.",
                |ui| {
                    let now = SPEECH_LANGS
                        .iter()
                        .find(|(id, _)| *id == self.work.speech_language);
                    egui::ComboBox::from_id_salt("speech-lang")
                        .selected_text(now.map_or(self.work.speech_language.as_str(), |l| l.1))
                        .width(160.0)
                        .show_ui(ui, |ui| {
                            for (id, name) in SPEECH_LANGS {
                                ui.selectable_value(
                                    &mut self.work.speech_language,
                                    id.into(),
                                    name,
                                );
                            }
                        });
                },
            );
            divider(ui);
            let label = "Save last dictation audio";
            row(
                ui,
                label,
                "Keeps one file, last-dictation.wav in %APPDATA%\\Glint, to check accuracy. It stays on this PC.",
                |ui| {
                    toggle(ui, &mut self.work.save_dictation_audio, label);
                },
            );
        });
        card(ui, |ui| {
            path_row(
                ui,
                "whisper-server.exe",
                "Empty: vendor\\whisper next to Glint.",
                &mut self.work.whisper_exe,
            );
            divider(ui);
            path_row(
                ui,
                "Whisper model (.bin)",
                "Empty: vendor\\whisper next to Glint.",
                &mut self.work.whisper_model,
            );
        });
    }

    fn display_ui(&mut self, ui: &mut egui::Ui, lang: &str) {
        let mons = glint_win::capture::monitors();
        let name = |i: usize| {
            mons.get(i).map_or(format!("Monitor {}", i + 1), |m| {
                format!("Monitor {} ({}x{})", i + 1, m.width(), m.height())
            })
        };
        card(ui, |ui| {
            row(
                ui,
                t(lang, "settings.display"),
                "Glint sees this screen.",
                |ui| {
                    egui::ComboBox::from_id_salt("mon")
                        .selected_text(name(self.work.display_index))
                        .width(220.0)
                        .show_ui(ui, |ui| {
                            for i in 0..mons.len().max(1) {
                                ui.selectable_value(&mut self.work.display_index, i, name(i));
                            }
                        });
                },
            );
            divider(ui);
            row(
                ui,
                t(lang, "settings.mouse_speed"),
                "How fast the Glint pointer glides.",
                |ui| {
                    ui.add(
                        egui::Slider::new(&mut self.work.mouse_speed, 0.5..=3.0)
                            .suffix("x")
                            .fixed_decimals(1),
                    );
                },
            );
            divider(ui);
            const SPEEDS: [(ActionSpeed, &str); 3] = [
                (ActionSpeed::Deliberate, "settings.speed.deliberate"),
                (ActionSpeed::Balanced, "settings.speed.balanced"),
                (ActionSpeed::Fast, "settings.speed.fast"),
            ];
            let mut at = SPEEDS
                .iter()
                .position(|(l, _)| *l == self.work.action_speed)
                .unwrap_or(1);
            let labels = SPEEDS.map(|(_, key)| t(lang, key).to_string());
            stack(
                ui,
                t(lang, "settings.action_speed"),
                t(lang, "settings.action_speed_hint"),
                |ui| theme::segmented(ui, "action_speed", &labels, &mut at),
            );
            self.work.action_speed = SPEEDS[at].0;
        });
    }

    fn language_row(&mut self, ui: &mut egui::Ui, lang: &str) {
        let mut at = LANGS
            .iter()
            .position(|(id, _)| *id == self.work.language)
            .unwrap_or(0);
        let labels: Vec<String> = LANGS.iter().map(|l| l.1.to_string()).collect();
        stack(
            ui,
            t(lang, "settings.language"),
            "Used in the pill and in Settings.",
            |ui| theme::segmented(ui, "lang", &labels, &mut at),
        );
        self.work.language = LANGS[at].0.to_string();
    }

    fn startup_rows(&mut self, ui: &mut egui::Ui, lang: &str) {
        row(
            ui,
            t(lang, "settings.open_at_login"),
            "Start Glint when you sign in to Windows.",
            |ui| {
                toggle(
                    ui,
                    &mut self.work.open_at_login,
                    t(lang, "settings.open_at_login"),
                );
            },
        );
        divider(ui);
        row(
            ui,
            t(lang, "settings.updates"),
            "Glint tells you about a new version. It never installs one on its own.",
            |ui| {
                toggle(ui, &mut self.work.update_check, t(lang, "settings.updates"));
            },
        );
    }

    fn general_ui(&mut self, ui: &mut egui::Ui, lang: &str) {
        card(ui, |ui| {
            self.language_row(ui, lang);
            divider(ui);
            self.startup_rows(ui, lang);
        });
        card(ui, |ui| {
            stack(
                ui,
                t(lang, "settings.instructions"),
                "Glint adds these to every task.",
                |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.work.instructions)
                            .desired_rows(4)
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(10, 8)),
                    );
                },
            );
        });
        ui.horizontal(|ui| {
            for (key, icon, sub) in [
                ("settings.open_logs", Icon::FileLog, "logs"),
                ("settings.open_data", Icon::Folder, ""),
            ] {
                if button(ui, icon, t(lang, key), Kind::Secondary).clicked() {
                    let d = data_dir().join(sub);
                    let _ = std::fs::create_dir_all(&d);
                    open_with_shell(&d.to_string_lossy());
                }
            }
        });
    }
}

/// The hotkey as keycaps. A click starts recording. True when clicked.
fn recorder(ui: &mut egui::Ui, name: &str, hotkey: &str, recording: bool) -> bool {
    let p = Palette::of(ui.ctx());
    let (rect, r) = ui.allocate_exact_size(Vec2::new(220.0, 36.0), Sense::click());
    r.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name}: {hotkey}"))
    });
    let edge = if recording || r.has_focus() {
        Stroke::new(2.0, p.accent_text)
    } else {
        Stroke::new(1.0, p.line)
    };
    if r.hovered() {
        ui.painter().rect_filled(rect, 6.0, p.hover);
    }
    ui.painter()
        .rect_stroke(rect, 6.0, edge, egui::StrokeKind::Inside);
    let at = Pos2::new(rect.left() + 8.0, rect.center().y - theme::KEYCAP_H / 2.0);
    let shown = if recording {
        glint_win::keyboard::held().join("+")
    } else {
        hotkey.to_string()
    };
    if shown.is_empty() {
        ui.painter().text(
            Pos2::new(at.x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            "Press keys...",
            egui::FontId::proportional(14.0),
            p.muted,
        );
    } else {
        theme::keycaps_at(ui.painter(), at, &shown, &p);
    }
    r.on_hover_text("Click, then press the new keys").clicked()
}

/// Header, footer and sidebar: page color with room around the content.
fn bar_frame(ui: &egui::Ui) -> egui::Frame {
    egui::Frame::new()
        .fill(Palette::of(ui.ctx()).bg)
        .inner_margin(12)
}

/// A check or a warning icon with its text.
fn status(ui: &mut egui::Ui, ok: bool, text: &str) {
    let p = Palette::of(ui.ctx());
    let (icon, color) = if ok {
        (Icon::Check, p.green)
    } else {
        (Icon::Alert, p.muted)
    };
    ui.horizontal(|ui| {
        icons::icon(ui, icon, 16.0, color);
        ui.add(egui::Label::new(RichText::new(text).size(12.0).color(color)).wrap());
    });
}

fn path_row(ui: &mut egui::Ui, label: &str, help: &str, v: &mut String) {
    stack(ui, label, help, |ui| {
        ui.add(
            theme::input(v)
                .hint_text("REPLACE_ME_PATH")
                .desired_width(f32::INFINITY),
        );
        if !v.is_empty() {
            let ok = Path::new(v.as_str()).is_file();
            status(ui, ok, if ok { "Found" } else { "Not found" });
        }
    });
}

fn about_ui(ui: &mut egui::Ui) {
    card(ui, |ui| {
        ui.horizontal(|ui| {
            icons::icon(ui, Icon::Logo, 48.0, Color32::WHITE);
            ui.vertical(|ui| {
                ui.heading("Glint");
                muted(ui, "An open-source desktop agent for Windows.");
            });
        });
        divider(ui);
        row(ui, "Version", "", |ui| {
            ui.label(env!("CARGO_PKG_VERSION"));
        });
        row(ui, "License", "", |ui| {
            ui.label("MIT");
        });
        row(ui, "Source", "", |ui| {
            ui.hyperlink_to(
                "github.com/JasonPieterK/glint",
                "https://github.com/JasonPieterK/glint",
            );
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid() {
        assert!(validate(&Config::default()).is_ok());
    }

    #[test]
    fn rejects_bad_values() {
        let mut c = Config {
            hotkey: "Ctrl+".into(),
            ..Default::default()
        };
        assert!(validate(&c).is_err());
        c = Config::default();
        c.dictate_hotkey = c.hotkey.clone();
        assert!(validate(&c).is_err());
        c = Config::default();
        c.mouse_speed = 5.0;
        assert!(validate(&c).is_err());
        c = Config::default();
        c.provider = "custom".into();
        assert!(validate(&c).is_err());
        c.base_url = "https://gateway.example.com/v1".into();
        assert!(validate(&c).is_ok());
        c.language = "fr".into();
        assert!(validate(&c).is_err());
    }

    #[test]
    fn same_key_written_two_ways_and_tray_changes() {
        let c = Config {
            dictate_hotkey: "Control + Space".into(),
            ..Default::default()
        };
        assert!(validate(&c).is_err());
        // turned off from the tray while the window shows the old value
        let mut work = Config {
            autonomous: true,
            ..Default::default()
        };
        keep_tray_change(&mut work, (true, false), &Config::default());
        assert!(!work.autonomous);
        work.autonomous = true;
        keep_tray_change(&mut work, (false, false), &Config::default());
        assert!(work.autonomous);
    }

    #[test]
    fn speed_clamps() {
        assert_eq!(clamp_speed(9.0), 3.0);
        assert_eq!(clamp_speed(0.0), 0.5);
        assert_eq!(clamp_speed(f32::NAN), 1.0);
    }

    #[test]
    fn secret_names() {
        let have = vec!["Bank".to_string()];
        assert_eq!(secret_name_ok("  mail ", &have).unwrap(), "mail");
        assert!(secret_name_ok("bank", &have).is_err());
        assert!(secret_name_ok("", &have).is_err());
        assert!(secret_name_ok(&"x".repeat(41), &have).is_err());
    }

    #[test]
    fn provider_ids_parse() {
        assert_eq!(provider_id("gemini"), Some(ProviderId::Gemini));
        assert_eq!(provider_id("nope"), None);
    }
}
