//! Fake monitors and a fake window list. No real window is touched.
use super::*;
use crate::commands::{Command, local, parse_chain};
use crate::desktop::mock::MockDesktop;
use std::sync::Mutex;

fn r(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
    Rect {
        left,
        top,
        right,
        bottom,
    }
}

/// A landscape primary and a portrait second monitor at x=1920, y=-209.
struct Fake {
    windows: Mutex<Vec<Win>>,
    log: Mutex<Vec<String>>,
    file: PathBuf,
}

impl Fake {
    fn new(apps: &[&str]) -> Fake {
        let windows = apps
            .iter()
            .enumerate()
            .map(|(i, a)| Win {
                hwnd: i as isize + 1,
                pid: i as u32 + 100,
                app: format!("{a}.exe"),
                title: format!("x - {a}"),
                frame: r(100, 100, 900, 700),
                ..Default::default()
            })
            .collect();
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        Fake {
            windows: Mutex::new(windows),
            log: Mutex::default(),
            file: std::env::temp_dir().join(format!("glint-layouts-{}-{n}", std::process::id())),
        }
    }
    fn note(&self, s: String) -> DResult<()> {
        self.log.lock().unwrap().push(s);
        Ok(())
    }
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }
}

impl WinSys for Fake {
    fn monitors(&self) -> Vec<Rect> {
        vec![r(0, 0, 1920, 1032), r(1920, -209, 3000, 1711)]
    }
    fn windows(&self) -> Vec<Win> {
        self.windows.lock().unwrap().clone()
    }
    fn place(&self, h: isize, t: Rect) -> DResult<()> {
        self.note(format!(
            "place {h} {},{},{},{}",
            t.left, t.top, t.right, t.bottom
        ))
    }
    fn show(&self, h: isize, how: Show) -> DResult<()> {
        self.note(format!("show {h} {how:?}"))
    }
    fn close(&self, h: isize) -> DResult<()> {
        self.note(format!("close {h}"))
    }
    fn kill(&self, pid: u32) -> DResult<()> {
        self.note(format!("kill {pid}"))
    }
    fn layouts_file(&self) -> Option<PathBuf> {
        Some(self.file.clone())
    }
}

fn p(text: &str) -> Option<WinCmd> {
    match local(text, &|n| n == "figma") {
        Some(Command::Window(w)) => Some(w),
        _ => None,
    }
}

fn split(apps: &[&str], monitor: Option<usize>, stack: Option<bool>) -> Option<WinCmd> {
    Some(WinCmd::Split {
        apps: apps.iter().map(|a| a.to_string()).collect(),
        monitor: monitor.map(Mon::Index),
        stack,
    })
}

fn place(app: &str, spot: Option<Spot>, monitor: Option<Mon>) -> Option<WinCmd> {
    Some(WinCmd::Place {
        app: app.into(),
        spot,
        monitor,
    })
}

#[test]
fn phrases() {
    assert_eq!(
        p("Split cloud and Chrome on my first monitor horizontally."),
        split(&["cloud", "chrome"], Some(0), Some(false))
    );
    assert_eq!(
        p("split cloud and chrome horizontally on my first monitor"),
        split(&["cloud", "chrome"], Some(0), Some(false))
    );
    assert_eq!(
        p("spit chrome, figma and word on the second screen vertically"),
        split(&["chrome", "figma", "word"], Some(1), Some(true))
    );
    assert_eq!(
        p("tolong bagi chrome dan claude di layar 2 atas bawah"),
        split(&["chrome", "claude"], Some(1), Some(true))
    );
    assert_eq!(
        p("split chrome and word"),
        split(&["chrome", "word"], None, None)
    );
    let second = Some(Mon::Index(1));
    for t in [
        "move chrome to monitor 2",
        "move chrome to monitor two",
        "move chrome to monitor to",
        "pindahkan chrome ke monitor kedua",
        "send chrome to my second monitor",
    ] {
        assert_eq!(p(t), place("chrome", None, second), "{t}");
    }
    assert_eq!(
        p("move chrome to the left half"),
        place("chrome", Some(Spot::Left), None)
    );
    assert_eq!(
        p("geser chrome ke kanan"),
        place("chrome", Some(Spot::Right), None)
    );
    assert_eq!(
        p("put word on the middle third of monitor 2"),
        place("word", Some(Spot::MiddleThird), second)
    );
    assert_eq!(p("center figma"), place("figma", Some(Spot::Center), None));
    assert_eq!(
        p("move this to the other monitor"),
        place("this", None, Some(Mon::Other))
    );
    let show = |a: &str, how| Some(WinCmd::Show(a.into(), how));
    assert_eq!(p("minimize chrome"), show("chrome", Show::Minimize));
    assert_eq!(p("miniminze chrome"), show("chrome", Show::Minimize));
    assert_eq!(p("perbesar chrome"), show("chrome", Show::Maximize));
    assert_eq!(p("full screen chrome"), show("chrome", Show::Maximize));
    assert_eq!(p("restore chrome"), show("chrome", Show::Restore));
    assert_eq!(
        p("minimize all except chrome"),
        Some(WinCmd::MinimizeOthers("chrome".into()))
    );
    assert_eq!(p("close chrome"), Some(WinCmd::Close("chrome".into())));
    for t in ["force close chrome", "tutup paksa chrome", "kill chrome"] {
        assert_eq!(p(t), Some(WinCmd::ForceClose("chrome".into())), "{t}");
    }
    assert_eq!(p("swap them"), Some(WinCmd::Swap(None)));
    assert_eq!(
        p("swap chrome and word"),
        Some(WinCmd::Swap(Some(("chrome".into(), "word".into()))))
    );
    let save = Some(WinCmd::SaveLayout("coding".into()));
    assert_eq!(p("save this layout as coding"), save);
    assert_eq!(p("simpan tata letak ini sebagai coding"), save);
    let open = Some(WinCmd::OpenLayout("coding".into()));
    assert_eq!(p("open my coding layout"), open);
    assert_eq!(p("buka layout coding"), open);
}

#[test]
fn other_commands_stay() {
    for t in [
        "minimize",
        "maximize",
        "perkecil jendela",
        "close window",
        "close tab",
        "close the deal",
        "full screen",
        "layar penuh",
        "kecilkan volume",
        "switch window",
        "kembalikan",
        "move the cursor to the left",
        "split the bill and tip",
        "type close chrome",
        "open keyboard layout",
        "show desktop",
    ] {
        assert_eq!(p(t), None, "{t}");
    }
}

#[test]
fn a_chain_takes_window_commands() {
    let c = parse_chain("open chrome and split chrome and claude", &|_| false).unwrap();
    assert_eq!(c.len(), 2);
    assert!(matches!(c[1], Command::Window(WinCmd::Split { .. })));
}

#[tokio::test]
async fn places_on_each_monitor() {
    let sys = Fake::new(&["chrome", "claude"]);
    let d = MockDesktop::default();
    run(
        &p("split cloud and chrome on my first monitor").unwrap(),
        &sys,
        &d,
    )
    .await
    .unwrap();
    assert_eq!(
        sys.take(),
        ["place 2 0,0,960,1032", "place 1 960,0,1920,1032"]
    );
    // the portrait monitor stacks, unless told otherwise
    run(
        &p("split chrome and claude on monitor 2").unwrap(),
        &sys,
        &d,
    )
    .await
    .unwrap();
    assert_eq!(
        sys.take(),
        ["place 1 1920,-209,3000,751", "place 2 1920,751,3000,1711"]
    );
    run(
        &p("split chrome and claude on monitor 2 horizontally").unwrap(),
        &sys,
        &d,
    )
    .await
    .unwrap();
    assert_eq!(
        sys.take(),
        ["place 1 1920,-209,2460,1711", "place 2 2460,-209,3000,1711"]
    );
    run(&p("move chrome to the right third").unwrap(), &sys, &d)
        .await
        .unwrap();
    assert_eq!(sys.take(), ["place 1 1280,0,1920,1032"]);
    run(&p("center chrome").unwrap(), &sys, &d).await.unwrap();
    assert_eq!(sys.take(), ["place 1 560,216,1360,816"]);
    let err = run(&p("move chrome to monitor 3").unwrap(), &sys, &d).await;
    assert_eq!(err, Err("There is no monitor 3.".into()));
    assert!(sys.take().is_empty());
}

#[tokio::test]
async fn show_close_and_protection() {
    let sys = Fake::new(&["chrome", "claude", "explorer", "glint"]);
    let d = MockDesktop::default();
    run(&p("minimize all except claude").unwrap(), &sys, &d)
        .await
        .unwrap();
    assert_eq!(
        sys.take(),
        ["show 1 Minimize", "show 3 Minimize", "show 4 Minimize"]
    );
    run(&p("close chrome").unwrap(), &sys, &d).await.unwrap();
    run(&p("force close chrome").unwrap(), &sys, &d)
        .await
        .unwrap();
    assert_eq!(sys.take(), ["close 1", "kill 100"]);
    for t in ["explorer", "this"] {
        sys.windows
            .lock()
            .unwrap()
            .rotate_left(if t == "this" { 2 } else { 0 });
        let e = run(&WinCmd::ForceClose(t.into()), &sys, &d).await;
        assert!(e.unwrap_err().starts_with("Glint does not"), "{t}");
    }
    let e = run(&WinCmd::ForceClose("glint".into()), &sys, &d).await;
    assert!(e.is_err());
    assert!(sys.take().is_empty());
    let force = WinCmd::ForceClose("chrome".into());
    assert!(force.always_ask());
    assert!(force.question().contains("Unsaved work will be lost"));
}

#[tokio::test]
async fn a_missing_app_is_started() {
    let sys = Fake::new(&["chrome"]);
    let d = MockDesktop::default();
    let cmd = p("split chrome and notepad").unwrap();
    let both = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let mut w = sys.windows.lock().unwrap();
        w.push(Win {
            hwnd: 9,
            app: "notepad.exe".into(),
            ..Default::default()
        });
    };
    let (done, ()) = tokio::join!(run(&cmd, &sys, &d), both);
    done.unwrap();
    assert_eq!(d.calls(), ["open notepad"]);
    assert_eq!(sys.take().len(), 2);
}

#[tokio::test]
async fn layouts_round_trip() {
    let sys = Fake::new(&["chrome", "claude"]);
    let d = MockDesktop::default();
    {
        let mut w = sys.windows.lock().unwrap();
        w[0].frame = r(0, 0, 960, 1032);
        w[1].frame = r(1920, -209, 3000, 751);
        w[1].monitor = 1;
    }
    run(&p("save this layout as coding").unwrap(), &sys, &d)
        .await
        .unwrap();
    run(&p("open my coding layout").unwrap(), &sys, &d)
        .await
        .unwrap();
    assert_eq!(
        sys.take(),
        ["place 1 0,0,960,1032", "place 2 1920,-209,3000,751"]
    );
    let e = run(&WinCmd::OpenLayout("none".into()), &sys, &d).await;
    assert_eq!(e, Err("No layout named none.".into()));
    std::fs::remove_file(&sys.file).ok();
}

#[tokio::test]
async fn close_finds_any_running_program_and_asks_when_unsure() {
    let sys = Fake::new(&["blender", "krita", "kritacli", "blender", "svchost"]);
    {
        let mut w = sys.windows.lock().unwrap();
        w[0].product = "Blender".into();
        w[1].product = "Krita Painting".into();
        w[2].product = "Krita Console".into();
    }
    let d = MockDesktop::default();
    let close = |n: &str| WinCmd::Close(n.into());
    // every window of the app, found by a misheard name
    run(&close("blendr"), &sys, &d).await.unwrap();
    assert_eq!(sys.take(), ["close 1", "close 4"]);
    run(&close("krita painting"), &sys, &d).await.unwrap();
    assert_eq!(sys.take(), ["close 2"]);
    let e = run(&WinCmd::Close("krit".into()), &sys, &d).await;
    assert!(e.is_err());
    // no program is named krita, two products hold the word
    {
        let mut w = sys.windows.lock().unwrap();
        w[1].app = "a.exe".into();
        w[2].app = "b.exe".into();
    }
    sys.take();
    let e = run(&close("krita"), &sys, &d).await.unwrap_err();
    assert!(e.starts_with("More than one program"), "{e}");
    let e = run(&close("svchost"), &sys, &d).await.unwrap_err();
    assert!(e.starts_with("Glint does not close"), "{e}");
    assert!(sys.take().is_empty());
}

#[test]
fn the_close_question_names_program_and_window() {
    let sys = Fake::new(&["chrome", "chrome"]);
    let d = MockDesktop::default();
    let cmd = WinCmd::Close("chrome".into());
    let q = cmd.named(&closing("chrome", &sys, &d).unwrap()).unwrap();
    assert_eq!(
        q,
        "close chrome (program chrome, window \"x - chrome\" and 1 more)"
    );
    assert!(closing("nosuch", &sys, &d).is_err());
}

#[test]
fn a_grid_covers_the_screen_once() {
    for area in [
        Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
        },
        Rect {
            left: 0,
            top: 0,
            right: 1080,
            bottom: 1920,
        },
    ] {
        for n in 1..=MAX_TILES {
            let cells = grid(area, n);
            assert_eq!(cells.len(), n);
            let sum: i32 = cells.iter().map(|r| r.width() * r.height()).sum();
            assert_eq!(sum, area.width() * area.height(), "{n}");
        }
    }
}

#[tokio::test]
async fn split_all_windows_of_a_monitor() {
    for (text, mon) in [
        (
            "split all my windows on my first monitor",
            Some(Mon::Index(0)),
        ),
        ("split all windows", None),
        ("bagi semua jendela di layar 2", Some(Mon::Index(1))),
    ] {
        assert_eq!(p(text), Some(WinCmd::Tile(mon)), "{text}");
    }
    let sys = Fake::new(&["chrome", "word", "excel"]);
    {
        let mut w = sys.windows.lock().unwrap();
        w.iter_mut().for_each(|w| w.monitor = 0);
        w[1].minimized = true;
    }
    let d = MockDesktop::default();
    run(&WinCmd::Tile(Some(Mon::Index(0))), &sys, &d)
        .await
        .unwrap();
    assert_eq!(
        sys.take(),
        ["place 1 0,0,960,1032", "place 3 960,0,1920,1032"]
    );
}
