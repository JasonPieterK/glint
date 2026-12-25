//! Shows the real pill with false states and logs each frame. It starts no hotkey, microphone,
//! agent job, and sends no input. Run it on a desktop:
//! `cargo test -p glint-app pill_demo -- --ignored --nocapture`
//! GLINT_DEMO_ZOOM=1.5 imitates 150% display scale. GLINT_DEMO_FRAMES=1 prints each frame.
//! GLINT_DEMO_THEME=light or dark selects the theme.
//! GLINT_DEMO_REDUCED=1 forces reduced motion. GLINT_DEMO_SHOTS=<folder> saves frames as PNG.
use super::*;
use eframe::egui::{ScreenshotCallback, Shape, ViewportCommand};

const LONG: &str = "The report is saved in Documents. It has three parts: a summary, a table \
of costs and a list of open questions. Two costs have no source, so check them before you send it.";

pub fn pick_theme(ctx: &egui::Context) {
    match std::env::var("GLINT_DEMO_THEME").as_deref() {
        Ok("light") => ctx.set_theme(egui::Theme::Light),
        Ok("dark") => ctx.set_theme(egui::Theme::Dark),
        _ => {}
    }
}

struct Demo {
    pill: Pill,
    at: usize,
    since: Instant,
    /// When the next state change came from another thread, like a hotkey or an agent event.
    event: Arc<Mutex<Option<Instant>>>,
    /// Milliseconds from that change to the end of its first frame.
    late: f32,
    last: Instant,
    /// Frame time in ms and pill center in physical pixels on the screen.
    log: Vec<(f32, f32)>,
    centers: Arc<Mutex<Vec<f32>>>,
    shots: Option<std::path::PathBuf>,
    reduced: bool,
    /// How many keys of the current step are sent.
    keys: usize,
}

fn pill(ctx: &egui::Context) -> Pill {
    let config = glint_core::config::Config::default();
    let bound = (config.hotkey.clone(), config.dictate_hotkey.clone());
    let cfg: SharedConfig = Arc::new(Mutex::new(config));
    let overlay = Arc::new(overlay::Overlay::new(ctx));
    let desktop = Arc::new(desktop::AppDesktop::new(cfg.clone(), overlay));
    let (cmd_tx, cmds) = channel();
    let (events_tx, events) = channel();
    let (live_tx, live_rx) = channel();
    Pill {
        cfg,
        view: View::Idle,
        text: String::new(),
        focus_text: false,
        morph: morph::Morph::new(Vec2::new(MIN_W, BASE_H), ROUND_H),
        head_fade: Default::default(),
        body_fade: Default::default(),
        update: None,
        reduce: false,
        last_sys: f64::NEG_INFINITY,
        anchored: true,
        dict: None,
        listen: None,
        cmds,
        cmd_tx,
        hotkeys: Vec::new(),
        bound,
        events_tx,
        events,
        live_tx,
        live_rx,
        live: None,
        runner: Runner::start(desktop.clone()),
        desktop,
        watch: Default::default(),
        job: None,
        late: Default::default(),
        started: Instant::now(),
        steps: 0,
        history: Vec::new(),
        total: None,
        acting: false,
        status_at: Instant::now(),
        warm: Arc::new(AtomicBool::new(true)),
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
        // past the frames that hide the pill from a screen capture
        frames: 10,
        minimized: false,
    }
}

/// Answers of the two approval questions.
static ANSWERS: Mutex<Vec<tokio::sync::oneshot::Receiver<bool>>> = Mutex::new(Vec::new());

fn question(p: &mut Pill) {
    let (tx, rx) = tokio::sync::oneshot::channel();
    ANSWERS.lock().unwrap().push(rx);
    p.view = View::Approval("Send the message to Ana?".into(), Some(tx), Instant::now());
}

type Step = (&'static str, u64, fn(&mut Pill, &egui::Context));

/// Name, milliseconds on screen, state.
const STEPS: &[Step] = &[
    ("rest", 1200, |_, _| {}),
    ("rest to input", 700, |p, _| {
        p.view = View::Input;
        p.focus_text = true;
    }),
    ("input to rest", 700, |p, _| p.view = View::Idle),
    ("rest to reply", 700, |p, _| {
        p.view = View::Reply {
            text: LONG.repeat(3),
            code: "GL-NET-001".into(),
            need_settings: true,
            can_save: true,
        }
    }),
    ("reply to busy", 700, |p, ctx| {
        p.job = Some(Hooks::new(p.events_tx.clone(), ctx.clone()));
        p.view = View::Busy("Thinking".into());
    }),
    ("busy, step 1", 400, |p, _| {
        p.event(UiEv::Status("Open Notepad".into()))
    }),
    ("busy, long step", 700, |p, _| {
        p.event(UiEv::Status(
            "Look for the quarterly report in the shared folder of the finance team".into(),
        ))
    }),
    ("busy with a pointer glide", 700, |p, _| {
        p.desktop.overlay.cursor_to(900, 600);
        p.desktop.overlay.tap(900, 600);
    }),
    ("grow while the pointer moves", 700, |p, _| {
        p.job = None;
        p.view = View::Reply {
            text: LONG.into(),
            code: String::new(),
            need_settings: false,
            can_save: false,
        };
        p.desktop.overlay.point_at(300, 300, "Here");
    }),
    ("still ring", 700, |p, _| p.desktop.overlay.clear()),
    ("card to rest, first part", 60, |p, _| p.view = View::Idle),
    ("new target in mid-flight", 700, |p, _| p.view = View::Input),
    ("approval, Enter", 900, |p, _| question(p)),
    ("approval, Tab and Enter", 900, |p, _| question(p)),
    ("end", 700, |p, _| p.view = View::Idle),
];

fn lock_centers(c: &Mutex<Vec<f32>>) -> std::sync::MutexGuard<'_, Vec<f32>> {
    c.lock().unwrap_or_else(|e| e.into_inner())
}

/// Sends the next state change after `ms` and wakes the pill, as the hotkey thread does.
fn send_later(event: &Arc<Mutex<Option<Instant>>>, ctx: &egui::Context, ms: u64) {
    let (event, ctx) = (event.clone(), ctx.clone());
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(ms));
        *event.lock().unwrap() = Some(Instant::now());
        ctx.request_repaint();
    });
}

impl Demo {
    fn report(&mut self, name: &str) {
        // the first time also holds the wait for the state change
        let mut ms: Vec<f32> = self.log.iter().skip(1).map(|l| l.0).collect();
        // the morph itself: later frames are paced by the caret and the polls
        ms.truncate(18);
        ms.sort_by(f32::total_cmp);
        let (lo, hi) = self
            .log
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), l| (a.min(l.1), b.max(l.1)));
        if let (Some(mid), Some(max)) = (ms.get(ms.len() / 2), ms.last()) {
            println!(
                "{name:30} frames {:3}  event to first {:4.1} ms  next 18: median {mid:5.1} ms  max {max:5.1} ms  center moved {:.2} px",
                self.log.len(),
                self.late,
                hi - lo
            );
        }
        if std::env::var_os("GLINT_DEMO_FRAMES").is_some() {
            for (ms, x) in &self.log {
                println!("  {ms:6.2} ms  center {x:.2}");
            }
        }
        lock_centers(&self.centers).extend([lo, hi]);
        self.log.clear();
    }
}

impl eframe::App for Demo {
    fn clear_color(&self, v: &egui::Visuals) -> [f32; 4] {
        self.pill.clear_color(v)
    }

    fn logic(&mut self, ctx: &egui::Context, f: &mut eframe::Frame) {
        self.pill.logic(ctx, f);
    }

    /// Keys for the approval questions, after the 400 ms in which Allow takes no press.
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        use egui::Key;
        if STEPS[self.at].0 == "end" {
            if self.keys == 0 && self.since.elapsed().as_millis() >= 500 {
                self.keys = 1;
                // the gear of the resting pill
                let pos = egui::pos2(424.0, 34.0);
                input.events.push(egui::Event::PointerMoved(pos));
                for pressed in [true, false] {
                    input.events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    });
                }
            }
            return;
        }
        let keys: &[Key] = match STEPS[self.at].0 {
            "approval, Enter" => &[Key::Enter],
            "approval, Tab and Enter" => &[Key::Tab, Key::Enter],
            _ => return,
        };
        // the window of the demo never takes the focus, and a ring shows only with it
        input.focused = true;
        let due = 500 + 100 * self.keys as u128;
        if let Some(key) = keys.get(self.keys)
            && self.since.elapsed().as_millis() >= due
        {
            self.keys += 1;
            for pressed in [true, false] {
                input.events.push(egui::Event::Key {
                    key: *key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Default::default(),
                });
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, f: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let (name, ..) = STEPS[self.at];
        let event = *self.event.lock().unwrap();
        // on a loaded computer a morph takes longer, and it must end first
        let settled = self.pill.morph.rests() || name.ends_with("first part");
        let changed = event.filter(|_| settled);
        if changed.is_some() {
            *self.event.lock().unwrap() = None;
            self.report(STEPS[self.at].0);
            if STEPS[self.at].0 == "input to rest" {
                check_clicks(ctx.pixels_per_point());
            }
            self.at += 1;
            let Some(step) = STEPS.get(self.at) else {
                assert!(self.pill.settings.is_some(), "the gear opens Settings");
                self.at = 0;
                ctx.send_viewport_cmd(ViewportCommand::Close);
                return;
            };
            (step.2)(&mut self.pill, &ctx);
            self.since = Instant::now();
            self.keys = 0;
            send_later(&self.event, &ctx, step.1);
        }
        if self.reduced {
            self.pill.reduce = true;
            self.pill.last_sys = f64::INFINITY;
        }
        self.pill.ui(ui, f);
        if let Some(at) = changed {
            self.late = at.elapsed().as_secs_f32() * 1000.0;
        }

        let mut rect = None;
        ui.painter().for_each_shape(|s| {
            if let Shape::Rect(r) = &s.shape
                && r.brush.is_some()
                && rect.is_none()
            {
                rect = Some(r.rect);
            }
        });
        let ms = self.last.elapsed().as_secs_f32() * 1000.0;
        self.last = Instant::now();
        if let (Some(r), Some(h)) = (rect, pill_window())
            && let Some(w) = glint_win::shell::window_rect(h)
        {
            let x = w.left as f32 + r.center().x * ctx.pixels_per_point();
            self.log.push((ms, x));
        }

        let t = self.since.elapsed().as_millis();
        if let Some(dir) = &self.shots
            && t < 490
        {
            let path = dir.join(format!("{:02}-{t:04}.png", self.at));
            let save = ScreenshotCallback::new(move |img| {
                let bytes: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
                let (w, h) = (img.width() as u32, img.height() as u32);
                let _ = image::save_buffer(path, &bytes, w, h, image::ExtendedColorType::Rgba8);
            });
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(save));
        }
    }
}

/// The window takes clicks on the resting pill and nowhere in its empty part.
fn check_clicks(ppp: f32) {
    let Some(h) = pill_window() else { return };
    let Some(r) = glint_win::shell::window_rect(h) else {
        return;
    };
    glint_win::window::set_click_through(h, false);
    let own = |x: f32, y: f32| {
        let (x, y) = ((x * ppp) as i32, (y * ppp) as i32);
        glint_win::window::is_own((r.left + r.right) / 2 + x, r.top + y)
    };
    assert!(own(0.0, 30.0), "the pill takes clicks");
    for (x, y) in [(-200.0, 30.0), (200.0, 30.0), (0.0, 120.0), (250.0, 300.0)] {
        assert!(!own(x, y), "the empty part at {x},{y} takes clicks");
    }
}

#[test]
#[ignore = "opens a window on the desktop"]
fn pill_demo() {
    use egui_winit::winit::platform::windows::EventLoopBuilderExtWindows;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_active(false)
            .with_inner_size(win_size(Vec2::new(MIN_W, BASE_H)))
            .with_position([0.0, -1.0]),
        // tests do not run on the main thread
        event_loop_builder: Some(Box::new(|b| {
            b.with_any_thread(true);
        })),
        ..Default::default()
    };
    let centers = Arc::new(Mutex::new(Vec::new()));
    let out = centers.clone();
    eframe::run_native(
        "Glint",
        options,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            pick_theme(&cc.egui_ctx);
            if let Some(z) = std::env::var("GLINT_DEMO_ZOOM")
                .ok()
                .and_then(|z| z.parse().ok())
            {
                cc.egui_ctx.set_zoom_factor(z);
            }
            let event = Default::default();
            send_later(&event, &cc.egui_ctx, STEPS[0].1);
            Ok(Box::new(Demo {
                event,
                late: 0.0,
                pill: pill(&cc.egui_ctx),
                at: 0,
                since: Instant::now(),
                last: Instant::now(),
                log: Vec::new(),
                centers: out,
                shots: std::env::var_os("GLINT_DEMO_SHOTS").map(Into::into),
                reduced: std::env::var_os("GLINT_DEMO_REDUCED").is_some(),
                keys: 0,
            }))
        }),
    )
    .unwrap();
    let answers: Vec<_> = ANSWERS
        .lock()
        .unwrap()
        .iter_mut()
        .map(|a| a.try_recv())
        .collect();
    assert_eq!(
        answers,
        [Ok(false), Ok(true)],
        "Enter denies, Tab then Enter allows"
    );
    let c = lock_centers(&centers);
    // the first step moves the window to its place
    let (lo, hi) = c[2..]
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
    println!("center moved {:.2} px in all morphs", hi - lo);
    assert!(hi - lo <= 1.0);
}
