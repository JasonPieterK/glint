//! Full-screen click-through overlay: Glint pointer, ring, number badges, circle and highlight.
use crate::apis::OverlayApi;
use crate::icons::{self, Icon};
use crate::record::{self, Recording};
use crate::theme::Palette;
use eframe::egui::{self, Color32, FontId, Pos2, Rect as ERect, Shape, Stroke, Vec2};
use glint_core::config::ActionSpeed;
use glint_core::desktop::{Badge, Rect};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TITLE: &str = "Glint Overlay";
const CIRCLE_DRAW_MS: f32 = 300.0;
const CIRCLE_HOLD_MS: f32 = 4000.0;
const FADE_MS: f32 = 500.0;
/// The pointer stays this long at the action speed Balanced.
const CURSOR_IDLE_MS: u32 = 6000;
const RING_HOLD_MS: f32 = 5000.0;
const RING_PULSE_MS: f32 = 2800.0;
const LIGHT_HOLD_MS: f32 = 150.0;
const TAP_MS: f32 = 450.0;
const DIP_MS: f32 = 80.0;
/// While the overlay moves, the pill still gets a pass this often.
const APP_TURN: Duration = Duration::from_millis(50);

// ---- pure animation math ----

pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t)
}

/// Seconds for a glide of `dist` pixels. `speed` runs 0.5 to 3.
/// The agent clicks 120 ms after it asks for the pointer, so a glide to a click stays below that.
pub fn glide_secs(dist: f32, speed: f32, click: bool) -> f32 {
    let (near, far) = if click { (0.07, 0.11) } else { (0.16, 0.28) };
    let secs = near + (far - near) * (dist / 1000.0).min(1.0);
    (secs / speed.clamp(0.5, 3.0)).clamp(0.06, far)
}

/// Milliseconds until the next frame that looks different: 0 while it moves or fades,
/// else the rest of the still part from `moving` to `still`.
fn wait_ms(e: f32, moving: f32, still: f32) -> f32 {
    if e < moving {
        0.0
    } else {
        (still - e).max(0.0)
    }
}

/// Pointer size after a click: down to 0.9 and back.
fn dip(e: f32) -> f32 {
    1.0 - 0.1 * (std::f32::consts::PI * (e / DIP_MS).clamp(0.0, 1.0)).sin()
}

/// Opacity 1 while `held`, then 0 over `FADE_MS`.
pub fn fade_alpha(elapsed_ms: f32, hold_ms: f32) -> f32 {
    (1.0 - (elapsed_ms - hold_ms) / FADE_MS).clamp(0.0, 1.0)
}

/// Points of an ellipse drawn clockwise from the top, `frac` of the way around.
pub fn ellipse_points(c: Pos2, rx: f32, ry: f32, frac: f32) -> Vec<Pos2> {
    let n = ((frac.clamp(0.0, 1.0) * 72.0).ceil() as usize).max(2);
    (0..=n)
        .map(|i| {
            let a = std::f32::consts::TAU * frac.clamp(0.0, 1.0) * i as f32 / n as f32
                - std::f32::consts::FRAC_PI_2;
            Pos2::new(c.x + rx * a.cos(), c.y + ry * a.sin())
        })
        .collect()
}

/// Top-left of a box of `size` placed at `want`, kept inside `bounds`.
pub fn clamp_box(want: Pos2, size: Vec2, bounds: ERect) -> Pos2 {
    Pos2::new(
        want.x
            .clamp(bounds.min.x, (bounds.max.x - size.x).max(bounds.min.x)),
        want.y
            .clamp(bounds.min.y, (bounds.max.y - size.y).max(bounds.min.y)),
    )
}

// ---- public handle ----

enum Msg {
    Badges(Vec<Badge>),
    HideBadges,
    Point(i32, i32, String),
    Circle(Rect),
    Cursor(i32, i32),
    Highlight(Rect),
    Tap(i32, i32),
    Clear,
}

pub struct Overlay {
    /// Each message carries the time of the request: the glide is due from there.
    tx: Sender<(Instant, Msg)>,
    /// Pointer speed bits, 0.5 to 3.
    speed: Arc<AtomicU32>,
    /// Milliseconds that a resting pointer stays.
    idle: Arc<AtomicU32>,
    /// Set by the app, used to wake it when a message arrives.
    ctx: egui::Context,
    state: Arc<Mutex<OverlayApp>>,
    rec: Mutex<Option<Recording>>,
}

impl Overlay {
    pub fn new(ctx: &egui::Context) -> Self {
        let (tx, rx) = channel();
        let speed = Arc::new(AtomicU32::new(1f32.to_bits()));
        let app = OverlayApp::new(rx, speed.clone(), virtual_screen());
        let idle = app.idle.clone();
        let state = Arc::new(Mutex::new(app));
        Self {
            tx,
            speed,
            idle,
            ctx: ctx.clone(),
            state,
            rec: Mutex::new(None),
        }
    }

    pub fn set_speed(&self, pointer: f32, actions: ActionSpeed) {
        let speed = (pointer * actions.glide()).clamp(0.5, 3.0);
        self.speed.store(speed.to_bits(), Ordering::Relaxed);
        let idle = match actions {
            ActionSpeed::Deliberate => CURSOR_IDLE_MS * 2,
            _ => CURSOR_IDLE_MS,
        };
        self.idle.store(idle, Ordering::Relaxed);
    }

    /// Call once per app pass: the overlay window exists only while there is something to draw.
    pub fn frame(&self, ctx: &egui::Context) {
        let id = egui::ViewportId::from_hash_of("glint-overlay");
        let (busy, a) = {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            // monitors can change while the app runs: measure again before a new drawing
            if !s.busy() {
                s.area = virtual_screen();
            }
            let now = Instant::now();
            s.app_at = now;
            if s.pump(now) || s.next_paint(now) == Some(Duration::ZERO) {
                ctx.request_repaint_of(id);
            }
            if !s.busy() {
                s.frames = 0;
            }
            (s.busy(), s.area)
        };
        if !busy {
            return;
        }
        let ppp = ctx.pixels_per_point();
        let viewport = egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_active(false)
            .with_mouse_passthrough(true)
            .with_position([a.left as f32 / ppp, a.top as f32 / ppp])
            .with_inner_size([a.width() as f32 / ppp, a.height() as f32 / ppp]);
        let state = self.state.clone();
        ctx.show_viewport_deferred(id, viewport, move |ui, _| {
            state.lock().unwrap_or_else(|e| e.into_inner()).draw(ui);
        });
    }

    /// Tell the overlay that the pill is in a morph, so the two windows take turns.
    pub fn app_moves(&self, on: bool) {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .app_moves = on;
    }

    fn send(&self, m: Msg) {
        if self.tx.send((Instant::now(), m)).is_ok() {
            self.ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }

    /// Finish a running recording.
    pub fn stop_recording(&self) {
        let _ = self.record_screen(false);
    }
}

impl OverlayApi for Overlay {
    fn show_badges(&self, b: Vec<Badge>) {
        self.send(Msg::Badges(b));
    }
    fn hide_badges(&self) {
        self.send(Msg::HideBadges);
    }
    fn point_at(&self, x: i32, y: i32, label: &str) {
        self.send(Msg::Point(x, y, label.to_string()));
    }
    fn circle(&self, r: Rect) {
        self.send(Msg::Circle(r));
    }
    fn highlight(&self, r: Rect) {
        self.send(Msg::Highlight(r));
    }
    fn cursor_to(&self, x: i32, y: i32) {
        self.send(Msg::Cursor(x, y));
    }
    fn tap(&self, x: i32, y: i32) {
        self.send(Msg::Tap(x, y));
    }
    fn clear(&self) {
        self.send(Msg::Clear);
    }
    fn record_screen(&self, start: bool) -> Result<(), String> {
        let mut slot = self.rec.lock().unwrap_or_else(|e| e.into_inner());
        if start {
            if slot.is_some() {
                return Ok(());
            }
            let r = *glint_win::capture::monitors()
                .first()
                .ok_or("No monitor.")?;
            *slot = Some(record::start(Rect {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            })?);
        } else if let Some(r) = slot.take() {
            r.stop();
        }
        Ok(())
    }
}

/// Union of all monitors in physical pixels.
fn virtual_screen() -> Rect {
    glint_win::capture::monitors()
        .into_iter()
        .map(|r| Rect {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        })
        .reduce(|a, r| Rect {
            left: a.left.min(r.left),
            top: a.top.min(r.top),
            right: a.right.max(r.right),
            bottom: a.bottom.max(r.bottom),
        })
        .unwrap_or(Rect {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        })
}

// ---- window ----

/// A path that starts with the velocity the pointer already has and ends at rest.
struct Glide {
    from: Pos2,
    /// Pixels per second at the start.
    vel: Vec2,
    to: Pos2,
    start: Instant,
    secs: f32,
}

impl Glide {
    fn end(&self) -> Instant {
        self.start + Duration::from_secs_f32(self.secs)
    }

    /// Position and velocity, from a cubic Hermite curve.
    fn at(&self, now: Instant) -> (Pos2, Vec2) {
        let u = (now.duration_since(self.start).as_secs_f32() / self.secs).min(1.0);
        let way = self.to - self.from;
        let pos = self.from
            + way * (u * u * (3.0 - 2.0 * u))
            + self.vel * (self.secs * u * (1.0 - u) * (1.0 - u));
        let vel =
            way * (6.0 * u * (1.0 - u) / self.secs) + self.vel * ((1.0 - u) * (1.0 - 3.0 * u));
        (pos, vel)
    }
}

struct Timed<T> {
    at: Instant,
    v: T,
}

struct OverlayApp {
    rx: Receiver<(Instant, Msg)>,
    speed: Arc<AtomicU32>,
    idle: Arc<AtomicU32>,
    area: Rect,
    /// Frames drawn since the window appeared.
    frames: u32,
    /// Physical pixels per point of the window.
    ppp: f32,
    /// False with reduced motion.
    moves: bool,
    /// The pill is in a morph.
    app_moves: bool,
    /// Last pass of the app.
    app_at: Instant,
    cursor: Option<Glide>,
    cursor_touched: Instant,
    ring: Option<Timed<(Pos2, String)>>,
    badges: Vec<Badge>,
    circles: Vec<Timed<Rect>>,
    lights: Vec<Timed<Rect>>,
    taps: Vec<Timed<Pos2>>,
    pal: Palette,
}

impl OverlayApp {
    fn new(rx: Receiver<(Instant, Msg)>, speed: Arc<AtomicU32>, area: Rect) -> Self {
        Self {
            rx,
            speed,
            idle: Arc::new(AtomicU32::new(CURSOR_IDLE_MS)),
            area,
            frames: 0,
            ppp: 1.0,
            moves: true,
            app_moves: false,
            app_at: Instant::now(),
            cursor: None,
            cursor_touched: Instant::now(),
            ring: None,
            badges: Vec::new(),
            circles: Vec::new(),
            lights: Vec::new(),
            taps: Vec::new(),
            pal: Palette::DARK,
        }
    }

    fn idle_ms(&self) -> f32 {
        self.idle.load(Ordering::Relaxed) as f32
    }

    fn local(&self, x: i32, y: i32) -> Pos2 {
        Pos2::new((x - self.area.left) as f32, (y - self.area.top) as f32)
    }

    fn local_rect(&self, r: Rect) -> ERect {
        ERect::from_min_max(
            self.local(r.left, r.top) / self.ppp,
            self.local(r.right, r.bottom) / self.ppp,
        )
    }

    /// Size of a drawing at this local pixel, in points: each monitor has its own scale.
    fn scale(&self, p: Pos2) -> f32 {
        let (x, y) = (p.x as i32 + self.area.left, p.y as i32 + self.area.top);
        glint_win::shell::scale_at(x, y).unwrap_or(self.ppp) / self.ppp
    }

    fn rect_scale(&self, r: Rect) -> f32 {
        self.scale(self.local((r.left + r.right) / 2, (r.top + r.bottom) / 2))
    }

    /// Send the pointer to `to`. Gives the time of arrival.
    fn glide_to(&mut self, to: Pos2, now: Instant, click: bool) -> Instant {
        let speed = f32::from_bits(self.speed.load(Ordering::Relaxed)).clamp(0.5, 3.0);
        // a new pointer starts a little off the target, so it is seen to arrive
        let (from, vel) = self
            .cursor
            .as_ref()
            .map_or((to + Vec2::splat(48.0), Vec2::ZERO), |g| g.at(now));
        let secs = if self.moves {
            glide_secs((to - from).length(), speed, click)
        } else {
            0.001
        };
        let g = Glide {
            from,
            vel,
            to,
            start: now,
            secs,
        };
        let end = g.end();
        self.cursor = Some(g);
        self.cursor_touched = now;
        end
    }

    /// Take new messages and drop what has faded. True when the drawing changed.
    fn pump(&mut self, now: Instant) -> bool {
        self.moves = crate::sys::animations_on();
        let mut changed = false;
        while let Ok((at, m)) = self.rx.try_recv() {
            changed = true;
            self.take(m, at);
        }
        let count = |s: &Self| {
            s.circles.len()
                + s.lights.len()
                + s.taps.len()
                + usize::from(s.ring.is_some())
                + usize::from(s.cursor.is_some())
        };
        let before = count(self);
        let ms = |t: Instant| now.duration_since(t).as_secs_f32() * 1000.0;
        self.circles.retain(|c| ms(c.at) < CIRCLE_HOLD_MS + FADE_MS);
        self.lights.retain(|c| ms(c.at) < LIGHT_HOLD_MS + FADE_MS);
        self.taps.retain(|c| ms(c.at) < TAP_MS);
        self.ring.take_if(|r| ms(r.at) >= RING_HOLD_MS + FADE_MS);
        if ms(self.cursor_touched) >= self.idle_ms() + FADE_MS {
            self.cursor = None;
        }
        changed || count(self) != before
    }

    fn take(&mut self, m: Msg, now: Instant) {
        match m {
            Msg::Badges(b) => self.badges = b,
            Msg::HideBadges => self.badges.clear(),
            Msg::Point(x, y, label) => {
                let p = self.local(x, y);
                let at = self.glide_to(p, now, false);
                self.ring = Some(Timed { at, v: (p, label) });
            }
            Msg::Circle(r) => self.circles.push(Timed { at: now, v: r }),
            Msg::Cursor(x, y) => {
                self.glide_to(self.local(x, y), now, true);
            }
            Msg::Highlight(r) => self.lights.push(Timed { at: now, v: r }),
            Msg::Tap(x, y) => {
                let v = self.local(x, y);
                // the ring closes on the pointer, so it waits for a pointer on its way here
                let at = match &self.cursor {
                    Some(g) if g.to == v => g.end().max(now),
                    _ => now,
                };
                self.taps.push(Timed { at, v });
            }
            Msg::Clear => {
                self.cursor = None;
                self.ring = None;
                self.badges.clear();
                self.circles.clear();
                self.lights.clear();
                self.taps.clear();
            }
        }
    }

    /// Time until the picture changes. None when only a message can change it.
    fn next_paint(&self, now: Instant) -> Option<Duration> {
        let ms = |t: Instant| now.duration_since(t).as_secs_f32() * 1000.0;
        let moving = |t: f32| if self.moves { t } else { 0.0 };
        let mut wait = f32::INFINITY;
        if let Some(g) = &self.cursor {
            wait = if now < g.end() {
                0.0
            } else {
                wait_ms(ms(self.cursor_touched), 0.0, self.idle_ms())
            };
        }
        // a ring that waits for the pointer needs no check: the glide repaints until then
        if let Some(r) = &self.ring {
            wait = wait.min(wait_ms(ms(r.at), moving(RING_PULSE_MS), RING_HOLD_MS));
        }
        for c in &self.circles {
            wait = wait.min(wait_ms(ms(c.at), moving(CIRCLE_DRAW_MS), CIRCLE_HOLD_MS));
        }
        for l in &self.lights {
            wait = wait.min(wait_ms(ms(l.at), 0.0, LIGHT_HOLD_MS));
        }
        if !self.taps.is_empty() {
            wait = 0.0;
        }
        wait.is_finite()
            .then(|| Duration::from_secs_f32(wait / 1000.0))
    }

    fn busy(&self) -> bool {
        self.cursor.is_some()
            || self.ring.is_some()
            || !self.badges.is_empty()
            || !self.circles.is_empty()
            || !self.lights.is_empty()
            || !self.taps.is_empty()
    }

    /// First frames: keep the window click-through, hidden from capture and over every screen.
    fn setup_window(&self) {
        let Some(h) = glint_win::shell::find_window(TITLE) else {
            return;
        };
        glint_win::window::make_click_through(h);
        let _ = glint_win::window::exclude_from_capture(h);
        glint_win::shell::remove_dwm_frame(h);
        place(h, self.area);
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let now = Instant::now();
        self.ppp = ctx.pixels_per_point();
        if self.frames < 4 {
            self.setup_window();
            self.frames += 1;
        }
        self.pump(now);
        let painter = ui.painter().clone();
        self.paint(&painter, now);
        if !self.busy() {
            // the app drops this window on its next pass
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        } else if self.frames < 4 {
            ctx.request_repaint();
        } else if let Some(wait) = self.next_paint(now) {
            // Windows paints the top window first: an overlay that asks for each frame leaves
            // none for the pill, its hotkeys and Stop. The app pass asks for the next one here.
            let turn = self.app_moves || now.duration_since(self.app_at) >= APP_TURN;
            if wait.is_zero() && turn {
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            } else {
                ctx.request_repaint_after(wait);
            }
        }
    }
}

fn place(h: isize, a: Rect) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{HWND_TOPMOST, SWP_NOACTIVATE, SetWindowPos};
    // SAFETY: plain call on a window of this process; failure only leaves the old size.
    unsafe {
        let _ = SetWindowPos(
            HWND(h as *mut _),
            Some(HWND_TOPMOST),
            a.left,
            a.top,
            a.width(),
            a.height(),
            SWP_NOACTIVATE,
        );
    }
}

// ---- drawing ----

impl OverlayApp {
    fn paint(&self, p: &egui::Painter, now: Instant) {
        let ms = |t: Instant| now.duration_since(t).as_secs_f32() * 1000.0;
        let bounds = ERect::from_min_size(
            Pos2::ZERO,
            Vec2::new(self.area.width() as f32, self.area.height() as f32) / self.ppp,
        );
        let accent = self.pal.accent;
        let dark = self.pal.on_accent;

        for h in &self.lights {
            let a = fade_alpha(ms(h.at), LIGHT_HOLD_MS);
            let dpi = self.rect_scale(h.v);
            let r = self.local_rect(h.v).expand(4.0 * dpi);
            p.rect_filled(r, 6.0 * dpi, with_alpha(accent, 0.28 * a));
            p.rect_stroke(
                r,
                6.0 * dpi,
                Stroke::new(2.0 * dpi, with_alpha(accent, a)),
                egui::StrokeKind::Outside,
            );
        }

        let mut size = 1.0;
        for t in self.taps.iter().filter(|t| t.at <= now) {
            let e = ms(t.at);
            let a = (1.0 - (e - 250.0) / 200.0).clamp(0.0, 1.0);
            // closes in on the target, or stays still with reduced motion
            let grow = if self.moves {
                size = dip(e);
                10.0 * (1.0 - ease_out(e / 200.0))
            } else {
                0.0
            };
            let dpi = self.scale(t.v);
            let (c, r) = (t.v / self.ppp, (16.0 + grow) * dpi);
            p.circle_stroke(c, r, Stroke::new(5.0 * dpi, with_alpha(dark, 0.5 * a)));
            p.circle_stroke(c, r, Stroke::new(3.0 * dpi, with_alpha(accent, a)));
        }

        for c in &self.circles {
            let e = ms(c.at);
            let a = fade_alpha(e, CIRCLE_HOLD_MS);
            let r = self.local_rect(c.v);
            let dpi = self.rect_scale(c.v);
            let (rx, ry) = (
                r.width() * 0.5 * 1.15 + 6.0 * dpi,
                r.height() * 0.5 * 1.15 + 6.0 * dpi,
            );
            let drawn = if self.moves {
                ease_out(e / CIRCLE_DRAW_MS)
            } else {
                1.0
            };
            let pts = ellipse_points(r.center(), rx, ry, drawn);
            p.add(Shape::line(
                pts.clone(),
                Stroke::new(5.0 * dpi, with_alpha(dark, 0.55 * a)),
            ));
            p.add(Shape::line(
                pts,
                Stroke::new(3.0 * dpi, with_alpha(accent, a)),
            ));
        }

        for b in &self.badges {
            self.badge(p, b, self.rect_scale(b.rect), bounds);
        }

        if let Some(t) = self.ring.as_ref().filter(|t| t.at <= now) {
            let a = fade_alpha(ms(t.at), RING_HOLD_MS);
            let (c, label) = &t.v;
            let dpi = self.scale(*c);
            let c = &(*c / self.ppp);
            let pulse = (ms(t.at) / 700.0).fract();
            let r = 24.0 * dpi;
            p.circle_stroke(
                *c,
                r + 2.0 * dpi,
                Stroke::new(5.0 * dpi, with_alpha(dark, 0.5 * a)),
            );
            p.circle_stroke(*c, r, Stroke::new(3.0 * dpi, with_alpha(accent, a)));
            if self.moves && ms(t.at) < RING_PULSE_MS {
                p.circle_stroke(
                    *c,
                    r + 22.0 * dpi * pulse,
                    Stroke::new(2.0 * dpi, with_alpha(accent, a * (1.0 - pulse) * 0.7)),
                );
            }
            if !label.is_empty() {
                self.label(
                    p,
                    *c + Vec2::new(r + 8.0 * dpi, r * 0.6),
                    label,
                    a,
                    dpi,
                    bounds,
                );
            }
        }

        if let Some(g) = &self.cursor {
            let (pos, _) = g.at(now);
            let a = fade_alpha(ms(self.cursor_touched), self.idle_ms());
            draw_cursor(p, pos / self.ppp, self.scale(pos) * size, a);
        }
    }

    fn badge(&self, p: &egui::Painter, b: &Badge, dpi: f32, bounds: ERect) {
        let r = self.local_rect(b.rect);
        if !r.intersects(bounds) {
            return;
        }
        let font = FontId::proportional(13.0 * dpi);
        let galley = p.layout_no_wrap(b.number.to_string(), font, self.pal.on_accent);
        let size = Vec2::new((galley.size().x + 12.0 * dpi).max(22.0 * dpi), 20.0 * dpi);
        let at = clamp_box(r.min + Vec2::new(-4.0 * dpi, -4.0 * dpi), size, bounds);
        let box_r = ERect::from_min_size(at, size);
        p.rect_filled(
            box_r.translate(Vec2::new(0.0, 1.5 * dpi)),
            6.0 * dpi,
            Color32::from_black_alpha(70),
        );
        p.rect_filled(box_r, 6.0 * dpi, self.pal.accent);
        p.galley(
            box_r.center() - galley.size() * 0.5,
            galley,
            self.pal.on_accent,
        );
    }

    fn label(
        &self,
        p: &egui::Painter,
        want: Pos2,
        text: &str,
        alpha: f32,
        dpi: f32,
        bounds: ERect,
    ) {
        let galley = p.layout_no_wrap(
            text.to_string(),
            FontId::proportional(14.0 * dpi),
            with_alpha(self.pal.text, alpha),
        );
        let size = galley.size() + Vec2::new(20.0, 12.0) * dpi;
        let r = ERect::from_min_size(clamp_box(want, size, bounds), size);
        p.rect_filled(
            r.translate(Vec2::new(0.0, 2.0 * dpi)),
            10.0 * dpi,
            Color32::from_black_alpha((60.0 * alpha) as u8),
        );
        p.rect_filled(r, 10.0 * dpi, with_alpha(self.pal.bg, 0.95 * alpha));
        p.rect_stroke(
            r,
            10.0 * dpi,
            Stroke::new(1.0 * dpi, with_alpha(self.pal.accent, alpha)),
            egui::StrokeKind::Inside,
        );
        p.galley(
            r.min + Vec2::new(10.0, 6.0) * dpi,
            galley,
            with_alpha(self.pal.text, alpha),
        );
    }
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// The logo as the Glint pointer, with a soft neutral shadow. `tip` is the hot spot.
fn draw_cursor(p: &egui::Painter, tip: Pos2, scale: f32, alpha: f32) {
    let size = 36.0 * scale;
    // the arrow tip inside assets/logo.svg
    let at = ERect::from_min_size(tip - Vec2::splat(0.44) * size, Vec2::splat(size));
    let uv = ERect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    let tex = icons::texture(p.ctx(), Icon::Logo).id();
    p.image(
        tex,
        at.translate(Vec2::new(1.0, 2.0) * scale),
        uv,
        Color32::from_black_alpha((70.0 * alpha) as u8),
    );
    p.image(tex, at, uv, with_alpha(Color32::WHITE, alpha));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_runs_zero_to_one_and_slows_down() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        assert_eq!(ease_out(2.0), 1.0);
        assert!(ease_out(0.5) > 0.5);
        assert!(ease_out(0.9) - ease_out(0.8) < ease_out(0.2) - ease_out(0.1));
    }

    #[test]
    fn glide_time_follows_distance_and_speed() {
        for click in [false, true] {
            assert!(glide_secs(100.0, 1.0, click) < glide_secs(900.0, 1.0, click));
            assert!(glide_secs(1000.0, 3.0, click) < glide_secs(1000.0, 1.0, click));
            assert!(glide_secs(0.0, 3.0, click) >= 0.06);
            assert_eq!(
                glide_secs(1000.0, 99.0, click),
                glide_secs(1000.0, 3.0, click)
            );
        }
        assert!(glide_secs(9000.0, 0.5, true) <= 0.11);
        assert!(glide_secs(9000.0, 0.5, false) <= 0.28);
    }

    fn app() -> OverlayApp {
        let area = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let speed = Arc::new(AtomicU32::new(1.0f32.to_bits()));
        OverlayApp::new(channel().1, speed, area)
    }

    #[test]
    fn new_target_keeps_the_pointer_velocity() {
        let (mut o, t0) = (app(), Instant::now());
        o.take(Msg::Point(100, 100, String::new()), t0);
        let t1 = t0 + Duration::from_secs(1);
        o.take(Msg::Point(900, 100, String::new()), t1);
        let t2 = t1 + Duration::from_millis(100);
        let before = o.cursor.as_ref().unwrap().at(t2);
        assert!(before.1.x > 1000.0);
        o.take(Msg::Cursor(500, 700), t2);
        let g = o.cursor.as_ref().unwrap();
        let after = g.at(t2);
        assert!((after.0 - before.0).length() < 0.01);
        assert!((after.1 - before.1).length() < 1.0);
        let (pos, vel) = g.at(g.end());
        assert!((pos - Pos2::new(500.0, 700.0)).length() < 0.01 && vel.length() < 1.0);
        assert!(g.end() - t2 <= Duration::from_millis(110));
    }

    #[test]
    fn rings_wait_for_the_pointer_and_still_frames_do_not_repaint() {
        let (mut o, t0) = (app(), Instant::now());
        let ms = Duration::from_millis;
        o.take(Msg::Cursor(500, 500), t0);
        o.take(Msg::Tap(500, 500), t0);
        let end = o.cursor.as_ref().unwrap().end();
        assert_eq!(o.taps[0].at, end);
        assert_eq!(o.next_paint(t0), Some(Duration::ZERO));
        o.taps.clear();
        assert!(o.next_paint(end + ms(1)).unwrap() > ms(5000));
        o.take(Msg::Point(900, 500, String::new()), t0 + ms(1000));
        let at = o.ring.as_ref().unwrap().at;
        assert_eq!(at, o.cursor.as_ref().unwrap().end());
        assert_eq!(o.next_paint(at + ms(100)), Some(Duration::ZERO));
        assert!(o.next_paint(at + ms(3000)).unwrap() > ms(1500));
        o.take(Msg::Clear, t0);
        o.take(Msg::Badges(vec![]), t0);
        assert_eq!(o.next_paint(t0), None);
        assert_eq!((dip(0.0), dip(DIP_MS)), (1.0, dip(500.0)));
        assert!((dip(40.0) - 0.9).abs() < 1e-3);
    }

    #[test]
    fn fade_holds_then_drops() {
        assert_eq!(fade_alpha(100.0, 4000.0), 1.0);
        assert_eq!(fade_alpha(4000.0 + FADE_MS, 4000.0), 0.0);
        assert!((fade_alpha(4250.0, 4000.0) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn circle_draws_on_from_the_top() {
        let c = Pos2::new(100.0, 100.0);
        let part = ellipse_points(c, 50.0, 30.0, 0.25);
        assert!((part[0].x - 100.0).abs() < 1e-3 && (part[0].y - 70.0).abs() < 1e-3);
        let end = part[part.len() - 1];
        assert!((end.x - 150.0).abs() < 1e-3 && (end.y - 100.0).abs() < 1e-3);
        assert!(ellipse_points(c, 5.0, 5.0, 0.0).len() >= 3);
    }

    #[test]
    fn boxes_stay_on_screen() {
        let b = ERect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 500.0));
        let p = clamp_box(Pos2::new(990.0, 495.0), Vec2::new(100.0, 40.0), b);
        assert_eq!((p.x, p.y), (900.0, 460.0));
        assert_eq!(
            clamp_box(Pos2::new(-5.0, -5.0), Vec2::new(10.0, 10.0), b),
            Pos2::ZERO
        );
    }
}
