use super::*;
use crate::cmd_tools::{Dirs, Host, Tool, parse as tool, run as run_tool};
use crate::config::AskBefore;
use crate::desktop::mock::MockDesktop;
use crate::safety::{StopFlag, UiHooks};
use async_trait::async_trait;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
struct Fake {
    clip: Mutex<Option<String>>,
    seq: Mutex<u32>,
    log: Mutex<Vec<String>>,
    cloud: bool,
    copied: AtomicBool,
}

impl Fake {
    fn note(&self, s: String) {
        self.log.lock().unwrap().push(s);
    }
}

#[async_trait]
impl Host for Fake {
    fn clipboard(&self) -> Option<String> {
        self.clip.lock().unwrap().clone()
    }
    fn set_clipboard(&self, t: &str) -> Result<(), String> {
        *self.clip.lock().unwrap() = Some(t.into());
        *self.seq.lock().unwrap() += 1;
        self.note(format!("set {t}"));
        Ok(())
    }
    fn clipboard_seq(&self) -> u32 {
        *self.seq.lock().unwrap()
    }
    fn run_program(&self, _: &str, _: &[String]) -> Result<(), String> {
        unreachable!()
    }
    fn open_path(&self, _: &Path) -> Result<(), String> {
        unreachable!()
    }
    fn start_timer(&self, _: u64, _: String) {}
    fn cloud_model(&self) -> Option<String> {
        self.cloud.then(|| "openai".into())
    }
    async fn complete(&self, _: &str, user: &str) -> Result<String, String> {
        self.note(format!("model {user}"));
        Ok("<think>x</think>Model answer.".into())
    }
    fn open_in_notepad(&self, _: &Path) -> Result<(), String> {
        Ok(())
    }
    fn set_draft(&self, t: &str) {
        self.note(format!("draft {t}"));
    }
    fn draft(&self) -> Option<String> {
        None
    }
    /// The first wait stands for the app that copies the selection.
    async fn pause(&self, _: u64) {
        if !self.copied.swap(true, Ordering::SeqCst) {
            *self.clip.lock().unwrap() = Some("he go home".into());
            *self.seq.lock().unwrap() += 1;
        }
    }
    fn ocr(&self, source: &Source) -> Result<String, String> {
        self.note(match source {
            Source::Area(r) => format!("ocr area {}x{}", r.width(), r.height()),
            Source::Picture(p) => format!("ocr {}", p.file_name().unwrap().to_string_lossy()),
        });
        Ok("Disk is full".into())
    }
    fn window_png(&self, _: Rect) -> Result<Vec<u8>, String> {
        Ok(b"png".to_vec())
    }
}

struct Answer(StopFlag, bool, Mutex<Vec<String>>);
#[async_trait]
impl UiHooks for Answer {
    fn stop(&self) -> &StopFlag {
        &self.0
    }
    fn status(&self, _: &str) {}
    async fn approve(&self, q: &str, _: Risk) -> bool {
        self.2.lock().unwrap().push(q.into());
        self.1
    }
    async fn ask(&self, _: &str) -> Option<String> {
        None
    }
}

struct Rig {
    desktop: MockDesktop,
    host: Fake,
    hooks: Answer,
    dirs: Dirs,
    home: PathBuf,
}

impl Rig {
    fn new(name: &str, cloud: bool, yes: bool) -> Rig {
        let home = std::env::temp_dir().join(format!("glint-screen-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&home).ok();
        let dirs = Dirs::new(&home, None);
        for d in &dirs.all {
            std::fs::create_dir_all(d).unwrap();
        }
        Rig {
            desktop: MockDesktop::default(),
            host: Fake {
                cloud,
                ..Default::default()
            },
            hooks: Answer(StopFlag::default(), yes, Mutex::default()),
            dirs,
            home,
        }
    }
    fn run(&self, line: &str) -> Result<String, String> {
        let extra = Default::default();
        let t = tool(line, &extra).expect(line);
        assert!(matches!(t, Tool::Screen(_)), "{line}: {t:?}");
        let env = Env {
            desktop: &self.desktop,
            host: &self.host,
            hooks: &self.hooks,
            ask: AskBefore::Sensitive,
            dirs: &self.dirs,
            extra: &extra,
        };
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(run_tool(&t, &env))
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
    let read = |picture: Option<&str>, name: Option<&str>, place| {
        Some(Screen::ReadText {
            picture: picture.map(Into::into),
            name: name.map(Into::into),
            place,
        })
    };
    let shot = |name: &str, place| {
        Some(Screen::Shot {
            name: name.into(),
            place,
        })
    };
    let quiz = |count, file: &str| {
        Some(Screen::Quiz {
            count,
            file: file.into(),
        })
    };
    for s in [
        "Fix the grammar of the selected text",
        "fix grammer",
        "perbaiki tata bahasa",
    ] {
        assert_eq!(parse(s), Some(Screen::FixGrammar), "{s}");
    }
    for s in [
        "draft a polite reply to the message on screen",
        "buatkan balasan sopan",
    ] {
        assert_eq!(parse(s), Some(Screen::DraftReply), "{s}");
    }
    for s in ["explain the error on my screen", "jelaskan error ini"] {
        assert_eq!(parse(s), Some(Screen::ExplainError), "{s}");
    }
    assert_eq!(
        parse("make 10 quiz questions with answers from the file Biology.txt"),
        quiz(10, "Biology.txt")
    );
    assert_eq!(parse("buat lima soal dari file bab 1"), quiz(5, "bab 1"));
    assert_eq!(
        parse("read the text on the screen and save it"),
        read(None, None, Place::Documents)
    );
    assert_eq!(
        parse("read text in picture receipt.jpg and save it as Receipt on desktop"),
        read(Some("receipt.jpg"), Some("Receipt"), Place::Desktop)
    );
    assert_eq!(
        parse("baca teks di gambar struk"),
        read(Some("struk"), None, Place::Documents)
    );
    assert_eq!(
        parse("screenshot this window and save as Bug.png"),
        shot("Bug", Place::Desktop)
    );
    assert_eq!(
        parse("screenshot jendela ini simpan sebagai galat di dokumen"),
        shot("galat", Place::Documents)
    );
    for s in [
        "screenshot",
        "take a screenshot",
        "make a quiz",
        "explain photosynthesis",
        "save it as x",
        "read the news",
    ] {
        assert_eq!(parse(s), None, "{s}");
    }
}

#[test]
fn grammar_pastes_and_restores_clipboard() {
    let r = Rig::new("grammar", false, true);
    r.host.set_clipboard("old").unwrap();
    r.run("fix grammar").unwrap();
    assert_eq!(r.host.clipboard().as_deref(), Some("old"));
    assert!(r.log().contains(&"set Model answer.".into()));
    assert_eq!(r.desktop.calls(), ["press ctrl+c", "press ctrl+v"]);
}

#[test]
fn cloud_needs_approval() {
    let r = Rig::new("cloud", true, false);
    std::fs::write(r.dirs.documents.join("notes.txt"), "Cells divide.").unwrap();
    for line in [
        "fix grammar",
        "draft a reply",
        "explain the error",
        "make a quiz from notes",
    ] {
        assert_eq!(r.run(line), Err(DECLINED.into()), "{line}");
    }
    assert!(!r.log().iter().any(|l| l.starts_with("model")));
    assert_eq!(r.hooks.2.lock().unwrap().len(), 4);
}

#[test]
fn reply_is_only_a_draft() {
    let r = Rig::new("reply", true, true);
    let out = r.run("draft a polite reply").unwrap();
    assert_eq!(out, "Draft only, not sent:\nModel answer.");
    assert!(r.desktop.calls().is_empty());
    assert!(r.log().contains(&"ocr area 1000x1000".into()));
}

#[test]
fn quiz_reads_and_saves() {
    let r = Rig::new("quiz", false, true);
    std::fs::write(r.dirs.documents.join("notes.txt"), "Cells divide.").unwrap();
    r.run("make 3 quiz questions from notes").unwrap();
    assert!(r.log().contains(&"model Cells divide.".into()));
    let out = std::fs::read_to_string(r.dirs.documents.join("Quiz notes.txt")).unwrap();
    assert_eq!(out, "Model answer.");
}

#[test]
fn picture_text_and_screenshot_never_overwrite() {
    let r = Rig::new("shot", true, false);
    std::fs::write(r.dirs.downloads.join("receipt.png"), "").unwrap();
    // OCR is local: no question
    r.run("read text in picture receipt").unwrap();
    let saved = std::fs::read_to_string(r.dirs.documents.join("Screen text.txt")).unwrap();
    assert_eq!(saved, "Disk is full");
    std::fs::write(r.dirs.desktop.join("Bug.png"), "keep").unwrap();
    r.run("screenshot this window as Bug").unwrap();
    let read = |n: &str| std::fs::read_to_string(r.dirs.desktop.join(n)).unwrap();
    assert_eq!(read("Bug.png"), "keep");
    assert_eq!(read("Bug (2).png"), "png");
    assert!(r.run("screenshot this window as a/b").is_err());
}
