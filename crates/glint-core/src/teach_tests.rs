use super::*;
use crate::desktop::{Rect, mock::MockDesktop};
use crate::safety::StopFlag;
use std::sync::Mutex;

fn el(name: &str, role: &str) -> Element {
    Element {
        app: "notepad.exe".into(),
        name: name.into(),
        role: role.into(),
        secret: false,
    }
}

fn typed(r: &mut Recorder, e: &Element, text: &str) {
    for c in text.chars() {
        r.push(Event::Char { el: e.clone(), c });
    }
}

fn key(r: &mut Recorder, e: &Element, chord: &str) {
    r.push(Event::Key {
        el: e.clone(),
        chord: chord.into(),
    });
}

fn click(r: &mut Recorder, e: &Element, at_ms: u32) {
    r.push(Event::Click {
        el: e.clone(),
        right: false,
        at_ms,
    });
}

#[test]
fn records_clicks_text_and_keys() {
    let (file, body) = (el("File", "ListItem"), el("Body", "Edit"));
    let mut r = Recorder::default();
    click(&mut r, &file, 1000);
    click(&mut r, &file, 1200);
    typed(&mut r, &body, "hix");
    key(&mut r, &body, "backspace");
    key(&mut r, &body, "ctrl+s");
    let s = r.finish();
    assert_eq!(s.len(), 3);
    assert!(matches!(s[0], Step::Click { double: true, .. }));
    assert!(matches!(&s[1], Step::Type { text, .. } if text == "hi"));
    let json = serde_json::to_string(&s).unwrap();
    assert_eq!(serde_json::from_str::<Vec<Step>>(&json).unwrap(), s);
}

#[test]
fn never_keeps_secrets() {
    let mut pw = el("Field", "Edit");
    pw.secret = true;
    let mut term = el("Text Area", "Document");
    term.app = "WindowsTerminal.exe".into();
    for field in [pw, el("Kata sandi", "Edit"), el("PIN", "Edit"), term] {
        let mut r = Recorder::default();
        click(&mut r, &field, 0);
        typed(&mut r, &field, "hunter2");
        key(&mut r, &field, "backspace");
        // a late lookup names the next field: still hidden until Tab or a click
        typed(&mut r, &el("Name", "Edit"), "Q9");
        let s = r.finish();
        assert!(matches!(s[..], [Step::Manual { .. }]), "{s:?}");
    }
    // a key or card number typed into a plain field
    for secret in ["sk-abcdefghijklmnop1234", "4111 1111 1111 1111"] {
        let mut r = Recorder::default();
        typed(&mut r, &el("Search", "Edit"), secret);
        let json = serde_json::to_string(&r.finish()).unwrap();
        assert!(!json.contains("abcd") && !json.contains("1111"), "{json}");
    }
    let mut r = Recorder::default();
    typed(&mut r, &el("Shipping", "Edit"), "see you 12");
    assert!(matches!(r.finish()[..], [Step::Type { .. }]));
}

struct Hooks {
    answer: bool,
    stop: StopFlag,
    asked: Mutex<Vec<String>>,
}

fn hooks(answer: bool) -> Hooks {
    Hooks {
        answer,
        stop: StopFlag::default(),
        asked: Mutex::default(),
    }
}

#[async_trait::async_trait]
impl UiHooks for Hooks {
    fn stop(&self) -> &StopFlag {
        &self.stop
    }
    fn status(&self, _: &str) {}
    async fn approve(&self, q: &str, _: Risk) -> bool {
        self.asked.lock().unwrap().push(q.into());
        self.answer
    }
    async fn ask(&self, _: &str) -> Option<String> {
        None
    }
}

fn control(id: &str, name: &str, role: &str, top: i32) -> Control {
    Control {
        id: id.into(),
        name: name.into(),
        role: role.into(),
        rect: Rect {
            left: 0,
            top,
            right: 10,
            bottom: top + 10,
        },
        selected: None,
    }
}

fn desk() -> MockDesktop {
    MockDesktop {
        controls: vec![
            control("b", "Beta", "ListItem", 20),
            control("a", "Alpha", "ListItem", 0),
            control("e", "Body", "Edit", 40),
            control("s", "Send", "Button", 60),
        ],
        ..Default::default()
    }
}

fn steps() -> Vec<Step> {
    let mut r = Recorder::default();
    click(&mut r, &el("Alpha", "ListItem"), 0);
    typed(&mut r, &el("Body", "Edit"), "ok");
    click(&mut r, &el("Send", "Button"), 5000);
    r.finish()
}

#[tokio::test]
async fn replays_and_asks_before_send() {
    let (d, h) = (desk(), hooks(true));
    replay(&steps(), 0, &d, &h, "en", 1).await.unwrap();
    assert_eq!(d.calls(), ["invoke a", "invoke e", "type ok", "invoke s"]);
    assert_eq!(h.asked.lock().unwrap().len(), 1);

    let (d, h) = (desk(), hooks(false));
    assert!(replay(&steps(), 0, &d, &h, "en", 1).await.is_err());
    assert_eq!(d.calls().len(), 3);
}

#[tokio::test]
async fn next_item_moves_down_the_list_and_then_stops() {
    let (d, h) = (desk(), hooks(true));
    replay(&steps(), 1, &d, &h, "en", 1).await.unwrap();
    assert_eq!(d.calls()[0], "invoke b");

    let d = desk();
    let e = replay(&steps(), 2, &d, &h, "en", 1).await.unwrap_err();
    assert!(e.contains("no next item") && d.calls().is_empty(), "{e}");
}

#[tokio::test]
async fn stops_on_a_mismatch() {
    let h = hooks(true);
    let on = |app: &str, name: &str| Target {
        app: app.into(),
        name: name.into(),
        role: "Button".into(),
    };
    let click = |on| {
        vec![Step::Click {
            on,
            right: false,
            double: false,
        }]
    };
    for (target, why) in [
        (on("notepad.exe", "Gone"), "cannot find"),
        (on("chrome.exe", "Send"), "not in front"),
    ] {
        let d = desk();
        // "Send" asks first; the answer is yes, the check still stops it
        let e = replay(&click(target), 0, &d, &h, "en", 1)
            .await
            .unwrap_err();
        assert!(e.contains(why) && d.calls().is_empty(), "{e}");
    }
    let mut d = desk();
    d.controls.push(control("s2", "Send", "Button", 80));
    let e = replay(&click(on("notepad.exe", "Send")), 0, &d, &h, "en", 1)
        .await
        .unwrap_err();
    assert!(e.contains("more than one"), "{e}");
}

#[test]
fn phrases() {
    assert_eq!(parse("Watch me."), Some(Phrase::Start));
    assert_eq!(parse("perhatikan saya"), Some(Phrase::Start));
    assert_eq!(parse("selesai"), Some(Phrase::Stop));
    assert_eq!(parse("repeat for the next item"), Some(Phrase::Next));
    assert_eq!(
        parse("simpan langkah sebagai Faktur"),
        Some(Phrase::Save("faktur".into()))
    );
    assert_eq!(parse("stop recording"), None);
}

#[tokio::test]
async fn the_live_screen_can_make_a_taught_step_ask() {
    let on = |app: &str, name: &str, role: &str| Target {
        app: app.into(),
        name: name.into(),
        role: role.into(),
    };
    // taught in a text field, but a mail in the list has the keyboard now
    let delete = vec![Step::Key {
        on: on("outlook.exe", "Subject", "Edit"),
        chord: "delete".into(),
    }];
    assert_eq!(risk(&delete[0]), Risk::Other);
    let confirm = vec![Step::Click {
        on: on("chrome.exe", "Confirm", "Button"),
        right: false,
        double: false,
    }];
    assert_eq!(risk(&confirm[0]), Risk::Other);
    for (steps, app, title, focus, asks) in [
        (&delete, "outlook.exe", "", ("Other", "Invoice"), true),
        (&delete, "outlook.exe", "", ("Edit", "Subject"), false),
        (&confirm, "chrome.exe", "Checkout", ("Edit", ""), true),
        (&confirm, "chrome.exe", "Sign up", ("Edit", ""), false),
    ] {
        let d = MockDesktop {
            app: app.into(),
            title: title.into(),
            controls: vec![control("c1", "Confirm", "Button", 10)],
            on: Some(Found {
                role: focus.0.into(),
                name: focus.1.into(),
            }),
            ..Default::default()
        };
        let done = replay(steps, 0, &d, &hooks(false), "en", 1).await;
        assert_eq!(done.is_err(), asks, "{app} {title} {focus:?}");
        assert_eq!(d.calls().is_empty(), asks, "{app} {title} {focus:?}");
    }
    let typed = Step::Type {
        on: on("chrome.exe", "Inbox", "Document"),
        text: "#".into(),
    };
    assert_eq!(risk(&typed), Risk::Unknown);
}
