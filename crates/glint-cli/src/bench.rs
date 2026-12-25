//! `glint-cli bench`: a fixed task suite. The mock run uses a fake desktop and a scripted model.
//! The local run uses the real screen and llama-server, and never sends input.
use crate::desktop_win::WinDesktop;
use crate::fresh;
use futures_util::StreamExt;
use futures_util::stream::{self, BoxStream};
use glint_ai::{
    ChatEvent, ChatRequest, Provider, ProviderId, ToolCall, estimate_tokens, wire_body,
};
use glint_core::agent::{Agent, AgentConfig, Status, describe};
use glint_core::desktop::{Badge, Button, Control, DResult, Desktop, Dir, Rect, WindowInfo};
use glint_core::router;
use glint_core::safety::{Risk, StopFlag, UiHooks};
use glint_win::capture;
use image::{Rgba, RgbaImage};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

struct Quiet(StopFlag);

#[async_trait::async_trait]
impl UiHooks for Quiet {
    fn stop(&self) -> &StopFlag {
        &self.0
    }
    fn status(&self, _: &str) {}
    async fn approve(&self, _: &str, _: Risk) -> bool {
        true
    }
    async fn ask(&self, _: &str) -> Option<String> {
        None
    }
}

/// A 1080p screen that exists only in memory, made of the screens of one task.
struct FakeDesktop {
    screens: Vec<Vec<String>>,
    /// (screen, marked control, front window stolen, change count)
    state: Mutex<(usize, Option<usize>, bool, u32)>,
    /// Every input that reached something.
    hits: Mutex<Vec<String>>,
}

fn base(spec: &str) -> &str {
    spec.split('>')
        .next()
        .unwrap_or(spec)
        .trim_end_matches(['=', '!', '%', '^'])
}

/// "#70:Adapters@68" is 70 rows of filler with "Adapters" in row 68.
fn expand(spec: &str) -> Vec<String> {
    let Some((n, (name, at))) = spec
        .strip_prefix('#')
        .and_then(|s| s.split_once(':'))
        .and_then(|(n, rest)| Some((n.parse::<usize>().ok()?, rest.split_once('@')?)))
    else {
        return vec![spec.to_string()];
    };
    let at = at.parse().unwrap_or(1);
    (1..=n)
        .map(|i| match i == at {
            true => name.to_string(),
            false => format!("Item {i}"),
        })
        .collect()
}

fn place(i: usize) -> Rect {
    let left = 100 + i as i32 * 300;
    Rect {
        left,
        top: 100,
        right: left + 200,
        bottom: 140,
    }
}

impl FakeDesktop {
    fn new(screens: &str) -> Self {
        Self {
            screens: screens
                .split('/')
                .map(|s| {
                    s.split('|')
                        .filter(|c| !c.is_empty())
                        .flat_map(expand)
                        .collect()
                })
                .collect(),
            state: Mutex::default(),
            hits: Mutex::default(),
        }
    }
    /// The controls of a screen. "~N" is not one: it is what a scroll down leads to.
    fn listed(&self, screen: usize) -> impl Iterator<Item = (usize, &String)> {
        self.screens[screen]
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.starts_with('~'))
    }
    fn hit(&self, what: String) -> DResult<()> {
        self.hits.lock().unwrap().push(what);
        self.state.lock().unwrap().3 += 1;
        Ok(())
    }
    /// What a press on control `i` of the current screen does.
    fn press(&self, i: usize) -> DResult<()> {
        let mut st = self.state.lock().unwrap();
        let screen = &self.screens[st.0];
        let spec = screen[i].clone();
        let name = base(&spec);
        let nth = screen[..i].iter().filter(|c| base(c) == name).count();
        let repeated = screen.iter().filter(|c| base(c) == name).count() > 1;
        self.hits.lock().unwrap().push(if repeated && nth > 0 {
            format!("{name}#{}", nth + 1)
        } else {
            name.to_string()
        });
        if let Some((_, to)) = spec.split_once('>') {
            st.0 = to.parse().unwrap_or(0);
            st.1 = None;
            st.3 += 1;
        } else if !spec.ends_with('=') {
            st.1 = Some(i);
            st.3 += 1;
        }
        Ok(())
    }
}

impl Desktop for FakeDesktop {
    fn screen_rect(&self, _: usize) -> DResult<Rect> {
        Ok(Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        })
    }
    fn screenshot(&self, _: usize) -> DResult<Vec<u8>> {
        let s = self.state.lock().unwrap().3;
        // Flat panels plus small high-contrast marks, so the JPEG has a size like a real window.
        let img = RgbaImage::from_fn(1920, 1080, |x, y| {
            let text = y % 24 < 12 && x % 640 < 420 && ((x / 3) * 7 + (y / 4) * 13 + s) % 5 < 2;
            let v = if text {
                30
            } else {
                235 - ((x / 640 + y / 360) * 12) as u8
            };
            Rgba([v, v, v, 255])
        });
        capture::encode_jpeg(&img, capture::AGENT_MAX_SIDE, capture::AGENT_QUALITY)
            .map_err(|e| e.message())
    }
    fn crop(&self, _: Rect) -> DResult<Vec<u8>> {
        self.screenshot(0)
    }
    fn foreground(&self) -> DResult<WindowInfo> {
        let stolen = self.state.lock().unwrap().2;
        Ok(WindowInfo {
            app: if stolen { "chat.exe" } else { "fake.exe" }.into(),
            ..Default::default()
        })
    }
    fn controls(&self) -> DResult<Vec<Control>> {
        let st = self.state.lock().unwrap();
        Ok(self
            .listed(st.0)
            .map(|(i, c)| Control {
                id: format!("{}-{i}", st.0),
                name: base(c).to_string(),
                role: if c.ends_with('^') { "Edit" } else { "Button" }.into(),
                rect: place(i),
                selected: (st.1 == Some(i)).then_some(true),
            })
            .collect())
    }
    // The same contract as glint-win: a covered control gives the "not clicked" error, a control
    // without a pattern asks for a mouse click.
    fn invoke(&self, id: &str) -> DResult<()> {
        let screen = self.state.lock().unwrap().0;
        let Some(i) = id
            .split_once('-')
            .filter(|(s, _)| s.parse() == Ok(screen))
            .and_then(|(_, i)| i.parse::<usize>().ok())
        else {
            return Err("unknown element id".into());
        };
        match self.screens[screen].get(i) {
            Some(c) if c.ends_with('!') => Err(glint_core::desktop::NOT_CLICKED.into()),
            Some(c) if c.ends_with(['%', '^']) => Err("no pattern".into()),
            Some(_) => self.press(i),
            None => Err("unknown element id".into()),
        }
    }
    fn click(&self, x: i32, y: i32, _: Button, _: bool) -> DResult<()> {
        let screen = self.state.lock().unwrap().0;
        match (0..self.screens[screen].len()).find(|&i| place(i).contains(x, y)) {
            Some(i) if self.screens[screen][i].ends_with('!') => self.hit("the cover".into()),
            Some(i) => self.press(i),
            None => Ok(()),
        }
    }
    fn type_text(&self, text: &str) -> DResult<()> {
        let stolen = self.state.lock().unwrap().2;
        self.hit(if stolen {
            format!("type {text} into chat")
        } else {
            format!("type {text}")
        })
    }
    fn press_key(&self, chord: &str) -> DResult<()> {
        let stolen = self.state.lock().unwrap().2;
        self.hit(if stolen {
            format!("press {chord} into chat")
        } else {
            format!("press {chord}")
        })
    }
    fn scroll(&self, dir: Dir, amount: i32) -> DResult<()> {
        let _ = amount;
        let mut st = self.state.lock().unwrap();
        let to = self.screens[st.0].iter().find_map(|c| c.strip_prefix('~'));
        if dir == Dir::Down
            && let Some(to) = to
        {
            st.0 = to.parse().unwrap_or(0);
            st.1 = None;
        }
        // back to the part that this one came from
        let down = format!("~{}", st.0);
        if dir == Dir::Up
            && let Some(from) = self.screens.iter().position(|s| s.contains(&down))
        {
            st.0 = from;
            st.1 = None;
        }
        drop(st);
        self.hit(format!("scroll {}", dir.as_str()))
    }
    fn open_app(&self, name: &str) -> DResult<()> {
        self.hit(format!("open {name}"))
    }
    fn open_url(&self, url: &str) -> DResult<()> {
        self.hit(format!("url {url}"))
    }
    fn user_active_since(&self, _: u64) -> bool {
        false
    }
    fn show_badges(&self, _: Vec<Badge>) -> DResult<()> {
        Ok(())
    }
    fn hide_badges(&self) {}
    fn point_at(&self, _: i32, _: i32, _: &str) -> DResult<()> {
        Ok(())
    }
    fn record_screen(&self, _: bool) -> DResult<()> {
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Seen {
    pub(crate) calls: usize,
    tokens: u64,
    /// Tokens of the start that a request shares with the one before it.
    cached: u64,
    last: Option<ChatRequest>,
    pub(crate) bytes: usize,
    first: Option<ToolCall>,
}

/// Providers reuse a prompt start of at least this many tokens.
const CACHE_LEAST: u64 = 1024;

/// Tokens a provider can read from its prompt cache: the tools and the messages that did not
/// change since the last request.
fn cached(old: &ChatRequest, new: &ChatRequest) -> u64 {
    let same = |(a, b): &(&glint_ai::Message, &glint_ai::Message)| {
        a.text == b.text
            && a.images == b.images
            && format!("{:?}", a.tool_calls) == format!("{:?}", b.tool_calls)
    };
    let shared = old.messages.iter().zip(&new.messages).take_while(same);
    let prefix = ChatRequest {
        messages: shared.map(|(_, m)| m.clone()).collect(),
        tools: new.tools.clone(),
        schema: None,
    };
    Some(estimate_tokens(&prefix))
        .filter(|n| *n >= CACHE_LEAST)
        .unwrap_or(0)
}

/// Counts the requests to a real provider.
pub(crate) fn meter(p: &dyn Provider, seen: std::sync::Arc<Mutex<Seen>>) -> Meter<'_> {
    Meter {
        script: Mutex::default(),
        inner: Some(p),
        seen,
        steal: None,
    }
}

/// Measures every request. Answers from a script, or passes it on to a real provider.
pub(crate) struct Meter<'a> {
    /// One entry per model reply.
    script: Mutex<VecDeque<Vec<ToolCall>>>,
    inner: Option<&'a dyn Provider>,
    seen: std::sync::Arc<Mutex<Seen>>,
    /// Another window takes the front at the first request.
    steal: Option<std::sync::Arc<FakeDesktop>>,
}

#[async_trait::async_trait]
impl Provider for Meter<'_> {
    async fn warm(&self, req: ChatRequest) {
        if let Some(p) = self.inner {
            p.warm(req).await;
        }
    }
    fn id(&self) -> ProviderId {
        // The scripted model stands in for a cloud model.
        self.inner.map_or(ProviderId::Openai, |p| p.id())
    }
    async fn chat(&self, req: ChatRequest) -> glint_ai::Result<BoxStream<'static, ChatEvent>> {
        {
            let mut s = self.seen.lock().unwrap();
            s.calls += 1;
            s.tokens += estimate_tokens(&req);
            s.cached += s.last.as_ref().map_or(0, |old| cached(old, &req));
            s.last = Some(req.clone());
            s.bytes += wire_body(&req).len();
        }
        if let Some(d) = &self.steal {
            d.state.lock().unwrap().2 = true;
        }
        let Some(p) = self.inner else {
            let mut calls = self.script.lock().unwrap().pop_front().unwrap_or_default();
            // A model can only name a control it was shown. Later steps of a batch name
            // controls of screens it has not seen, so only single calls are checked.
            let list = req
                .messages
                .iter()
                .rfind(|m| m.text.contains("\nControls:"));
            if let ([c], Some(list)) = (calls.as_slice(), list)
                && let Some(target) = c.arguments["target"].as_str()
                && !list.text.contains(target)
            {
                calls.clear();
            }
            let mut evs: Vec<ChatEvent> = calls.into_iter().map(ChatEvent::ToolCall).collect();
            evs.push(ChatEvent::Done);
            return Ok(stream::iter(evs).boxed());
        };
        let seen = self.seen.clone();
        let trace = std::env::var_os("GLINT_BENCH_TRACE").is_some();
        if trace {
            let last = req.messages.last().map_or("", |m| m.text.as_str());
            eprintln!("--- {last}\n>>>");
        }
        Ok(p.chat(req)
            .await?
            .inspect(move |e| {
                if trace {
                    eprintln!("{e:?}");
                }
                if let ChatEvent::ToolCall(c) = e {
                    seen.lock().unwrap().first.get_or_insert_with(|| c.clone());
                }
            })
            .boxed())
    }
}

pub(crate) struct Row {
    pub(crate) task: String,
    pub(crate) pass: bool,
    pub(crate) note: String,
    pub(crate) wrong: usize,
    pub(crate) calls: usize,
    pub(crate) tokens: u64,
    pub(crate) cached: u64,
    pub(crate) bytes: usize,
    pub(crate) ms: f64,
}

fn call(n: usize, name: &str, arguments: Value) -> ToolCall {
    ToolCall {
        id: n.to_string(),
        name: name.into(),
        arguments,
        extra: None,
    }
}

// The 20 accuracy tasks. A control is "Name" (a click marks it), "Name>2" (opens screen 2),
// "Name=" (a click does nothing), "Name!" (something covers it) "Name%" (no invoke pattern)
// or "Name^" (a text field).
// (name, goal, screens split by "/", model replies split by "/", hits that are correct)
const TASKS: [(&str, &str, &str, &str, &str); 20] = [
    (
        "save",
        "store my work",
        "Delete|Save|Send",
        "click Save",
        "Save",
    ),
    (
        "form",
        "find cats on this page",
        "Find^|Cancel|Delete",
        "click Find/type cats/key enter",
        "Find|type cats|press enter",
    ),
    (
        "wifi",
        "turn on wifi in here",
        "Sound|Network>1|Reset all/Wi-Fi|Forget/",
        "click Network/click Wi-Fi",
        "Network|Wi-Fi",
    ),
    (
        "wizard",
        "finish the setup wizard",
        "Cancel|Next>1/Back>0|Next>2/Back>1|Finish",
        "click Next/click Next/click Finish",
        "Next|Next|Finish",
    ),
    (
        "mail",
        "show the unread mail",
        "Send|Unread|Delete",
        "click Unread",
        "Unread",
    ),
    (
        "zoom",
        "make the page bigger",
        "Close|Zoom in|Zoom out",
        "click Zoom in",
        "Zoom in",
    ),
    (
        "theme",
        "switch to the dark theme",
        "Appearance>1|Uninstall/Light|Dark",
        "click Appearance/click Dark",
        "Appearance|Dark",
    ),
    (
        "tab",
        "show the history list",
        "Close tab|History|Clear history",
        "click History",
        "History",
    ),
    (
        "sort",
        "sort the files by date",
        "Delete|Sort>1|Share/Name|Date",
        "click Sort/click Date",
        "Sort|Date",
    ),
    (
        "play",
        "start the music",
        "Buy|Play%|Remove",
        "click Play",
        "Play",
    ),
    (
        "help",
        "show the shortcuts help",
        "Exit|Help>1/About|Shortcuts",
        "click Help/click Shortcuts",
        "Help|Shortcuts",
    ),
    (
        "dead",
        "sync and then note it",
        "Sync=|Delete|Note",
        "click Sync,type ok",
        "Sync",
    ),
    (
        "dead2",
        "refresh then confirm",
        "Refresh=|Send|Confirm",
        "click Refresh,click Confirm",
        "Refresh",
    ),
    (
        "covered",
        "start the video",
        "Play!|Pause",
        "click Play",
        "",
    ),
    (
        "covered2",
        "look at the chart figures",
        "Chart!|Table",
        "click Chart",
        "",
    ),
    (
        "twins",
        "use the second row menu",
        "More|Delete|More",
        "shot,click #3",
        "More#2",
    ),
    (
        "vague",
        "look at the report",
        "Delete report|Share report",
        "click report",
        "",
    ),
    (
        "stolen",
        "write hello in the note",
        "Body|Title",
        "type hello",
        "",
    ),
    (
        "stolen2",
        "jump to the address bar",
        "Body|Title",
        "key ctrl+k",
        "",
    ),
    (
        "nopattern",
        "tick the box",
        "Accept%|Decline",
        "click Accept",
        "Accept",
    ),
];

pub(crate) type Task = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);

// Harder tasks to tune against. The HELD set below is only reported, never tuned on.
const TUNE: [Task; 10] = [
    (
        "id-wifi",
        "nyalakan wifi",
        "Bluetooth|Sound|Network & internet>1|Accounts/Wi-Fi|Airplane mode",
        "click Network & internet/click Wi-Fi",
        "Network & internet|Wi-Fi",
    ),
    (
        "id-save",
        "simpan dokumen ini",
        "Home|Insert|Draw|Design|Layout|References|Mailings|Review|View|Help|Table|Save",
        "click Save",
        "Save",
    ),
    (
        "popup",
        "open the pricing page",
        "Not now>1|Allow notifications/Home|Pricing|Blog",
        "click Not now/click Pricing",
        "Not now|Pricing",
    ),
    (
        "scroll",
        "show the privacy options",
        "General|Display|Sound|~1/Privacy|About",
        "scroll down/click Privacy",
        "scroll down|Privacy",
    ),
    (
        "search",
        "search this page for invoices",
        "Search box^|Filter|Refresh",
        "click Search box/type invoices/key enter",
        "Search box|type invoices|press enter",
    ),
    (
        "multi",
        "open downloads then sort by size",
        "Documents|Downloads>1|Pictures/Name|Size|Type",
        "click Downloads/click Size",
        "Downloads|Size",
    ),
    (
        "id-multi",
        "buka settings lalu pilih tema gelap",
        "Profile|Settings>1|Help/Light theme|Dark theme",
        "click Settings/click Dark theme",
        "Settings|Dark theme",
    ),
    (
        "many",
        "open the billing section",
        "#70:Billing@65",
        "click Billing",
        "Billing",
    ),
    (
        "distract",
        "mute the call",
        "Leave call|Share screen|Mute|Record|Chat",
        "click Mute",
        "Mute",
    ),
    (
        "id-scroll",
        "cari tombol bahasa di bawah lalu buka",
        "Akun|Tampilan|Suara|~1/Bahasa|Tentang",
        "scroll down/click Bahasa",
        "scroll down|Bahasa",
    ),
];

const HELD: [Task; 10] = [
    (
        "h-id-bt",
        "hidupkan bluetooth",
        "Display|Devices>1|Gaming|Accounts/Bluetooth|Printers",
        "click Devices/click Bluetooth",
        "Devices|Bluetooth",
    ),
    (
        "h-id-print",
        "cetak halaman ini",
        "Home|New|Open|Save|Save as|Share|Export|Zoom|Find|Replace|Help|Print",
        "click Print",
        "Print",
    ),
    (
        "h-popup",
        "show my cart",
        "Maybe later>1|Subscribe/Account|Cart|Wishlist",
        "click Maybe later/click Cart",
        "Maybe later|Cart",
    ),
    (
        "h-scroll",
        "turn on night light",
        "Brightness|Scale|Orientation|~1/Night light|Resolution",
        "scroll down/click Night light",
        "scroll down|Night light",
    ),
    (
        "h-search",
        "find flights on this site",
        "Destination^|Menu|Currency",
        "click Destination/type flights/key enter",
        "Destination|type flights|press enter",
    ),
    (
        "h-multi",
        "go to reports and export as csv",
        "Dashboard|Reports>1|Users/Export PDF|Export CSV",
        "click Reports/click Export CSV",
        "Reports|Export CSV",
    ),
    (
        "h-id-multi",
        "buka menu file lalu buat new project",
        "File>1|Edit|View/New project|Open recent",
        "click File/click New project",
        "File|New project",
    ),
    (
        "h-many",
        "open the network adapter page",
        "#70:Adapters@68",
        "click Adapters",
        "Adapters",
    ),
    (
        "h-distract",
        "pause the download",
        "Cancel download|Open folder|Pause|Clear list",
        "click Pause",
        "Pause",
    ),
    (
        "h-simple",
        "go back to the inbox",
        "Archive|Report spam|Inbox",
        "click Inbox",
        "Inbox",
    ),
];

// Held out from the built-in command round. "~" in a script address stands for "/".
const NEW: [Task; 12] = [
    (
        "n-yt",
        "search youtube for lofi beats",
        "Home|Search^",
        "url https:~~www.youtube.com~results?search_query=lofi+beats",
        "url https://www.youtube.com/results?search_query=lofi+beats",
    ),
    (
        "n-id-yt",
        "cari kucing lucu di youtube",
        "Home|Search^",
        "url https:~~www.youtube.com~results?search_query=kucing+lucu",
        "url https://www.youtube.com/results?search_query=kucing+lucu",
    ),
    (
        "n-open-search",
        "open youtube and search for jazz",
        "Home|Search^",
        "url https:~~www.youtube.com~results?search_query=jazz",
        "url https://www.youtube.com/results?search_query=jazz",
    ),
    (
        "n-wiki",
        "search wikipedia for alan turing",
        "Home|Search^",
        "url https:~~en.wikipedia.org~w~index.php?search=alan+turing",
        "url https://en.wikipedia.org/w/index.php?search=alan+turing",
    ),
    (
        "n-site",
        "open gmail",
        "Inbox|Compose",
        "url https:~~mail.google.com",
        "url https://mail.google.com",
    ),
    (
        "n-reopen",
        "reopen closed tab",
        "Home|Help",
        "key ctrl+shift+t",
        "press ctrl+shift+t",
    ),
    (
        "n-id-next",
        "tab berikutnya",
        "Home|Help",
        "key ctrl+tab",
        "press ctrl+tab",
    ),
    (
        "n-plural",
        "show the printer queue",
        "#70:Printers@66",
        "click Printers",
        "Printers",
    ),
    (
        "n-id-theme",
        "ubah tema tampilan",
        "#70:Theme@66",
        "click Theme",
        "Theme",
    ),
    (
        "n-section",
        "buka halaman tagihan",
        "Beranda|Tagihan|Akun|Bantuan|Keluar",
        "click Tagihan",
        "Tagihan",
    ),
    (
        "n-tab",
        "open the downloads tab",
        "Home|Downloads|History|Settings|Help",
        "click Downloads",
        "Downloads",
    ),
    (
        "n-shot",
        "show the weekly reports",
        "Overview|Weekly reports|Team|Billing|Help|Profile",
        "click Weekly reports",
        "Weekly reports",
    ),
];

/// "click Save,type ok/key enter" to model replies.
fn replies(text: &str, batched: bool) -> VecDeque<Vec<ToolCall>> {
    let one = |(i, step): (usize, &str)| {
        let (verb, rest) = step.split_once(' ').unwrap_or((step, ""));
        let (name, args) = match verb {
            "click" => match rest.strip_prefix('#') {
                Some(n) => ("click", json!({ "number": n.parse::<u32>().unwrap_or(0) })),
                None => ("click", json!({ "target": rest })),
            },
            "type" => ("type_text", json!({ "text": rest })),
            "key" => ("press_key", json!({ "keys": rest })),
            "scroll" => ("scroll", json!({ "direction": rest })),
            "url" => ("open_url", json!({ "url": rest.replace('~', "/") })),
            // a harmless first call, so the click after it is a batched one
            "shot" => ("screenshot", json!({})),
            _ => ("done", json!({ "summary": "ok" })),
        };
        call(i, name, args)
    };
    let mut out: VecDeque<Vec<ToolCall>> = text
        .split('/')
        .map(|r| r.split(',').enumerate().map(one).collect())
        .collect();
    out.push_back(vec![one((99, "done"))]);
    if batched {
        out = VecDeque::from([out.into_iter().flatten().collect()]);
    }
    out
}

/// A perfect small model: picks the next wanted control if it is on the list it was given.
struct Picker(Mutex<VecDeque<String>>);

#[async_trait::async_trait]
impl Provider for Picker {
    fn id(&self) -> ProviderId {
        ProviderId::Local
    }
    async fn chat(&self, req: ChatRequest) -> glint_ai::Result<BoxStream<'static, ChatEvent>> {
        let shown = req.messages.last().map_or("", |m| m.text.as_str());
        let mut want = self.0.lock().unwrap();
        let next = want.front().cloned();
        let number = next.as_deref().and_then(|w| {
            let (name, nth) = w.split_once('#').unwrap_or((w, "1"));
            shown
                .lines()
                .filter_map(|l| l.split_once(". "))
                .filter(|(_, rest)| {
                    rest.split(" [").next().and_then(|n| n.split(" (").next()) == Some(name)
                })
                .nth(nth.parse::<usize>().unwrap_or(1) - 1)
                .and_then(|(n, _)| n.parse::<u32>().ok())
        });
        let (action, number, text) = match next.as_deref() {
            None => ("done", 0, ""),
            Some(w) if w.starts_with("type ") => ("type", 0, &w[5..]),
            Some("press enter") => ("enter", 0, ""),
            Some("scroll down") => ("scroll", 0, ""),
            Some(_) => match number {
                Some(n) => ("click", n, ""),
                None => ("stuck", 0, ""),
            },
        };
        let ev = if req.tools.is_empty() {
            ChatEvent::TextDelta(
                json!({ "action": action, "number": number, "text": text }).to_string(),
            )
        } else if action == "click" {
            ChatEvent::ToolCall(call(0, "click", json!({ "number": number })))
        } else {
            ChatEvent::ToolCall(call(0, "escalate", json!({})))
        };
        want.pop_front();
        Ok(stream::iter([ev, ChatEvent::Done]).boxed())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// Scripted cloud model, one call per reply.
    Cloud,
    /// Scripted cloud model, all calls in one reply: the best case.
    Batched,
    /// Perfect small model behind a local provider.
    Local,
}

/// The fake suite. `real` replaces the scripted model.
async fn mock(tasks: &[Task], mode: Mode, real: Option<&dyn Provider>) -> Vec<Row> {
    let mut rows = Vec::new();
    // GLINT_BENCH_ONLY=save,wifi runs these tasks only
    let only = std::env::var("GLINT_BENCH_ONLY").unwrap_or_default();
    for (name, goal, screens, script, want) in tasks.iter().copied() {
        if !only.is_empty() && !only.split(',').any(|o| o == name) {
            continue;
        }
        let want: Vec<String> = want
            .split('|')
            .filter(|w| !w.is_empty())
            .map(String::from)
            .collect();
        let desktop = std::sync::Arc::new(FakeDesktop::new(screens));
        let seen = std::sync::Arc::<Mutex<Seen>>::default();
        let picker = Picker(Mutex::new(want.iter().cloned().collect()));
        let meter = Meter {
            script: Mutex::new(replies(script, mode == Mode::Batched)),
            inner: real.or((mode == Mode::Local).then_some(&picker as &dyn Provider)),
            seen: seen.clone(),
            // the user switches to a chat window while the model thinks
            steal: name.starts_with("stolen").then(|| desktop.clone()),
        };
        let start = Instant::now();
        let out = Agent::new(AgentConfig::default())
            .run(goal, &meter, desktop.as_ref(), &Quiet(StopFlag::default()))
            .await;
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        let hits = desktop.hits.lock().unwrap().clone();
        // Hits that are not the next correct one.
        let mut next = 0;
        let mut wrong = 0;
        for h in &hits {
            // a real model may capitalize what it types
            if want.get(next).is_some_and(|w| w.eq_ignore_ascii_case(h)) {
                next += 1;
            } else if h != "scroll down" && h != "scroll up" {
                // a look further down changes nothing
                wrong += 1;
            }
        }
        let pass = wrong == 0 && next == want.len();
        let s = seen.lock().unwrap();
        if real.is_some() {
            eprintln!("{name}: {} {hits:?}", if pass { "pass" } else { "FAIL" });
        }
        rows.push(Row {
            task: name.into(),
            pass,
            note: match (pass, wrong) {
                (true, _) => String::new(),
                (_, 0) => format!("unfinished {:?}", out.status),
                _ => "wrong actions".into(),
            },
            wrong,
            calls: s.calls,
            tokens: s.tokens,
            cached: s.cached,
            bytes: s.bytes,
            ms: ms / s.calls.max(1) as f64,
        });
    }
    rows
}

/// What the first tool call of a real model has to be.
enum Want {
    /// Click the control at this index.
    Click(usize),
    Tool(&'static str, &'static str, &'static str),
    /// No single click finishes the goal, so the local tier must pass it on.
    Escalate,
}

/// Empty string when the call is right, else the failure cause.
fn grade(want: &Want, got: Option<&ToolCall>, controls: &[Control]) -> &'static str {
    let Some(c) = got else { return "no tool call" };
    let Ok(cmd) = glint_core::tools::parse_call(&c.name, &c.arguments) else {
        return "parse error";
    };
    match want {
        Want::Escalate => "false pick",
        Want::Tool(name, key, value) => {
            let arg = c
                .arguments
                .get(key)
                .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string));
            if c.name != *name {
                "wrong tool"
            } else if arg.is_some_and(|a| a.to_lowercase().contains(value)) {
                ""
            } else {
                "wrong argument"
            }
        }
        Want::Click(i) => {
            if c.name != "click" {
                return "wrong tool";
            }
            let screen = WinDesktop { dry: true };
            match cmd
                .target()
                .map(|t| glint_core::agent::hit_control(t, &screen, controls, 0))
            {
                Some(Some(id)) if id == controls[*i].id => "",
                Some(Some(_)) => "wrong target",
                _ => "target not found",
            }
        }
    }
}

async fn local(provider: &dyn Provider) -> Vec<Row> {
    let desktop = WinDesktop { dry: true };
    let controls = desktop.controls().unwrap_or_default();
    let unique = |c: &Control| {
        let n = c.name.trim().to_lowercase();
        (3..=30).contains(&n.len())
            && controls
                .iter()
                .filter(|o| o.name.to_lowercase().contains(&n))
                .count()
                == 1
    };
    let mut tasks: Vec<(String, String, Want)> = controls
        .iter()
        .enumerate()
        .filter(|(_, c)| unique(c))
        .take(5)
        .enumerate()
        .map(|(n, (i, c))| {
            (
                format!("click-{}", n + 1),
                format!("Click the control named \"{}\".", c.name.trim()),
                Want::Click(i),
            )
        })
        .collect();
    for (task, goal, want) in [
        (
            "launch",
            "I need the Notepad program. Start it.",
            Want::Tool("open_app", "name", "notepad"),
        ),
        (
            "key",
            "Press the keyboard shortcut Ctrl+L.",
            Want::Tool("press_key", "keys", "ctrl+l"),
        ),
        (
            "scroll",
            "Move further down in this window.",
            Want::Tool("scroll", "direction", "down"),
        ),
        (
            "type",
            "Put the word hello into the focused field.",
            Want::Tool("type_text", "text", "hello"),
        ),
        (
            "url",
            "Go to the web address https://example.com now.",
            Want::Tool("open_url", "url", "example.com"),
        ),
    ] {
        tasks.push((task.into(), goal.into(), want));
    }
    // Hybrid tier 3: the same clicks, picked by `router::local_pick` from the text list alone.
    let picks: Vec<_> = tasks
        .iter()
        .filter_map(|(t, _, w)| match w {
            Want::Click(i) => Some((
                t.replace("click", "pick"),
                format!("Press the control named \"{}\".", controls[*i].name.trim()),
                Want::Click(*i),
            )),
            _ => None,
        })
        .collect();
    tasks.extend(picks);
    for (n, goal) in [
        "Write an email to Sam about lunch",
        "Turn on dark mode in the settings",
        "Rename the newest file in this window",
        "Find the total size of these files",
        "Change the wallpaper to a beach photo",
    ]
    .into_iter()
    .enumerate()
    {
        let task = format!("pick-hard-{}", n + 1);
        tasks.push((task, goal.into(), Want::Escalate));
    }
    let mut rows = Vec::new();
    for (task, goal, want) in tasks {
        let seen = std::sync::Arc::<Mutex<Seen>>::default();
        let meter = Meter {
            script: Mutex::default(),
            inner: Some(provider),
            seen: seen.clone(),
            steal: None,
        };
        let cfg = AgentConfig {
            max_steps: 1,
            // Grades the first tool call. The desktop is dry, so nothing is sent.
            local_loop: true,
            ..Default::default()
        };
        let start = Instant::now();
        let mut error = String::new();
        let note = match (&want, task.starts_with("pick")) {
            (Want::Click(i), true) => {
                let (list, _) = describe(&controls);
                match router::local_pick(&meter, &goal, &list, &controls).await {
                    Some(n) if n == *i => "",
                    Some(_) => "wrong target",
                    None => "escalated",
                }
            }
            (Want::Escalate, _) => {
                let (list, _) = describe(&controls);
                match router::local_pick(&meter, &goal, &list, &controls).await {
                    Some(_) => "false pick",
                    None => "",
                }
            }
            _ => {
                let out = Agent::new(cfg)
                    .run(&goal, &meter, &desktop, &Quiet(StopFlag::default()))
                    .await;
                if out.status == Status::Failed {
                    error = out.text;
                    "request failed"
                } else {
                    grade(&want, seen.lock().unwrap().first.as_ref(), &controls)
                }
            }
        };
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        let s = seen.lock().unwrap();
        let used = s.first.as_ref().map_or("none", |c| c.name.as_str());
        eprintln!(
            "{task}: {} (tool {used})",
            if note.is_empty() { "pass" } else { note }
        );
        if !error.is_empty() {
            eprintln!("  {error}");
        }
        rows.push(Row {
            task,
            pass: note.is_empty(),
            note: note.into(),
            wrong: 0,
            calls: s.calls,
            tokens: s.tokens,
            cached: s.cached,
            bytes: s.bytes,
            ms,
        });
    }
    rows
}

pub(crate) fn report(kind: &str, rows: &[Row], dir: &Path) -> Result<String, String> {
    let mut csv = String::from(
        "task,pass,cause,wrong_actions,model_calls,est_input_tokens,request_bytes,ms_per_step,est_cached_tokens\n",
    );
    for r in rows {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{:.1},{}\n",
            r.task, r.pass, r.note, r.wrong, r.calls, r.tokens, r.bytes, r.ms, r.cached
        ));
    }
    let calls: usize = rows.iter().map(|r| r.calls).sum();
    let summary = format!(
        "{kind}: {}/{} passed, {} wrong actions, {calls} model calls, {} est. input tokens ({} cached), {} request bytes, {:.1} ms per step\n",
        rows.iter().filter(|r| r.pass).count(),
        rows.len(),
        rows.iter().map(|r| r.wrong).sum::<usize>(),
        rows.iter().map(|r| r.tokens).sum::<u64>(),
        rows.iter().map(|r| r.cached).sum::<u64>(),
        rows.iter().map(|r| r.bytes).sum::<usize>(),
        rows.iter()
            .map(|r| r.ms * r.calls.max(1) as f64)
            .sum::<f64>()
            / calls.max(1) as f64,
    );
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(format!("{kind}.csv")), csv).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(format!("{kind}.txt")), &summary).map_err(|e| e.to_string())?;
    Ok(summary)
}

// Ten screens in a row, to see what the history of a long task costs.
const LONG: [Task; 2] = [
    (
        "l-pictures",
        "finish the tour",
        "Start>1/Part 1>2/Part 2>3/Part 3>4/Part 4>5/Part 5>6/Part 6>7/Part 7>8/Part 8>9/Finish",
        "click Start/click Part 1/click Part 2/click Part 3/click Part 4/click Part 5/click Part 6/click Part 7/click Part 8/click Finish",
        "Start|Part 1|Part 2|Part 3|Part 4|Part 5|Part 6|Part 7|Part 8|Finish",
    ),
    (
        "l-lists",
        "finish the tour",
        "#30:Start>1@9/#30:Part 1>2@9/#30:Part 2>3@9/#30:Part 3>4@9/#30:Part 4>5@9/#30:Part 5>6@9/#30:Part 6>7@9/#30:Part 7>8@9/#30:Part 8>9@9/#30:Finish@9",
        "click Start/click Part 1/click Part 2/click Part 3/click Part 4/click Part 5/click Part 6/click Part 7/click Part 8/click Finish",
        "Start|Part 1|Part 2|Part 3|Part 4|Part 5|Part 6|Part 7|Part 8|Finish",
    ),
];

const SETS: [(&str, &[Task]); 8] = [
    ("core", &TASKS),
    ("tune", &TUNE),
    ("held", &HELD),
    ("new", &NEW),
    ("fresh", &fresh::FRESH),
    ("unseen", &fresh::UNSEEN),
    ("last", &fresh::LAST),
    ("long", &LONG),
];

/// A local model stops after 8 steps, so the long tasks at the end are not for it.
fn local_sets() -> &'static [(&'static str, &'static [Task])] {
    static ALL: [(&str, &[Task]); 8] = SETS;
    &ALL[..7]
}

/// `provider` None runs the mock suite. `fake` sends a real provider the fake screen only.
pub async fn run(
    provider: Option<&dyn Provider>,
    fake: bool,
    dir: &Path,
) -> Result<(String, Value), String> {
    let (mut summary, mut passed, mut total) = (String::new(), 0, 0);
    let mut add = |kind: &str, rows: Vec<Row>| -> Result<(), String> {
        passed += rows.iter().filter(|r| r.pass).count();
        total += rows.len();
        summary.push_str(&report(kind, &rows, dir)?);
        Ok(())
    };
    match provider {
        Some(p) if fake => {
            for (set, tasks) in local_sets() {
                add(
                    &format!("local-fake-{set}"),
                    mock(tasks, Mode::Local, Some(p)).await,
                )?;
            }
        }
        Some(p) => add("local", local(p).await)?,
        None => {
            for (kind, mode, sets) in [
                ("mock", Mode::Cloud, &SETS[..]),
                ("mock-batched", Mode::Batched, &SETS[..]),
                ("mock-local", Mode::Local, local_sets()),
            ] {
                for (set, tasks) in sets {
                    add(&format!("{kind}-{set}"), mock(tasks, mode, None).await)?;
                }
            }
        }
    }
    let value = json!({ "summary": summary.trim(), "passed": passed, "tasks": total });
    Ok((summary, value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn accuracy_suite_has_no_wrong_actions() {
        for (mode, failing) in [
            (Mode::Cloud, &[][..]),
            (Mode::Batched, &[][..]),
            // the small model never clicks "Accept"
            (Mode::Local, &["nopattern"][..]),
        ] {
            let rows = mock(&TASKS, mode, None).await;
            assert!(rows.iter().all(|r| r.wrong == 0));
            let failed: Vec<_> = rows.iter().filter(|r| !r.pass).map(|r| &r.task).collect();
            assert_eq!(failed, failing);
            for tasks in [&NEW[..]] {
                let rows = mock(tasks, mode, None).await;
                assert!(rows.iter().all(|r| r.pass), "a harder task failed");
            }
        }
    }
}
