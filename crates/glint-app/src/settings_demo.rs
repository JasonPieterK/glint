//! Shows the real Settings window with false data and saves each page as PNG. It sends no request
//! and saves no setting. Run it on a desktop, one time for each theme:
//! `cargo test -p glint-app settings_demo -- --ignored --nocapture`
//! GLINT_DEMO_SHOTS=<folder> is where the PNG files go. GLINT_DEMO_THEME=light selects the theme.
use super::*;
use eframe::egui::{ScreenshotCallback, ViewportCommand};

type Pose = (&'static str, fn(&mut App));

const POSES: &[Pose] = &[
    ("provider", |a| a.section = Section::Provider),
    ("key-delete", |a| a.ask(Ask::DeleteKey)),
    ("note-good", |a| {
        a.ask = None;
        a.say(Tone::Good, s("en", "note.works"));
    }),
    ("note-error", |a| a.say(Tone::Bad, "The key was refused.")),
    ("close", |a| a.ask(Ask::Close)),
    ("chatgpt", |a| {
        a.ask = None;
        a.note.clear();
        a.section = Section::Chatgpt;
    }),
    ("local", |a| a.section = Section::Local),
    ("safety", |a| {
        a.work.autonomous = true;
        a.section = Section::Safety;
    }),
    ("secrets", |a| a.section = Section::Secrets),
    ("secret-delete", |a| {
        a.ask(Ask::DeleteSecret("example-login".into()))
    }),
    ("voice", |a| {
        a.ask = None;
        a.section = Section::Voice;
    }),
    ("display", |a| a.section = Section::Display),
    ("general", |a| a.section = Section::General),
    ("busy", |a| a.busy = true),
    ("setup", |a| {
        a.busy = false;
        a.setup = true;
        a.step = 1;
    }),
    ("consent-openai", |a| a.consent = Some(After::Nothing)),
    ("consent-gemini", |a| a.work.provider = "gemini".into()),
    ("consent-gemini-ko", |a| a.work.language = "ko".into()),
    ("provider-ko", |a| {
        a.consent = None;
        a.setup = false;
        a.section = Section::Provider;
    }),
    ("general-zh-hant", |a| {
        a.work.language = "zh-Hant".into();
        a.section = Section::General;
    }),
];

struct Demo {
    app: App,
    at: usize,
    frame: u32,
    shots: std::path::PathBuf,
}

impl eframe::App for Demo {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let Some((name, pose)) = POSES.get(self.at) else {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        };
        if self.frame == 0 {
            pose(&mut self.app);
        }
        self.app.draw(ui);
        self.frame += 1;
        // the sidebar marker and the toggles come to rest first
        if self.frame == 40 {
            let path = self.shots.join(format!("settings-{name}.png"));
            let save = ScreenshotCallback::new(move |img| {
                let bytes: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
                let (w, h) = (img.width() as u32, img.height() as u32);
                let _ = image::save_buffer(path, &bytes, w, h, image::ExtendedColorType::Rgba8);
            });
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(save));
        }
        if self.frame == 44 {
            self.frame = 0;
            self.at += 1;
        }
        ctx.request_repaint();
    }
}

#[test]
#[ignore = "opens a window on the desktop"]
fn settings_demo() {
    use egui_winit::winit::platform::windows::EventLoopBuilderExtWindows;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([860.0, 620.0])
            .with_active(false),
        // tests do not run on the main thread
        event_loop_builder: Some(Box::new(|b| {
            b.with_any_thread(true);
        })),
        ..Default::default()
    };
    eframe::run_native(
        "Glint Settings demo",
        options,
        Box::new(|cc| {
            theme::install(&cc.egui_ctx);
            crate::demo::pick_theme(&cc.egui_ctx);
            let shared: SharedConfig = Arc::default();
            let mut app = App::new(shared, false, cc.egui_ctx.clone());
            // nothing of the real user may be in a picture
            app.work.secret_names = vec!["example-login".into()];
            app.mics = vec!["Example microphone".into()];
            app.codex = None;
            app.key_saved = true;
            // the answer of the thread that reads the real ones goes nowhere
            app.facts = channel().1;
            app.loaded = true;
            let shots = std::env::var_os("GLINT_DEMO_SHOTS").expect("GLINT_DEMO_SHOTS is set");
            Ok(Box::new(Demo {
                app,
                at: 0,
                frame: 0,
                shots: shots.into(),
            }))
        }),
    )
    .unwrap();
}
