//! Instant system, settings, media, audio and info commands. No AI. English and Indonesian.
//! `Pc` is the only door to the computer, so tests use a fake one.
use crate::desktop::DResult;
use glint_win::{near, sys_audio, sys_ops, sys_settings};
pub use sys_ops::Transport;
pub use sys_settings::{Display, Explorer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    WiFi,
    Bluetooth,
    NightLight,
    DoNotDisturb,
    Airplane,
    Hotspot,
    Transparency,
    Animations,
    TaskbarAutoHide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Info {
    Battery,
    Disk,
    Ip,
    Time,
    Date,
    Memory,
    NowPlaying,
    MicState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Sleep,
    ShutDown,
    Restart,
    SignOut,
    EmptyBin,
}

/// Settings that Windows has no reliable call for. Glint opens the page and says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manual {
    Accent,
    TextSize,
    Scale,
    Focus,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SysCmd {
    Dark(bool),
    /// Percent, or a step when `relative`.
    Brightness {
        value: i32,
        relative: bool,
    },
    Switch(Switch, bool),
    TaskbarCenter(bool),
    Show(Explorer, bool),
    MouseSpeed(u8),
    SwapMouse(bool),
    /// None restores the earlier picture.
    Wallpaper(Option<String>),
    /// `true` is the next layout.
    Layout(bool),
    Display(Display),
    /// 0 PC screen only, 1 duplicate, 2 extend, 3 second screen only.
    Projection(u8),
    KeepDisplay(bool),
    /// 0 saves power, 1 is balanced, 2 is fastest.
    PowerMode(u8),
    PowerPlan(u8),
    /// Minutes until sleep, or until the screen turns off. 0 is never.
    Timeout {
        screen: bool,
        minutes: u16,
    },
    Manual(Manual),
    Power(Power),
    Media(Transport),
    StopAll,
    Seek(i32),
    Volume(u8),
    AppVolume(String, u8),
    AppMute(String, bool),
    /// `true` is the microphone, else the speaker.
    Device(bool, String),
    MicMute(bool),
    Spotify(String),
    Info(Info),
}

type Table = &'static [(SysCmd, &'static [&'static str])];

/// Fixed phrases. The first phrase of each row is the one `line` writes back.
#[rustfmt::skip]
const PHRASES: Table = &[
    (SysCmd::Dark(true), &["dark mode", "dark theme", "mode gelap", "tema gelap"]),
    (SysCmd::Dark(false), &["light mode", "light theme", "mode terang", "tema terang"]),
    (SysCmd::Brightness { value: 10, relative: true },
        &["brightness up", "increase brightness", "naikkan kecerahan", "terangkan layar"]),
    (SysCmd::Brightness { value: -10, relative: true },
        &["brightness down", "decrease brightness", "turunkan kecerahan", "redupkan layar"]),
    (SysCmd::TaskbarCenter(true),
        &["center the taskbar", "taskbar center", "taskbar di tengah"]),
    (SysCmd::TaskbarCenter(false),
        &["align taskbar left", "taskbar left", "move taskbar icons to the left", "taskbar di kiri"]),
    (SysCmd::Show(Explorer::Extensions, true),
        &["show file extensions", "tampilkan ekstensi file"]),
    (SysCmd::Show(Explorer::Extensions, false),
        &["hide file extensions", "sembunyikan ekstensi file"]),
    (SysCmd::Show(Explorer::HiddenFiles, true),
        &["show hidden files", "tampilkan file tersembunyi"]),
    (SysCmd::Show(Explorer::HiddenFiles, false),
        &["hide hidden files", "sembunyikan file tersembunyi"]),
    (SysCmd::Show(Explorer::DesktopIcons, true),
        &["show desktop icons", "tampilkan ikon desktop"]),
    (SysCmd::Show(Explorer::DesktopIcons, false),
        &["hide desktop icons", "sembunyikan ikon desktop"]),
    (SysCmd::SwapMouse(true),
        &["swap mouse buttons", "left handed mouse", "tukar tombol mouse"]),
    (SysCmd::SwapMouse(false),
        &["restore mouse buttons", "right handed mouse", "kembalikan tombol mouse"]),
    (SysCmd::Wallpaper(None), &["restore wallpaper", "kembalikan wallpaper"]),
    (SysCmd::Layout(true),
        &["next keyboard layout", "switch keyboard layout", "ganti layout keyboard"]),
    (SysCmd::Layout(false), &["previous keyboard layout", "layout keyboard sebelumnya"]),
    (SysCmd::Display(Display::Rotate(0)),
        &["rotate screen landscape", "layar lanskap"]),
    (SysCmd::Display(Display::Rotate(90)), &["rotate screen portrait", "layar potret"]),
    (SysCmd::Display(Display::Rotate(180)), &["rotate screen upside down"]),
    (SysCmd::Display(Display::Rotate(270)), &["rotate screen portrait flipped"]),
    (SysCmd::Projection(0), &["pc screen only", "layar pc saja"]),
    (SysCmd::Projection(1), &["duplicate display", "duplicate screen", "duplikat layar"]),
    (SysCmd::Projection(2), &["extend display", "extend screen", "perluas layar"]),
    (SysCmd::Projection(3), &["second screen only", "layar kedua saja"]),
    (SysCmd::KeepDisplay(true),
        &["keep display settings", "keep display changes", "simpan pengaturan layar"]),
    (SysCmd::KeepDisplay(false),
        &["revert display settings", "revert display", "kembalikan pengaturan layar"]),
    (SysCmd::PowerMode(0),
        &["power mode best efficiency", "power mode best power efficiency", "power saving mode", "mode hemat daya"]),
    (SysCmd::PowerMode(1), &["power mode balanced", "balanced power mode", "mode daya seimbang"]),
    (SysCmd::PowerMode(2),
        &["power mode best performance", "best performance mode", "mode performa terbaik"]),
    (SysCmd::PowerPlan(0), &["power plan power saver", "rencana daya hemat"]),
    (SysCmd::PowerPlan(1), &["power plan balanced", "rencana daya seimbang"]),
    (SysCmd::PowerPlan(2), &["power plan high performance", "rencana daya performa tinggi"]),
    (SysCmd::Manual(Manual::Accent), &["change accent color", "ganti warna aksen"]),
    (SysCmd::Manual(Manual::TextSize), &["change text size", "ubah ukuran teks"]),
    (SysCmd::Manual(Manual::Scale), &["change display scale", "ubah skala layar"]),
    (SysCmd::Manual(Manual::Focus),
        &["start focus session", "stop focus session", "mulai sesi fokus"]),
    (SysCmd::Power(Power::Sleep),
        &["sleep", "sleep the computer", "put the computer to sleep", "sleep mode", "tidurkan komputer", "tidurkan laptop"]),
    (SysCmd::Power(Power::ShutDown),
        &["shut down", "shutdown", "shut down the computer", "shut down my pc", "turn off the computer", "matikan komputer", "matikan laptop"]),
    (SysCmd::Power(Power::Restart),
        &["restart", "restart the computer", "restart my pc", "reboot", "restart komputer", "restart laptop", "mulai ulang komputer"]),
    (SysCmd::Power(Power::SignOut),
        &["sign out", "log off", "sign out of windows", "keluar akun"]),
    (SysCmd::Power(Power::EmptyBin),
        &["empty recycle bin", "empty the recycle bin", "empty trash", "kosongkan recycle bin", "kosongkan tempat sampah"]),
    (SysCmd::Media(Transport::Next),
        &["next song", "next track", "skip song", "skip this song", "lagu berikutnya", "lagu selanjutnya"]),
    (SysCmd::Media(Transport::Previous),
        &["previous song", "previous track", "last song", "lagu sebelumnya"]),
    (SysCmd::Media(Transport::Pause),
        &["pause music", "pause the music", "pause the song", "pause the video", "jeda lagu", "jeda musik"]),
    (SysCmd::Media(Transport::Play),
        &["resume music", "resume", "play music", "lanjutkan lagu", "putar musik"]),
    (SysCmd::StopAll,
        &["stop all media", "stop music", "stop the music", "pause everything", "hentikan semua media", "matikan musik"]),
    (SysCmd::Volume(100), &["max volume", "volume max", "volume penuh"]),
    (SysCmd::MicMute(true),
        &["mute mic", "mute the mic", "mute my mic", "mute microphone", "mute my microphone", "turn off mic", "turn off microphone", "bisukan mic", "bisukan mikrofon", "matikan mic", "matikan mikrofon"]),
    (SysCmd::MicMute(false),
        &["unmute mic", "unmute the mic", "unmute my mic", "unmute microphone", "unmute my microphone", "turn on mic", "turn on microphone", "nyalakan mic", "nyalakan mikrofon"]),
    (SysCmd::Info(Info::MicState), &["mic status", "is my mic muted", "status mic"]),
    (SysCmd::Info(Info::Battery),
        &["battery", "battery level", "how much battery", "baterai", "sisa baterai"]),
    (SysCmd::Info(Info::Disk),
        &["disk space", "free disk space", "how much disk space", "sisa penyimpanan", "sisa disk"]),
    (SysCmd::Info(Info::Ip), &["ip address", "my ip", "what is my ip", "alamat ip"]),
    (SysCmd::Info(Info::Time), &["what time is it", "current time", "jam berapa"]),
    (SysCmd::Info(Info::Date),
        &["what is the date", "what day is it", "today's date", "tanggal berapa", "hari apa"]),
    (SysCmd::Info(Info::Memory),
        &["memory usage", "top memory use", "what is using my memory", "pemakaian memori"]),
    (SysCmd::Info(Info::NowPlaying),
        &["what is playing", "what's playing", "what song is this", "lagu apa ini"]),
];

#[rustfmt::skip]
const SWITCHES: &[(Switch, &[&str])] = &[
    (Switch::WiFi, &["wifi", "wi-fi", "wi fi"]),
    (Switch::Bluetooth, &["bluetooth"]),
    (Switch::NightLight, &["night light", "nightlight", "lampu malam", "cahaya malam"]),
    (Switch::DoNotDisturb, &["do not disturb", "dnd", "jangan ganggu", "mode jangan ganggu"]),
    (Switch::Airplane, &["airplane mode", "flight mode", "mode pesawat"]),
    (Switch::Hotspot, &["hotspot", "mobile hotspot"]),
    (Switch::Transparency, &["transparency", "transparency effects", "transparansi"]),
    (Switch::Animations, &["animations", "animation effects", "animasi"]),
    (Switch::TaskbarAutoHide,
        &["taskbar auto hide", "taskbar auto-hide", "auto hide taskbar", "sembunyikan taskbar otomatis"]),
];

const ON: &[&str] = &[
    "turn on ",
    "switch on ",
    "enable ",
    "nyalakan ",
    "aktifkan ",
    "hidupkan ",
];
const OFF: &[&str] = &[
    "turn off ",
    "switch off ",
    "disable ",
    "matikan ",
    "nonaktifkan ",
];

/// "turn on X", "turn X on", "X on" and the same for off.
fn on_off(text: &str) -> Option<(bool, &str)> {
    for (verbs, on) in [(ON, true), (OFF, false)] {
        if let Some(rest) = after(text, verbs) {
            return Some((on, rest.strip_prefix("the ").unwrap_or(rest)));
        }
    }
    let (rest, last) = text.rsplit_once(' ')?;
    let on = match last {
        "on" => true,
        "off" => false,
        _ => return None,
    };
    Some((on, after(rest, &["turn ", "switch "]).unwrap_or(rest)))
}

fn switch(text: &str) -> Option<SysCmd> {
    let (on, name) = on_off(text)?;
    if ["dark mode", "mode gelap"].contains(&name) {
        return Some(SysCmd::Dark(on));
    }
    if ["light mode", "mode terang"].contains(&name) {
        return Some(SysCmd::Dark(!on));
    }
    SWITCHES
        .iter()
        .find(|(_, names)| names.contains(&name))
        .or_else(|| {
            SWITCHES
                .iter()
                .find(|(_, names)| names.iter().any(|n| near(name, n)))
        })
        .map(|(s, _)| SysCmd::Switch(*s, on))
}

fn after<'a>(text: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    prefixes.iter().find_map(|p| text.strip_prefix(p))
}

/// "50", "to 50%" or "ke 50 persen", inside `range`.
fn amount(text: &str, range: std::ops::RangeInclusive<u16>) -> Option<u16> {
    let t = text.trim();
    let t = after(t, &["to ", "ke ", "at "]).unwrap_or(t);
    let t = [" percent", " persen", "%", " hz", " hertz"]
        .iter()
        .find_map(|s| t.strip_suffix(s))
        .unwrap_or(t);
    let words: Vec<&str> = t.split_whitespace().collect();
    t.parse()
        .ok()
        .or_else(|| crate::speech::number(&words)?.try_into().ok())
        .filter(|n| range.contains(n))
}

fn percent(text: &str) -> Option<u8> {
    amount(text, 0..=100).map(|n| n as u8)
}

fn values(text: &str) -> Option<SysCmd> {
    let brightness = [
        "set brightness ",
        "set the brightness ",
        "brightness ",
        "atur kecerahan ",
        "kecerahan ",
    ];
    if let Some(n) = after(text, &brightness).and_then(percent) {
        return Some(SysCmd::Brightness {
            value: n.into(),
            relative: false,
        });
    }
    let volume = ["set volume ", "set the volume ", "volume ", "atur volume "];
    if let Some(n) = after(text, &volume).and_then(percent) {
        return Some(SysCmd::Volume(n));
    }
    // "set spotify volume to 30", "spotify volume 30"
    let t = text.strip_prefix("set ").unwrap_or(text);
    if let Some((app, n)) = t.split_once(" volume ")
        && let Some(n) = percent(n)
        && !app.contains(' ')
    {
        return Some(SysCmd::AppVolume(app.to_string(), n));
    }
    let speed = ["set mouse speed ", "mouse speed ", "kecepatan mouse "];
    if let Some(n) = after(text, &speed).and_then(|r| amount(r, 1..=20)) {
        return Some(SysCmd::MouseSpeed(n as u8));
    }
    let resolution = [
        "set resolution ",
        "set screen resolution ",
        "resolution ",
        "ubah resolusi ",
        "resolusi ",
    ];
    if let Some(r) = after(text, &resolution) {
        let r = after(r, &["to ", "ke "]).unwrap_or(r).replace(" by ", "x");
        let (w, h) = r.split_once('x')?;
        let (w, h) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
        return Some(SysCmd::Display(Display::Resolution(w, h)));
    }
    let refresh = ["set refresh rate ", "refresh rate ", "ubah refresh rate "];
    if let Some(n) = after(text, &refresh).and_then(|r| amount(r, 23..=500)) {
        return Some(SysCmd::Display(Display::Refresh(n.into())));
    }
    for (words, screen) in [
        (["sleep after ", "set sleep to ", "tidur setelah "], false),
        (
            [
                "screen off after ",
                "turn off screen after ",
                "layar mati setelah ",
            ],
            true,
        ),
    ] {
        if let Some(r) = after(text, &words) {
            let n = [" minutes", " minute", " menit"]
                .iter()
                .find_map(|s| r.strip_suffix(s));
            let minutes = match n {
                Some(n) => amount(n, 1..=600)?,
                None if r == "never" => 0,
                None => return None,
            };
            return Some(SysCmd::Timeout { screen, minutes });
        }
    }
    if ["never sleep", "jangan tidur"].contains(&text) {
        return Some(SysCmd::Timeout {
            screen: false,
            minutes: 0,
        });
    }
    let wallpaper = [
        "set wallpaper to ",
        "set the wallpaper to ",
        "change wallpaper to ",
        "ganti wallpaper ke ",
    ];
    if let Some(name) = after(text, &wallpaper) {
        return Some(SysCmd::Wallpaper(Some(name.to_string())));
    }
    let forward = ["skip forward ", "forward ", "fast forward ", "maju "];
    let back = ["skip back ", "rewind ", "go back ", "mundur "];
    for (words, sign) in [(&forward, 1), (&back, -1)] {
        let secs = after(text, words).and_then(|r| {
            let (n, unit) = r.split_once(' ')?;
            ["seconds", "second", "detik"]
                .contains(&unit)
                .then(|| n.parse::<u16>().ok())?
        });
        if let Some(n) = secs {
            return Some(SysCmd::Seek(sign * i32::from(n)));
        }
    }
    for (words, mute) in [
        (["mute ", "bisukan "], true),
        (["unmute ", "suarakan "], false),
    ] {
        if let Some(app) = after(text, &words)
            && !app.contains(' ')
        {
            return Some(SysCmd::AppMute(app.to_string(), mute));
        }
    }
    let out = [
        "switch output to ",
        "switch audio to ",
        "change output to ",
        "switch speaker to ",
        "ganti output ke ",
        "ganti speaker ke ",
    ];
    let mic = [
        "switch mic to ",
        "switch microphone to ",
        "change mic to ",
        "change microphone to ",
        "ganti mic ke ",
        "ganti mikrofon ke ",
    ];
    for (words, is_mic) in [(&out, false), (&mic, true)] {
        if let Some(name) = after(text, words) {
            return Some(SysCmd::Device(is_mic, name.to_string()));
        }
    }
    let query = after(text, &["search spotify for "]).or_else(|| {
        let rest = after(text, &["play ", "putar ", "cari "])?;
        rest.strip_suffix(" on spotify")
            .or_else(|| rest.strip_suffix(" di spotify"))
    });
    query
        .filter(|q| !q.is_empty())
        .map(|q| SysCmd::Spotify(q.to_string()))
}

/// `text` is lowercase without end punctuation or polite words.
pub(crate) fn parse(text: &str) -> Option<SysCmd> {
    let fixed = PHRASES
        .iter()
        .find(|(_, p)| p.contains(&text))
        .map(|(c, _)| c.clone());
    if let Some(c) = fixed.or_else(|| switch(text)).or_else(|| values(text)) {
        return Some(c);
    }
    // One typo, and only when a single command fits. Power actions need the exact words.
    let mut hits = PHRASES.iter().filter(|(c, p)| {
        !matches!(c, SysCmd::Power(_)) && p.iter().any(|p| near(text, p) && same_sense(text, p))
    });
    let first = hits.next()?;
    hits.next().is_none().then(|| first.0.clone())
}

/// "unmute" and "mute" are one typo apart but mean the opposite.
fn same_sense(a: &str, b: &str) -> bool {
    a.starts_with("un") == b.starts_with("un")
}

/// "play X on youtube" opens the results page, like "search youtube for X".
pub(crate) fn youtube_query(text: &str) -> Option<&str> {
    let rest = after(text, &["play ", "putar "])?;
    rest.strip_suffix(" on youtube")
        .or_else(|| rest.strip_suffix(" di youtube"))
}

impl SysCmd {
    /// These ask for a yes every time, also in autonomous mode.
    pub fn needs_yes(&self) -> bool {
        matches!(self, SysCmd::Power(_))
    }

    /// False for commands that only read.
    pub fn changes(&self) -> bool {
        !matches!(self, SysCmd::Info(_))
    }

    /// A phrase that `parse` reads back.
    pub fn line(&self) -> String {
        if let Some((_, p)) = PHRASES.iter().find(|(c, _)| c == self) {
            return p[0].to_string();
        }
        match self {
            SysCmd::Switch(s, on) => {
                let name = SWITCHES.iter().find(|x| x.0 == *s).map_or("", |x| x.1[0]);
                format!("turn {} {name}", if *on { "on" } else { "off" })
            }
            SysCmd::Brightness { value, .. } => format!("brightness {value}"),
            SysCmd::MouseSpeed(n) => format!("mouse speed {n}"),
            SysCmd::Wallpaper(Some(n)) => format!("set wallpaper to {n}"),
            SysCmd::Display(Display::Resolution(w, h)) => format!("resolution {w}x{h}"),
            SysCmd::Display(Display::Refresh(n)) => format!("refresh rate {n}"),
            SysCmd::Timeout { screen, minutes } => {
                let what = if *screen {
                    "screen off after"
                } else {
                    "sleep after"
                };
                match minutes {
                    0 => format!("{what} never"),
                    n => format!("{what} {n} minutes"),
                }
            }
            SysCmd::Volume(n) => format!("volume {n}"),
            SysCmd::AppVolume(a, n) => format!("{a} volume {n}"),
            SysCmd::AppMute(a, m) => format!("{} {a}", if *m { "mute" } else { "unmute" }),
            SysCmd::Device(false, n) => format!("switch output to {n}"),
            SysCmd::Device(true, n) => format!("switch mic to {n}"),
            SysCmd::Seek(s) if *s < 0 => format!("rewind {} seconds", -s),
            SysCmd::Seek(s) => format!("skip forward {s} seconds"),
            SysCmd::Spotify(q) => format!("search spotify for {q}"),
            // every other value has a row in PHRASES
            _ => String::new(),
        }
    }
}

/// The computer. `WinPc` is the real one.
pub trait Pc {
    fn run(&self, cmd: &SysCmd) -> DResult<String>;
}

pub struct WinPc;

fn err(e: glint_win::Error) -> String {
    e.message()
}

fn said(r: glint_win::Result<()>, text: impl Into<String>) -> DResult<String> {
    r.map(|()| text.into()).map_err(err)
}

fn on_word(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// A display change goes back by itself unless the user keeps it.
fn trial(r: glint_win::Result<()>) -> DResult<String> {
    let s = sys_settings::KEEP_SECONDS;
    said(
        r,
        format!(
            "Display changed. Say \"keep display settings\" within {s} seconds, or it goes back."
        ),
    )
}

impl Pc for WinPc {
    fn run(&self, cmd: &SysCmd) -> DResult<String> {
        match cmd {
            SysCmd::Dark(on) => said(
                sys_settings::set_dark(*on),
                if *on {
                    "Dark mode is on."
                } else {
                    "Light mode is on."
                },
            ),
            SysCmd::Brightness { value, relative } => sys_ops::brightness(*value, *relative)
                .map(|n| format!("Brightness is {n}%."))
                .map_err(err),
            SysCmd::Switch(s, on) => run_switch(*s, *on),
            SysCmd::TaskbarCenter(c) => said(sys_settings::taskbar_center(*c), "Taskbar moved."),
            SysCmd::Show(what, show) => {
                let name = match what {
                    Explorer::Extensions => "File extensions",
                    Explorer::HiddenFiles => "Hidden files",
                    Explorer::DesktopIcons => "Desktop icons",
                };
                let state = if *show { "shown" } else { "hidden" };
                said(
                    sys_settings::explorer_show(*what, *show),
                    format!("{name} are now {state}."),
                )
            }
            SysCmd::MouseSpeed(n) => said(
                sys_settings::mouse_speed(*n),
                format!("Mouse speed is {n} of 20."),
            ),
            SysCmd::SwapMouse(s) => said(
                sys_settings::swap_mouse(*s),
                if *s {
                    "The right button is now the main button."
                } else {
                    "The left button is the main button."
                },
            ),
            SysCmd::Wallpaper(name) => said(
                sys_settings::wallpaper(name.as_deref()),
                "Wallpaper changed.",
            ),
            SysCmd::Layout(next) => said(
                sys_settings::next_layout(*next),
                "Keyboard layout switched.",
            ),
            SysCmd::Display(d) => trial(sys_settings::display(*d)),
            SysCmd::Projection(p) => trial(sys_settings::projection(*p)),
            SysCmd::KeepDisplay(keep) => said(
                sys_settings::settle_display(*keep),
                if *keep {
                    "Display settings kept."
                } else {
                    "Display settings restored."
                },
            ),
            SysCmd::PowerMode(m) => said(sys_ops::power_mode(*m), "Power mode changed."),
            SysCmd::PowerPlan(p) => said(sys_settings::power_plan(*p), "Power plan changed."),
            SysCmd::Timeout { screen, minutes } => said(
                sys_settings::timeout(*screen, *minutes),
                format!("Done: {}.", cmd.line()),
            ),
            SysCmd::Manual(m) => {
                let (page, what) = match m {
                    Manual::Accent => ("ms-settings:personalization-colors", "the accent color"),
                    Manual::TextSize => ("ms-settings:easeofaccess-display", "the text size"),
                    Manual::Scale => ("ms-settings:display", "the display scale"),
                    Manual::Focus => ("ms-settings:quiethours", "a focus session"),
                };
                said(
                    glint_win::apps::launch_app(page),
                    format!("Windows gives apps no reliable way to set {what}. I opened the page."),
                )
            }
            SysCmd::Power(p) => {
                let r = match p {
                    Power::Sleep => sys_ops::sleep(),
                    Power::ShutDown => sys_ops::shut_down(),
                    Power::Restart => sys_ops::restart(),
                    Power::SignOut => sys_ops::sign_out(),
                    Power::EmptyBin => sys_ops::empty_recycle_bin(),
                };
                said(
                    r,
                    match p {
                        Power::EmptyBin => "The recycle bin is empty.",
                        _ => "Done.",
                    },
                )
            }
            SysCmd::Media(t) => said(
                sys_ops::media(*t),
                match t {
                    Transport::Play => "Playing.",
                    Transport::Pause => "Paused.",
                    Transport::Next => "Next track.",
                    Transport::Previous => "Previous track.",
                },
            ),
            SysCmd::StopAll => sys_ops::stop_all_media()
                .map(|n| format!("Paused {n} media apps."))
                .map_err(err),
            SysCmd::Seek(s) => said(sys_ops::seek(*s), "Moved."),
            SysCmd::Volume(n) => said(sys_audio::set_volume(*n), format!("Volume is {n}%.")),
            SysCmd::AppVolume(app, n) => said(
                sys_audio::app_volume(app, Some(*n), None),
                format!("{app} volume is {n}%."),
            ),
            SysCmd::AppMute(app, m) => said(
                sys_audio::app_volume(app, None, Some(*m)),
                format!("{app} is {}.", if *m { "muted" } else { "unmuted" }),
            ),
            SysCmd::Device(mic, name) => sys_audio::set_default_device(*mic, name)
                .map(|full| format!("Now using {full}."))
                .map_err(err),
            SysCmd::MicMute(m) => mic_text(sys_audio::mic_mute(Some(*m))),
            SysCmd::Spotify(q) => said(
                sys_ops::spotify_search(q),
                format!("Spotify shows the results for {q}. Press play there."),
            ),
            SysCmd::Info(i) => match i {
                Info::Battery => sys_ops::battery().map_err(err),
                Info::Disk => sys_ops::disk_space().map_err(err),
                Info::Ip => sys_ops::ip_address().map_err(err),
                Info::Time => Ok(sys_ops::now(false)),
                Info::Date => Ok(sys_ops::now(true)),
                Info::Memory => sys_ops::top_memory().map_err(err),
                Info::NowPlaying => sys_ops::now_playing().map_err(err),
                Info::MicState => mic_text(sys_audio::mic_mute(None)),
            },
        }
    }
}

fn run_switch(s: Switch, on: bool) -> DResult<String> {
    let text = |name: &str| format!("{name} is {}.", on_word(on));
    // No public call exists for the Settings pages below, so use their switch.
    let page = |label, page, names: &[&str]| settings_toggle(label, page, names, on);
    match s {
        Switch::WiFi => said(sys_ops::set_radio(false, on), text("Wi-Fi")),
        Switch::Bluetooth => said(sys_ops::set_radio(true, on), text("Bluetooth")),
        Switch::Transparency => said(sys_settings::set_transparency(on), text("Transparency")),
        Switch::Animations => said(sys_settings::animations(on), text("Animation")),
        Switch::TaskbarAutoHide => said(
            sys_settings::taskbar_autohide(on),
            text("Taskbar auto-hide"),
        ),
        Switch::NightLight => page(
            "Night light",
            "ms-settings:display",
            &["night light", "lampu malam", "cahaya malam"],
        ),
        Switch::DoNotDisturb => page(
            "Do not disturb",
            "ms-settings:notifications",
            &["do not disturb", "jangan ganggu"],
        ),
        Switch::Airplane => page(
            "Airplane mode",
            "ms-settings:network-airplanemode",
            &["airplane mode", "mode pesawat"],
        ),
        Switch::Hotspot => page(
            "Mobile hotspot",
            "ms-settings:network-mobilehotspot",
            &["mobile hotspot", "hotspot seluler"],
        ),
    }
}

fn mic_text(muted: glint_win::Result<bool>) -> DResult<String> {
    let muted = muted.map_err(err)?;
    Ok(format!(
        "Microphone is {}.",
        if muted { "MUTED" } else { "ON" }
    ))
}

/// Flip a switch only when needed, then read it again and report what is true.
fn set_switch(
    label: &str,
    on: bool,
    mut read: impl FnMut() -> Option<bool>,
    flip: impl FnOnce() -> DResult<()>,
) -> DResult<String> {
    let word = on_word(on);
    let Some(now) = read() else {
        return Err(format!(
            "I opened Settings but found no {label} switch. Nothing changed."
        ));
    };
    if now == on {
        return Ok(format!("{label} is already {word}."));
    }
    flip()?;
    if read() == Some(on) {
        Ok(format!("{label} is {word}."))
    } else {
        Err(format!(
            "I pressed the {label} switch, but it did not change."
        ))
    }
}

/// Open a Settings page and work its switch by UI Automation name.
fn settings_toggle(label: &str, page: &str, names: &[&str], on: bool) -> DResult<String> {
    use glint_win::{apps, uia};
    apps::launch_app(page).map_err(err)?;
    let auto = std::cell::RefCell::new(uia::Uia::new().map_err(err)?);
    let id = std::cell::Cell::new(None);
    // the switch state, only when the front window is Settings
    let find = || {
        let w = apps::foreground()?;
        if !["settings", "pengaturan", "setelan"].contains(&w.title.to_lowercase().as_str()) {
            return None;
        }
        let nodes = auto.borrow_mut().snapshot(w.hwnd).ok()?;
        let (i, state) = nodes.into_iter().find_map(|n| {
            let name = n.name.to_lowercase();
            names
                .iter()
                .any(|x| name.starts_with(x))
                .then_some((n.id, n.selected?))
        })?;
        id.set(Some(i));
        Some(state)
    };
    for _ in 0..25 {
        std::thread::sleep(std::time::Duration::from_millis(200));
        if find().is_some() {
            break;
        }
    }
    set_switch(label, on, find, || {
        let i = id.get().ok_or("The switch is gone.")?;
        auto.borrow().invoke(i).map_err(err)?;
        std::thread::sleep(std::time::Duration::from_millis(700));
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{Command, parse, parse_chain, parse_step};
    use crate::desktop::mock::MockDesktop;

    fn sys(line: &str) -> Option<SysCmd> {
        match parse(line)? {
            Command::System(s) => Some(s),
            _ => None,
        }
    }

    #[test]
    fn every_phrase_parses() {
        for (cmd, list) in PHRASES {
            for p in *list {
                assert_eq!(sys(p), Some(cmd.clone()), "{p}");
            }
        }
        for (s, names) in SWITCHES {
            for n in *names {
                for on in [true, false] {
                    let c = SysCmd::Switch(*s, on);
                    assert_eq!(sys(&c.line()), Some(c.clone()), "{}", c.line());
                    let p = format!("turn {n} {}", on_word(on));
                    assert_eq!(sys(&p), Some(c), "{p}");
                }
            }
        }
    }

    #[test]
    fn values_and_typos() {
        use SysCmd::*;
        for (line, want) in [
            ("Turn off dark mode, please.", Dark(false)),
            ("matikan mode gelap dong", Dark(false)),
            ("turn on blutooth", Switch(super::Switch::Bluetooth, true)),
            (
                "nyalakan mode pesawat",
                Switch(super::Switch::Airplane, true),
            ),
            (
                "set brightness to 40%",
                Brightness {
                    value: 40,
                    relative: false,
                },
            ),
            ("set the volume to 30 percent", Volume(30)),
            ("atur volume ke 55", Volume(55)),
            ("set spotify volume to 20", AppVolume("spotify".into(), 20)),
            ("mute chrome", AppMute("chrome".into(), true)),
            ("unmute spotify", AppMute("spotify".into(), false)),
            (
                "switch output to headphones",
                Device(false, "headphones".into()),
            ),
            ("ganti mic ke usb", Device(true, "usb".into())),
            ("skip forward 30 seconds", Seek(30)),
            ("mundur 10 detik", Seek(-10)),
            (
                "play blinding lights on spotify",
                Spotify("blinding lights".into()),
            ),
            ("lagu berikutny", Media(Transport::Next)),
            ("memory usge", Info(super::Info::Memory)),
            ("set mouse speed to 12", MouseSpeed(12)),
            (
                "set resolution to 1920 by 1080",
                Display(super::Display::Resolution(1920, 1080)),
            ),
            ("refresh rate 144 hz", Display(super::Display::Refresh(144))),
            (
                "sleep after 30 minutes",
                Timeout {
                    screen: false,
                    minutes: 30,
                },
            ),
            (
                "screen off after never",
                Timeout {
                    screen: true,
                    minutes: 0,
                },
            ),
            ("set wallpaper to beach", Wallpaper(Some("beach".into()))),
        ] {
            assert_eq!(sys(line), Some(want.clone()), "{line}");
            assert_eq!(sys(&want.line()), Some(want.clone()), "{}", want.line());
        }
        assert_eq!(
            parse("play lofi on youtube"),
            parse("search youtube for lofi")
        );
        // older commands keep their meaning, and near words stay out
        assert_eq!(parse("mute"), Some(Command::Press("volumemute".into())));
        assert_eq!(parse("pause"), Some(Command::Press("playpause".into())));
        for no in [
            "shut dwon",
            "restore",
            "turn on the lights",
            "volume 200",
            "open wifi settings and turn it off",
            "shut down the meeting",
        ] {
            assert_eq!(sys(no), None, "{no}");
        }
    }

    #[test]
    fn power_actions_stay_alone_and_ask() {
        for p in ["shut down", "restart", "sign out", "sleep", "empty trash"] {
            let c = parse(p).unwrap();
            assert!(c.always_asks(), "{p}");
            assert_eq!(parse_step(&c.to_line().unwrap()), Some(c));
        }
        assert!(!parse("dark mode").unwrap().always_asks());
        assert_eq!(parse_chain("shut down then open chrome", &|_| false), None);
        assert_eq!(
            parse_chain("turn off wifi and dark mode", &|_| false)
                .unwrap()
                .len(),
            2
        );
    }

    #[tokio::test]
    async fn runs_on_the_fake_desktop() {
        let d = MockDesktop::default();
        let c = parse("shut down").unwrap();
        crate::agent::run_local(&c, &d, 0).await.unwrap();
        assert_eq!(d.calls(), ["system shut down"]);
    }

    #[test]
    fn switch_is_checked_after_the_press() {
        let states = |mut v: Vec<bool>| move || Some(v.remove(0));
        let ok = || Ok(());
        assert_eq!(
            set_switch("X", true, states(vec![false, true]), ok).unwrap(),
            "X is on."
        );
        assert_eq!(
            set_switch("X", true, states(vec![true]), || panic!("no press")).unwrap(),
            "X is already on."
        );
        assert!(set_switch("X", false, states(vec![true, true]), ok).is_err());
        assert!(set_switch("X", false, || None, ok).is_err());
    }
}
