use super::*;
use crate::config::AskBefore;
use crate::desktop::mock::MockDesktop;
use crate::safety::StopFlag;
use std::sync::Mutex;

fn p(s: &str) -> Option<Tool> {
    parse(s, &Map::new())
}

fn temp(name: &str) -> PathBuf {
    let n = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("glint-tools-{name}-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[derive(Default)]
struct Fake {
    clip: Mutex<Option<String>>,
    seq: Mutex<u32>,
    draft: Mutex<Option<String>>,
    log: Mutex<Vec<String>>,
}

#[async_trait]
impl Host for Fake {
    fn clipboard(&self) -> Option<String> {
        self.clip.lock().unwrap().clone()
    }
    fn set_clipboard(&self, t: &str) -> Result<(), String> {
        *self.clip.lock().unwrap() = Some(t.into());
        *self.seq.lock().unwrap() += 1;
        self.log.lock().unwrap().push(format!("set {t}"));
        Ok(())
    }
    fn clipboard_seq(&self) -> u32 {
        *self.seq.lock().unwrap()
    }
    fn run_program(&self, p: &str, a: &[String]) -> Result<(), String> {
        self.log
            .lock()
            .unwrap()
            .push(format!("{p} {}", a.join(" ")));
        Ok(())
    }
    fn open_path(&self, p: &Path) -> Result<(), String> {
        let n = p.file_name().unwrap().to_string_lossy().into_owned();
        self.log.lock().unwrap().push(format!("open {n}"));
        Ok(())
    }
    fn start_timer(&self, secs: u64, label: String) {
        self.log
            .lock()
            .unwrap()
            .push(format!("timer {secs} {label}"));
    }
    fn cloud_model(&self) -> Option<String> {
        Some("openai".into())
    }
    async fn complete(&self, system: &str, user: &str) -> Result<String, String> {
        self.log
            .lock()
            .unwrap()
            .push(format!("model {system} | {user}"));
        if user.contains("broken") {
            return Err("no server.".into());
        }
        Ok("<think>x</think>Plants make food from light.".into())
    }
    fn open_in_notepad(&self, p: &Path) -> Result<(), String> {
        self.log
            .lock()
            .unwrap()
            .push(format!("notepad {}", p.display()));
        Ok(())
    }
    fn set_draft(&self, t: &str) {
        *self.draft.lock().unwrap() = Some(t.into());
    }
    fn draft(&self) -> Option<String> {
        self.draft.lock().unwrap().clone()
    }
    /// The first wait after Ctrl+C stands for the app that copies the selection.
    async fn pause(&self, _: u64) {
        let copied = self.log.lock().unwrap().iter().any(|l| l == "copied");
        if !copied {
            self.log.lock().unwrap().push("copied".into());
            *self.clip.lock().unwrap() = Some("Hello big World".into());
            *self.seq.lock().unwrap() += 1;
        }
    }
}

struct No(StopFlag, Mutex<Vec<String>>);
#[async_trait]
impl UiHooks for No {
    fn stop(&self) -> &StopFlag {
        &self.0
    }
    fn status(&self, _: &str) {}
    async fn approve(&self, q: &str, _: Risk) -> bool {
        self.1.lock().unwrap().push(q.into());
        false
    }
    async fn ask(&self, _: &str) -> Option<String> {
        None
    }
}

struct Rig {
    desktop: MockDesktop,
    host: Fake,
    hooks: No,
    dirs: Dirs,
    extra: Map<String, Value>,
    home: PathBuf,
}

impl Rig {
    fn new(name: &str) -> Rig {
        let home = temp(name);
        let dirs = Dirs::new(&home, None);
        for d in &dirs.all {
            std::fs::create_dir_all(d).unwrap();
        }
        Rig {
            desktop: MockDesktop::default(),
            host: Fake::default(),
            hooks: No(StopFlag::default(), Mutex::default()),
            dirs,
            extra: Map::new(),
            home,
        }
    }
    fn run(&self, t: Tool) -> Result<String, String> {
        let env = Env {
            desktop: &self.desktop,
            host: &self.host,
            hooks: &self.hooks,
            ask: AskBefore::Sensitive,
            dirs: &self.dirs,
            extra: &self.extra,
        };
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(run(&t, &env))
    }
    fn log(&self) -> Vec<String> {
        self.host.log.lock().unwrap().clone()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.home).ok();
    }
}

#[test]
fn phrases() {
    let timer = |secs, l: &str| {
        Some(Tool::Timer {
            secs,
            label: l.into(),
        })
    };
    assert_eq!(
        p("remind me in 5 minutes to Call Mom"),
        timer(300, "Call Mom")
    );
    assert_eq!(
        p("remind me to stretch in two hours"),
        timer(7200, "stretch")
    );
    assert_eq!(p("remnd me in 5 minuts"), timer(300, ""));
    assert_eq!(
        p("ingatkan saya dalam 10 menit untuk minum"),
        timer(600, "minum")
    );
    assert_eq!(p("set a timer for 30 seconds"), timer(30, ""));
    assert_eq!(p("pasang timer 5 menit"), timer(300, ""));
    assert_eq!(p("timer 99 hours"), None);
    assert_eq!(p("remind me about the meeting"), None);
    assert_eq!(
        p("Find file Report.pdf"),
        Some(Tool::FindFile("Report.pdf".into()))
    );
    assert_eq!(p("buka unduhan terakhir"), Some(Tool::OpenLastDownload));
    assert_eq!(p("open my last downlod"), Some(Tool::OpenLastDownload));
    let folder = |n: &str, place| {
        Some(Tool::NewFolder {
            name: n.into(),
            place,
        })
    };
    assert_eq!(
        p("new folder School Work"),
        folder("School Work", Place::Desktop)
    );
    assert_eq!(
        p("buat folder Tugas di dokumen"),
        folder("Tugas", Place::Documents)
    );
    assert_eq!(p("zip folder Photos"), Some(Tool::Zip("Photos".into())));
    assert_eq!(
        p("catat beli susu dan roti"),
        Some(Tool::Note("beli susu dan roti".into()))
    );
    assert_eq!(
        p("quick note Call Sam"),
        Some(Tool::Note("Call Sam".into()))
    );
    assert_eq!(
        p("translate selection to Japanese"),
        Some(Tool::Translate("Japanese".into()))
    );
    assert_eq!(p("switch to tab three"), Some(keys(&["ctrl+3"])));
    assert_eq!(p("Zoom in please"), Some(keys(&["ctrl+plus"])));
    assert_eq!(p("duplicat tab"), Some(keys(&["ctrl+l", "alt+enter"])));
    assert_eq!(
        p("open my school tabs"),
        Some(Tool::OpenSet("school".into()))
    );
    for no in [
        "open downloads",
        "open notepad",
        "new tab",
        "buka tab baru",
        "close tab",
        "find the cube root of 765",
        "paste",
        "copy",
        "open the report and email it",
    ] {
        assert_eq!(p(no), None, "{no}");
    }
}

#[test]
fn sets_and_routines() {
    let mut extra = Map::new();
    let set = parse("save school tabs classroom.google.com, github.com", &extra).unwrap();
    assert!(apply(&set, &mut extra).is_some());
    assert_eq!(
        parse("buka tab school", &extra),
        Some(Tool::OpenSet("school".into()))
    );

    let def = parse(
        "when I say study time do open my school tabs and set a timer for 25 minutes",
        &extra,
    )
    .unwrap();
    assert_eq!(
        def,
        Tool::SaveRoutine(
            "study time".into(),
            vec![
                "open my school tabs".into(),
                "set a timer for 25 minutes".into()
            ]
        )
    );
    apply(&def, &mut extra);
    let Some(Tool::Routine(_, steps)) = parse("Study time.", &extra) else {
        panic!("no routine")
    };
    assert_eq!(steps.len(), 2);
    let step = |s: &str| parse_one(s, &extra, &|_| false);
    assert!(matches!(step("open notepad"), Some(Step::Commands(_))));
    assert!(matches!(
        step(&steps[0]),
        Some(Step::Tool(Tool::OpenSet(_)))
    ));
    // a model step, a taken phrase and a routine change are refused
    for no in [
        "when I say x do write me a poem",
        "when I say copy do open notepad",
        "when I say stop do open notepad",
        "when I say x do delete routine study time",
    ] {
        assert_eq!(parse(no, &extra), None, "{no}");
    }
    let del = parse("delete routine study time", &extra).unwrap();
    apply(&del, &mut extra);
    assert_eq!(parse("study time", &extra), None);
}

#[test]
fn files() {
    let r = Rig::new("files");
    let folder = Tool::NewFolder {
        name: "Work".into(),
        place: Place::Desktop,
    };
    assert!(r.run(folder.clone()).is_ok());
    assert!(r.run(folder).is_err(), "never replaced");
    for bad in ["..", "a\\b", "C:x", "nul", "com1.txt", "x."] {
        assert!(folder_name(bad).is_err(), "{bad}");
    }
    std::fs::write(r.dirs.documents.join("Budget 2026.xlsx"), "x").unwrap();
    assert!(
        r.run(Tool::FindFile("budget".into()))
            .unwrap()
            .contains("Budget 2026")
    );
    assert!(r.run(Tool::FindFile("nothing".into())).is_err());

    r.run(Tool::Zip("work".into())).unwrap();
    let zipped = r.log().pop().unwrap();
    assert!(
        zipped.starts_with("tar.exe -a -c -f ") && zipped.ends_with(" ./Work"),
        "{zipped}"
    );
    std::fs::write(r.dirs.desktop.join("Work.zip"), "old").unwrap();
    assert!(
        r.run(Tool::Zip("work".into()))
            .unwrap()
            .ends_with("Work (2).zip")
    );

    std::fs::write(r.dirs.downloads.join("a.pdf"), "x").unwrap();
    std::fs::write(r.dirs.downloads.join("b.crdownload"), "x").unwrap();
    r.run(Tool::OpenLastDownload).unwrap();
    assert_eq!(r.log().pop().unwrap(), "open a.pdf");
    std::fs::remove_file(r.dirs.downloads.join("a.pdf")).unwrap();
    std::fs::write(r.dirs.downloads.join("setup.exe"), "x").unwrap();
    assert!(
        r.run(Tool::OpenLastDownload).is_err(),
        "a program asks first"
    );
    assert!(!r.log().contains(&"open setup.exe".to_string()));

    r.run(Tool::Note("one".into())).unwrap();
    r.run(Tool::Note("two".into())).unwrap();
    let notes = std::fs::read_to_string(r.dirs.documents.join("Glint notes.txt")).unwrap();
    assert_eq!(notes, "- one\n- two\n");
}

#[test]
fn clipboard() {
    let r = Rig::new("clip");
    *r.host.clip.lock().unwrap() = Some("old".into());
    r.run(Tool::ChangeCase { upper: true }).unwrap();
    assert_eq!(r.desktop.calls(), ["press ctrl+c", "press ctrl+v"]);
    assert!(r.log().contains(&"set HELLO BIG WORLD".to_string()));
    assert_eq!(r.host.clipboard().as_deref(), Some("old"), "put back");

    let r = Rig::new("count");
    assert_eq!(r.run(Tool::CountWords).unwrap(), "3 words, 15 characters.");

    // translate asks before the text leaves, and a no sends nothing
    let r = Rig::new("tr");
    assert_eq!(r.run(Tool::Translate("id".into())), Err(DECLINED.into()));
    assert_eq!(r.hooks.1.lock().unwrap().len(), 1);
}

#[test]
fn browser() {
    let r = Rig::new("browser");
    // the mock has notepad in front
    assert!(r.run(keys(&["ctrl+d"])).is_err());
    assert!(r.run(Tool::PrivateWindow).is_err());
    assert!(r.desktop.calls().is_empty());
    let mut r = Rig::new("set");
    r.extra.insert(
        "site_sets".into(),
        serde_json::json!({"school": ["a.com", "b.org"]}),
    );
    r.run(Tool::OpenSet("school".into())).unwrap();
    assert_eq!(
        r.desktop.calls(),
        ["url https://a.com", "url https://b.org"]
    );
}

#[test]
fn write_phrases() {
    let w = |spec: &str, topic: &str, language, name: Option<&str>, place| {
        Some(Tool::Write {
            spec: spec.into(),
            topic: topic.into(),
            language,
            name: name.map(String::from),
            place,
        })
    };
    let photo = |topic| {
        w(
            "a paragraph",
            topic,
            "English",
            Some("photosintesis"),
            Place::Desktop,
        )
    };
    assert_eq!(
        p(
            "make a new notepad write a paragraf of photosisntesis is then save as photosintesis in desktop"
        ),
        w(
            "a paragraf",
            "photosisntesis",
            "English",
            Some("photosintesis"),
            Place::Desktop
        )
    );
    assert_eq!(
        p(
            "Make a new notepad, write a paragraph about photosynthesis, then save it as photosintesis on desktop."
        ),
        photo("photosynthesis")
    );
    assert_eq!(
        p(
            "buat notepad baru tulis paragraf tentang fotosintesis lalu simpan dengan nama fotosintesis di desktop"
        ),
        w(
            "paragraf",
            "fotosintesis",
            "Indonesian",
            Some("fotosintesis"),
            Place::Desktop
        )
    );
    assert_eq!(
        p("write 2 paragraphs about the water cycle and save it as Water Notes in my documents"),
        w(
            "2 paragraphs",
            "the water cycle",
            "English",
            Some("Water Notes"),
            Place::Documents
        )
    );
    assert_eq!(
        p("write a short poem about rain in notepad"),
        w("a short poem", "rain", "English", None, Place::Desktop)
    );
    assert_eq!(
        p("save it as My Essay on downloads"),
        Some(Tool::SaveDraft {
            name: "My Essay".into(),
            place: Place::Downloads
        })
    );
    for no in [
        "write a poem",
        "open notepad and type hello",
        "open notepad and write hello",
        "write a letter about rent in word and save it as rent",
        "write a paragraph about x and save it as y then email it to Sam",
        "save",
        "save selection",
    ] {
        assert!(
            !matches!(p(no), Some(Tool::Write { .. } | Tool::SaveDraft { .. })),
            "{no}"
        );
    }
}

#[test]
fn write_saves_and_never_replaces() {
    let r = Rig::new("write");
    let t = p("make a new notepad write a paragraf of photosisntesis is then save as photosintesis in desktop").unwrap();
    let first = r.run(t.clone()).unwrap();
    let a = r.dirs.desktop.join("photosintesis.txt");
    assert_eq!(first, format!("Saved and opened: {}", a.display()));
    assert_eq!(
        std::fs::read_to_string(&a).unwrap(),
        "Plants make food from light."
    );
    assert!(r.run(t).unwrap().ends_with("photosintesis (2).txt"));
    assert!(
        r.log()
            .iter()
            .any(|l| l.contains("about: photosisntesis") && l.contains("correct spelling"))
    );
    r.run(p("save it as copy in documents").unwrap()).unwrap();
    assert!(r.dirs.documents.join("copy.txt").is_file());

    let e = r
        .run(p("write a poem about broken things and save it as b").unwrap())
        .unwrap_err();
    assert!(
        e.contains("did not write") && e.contains("Nothing was saved"),
        "{e}"
    );
    assert!(!r.dirs.desktop.join("b.txt").exists());
    assert!(Rig::new("nodraft").run(p("save it as z").unwrap()).is_err());
}

#[test]
fn a_note_pad_with_loose_commas_is_a_document() {
    let line = "open note pad , write about what is photosintesis then save at desktop";
    let Some(Tool::Write {
        topic, name, place, ..
    }) = parse(line, &Map::new())
    else {
        panic!("not a document");
    };
    assert_eq!(
        (topic.as_str(), place),
        ("what is photosintesis", Place::Desktop)
    );
    assert_eq!(name.as_deref(), Some("what is photosintesis"));
}
