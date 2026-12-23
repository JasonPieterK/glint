//! Temp folders and fakes only.
use super::run::{civil, diff, summarize};
use super::{FileCmd, parse, run};
use crate::cmd_tools::{Dirs, Env, Host, Place, Tool};
use crate::config::AskBefore;
use crate::desktop::mock::MockDesktop;
use crate::safety::{Risk, StopFlag, UiHooks};
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

struct Ui {
    yes: bool,
    asked: Mutex<Vec<String>>,
    stop: StopFlag,
}

#[async_trait]
impl UiHooks for Ui {
    fn stop(&self) -> &StopFlag {
        &self.stop
    }
    fn status(&self, _: &str) {}
    async fn approve(&self, q: &str, _: Risk) -> bool {
        self.asked.lock().unwrap().push(q.into());
        self.yes
    }
    async fn ask(&self, _: &str) -> Option<String> {
        Some("yes".into())
    }
}

struct Pc {
    root: PathBuf,
    cloud: bool,
    web: Result<String, String>,
}

#[async_trait]
impl Host for Pc {
    fn clipboard(&self) -> Option<String> {
        None
    }
    fn set_clipboard(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn clipboard_seq(&self) -> u32 {
        0
    }
    fn run_program(&self, _: &str, _: &[String]) -> Result<(), String> {
        Ok(())
    }
    fn open_path(&self, _: &Path) -> Result<(), String> {
        Ok(())
    }
    fn start_timer(&self, _: u64, _: String) {}
    fn cloud_model(&self) -> Option<String> {
        self.cloud.then(|| "cloud".into())
    }
    async fn complete(&self, _: &str, _: &str) -> Result<String, String> {
        Ok("Cats purr [1]. See https://made.up/page now.".into())
    }
    fn open_in_notepad(&self, _: &Path) -> Result<(), String> {
        Ok(())
    }
    fn set_draft(&self, _: &str) {}
    fn draft(&self) -> Option<String> {
        None
    }
    async fn pause(&self, _: u64) {}
    fn data_dir(&self) -> Option<PathBuf> {
        Some(self.root.join("data"))
    }
    async fn fetch(&self, _: &str) -> Result<String, String> {
        self.web.clone()
    }
}

struct Rig {
    pc: Pc,
    dirs: Dirs,
}

impl Rig {
    fn new(name: &str) -> Rig {
        let root = std::env::temp_dir().join(format!("glint-files-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for d in ["Desktop", "Documents", "Downloads", "Pictures", "data"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        let dirs = Dirs::new(&root, None);
        Rig {
            pc: Pc {
                root,
                cloud: true,
                web: Err("offline".into()),
            },
            dirs,
        }
    }
    fn file(&self, path: &str, text: &str) -> PathBuf {
        let p = self.pc.root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        p
    }
    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.pc.root.join(path)).unwrap_or_default()
    }
    async fn run(&self, cmd: FileCmd, yes: bool) -> (Result<String, String>, Vec<String>) {
        let ui = Ui {
            yes,
            asked: Mutex::default(),
            stop: StopFlag::default(),
        };
        let desktop = MockDesktop::default();
        let env = Env {
            desktop: &desktop,
            host: &self.pc,
            hooks: &ui,
            // autonomous: file moves must still ask
            ask: AskBefore::Nothing,
            dirs: &self.dirs,
            extra: &Default::default(),
        };
        let out = run(&cmd, &env).await;
        (out, ui.asked.into_inner().unwrap())
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.pc.root);
    }
}

#[tokio::test]
async fn sort_asks_never_replaces_and_undoes() {
    let r = Rig::new("sort");
    r.file("Downloads/a.pdf", "new");
    r.file("Downloads/b.JPG", "img");
    r.file("Downloads/c.crdownload", "partial");
    r.file("Downloads/Documents/a.pdf", "old");

    let (out, asked) = r.run(FileCmd::SortDownloads, false).await;
    assert!(
        out.is_err() && asked[0].contains("a.pdf -> Documents\\a (2).pdf"),
        "{asked:?}"
    );
    assert_eq!(r.read("Downloads/a.pdf"), "new");

    r.run(FileCmd::SortDownloads, true).await.0.unwrap();
    assert_eq!(r.read("Downloads/Documents/a.pdf"), "old");
    assert_eq!(r.read("Downloads/Documents/a (2).pdf"), "new");
    assert_eq!(r.read("Downloads/Images/b.JPG"), "img");
    assert_eq!(r.read("Downloads/c.crdownload"), "partial");

    // the old name is taken now: undo keeps both files
    r.file("Downloads/b.JPG", "other");
    let (out, _) = r.run(FileCmd::Undo, true).await;
    assert!(out.unwrap().contains("1 stay"));
    assert_eq!(r.read("Downloads/a.pdf"), "new");
    assert_eq!(r.read("Downloads/b.JPG"), "other");
    assert_eq!(r.read("Downloads/Images/b.JPG"), "img");
}

#[tokio::test]
async fn rename_by_camera_date_and_undo() {
    let r = Rig::new("rename");
    r.file("Pictures/x.jpg", "Exif 2024:03:05 10:20:30 end");
    r.file("Pictures/y.jpg", "Exif 2024:03:05 10:20:30 end");
    r.run(FileCmd::RenamePhotos(None), true).await.0.unwrap();
    assert!(r.pc.root.join("Pictures/2024-03-05 10.20.30.jpg").exists());
    assert!(
        r.pc.root
            .join("Pictures/2024-03-05 10.20.30 (2).jpg")
            .exists()
    );
    r.run(FileCmd::Undo, true).await.0.unwrap();
    assert!(r.pc.root.join("Pictures/x.jpg").exists() && r.pc.root.join("Pictures/y.jpg").exists());
    assert!(r.run(FileCmd::Undo, true).await.0.is_err());
}

#[tokio::test]
async fn duplicates_compare_research_study() {
    let mut r = Rig::new("misc");
    r.file("Downloads/one.txt", "same\nline");
    r.file("Documents/two.txt", "same\nline");
    r.file("Documents/three.txt", "same\nlinf");
    let out = r.run(FileCmd::Duplicates(None), true).await.0.unwrap();
    assert!(
        out.contains("one.txt") && out.contains("two.txt") && !out.contains("three.txt"),
        "{out}"
    );

    let out = r
        .run(FileCmd::Compare("one.txt".into(), "three.txt".into()), true)
        .await
        .0
        .unwrap();
    assert!(
        out.contains("- line 2: line") && out.contains("+ line 2: linf"),
        "{out}"
    );

    let topic = || FileCmd::Research("cats".into());
    assert!(
        r.run(topic(), true)
            .await
            .0
            .unwrap_err()
            .contains("No web access")
    );
    r.pc.web = Ok(r#"{"query":{"pages":{"1":{"index":1,"title":"Cat","fullurl":"https://en.wikipedia.org/wiki/Cat","extract":"A cat."}}}}"#.into());
    r.run(topic(), true).await.0.unwrap();
    let report = r.read("Documents/Report cats.txt");
    assert!(
        report.contains("wiki/Cat") && !report.contains("made.up"),
        "{report}"
    );
    r.pc.cloud = false;
    assert!(r.run(topic(), true).await.0.is_err());

    let out = r
        .run(
            FileCmd::Study {
                secs: 1500,
                apps: vec![],
            },
            true,
        )
        .await
        .0
        .unwrap();
    assert!(out.contains("25 min"));
}

#[test]
fn day_summary_hides_text_and_old_lines() {
    let now = 1_782_000_000; // 2026-06-21 00:00 UTC
    let log = "2026-06-20T10:00:00Z\topen old\tw\tOther\task\tok\n\
               2026-06-21T00:00:00Z\topen https://a.com/?q=secret\tBank\tOther\task\tok\n\
               2026-06-21T00:00:00Z\ttype hunter2\tBank\tOther\task\tok\n\
               2026-06-21T00:00:00Z\tpowershell Set-Clipboard x\tw\tRun\task\tok\n";
    let out = summarize(log, now, 0).unwrap();
    assert!(
        out.contains("3 actions") && out.contains("Opened: a.com."),
        "{out}"
    );
    for hidden in ["old", "secret", "hunter2", "Bank", "Clipboard"] {
        assert!(!out.contains(hidden), "{out}");
    }
    assert_eq!(civil(now), (2026, 6, 21, 0, 0, 0));
    assert_eq!(
        diff(&["a", "b"], &["a", "c", "b"]).unwrap(),
        ["+ line 2: c"]
    );
}

#[test]
fn phrases() {
    use FileCmd::*;
    for (text, want) in [
        ("sort downloads", SortDownloads),
        ("please sort my downlods by file type", SortDownloads),
        ("rapikan unduhan", SortDownloads),
        ("rename photos by date", RenamePhotos(None)),
        (
            "ganti nama foto berdasarkan tanggal di unduhan",
            RenamePhotos(Some(Place::Downloads)),
        ),
        ("undo sort", Undo),
        ("find duplicate files", Duplicates(None)),
        (
            "cari file duplikat di dokumen",
            Duplicates(Some(Place::Documents)),
        ),
        (
            "research black holes and save a report",
            Research("black holes".into()),
        ),
        (
            "riset tentang kopi lalu simpan laporan",
            Research("kopi".into()),
        ),
        (
            "compare a.txt and b.txt",
            Compare("a.txt".into(), "b.txt".into()),
        ),
        (
            "bandingkan file tugas dengan file tugas baru",
            Compare("tugas".into(), "tugas baru".into()),
        ),
        (
            "study for 25 minutes with notepad and chrome",
            Study {
                secs: 1500,
                apps: vec!["notepad".into(), "chrome".into()],
            },
        ),
        (
            "mulai sesi belajar 30 menit",
            Study {
                secs: 1800,
                apps: vec![],
            },
        ),
        ("what did i do today?", Today),
        ("apa yang saya lakukan hari ini", Today),
    ] {
        assert_eq!(parse(text), Some(want), "{text}");
    }
    for text in [
        "undo",
        "sort this list by name",
        "sort downloads by size",
        "compare prices and reviews",
        "research flights",
        "duplicate tab",
        "study the chart",
        "open downloads",
    ] {
        assert_eq!(parse(text), None, "{text}");
    }
    let tool = crate::cmd_tools::parse("sort downloads", &Default::default());
    assert_eq!(tool, Some(Tool::Files(SortDownloads)));
}
