//! Local commands. They run without the AI. `parse` returns None when the text needs the AI.
use crate::desktop::Dir;

/// What a click, point or label aims at.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Name(String),
    /// Badge number, starting at 1.
    Number(u32),
    /// Position on a 0 to 1000 grid.
    Pos(i32, i32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Screenshot,
    /// Rectangle on a 0 to 1000 grid: x, y, w, h.
    Zoom {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    },
    Point(Target),
    Click(Target),
    DoubleClick(Target),
    RightClick(Target),
    Type(String),
    Press(String),
    Scroll {
        dir: Dir,
        amount: i32,
    },
    Open(String),
    OpenUrl(String),
    Wait(u64),
    Label(String),
    ShowNumbers,
    HideNumbers,
    ExpectSelected(String),
    Record(bool),
}

pub const DEFAULT_SCROLL: i32 = 3;

impl Command {
    /// True for commands that change something on the computer.
    pub fn is_input(&self) -> bool {
        matches!(
            self,
            Command::Click(_)
                | Command::DoubleClick(_)
                | Command::RightClick(_)
                | Command::Type(_)
                | Command::Press(_)
                | Command::Open(_)
                | Command::OpenUrl(_)
                | Command::Record(true)
        )
    }

    pub fn target(&self) -> Option<&Target> {
        match self {
            Command::Point(t)
            | Command::Click(t)
            | Command::DoubleClick(t)
            | Command::RightClick(t) => Some(t),
            _ => None,
        }
    }

    /// Text form that `parse_step` reads back. None for steps a workflow cannot replay.
    pub fn to_line(&self) -> Option<String> {
        Some(match self {
            Command::Click(Target::Name(n)) => format!("click {n}"),
            Command::Click(Target::Number(n)) => format!("click {n}"),
            Command::Type(t) if !t.contains('\n') => format!("type {t}"),
            Command::Press(k) => format!("press {k}"),
            Command::Scroll { dir, amount } => format!("scroll {} {amount}", dir.as_str()),
            Command::Open(a) => format!("open {a}"),
            Command::OpenUrl(u) => format!("open browser {u}"),
            Command::Wait(ms) => format!("wait {ms}"),
            Command::ExpectSelected(n) => format!("expect selected {n}"),
            _ => return None,
        })
    }
}

/// Lowercase, no end punctuation, no polite prefix.
fn spoken(input: &str) -> String {
    let mut s = input.trim().to_ascii_lowercase();
    while s.ends_with(['.', '!', '?']) {
        s.pop();
    }
    let mut s = s.trim().to_string();
    for p in [
        "hey glint, ",
        "hey glint ",
        "glint, ",
        "please ",
        "can you ",
        "could you ",
    ] {
        if let Some(rest) = s.strip_prefix(p) {
            s = rest.to_string();
        }
    }
    if let Some(rest) = s
        .strip_suffix(", please")
        .or_else(|| s.strip_suffix(" please"))
    {
        s = rest.to_string();
    }
    s.trim().to_string()
}

/// Text after `prefix`, keeping the case of the original. Prefix must be lowercase ASCII.
fn rest_of<'a>(original: &'a str, prefix: &str) -> Option<&'a str> {
    let o = original.trim();
    let head = o.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        let r = o[prefix.len()..].trim();
        (!r.is_empty()).then_some(r)
    } else {
        None
    }
}

fn parse_open(text: &str) -> Option<Command> {
    let mut name = text
        .strip_prefix("open ")
        .or_else(|| text.strip_prefix("buka "))?
        .trim();
    for p in ["up ", "the ", "my "] {
        name = name.strip_prefix(p).unwrap_or(name);
    }
    for s in [" app", " folder"] {
        name = name.strip_suffix(s).unwrap_or(name);
    }
    // A long sentence is a task for the AI, not an app name.
    let words = name.split_whitespace().count();
    let sentence = [
        " and ", " then ", " to ", " with ", " dan ", " lalu ", " ke ",
    ]
    .iter()
    .any(|w| name.contains(w));
    (words > 0 && words <= 3 && !sentence).then(|| Command::Open(name.to_string()))
}

/// Fixed phrases, English and Indonesian, and the key each one presses.
const KEYS: &[(&[&str], &str)] = &[
    (
        &["close window", "close the window", "tutup", "tutup jendela"],
        "alt+f4",
    ),
    (
        &[
            "minimize",
            "minimize window",
            "perkecil",
            "perkecil jendela",
        ],
        "minimizewindow",
    ),
    (
        &[
            "maximize",
            "maximize window",
            "perbesar",
            "perbesar jendela",
        ],
        "meta+up",
    ),
    (
        &["switch window", "ganti jendela", "pindah jendela"],
        "alt+tab",
    ),
    (
        &["new tab", "open new tab", "tab baru", "buka tab baru"],
        "ctrl+t",
    ),
    (&["close tab", "tutup tab"], "ctrl+w"),
    (&["back", "go back", "kembali"], "alt+left"),
    (&["forward", "go forward", "maju"], "alt+right"),
    (&["refresh", "reload", "muat ulang"], "f5"),
    (&["copy", "salin"], "ctrl+c"),
    (&["paste", "tempel"], "ctrl+v"),
    (&["undo", "urungkan"], "ctrl+z"),
    (&["save", "simpan"], "ctrl+s"),
    (&["select all", "pilih semua"], "ctrl+a"),
    (
        &["volume up", "naikkan volume", "keraskan volume"],
        "volumeup",
    ),
    (
        &["volume down", "turunkan volume", "kecilkan volume"],
        "volumedown",
    ),
    (&["mute", "unmute", "bisukan"], "volumemute"),
    (
        &["play", "pause", "play or pause", "putar", "jeda"],
        "playpause",
    ),
    (
        &["lock screen", "lock the screen", "kunci layar"],
        "lockscreen",
    ),
    (&["page up"], "pageup"),
    (&["page down"], "pagedown"),
    (
        &["scroll to top", "scroll to the top", "gulir ke paling atas"],
        "ctrl+home",
    ),
    (
        &[
            "scroll to bottom",
            "scroll to the bottom",
            "gulir ke paling bawah",
        ],
        "ctrl+end",
    ),
];

/// "gulir ke bawah" reads as "scroll down".
fn indonesian_scroll(text: &str) -> Option<String> {
    let rest = text.strip_prefix("gulir")?.trim();
    let rest = rest.strip_prefix("ke ").unwrap_or(rest);
    let (dir, tail) = rest.split_once(' ').unwrap_or((rest, ""));
    let dir = match dir {
        "" | "bawah" => "down",
        "atas" => "up",
        "kiri" => "left",
        "kanan" => "right",
        _ => return None,
    };
    Some(format!("scroll {dir} {tail}").trim_end().to_string())
}

/// An https address for "go to example.com". None when the text is not clearly a web address.
fn address(text: &str) -> Option<String> {
    const TLDS: [&str; 10] = [
        "com", "org", "net", "id", "io", "dev", "ai", "app", "co", "edu",
    ];
    let text = text.trim_end_matches(['.', '!', '?']);
    if text.contains(char::is_whitespace) || text.contains('@') {
        return None;
    }
    if text.starts_with("https://") || text.starts_with("http://") {
        return Some(text.to_string());
    }
    let host = text.split(['/', '?', '#']).next()?;
    let (name, tld) = host.rsplit_once('.')?;
    (!name.is_empty() && TLDS.contains(&tld.to_ascii_lowercase().as_str()))
        .then(|| format!("https://{text}"))
}

fn web_search(query: &str) -> Command {
    let mut url = String::from("https://www.google.com/search?q=");
    for b in query.trim_end_matches(['.', '!', '?']).bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                url.push(b as char)
            }
            b' ' => url.push('+'),
            _ => url.push_str(&format!("%{b:02X}")),
        }
    }
    Command::OpenUrl(url)
}

/// Web search and "go to" forms. They keep the case of the input.
fn parse_web(input: &str) -> Option<Command> {
    let query = [
        "search the web for ",
        "search google for ",
        "web search ",
        "search for ",
        "google ",
        "cari di google ",
        "cari di internet ",
        "cari ",
    ]
    .iter()
    .find_map(|p| rest_of(input, p));
    if let Some(q) = query {
        // More than a query is a task for the AI.
        let lower = format!(" {} ", q.to_lowercase());
        let task = [" and ", " then ", " dan ", " lalu "]
            .iter()
            .any(|w| lower.contains(w));
        return (!task).then(|| web_search(q));
    }
    ["go to ", "buka "]
        .iter()
        .find_map(|p| rest_of(input, p))
        .and_then(address)
        .map(Command::OpenUrl)
}

/// Local commands the bar accepts.
pub fn parse(input: &str) -> Option<Command> {
    let mut text = spoken(input);
    if let Some((_, key)) = KEYS.iter().find(|(p, _)| p.contains(&text.as_str())) {
        return Some(Command::Press(key.to_string()));
    }
    if let Some(s) = indonesian_scroll(&text) {
        text = s;
    }
    if matches!(
        text.as_str(),
        "screenshot"
            | "take a screenshot"
            | "take screenshot"
            | "ambil screenshot"
            | "tangkap layar"
    ) {
        return Some(Command::Screenshot);
    }
    if let Some(c) = parse_web(input) {
        return Some(c);
    }
    if text == "show numbers" || text == "show number" {
        return Some(Command::ShowNumbers);
    }
    if text == "hide numbers" || text == "hide number" {
        return Some(Command::HideNumbers);
    }
    if let Some(a) = ["record screen ", "screen record "]
        .iter()
        .find_map(|p| text.strip_prefix(p))
    {
        return match a {
            "start" => Some(Command::Record(true)),
            "stop" => Some(Command::Record(false)),
            _ => None,
        };
    }
    match text.as_str() {
        "start recording" => return Some(Command::Record(true)),
        "stop recording" => return Some(Command::Record(false)),
        _ => {}
    }
    if let Some(a) = text.strip_prefix("scroll ") {
        let mut it = a.split_whitespace();
        let dir = Dir::parse(it.next()?)?;
        let amount = match it.next() {
            None => DEFAULT_SCROLL,
            Some(n) => n.parse::<i32>().ok().filter(|n| (1..=50).contains(n))?,
        };
        return it
            .next()
            .is_none()
            .then_some(Command::Scroll { dir, amount });
    }
    if let Some(n) = text
        .strip_prefix("click ")
        .or_else(|| text.strip_prefix("klik "))
    {
        return n
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|n| *n > 0)
            .map(|n| Command::Click(Target::Number(n)));
    }
    if let Some(url) = rest_of(input, "open browser ") {
        let url = url.trim_end_matches(['.', '!', '?']);
        return url
            .starts_with("https://")
            .then(|| Command::OpenUrl(url.to_string()));
    }
    if let Some(n) = rest_of(input, "expect selected ") {
        return Some(Command::ExpectSelected(n.to_string()));
    }
    if let Some(l) = rest_of(input, "label ") {
        return Some(Command::Label(l.to_string()));
    }
    parse_open(&text)
}

/// Like `parse`, plus the lines a saved workflow holds: click NAME, type TEXT, press KEY, wait MS.
pub fn parse_step(line: &str) -> Option<Command> {
    if let Some(c) = parse(line) {
        return Some(c);
    }
    if let Some(t) = rest_of(line, "type ") {
        return Some(Command::Type(t.to_string()));
    }
    if let Some(n) = rest_of(line, "click ") {
        return Some(Command::Click(Target::Name(n.to_string())));
    }
    let text = spoken(line);
    if let Some(k) = text.strip_prefix("press ") {
        return Some(Command::Press(k.trim().replace(' ', "")));
    }
    let ms = text.strip_prefix("wait ")?.trim().parse::<u64>().ok()?;
    Some(Command::Wait(ms.min(30_000)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_commands() {
        assert_eq!(
            parse("Scroll down 5."),
            Some(Command::Scroll {
                dir: Dir::Down,
                amount: 5
            })
        );
        assert_eq!(
            parse("scroll up"),
            Some(Command::Scroll {
                dir: Dir::Up,
                amount: DEFAULT_SCROLL
            })
        );
        assert_eq!(parse("scroll sideways"), None);
        assert_eq!(parse("take a screenshot"), Some(Command::Screenshot));
        assert_eq!(parse("click 12"), Some(Command::Click(Target::Number(12))));
        assert_eq!(parse("show numbers"), Some(Command::ShowNumbers));
        assert_eq!(parse("record screen stop"), Some(Command::Record(false)));
        assert_eq!(
            parse("Label Save button"),
            Some(Command::Label("Save button".into()))
        );
        assert_eq!(
            parse("expect selected Home"),
            Some(Command::ExpectSelected("Home".into()))
        );
    }

    #[test]
    fn built_ins() {
        let press = |k: &str| Some(Command::Press(k.into()));
        for (keys, key) in KEYS {
            for phrase in *keys {
                assert_eq!(parse(phrase), press(key), "{phrase}");
            }
        }
        assert_eq!(parse("Please close the window."), press("alt+f4"));
        assert_eq!(parse("close the deal"), None);
        let url = |u: &str| Some(Command::OpenUrl(u.into()));
        assert_eq!(
            parse("google Rust & C++?"),
            url("https://www.google.com/search?q=Rust+%26+C%2B%2B")
        );
        assert_eq!(
            parse("cari resep nasi"),
            url("https://www.google.com/search?q=resep+nasi")
        );
        assert_eq!(parse("search for cats"), parse("cari cats"));
        assert!(parse("search for cats").is_some());
        assert_eq!(parse("cari email lalu hapus"), None);
        assert_eq!(parse("go to Example.com/A"), url("https://Example.com/A"));
        assert_eq!(parse("buka google.com"), url("https://google.com"));
        assert_eq!(parse("go to the next page"), None);
        assert_eq!(
            parse("buka kalkulator"),
            Some(Command::Open("kalkulator".into()))
        );
        assert_eq!(parse("klik 3"), Some(Command::Click(Target::Number(3))));
        let scroll = |dir, amount| Some(Command::Scroll { dir, amount });
        assert_eq!(parse("gulir ke bawah"), scroll(Dir::Down, DEFAULT_SCROLL));
        assert_eq!(parse("gulir atas 5"), scroll(Dir::Up, 5));
        assert_eq!(parse("gulir"), scroll(Dir::Down, DEFAULT_SCROLL));
    }

    #[test]
    fn open_rules() {
        assert_eq!(
            parse("open the calculator app"),
            Some(Command::Open("calculator".into()))
        );
        assert_eq!(
            parse("please open Chrome"),
            Some(Command::Open("chrome".into()))
        );
        assert_eq!(parse("open the report and email it to Sam"), None);
        assert_eq!(
            parse("open browser https://Example.com/A"),
            Some(Command::OpenUrl("https://Example.com/A".into()))
        );
        assert_eq!(parse("open browser example.com"), None);
        assert_eq!(parse("write a poem"), None);
    }

    #[test]
    fn workflow_lines_round_trip() {
        for c in [
            Command::Click(Target::Name("Save".into())),
            Command::Type("Hello World".into()),
            Command::Press("ctrl+l".into()),
            Command::Scroll {
                dir: Dir::Left,
                amount: 2,
            },
            Command::Wait(500),
            Command::ExpectSelected("Home".into()),
        ] {
            assert_eq!(parse_step(&c.to_line().unwrap()), Some(c));
        }
    }
}
