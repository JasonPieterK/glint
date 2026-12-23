use super::*;
use crate::cmd_tools::{Dirs, Host, Tool, run as run_tool};
use crate::config::AskBefore;
use crate::desktop::mock::MockDesktop;
use crate::safety::{StopFlag, UiHooks};
use async_trait::async_trait;
use std::sync::Mutex;

#[derive(Default)]
struct Fake {
    reply: String,
    cloud: bool,
    yes: bool,
    asked: Mutex<Vec<String>>,
    calls: Mutex<usize>,
    draft: Mutex<Option<String>>,
    stop: StopFlag,
}

#[async_trait]
impl Host for Fake {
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
        self.cloud.then(|| "openai".into())
    }
    async fn complete(&self, _: &str, _: &str) -> Result<String, String> {
        *self.calls.lock().unwrap() += 1;
        Ok(self.reply.clone())
    }
    fn open_in_notepad(&self, _: &Path) -> Result<(), String> {
        Ok(())
    }
    fn set_draft(&self, t: &str) {
        *self.draft.lock().unwrap() = Some(t.into());
    }
    fn draft(&self) -> Option<String> {
        self.draft.lock().unwrap().clone()
    }
    async fn pause(&self, _: u64) {}
}

#[async_trait]
impl UiHooks for Fake {
    fn stop(&self) -> &StopFlag {
        &self.stop
    }
    fn status(&self, _: &str) {}
    async fn approve(&self, q: &str, _: Risk) -> bool {
        self.asked.lock().unwrap().push(q.into());
        self.yes
    }
    async fn ask(&self, _: &str) -> Option<String> {
        None
    }
}

struct Home(PathBuf, Dirs);

impl Home {
    fn new(tag: &str) -> Home {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let home = std::env::temp_dir().join(format!("glint-docs-{tag}-{n}"));
        let dirs = Dirs::new(&home, None);
        for d in &dirs.all {
            std::fs::create_dir_all(d).unwrap();
        }
        Home(home, dirs)
    }
    fn run(&self, fake: &Fake, said: &str) -> Result<String, String> {
        let cmd = parse(said).unwrap_or_else(|| panic!("not parsed: {said}"));
        let desktop = MockDesktop::default();
        let extra = serde_json::Map::new();
        let env = Env {
            desktop: &desktop,
            host: fake,
            hooks: fake,
            ask: AskBefore::Sensitive,
            dirs: &self.1,
            extra: &extra,
        };
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(run_tool(&Tool::Docs(cmd), &env))
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn replying(reply: &str) -> Fake {
    Fake {
        reply: reply.into(),
        ..Default::default()
    }
}

fn created(said: &str) -> (Kind, String, Place, bool) {
    match parse(said) {
        Some(Cmd::Create {
            kind,
            name,
            place,
            pdf,
            ..
        }) => (kind, name, place, pdf),
        other => panic!("{said}: {other:?}"),
    }
}

#[test]
fn parses_english_indonesian_and_typos() {
    let desk = Place::Desktop;
    assert_eq!(
        created("write a letter to my boss about sick leave and save it as leave.docx on desktop"),
        (Kind::Text, "leave".into(), Place::Desktop, false)
    );
    assert_eq!(
        created("please write an esay about rain as a word document"),
        (Kind::Text, "rain".into(), desk, false)
    );
    assert_eq!(
        created("buat surat tentang izin sakit lalu simpan sebagai izin"),
        (Kind::Text, "izin".into(), desk, false)
    );
    assert_eq!(
        created("make a 7 slide presentaton about volcanoes"),
        (Kind::Slides(7), "volcanoes".into(), desk, false)
    );
    assert_eq!(
        created("buatkan presentasi tiga slide tentang banjir").0,
        Kind::Slides(3)
    );
    assert_eq!(
        created("make a budget for my trip to Bali"),
        (Kind::Sheet, "my trip to Bali".into(), desk, false)
    );
    assert_eq!(created("buat tabel tentang jadwal piket").0, Kind::Sheet);
    assert!(created("write an essay about cats and save it as a pdf").3);
    let pdf = |said: &str| match parse(said) {
        Some(Cmd::SavePdf {
            source,
            literal,
            name,
            ..
        }) => (source, literal, name),
        other => panic!("{said}: {other:?}"),
    };
    assert_eq!(
        pdf("save that as a pdf called notes"),
        (Some(Source::Draft), "".into(), "notes".into())
    );
    assert_eq!(pdf("simpan pilihan sebagai pdf").0, Some(Source::Selection));
    assert_eq!(pdf("save \"hello there\" as pdf").1, "hello there");
    let file = |f: &str| Some(Cmd::SummarizePdf { file: f.into() });
    assert_eq!(
        parse("sumarize the pdf report and save notes"),
        file("report")
    );
    assert_eq!(parse("ringkas pdf terbaru"), file(""));
    let page = |save| Some(Cmd::SummarizePage { save });
    assert_eq!(parse("summarize this page"), page(false));
    assert_eq!(parse("summarize what I am reading and save it"), page(true));
    assert_eq!(parse("ringkas halaman ini"), page(false));
    let tr = |f: &str, l: &str| {
        Some(Cmd::Translate {
            file: f.into(),
            language: l.into(),
        })
    };
    assert_eq!(
        parse("translate the file essay.docx to japanese"),
        tr("essay.docx", "Japanese")
    );
    assert_eq!(
        parse("terjemahkan dokumen laporan ke bahasa inggris"),
        tr("laporan", "English")
    );
    for no in [
        "translate selection to Japanese",
        "write a paragraph about rain in notepad",
        "make a new folder called budget",
        "create a table",
        "open powerpoint",
        "save page",
        "save it as notes",
        "download this page",
        "make a note buy milk",
        "summarize my emails",
    ] {
        assert_eq!(parse(no), None, "{no}");
    }
}

#[test]
fn parses_bad_model_output() {
    let s = slides(
        "Sure!\n## Slide 1: One\n- a\n**Slide 2 - Two**\n* b\nSlide 3: x",
        2,
    );
    assert_eq!(
        s,
        [
            ("One".into(), vec!["a".into()]),
            ("Two".into(), vec!["b".into()])
        ]
    );
    let s = slides("One\n- a\n\nTwo\n- b", 5);
    assert_eq!(s.len(), 2);
    assert!(slides("   \n---\n", 5).is_empty());
    let t = table("Here:\n| Item | Cost |\n|---|---:|\n| Bus | 1.500.000 |\nbye").unwrap();
    assert_eq!(t, [vec!["Item", "Cost"], vec!["Bus", "1.500.000"]]);
    assert!(table("I cannot do that.").is_none());
}

#[test]
fn creates_documents_and_never_replaces() {
    let h = Home::new("create");
    let fake = replying("<think>x</think># Title\nA & B < C");
    for _ in 0..2 {
        h.run(&fake, "write a letter about rain and save it as rain")
            .unwrap();
    }
    let first = h.1.desktop.join("rain.docx");
    assert!(h.1.desktop.join("rain (2).docx").exists());
    assert_eq!(files::read_docx(&first).unwrap(), "Title\nA & B < C\n");

    let fake = replying("Slide: One\n- a");
    h.run(&fake, "make a presentation about rain").unwrap();
    assert!(h.1.desktop.join("rain.pptx").exists());

    let fake = replying("Item|Cost\nBus|20");
    h.run(&fake, "make a budget for rain").unwrap();
    assert!(h.1.desktop.join("rain.xlsx").exists());

    let fake = replying("no table here");
    assert!(h.run(&fake, "make a budget for snow").is_err());
    assert!(!h.1.desktop.join("snow.xlsx").exists());
    assert!(
        h.run(&replying(""), "write a letter about snow as docx")
            .is_err()
    );
}

#[test]
fn pdf_round_trip_summary_and_translation() {
    let h = Home::new("pdf");
    let fake = replying("ringkasan");
    h.run(
        &fake,
        "save \"Hello (PDF) world\" as pdf called hi in downloads",
    )
    .unwrap();
    let pdf = h.1.downloads.join("hi.pdf");
    let read = files::read_pdf(&pdf).unwrap();
    assert!(read.contains("Hello (PDF) world"), "{read:?}");
    assert!(files::pdf("日本").is_err());

    let out = h.run(&fake, "summarize the pdf").unwrap();
    assert!(out.contains("ringkasan"), "{out}");
    assert!(h.1.documents.join("hi notes.docx").exists());
    assert!(
        fake.asked.lock().unwrap().is_empty(),
        "local model asks nothing"
    );

    h.run(&fake, "translate file hi.pdf to indonesian").unwrap();
    assert!(h.1.downloads.join("hi (Indonesian).docx").exists());
    h.run(&fake, "translate the document hi notes to japanese")
        .unwrap();
    assert!(h.1.documents.join("hi notes (Japanese).docx").exists());
}

#[test]
fn cloud_needs_a_yes_and_files_stay_in_user_folders() {
    let h = Home::new("cloud");
    std::fs::write(h.1.documents.join("secret.txt"), "private").unwrap();
    let fake = Fake {
        cloud: true,
        ..replying("x")
    };
    assert_eq!(
        h.run(&fake, "translate file secret.txt to english"),
        Err(DECLINED.into())
    );
    assert_eq!(*fake.calls.lock().unwrap(), 0);
    assert_eq!(fake.asked.lock().unwrap().len(), 1);

    let outside = h.0.join("outside.txt");
    std::fs::write(&outside, "no").unwrap();
    let said = format!("translate file {} to english", outside.display());
    let err = h.run(&replying("x"), &said).unwrap_err();
    assert!(err.contains("user folders only"), "{err}");
}

#[test]
fn chunks_keep_all_the_text() {
    let text = "ab cd\n".repeat(100);
    let parts = chunks(&text, 50);
    assert_eq!(parts.concat(), text);
    assert!(parts.iter().all(|p| p.chars().count() <= 50));
}
