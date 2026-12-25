//! The see and act loop on a fake desktop that has pixels, slow reads and several windows.
use crate::agent::{Agent, AgentConfig, Outcome, Status};
use crate::desktop::{Badge, Button, Control, DResult, Desktop, Dir, Rect, WindowInfo};
use crate::router::{Look, settle_after, wait_change};
use crate::safety::{Risk, StopFlag, UiHooks};
use futures_util::StreamExt;
use futures_util::stream::{self, BoxStream};
use glint_ai::{ChatEvent, ChatRequest, Provider, ProviderId, ToolCall};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;
use tokio::time::Instant;

const GLINT: isize = 99;

/// What the user sees now.
#[derive(Clone, Default)]
struct Now {
    app: &'static str,
    title: &'static str,
    front: isize,
    list: Vec<Control>,
    canvas: u8,
}

/// `react` gets the name of each action and changes the screen.
struct Site {
    now: Mutex<Now>,
    react: fn(&str, &mut Now),
    /// Programs with an open window.
    open: Vec<&'static str>,
    /// A video plays: each glance is another picture.
    video: bool,
    /// How long one read of the list blocks.
    read_ms: u64,
    user_mouse: bool,
    covered: bool,
    reads: Mutex<usize>,
    glances: Mutex<u8>,
    log: Mutex<Vec<String>>,
    times: Mutex<Vec<String>>,
}

fn control(name: &str, top: i32) -> Control {
    Control {
        id: format!("{name}{top}"),
        name: name.into(),
        role: "Button".into(),
        rect: Rect {
            left: 0,
            top,
            right: 100,
            bottom: top + 30,
        },
        selected: None,
    }
}

fn site(names: &[&str], react: fn(&str, &mut Now)) -> Site {
    let rows = names.iter().enumerate();
    Site {
        now: Mutex::new(Now {
            app: "app.exe",
            title: "",
            front: 1,
            list: rows.map(|(i, n)| control(n, i as i32 * 100)).collect(),
            canvas: 0,
        }),
        react,
        open: vec!["app.exe", "chrome.exe"],
        video: false,
        read_ms: 0,
        user_mouse: false,
        covered: false,
        reads: Mutex::default(),
        glances: Mutex::default(),
        log: Mutex::default(),
        times: Mutex::default(),
    }
}

impl Site {
    fn did(&self, what: String) -> DResult<()> {
        (self.react)(&what, &mut self.now.lock().unwrap());
        self.log.lock().unwrap().push(what);
        Ok(())
    }
    fn calls(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

impl Desktop for Site {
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
        self.screenshot(0)
    }
    fn foreground(&self) -> DResult<WindowInfo> {
        let now = self.now.lock().unwrap();
        Ok(WindowInfo {
            app: now.app.into(),
            title: now.title.into(),
            ..Default::default()
        })
    }
    fn controls(&self) -> DResult<Vec<Control>> {
        *self.reads.lock().unwrap() += 1;
        std::thread::sleep(Duration::from_millis(self.read_ms));
        Ok(self.now.lock().unwrap().list.clone())
    }
    fn glance(&self) -> Option<Vec<u8>> {
        let mut n = self.glances.lock().unwrap();
        *n = n.wrapping_add(100);
        let video = if self.video { *n } else { 0 };
        Some(vec![self.now.lock().unwrap().canvas, video, 0, 0])
    }
    fn window_titles(&self) -> Vec<String> {
        self.open.iter().map(|a| format!("Title {a}")).collect()
    }
    fn front(&self) -> Option<isize> {
        Some(self.now.lock().unwrap().front)
    }
    fn focus(&self, window: isize) {
        let mut now = self.now.lock().unwrap();
        (now.front, now.app) = (window, "app.exe");
    }
    fn timing(&self, line: &str) {
        self.times.lock().unwrap().push(line.into());
    }
    fn point_of(&self, _: &str) -> DResult<Option<(i32, i32)>> {
        match self.covered {
            true => Err("covered".into()),
            false => Ok(None),
        }
    }
    fn invoke(&self, id: &str) -> DResult<()> {
        self.did(format!("invoke {id}"))
    }
    fn click(&self, x: i32, y: i32, _: Button, _: bool) -> DResult<()> {
        self.did(format!("click {x},{y}"))
    }
    fn type_text(&self, t: &str) -> DResult<()> {
        self.did(format!("type {t}"))
    }
    fn press_key(&self, c: &str) -> DResult<()> {
        self.did(format!("press {c}"))
    }
    fn scroll(&self, d: Dir, _: i32) -> DResult<()> {
        self.did(format!("scroll {}", d.as_str()))
    }
    fn open_app(&self, n: &str) -> DResult<()> {
        self.did(format!("open {n}"))
    }
    fn open_url(&self, u: &str) -> DResult<()> {
        self.did(format!("url {u}"))
    }
    fn user_active_since(&self, _: u64) -> bool {
        false
    }
    fn user_input_since(&self, _: u64) -> bool {
        self.user_mouse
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

/// Replies in order. None never answers.
struct Script(Mutex<VecDeque<Option<Vec<ToolCall>>>>);

#[async_trait::async_trait]
impl Provider for Script {
    fn id(&self) -> ProviderId {
        ProviderId::Openai
    }
    async fn chat(&self, _: ChatRequest) -> glint_ai::Result<BoxStream<'static, ChatEvent>> {
        let Some(calls) = self.0.lock().unwrap().pop_front().flatten() else {
            return Ok(stream::pending().boxed());
        };
        let calls = calls.into_iter().map(ChatEvent::ToolCall);
        Ok(stream::iter(calls.chain([ChatEvent::Done]).collect::<Vec<_>>()).boxed())
    }
}

fn call(name: &str, arguments: Value) -> ToolCall {
    ToolCall {
        id: name.into(),
        name: name.into(),
        arguments,
        extra: None,
    }
}

fn click(target: &str) -> ToolCall {
    call("click", json!({ "target": target }))
}

/// The user clicks into the answer box of Glint, then answers.
struct Hooks<'a>(StopFlag, &'a Site);

#[async_trait::async_trait]
impl UiHooks for Hooks<'_> {
    fn stop(&self) -> &StopFlag {
        &self.0
    }
    fn status(&self, _: &str) {}
    /// The user says yes at once, and the list has already moved on.
    async fn approve(&self, _: &str, _: Risk) -> bool {
        (self.1.react)("approved", &mut self.1.now.lock().unwrap());
        true
    }
    async fn ask(&self, _: &str) -> Option<String> {
        let mut now = self.1.now.lock().unwrap();
        (now.front, now.app) = (GLINT, "glint.exe");
        Some("blue".into())
    }
}

/// Run the replies, then "done".
async fn run(d: &Site, replies: Vec<Vec<ToolCall>>) -> Outcome {
    let done = vec![call("done", json!({ "summary": "finished" }))];
    let replies = replies.into_iter().chain([done]).map(Some).collect();
    Agent::new(AgentConfig::default())
        .run(
            "do the thing",
            &Script(Mutex::new(replies)),
            d,
            &Hooks(StopFlag::default(), d),
        )
        .await
}

fn nothing(_: &str, _: &mut Now) {}

/// Each click shows another list.
fn next_page(what: &str, now: &mut Now) {
    if what.starts_with("invoke") {
        now.canvas += 50;
        now.list.push(control("More", 900));
    }
}

fn draws(_: &str, now: &mut Now) {
    now.canvas = now.canvas.wrapping_add(50);
}

fn opens_chrome(what: &str, now: &mut Now) {
    if what.starts_with("invoke Mail") {
        *now = Now {
            title: now.title,
            app: "chrome.exe",
            front: 2,
            list: vec![control("Compose", 0)],
            canvas: 90,
        };
    }
}

#[tokio::test]
async fn slow_reads_do_not_stretch_the_limit() {
    let mut d = site(&["Go"], nothing);
    d.read_ms = 150;
    let before = Look::new(&d);
    let start = Instant::now();
    assert!(!wait_change(&d, &before.screen, 500).await);
    assert!(!settle_after(&d, &before, 500).await.0);
    let took = start.elapsed().as_millis();
    assert!((1000..1700).contains(&took), "{took}");
}

#[tokio::test(start_paused = true)]
async fn a_canvas_or_a_video_click_settles_early() {
    for video in [false, true] {
        let mut d = site(&["Canvas"], draws);
        d.video = video;
        let before = Look::new(&d);
        d.invoke("x").unwrap();
        let start = Instant::now();
        assert!(settle_after(&d, &before, 1500).await.0);
        let took = start.elapsed().as_millis();
        assert!(took < 700, "{video} {took}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_canvas_click_does_not_cancel_the_batch_but_a_dead_click_does() {
    let batch = || {
        vec![vec![
            click("Canvas"),
            call("type_text", json!({ "text": "a" })),
        ]]
    };
    let d = site(&["Canvas"], draws);
    run(&d, batch()).await;
    assert_eq!(d.calls(), ["invoke Canvas0", "type a"]);
    let d = site(&["Canvas"], nothing);
    run(&d, batch()).await;
    assert_eq!(d.calls(), ["invoke Canvas0"]);
}

#[test]
fn a_blinking_text_cursor_is_no_change() {
    use crate::router::differs;
    let of = |cells: [u8; 4]| Some(cells.to_vec());
    assert!(!differs(&of([200; 4]), &of([190, 192, 200, 200])));
    assert!(differs(&of([200; 4]), &of([190, 190, 190, 200])));
    assert!(differs(&of([200; 4]), &of([170, 200, 200, 200])));
    assert!(differs(&of([200; 4]), &Some(vec![200; 6])));
    assert!(!differs(&None, &None));
}

#[tokio::test(start_paused = true)]
async fn a_listed_click_reads_the_list_twice() {
    let first = {
        let d = site(&["One", "Two"], next_page);
        run(&d, vec![]).await;
        *d.reads.lock().unwrap()
    };
    for replies in [
        vec![vec![click("One")], vec![click("Two")]],
        vec![vec![click("One"), click("Two")]],
    ] {
        let d = site(&["One", "Two"], next_page);
        let out = run(&d, replies).await;
        assert_eq!(out.status, Status::Done);
        assert_eq!(d.calls(), ["invoke One0", "invoke Two100"]);
        let clicks = *d.reads.lock().unwrap() - first;
        assert!(clicks <= 4, "{clicks} reads for two clicks");
    }
}

#[tokio::test(start_paused = true)]
async fn an_old_look_is_never_used() {
    let d = site(&["One"], nothing);
    let look = Look::new(&d);
    assert!(look.holds(&d));
    d.now.lock().unwrap().canvas = 90;
    assert!(!look.holds(&d));
    let look = Look::new(&d);
    d.now.lock().unwrap().app = "chat.exe";
    assert!(!look.holds(&d));
    let look = Look::new(&d);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert!(!look.holds(&d));
}

#[tokio::test(start_paused = true)]
async fn an_approved_click_uses_a_new_list() {
    // a row came in above: the same button now has another place and id
    let d = site(&["One", "Delete"], |what, now| {
        now.canvas = now.canvas.wrapping_add(50);
        if what == "approved" {
            now.list = vec![
                control("New", 0),
                control("One", 100),
                control("Delete", 200),
            ];
        }
    });
    let number = || call("click", json!({ "number": 2 }));
    run(&d, vec![vec![number()]]).await;
    assert_eq!(d.calls(), ["invoke Delete200"]);
    // it is gone: nothing is clicked
    let d = site(&["One", "Delete"], |_, now| now.list.truncate(1));
    run(&d, vec![vec![number()]]).await;
    assert!(d.calls().is_empty(), "{:?}", d.calls());
}

#[tokio::test(start_paused = true)]
async fn a_yes_does_not_cover_a_page_that_turned_into_a_checkout() {
    let send = |react| {
        let d = site(&["Send"], react);
        d.now.lock().unwrap().app = "chrome.exe";
        d
    };
    let d = send(nothing);
    run(&d, vec![vec![click("Send")]]).await;
    assert_eq!(d.calls(), ["invoke Send0"]);
    let d = send(|what, now| {
        if what == "approved" {
            now.title = "Checkout - Shop";
        }
    });
    run(&d, vec![vec![click("Send")]]).await;
    assert!(d.calls().is_empty(), "{:?}", d.calls());
}

#[tokio::test(start_paused = true)]
async fn a_question_gives_the_focus_back() {
    let d = site(&["One"], next_page);
    let ask = call("ask_user", json!({ "question": "Which color?" }));
    let out = run(&d, vec![vec![ask], vec![click("One")]]).await;
    assert_eq!((out.status, d.front()), (Status::Done, Some(1)));
    assert_eq!(d.calls(), ["invoke One0"]);
}

#[tokio::test(start_paused = true)]
async fn the_task_follows_its_own_click_only() {
    // the rest of the reply was planned for the old app, so it does not run in the new one
    let replies = || {
        let text = call("type_text", json!({ "text": "a" }));
        vec![vec![click("Mail"), text], vec![click("Compose")]]
    };
    let d = site(&["Mail"], opens_chrome);
    let out = run(&d, replies()).await;
    assert_eq!(out.status, Status::Done, "{}", out.text);
    assert_eq!(d.calls(), ["invoke Mail0", "invoke Compose0"]);

    // the user touched the mouse, or the old window is gone and showed what was behind it
    let mut user = site(&["Mail"], opens_chrome);
    user.user_mouse = true;
    let mut closed = site(&["Mail"], opens_chrome);
    closed.open = vec!["chrome.exe"];
    for d in [user, closed] {
        let out = run(&d, replies()).await;
        assert_eq!(out.status, Status::Stopped);
        assert_eq!(d.calls(), ["invoke Mail0"]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_batch_goes_on_while_its_target_is_still_there() {
    let point = || {
        let at = call("click", json!({ "x": 50, "y": 110 }));
        vec![vec![click("One"), at]]
    };
    // the list grew, but the control under the point is the same one
    let d = site(&["One", "Two"], next_page);
    run(&d, point()).await;
    assert_eq!(d.calls(), ["invoke One0", "click 50,110"]);
    let mut d = site(&["One", "Two"], next_page);
    d.covered = true;
    run(&d, point()).await;
    assert_eq!(d.calls(), ["invoke One0"]);
    // another control moved under it
    let d = site(&["One", "Two"], |_, now| {
        now.canvas = 90;
        now.list[1] = control("Delete", 100);
    });
    run(&d, point()).await;
    assert_eq!(d.calls(), ["invoke One0"]);
    // the first of three rows went away, so "number 2" is another row now
    let d = site(&["Row", "Row", "Row"], |_, now| {
        now.canvas = 90;
        now.list.remove(0);
    });
    let number = |n: u32| call("click", json!({ "number": n }));
    run(&d, vec![vec![number(1), number(2)]]).await;
    assert_eq!(d.calls(), ["invoke Row0"]);
}

#[tokio::test(start_paused = true)]
async fn a_stopped_turn_leaves_its_times_in_the_log() {
    let d = site(&["One"], next_page);
    let model = Script(Mutex::new([Some(vec![click("One")]), None].into()));
    let (agent, hooks) = (
        Agent::new(AgentConfig::default()),
        Hooks(StopFlag::default(), &d),
    );
    let run = agent.run("do the thing", &model, &d, &hooks);
    // the app drops the run on Stop
    assert!(
        tokio::time::timeout(Duration::from_secs(5), run)
            .await
            .is_err()
    );
    let times = d.times.lock().unwrap();
    assert_eq!(times.len(), 2, "{times:?}");
    assert!(times[0].starts_with("time turn=1 controls=") && times[0].contains(" settle="));
    assert!(times[1].contains(" model=4"), "{times:?}");
    assert!(!times[0].contains("One"));
}
