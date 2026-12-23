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
/// Wheel notches that reach the top or the bottom. The wheel never moves a text caret.
pub const SCROLL_END: i32 = 5000;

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
            Command::Scroll { dir, amount } => match ENDS.iter().find(|e| e.0 == *dir) {
                Some(e) if *amount == SCROLL_END => e.1.to_string(),
                _ => format!("scroll {} {amount}", dir.as_str()),
            },
            Command::Open(a) => format!("open {a}"),
            Command::OpenUrl(u) => format!("open browser {u}"),
            Command::Wait(ms) => format!("wait {ms}"),
            Command::ExpectSelected(n) => format!("expect selected {n}"),
            _ => return None,
        })
    }
}

/// The input without polite openings, in its own case.
fn unpolite(input: &str) -> &str {
    const OPENINGS: [&str; 14] = [
        "hey glint, ",
        "hey glint ",
        "glint, ",
        "please ",
        "pls ",
        "plz ",
        "dong ",
        "can you ",
        "could you ",
        "tolong ",
        "coba ",
        "bisakah kamu ",
        "bisakah ",
        "bisa ",
    ];
    let mut s = input.trim();
    while let Some(rest) = OPENINGS.iter().find_map(|p| rest_of(s, p)) {
        s = rest;
    }
    s
}

/// Remove polite words from the end, in any order.
fn strip_tails<'a>(mut s: &'a str, tails: &[&str]) -> &'a str {
    while let Some(rest) = tails.iter().find_map(|t| s.strip_suffix(t)) {
        s = rest.trim_end_matches([',', '.', '!', '?', ' ']);
    }
    s
}

/// Lowercase, no end punctuation, no polite words.
fn spoken(input: &str) -> String {
    let s = unpolite(input).to_ascii_lowercase();
    let mut s = s.trim_end_matches(['.', '!', '?']).trim();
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
    ];
    s = strip_tails(s, &tails);
    match s.trim().strip_prefix("bukakan ") {
        Some(rest) => format!("buka {rest}"),
        None => s.trim().to_string(),
    }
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
            .any(|w| name.ends_with(w));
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
    let input = unpolite(input);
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
        let lower = format!(" {} ", q.to_lowercase().replace([',', ';'], " "));
        let task = [
            " and ",
            " then ",
            " dan ",
            " lalu ",
            " terus ",
            " kemudian ",
        ]
        .iter()
        .any(|w| lower.contains(w));
        let q = q.trim_end_matches(['.', '!', '?', ' ']);
        let q = strip_tails(q, &[" please", " pls", " plz", " dong"]);
        return (!task).then(|| web_search(q));
    }
    ["go to ", "buka ", "open "]
        .iter()
        .find_map(|p| rest_of(input, p))
        // "google.com dong": the shell would run "google.com" as a DOS program
        .map(|a| {
            strip_tails(
                a.trim_end_matches(['.', '!', '?', ' ']),
                &[
                    " please", " pls", " plz", " dong", " ya", " for me", " thanks",
                ],
            )
        })
        .and_then(address)
        .map(Command::OpenUrl)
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

/// Local commands the bar accepts.
pub fn parse(input: &str) -> Option<Command> {
    // Before everything else: the typed text is never read as a command.
    if type_body(input).is_some() {
        return typed(input)
            .filter(|(text, after)| !text.is_empty() && after.is_empty())
            .map(|(text, _)| Command::Type(text.to_string()));
    }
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
    if let Some(e) = ENDS
        .iter()
        .find(|e| e.1 == text || e.2.contains(&text.as_str()))
    {
        return Some(Command::Scroll {
            dir: e.0,
            amount: SCROLL_END,
        });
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
    if let Some(target) =
        crate::catalog::lookup(&text).or_else(|| crate::catalog::lookup_near(&text))
    {
        return Some(Command::Open(target));
    }
    parse_open(&text)
}

/// `parse`, plus full Start menu names that look like a sentence or lose a word in it.
/// An installed app also wins over a typo correction.
pub fn local(input: &str, is_app: &dyn Fn(&str) -> bool) -> Option<Command> {
    let cmd = parse(input);
    // an app such as "paint.net" wins over the web address
    if matches!(cmd, None | Some(Command::Open(_) | Command::OpenUrl(_)))
        && crate::catalog::lookup(&spoken(input)).is_none()
        && let Some(name) = open_name(input)
        && is_app(&name)
    {
        return Some(Command::Open(name));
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
    if local(input, is_app).is_some() {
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
        if type_body(rest).is_some() {
            let (text, after) = typed(rest).filter(|(t, _)| !t.is_empty())?;
            out.push(Command::Type(text.to_string()));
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
                let cut = end == words.len() || is_join(words[end]) || ends(words[end - 1]);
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
    (out.len() > 1).then_some(out)
}

/// Like `parse`, plus the lines a saved workflow holds: click NAME, type TEXT, press KEY, wait MS.
pub fn parse_step(line: &str) -> Option<Command> {
    // saved text stays as it is, quotes included
    if let Some(t) = rest_of(line, "type ") {
        return Some(Command::Type(t.to_string()));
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
        assert_eq!(
            chain("open chrome and search for apple.com"),
            Some(vec![open("chrome"), search.clone()])
        );
        assert_eq!(
            chain("Buka chrome lalu cari apple.com"),
            Some(vec![open("chrome"), search])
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
