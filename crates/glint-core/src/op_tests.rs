//! Fake desktop for `op.rs` and the model loop, and a scripted weak model to measure them.
use crate::agent::{Agent, AgentConfig, Status};
use crate::desktop::{Badge, Button, Control, DResult, Desktop, Dir, Rect, WindowInfo};
use crate::safety::{Risk, StopFlag, UiHooks};
use futures_util::StreamExt;
use futures_util::stream::{self, BoxStream};
use glint_ai::{ChatEvent, ChatRequest, Provider, ProviderId};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Default)]
pub struct Item {
    pub name: &'static str,
    pub role: &'static str,
    pub x: i32,
    pub y: i32,
    /// Page a click leads to.
    pub to: Option<usize>,
    pub toggles: bool,
    pub on: bool,
    /// invoke() reports success and does nothing.
    pub deaf_invoke: bool,
    pub color: Option<(u8, u8, u8)>,
}

pub fn item(name: &'static str, y: i32) -> Item {
    Item {
        name,
        role: "Button",
        x: 100,
        y,
        ..Default::default()
    }
}

impl Item {
    pub fn to(mut self, page: usize) -> Self {
        self.to = Some(page);
        self
    }
    pub fn at(mut self, x: i32) -> Self {
        self.x = x;
        self
    }
    pub fn role(mut self, role: &'static str) -> Self {
        self.role = role;
        self
    }
    fn rect(&self) -> Rect {
        Rect {
            left: self.x,
            top: self.y,
            right: self.x + 80,
            bottom: self.y + 30,
        }
    }
}

/// Pages of items. The screen is 1000 by 1000 and one scroll moves one "fold".
#[derive(Default)]
pub struct Pc {
    pub pages: Vec<Vec<Item>>,
    pub page: Mutex<usize>,
    pub offset: Mutex<i32>,
    pub log: Mutex<Vec<String>>,
    /// Text only OCR can see, and the page a click on it leads to.
    pub ocr: Vec<(&'static str, Rect, usize)>,
    /// What the text field holds, and how many typings get lost first.
    pub typed: Mutex<String>,
    pub lost: AtomicUsize,
    /// A page where another program is in front.
    pub thief: Option<usize>,
    /// The one program this PC runs and can open.
    pub app: Option<&'static str>,
}

impl Pc {
    pub fn new(pages: Vec<Vec<Item>>) -> Self {
        Self {
            pages,
            ..Default::default()
        }
    }
    pub fn page(&self) -> usize {
        *self.page.lock().unwrap()
    }
    pub fn calls(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
    fn note(&self, s: String) {
        self.log.lock().unwrap().push(s);
    }
    fn items(&self) -> Vec<(usize, Item)> {
        let off = *self.offset.lock().unwrap();
        self.pages[self.page()]
            .iter()
            .enumerate()
            .map(|(i, it)| {
                let mut it = it.clone();
                it.y -= off;
                (i, it)
            })
            .filter(|(_, it)| it.y >= 0 && it.y < 1000)
            .collect()
    }
    fn press(&self, i: usize) {
        let it = self.pages[self.page()][i].clone();
        if it.toggles {
            let id = format!("{}:{i}", self.page());
            let mut log = self.log.lock().unwrap();
            log.push(format!("toggle {id}"));
        }
        if let Some(to) = it.to {
            *self.page.lock().unwrap() = to;
            *self.offset.lock().unwrap() = 0;
        }
    }
    pub fn toggled(&self, page: usize, i: usize) -> bool {
        let id = format!("toggle {page}:{i}");
        self.calls().iter().filter(|l| **l == id).count() % 2 == 1
    }
}

impl Desktop for Pc {
    fn screen_rect(&self, _: usize) -> DResult<Rect> {
        Ok(Rect {
            left: 0,
            top: 0,
            right: 1000,
            bottom: 1000,
        })
    }
    fn screenshot(&self, _: usize) -> DResult<Vec<u8>> {
        Ok(vec![0xff, 0xd8])
    }
    fn crop(&self, _: Rect) -> DResult<Vec<u8>> {
        Ok(vec![0xff, 0xd8])
    }
    fn foreground(&self) -> DResult<WindowInfo> {
        Ok(WindowInfo {
            app: match self.thief == Some(self.page()) {
                true => "chat.exe".into(),
                false => self.app.unwrap_or("app.exe").into(),
            },
            title: format!("Page {}", self.page()),
            rect: self.screen_rect(0)?,
        })
    }
    fn controls(&self) -> DResult<Vec<Control>> {
        Ok(self
            .items()
            .into_iter()
            .map(|(i, it)| Control {
                id: i.to_string(),
                name: it.name.into(),
                role: it.role.into(),
                rect: it.rect(),
                selected: it.toggles.then(|| self.toggled(self.page(), i) != it.on),
            })
            .collect())
    }
    fn invoke(&self, id: &str) -> DResult<()> {
        let i: usize = id.parse().map_err(|_| "no".to_string())?;
        self.note(format!("invoke {}", self.pages[self.page()][i].name));
        if !self.pages[self.page()][i].deaf_invoke {
            self.press(i);
        }
        Ok(())
    }
    fn click(&self, x: i32, y: i32, _: Button, _: bool) -> DResult<()> {
        self.note(format!("click {x},{y}"));
        if let Some((i, _)) = self
            .items()
            .into_iter()
            .find(|(_, it)| it.rect().contains(x, y))
        {
            self.press(i);
        } else if let Some(&(_, _, to)) = self.ocr.iter().find(|(_, r, _)| r.contains(x, y)) {
            *self.page.lock().unwrap() = to;
        }
        Ok(())
    }
    fn type_text(&self, t: &str) -> DResult<()> {
        self.note(format!("type {t}"));
        let lost = self.lost.load(Ordering::Relaxed);
        if lost > 0 {
            self.lost.store(lost - 1, Ordering::Relaxed);
        } else {
            self.typed.lock().unwrap().push_str(t);
        }
        Ok(())
    }
    fn press_key(&self, c: &str) -> DResult<()> {
        self.note(format!("press {c}"));
        Ok(())
    }
    fn scroll(&self, dir: Dir, amount: i32) -> DResult<()> {
        self.note(format!("scroll {}", dir.as_str()));
        let max = self.pages[self.page()]
            .iter()
            .map(|i| i.y)
            .max()
            .unwrap_or(0);
        let max = (max - 900).max(0);
        let step = if amount > 100 { 100_000 } else { 800 };
        let mut off = self.offset.lock().unwrap();
        *off = match dir {
            Dir::Up => (*off - step).max(0),
            _ => (*off + step).min(max),
        };
        Ok(())
    }
    fn open_app(&self, n: &str) -> DResult<()> {
        if self.app.is_some_and(|a| a.to_lowercase().starts_with(n)) {
            self.note(format!("open {n}"));
            return Ok(());
        }
        Err(format!("No app named {n}."))
    }
    fn open_url(&self, _: &str) -> DResult<()> {
        Ok(())
    }
    fn user_active_since(&self, _: u64) -> bool {
        false
    }
    fn value(&self, id: &str) -> Option<String> {
        let i: usize = id.parse().ok()?;
        (self.pages[self.page()][i].role == "Edit").then(|| self.typed.lock().unwrap().clone())
    }
    fn color(&self, r: Rect) -> Option<(u8, u8, u8)> {
        self.items()
            .into_iter()
            .find(|(_, it)| it.rect() == r)
            .and_then(|(_, it)| it.color)
    }
    fn find_text(&self, text: &str) -> Vec<Rect> {
        self.ocr
            .iter()
            .filter(|(t, _, _)| t.eq_ignore_ascii_case(text))
            .map(|(_, r, _)| *r)
            .collect()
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
pub struct Hooks {
    pub stop: StopFlag,
    pub deny: bool,
    pub answer: Option<&'static str>,
    pub asked: Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl UiHooks for Hooks {
    fn stop(&self) -> &StopFlag {
        &self.stop
    }
    fn status(&self, _: &str) {}
    async fn approve(&self, q: &str, _: Risk) -> bool {
        self.asked.lock().unwrap().push(q.into());
        !self.deny
    }
    async fn ask(&self, q: &str) -> Option<String> {
        self.asked.lock().unwrap().push(q.into());
        self.answer.map(String::from)
    }
}

/// A weak local model: it clicks a listed name that shares a word with the goal, says "done" as
/// soon as nothing new matches after one step, and otherwise scrolls.
#[derive(Default)]
pub struct Weak {
    pub calls: AtomicUsize,
    pub prompts: Mutex<Vec<String>>,
}

fn reply(prompt: &str) -> String {
    let goal = prompt
        .lines()
        .next()
        .unwrap_or("")
        .trim_start_matches("Goal: ")
        .to_lowercase();
    let (head, list) = prompt.split_once("\nControls:").unwrap_or((prompt, ""));
    let history = head
        .split_once("Done so far:")
        .map_or("", |x| x.1)
        .to_lowercase();
    let history = history.split("\nLast result:").next().unwrap_or("");
    for line in list.lines() {
        let Some((n, rest)) = line.split_once(". ") else {
            continue;
        };
        let name = rest
            .split(" [")
            .next()
            .unwrap_or("")
            .split(" (")
            .next()
            .unwrap_or("")
            .to_lowercase();
        let shares = name
            .split(' ')
            .any(|w| w.len() > 3 && goal.split(' ').any(|g| g == w || glint_win::near(g, w)));
        if shares && !history.contains(&format!("click {name}")) {
            return format!("{{\"action\":\"click\",\"number\":{n}}}");
        }
    }
    let action = if history.trim().is_empty() {
        "scroll"
    } else {
        "done"
    };
    format!("{{\"action\":\"{action}\",\"number\":0}}")
}

#[async_trait::async_trait]
impl Provider for Weak {
    fn id(&self) -> ProviderId {
        ProviderId::Local
    }
    async fn chat(&self, req: ChatRequest) -> glint_ai::Result<BoxStream<'static, ChatEvent>> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        let prompt = req.messages.last().unwrap().text.clone();
        let text = reply(&prompt);
        self.prompts.lock().unwrap().push(prompt);
        Ok(stream::iter(vec![ChatEvent::TextDelta(text), ChatEvent::Done]).boxed())
    }
}

struct Case {
    name: &'static str,
    goal: &'static str,
    pc: Pc,
    answer: Option<&'static str>,
    ok: fn(&Pc, Status) -> bool,
}

fn cases() -> Vec<Case> {
    let case = |name, goal, pages, ok| Case {
        name,
        goal,
        pc: Pc::new(pages),
        answer: None,
        ok,
    };
    let done_on: fn(&Pc, Status) -> bool = |pc, s| pc.page() == 1 && s == Status::Done;
    let mut all = vec![
        case(
            "simple click",
            "switch to the sound panel",
            vec![
                vec![item("Display", 0), item("Sound", 40).to(1)],
                vec![item("Sound volume", 0)],
            ],
            done_on,
        ),
        case(
            "typo and toggle",
            "turn on blutooth",
            vec![vec![item("Bluetooth", 0)]],
            |pc, s| pc.toggled(0, 0) && s == Status::Done,
        ),
        case(
            "two steps",
            "go to network adapter options",
            vec![
                vec![item("Sound", 0), item("Network", 40).to(1)],
                vec![item("Back", 0).to(0), item("Adapter options", 40).to(2)],
                vec![item("Ethernet", 0)],
            ],
            |pc, s| pc.page() == 2 && s == Status::Done,
        ),
        case(
            "invoke does nothing",
            "turn on airplane mode",
            vec![vec![Item {
                deaf_invoke: true,
                toggles: true,
                ..item("Airplane mode", 0)
            }]],
            |pc, s| pc.toggled(0, 0) && s == Status::Done,
        ),
        case(
            "off screen",
            "go to advanced firewall",
            vec![
                vec![
                    item("Sound", 0),
                    item("Display", 800),
                    item("Power", 1500),
                    item("Advanced firewall", 1700).to(1),
                ],
                vec![item("Rules", 0)],
            ],
            done_on,
        ),
        case(
            "second result",
            "click the second result",
            vec![
                vec![
                    item("Alpha news", 0).role("Link").to(2),
                    item("Beta blog", 40).role("Link").to(1),
                    item("Gamma shop", 80).role("Link").to(3),
                ],
                vec![item("b", 0)],
                vec![item("a", 0)],
                vec![item("g", 0)],
            ],
            done_on,
        ),
        case(
            "dead button",
            "check the reports",
            vec![vec![item("Reports", 0)]],
            |_, s| s != Status::Done,
        ),
        case(
            "no controls, OCR only",
            "click Play",
            vec![vec![], vec![item("Playing", 0)]],
            done_on,
        ),
    ];
    all[1].pc.pages[0][0].toggles = true;
    all[7].pc.ocr = vec![(
        "Play",
        Rect {
            left: 400,
            top: 400,
            right: 480,
            bottom: 430,
        },
        1,
    )];
    let mut two = case(
        "two equal choices",
        "press save",
        vec![
            vec![item("Save", 0).to(2), item("Save", 0).at(700).to(1)],
            vec![item("right", 0)],
            vec![item("left", 0)],
        ],
        done_on,
    );
    two.answer = Some("the right one");
    all.push(two);
    all
}

/// Prints success and model calls per case: `cargo test -p glint-core measure -- --nocapture`.
#[tokio::test(start_paused = true)]
async fn measure() {
    let (mut won, mut asked, total) = (0, 0, cases().len());
    for c in cases() {
        let model = Weak::default();
        let hooks = Hooks {
            answer: c.answer,
            ..Default::default()
        };
        let out = Agent::new(AgentConfig::default())
            .run(c.goal, &model, &c.pc, &hooks)
            .await;
        let ok = (c.ok)(&c.pc, out.status);
        let calls = model.calls.load(Ordering::Relaxed);
        won += usize::from(ok);
        asked += calls;
        println!(
            "{:<24} ok={ok:<5} calls={calls} {:?} {}",
            c.name, out.status, out.text
        );
    }
    println!("TOTAL {won}/{total} model calls {asked}");
}

use crate::op::{Cond, Match, Query, Step, WaitError, color_name, find, wait};
use std::time::Duration;

fn named(m: Match) -> String {
    match m {
        Match::One(c) => format!("{} {}", c.name, c.rect.left),
        Match::Many(l) => format!("{} choices", l.len()),
        Match::None => "none".into(),
    }
}

#[test]
fn finds_by_words_role_color_side_and_order() {
    let blue = Some((30, 90, 220));
    let red = Some((220, 40, 40));
    let button = |x, color| Item {
        color,
        ..item("Go", 0).at(x)
    };
    let pc = Pc::new(vec![vec![
        button(500, blue),
        button(100, blue),
        button(20, red),
        item("Left align", 100),
        item("First link", 200).role("Link"),
        item("Other link", 240).role("Link"),
    ]]);
    assert_eq!(named(find(&pc, "the blue button on the left")), "Go 100");
    assert_eq!(named(find(&pc, "tombol merah")), "Go 20");
    assert_eq!(named(find(&pc, "Left align")), "Left align 100");
    assert_eq!(named(find(&pc, "second link")), "Other link 100");
    assert_eq!(named(find(&pc, "last link")), "Other link 100");
    assert_eq!(named(find(&pc, "go")), "3 choices");
    assert_eq!(named(find(&pc, "green button")), "none");
    assert_eq!(named(find(&pc, "banana")), "none");
    assert_eq!(color_name((250, 250, 250)), "white");
    assert_eq!(color_name((230, 200, 20)), "yellow");
    let q = Query::parse("click on the second result");
    assert_eq!((q.nth, q.name.len()), (Some(2), 0));
}

fn agent() -> Agent {
    Agent::new(AgentConfig::default())
}

#[tokio::test(start_paused = true)]
async fn a_step_list_runs_without_a_model() {
    let pc = Pc::new(vec![
        vec![item("Network", 0).to(1)],
        vec![
            item("Sound", 0),
            item("Display", 850),
            item("Proxy", 1600).to(2),
        ],
        vec![item("Server", 0).role("Edit")],
    ]);
    let hooks = Hooks::default();
    let task = [
        Step::Click("Network".into()),
        Step::ScrollTo("Proxy".into()),
        Step::Click("Proxy".into()),
        Step::Wait(Cond::Appears("Server".into()), 1000),
        Step::Type {
            into: Some("Server".into()),
            text: "example".into(),
        },
        Step::Press("enter".into()),
    ];
    let out = agent().run_steps(&task, &pc, &hooks, None).await;
    assert_eq!((out.status, pc.page()), (Status::Done, 2), "{}", out.text);
    assert!(pc.calls().contains(&"type example".into()));

    let out = agent()
        .run_steps(&[Step::Click("Nowhere".into())], &pc, &hooks, None)
        .await;
    assert_eq!(
        (out.status, out.text.as_str()),
        (Status::Stopped, "I cannot find \"Nowhere\".")
    );
}

#[tokio::test(start_paused = true)]
async fn an_unfound_step_goes_to_the_model() {
    let pc = Pc::new(vec![vec![item("Reload now", 0).to(1)], vec![]]);
    let model = Weak::default();
    agent()
        .run_steps(
            &[Step::Click("reload page".into())],
            &pc,
            &Hooks::default(),
            Some(&model),
        )
        .await;
    assert_eq!(pc.page(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_risky_click_asks_and_is_never_repeated() {
    let pc = Pc::new(vec![vec![item("Delete", 0)]]);
    let hooks = Hooks::default();
    let out = agent()
        .run_steps(&[Step::Click("Delete".into())], &pc, &hooks, None)
        .await;
    assert_eq!(out.status, Status::Stopped);
    assert_eq!(hooks.asked.lock().unwrap().len(), 1);
    assert_eq!(pc.calls(), ["invoke Delete"]);

    let denied = Hooks {
        deny: true,
        ..Default::default()
    };
    let pc = Pc::new(vec![vec![item("Delete", 0)]]);
    agent()
        .run_steps(&[Step::Click("Delete".into())], &pc, &denied, None)
        .await;
    assert!(pc.calls().is_empty());
}

#[tokio::test(start_paused = true)]
async fn scroll_until_and_the_next_one() {
    let pc = Pc::new(vec![vec![
        item("Get report 1", 0),
        item("Get report 2", 40),
        item("Footer", 1800),
    ]]);
    let hooks = Hooks::default();
    let model = Weak::default();
    let out = agent()
        .run("scroll until you see Footer", &model, &pc, &hooks)
        .await;
    assert_eq!(
        (out.status, out.text.as_str()),
        (Status::Done, "Found Footer.")
    );

    // each click opens nothing: the toggle state is the visible effect
    let mut pc = Pc::new(vec![vec![item("Like", 0), item("Like", 40)]]);
    for i in &mut pc.pages[0] {
        i.toggles = true;
    }
    agent()
        .run_steps(
            &[Step::Click("first button Like".into())],
            &pc,
            &hooks,
            None,
        )
        .await;
    let out = agent()
        .run("do the same for the next one", &model, &pc, &hooks)
        .await;
    assert_eq!(out.status, Status::Done, "{}", out.text);
    assert!(pc.toggled(0, 0) && pc.toggled(0, 1));
    assert_eq!(model.calls.load(Ordering::Relaxed), 0);
}

#[tokio::test(start_paused = true)]
async fn waits_end_on_the_condition_a_timeout_or_stop() {
    let pc = Pc::new(vec![vec![item("Ready", 0)]]);
    let stop = StopFlag::default();
    let limit = Duration::from_secs(2);
    let ok = |c| {
        let (pc, stop) = (&pc, &stop);
        async move { wait(pc, &c, limit, stop).await }
    };
    assert_eq!(ok(Cond::Appears("Ready".into())).await, Ok(()));
    assert_eq!(ok(Cond::Gone("Busy".into())).await, Ok(()));
    assert_eq!(ok(Cond::Window("page 0".into())).await, Ok(()));
    assert_eq!(
        ok(Cond::NoWindow("page".into())).await,
        Err(WaitError::Timeout)
    );
    stop.request();
    assert_eq!(
        ok(Cond::Appears("Ready".into())).await,
        Err(WaitError::Stopped)
    );
}

#[tokio::test]
async fn waits_for_a_download_to_finish() {
    let dir = std::env::temp_dir().join(format!("glint-op-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (part, full) = (dir.join("a.zip.crdownload"), dir.join("a.zip"));
    let _ = std::fs::remove_file(&full);
    std::fs::write(&part, "half").unwrap();
    let pc = Pc::new(vec![vec![]]);
    let stop = StopFlag::default();
    let cond = Cond::Download(dir.clone());
    let finish = async {
        tokio::time::sleep(Duration::from_millis(400)).await;
        std::fs::rename(&part, &full).unwrap();
    };
    let (got, ()) = tokio::join!(wait(&pc, &cond, Duration::from_secs(5), &stop), finish);
    assert_eq!(got, Ok(()));
    // nothing new: times out
    assert_eq!(
        wait(&pc, &cond, Duration::from_millis(600), &stop).await,
        Err(WaitError::Timeout)
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test(start_paused = true)]
async fn lost_text_is_typed_again_once() {
    let step = [Step::Type {
        into: Some("Name".into()),
        text: "Ada".into(),
    }];
    for (lost, status) in [(1, Status::Done), (2, Status::Stopped)] {
        let pc = Pc::new(vec![vec![item("Name", 0).role("Edit")]]);
        pc.lost.store(lost, Ordering::Relaxed);
        let out = agent().run_steps(&step, &pc, &Hooks::default(), None).await;
        assert_eq!(out.status, status, "{}", out.text);
        assert_eq!(pc.calls().iter().filter(|c| *c == "type Ada").count(), 2);
    }
}

#[tokio::test(start_paused = true)]
async fn another_window_in_front_stops_the_task() {
    let mut pc = Pc::new(vec![vec![item("Mail", 0).to(1)], vec![item("Reply", 0)]]);
    pc.thief = Some(1);
    let task = [Step::Click("Mail".into()), Step::Click("Reply".into())];
    let out = agent().run_steps(&task, &pc, &Hooks::default(), None).await;
    assert_eq!(out.status, Status::Stopped);
    assert_eq!(pc.calls(), ["invoke Mail"]);
}

#[tokio::test(start_paused = true)]
async fn the_model_hears_the_result_and_done_needs_proof() {
    let pc = Pc::new(vec![
        vec![item("Network", 0).to(1)],
        vec![item("Adapter list", 0).to(2)],
        vec![],
    ]);
    // says "done" after the first click, while "Adapter list" is still there
    struct Early(Weak);
    #[async_trait::async_trait]
    impl Provider for Early {
        fn id(&self) -> ProviderId {
            ProviderId::Local
        }
        async fn chat(&self, req: ChatRequest) -> glint_ai::Result<BoxStream<'static, ChatEvent>> {
            let first = self.0.calls.fetch_add(1, Ordering::Relaxed) == 0;
            let prompt = req.messages.last().unwrap().text.clone();
            self.0.prompts.lock().unwrap().push(prompt);
            let action = if first { "click" } else { "done" };
            let text = format!("{{\"action\":\"{action}\",\"number\":1}}");
            Ok(stream::iter(vec![ChatEvent::TextDelta(text), ChatEvent::Done]).boxed())
        }
    }
    let model = Early(Weak::default());
    let out = agent()
        .run("go to networks adapter", &model, &pc, &Hooks::default())
        .await;
    assert_eq!(out.status, Status::Stopped);
    assert!(out.text.contains("adapter"), "{}", out.text);
    let prompts = model.0.prompts.lock().unwrap();
    assert!(prompts[1].contains("Last result: click Network: window is now \"Page 1\""));
    assert!(prompts[2].contains("Last result: not done"));
}

#[tokio::test(start_paused = true)]
async fn a_second_click_only_when_a_readable_state_stayed_the_same() {
    // a plain button that works with no visible effect must not run twice
    let pc = Pc::new(vec![vec![item("Copy", 0)]]);
    let step = [Step::Click("Copy".into())];
    let out = agent().run_steps(&step, &pc, &Hooks::default(), None).await;
    assert_eq!(
        (out.status, out.text.as_str()),
        (
            Status::Stopped,
            "I clicked Copy, but could not confirm that it did anything."
        )
    );
    assert_eq!(pc.calls(), ["invoke Copy"]);

    // a toggle that stayed off is known not to have worked
    let pc = Pc::new(vec![vec![Item {
        deaf_invoke: true,
        toggles: true,
        ..item("Mute", 0)
    }]]);
    let step = [Step::Click("Mute".into())];
    let out = agent().run_steps(&step, &pc, &Hooks::default(), None).await;
    assert_eq!(out.status, Status::Done, "{}", out.text);
    assert!(pc.toggled(0, 0));
    let clicks = pc
        .calls()
        .iter()
        .filter(|c| c.starts_with("click "))
        .count();
    assert_eq!(clicks, 1);
}

async fn whatsapp(chat: &'static str) -> (Pc, crate::agent::Outcome) {
    let mut pc = Pc::new(vec![
        vec![item(chat, 100).role("ListItem").to(1)],
        vec![item("Type a message to Uncle Paulus", 900).role("Edit")],
    ]);
    pc.app = Some("WhatsApp.exe");
    let said = "open WhatsApp and type to uncle paulus: I'm late";
    let m = crate::commands::parse_message(said).unwrap();
    let out = Agent::new(AgentConfig::default())
        .send_message(&m, &pc, &Hooks::default())
        .await;
    (pc, out)
}

#[tokio::test]
async fn a_message_goes_to_its_chat_and_is_not_sent() {
    let (pc, out) = whatsapp("Uncle Paulus, see you").await;
    assert_eq!(out.status, Status::Done, "{}", out.text);
    assert_eq!(*pc.typed.lock().unwrap(), "I'm late");
    assert!(!pc.calls().iter().any(|c| c.starts_with("press")));
}

#[tokio::test]
async fn an_unknown_chat_gets_no_text() {
    let (pc, out) = whatsapp("Uncle Bob").await;
    assert_eq!(out.status, Status::Stopped);
    assert!(out.text.contains("cannot find a chat"), "{}", out.text);
    assert!(pc.typed.lock().unwrap().is_empty());
}
