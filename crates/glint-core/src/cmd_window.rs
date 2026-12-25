//! Window commands: split, move, swap, show states, close, force close and saved layouts.
//! They use no AI model. English and Indonesian.
use crate::desktop::{DResult, Desktop, Rect};
use crate::safety::Risk;
use glint_win::{near, winman};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

pub use winman::Show;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mon {
    /// 0 is the primary monitor.
    Index(usize),
    /// The next one after the window's monitor.
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    Left,
    Right,
    Top,
    Bottom,
    LeftThird,
    MiddleThird,
    RightThird,
    Center,
    Full,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WinCmd {
    /// `stack`: Some(true) is top and bottom. None follows the monitor shape.
    Split {
        apps: Vec<String>,
        monitor: Option<Mon>,
        stack: Option<bool>,
    },
    /// Every open window of one monitor side by side. None is the monitor of the front window.
    Tile(Option<Mon>),
    Place {
        app: String,
        spot: Option<Spot>,
        monitor: Option<Mon>,
    },
    /// None swaps the two front windows.
    Swap(Option<(String, String)>),
    Show(String, Show),
    MinimizeOthers(String),
    Close(String),
    ForceClose(String),
    SaveLayout(String),
    OpenLayout(String),
}

impl WinCmd {
    pub fn risk(&self) -> Risk {
        match self {
            WinCmd::Close(_) => Risk::Close,
            WinCmd::ForceClose(_) => Risk::Delete,
            _ => Risk::Other,
        }
    }

    /// True when no setting can skip the question.
    pub fn always_ask(&self) -> bool {
        matches!(self, WinCmd::ForceClose(_))
    }

    /// The part of the approval question after the risk text.
    pub fn question(&self) -> String {
        match self {
            WinCmd::ForceClose(a) => format!("Force close {a}? Unsaved work will be lost."),
            WinCmd::Close(a) => format!("close {a}"),
            _ => "window command".into(),
        }
    }

    /// `question`, with the program and window a close really hits. Err when there is none.
    pub fn question_for(&self, d: &dyn Desktop) -> DResult<String> {
        let (WinCmd::Close(app) | WinCmd::ForceClose(app), Some(sys)) = (self, d.winsys()) else {
            return Ok(self.question());
        };
        self.named(&closing(app, sys, d)?)
    }

    fn named(&self, windows: &[Win]) -> DResult<String> {
        let first = windows.first().ok_or("No open window.")?;
        let more = match windows.len() {
            1 => String::new(),
            n => format!(" and {} more", n - 1),
        };
        let title: String = first.title.chars().take(80).collect();
        Ok(format!(
            "{} (program {}, window \"{title}\"{more})",
            self.question(),
            stem(first),
        ))
    }
}

/// Spoken name, program file name without `.exe`. A listed name counts as an app.
const ALIASES: &[(&str, &str)] = &[
    ("chrome", "chrome"),
    ("google chrome", "chrome"),
    ("edge", "msedge"),
    ("microsoft edge", "msedge"),
    ("firefox", "firefox"),
    ("brave", "brave"),
    ("claude", "claude"),
    ("cloud", "cloud"),
    ("vs code", "code"),
    ("vscode", "code"),
    ("visual studio code", "code"),
    ("explorer", "explorer"),
    ("file explorer", "explorer"),
    ("word", "winword"),
    ("excel", "excel"),
    ("powerpoint", "powerpnt"),
    ("outlook", "outlook"),
    ("teams", "ms-teams"),
    ("notepad", "notepad"),
    ("paint", "mspaint"),
    ("terminal", "windowsterminal"),
    ("calculator", "calculatorapp"),
    ("kalkulator", "calculatorapp"),
    ("spotify", "spotify"),
    ("discord", "discord"),
    ("slack", "slack"),
    ("telegram", "telegram"),
    ("whatsapp", "whatsapp"),
    ("obs", "obs64"),
];

/// More windows than this are too small to use.
const MAX_TILES: usize = 12;

const THIS: &[&str] = &[
    "this",
    "it",
    "this window",
    "this app",
    "ini",
    "jendela ini",
];

const ALL: &[&str] = &[
    "all",
    "all windows",
    "all my windows",
    "all the windows",
    "all open windows",
    "all of my windows",
    "everything",
    "my windows",
    "semua",
    "semua jendela",
    "semua jendela saya",
];

fn stem_of(name: &str) -> Option<&'static str> {
    ALIASES.iter().find(|a| a.0 == name).map(|a| a.1)
}

/// Misheard and Indonesian openings, and the verb each one means. Longest first.
const VERBS: &[(&str, &str)] = &[
    ("force close", "kill"),
    ("force quit", "kill"),
    ("forceclose", "kill"),
    ("tutup paksa", "kill"),
    ("paksa tutup", "kill"),
    ("full screen", "full"),
    ("fullscreen", "full"),
    ("layar penuh", "full"),
    ("kill", "kill"),
    ("split", "split"),
    ("spit", "split"),
    ("bagi", "split"),
    ("belah", "split"),
    ("pisahkan", "split"),
    ("move", "move"),
    ("send", "move"),
    ("put", "move"),
    ("snap", "move"),
    ("pindahkan", "move"),
    ("pindah", "move"),
    ("geser", "move"),
    ("taruh", "move"),
    ("swap", "swap"),
    ("switch", "switch"),
    ("tukar", "swap"),
    ("minimize", "minimize"),
    ("minimise", "minimize"),
    ("perkecil", "minimize"),
    ("kecilkan", "minimize"),
    ("maximize", "maximize"),
    ("maximise", "maximize"),
    ("maksimalkan", "maximize"),
    ("perbesar", "maximize"),
    ("restore", "restore"),
    ("unminimize", "restore"),
    ("pulihkan", "restore"),
    ("kembalikan", "restore"),
    ("close", "close"),
    ("clsoe", "close"),
    ("colse", "close"),
    ("closse", "close"),
    ("exit", "close"),
    ("quit", "close"),
    ("tutup", "close"),
    ("center", "center"),
    ("centre", "center"),
    ("tengahkan", "center"),
];

/// The verb and the rest. One typo in a long verb is accepted.
fn verb(text: &str) -> Option<(&'static str, &str)> {
    let exact = VERBS.iter().find_map(|&(said, v)| {
        let rest = text.strip_prefix(said)?;
        (rest.is_empty() || rest.starts_with(' ')).then(|| (v, rest.trim()))
    });
    exact.or_else(|| {
        let (first, rest) = text.split_once(' ')?;
        // closing loses work: "clone", "chose" and "quiet" are not typos of it
        let v = VERBS
            .iter()
            .find(|v| !["close", "kill"].contains(&v.1) && near(first, v.0))?
            .1;
        Some((v, rest.trim()))
    })
}

fn monitor_number(w: &str) -> Option<Mon> {
    Some(match w {
        "first" | "1st" | "one" | "1" | "main" | "primary" | "utama" | "pertama" | "satu" => {
            Mon::Index(0)
        }
        "second" | "2nd" | "two" | "2" | "kedua" | "dua" => Mon::Index(1),
        "third" | "3rd" | "three" | "3" | "ketiga" | "tiga" => Mon::Index(2),
        "other" | "next" | "another" | "lain" | "lainnya" | "sebelah" => Mon::Other,
        _ => return None,
    })
}

/// Take "on my second monitor" or "monitor 2" out of the words.
fn take_monitor(words: &mut Vec<&str>) -> Option<Mon> {
    let is_screen =
        |w: &str| ["monitor", "screen", "display", "layar"].contains(&w) || near(w, "monitor");
    for i in 0..words.len() {
        if !is_screen(words[i]) {
            continue;
        }
        // "monitor 2", and "monitor to" as speech writes "monitor two"
        let after = words.get(i + 1).and_then(|w| match *w {
            "to" | "too" if i + 2 == words.len() => Some(Mon::Index(1)),
            w => monitor_number(w),
        });
        let (mut from, to, mon) = match after {
            Some(m) => (i, i + 2, m),
            None => match i.checked_sub(1).and_then(|j| monitor_number(words[j])) {
                Some(m) => (i - 1, i + 1, m),
                None => continue,
            },
        };
        while from > 0
            && ["on", "to", "onto", "in", "of", "di", "ke", "my", "the"].contains(&words[from - 1])
        {
            from -= 1;
        }
        words.drain(from..to);
        return Some(mon);
    }
    None
}

fn take_stack(text: &mut String) -> Option<bool> {
    const WORDS: [(&str, bool); 9] = [
        ("side by side", false),
        ("kiri kanan", false),
        ("horizontally", false),
        ("horizontal", false),
        ("mendatar", false),
        ("atas bawah", true),
        ("vertically", true),
        ("vertical", true),
        ("vertikal", true),
    ];
    let mut out = None;
    for (w, stack) in WORDS {
        let spaced = format!(" {text} ");
        let hit = format!(" {w} ");
        if spaced.contains(&hit) {
            *text = spaced
                .replace(&hit, " ")
                .replace(" secara ", " ")
                .trim()
                .to_string();
            out = Some(stack);
        }
    }
    out
}

/// The place at the end of the words.
fn take_spot(text: &mut String) -> Option<Spot> {
    use Spot::*;
    const SPOTS: &[(&str, Spot)] = &[
        ("left third", LeftThird),
        ("first third", LeftThird),
        ("sepertiga kiri", LeftThird),
        ("middle third", MiddleThird),
        ("center third", MiddleThird),
        ("sepertiga tengah", MiddleThird),
        ("right third", RightThird),
        ("last third", RightThird),
        ("sepertiga kanan", RightThird),
        ("left half", Left),
        ("right half", Right),
        ("top half", Top),
        ("bottom half", Bottom),
        ("full screen", Full),
        ("fullscreen", Full),
        ("layar penuh", Full),
        ("left side", Left),
        ("right side", Right),
        ("left", Left),
        ("right", Right),
        ("kiri", Left),
        ("kanan", Right),
        ("atas", Top),
        ("bawah", Bottom),
        ("top", Top),
        ("bottom", Bottom),
        ("center", Center),
        ("centre", Center),
        ("middle", Center),
        ("tengah", Center),
    ];
    let spaced = format!(" {text}");
    let (head, spot) = SPOTS
        .iter()
        .find_map(|&(p, s)| Some((spaced.strip_suffix(&format!(" {p}"))?, s)))?;
    let mut head: Vec<&str> = head.split_whitespace().collect();
    while head.last().is_some_and(|w| {
        [
            "to", "the", "on", "di", "ke", "in", "onto", "sebelah", "bagian", "setengah", "a",
        ]
        .contains(w)
    }) {
        head.pop();
    }
    *text = head.join(" ");
    Some(spot)
}

/// One app name without articles. None when it is too long for a name.
fn name(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    for p in ["the ", "my ", "both ", "app ", "aplikasi "] {
        s = s.strip_prefix(p).unwrap_or(s);
    }
    for p in [" app", " window", " windows"] {
        if !THIS.contains(&s) {
            s = s.strip_suffix(p).unwrap_or(s);
        }
    }
    (1..=4)
        .contains(&s.split_whitespace().count())
        .then(|| s.to_string())
}

fn names(text: &str) -> Option<Vec<String>> {
    let mut t = format!(" {text} ");
    for j in [" dan ", " with ", " dengan ", " sama ", " & "] {
        t = t.replace(j, " and ");
    }
    t.split(" and ")
        .filter(|p| !p.trim().is_empty())
        .map(name)
        .collect()
}

fn layout_cmd(text: &str) -> Option<WinCmd> {
    let words: Vec<&str> = text
        .split_whitespace()
        .map(|w| if near(w, "layout") { "layout" } else { w })
        .collect();
    let text = words.join(" ").replace("tata letak", "layout");
    let strip = |p: &[&str]| p.iter().find_map(|p| text.strip_prefix(p));
    let save = strip(&[
        "save this layout as ",
        "save the layout as ",
        "save my layout as ",
        "save current layout as ",
        "save the current layout as ",
        "save layout as ",
        "simpan layout ini sebagai ",
        "simpan layout sebagai ",
    ]);
    if let Some(n) = save {
        return Some(WinCmd::SaveLayout(n.trim().to_string()));
    }
    let n = strip(&["buka layout ", "pakai layout ", "muat layout "]).or_else(|| {
        strip(&[
            "open my ",
            "load my ",
            "apply my ",
            "restore my ",
            "load ",
            "apply ",
        ])?
        .strip_suffix(" layout")
    })?;
    Some(WinCmd::OpenLayout(n.trim().to_string()))
}

/// `text` is lowercase with no polite words. `is_app` tells the names of installed apps.
pub fn parse(text: &str, is_app: &dyn Fn(&str) -> bool) -> Option<WinCmd> {
    let text = text.replace([',', ';'], " and ");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some(c) = layout_cmd(&text) {
        return Some(c);
    }
    let (v, rest) = verb(&text)?;
    let app_like = |n: &str| THIS.contains(&n) || stem_of(n).is_some() || is_app(n);
    let one = |s: &str| name(s).filter(|n| app_like(n));
    match v {
        "kill" => one(rest).map(WinCmd::ForceClose),
        "close" => one(rest).map(WinCmd::Close),
        "full" => one(rest).map(|a| WinCmd::Show(a, Show::Maximize)),
        "maximize" => one(rest).map(|a| WinCmd::Show(a, Show::Maximize)),
        "restore" => one(rest).map(|a| WinCmd::Show(a, Show::Restore)),
        "minimize" => {
            let others = [
                "all except ",
                "all but ",
                "everything except ",
                "everything but ",
                "all windows except ",
                "all the windows except ",
                "semua kecuali ",
                "semua jendela kecuali ",
            ]
            .iter()
            .find_map(|p| rest.strip_prefix(p));
            match others {
                Some(a) => one(a).map(WinCmd::MinimizeOthers),
                None => one(rest).map(|a| WinCmd::Show(a, Show::Minimize)),
            }
        }
        "center" => one(rest).map(|app| WinCmd::Place {
            app,
            spot: Some(Spot::Center),
            monitor: None,
        }),
        "swap" | "switch" => {
            if v == "swap" && ["them", "these", "windows", "the windows", ""].contains(&rest) {
                return Some(WinCmd::Swap(None));
            }
            match names(rest)?.as_slice() {
                [a, b] if app_like(a) && app_like(b) => {
                    Some(WinCmd::Swap(Some((a.clone(), b.clone()))))
                }
                _ => None,
            }
        }
        "split" => {
            let mut words: Vec<&str> = rest.split_whitespace().collect();
            let monitor = take_monitor(&mut words);
            let mut rest = words.join(" ");
            if ALL.contains(&rest.as_str()) {
                return Some(WinCmd::Tile(monitor));
            }
            let stack = take_stack(&mut rest);
            for p in ["screen ", "layar ", "between "] {
                rest = rest.strip_prefix(p).unwrap_or(&rest).to_string();
            }
            let apps = names(&rest)?;
            let sure = monitor.is_some() || stack.is_some() || apps.iter().all(|a| app_like(a));
            ((2..=4).contains(&apps.len()) && sure).then_some(WinCmd::Split {
                apps,
                monitor,
                stack,
            })
        }
        "move" => {
            let mut words: Vec<&str> = rest.split_whitespace().collect();
            let monitor = take_monitor(&mut words);
            let mut rest = words.join(" ");
            let spot = take_spot(&mut rest);
            let app = name(&rest)?;
            let sure = monitor.is_some() || spot.is_some() && app_like(&app);
            sure.then_some(WinCmd::Place { app, spot, monitor })
        }
        _ => None,
    }
}

/// An app window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Win {
    pub hwnd: isize,
    pub pid: u32,
    pub app: String,
    pub product: String,
    pub title: String,
    pub frame: Rect,
    pub monitor: usize,
    pub minimized: bool,
    pub maximized: bool,
}

/// The windows of the computer. Tests use a fake one.
pub trait WinSys: Send + Sync {
    /// Work areas, primary monitor first.
    fn monitors(&self) -> Vec<Rect>;
    /// Front window first. Only app windows: no shell surfaces and no Glint windows.
    fn windows(&self) -> Vec<Win>;
    /// Put the visible frame of a window on `to`.
    fn place(&self, hwnd: isize, to: Rect) -> DResult<()>;
    fn show(&self, hwnd: isize, how: Show) -> DResult<()>;
    fn close(&self, hwnd: isize) -> DResult<()>;
    fn kill(&self, pid: u32) -> DResult<()>;
    fn layouts_file(&self) -> Option<PathBuf>;
}

/// The real windows of this computer.
pub struct RealWindows;

impl WinSys for RealWindows {
    fn monitors(&self) -> Vec<Rect> {
        winman::work_areas().into_iter().map(rect).collect()
    }
    fn windows(&self) -> Vec<Win> {
        winman::windows()
            .into_iter()
            .map(|w| Win {
                hwnd: w.hwnd,
                pid: w.pid,
                app: w.app,
                product: w.product,
                title: w.title,
                frame: rect(w.frame),
                monitor: w.monitor,
                minimized: w.minimized,
                maximized: w.maximized,
            })
            .collect()
    }
    fn place(&self, hwnd: isize, r: Rect) -> DResult<()> {
        let to = glint_win::Rect {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        };
        winman::set_frame(hwnd, to).map_err(|e| e.message())
    }
    fn show(&self, hwnd: isize, how: Show) -> DResult<()> {
        winman::show(hwnd, how).map_err(|e| e.message())
    }
    fn close(&self, hwnd: isize) -> DResult<()> {
        winman::close(hwnd).map_err(|e| e.message())
    }
    fn kill(&self, pid: u32) -> DResult<()> {
        winman::kill(pid).map_err(|e| e.message())
    }
    fn layouts_file(&self) -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Glint\\layouts.json"))
    }
}

fn rect(r: glint_win::Rect) -> Rect {
    Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

fn stem(w: &Win) -> String {
    let a = w.app.to_lowercase();
    a.strip_suffix(".exe").unwrap_or(&a).to_string()
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Every window `name` points to, front first. The first of these that finds any decides:
/// program name, product name, window title, one typo.
pub fn find_all<'a>(name: &str, windows: &'a [Win]) -> Vec<&'a Win> {
    if THIS.contains(&name) {
        return windows.iter().filter(|w| !w.minimized).take(1).collect();
    }
    let want = stem_of(name)
        .map(str::to_string)
        .unwrap_or_else(|| name.replace(' ', ""));
    let said = words(name);
    let by_stem = |w: &Win| stem(w) == want;
    let by_product =
        |w: &Win| !said.is_empty() && words(&w.product).windows(said.len()).any(|p| p == said);
    let by_title = |w: &Win| {
        let t = w.title.to_lowercase();
        t == name || t.rsplit([' ', '-', '\u{2014}']).next() == Some(name) && t.contains(" - ")
    };
    let by_typo = |w: &Win| near(name, &stem(w)) || near(name, &w.product);
    let tiers: [&dyn Fn(&Win) -> bool; 4] = [&by_stem, &by_product, &by_title, &by_typo];
    tiers
        .iter()
        .map(|fits| windows.iter().filter(|w| fits(w)).collect::<Vec<_>>())
        .find(|hits| !hits.is_empty())
        .unwrap_or_default()
}

/// The front window of an app.
pub fn find<'a>(name: &str, windows: &'a [Win]) -> Option<&'a Win> {
    find_all(name, windows).first().copied()
}

/// All windows to close. Err when the name fits more than one program, or one Glint keeps.
fn closing(name: &str, sys: &dyn WinSys, d: &dyn Desktop) -> DResult<Vec<Win>> {
    let all = sys.windows();
    let name = spoken_name(name, &all, d);
    let hits = find_all(&name, &all);
    let mut programs: Vec<String> = hits.iter().map(|w| stem(w)).collect();
    programs.sort();
    programs.dedup();
    match programs.len() {
        0 => Err(missing(&name)),
        1 => Ok(hits.into_iter().cloned().collect()),
        _ => Err(format!(
            "More than one program matches {name}: {}. Say which one.",
            programs.join(", ")
        )),
    }
}

/// Programs Windows or Glint needs. An Explorer or packaged app window may close, not end.
fn refuse(name: &str, exe: &str, force: bool) -> DResult<()> {
    let window_only = ["explorer", "applicationframehost", "systemsettings"];
    let keep = exe.is_empty()
        || exe.starts_with("glint")
        || PROTECTED.contains(&exe) && (force || !window_only.contains(&exe));
    match keep {
        false => Ok(()),
        true => Err(format!(
            "Glint does not {}close {name}: Windows or Glint needs that program.",
            if force { "force " } else { "" }
        )),
    }
}

/// "cloud" is how speech writes Claude, unless an app has that name.
fn spoken_name(name: &str, windows: &[Win], d: &dyn Desktop) -> String {
    if name == "cloud" && find(name, windows).is_none() && !d.is_app(name) {
        "claude".into()
    } else {
        name.to_string()
    }
}

fn missing(name: &str) -> String {
    format!("No open window of {name}.")
}

fn need(name: &str, sys: &dyn WinSys, d: &dyn Desktop) -> DResult<Win> {
    let all = sys.windows();
    let name = spoken_name(name, &all, d);
    find(&name, &all).cloned().ok_or_else(|| missing(&name))
}

/// The window of an app. Starts the app when it has none.
async fn open_and_find(name: &str, sys: &dyn WinSys, d: &dyn Desktop) -> DResult<Win> {
    let all = sys.windows();
    let name = spoken_name(name, &all, d);
    if let Some(w) = find(&name, &all) {
        return Ok(w.clone());
    }
    if THIS.contains(&name.as_str()) {
        return Err(missing(&name));
    }
    d.open_app(&name)?;
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if let Some(w) = find(&name, &sys.windows()) {
            return Ok(w.clone());
        }
    }
    Err(format!("{name} did not show a window."))
}

/// `n` equal parts of a work area, as rows when `stack`.
fn parts(area: Rect, n: i32, stack: bool) -> Vec<Rect> {
    let size = if stack { area.height() } else { area.width() };
    let at = |i| size * i / n;
    (0..n)
        .map(|i| {
            let mut r = area;
            if stack {
                (r.top, r.bottom) = (area.top + at(i), area.top + at(i + 1));
            } else {
                (r.left, r.right) = (area.left + at(i), area.left + at(i + 1));
            }
            r
        })
        .collect()
}

/// `n` cells of about the same size: rows of columns, or columns of rows on a tall screen.
fn grid(area: Rect, n: usize) -> Vec<Rect> {
    let lines = (1..=n).find(|l| (l + 1) * l >= n).unwrap_or(1);
    let tall = area.height() > area.width();
    (0..lines)
        .zip(parts(area, lines as i32, !tall))
        .flat_map(|(i, line)| {
            // the last lines take one more window when the count is uneven
            let cells = (n + i) / lines;
            parts(line, cells as i32, tall)
        })
        .collect()
}

/// Where a spot is. None for Full: that is the maximize state.
fn spot_rect(spot: Spot, area: Rect, window: Rect) -> Option<Rect> {
    Some(match spot {
        Spot::Left => parts(area, 2, false)[0],
        Spot::Right => parts(area, 2, false)[1],
        Spot::Top => parts(area, 2, true)[0],
        Spot::Bottom => parts(area, 2, true)[1],
        Spot::LeftThird => parts(area, 3, false)[0],
        Spot::MiddleThird => parts(area, 3, false)[1],
        Spot::RightThird => parts(area, 3, false)[2],
        Spot::Center => {
            let (w, h) = (
                window.width().min(area.width()),
                window.height().min(area.height()),
            );
            let left = area.left + (area.width() - w) / 2;
            let top = area.top + (area.height() - h) / 2;
            Rect {
                left,
                top,
                right: left + w,
                bottom: top + h,
            }
        }
        Spot::Full => return None,
    })
}

/// A rectangle as fractions of its work area, times 10000.
fn to_share(r: Rect, area: Rect) -> [i32; 4] {
    let x = |v: i32| (v - area.left) * 10000 / area.width().max(1);
    let y = |v: i32| (v - area.top) * 10000 / area.height().max(1);
    [x(r.left), y(r.top), x(r.right), y(r.bottom)]
}

fn from_share(s: [i32; 4], area: Rect) -> Rect {
    let part = |v: i32, size: i32| (v.clamp(0, 10000) * size + 5000) / 10000;
    Rect {
        left: area.left + part(s[0], area.width()),
        top: area.top + part(s[1], area.height()),
        right: area.left + part(s[2], area.width()),
        bottom: area.top + part(s[3], area.height()),
    }
}

fn monitor_index(mon: Option<Mon>, current: usize, count: usize) -> DResult<usize> {
    let i = match mon {
        None => current,
        Some(Mon::Index(i)) => i,
        Some(Mon::Other) => (current + 1) % count.max(1),
    };
    (i < count)
        .then_some(i)
        .ok_or_else(|| format!("There is no monitor {}.", i + 1))
}

/// Programs that Windows or Glint needs. Force close never ends them.
const PROTECTED: &[&str] = &[
    "explorer",
    "glint",
    "system",
    "csrss",
    "smss",
    "wininit",
    "winlogon",
    "services",
    "lsass",
    "svchost",
    "dwm",
    "sihost",
    "fontdrvhost",
    "taskhostw",
    "runtimebroker",
    "applicationframehost",
    "shellexperiencehost",
    "startmenuexperiencehost",
    "searchhost",
    "searchapp",
    "textinputhost",
    "lockapp",
    "systemsettings",
];

#[derive(Serialize, Deserialize)]
struct Slot {
    app: String,
    title: String,
    monitor: usize,
    share: [i32; 4],
    max: bool,
}

type Layouts = BTreeMap<String, Vec<Slot>>;

fn layouts(path: &PathBuf) -> DResult<Layouts> {
    match std::fs::read_to_string(path) {
        Ok(s) => serde_json::from_str(&s).map_err(|_| "The layouts file is broken.".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Layouts::new()),
        Err(e) => Err(format!("Cannot read the layouts file: {e}")),
    }
}

fn save_layout(name: &str, sys: &dyn WinSys) -> DResult<String> {
    let mons = sys.monitors();
    let slots: Vec<Slot> = sys
        .windows()
        .into_iter()
        .filter(|w| !w.minimized)
        .filter_map(|w| {
            let area = *mons.get(w.monitor)?;
            Some(Slot {
                app: stem(&w),
                share: to_share(w.frame, area),
                max: w.maximized,
                monitor: w.monitor,
                title: w.title,
            })
        })
        .collect();
    if slots.is_empty() {
        return Err("There is no window to save.".into());
    }
    let path = sys.layouts_file().ok_or("No folder for layouts.")?;
    // a broken file is not overwritten
    let mut all = layouts(&path)?;
    let n = slots.len();
    all.insert(name.to_string(), slots);
    let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
    path.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|_| std::fs::write(&path, text))
        .map_err(|e| format!("Cannot save the layout: {e}"))?;
    Ok(format!("Saved layout {name} with {n} windows."))
}

async fn open_layout(name: &str, sys: &dyn WinSys, d: &dyn Desktop) -> DResult<String> {
    let path = sys.layouts_file().ok_or("No folder for layouts.")?;
    let slots = layouts(&path)?
        .remove(name)
        .ok_or_else(|| format!("No layout named {name}."))?;
    let mons = sys.monitors();
    let mut used = Vec::new();
    let mut failed = Vec::new();
    for slot in &slots {
        let free: Vec<Win> = sys
            .windows()
            .into_iter()
            .filter(|w| stem(w) == slot.app && !used.contains(&w.hwnd))
            .collect();
        let same = free.iter().find(|w| w.title == slot.title);
        let mut win = same.or(free.first()).cloned();
        if win.is_none() && !used.iter().any(|h| sys_app(sys, *h) == slot.app) {
            let launch = ALIASES.iter().find(|a| a.1 == slot.app);
            let launch = launch.map_or(slot.app.as_str(), |a| a.0);
            win = open_and_find(launch, sys, d).await.ok();
        }
        let Some(win) = win else {
            failed.push(slot.app.clone());
            continue;
        };
        used.push(win.hwnd);
        // a monitor that is gone falls back to the primary one
        let Some(&area) = mons.get(slot.monitor).or(mons.first()) else {
            return Err("No monitor.".into());
        };
        let mut done = sys.place(win.hwnd, from_share(slot.share, area));
        if slot.max {
            done = done.and_then(|_| sys.show(win.hwnd, Show::Maximize));
        }
        if done.is_err() {
            failed.push(slot.app.clone());
        }
    }
    if failed.is_empty() {
        Ok(format!("Opened layout {name}."))
    } else {
        Err(format!(
            "Layout {name}: could not place {}.",
            failed.join(", ")
        ))
    }
}

fn sys_app(sys: &dyn WinSys, hwnd: isize) -> String {
    sys.windows()
        .iter()
        .find(|w| w.hwnd == hwnd)
        .map(stem)
        .unwrap_or_default()
}

/// Do one window command. Approval happens before this call.
pub async fn run(cmd: &WinCmd, sys: &dyn WinSys, d: &dyn Desktop) -> DResult<String> {
    let mons = sys.monitors();
    let area = |i: usize| {
        mons.get(i)
            .copied()
            .ok_or_else(|| "No monitor.".to_string())
    };
    match cmd {
        WinCmd::Split {
            apps,
            monitor,
            stack,
        } => {
            // refuse a missing monitor before any app starts
            monitor_index(*monitor, 0, mons.len())?;
            let mut found: Vec<Win> = Vec::new();
            for a in apps {
                let w = open_and_find(a, sys, d).await?;
                if found.iter().any(|f| f.hwnd == w.hwnd) {
                    return Err(format!("{a} is named twice."));
                }
                found.push(w);
            }
            let to = area(monitor_index(*monitor, found[0].monitor, mons.len())?)?;
            let stack = stack.unwrap_or(to.height() > to.width());
            for (w, r) in found.iter().zip(parts(to, found.len() as i32, stack)) {
                sys.place(w.hwnd, r)?;
            }
            Ok(format!("Split {}.", apps.join(", ")))
        }
        WinCmd::Tile(monitor) => {
            let open: Vec<Win> = sys.windows().into_iter().filter(|w| !w.minimized).collect();
            let i = monitor_index(*monitor, open.first().map_or(0, |w| w.monitor), mons.len())?;
            let open: Vec<Win> = open.into_iter().filter(|w| w.monitor == i).collect();
            match open.len() {
                0 => return Err(format!("Monitor {} has no open window.", i + 1)),
                n if n > MAX_TILES => {
                    return Err(format!(
                        "Monitor {} has {n} windows. The limit is {MAX_TILES}.",
                        i + 1
                    ));
                }
                _ => {}
            }
            for (w, r) in open.iter().zip(grid(area(i)?, open.len())) {
                sys.place(w.hwnd, r)?;
            }
            Ok(format!("Split {} windows.", open.len()))
        }
        WinCmd::Place { app, spot, monitor } => {
            monitor_index(*monitor, 0, mons.len())?;
            let w = open_and_find(app, sys, d).await?;
            let i = monitor_index(*monitor, w.monitor, mons.len())?;
            let (from, to) = (area(w.monitor)?, area(i)?);
            match spot {
                // keep the same share of the screen on the new monitor
                None => {
                    sys.place(w.hwnd, from_share(to_share(w.frame, from), to))?;
                    if w.maximized {
                        sys.show(w.hwnd, Show::Maximize)?;
                    }
                }
                Some(s) => match spot_rect(*s, to, w.frame) {
                    Some(r) => sys.place(w.hwnd, r)?,
                    None => {
                        if i != w.monitor {
                            sys.place(w.hwnd, from_share(to_share(w.frame, from), to))?;
                        }
                        sys.show(w.hwnd, Show::Maximize)?;
                    }
                },
            }
            Ok(format!("Moved {app}."))
        }
        WinCmd::Swap(pair) => {
            let (a, b) = match pair {
                Some((a, b)) => (need(a, sys, d)?, need(b, sys, d)?),
                None => {
                    let mut front = sys.windows().into_iter().filter(|w| !w.minimized);
                    match (front.next(), front.next()) {
                        (Some(a), Some(b)) => (a, b),
                        _ => return Err("I need two open windows to swap.".into()),
                    }
                }
            };
            sys.place(a.hwnd, b.frame)?;
            sys.place(b.hwnd, a.frame)?;
            if b.maximized {
                sys.show(a.hwnd, Show::Maximize)?;
            }
            if a.maximized {
                sys.show(b.hwnd, Show::Maximize)?;
            }
            Ok("Swapped the windows.".into())
        }
        WinCmd::Show(app, how) => {
            let w = need(app, sys, d)?;
            sys.show(w.hwnd, *how)?;
            let done = match how {
                Show::Minimize => "Minimized",
                Show::Maximize => "Maximized",
                Show::Restore => "Restored",
            };
            Ok(format!("{done} {app}."))
        }
        WinCmd::MinimizeOthers(app) => {
            let keep = need(app, sys, d)?;
            for w in sys.windows() {
                if w.pid != keep.pid && !w.minimized {
                    sys.show(w.hwnd, Show::Minimize)?;
                }
            }
            if keep.minimized {
                sys.show(keep.hwnd, Show::Restore)?;
            }
            Ok(format!("Minimized all except {app}."))
        }
        WinCmd::Close(app) => {
            let windows = closing(app, sys, d)?;
            refuse(app, &stem(&windows[0]), false)?;
            for w in &windows {
                sys.close(w.hwnd)?;
            }
            Ok(match windows.len() {
                1 => format!("Asked {app} to close."),
                n => format!("Asked {app} to close {n} windows."),
            })
        }
        WinCmd::ForceClose(app) => {
            let windows = closing(app, sys, d)?;
            refuse(app, &stem(&windows[0]), true)?;
            let mut pids: Vec<u32> = windows.iter().map(|w| w.pid).collect();
            pids.sort();
            pids.dedup();
            for pid in pids {
                sys.kill(pid)?;
            }
            Ok(format!("Force closed {app}."))
        }
        WinCmd::SaveLayout(name) => save_layout(name, sys),
        WinCmd::OpenLayout(name) => open_layout(name, sys, d).await,
    }
}

#[cfg(test)]
#[path = "cmd_window_tests.rs"]
mod tests;
