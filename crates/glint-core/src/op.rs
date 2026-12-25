//! The computer-use base: find, act, verify, wait. An app task is a short list of [`Step`]s.
//!
//! - **find**: [`find`] ranks the controls of the front window by name, value, role, color,
//!   side and order ("blue button on the left", "second result"). OCR is the fallback when no
//!   control matches. [`Agent::find_scrolling`] also searches what is off screen.
//! - **act and verify**: a click or typed text is checked against a change on screen (window,
//!   controls, state, value, pixels). A second try happens only when a readable state (toggle,
//!   selection, field value) shows the first did nothing. Else it stops: "could not confirm".
//!   A control whose name may pay, send or delete is never clicked twice.
//! - **wait**: [`wait`] for a control or window to appear or go, or a download to finish.
//! - **run**: [`Agent::run_steps`] runs a step list with no model. A step that cannot be found
//!   goes to the model when one is given.
//!
//! Every action goes through `Agent::act`, so approval rules apply. A second try repeats the
//! approved action. Nothing is sent when the front window is not the one the task started in.
use crate::agent::{
    Agent, Clock, MOVED, Outcome, Part, Status, Tokens, follow, left_app, lock_front, settle,
};
use crate::commands::{Command, Message, SCROLL_END, Target, parse_message};
use crate::desktop::{Button, Control, Desktop, Dir, Rect};
use crate::router::{self, Screen};
use crate::safety::{Risk, StopFlag, UiHooks, classify_in};
use crate::small::{self, words};
use glint_ai::Provider;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tokio::time::Instant;

const POLL: Duration = Duration::from_millis(100);
/// How long a click or typed text has to show an effect.
const EFFECT_MS: u64 = 1500;
const MAX_SCROLLS: usize = 25;
const SCROLL_STEP: i32 = 5;
/// Id of a control that only OCR sees. It has no UI Automation element.
pub(crate) const OCR_ID: &str = "ocr";

// ---------------------------------------------------------------- find

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// What the user said about one control.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    /// The words as said, without the verb and filler.
    pub phrase: String,
    /// Words that are not a role, side, color or order: they must be in the name or value.
    pub name: Vec<String>,
    pub roles: &'static [&'static str],
    /// 1 is the first. -1 is the last.
    pub nth: Option<i32>,
    pub side: Option<Side>,
    pub color: Option<&'static str>,
}

const ROLES: &[(&[&str], &[&str])] = &[
    (&["button", "tombol"], &["Button", "SplitButton"]),
    (&["link", "tautan"], &["Link"]),
    (&["result", "hasil"], &["Link", "ListItem", "TreeItem"]),
    (
        &["box", "field", "kotak", "kolom"],
        &["Edit", "ComboBox", "Document"],
    ),
    (&["tab"], &["Tab"]),
    (&["checkbox", "toggle", "switch"], &["CheckBox", "Button"]),
    (&["item", "row", "file"], &["ListItem", "TreeItem"]),
    (&["menu"], &["MenuItem"]),
];
const ORDER: &[(&[&str], i32)] = &[
    (&["first", "1st", "pertama"], 1),
    (&["second", "2nd", "kedua"], 2),
    (&["third", "3rd", "ketiga"], 3),
    (&["fourth", "4th", "keempat"], 4),
    (&["fifth", "5th", "kelima"], 5),
    (&["last", "terakhir"], -1),
];
const SIDES: &[(&[&str], Side)] = &[
    (&["left", "kiri"], Side::Left),
    (&["right", "kanan"], Side::Right),
    (&["top", "atas"], Side::Top),
    (&["bottom", "bawah"], Side::Bottom),
];
const COLORS: &[(&[&str], &str)] = &[
    (&["red", "merah"], "red"),
    (&["orange", "oranye", "jingga"], "orange"),
    (&["yellow", "kuning"], "yellow"),
    (&["green", "hijau"], "green"),
    (&["blue", "biru"], "blue"),
    (&["purple", "ungu"], "purple"),
    (&["black", "hitam"], "black"),
    (&["white", "putih"], "white"),
    (&["gray", "grey", "abu"], "gray"),
];
const VERBS: &[&str] = &["click", "klik", "press", "tekan", "open", "buka", "choose"];
const FILLER: &[&str] = &[
    "the", "a", "an", "on", "one", "at", "in", "of", "to", "please", "that", "yang", "di",
    "sebelah",
];

fn lookup<T: Copy>(table: &[(&[&str], T)], word: &str) -> Option<T> {
    table.iter().find(|(w, _)| w.contains(&word)).map(|e| e.1)
}

impl Query {
    pub fn parse(said: &str) -> Query {
        let mut all = words(said);
        while all
            .first()
            .is_some_and(|w| VERBS.contains(&w.as_str()) || w == "on")
        {
            all.remove(0);
        }
        while all.first().is_some_and(|w| FILLER.contains(&w.as_str())) {
            all.remove(0);
        }
        let mut q = Query {
            phrase: all.join(" "),
            ..Default::default()
        };
        for w in all {
            if let Some(n) = lookup(ORDER, &w) {
                q.nth = Some(n);
            } else if let Some(s) = lookup(SIDES, &w) {
                q.side = Some(s);
            } else if let Some(c) = lookup(COLORS, &w) {
                q.color = Some(c);
            } else if let Some(r) = lookup(ROLES, &w) {
                q.roles = r;
            } else if !FILLER.contains(&w.as_str()) {
                q.name.push(w);
            }
        }
        q
    }
}

/// Name of a color, roughly as a person would say it.
pub fn color_name((r, g, b): (u8, u8, u8)) -> &'static str {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    if max < 60 {
        return "black";
    }
    if max - min < 30 {
        return if max > 190 { "white" } else { "gray" };
    }
    let (r, g, b, d) = (r as i32, g as i32, b as i32, (max - min) as i32);
    let hue = if max as i32 == r {
        (60 * (g - b) / d).rem_euclid(360)
    } else if max as i32 == g {
        60 * (b - r) / d + 120
    } else {
        60 * (r - g) / d + 240
    };
    match hue {
        0..=14 | 340.. => "red",
        15..=44 => "orange",
        45..=69 => "yellow",
        70..=169 => "green",
        170..=259 => "blue",
        _ => "purple",
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Match {
    None,
    One(Control),
    /// Equally good. Ask the user.
    Many(Vec<Control>),
}

fn visible(c: &Control) -> bool {
    c.rect.width() > 0 && c.rect.height() > 0
}

/// Rows top to bottom, then left to right.
fn order(c: &Control) -> (i32, i32) {
    (c.rect.top / 10, c.rect.left)
}

fn pick(mut hits: Vec<Control>, q: &Query) -> Match {
    hits.sort_by_key(order);
    if let Some(side) = q.side {
        let key = |c: &Control| {
            let (x, y) = c.rect.center();
            match side {
                Side::Left => x,
                Side::Right => -x,
                Side::Top => y,
                Side::Bottom => -y,
            }
        };
        if let Some(best) = hits.iter().map(key).min() {
            hits.retain(|c| key(c) - best < 10);
        }
    }
    if let Some(n) = q.nth {
        let i = match n {
            -1 => hits.len().checked_sub(1),
            n => usize::try_from(n - 1).ok(),
        };
        return match i.and_then(|i| hits.into_iter().nth(i)) {
            Some(c) => Match::One(c),
            None => Match::None,
        };
    }
    match hits.len() {
        0 => Match::None,
        1 => Match::One(hits.remove(0)),
        _ => Match::Many(hits),
    }
}

/// The best controls for a query. Disabled and empty ones never match.
pub fn find_in(d: &dyn Desktop, q: &Query, controls: &[Control]) -> Match {
    let usable = |c: &&Control| visible(c) && d.enabled(&c.id);
    // a name said in full beats reading words such as "left" or "blue" as a description
    let exact: Vec<Control> = controls
        .iter()
        .filter(usable)
        .filter(|c| !q.phrase.is_empty() && words(&c.name).join(" ") == q.phrase)
        .cloned()
        .collect();
    if !exact.is_empty() {
        return pick(exact, &Query::default());
    }
    let described = !q.roles.is_empty() || q.color.is_some() || q.side.is_some();
    if q.name.is_empty() && !described {
        return Match::None;
    }
    let said = q.name.join(" ");
    let role_fits = |c: &Control| q.roles.iter().any(|r| c.role.eq_ignore_ascii_case(r));
    let score = |c: &Control| -> usize {
        if q.name.is_empty() {
            return usize::from(q.roles.is_empty() || role_fits(c));
        }
        let mut hit = small::shared(&said, &q.name, &c.name);
        if hit == 0
            && d.value(&c.id)
                .is_some_and(|v| v.to_lowercase().contains(&said))
        {
            hit = 1;
        }
        if hit == 0 {
            return 0;
        }
        let full = words(&c.name).join(" ") == said;
        hit * 100 + usize::from(full) * 50 + usize::from(role_fits(c)) * 10
    };
    let mut scored: Vec<(usize, Control)> = controls
        .iter()
        .filter(usable)
        .map(|c| (score(c), c.clone()))
        .filter(|(s, c)| {
            *s > 0
                && q.color
                    .is_none_or(|want| d.color(c.rect).is_some_and(|rgb| color_name(rgb) == want))
        })
        .collect();
    let best = scored.iter().map(|e| e.0).max().unwrap_or(0);
    scored.retain(|e| e.0 == best);
    pick(scored.into_iter().map(|e| e.1).collect(), q)
}

/// A pseudo control for each place OCR reads `text`.
pub(crate) fn ocr_controls(d: &dyn Desktop, text: &str) -> Vec<Control> {
    if text.is_empty() {
        return Vec::new();
    }
    d.find_text(text)
        .into_iter()
        .map(|rect| Control {
            id: OCR_ID.into(),
            name: text.into(),
            role: "Text".into(),
            rect,
            selected: None,
        })
        .collect()
}

/// Find in the front window: UI Automation first, then OCR.
pub fn find(d: &dyn Desktop, said: &str) -> Match {
    let q = Query::parse(said);
    match find_in(d, &q, &d.controls().unwrap_or_default()) {
        Match::None => pick(ocr_controls(d, &q.name.join(" ")), &q),
        found => found,
    }
}

/// Where a control is, in words.
pub(crate) fn place_of(r: Rect, window: Rect) -> String {
    let (x, y) = r.center();
    let v = if y * 2 < window.top + window.bottom {
        "top"
    } else {
        "bottom"
    };
    let h = if x * 2 < window.left + window.right {
        "left"
    } else {
        "right"
    };
    format!("{v} {h}")
}

/// Ask one short question to choose between equal controls.
pub(crate) async fn choose(
    d: &dyn Desktop,
    hooks: &dyn UiHooks,
    list: &[Control],
) -> Option<Control> {
    // the question would take the text that the user types now
    while hooks.told().is_some_and(|t| t.is_open()) && !hooks.stop().is_set() {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let window = d.foreground().map(|w| w.rect).unwrap_or_default();
    let shown = &list[..list.len().min(4)];
    let options: Vec<String> = shown
        .iter()
        .enumerate()
        .map(|(i, c)| format!("{}) {} ({})", i + 1, c.name, place_of(c.rect, window)))
        .collect();
    let answer = hooks
        .ask(&format!("Which one do you mean: {}?", options.join(", ")))
        .await?;
    if let Ok(n) = answer.trim().parse::<usize>() {
        return shown.get(n.checked_sub(1)?).cloned();
    }
    let q = Query::parse(&answer);
    if q.side.is_some() || q.nth.is_some() {
        let by = Query {
            side: q.side,
            nth: q.nth,
            ..Default::default()
        };
        return match pick(shown.to_vec(), &by) {
            Match::One(c) => Some(c),
            _ => None,
        };
    }
    match find_in(d, &q, shown) {
        Match::One(c) => Some(c),
        _ => None,
    }
}

// ---------------------------------------------------------------- verify

/// What the screen looked like around one control.
pub(crate) struct Look {
    look: router::Look,
    rect: Option<Rect>,
    pixels: Option<u64>,
    pub(crate) value: Option<String>,
}

pub(crate) fn look(d: &dyn Desktop, at: Option<&Control>) -> Look {
    look_from(d, at, router::Look::new(d))
}

/// `look`, where the window was just read.
fn look_from(d: &dyn Desktop, at: Option<&Control>, look: router::Look) -> Look {
    let value = at.and_then(|c| {
        let now = look
            .screen
            .1
            .iter()
            .find(|o| o.name == c.name && o.role == c.role && o.rect == c.rect)?;
        d.value(&now.id)
    });
    let rect = at.map(|c| c.rect);
    Look {
        pixels: rect.and_then(|r| d.pixels(r)),
        rect,
        value,
        look,
    }
}

fn some_names<'a>(of: &'a [Control], not_in: &'a [Control]) -> Vec<&'a str> {
    of.iter()
        .filter(|c| !c.name.trim().is_empty() && !not_in.iter().any(|o| o.name == c.name))
        .map(|c| c.name.as_str())
        .take(3)
        .collect()
}

/// What is different, in words for the model and the user. None means nothing changed.
pub(crate) fn changes(before: &Look, after: &Look) -> Option<String> {
    let ((w0, c0), (w1, c1)) = (&before.look.screen, &after.look.screen);
    let title = |w: &Option<crate::desktop::WindowInfo>| w.as_ref().map(|w| w.title.clone());
    let mut said = Vec::new();
    if title(w0) != title(w1) {
        said.push(format!(
            "window is now \"{}\"",
            title(w1).unwrap_or_default()
        ));
    }
    let new = some_names(c1, c0);
    if !new.is_empty() {
        said.push(format!("new: {}", new.join(", ")));
    }
    let gone = some_names(c0, c1);
    if !gone.is_empty() {
        said.push(format!("gone: {}", gone.join(", ")));
    }
    for c in c1 {
        let was = c0
            .iter()
            .find(|o| o.name == c.name && o.role == c.role && o.rect == c.rect);
        if let (Some(was), Some(on)) = (was.and_then(|o| o.selected), c.selected)
            && was != on
        {
            said.push(format!(
                "{} is now {}",
                c.name,
                if on { "on" } else { "off" }
            ));
        }
    }
    if before.value != after.value {
        said.push("the value changed".into());
    }
    if said.is_empty() && (w0 != w1 || c0 != c1 || before.pixels != after.pixels) {
        said.push("the screen changed".into());
    }
    (!said.is_empty()).then(|| said.join("; "))
}

/// Poll until something differs from `before`, then until it holds still. `max_ms` is real time.
pub(crate) async fn await_change(
    d: &dyn Desktop,
    before: &Look,
    at: Option<&Control>,
    max_ms: u64,
) -> Option<String> {
    let limit = Instant::now() + Duration::from_millis(max_ms);
    let mut next_list = Instant::now() + router::LIST_EVERY;
    let mut last = before.look.glance.clone();
    let mut seen: Option<String> = None;
    loop {
        tokio::time::sleep(POLL).await;
        // the pixels say when a look at the whole list is worth its time
        let glance = d.glance();
        let calm = glance.is_some() && !router::differs(&last, &glance);
        let same = calm
            && !router::differs(&before.look.glance, &glance)
            && before.rect.and_then(|r| d.pixels(r)) == before.pixels;
        last = glance;
        if same && seen.is_none() && Instant::now() < next_list.min(limit) {
            continue;
        }
        next_list = Instant::now() + router::LIST_EVERY;
        let mut now = look(d, at);
        now.pixels = before.rect.and_then(|r| d.pixels(r));
        let diff = changes(before, &now);
        let still = diff.is_some() && (calm || diff == seen);
        if diff.is_some() {
            seen = diff;
        }
        if still || Instant::now() >= limit {
            return seen;
        }
    }
}

// ---------------------------------------------------------------- act

/// The last verified click, for "do the same for the next one".
#[cfg(not(test))]
static LAST: Mutex<Option<(String, Control)>> = Mutex::new(None);
// tests run at the same time, so each one gets its own
#[cfg(test)]
thread_local!(static LAST: Mutex<Option<(String, Control)>> = const { Mutex::new(None) });

fn last<T>(f: impl FnOnce(&mut Option<(String, Control)>) -> T) -> T {
    let run = |m: &Mutex<_>| f(&mut m.lock().unwrap_or_else(|e| e.into_inner()));
    #[cfg(test)]
    return LAST.with(run);
    #[cfg(not(test))]
    run(&LAST)
}

pub(crate) struct Run<'a> {
    pub d: &'a dyn Desktop,
    pub hooks: &'a dyn UiHooks,
    /// The one window this task may act in.
    pub lock: Option<(String, String)>,
    pub steps: Vec<String>,
    /// A local model never deletes without a yes.
    pub local: bool,
    /// Every click and key needs a yes.
    pub ask_all: bool,
}

impl<'a> Run<'a> {
    pub(crate) fn new(d: &'a dyn Desktop, hooks: &'a dyn UiHooks) -> Self {
        Self {
            d,
            hooks,
            lock: lock_front(d),
            steps: Vec::new(),
            local: false,
            ask_all: false,
        }
    }
}

/// None: the user stopped the run.
pub(crate) type Acted = Option<Result<String, String>>;

pub(crate) fn takes_text(role: &str) -> bool {
    matches!(role, "Edit" | "ComboBox" | "Document")
}

impl Agent {
    async fn send(&self, run: &mut Run<'_>, cmd: Command, controls: &[Control]) -> Acted {
        if left_app(&run.lock, run.d) {
            return Some(Err(
                crate::i18n::t(&self.cfg.language, "error.left_app").to_string()
            ));
        }
        let act = self.act(
            cmd,
            run.d,
            run.hooks,
            controls,
            &mut run.steps,
            run.local,
            run.ask_all,
        );
        act.await.map(|r| r.map(|o| o.text))
    }

    /// Click `target`, a control of `controls` as they were seen, and check that it did something.
    pub(crate) async fn click_verified(
        &self,
        run: &mut Run<'_>,
        controls: &[Control],
        target: &Control,
    ) -> Acted {
        let d = run.d;
        let ocr = target.id == OCR_ID;
        if !run.steps.is_empty() {
            self.cfg.speed.rest().await;
        }
        let mut clock = Clock::new(d, run.steps.len() + 1);
        clock.start(Part::Recheck);
        // fresh ids and rectangles: time passed since the list was made
        let (fresh, i) = if ocr {
            (vec![target.clone()], 0)
        } else {
            let fresh = d.controls().unwrap_or_default();
            let seen = controls.iter().position(|c| c == target);
            match seen.and_then(|i| router::twin(controls, &fresh, i)) {
                Some(i) => (fresh, i),
                None => return Some(Err(format!("{} is gone.", target.name))),
            }
        };
        let now = fresh[i].clone();
        let cmd = if ocr {
            let screen = match d.screen_rect(self.cfg.display) {
                Ok(r) => r,
                Err(e) => return Some(Err(e)),
            };
            let (x, y) = now.rect.center();
            Command::Click(Target::Pos(
                (x - screen.left) * 1000 / screen.width().max(1),
                (y - screen.top) * 1000 / screen.height().max(1),
            ))
        } else {
            Command::Click(Target::Number(i as u32 + 1))
        };
        let list = if ocr {
            router::Look::new(d)
        } else {
            router::Look::with(d, fresh.clone())
        };
        let before = look_from(d, Some(&now), list);
        let app = crate::agent::front_app(d);
        clock.start(Part::Act);
        let sent = self.send(run, cmd, &fresh).await?;
        clock.start(Part::Settle);
        let sent_at = Instant::now();
        if let Err(e) = sent {
            return Some(Err(e));
        }
        // by name, so a saved workflow can replay it
        run.steps.pop();
        run.steps.push(format!("click {}", now.name));
        last(|l| *l = Some((app.clone(), now.clone())));
        if takes_text(&now.role) {
            return Some(Ok("the field has focus".into()));
        }
        if let Some(what) = await_change(d, &before, Some(&now), EFFECT_MS).await {
            if let Some(lock) = follow(&run.lock, d, &now.name, sent_at) {
                run.lock = lock;
            }
            return Some(Ok(what));
        }
        // No readable state: the click may have worked unseen, so it is never sent twice.
        let Some(on) = now.selected else {
            return Some(Err(format!(
                "I clicked {}, but could not confirm that it did anything.",
                now.name
            )));
        };
        let picks = matches!(
            now.role.as_str(),
            "Tab" | "RadioButton" | "ListItem" | "TreeItem"
        );
        if on && picks {
            return Some(Ok("it was already selected".into()));
        }
        let click = Command::Click(Target::Name(now.name.clone()));
        let front = d.foreground().unwrap_or_default();
        if classify_in(&click, Some(&now.name), None, &front) != Risk::Other {
            return Some(Err(format!(
                "I clicked {} and saw no change. I did not click again, because it may pay, send or delete.",
                now.name
            )));
        }
        // second way: a real mouse click on a checked point
        if run.hooks.stop().is_set() {
            return None;
        }
        if crate::agent::front_app(d) != app {
            return Some(Err(MOVED.into()));
        }
        if d.user_active_since(1500) {
            return Some(Err("You are typing, so I did not try a second way.".into()));
        }
        // the list was read again while waiting, so the id must be too
        let again = d.controls().unwrap_or_default();
        let point = match router::twin(&fresh, &again, i) {
            Some(j) => d.point_of(&again[j].id),
            None => Err(format!("{} is gone.", now.name)),
        };
        let clicked = point.and_then(|p| {
            let (x, y) = p.unwrap_or_else(|| now.rect.center());
            d.click(x, y, Button::Left, false)
        });
        if let Err(e) = clicked {
            return Some(Err(e));
        }
        match await_change(d, &before, Some(&now), EFFECT_MS).await {
            Some(what) => Some(Ok(what)),
            None => Some(Err(format!(
                "I clicked {} two ways and nothing changed. I stopped.",
                now.name
            ))),
        }
    }

    /// Type into `field`, or into what has focus, and check that the text arrived.
    pub(crate) async fn type_verified(
        &self,
        run: &mut Run<'_>,
        field: Option<&Control>,
        text: &str,
    ) -> Acted {
        let d = run.d;
        if !run.steps.is_empty() {
            self.cfg.speed.rest().await;
        }
        if let Some(f) = field {
            let controls = d.controls().unwrap_or_default();
            if let Err(e) = self.click_verified(run, &controls, f).await? {
                return Some(Err(e));
            }
        }
        let before = look(d, field);
        let app = crate::agent::front_app(d);
        if let Err(e) = self.send(run, Command::Type(text.into()), &[]).await? {
            return Some(Err(e));
        }
        let secret = text.contains("{{");
        let arrived = |l: &Look| !secret && l.value.as_ref().is_some_and(|v| v.contains(text));
        if arrived(&look(d, field)) {
            return Some(Ok("the field shows the text".into()));
        }
        if let Some(what) = await_change(d, &before, field, EFFECT_MS).await {
            return Some(Ok(what));
        }
        // Typing twice is only safe when the field can be read and stayed the same.
        let Some(f) = field.filter(|_| !secret && before.value.is_some()) else {
            return Some(Ok("typed, but I could not check it".into()));
        };
        if run.hooks.stop().is_set() {
            return None;
        }
        if crate::agent::front_app(d) != app {
            return Some(Err(MOVED.into()));
        }
        if d.user_active_since(1500) {
            return Some(Err("You are typing, so I did not try a second way.".into()));
        }
        let (x, y) = f.rect.center();
        if let Err(e) = d
            .click(x, y, Button::Left, false)
            .and_then(|_| d.type_text(text))
        {
            return Some(Err(e));
        }
        match await_change(d, &before, field, EFFECT_MS).await {
            Some(what) => Some(Ok(what)),
            None => Some(Err(format!(
                "I typed into {} two ways and nothing changed. I stopped.",
                f.name
            ))),
        }
    }

    /// Find, scrolling down, then from the top, until the control shows or the list ends.
    pub(crate) async fn find_scrolling(
        &self,
        run: &mut Run<'_>,
        said: &str,
    ) -> Option<Result<Match, String>> {
        let d = run.d;
        let mut seen: Vec<Screen> = Vec::new();
        let mut found = find(d, said);
        for (rewind, dir) in [(false, Dir::Down), (true, Dir::Down)] {
            if found != Match::None {
                break;
            }
            if rewind {
                let top = Command::Scroll {
                    dir: Dir::Up,
                    amount: SCROLL_END,
                };
                let before = router::screen(d);
                if let Err(e) = self.send(run, top, &[]).await? {
                    return Some(Err(e));
                }
                if !router::wait_change(d, &before, 600).await {
                    break;
                }
                found = find(d, said);
            }
            for _ in 0..MAX_SCROLLS {
                if found != Match::None {
                    break;
                }
                if run.hooks.stop().is_set() {
                    return None;
                }
                let before = router::screen(d);
                seen.push(before.clone());
                let cmd = Command::Scroll {
                    dir,
                    amount: SCROLL_STEP,
                };
                if let Err(e) = self.send(run, cmd, &[]).await? {
                    return Some(Err(e));
                }
                if !router::wait_change(d, &before, 600).await || seen.contains(&router::screen(d))
                {
                    break;
                }
                found = find(d, said);
            }
        }
        Some(Ok(found))
    }

    /// Find and click what `said` names, asking the user when two are equal.
    async fn click_said(&self, run: &mut Run<'_>, said: &str) -> Acted {
        let found = match self.find_scrolling(run, said).await? {
            Ok(m) => m,
            Err(e) => return Some(Err(e)),
        };
        let target = match found {
            Match::One(c) => c,
            Match::Many(list) => match choose(run.d, run.hooks, &list).await {
                Some(c) => c,
                None => return Some(Err(format!("Several controls match \"{said}\"."))),
            },
            Match::None => return Some(Err(format!("I cannot find \"{said}\"."))),
        };
        let controls = run.d.controls().unwrap_or_default();
        self.click_verified(run, &controls, &target).await
    }

    /// The same kind of control after the one clicked last.
    async fn click_next(&self, run: &mut Run<'_>) -> Acted {
        let last = last(|l| l.clone());
        let Some((_, last)) = last.filter(|(app, _)| *app == crate::agent::front_app(run.d)) else {
            return Some(Err(
                "I have no earlier click in this window to repeat.".into()
            ));
        };
        for scrolled in [false, true] {
            let mut list = run.d.controls().unwrap_or_default();
            list.sort_by_key(order);
            // the last one may have moved, for example after a scroll
            let from = list
                .iter()
                .find(|c| c.name == last.name && c.role == last.role && c.rect == last.rect)
                .map_or(order(&last), order);
            let later = || {
                list.iter()
                    .filter(|c| order(c) > from && c.role == last.role && visible(c))
            };
            let next = later()
                .find(|c| c.name == last.name)
                .or_else(|| later().next())
                .cloned();
            if let Some(next) = next {
                return self.click_verified(run, &list, &next).await;
            }
            if scrolled {
                break;
            }
            let cmd = Command::Scroll {
                dir: Dir::Down,
                amount: SCROLL_STEP,
            };
            if let Err(e) = self.send(run, cmd, &[]).await? {
                return Some(Err(e));
            }
        }
        Some(Err("There is no next one.".into()))
    }

    /// Goals this module finishes without a model. None: not one of them.
    pub(crate) async fn op_goal(
        &self,
        goal: &str,
        d: &dyn Desktop,
        hooks: &dyn UiHooks,
        local: bool,
    ) -> Option<Outcome> {
        let asked = parse_goal(goal)?;
        if let Goal::Message(m) = &asked {
            return Some(self.send_message(m, d, hooks).await);
        }
        let mut run = Run::new(d, hooks);
        run.local = local;
        let result = match &asked {
            Goal::ScrollTo(x) => match self.find_scrolling(&mut run, x).await {
                None => None,
                Some(Err(e)) => Some(Err(e)),
                Some(Ok(Match::None)) => Some(Err(format!("I cannot find \"{x}\"."))),
                Some(Ok(Match::One(c))) => Some(Ok(format!("Found {}.", c.name))),
                Some(Ok(Match::Many(c))) => Some(Ok(format!("Found {}.", c[0].name))),
            },
            Goal::Next => self.click_next(&mut run).await,
            Goal::Described(said) => self.click_said(&mut run, said).await,
            Goal::Message(_) => unreachable!("handled above"),
        };
        Some(self.ended(result, run.steps))
    }

    /// Open the chat of one person and type the message there. It is never sent.
    pub async fn send_message(&self, m: &Message, d: &dyn Desktop, hooks: &dyn UiHooks) -> Outcome {
        let mut run = Run::new(d, hooks);
        let result = self.message(&mut run, m).await;
        self.ended(result, run.steps)
    }

    async fn message(&self, run: &mut Run<'_>, m: &Message) -> Acted {
        let d = run.d;
        if let Some(app) = &m.app {
            let before = d.foreground().ok();
            run.lock = None;
            let cmd = Command::Open(app.clone());
            if let Err(e) = self.send(run, cmd.clone(), &[]).await? {
                return Some(Err(e));
            }
            if let Err(e) = settle(&cmd, d, before, run.hooks.stop(), self.cfg.speed).await {
                return Some(Err(e));
            }
            run.lock = lock_front(d);
        }
        let front = d.foreground().unwrap_or_default();
        let front = format!("{} {}", front.app, front.title).to_lowercase();
        let chat = match &m.app {
            Some(app) => front.contains(app.as_str()),
            None => front.contains("whatsapp") || front.contains("telegram"),
        };
        if !chat {
            return Some(Err("The chat app is not in front. I typed nothing.".into()));
        }
        let name = words(&m.to);
        // the open chat: its message box names the person
        let mut field = message_box(d).filter(|f| has_words(&f.name, &name));
        if field.is_none() {
            let mut hits = chats(d, &name);
            if hits.is_empty()
                && let Some(search) = search_box(d)
            {
                if let Err(e) = self.type_verified(run, Some(&search), &m.to).await? {
                    return Some(Err(e));
                }
                hits = chats(d, &name);
            }
            let target = match hits.len() {
                0 => {
                    return Some(Err(format!(
                        "I cannot find a chat named \"{}\". I typed no message.",
                        m.to
                    )));
                }
                1 => hits.remove(0),
                _ => match choose(d, run.hooks, &hits).await {
                    Some(c) => c,
                    None => return Some(Err(format!("Several chats match \"{}\".", m.to))),
                },
            };
            let controls = d.controls().unwrap_or_default();
            let clicked = self.click_verified(run, &controls, &target).await?;
            field = message_box(d);
            // a chat that was already open shows no change
            if let Err(e) = clicked
                && !field.as_ref().is_some_and(|f| has_words(&f.name, &name))
            {
                return Some(Err(e));
            }
        }
        let Some(field) = field else {
            return Some(Err("I found no message box. I typed no message.".into()));
        };
        if let Err(e) = self.type_verified(run, Some(&field), &m.text).await? {
            return Some(Err(e));
        }
        Some(Ok(format!(
            "I typed the message to {}. I did not send it.",
            m.to
        )))
    }

    fn ended(&self, result: Acted, steps: Vec<String>) -> Outcome {
        let (status, text) = match result {
            None => return self.out(Status::Stopped, "pill.stopped", steps),
            Some(Ok(text)) => (Status::Done, text),
            Some(Err(text)) => (Status::Stopped, text),
        };
        Outcome {
            status,
            text,
            steps,
            tokens: Tokens::default(),
            tiers: Vec::new(),
        }
    }

    /// Run an app task. No model is used unless a step cannot be found and `model` is given.
    pub async fn run_steps(
        &self,
        task: &[Step],
        d: &dyn Desktop,
        hooks: &dyn UiHooks,
        model: Option<&dyn Provider>,
    ) -> Outcome {
        let mut run = Run::new(d, hooks);
        for step in task {
            if hooks.stop().is_set() {
                return self.ended(None, run.steps);
            }
            let result = match step {
                Step::Open(name) => {
                    let before = d.foreground().ok();
                    // nothing in front to lock to until the app is up
                    run.lock = None;
                    let cmd = Command::Open(name.clone());
                    let sent = self.send(&mut run, cmd.clone(), &[]).await;
                    match sent {
                        Some(Ok(_)) => {
                            let settled =
                                settle(&cmd, d, before, hooks.stop(), self.cfg.speed).await;
                            run.lock = lock_front(d);
                            Some(settled.map(|_| String::new()))
                        }
                        other => other,
                    }
                }
                Step::Click(said) => self.click_said(&mut run, said).await,
                Step::ScrollTo(said) => match self.find_scrolling(&mut run, said).await {
                    None => None,
                    Some(Ok(Match::None)) => Some(Err(format!("I cannot find \"{said}\"."))),
                    Some(r) => Some(r.map(|_| String::new())),
                },
                Step::Type { into, text } => match into {
                    None => self.type_verified(&mut run, None, text).await,
                    Some(said) => match find(d, said) {
                        Match::One(f) => self.type_verified(&mut run, Some(&f), text).await,
                        Match::Many(list) => match choose(d, hooks, &list).await {
                            Some(f) => self.type_verified(&mut run, Some(&f), text).await,
                            None => Some(Err(format!("Several fields match \"{said}\"."))),
                        },
                        Match::None => Some(Err(format!("I cannot find \"{said}\"."))),
                    },
                },
                Step::Press(chord) => {
                    self.send(&mut run, Command::Press(chord.clone()), &[])
                        .await
                }
                Step::Wait(cond, ms) => {
                    match wait(d, cond, Duration::from_millis(*ms), hooks.stop()).await {
                        Ok(()) => Some(Ok(String::new())),
                        Err(WaitError::Stopped) => None,
                        Err(WaitError::Timeout) => {
                            Some(Err(format!("Timed out waiting for {cond}.")))
                        }
                    }
                }
            };
            match result {
                None => return self.ended(None, run.steps),
                Some(Ok(_)) => {}
                Some(Err(e)) => {
                    // only a step that found nothing goes to the model, never a refused or failed one
                    let goal = match step {
                        Step::Click(x) if e.starts_with("I cannot find") => format!("click {x}"),
                        _ => return self.ended(Some(Err(e)), run.steps),
                    };
                    let Some(model) = model else {
                        return self.ended(Some(Err(e)), run.steps);
                    };
                    let out = Box::pin(self.run(&goal, model, d, hooks)).await;
                    run.steps.extend(out.steps.clone());
                    if out.status != Status::Done {
                        return Outcome {
                            steps: run.steps,
                            ..out
                        };
                    }
                }
            }
        }
        self.ended(
            Some(Ok(crate::i18n::t(&self.cfg.language, "pill.done").into())),
            run.steps,
        )
    }
}

/// One step of an app task.
#[derive(Clone, Debug)]
pub enum Step {
    Open(String),
    /// Any words [`Query`] reads: "Save", "second result", "blue button on the left".
    Click(String),
    Type {
        into: Option<String>,
        text: String,
    },
    Press(String),
    ScrollTo(String),
    /// With a limit in milliseconds.
    Wait(Cond, u64),
}

#[derive(Debug, PartialEq)]
enum Goal {
    ScrollTo(String),
    Next,
    Described(String),
    Message(Message),
}

fn has_words(name: &str, want: &[String]) -> bool {
    let have = words(name);
    want.iter().all(|w| have.contains(w))
}

fn search_field(c: &Control) -> bool {
    let n = c.name.to_lowercase();
    n.contains("search") || n.contains("cari")
}

fn search_box(d: &dyn Desktop) -> Option<Control> {
    let controls = d.controls().unwrap_or_default();
    controls
        .into_iter()
        .find(|c| visible(c) && takes_text(&c.role) && search_field(c))
}

fn message_box(d: &dyn Desktop) -> Option<Control> {
    let controls = d.controls().unwrap_or_default();
    controls.into_iter().find(|c| {
        let n = c.name.to_lowercase();
        visible(c)
            && takes_text(&c.role)
            && !search_field(c)
            && ["message", "pesan", "type a", "type to", "ketik"]
                .iter()
                .any(|w| n.contains(w))
    })
}

/// Rows that hold every word of the name. A name that starts with it beats a mention.
fn chats(d: &dyn Desktop, name: &[String]) -> Vec<Control> {
    if name.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<Control> = d
        .controls()
        .unwrap_or_default()
        .into_iter()
        .filter(|c| visible(c) && !takes_text(&c.role) && has_words(&c.name, name))
        .collect();
    let first = |c: &Control| words(&c.name).starts_with(name);
    if hits.iter().any(first) {
        hits.retain(first);
    }
    hits.sort_by_key(order);
    hits
}

fn parse_goal(goal: &str) -> Option<Goal> {
    if let Some(m) = parse_message(goal) {
        return Some(Goal::Message(m));
    }
    let g = goal.trim().trim_end_matches(['.', '!']).to_lowercase();
    const SCROLL: &[&str] = &[
        "scroll down until you see ",
        "scroll until you see ",
        "scroll down until you find ",
        "scroll until you find ",
        "scroll down until ",
        "scroll until ",
        "gulir ke bawah sampai ",
        "gulir sampai ",
        "scroll sampai ",
    ];
    if let Some(mut x) = SCROLL.iter().find_map(|p| g.strip_prefix(p)) {
        for p in ["you see ", "ada ", "ketemu ", "the "] {
            x = x.strip_prefix(p).unwrap_or(x);
        }
        for s in [" appears", " shows", " shows up", " muncul"] {
            x = x.strip_suffix(s).unwrap_or(x);
        }
        // "the bottom" is a plain scroll command
        let end = matches!(x, "end" | "bottom" | "top" | "bawah" | "akhir");
        return (!x.is_empty() && !end).then(|| Goal::ScrollTo(x.into()));
    }
    const NEXT: &[&str] = &[
        "do the same for the next",
        "do the same to the next",
        "same for the next",
        "do that for the next",
        "lakukan hal yang sama untuk yang berikutnya",
        "sama untuk yang berikutnya",
    ];
    if NEXT.iter().any(|p| g.starts_with(p)) {
        return Some(Goal::Next);
    }
    let rest = ["click ", "klik "].iter().find_map(|p| g.strip_prefix(p))?;
    let q = Query::parse(rest);
    // a kind of control and which one of them: "second result", "blue button on the left"
    let which = q.nth.is_some() || q.side.is_some() || q.color.is_some();
    let joined = [" and ", " then ", ", "].iter().any(|w| g.contains(w));
    (which && !q.roles.is_empty() && !joined).then(|| Goal::Described(rest.into()))
}

// ---------------------------------------------------------------- wait

#[derive(Clone, Debug)]
pub enum Cond {
    Appears(String),
    Gone(String),
    /// A window whose title or program holds this text.
    Window(String),
    NoWindow(String),
    /// A file arriving in this folder, complete.
    Download(PathBuf),
}

impl std::fmt::Display for Cond {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Cond::Appears(x) => write!(f, "\"{x}\""),
            Cond::Gone(x) => write!(f, "\"{x}\" to go"),
            Cond::Window(x) => write!(f, "the window \"{x}\""),
            Cond::NoWindow(x) => write!(f, "the window \"{x}\" to close"),
            Cond::Download(_) => write!(f, "the download"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitError {
    Timeout,
    Stopped,
}

/// Endings a browser gives a file it is still writing.
const PARTIAL: &[&str] = &["crdownload", "part", "partial", "download", "opdownload"];

/// Finished files with their sizes, and how many are still being written.
fn files(dir: &Path) -> (Vec<(PathBuf, u64)>, usize) {
    let (mut done, mut partial) = (Vec::new(), 0);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        let ext = path.extension().and_then(|x| x.to_str()).unwrap_or("");
        if PARTIAL.iter().any(|p| ext.eq_ignore_ascii_case(p)) {
            partial += 1;
        } else if let Ok(m) = e.metadata()
            && m.is_file()
        {
            done.push((path, m.len()));
        }
    }
    done.sort();
    (done, partial)
}

pub async fn wait(
    d: &dyn Desktop,
    cond: &Cond,
    limit: Duration,
    stop: &StopFlag,
) -> Result<(), WaitError> {
    let has_window = |x: &str| {
        let x = x.to_lowercase();
        d.window_titles()
            .iter()
            .any(|t| t.to_lowercase().contains(&x))
    };
    let start = match cond {
        Cond::Download(dir) => files(dir),
        _ => Default::default(),
    };
    let mut writing = start.1 > 0;
    let mut last = None;
    let end = Instant::now() + limit;
    let mut files_at = Instant::now();
    loop {
        if stop.is_set() {
            return Err(WaitError::Stopped);
        }
        let met = match cond {
            Cond::Appears(x) => find(d, x) != Match::None,
            Cond::Gone(x) => find(d, x) == Match::None,
            Cond::Window(x) => has_window(x),
            Cond::NoWindow(x) => !has_window(x),
            // every half second: two equal looks in a row mean the sizes hold still
            Cond::Download(dir) if Instant::now() >= files_at => {
                files_at = Instant::now() + 5 * POLL;
                let now = files(dir);
                writing |= now.1 > 0;
                let arrived = now.0.iter().any(|f| !start.0.contains(f));
                let met = now.1 == 0
                    && (arrived || writing && now.0.len() > start.0.len())
                    && last.as_ref() == Some(&now);
                last = Some(now);
                met
            }
            Cond::Download(_) => false,
        };
        if met {
            return Ok(());
        }
        if Instant::now() >= end {
            return Err(WaitError::Timeout);
        }
        tokio::time::sleep(POLL).await;
    }
}
