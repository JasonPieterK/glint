//! Local commands. They run without the AI. `parse` returns None when the text needs the AI.
use crate::desktop::Dir;
use crate::speech::{clean, math, number, question, unpolite};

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
    /// An address in the browser the user named.
    OpenIn(String, String),
    /// A line from the model that runs after a click, and what it says it does. See `free.rs`.
    PowerShell(String, String),
    /// An instant command of `cmd_system`.
    System(crate::cmd_system::SysCmd),
    Wait(u64),
    Label(String),
    ShowNumbers,
    HideNumbers,
    ExpectSelected(String),
    Record(bool),
    Window(crate::cmd_window::WinCmd),
}

pub const DEFAULT_SCROLL: i32 = 3;
/// Wheel notches that reach the top or the bottom. The wheel never moves a text caret.
pub const SCROLL_END: i32 = 5000;
// shortcut: the wheel does not know the page length, so "halfway" is a fixed distance. Use the
// UI Automation scroll percent when a page needs the true middle.
const SCROLL_HALF: i32 = 10;
const HALFWAY: [&str; 6] = [
    "scroll halfway",
    "scroll half way",
    "scroll down halfway",
    "scroll to the middle",
    "scroll to halfway",
    "gulir ke tengah",
];

const ENDS: [(Dir, &str, &[&str]); 2] = [
    (
        Dir::Up,
        "scroll top",
        &["scroll to top", "scroll to the top", "gulir ke paling atas"],
    ),
    (
        Dir::Down,
        "scroll bottom",
        &[
            "scroll to bottom",
            "scroll to the bottom",
            "gulir ke paling bawah",
        ],
    ),
];

impl Command {
    /// True for commands that change something on the computer.
    pub fn is_input(&self) -> bool {
        if let Command::System(s) = self {
            return s.changes();
        }
        matches!(
            self,
            Command::Click(_)
                | Command::DoubleClick(_)
                | Command::RightClick(_)
                | Command::Type(_)
                | Command::Press(_)
                | Command::Open(_)
                | Command::OpenUrl(_)
                | Command::OpenIn(..)
                | Command::PowerShell(..)
                | Command::Record(true)
                | Command::Window(_)
        )
    }

    /// True for commands that ask for a yes in every mode.
    pub fn always_asks(&self) -> bool {
        matches!(self, Command::System(s) if s.needs_yes())
            || matches!(self, Command::Window(w) if w.always_ask())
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
            Command::Click(t) => format!("click {}", aim_line(t)),
            Command::DoubleClick(t) => format!("double_click {}", aim_line(t)),
            Command::RightClick(t) => format!("right_click {}", aim_line(t)),
            Command::Type(t) => format!("type {t}"),
            Command::Press(k) => format!("press {k}"),
            Command::Scroll { dir, amount } => match ENDS.iter().find(|e| e.0 == *dir) {
                Some(e) if *amount == SCROLL_END => e.1.to_string(),
                _ => format!("scroll {} {amount}", dir.as_str()),
            },
            Command::Open(a) => format!("open {a}"),
            Command::OpenUrl(u) => format!("open browser {u}"),
            Command::OpenIn(b, u) => format!("open browser {u} in {b}"),
            Command::System(s) => s.line(),
            Command::Wait(ms) => format!("wait {ms}"),
            Command::ExpectSelected(n) => format!("expect selected {n}"),
            Command::Record(on) => format!("record screen {}", if *on { "start" } else { "stop" }),
            _ => return None,
        })
    }
}

fn aim_line(t: &Target) -> String {
    match t {
        Target::Name(n) => n.clone(),
        Target::Number(n) => n.to_string(),
        Target::Pos(x, y) => format!("at {x},{y}"),
    }
}

/// Reads `aim_line` back.
fn parse_aim(text: &str) -> Target {
    let grid = |n: &str| n.parse().ok().filter(|n| (0..=1000).contains(n));
    let pos = text
        .strip_prefix("at ")
        .and_then(|p| p.split_once(','))
        .and_then(|(x, y)| Some(Target::Pos(grid(x)?, grid(y)?)));
    match (pos, text.parse()) {
        (Some(p), _) => p,
        (None, Ok(n)) if n > 0 => Target::Number(n),
        _ => Target::Name(text.to_string()),
    }
}

/// Remove polite words from the end, in any order.
fn strip_tails<'a>(mut s: &'a str, tails: &[&str]) -> &'a str {
    while let Some(rest) = tails.iter().find_map(|t| s.strip_suffix(t)) {
        s = rest.trim_end_matches([',', '.', '!', '?', ' ']);
    }
    s
}

/// Lowercase, no end punctuation, no polite words.
pub(crate) fn spoken(input: &str) -> String {
    let s = clean(input).to_ascii_lowercase();
    let mut s = s.trim_end_matches(['.', '!', '?', ',', ';']).trim();
    let tails = [
        " please",
        " pls",
        " plz",
        " for me",
        " thanks",
        " thank you",
        " dong",
        " ya",
        " deh",
        " aja",
        " now",
        " right now",
        " sekarang",
        // a sentence cut off after the join
        " and",
        " then",
        " dan",
        " lalu",
        " terus",
    ];
    s = strip_tails(s, &tails);
    s.trim().to_string()
}

/// Everything after "open" or "buka", with no length limit. The caller must match it
/// against a full Start menu name, because long names look like sentences.
pub fn open_name(input: &str) -> Option<String> {
    let text = spoken(input);
    let name = text
        .strip_prefix("open ")
        .or_else(|| text.strip_prefix("buka "))?
        .trim();
    let name = name.strip_prefix("the ").unwrap_or(name);
    (!name.is_empty()).then(|| name.to_string())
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
    name = crate::catalog::common_typo(name).unwrap_or(name);
    // A long sentence is a task for the AI, not an app name.
    let words = name.split_whitespace().count();
    let sentence = [
        " and ",
        " then ",
        " to ",
        " with ",
        " dan ",
        " lalu ",
        " terus ",
        " kemudian ",
        " ke ",
    ]
    .iter()
    .any(|w| name.contains(w));
    // Vendor names are long, for example "microsoft visual studio installer".
    let vendor = ["microsoft ", "windows ", "google ", "adobe "]
        .iter()
        .any(|v| name.starts_with(v));
    let sentence = sentence || name.contains([',', ';']);
    // "open the pricing page" is a place in the front window. `local` still finds an app
    // that has such a name.
    let place = words > 1
        && [" page", " section", " tab", " menu", " panel"]
            .iter()
            .any(|w| name.ends_with(w))
        || ["halaman ", "tab ", "menu ", "bagian "]
            .iter()
            .any(|w| name.starts_with(w));
    (words > 0 && (words <= 3 || vendor && words <= 5) && !sentence && !place)
        .then(|| Command::Open(name.to_string()))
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
    (&["show desktop", "tampilkan desktop"], "meta+d"),
    (
        &[
            "task view",
            "open task view",
            "show task view",
            "buka tampilan tugas",
        ],
        "meta+tab",
    ),
    (&["back", "go back", "kembali"], "alt+left"),
    (&["forward", "go forward", "maju"], "alt+right"),
    (&["refresh", "reload", "muat ulang"], "f5"),
    (&["copy", "salin"], "ctrl+c"),
    (&["paste", "tempel"], "ctrl+v"),
    (&["undo", "urungkan"], "ctrl+z"),
    (&["save", "simpan"], "ctrl+s"),
    (&["select all", "pilih semua"], "ctrl+a"),
    (
        &[
            "volume up",
            "volum up",
            "turn up the volume",
            "turn the volume up",
            "turn volume up",
            "naikkan volume",
            "keraskan volume",
            "keraskan suara",
        ],
        "volumeup",
    ),
    (
        &[
            "volume down",
            "volum down",
            "turn down the volume",
            "turn the volume down",
            "turn volume down",
            "turunkan volume",
            "kecilkan volume",
            "kecilkan suara",
        ],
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
    (
        &["reopen closed tab", "buka lagi tab yang ditutup"],
        "ctrl+shift+t",
    ),
    (&["next tab", "tab berikutnya"], "ctrl+tab"),
    (&["previous tab", "tab sebelumnya"], "ctrl+shift+tab"),
    (&["new window", "jendela baru"], "ctrl+n"),
    (&["find on page", "cari di halaman ini"], "ctrl+f"),
    (&["address bar", "bilah alamat"], "ctrl+l"),
    (&["redo"], "ctrl+y"),
    (&["cut", "potong"], "ctrl+x"),
    (&["full screen", "layar penuh"], "f11"),
    (&["page down"], "pagedown"),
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

fn url_with(base: &str, query: &str) -> Command {
    let mut url = String::from(base);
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

/// Browsers a user can name, and the program the shell starts for each.
pub(crate) const BROWSERS: &[(&str, &str)] = &[
    ("google chrome", "chrome.exe"),
    ("chrome", "chrome.exe"),
    ("microsoft edge", "msedge.exe"),
    ("edge", "msedge.exe"),
    ("firefox", "firefox.exe"),
    ("brave", "brave.exe"),
];

/// The browser a goal says to use: "open chrome", "in edge". A bare "brave" or "edge" is a word.
pub(crate) fn named_browser(goal: &str) -> Option<&'static str> {
    let spaced = format!(
        " {} ",
        clean(goal).to_lowercase().replace([',', '.', ';'], " ")
    );
    BROWSERS
        .iter()
        .find(|b| {
            ["open", "buka", "go to", "in", "on", "di", "use", "pakai"]
                .iter()
                .any(|v| spaced.contains(&format!(" {v} {} ", b.0)))
        })
        .map(|b| b.0)
}

/// (name, home page, search address). Sites that people name without ".com".
const SITES: &[(&str, &str, &str)] = &[
    (
        "youtube",
        "https://www.youtube.com",
        "https://www.youtube.com/results?search_query=",
    ),
    (
        "google",
        "https://www.google.com",
        "https://www.google.com/search?q=",
    ),
    (
        "wikipedia",
        "https://www.wikipedia.org",
        "https://en.wikipedia.org/w/index.php?search=",
    ),
    (
        "github",
        "https://github.com",
        "https://github.com/search?q=",
    ),
    (
        "google maps",
        "https://maps.google.com",
        "https://www.google.com/maps/search/",
    ),
    (
        "gmail",
        "https://mail.google.com",
        "https://mail.google.com/mail/u/0/#search/",
    ),
];

/// The home page or a search of a site above. Such an address carries nothing to a stranger.
pub(crate) fn is_known_site(url: &str) -> bool {
    SITES
        .iter()
        .any(|(_, home, search)| url.trim_end_matches('/') == *home || url.starts_with(search))
}

/// "search SITE for Q", "search Q on SITE", "cari Q di SITE", "open SITE and search for Q".
/// Gives the query in its own case and the search address of the site.
fn site_search(input: &str) -> Option<(&str, &'static str)> {
    // same byte length as the input, so an index in one fits the other
    let lower = input.to_ascii_lowercase();
    let end = lower.trim_end_matches(['.', '!', '?', ' ']).len();
    let (input, lower) = (&input[..end], &lower[..end]);
    SITES.iter().find_map(|&(site, _, search)| {
        let before = [
            format!("search {site} for "),
            format!("open {site} and search for "),
            format!("open {site} and search "),
            format!("buka {site} lalu cari "),
            format!("buka {site} dan cari "),
        ];
        if let Some(p) = before.iter().find(|p| lower.starts_with(p.as_str())) {
            return Some((&input[p.len()..], search));
        }
        let start = ["search for ", "search ", "cari "]
            .iter()
            .find(|p| lower.starts_with(**p))?
            .len();
        let tail = [" on ", " di "]
            .iter()
            .map(|p| format!("{p}{site}"))
            .find(|t| lower.ends_with(t.as_str()))?;
        Some((input.get(start..end - tail.len())?, search))
    })
}

fn search_url(base: &str, query: &str) -> Option<Command> {
    // More than a query is a task for the AI.
    let lower = format!(" {} ", query.to_lowercase().replace([',', ';'], " "));
    let task = [
        " and ",
        " then ",
        " dan ",
        " lalu ",
        " terus ",
        " kemudian ",
        // the program in front has it, not the web
        " on this ",
        " in this ",
        " on the page ",
        " halaman ini ",
        " di sini ",
    ]
    .iter()
    .any(|w| lower.contains(w))
        // "di toko ini", "di daftar ini"
        || lower.contains(" di ") && lower.ends_with(" ini ");
    let q = query.trim_end_matches(['.', '!', '?', ' ']);
    let q = strip_tails(q, &[" please", " pls", " plz", " dong"]);
    (!task && !q.is_empty()).then(|| url_with(base, q))
}

/// Web search and "go to" forms. They keep the case of the input.
fn parse_web(input: &str) -> Option<Command> {
    let input = unpolite(input);
    // "search for x in chrome"
    let low = input.to_ascii_lowercase();
    let low = low.trim_end_matches(['.', '!', '?', ' ']);
    for (name, _) in BROWSERS {
        let tail = [" in ", " on ", " di "]
            .iter()
            .map(|p| format!("{p}{name}"))
            .find(|t| low.ends_with(t.as_str()));
        if let Some(tail) = tail
            && let Some(Command::OpenUrl(url)) = parse_web(&input[..low.len() - tail.len()])
        {
            return Some(Command::OpenIn(name.to_string(), url));
        }
    }
    if let Some((q, base)) = site_search(input) {
        return search_url(base, q);
    }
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
        return search_url("https://www.google.com/search?q=", q);
    }
    // Whisper can glue the verb: "OpenApple.com". The case keeps "openai.com" and "OpenAI.com".
    let glued = input.strip_prefix("Open").filter(|r| {
        let mut c = r.chars();
        c.next().is_some_and(|c| c.is_ascii_uppercase())
            && c.next().is_some_and(|c| c.is_ascii_lowercase())
    });
    ["go to ", "go into ", "enter ", "visit ", "buka ", "open "]
        .iter()
        .find_map(|p| rest_of(input, p))
        .map(|a| rest_of(a, "the ").unwrap_or(a))
        .or(glued)
        // "open the website agoda", "go to youtube"
        .map(|a| {
            let named = ["website ", "web site ", "site ", "situs "];
            named.iter().find_map(|p| rest_of(a, p)).unwrap_or(a)
        })
        // "google.com dong": the shell would run "google.com" as a DOS program
        .map(|a| {
            strip_tails(
                a.trim_end_matches(['.', '!', '?', ' ']),
                &[
                    " please", " pls", " plz", " dong", " ya", " for me", " thanks",
                ],
            )
        })
        .and_then(|a| address(a).or_else(|| (!input_opens(input)).then(|| home(a))?))
        .map(Command::OpenUrl)
}

/// "open X" can mean an app with the name of a site: `local` decides that with the app list.
fn input_opens(input: &str) -> bool {
    ["open ", "buka "]
        .iter()
        .any(|p| rest_of(input, p).is_some())
}

/// The home page of a site that people name without ".com".
fn home(name: &str) -> Option<String> {
    let site = SITES.iter().find(|s| s.0.eq_ignore_ascii_case(name))?;
    Some(site.1.to_string())
}

/// The site of a home page: "https://youtube.com" and "https://www.youtube.com/" are the same.
fn site_of(url: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    fn bare(u: &str) -> &str {
        let u = u.trim_end_matches('/').trim_start_matches("https://");
        u.trim_start_matches("www.")
    }
    SITES.iter().find(|s| bare(s.1) == bare(url))
}

/// "go to youtube, then search for x": the search belongs to the site that opened before it.
/// None when that site is not in `SITES`: a web search would leave the page the user named.
fn join_site(cmds: Vec<Command>) -> Option<Vec<Command>> {
    const WEB: &str = "https://www.google.com/search?q=";
    let mut out: Vec<Command> = Vec::new();
    for cmd in cmds {
        if let (Some(Command::OpenUrl(page)), Command::OpenUrl(next)) = (out.last(), &cmd) {
            let site = site_of(page);
            let url = match (site, next.strip_prefix(WEB)) {
                (Some(s), Some(q)) => Some(format!("{}{q}", s.2)),
                (Some(s), None) if next.starts_with(s.2) => Some(next.clone()),
                (None, Some(_)) if !is_known_site(page) => return None,
                _ => None,
            };
            if let Some(url) = url {
                out.pop();
                out.push(Command::OpenUrl(url));
                continue;
            }
        }
        out.push(cmd);
    }
    Some(out)
}

/// The text after "type" or "ketik".
fn type_body(input: &str) -> Option<&str> {
    let input = unpolite(input);
    ["type ", "ketik "].iter().find_map(|p| rest_of(input, p))
}

/// What "type X" types, and the commands that follow it. Only a quoted text can be followed.
/// None for line breaks and tabs: they act as keys.
fn typed(input: &str) -> Option<(&str, &str)> {
    let body = type_body(input)?;
    if body.contains(char::is_control) {
        return None;
    }
    let end = |c: char| c.is_whitespace() || ",;.!?".contains(c);
    for (open, close) in [('"', '"'), ('\'', '\''), ('“', '”'), ('‘', '’')] {
        let Some(inner) = body.strip_prefix(open) else {
            continue;
        };
        let closed = inner
            .char_indices()
            .find(|&(i, c)| c == close && inner[i + c.len_utf8()..].chars().next().is_none_or(end));
        if let Some((i, c)) = closed {
            let after = inner[i + c.len_utf8()..].trim_start_matches(end);
            if after.is_empty() || after.split(end).next().is_some_and(is_join) {
                return Some((&inner[..i], after));
            }
        }
    }
    Some((body, ""))
}

/// The text ends with the place that it goes to.
fn names_field(text: &str) -> bool {
    let low = text.to_lowercase();
    let last = [" field", " box", " textbox"];
    let place = [" in the ", " into the ", " in ", " into "];
    last.iter().any(|w| low.ends_with(w)) && place.iter().any(|w| low.contains(w))
        || low
            .rsplit_once(" di ")
            .is_some_and(|(_, p)| p.starts_with("kolom ") || p.starts_with("kotak "))
}

/// Local commands the bar accepts.
pub fn parse(input: &str) -> Option<Command> {
    let input = clean(input);
    let input = input.as_str();
    // A message to a person is not one command: see `parse_message`.
    if parse_message(input).is_some() {
        return None;
    }
    // Before everything else: the typed text is never read as a command.
    if type_body(input).is_some() {
        return typed(input)
            .filter(|(text, after)| !text.is_empty() && after.is_empty())
            // "type X in the Y field" names the field, so X alone is the text
            .filter(|(text, _)| input.ends_with(['"', '\'', '”', '’']) || !names_field(text))
            .map(|(text, _)| Command::Type(text.to_string()));
    }
    let mut text = spoken(input);
    if let Some((_, key)) = KEYS.iter().find(|(p, _)| p.contains(&text.as_str())) {
        return Some(Command::Press(key.to_string()));
    }
    if let Some(c) = crate::cmd_system::parse(&text) {
        return Some(Command::System(c));
    }
    if let Some(q) = crate::cmd_system::youtube_query(&text) {
        return search_url("https://www.youtube.com/results?search_query=", q);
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
    // the browser, not a web search for "chrome"
    if text == "google chrome" {
        return Some(Command::Open(text));
    }
    if let Some(c) = parse_web(input) {
        return Some(c);
    }
    // "open the website agoda": without an address, a web search finds it
    if let Some(site) = [
        "open the website ",
        "open website ",
        "go to the website ",
        "buka situs ",
    ]
    .iter()
    .find_map(|p| rest_of(input, p))
    {
        return search_url("https://www.google.com/search?q=", site);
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
    if let Some(e) = ENDS
        .iter()
        .find(|e| e.1 == text || e.2.contains(&text.as_str()))
    {
        return Some(Command::Scroll {
            dir: e.0,
            amount: SCROLL_END,
        });
    }
    if HALFWAY.contains(&text.as_str()) {
        return Some(Command::Scroll {
            dir: Dir::Down,
            amount: SCROLL_HALF,
        });
    }
    if let Some(a) = text.strip_prefix("scroll ") {
        let mut it = a.split_whitespace();
        let dir = Dir::parse(it.next()?)?;
        let rest: Vec<&str> = it.collect();
        let amount = match rest.as_slice() {
            [] => DEFAULT_SCROLL,
            n => i32::try_from(number(n)?)
                .ok()
                .filter(|n| (1..=50).contains(n))?,
        };
        return Some(Command::Scroll { dir, amount });
    }
    if let Some(n) = text
        .strip_prefix("click ")
        .or_else(|| text.strip_prefix("klik "))
    {
        let words: Vec<&str> = n.split_whitespace().collect();
        return number(&words)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n > 0)
            .map(|n| Command::Click(Target::Number(n)));
    }
    if let Some(url) = rest_of(input, "open browser ") {
        let url = url.trim_end_matches(['.', '!', '?']);
        let (url, browser) = match url.split_once(" in ") {
            Some((url, b)) => (url, Some(BROWSERS.iter().find(|x| x.0 == b)?.0)),
            None => (url, None),
        };
        return url.starts_with("https://").then(|| match browser {
            Some(b) => Command::OpenIn(b.to_string(), url.to_string()),
            None => Command::OpenUrl(url.to_string()),
        });
    }
    if let Some(n) = rest_of(input, "expect selected ") {
        return Some(Command::ExpectSelected(n.to_string()));
    }
    if let Some(l) = rest_of(input, "label ") {
        return Some(Command::Label(l.to_string()));
    }
    if let Some(target) =
        crate::catalog::lookup(&text).or_else(|| crate::catalog::lookup_near(&text))
    {
        return Some(Command::Open(target));
    }
    if let Some(b) = text.strip_prefix("go to ")
        && BROWSERS.iter().any(|x| x.0 == b)
    {
        return Some(Command::Open(b.to_string()));
    }
    parse_open(&text)
}

/// `parse`, plus full Start menu names that look like a sentence or lose a word in it.
/// An installed app also wins over a typo correction.
pub fn local(input: &str, is_app: &dyn Fn(&str) -> bool) -> Option<Command> {
    // before `parse`: it reads some of these as a web search or an app name
    if let Some(w) = crate::cmd_window::parse(&spoken(input), is_app) {
        return Some(Command::Window(w));
    }
    let cmd = parse(input);
    // "start" and "jalankan" open only an app that surely exists
    if cmd.is_none()
        && let text = spoken(input)
        && let Some(name) = ["start ", "jalankan "]
            .iter()
            .find_map(|p| text.strip_prefix(p))
        && is_app(name)
    {
        return Some(Command::Open(name.to_string()));
    }
    // an app such as "paint.net" wins over the web address
    if matches!(cmd, None | Some(Command::Open(_) | Command::OpenUrl(_)))
        && crate::catalog::lookup(&spoken(input)).is_none()
        && let Some(name) = open_name(input)
        && is_app(&name)
    {
        return Some(Command::Open(name));
    }
    if let Some(Command::Open(name)) = &cmd
        && let Some(site) = SITES.iter().find(|s| s.0 == name)
        && !is_app(name)
    {
        return Some(Command::OpenUrl(site.1.to_string()));
    }
    cmd
}

/// Words that join two commands.
const JOINS: [&str; 6] = ["and", "then", "lalu", "terus", "kemudian", "dan"];
pub const MAX_CHAIN: usize = 4;

fn is_join(w: &str) -> bool {
    let w = w.trim_matches([',', ';', '.']).to_ascii_lowercase();
    w.is_empty() || JOINS.contains(&w.as_str())
}

/// Words of a chain. "chrome,then" is two words.
fn chain_words(input: &str) -> Vec<&str> {
    let mut words = Vec::new();
    for mut w in input.split_whitespace() {
        while let Some((i, _)) = w.match_indices([',', ';']).find(|&(i, _)| {
            let next = w[i + 1..].split([',', ';']).next().unwrap_or("");
            !next.is_empty() && is_join(next)
        }) {
            words.push(&w[..=i]);
            w = &w[i + 1..];
        }
        words.push(w);
    }
    words
}

/// Two to four commands joined by "and", "then", "lalu" and so on. None unless every part is a
/// built-in command. The longest part wins, so names that contain "and" stay whole.
/// An unquoted "type X" takes the rest of the line, so it is always the last step.
pub fn parse_chain(input: &str, is_app: &dyn Fn(&str) -> bool) -> Option<Vec<Command>> {
    if local(input, is_app).is_some() || parse_message(input).is_some() {
        return None;
    }
    let words = chain_words(input);
    let at = |s: &str| s.as_ptr() as usize - input.as_ptr() as usize;
    let is_type = |w: &str| w.eq_ignore_ascii_case("type") || w.eq_ignore_ascii_case("ketik");
    // "open chrome, search for x": a comma ends a command too
    let ends = |w: &str| w.ends_with([',', ';']);
    // A long text is a task for the AI. Typed text does not count.
    if words.iter().position(|w| is_type(w)).unwrap_or(words.len()) > 40 {
        return None;
    }
    let (mut out, mut start) = (Vec::new(), 0);
    while start < words.len() {
        if out.len() == MAX_CHAIN {
            return None;
        }
        let rest = &input[at(words[start])..];
        let calculator = out.iter().any(is_calculator);
        // the rest of the line is one sum: "find the cube root of 765"
        let sum = question(rest)
            .or_else(|| question(rest.strip_prefix("cari ")?))
            .filter(|_| calculator);
        if let Some(sum) = sum {
            out.push(Command::Type(sum.keys));
            break;
        }
        if type_body(rest).is_some() {
            let (text, after) = typed(rest).filter(|(t, _)| !t.is_empty())?;
            // a calculator takes keys, not words
            let keys = math(text).filter(|_| calculator).map(|s| s.keys);
            out.push(Command::Type(keys.unwrap_or_else(|| text.to_string())));
            if after.is_empty() {
                break;
            }
            let next = at(after);
            start = words.iter().position(|w| at(w) >= next)?;
        } else {
            // a part never reaches into the text of a later "type"
            let limit = (start + 1..words.len())
                .find(|&i| is_type(words[i]) && (is_join(words[i - 1]) || ends(words[i - 1])))
                .unwrap_or(words.len());
            let (end, cmd) = (start + 1..=limit).rev().find_map(|end| {
                // "open paint and" is not a name: the join belongs to the gap.
                let cut = end == words.len()
                    || is_join(words[end])
                    || ends(words[end - 1])
                    // speech drops the join: "go to example.com scroll halfway"
                    || ["scroll", "gulir"].iter().any(|s| words[end].eq_ignore_ascii_case(s))
                        && address(words[end - 1]).is_some();
                if !cut || is_join(words[end - 1]) {
                    return None;
                }
                let part = words[start..end].join(" ");
                local(part.trim_end_matches([',', ';']), is_app).map(|c| (end, c))
            })?;
            out.push(cmd);
            start = end;
        }
        while start < words.len() && is_join(words[start]) {
            start += 1;
        }
    }
    // a power action is never one step of a longer line
    if out.len() < 2 || out.iter().any(Command::always_asks) {
        return None;
    }
    let mut out = join_site(out)?;
    // "open chrome and search for x": the address goes to that browser, not the default one
    let mut i = 0;
    while i + 1 < out.len() {
        if let (Command::Open(b), Command::OpenUrl(u)) = (&out[i], &out[i + 1])
            && BROWSERS.iter().any(|x| x.0 == b)
        {
            out[i] = Command::OpenIn(b.clone(), u.clone());
            out.remove(i + 1);
        }
        i += 1;
    }
    Some(out)
}

fn is_calculator(c: &Command) -> bool {
    matches!(c, Command::Open(n) if ["calculator", "kalkulator", "calc"].contains(&n.as_str()))
}

/// "open paint and draw a circle": the leading app launch and what is left for the model. Only
/// for an app that surely exists.
pub fn parse_lead<'a>(input: &'a str, is_app: &dyn Fn(&str) -> bool) -> Option<(Command, &'a str)> {
    let words = chain_words(input);
    let at = |s: &str| s.as_ptr() as usize - input.as_ptr() as usize;
    (1..words.len()).rev().find_map(|end| {
        let cut = is_join(words[end]) || words[end - 1].ends_with([',', ';']);
        if !cut || is_join(words[end - 1]) {
            return None;
        }
        let part = words[..end].join(" ");
        let cmd = local(part.trim_end_matches([',', ';']), is_app)?;
        // an address in the words of the user is as sure as an installed app
        let known = matches!(&cmd, Command::OpenUrl(u) if !u.contains('?'))
            || matches!(&cmd, Command::Open(n) if is_app(n) || crate::catalog::is_common(n));
        let next = words[end..].iter().find(|w| !is_join(w))?;
        known.then(|| (cmd, &input[at(next)..]))
    })
}

/// Text for one person in a chat app. It is typed and never sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    /// None: the chat app that is in front.
    pub app: Option<String>,
    pub to: String,
    pub text: String,
}

const CHAT_APPS: [&str; 2] = ["whatsapp", "telegram"];

/// "open WhatsApp and type to NAME: TEXT", "ketik ke NAME: TEXT".
pub fn parse_message(input: &str) -> Option<Message> {
    let input = clean(input);
    // same byte length, so an index in one fits the other
    let low = input.to_ascii_lowercase();
    let (app, start) = if low.starts_with("type ") || low.starts_with("ketik ") {
        (None, 0)
    } else {
        let head = ["open ", "buka "].iter().find(|p| low.starts_with(**p))?;
        let at = [" type ", " ketik "]
            .iter()
            .filter_map(|v| low.find(v))
            .min()?;
        let mut app = low.get(head.len()..at)?.trim();
        for join in [" and", " then", " lalu", " dan", " terus", ","] {
            app = app.strip_suffix(join).unwrap_or(app).trim();
        }
        (Some(*CHAT_APPS.iter().find(|a| **a == app)?), at + 1)
    };
    let (_verb, rest) = input[start..].split_once(' ')?;
    let rest = ["to ", "ke ", "kepada "]
        .iter()
        .find_map(|p| rest_of(rest, p))?;
    // Without a chat app a comma is normal text, for example "to be, or not to be".
    let marks: &[char] = if app.is_some() { &[':', ','] } else { &[':'] };
    let (to, text) = rest.split_once(marks)?;
    let (to, text) = (to.trim(), text.trim());
    // a line break would press Enter and send
    let bad = to.is_empty()
        || to.split_whitespace().count() > 4
        || text.is_empty()
        || text.contains(char::is_control);
    (!bad).then(|| Message {
        app: app.map(String::from),
        to: to.to_string(),
        text: text.to_string(),
    })
}

/// First words that make a spoken line an order to Glint.
const ACTIONS: &[&str] = &[
    "open",
    "buka",
    "click",
    "klik",
    "press",
    "tekan",
    "type",
    "ketik",
    "write",
    "tulis",
    "scroll",
    "gulir",
    "search",
    "cari",
    "find",
    "go",
    "visit",
    "enter",
    "close",
    "tutup",
    "start",
    "run",
    "jalankan",
    "launch",
    "play",
    "putar",
    "pause",
    "turn",
    "nyalakan",
    "matikan",
    "set",
    "atur",
    "change",
    "ubah",
    "show",
    "tampilkan",
    "hide",
    "switch",
    "send",
    "kirim",
    "take",
    "ambil",
    "create",
    "buat",
    "make",
    "delete",
    "hapus",
    "select",
    "pilih",
    "copy",
    "paste",
    "save",
    "simpan",
    "move",
    "drag",
    "rename",
    "download",
    "install",
    "enable",
    "disable",
    "increase",
    "decrease",
    "lower",
    "raise",
    "mute",
    "unmute",
    "minimize",
    "maximize",
    "draw",
    "gambar",
    "check",
    "read",
    "watch",
    "wait",
    "remind",
];

/// The line starts with an action verb and says more, or with the wake word "Glint".
fn addressed(line: &str) -> bool {
    let words: Vec<String> = line
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let wake = |i: usize| words.get(i).is_some_and(|w| w == "glint");
    if wake(0) || wake(1) && ["hey", "hi", "ok", "okay", "oke", "halo"].contains(&&*words[0]) {
        return true;
    }
    let said = clean(line).to_lowercase();
    let mut said = said
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty());
    said.next().is_some_and(|w| ACTIONS.contains(&w)) && said.next().is_some()
}

/// Speech from an open microphone: a built-in command, or words clearly meant for Glint.
/// Anything else is talk in the room.
pub fn for_glint(line: &str, is_app: &dyn Fn(&str) -> bool) -> bool {
    local(line, is_app).is_some()
        || parse_chain(line, is_app).is_some()
        || parse_message(line).is_some()
        || addressed(line)
}

/// Like `parse`, plus the lines a saved workflow holds: click NAME, type TEXT, press KEY, wait MS.
pub fn parse_step(line: &str) -> Option<Command> {
    // saved text stays as it is, quotes, spaces and line breaks included
    if let Some(t) = line.strip_prefix("type ").filter(|t| !t.is_empty()) {
        return Some(Command::Type(t.to_string()));
    }
    if let Some(t) = rest_of(line, "double_click ") {
        return Some(Command::DoubleClick(parse_aim(t)));
    }
    if let Some(t) = rest_of(line, "right_click ") {
        return Some(Command::RightClick(parse_aim(t)));
    }
    if let Some(t @ Target::Pos(..)) = rest_of(line, "click ").map(parse_aim) {
        return Some(Command::Click(t));
    }
    if let Some(c) = parse(line) {
        return Some(c);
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
        assert_eq!(parse("cari resep nasi di halaman ini"), None);
        assert_eq!(parse("search for cats on this page"), None);
        assert_eq!(parse("cari sepatu merah di toko ini"), None);
        assert_eq!(parse("type a@b.com in the to field"), None);
        assert_eq!(
            parse("type hello in there"),
            Some(Command::Type("hello in there".into()))
        );
        assert_eq!(parse("go to Example.com/A"), url("https://Example.com/A"));
        assert_eq!(parse("buka google.com"), url("https://google.com"));
        assert_eq!(parse("buka google.com dong"), url("https://google.com"));
        assert_eq!(parse("open google.com"), url("https://google.com"));
        assert_eq!(
            local("open paint.net", &|n| n == "paint.net"),
            Some(Command::Open("paint.net".into()))
        );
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
    fn sites() {
        let url = |u: &str| Some(Command::OpenUrl(u.into()));
        let yt = url("https://www.youtube.com/results?search_query=Lofi+Beats");
        for p in [
            "search youtube for Lofi Beats",
            "search for Lofi Beats on YouTube.",
            "cari Lofi Beats di youtube",
            "open youtube and search for Lofi Beats",
        ] {
            assert_eq!(parse(p), yt, "{p}");
        }
        assert_eq!(parse("search youtube for jazz and play it"), None);
        let no = |_: &str| false;
        assert_eq!(local("open gmail", &no), url("https://mail.google.com"));
        assert_eq!(
            local("open youtube", &|_| true),
            Some(Command::Open("youtube".into()))
        );
    }

    #[test]
    fn saved_steps_read_back_the_same() {
        for c in [
            Command::Click(Target::Pos(512, 0)),
            Command::Click(Target::Name("Save as".into())),
            Command::DoubleClick(Target::Pos(1, 1000)),
            Command::DoubleClick(Target::Name("report.docx".into())),
            Command::RightClick(Target::Number(4)),
            Command::Type("one\ntwo \n".into()),
            Command::Record(true),
        ] {
            assert_eq!(parse_step(&c.to_line().unwrap()), Some(c));
        }
    }

    #[test]
    fn open_rules() {
        assert_eq!(parse("open the pricing page"), None);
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
        assert_eq!(parse("tolong bukakan paint dong"), parse("buka paint"));
        assert_eq!(
            parse("bisa tolong buka google.com"),
            parse("buka google.com")
        );
        assert_eq!(parse("open calculator for me"), parse("open calculator"));
        assert_eq!(
            parse("open the settings app"),
            Some(Command::Open("settings".into()))
        );
        assert_eq!(parse("open my downloads folder"), parse("open downloads"));
        assert_eq!(
            open_name("Please open Defragment and Optimize Drives").as_deref(),
            Some("defragment and optimize drives")
        );
        assert_eq!(parse("write a poem"), None);
    }

    #[test]
    fn catalog_phrases() {
        use crate::catalog::{SETTINGS, TOOLS};
        let open = |t: &str| Some(Command::Open(t.to_string()));
        let mut seen = std::collections::HashSet::new();
        for (page, names) in SETTINGS {
            let uri = format!("ms-settings:{page}");
            for n in *names {
                assert!(seen.insert(*n), "duplicate {n}");
                for p in [
                    format!("open {n} settings"),
                    format!("open settings {n}"),
                    format!("{n} settings"),
                    format!("buka pengaturan {n}"),
                ] {
                    assert_eq!(parse(&p), open(&uri), "{p}");
                    assert!(KEYS.iter().all(|(k, _)| !k.contains(&p.as_str())), "{p}");
                }
            }
        }
        let mut seen = std::collections::HashSet::new();
        for (target, names) in TOOLS {
            for n in *names {
                assert!(seen.insert(*n), "duplicate {n}");
                for p in [format!("open {n}"), format!("buka {n}")] {
                    assert_eq!(parse(&p), open(target), "{p}");
                    assert!(KEYS.iter().all(|(k, _)| !k.contains(&p.as_str())), "{p}");
                }
            }
            // A saved workflow line reads back.
            let c = Command::Open(target.to_string());
            assert_eq!(parse_step(&c.to_line().unwrap()), Some(c));
        }
    }

    #[test]
    fn catalog_steals_nothing() {
        let open = |t: &str| Some(Command::Open(t.to_string()));
        assert_eq!(parse("open settings"), open("settings"));
        assert_eq!(parse("buka pengaturan"), open("pengaturan"));
        assert_eq!(parse("open glint settings"), open("glint settings"));
        assert_eq!(
            parse("lock screen"),
            Some(Command::Press("lockscreen".into()))
        );
        assert_eq!(
            parse("cari pengaturan wifi"),
            parse("google pengaturan wifi")
        );
        assert_eq!(parse("click settings"), None);
        assert_eq!(parse("change my display settings"), None);
        assert_eq!(parse("open wifi settings and turn it off"), None);
        // Tool names need a verb.
        assert_eq!(parse("downloads"), None);
        assert_eq!(parse("run"), None);
        assert_eq!(
            parse("open microsoft visual studio installer"),
            open("microsoft visual studio installer")
        );
        assert_eq!(parse("open the last file i saved"), None);
    }

    #[test]
    fn chains() {
        let apps = |n: &str| n == "defragment and optimize drives";
        let chain = |s: &str| parse_chain(s, &apps);
        let open = |t: &str| Command::Open(t.into());
        let search = parse("search for apple.com").unwrap();
        let Command::OpenUrl(u) = search.clone() else {
            panic!("{search:?}")
        };
        let in_chrome = Command::OpenIn("chrome".into(), u);
        for text in [
            "open chrome and search for apple.com",
            "go to Chrome and search for apple.com",
        ] {
            assert_eq!(chain(text), Some(vec![in_chrome.clone()]), "{text}");
        }
        assert_eq!(
            parse("search for apple.com in chrome"),
            Some(in_chrome.clone())
        );
        assert_eq!(
            parse_step(&in_chrome.to_line().unwrap()),
            Some(in_chrome.clone())
        );
        assert_eq!(
            chain("Buka chrome lalu cari apple.com"),
            Some(vec![in_chrome])
        );
        assert_eq!(chain("open paint, then scroll down").unwrap().len(), 2);
        assert_eq!(chain("open paint, scroll down; copy").unwrap().len(), 3);
        assert_eq!(chain("open paint, type a, b").unwrap().len(), 2);
        assert_eq!(chain("open paint, then dance for me"), None);
        assert_eq!(
            chain("open defragment and optimize drives and then scroll down").unwrap()[0],
            open("defragment and optimize drives")
        );
        assert_eq!(
            chain("open paint terus scroll down kemudian copy dan paste")
                .unwrap()
                .len(),
            4
        );
        assert_eq!(
            chain("open paint and then copy"),
            chain("open paint then copy")
        );
        for no in [
            "open defragment and optimize drives",
            "open power and sleep settings",
            "shut down then open chrome",
            "open chrome and delete my files",
            "search for bed and breakfast",
            "cari email lalu hapus",
            "open the report and email it to Sam",
            "copy and paste and copy and paste and copy",
            "and then",
            "copy",
        ] {
            assert_eq!(chain(no), None, "{no}");
        }
    }

    #[test]
    fn comma_without_space_splits() {
        let steps = parse_chain("open chrome,then scroll down", &|_| false);
        assert_eq!(
            steps,
            parse_chain("open chrome, then scroll down", &|_| false)
        );
        assert_eq!(steps.unwrap()[0], Command::Open("chrome".into()));
    }

    #[test]
    fn type_is_literal() {
        let no = |_: &str| false;
        let ty = |t: &str| Command::Type(t.into());
        let open = Command::Open("notepad".into());
        assert_eq!(parse("type Hello World."), Some(ty("Hello World.")));
        assert_eq!(parse("tolong ketik halo dong"), Some(ty("halo dong")));
        assert_eq!(parse("type {{secret:pin}}"), Some(ty("{{secret:pin}}")));
        assert_eq!(
            parse("type delete and then send"),
            Some(ty("delete and then send"))
        );
        assert_eq!(parse("type \"a, then copy\""), Some(ty("a, then copy")));
        assert_eq!(parse("type don't stop"), Some(ty("don't stop")));
        assert_eq!(parse("type a\nb"), None);
        assert_eq!(
            parse_chain("open notepad then type hello", &no),
            Some(vec![open.clone(), ty("hello")])
        );
        assert_eq!(
            parse_chain("open notepad,then type copy and close window", &no),
            Some(vec![open.clone(), ty("copy and close window")])
        );
        assert_eq!(
            parse_chain("open notepad and type \"a and b\" then copy", &no),
            Some(vec![open, ty("a and b"), Command::Press("ctrl+c".into())])
        );
        assert_eq!(parse_chain("type \"a\" then delete my files", &no), None);
    }

    #[test]
    fn scroll_ends_use_the_wheel() {
        for (text, dir) in [
            ("scroll top", Dir::Up),
            ("scroll to the bottom", Dir::Down),
            ("gulir ke paling atas", Dir::Up),
        ] {
            let c = Command::Scroll {
                dir,
                amount: SCROLL_END,
            };
            assert_eq!(parse(text), Some(c.clone()), "{text}");
            assert_eq!(parse_step(&c.to_line().unwrap()), Some(c));
        }
    }

    #[test]
    fn typos() {
        let open = |t: &str| Some(Command::Open(t.into()));
        assert_eq!(parse("open calculater"), open("calculator"));
        assert_eq!(parse("open chrom"), open("chrome"));
        assert_eq!(parse("open task manger"), open("taskmgr.exe"));
        assert_eq!(
            parse("open blutooth settings"),
            open("ms-settings:bluetooth")
        );
        // short words, real words and installed apps keep their meaning
        assert_eq!(parse("open sword"), open("sword"));
        assert_eq!(parse("open pant"), open("pant"));
        assert_eq!(local("open chrom", &|n| n == "chrom"), open("chrom"));
        assert_eq!(parse("task manger"), None);
    }

    #[test]
    fn browser_named_in_a_goal() {
        assert_eq!(named_browser("open Chrome and do it"), Some("chrome"));
        assert_eq!(named_browser("search for cats in edge"), Some("edge"));
        assert_eq!(named_browser("search for brave heart"), None);
    }

    #[test]
    fn noisy_speech() {
        let open = |t: &str| Some(Command::Open(t.into()));
        for (text, app) in [
            ("opne chrmoe", "chrome"),
            ("ok now open chrome", "chrome"),
            ("um, can you please opne calcultor for me", "calculator"),
            ("tolong buak notepad dong", "notepad"),
            ("bukain kalkulator sekarang", "kalkulator"),
            ("launch spotfy", "spotify"),
            ("open chrome and", "chrome"),
        ] {
            assert_eq!(parse(text), open(app), "{text}");
        }
        assert_eq!(parse("klik lima"), Some(Command::Click(Target::Number(5))));
        assert_eq!(
            parse("scrol down three"),
            Some(Command::Scroll {
                dir: Dir::Down,
                amount: 3
            })
        );
        for no in ["oven the pizza", "buku resep", "ok", "open", "okay now"] {
            assert_eq!(parse(no), None, "{no}");
        }
    }

    #[test]
    fn compound_requests() {
        let no = |_: &str| false;
        for text in [
            "open calculator and type 12 times 8",
            "buka kalkulator lalu ketik 12 kali 8",
            "ok now opne calculator and calculate twelve times eight",
        ] {
            let chain = parse_chain(text, &no).unwrap();
            assert_eq!(chain[1], Command::Type("12*8=".into()), "{text}");
        }
        for text in [
            "Open calculator and find the cube root of 765.",
            "buka kalkulator lalu cari akar pangkat tiga dari 765",
        ] {
            let chain = parse_chain(text, &no).unwrap();
            let Command::Type(keys) = &chain[1] else {
                panic!("{text}: {chain:?}")
            };
            assert!(keys.starts_with("9.14577427"), "{keys}");
        }
        assert_eq!(
            parse_chain("open notepad and type 12 times 8", &no).unwrap()[1],
            Command::Type("12 times 8".into())
        );
        let paint = |n: &str| n == "paint";
        assert_eq!(
            parse_lead("open paint and draw a circle", &paint),
            Some((Command::Open("paint".into()), "draw a circle"))
        );
        assert_eq!(
            parse_lead("buka paint terus gambar lingkaran", &paint)
                .unwrap()
                .1,
            "gambar lingkaran"
        );
        assert_eq!(parse_lead("open the report and email it", &paint), None);
        assert_eq!(parse_lead("shut down then open paint", &paint), None);
    }

    #[test]
    fn room_talk_is_not_for_glint() {
        let no = |_: &str| false;
        for noise in [
            "Yes, this is the video. See you later",
            "Amen",
            "Kalau dia terbang, udah jahat itu juga",
            "You're going to make a move, then I'm going to make a move",
            "Yes, I do",
            "There's much about it",
            "open",
        ] {
            assert!(!for_glint(noise, &no), "{noise}");
        }
        for order in [
            "Can you open code?",
            "Glint, what is on my screen",
            "hey glint what time is it",
            "scroll down",
            "buka kalkulator",
            "tolong matikan lampu malam",
            "open chrome and go to cloveai.app scroll halfway",
        ] {
            assert!(for_glint(order, &no), "{order}");
        }
    }

    #[test]
    fn spoken_addresses() {
        let no = |_: &str| false;
        for (said, url) in [
            ("Go into the apple.com", "https://apple.com"),
            ("Please enter Apple.com", "https://Apple.com"),
            ("OpenApple.com", "https://Apple.com"),
            ("go to apple.com", "https://apple.com"),
        ] {
            assert_eq!(
                local(said, &no),
                Some(Command::OpenUrl(url.into())),
                "{said}"
            );
        }
        assert_eq!(parse("OpenAI.com"), None);
        assert_eq!(parse("openai.com"), None);
    }

    #[test]
    fn browser_address_and_scroll_need_no_model() {
        let go = Command::OpenIn("chrome".into(), "https://cloveai.app".into());
        for (end, amount) in [("halfway", SCROLL_HALF), ("bottom", SCROLL_END)] {
            let said = format!("open chrome and go to cloveai.app scroll {end}");
            assert_eq!(
                parse_chain(&said, &|_| false),
                Some(vec![
                    go.clone(),
                    Command::Scroll {
                        dir: Dir::Down,
                        amount
                    }
                ]),
                "{said}"
            );
        }
        let top = parse_chain("open chrome and go to cloveai.app scroll top", &|_| false);
        assert_eq!(
            top.unwrap()[1],
            Command::Scroll {
                dir: Dir::Up,
                amount: SCROLL_END
            }
        );
    }

    #[test]
    fn messages_are_not_typed_whole() {
        let said = "open WhatsApp and type to uncle paulus: I'm late";
        let m = parse_message(said).unwrap();
        assert_eq!(m.app.as_deref(), Some("whatsapp"));
        assert_eq!(
            (m.to.as_str(), m.text.as_str()),
            ("uncle paulus", "I'm late")
        );
        let id = parse_message("ketik ke Budi: aku telat").unwrap();
        assert_eq!(
            (id.app, id.to.as_str(), id.text.as_str()),
            (None, "Budi", "aku telat")
        );
        for line in [said, "ketik ke Budi: aku telat"] {
            assert_eq!(local(line, &|_| false), None);
            assert_eq!(parse_chain(line, &|_| false), None);
        }
        assert_eq!(parse_message("type to be, or not to be"), None);
        assert_eq!(parse_message("open notepad and type to Sam: hi"), None);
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

    /// Lines from a real log that went to the model and failed or took a minute.
    #[test]
    fn lines_from_the_log_need_no_model() {
        let app = |n: &str| ["chrome", "google chrome"].contains(&n);
        let url = |u: &str| Command::OpenUrl(u.into());
        let yt = |q: &str| format!("https://www.youtube.com/results?search_query={q}");
        for (line, want) in [
            ("go to youtube and search for jpcc", vec![url(&yt("jpcc"))]),
            (
                "go to youtube.com then search for jpcc",
                vec![url(&yt("jpcc"))],
            ),
            (
                "open chrome, go to youtube, then search for the top ai models on youtube",
                vec![Command::OpenIn("chrome".into(), yt("the+top+ai+models"))],
            ),
            (
                "google chrome then search for chicken",
                vec![Command::OpenIn(
                    "google chrome".into(),
                    "https://www.google.com/search?q=chicken".into(),
                )],
            ),
        ] {
            assert_eq!(parse_chain(line, &app), Some(want), "{line}");
        }
        // a web search would leave the shop
        assert_eq!(
            parse_chain("go to amazon.com and search for shoes", &app),
            None
        );
        assert_eq!(
            local("go to youtube", &app),
            Some(url("https://www.youtube.com"))
        );
        assert_eq!(
            local("open the website agoda", &app),
            Some(url("https://www.google.com/search?q=agoda"))
        );
        let dark = |on| Some(Command::System(crate::cmd_system::SysCmd::Dark(on)));
        assert_eq!(local("turn off light mode,", &app), dark(true));
        assert_eq!(local("turn on light mode", &app), dark(false));
        assert_eq!(
            parse_lead(
                "go to apple.com and go to the page of the latest iphone",
                &app
            ),
            Some((
                url("https://apple.com"),
                "go to the page of the latest iphone"
            ))
        );
    }
}
