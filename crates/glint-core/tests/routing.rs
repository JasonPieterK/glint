//! What basic phrases route to, in the order the app asks. Parse only: nothing runs.
use glint_core::commands::{Command, local, parse_chain};
use glint_core::workflows::parse_workflow_cmd;

const APPS: &[&str] = &[
    "chrome",
    "notepad",
    "calculator",
    "kalkulator",
    "paint",
    "spotify",
    "word",
    "excel",
    "powerpoint",
    "whatsapp",
    "vs code",
    "discord",
    "telegram",
    "firefox",
    "edge",
    "zoom",
    "steam",
    "explorer",
    "file explorer",
];

fn is_app(n: &str) -> bool {
    APPS.contains(&n)
}

/// Same order as `submit` in the app.
fn route(line: &str) -> String {
    let show = |c: &[Command]| {
        c.iter()
            .map(|c| format!("{c:?}"))
            .collect::<Vec<_>>()
            .join(" + ")
    };
    if let Some(t) = glint_core::cmd_tools::parse(line, &Default::default()) {
        format!("{t:?}")
    } else if let Some(w) = parse_workflow_cmd(line) {
        format!("{w:?}")
    } else if let Some(c) = local(line, &is_app) {
        show(&[c])
    } else if let Some(c) = parse_chain(line, &is_app) {
        show(&c)
    } else {
        "agent".into()
    }
}

/// (phrase, route). "agent" means the AI takes it.
#[rustfmt::skip]
const CASES: &[(&str, &str)] = &[
    // open apps
    ("open chrome", r#"Open("chrome")"#),
    ("Open Chrome.", r#"Open("chrome")"#),
    ("buka chrome", r#"Open("chrome")"#),
    ("opne chrome", r#"Open("chrome")"#),
    ("open crome", r#"Open("chrome")"#),
    ("open google chrome", r#"Open("google chrome")"#),
    ("open notepad", r#"Open("notepad")"#),
    ("buka notepad dong", r#"Open("notepad")"#),
    ("please open calculator", r#"Open("calculator")"#),
    ("buka kalkulator", r#"Open("kalkulator")"#),
    ("tolong buka paint", r#"Open("paint")"#),
    ("can you open spotify", r#"Open("spotify")"#),
    ("open spotfy", r#"Open("spotify")"#),
    ("launch word", r#"Open("word")"#),
    ("open whatsapp", r#"Open("whatsapp")"#),
    ("uh open excel", r#"Open("excel")"#),
    ("open vs code", r#"Open("vs code")"#),
    ("bukain discord", r#"Open("discord")"#),
    ("start chrome", r#"Open("chrome")"#),
    ("jalankan notepad", r#"Open("notepad")"#),
    ("open the calculator app", r#"Open("calculator")"#),
    // close apps and windows
    ("close chrome", r#"Window(Close("chrome"))"#),
    ("tutup chrome", r#"Window(Close("chrome"))"#),
    ("close notepad", r#"Window(Close("notepad"))"#),
    ("please close spotify", r#"Window(Close("spotify"))"#),
    ("clsoe chrome", r#"Window(Close("chrome"))"#),
    ("close this window", r#"Window(Close("this window"))"#),
    ("close window", r#"Press("alt+f4")"#),
    ("tutup jendela", r#"Press("alt+f4")"#),
    ("force close chrome", r#"Window(ForceClose("chrome"))"#),
    ("tutup paksa excel", r#"Window(ForceClose("excel"))"#),
    ("exit spotify", r#"Window(Close("spotify"))"#),
    ("quit discord", r#"Window(Close("discord"))"#),
    // windows
    ("minimize", r#"Press("minimizewindow")"#),
    ("minimize window", r#"Press("minimizewindow")"#),
    ("perkecil jendela", r#"Press("minimizewindow")"#),
    ("maximize window", r#"Press("meta+up")"#),
    ("perbesar jendela", r#"Press("meta+up")"#),
    ("minimize chrome", r#"Window(Show("chrome", Minimize))"#),
    ("maximize notepad", r#"Window(Show("notepad", Maximize))"#),
    ("restore spotify", r#"Window(Show("spotify", Restore))"#),
    ("switch window", r#"Press("alt+tab")"#),
    ("ganti jendela", r#"Press("alt+tab")"#),
    ("show desktop", r#"Press("meta+d")"#),
    ("tampilkan desktop", r#"Press("meta+d")"#),
    ("move chrome to the left", r#"Window(Place { app: "chrome", spot: Some(Left), monitor: None })"#),
    ("split chrome and notepad", r#"Window(Split { apps: ["chrome", "notepad"], monitor: None, stack: None })"#),
    // settings
    ("open settings", r#"Open("settings")"#),
    ("buka pengaturan", r#"Open("pengaturan")"#),
    ("open setings", r#"Open("settings")"#),
    ("open display settings", r#"Open("ms-settings:display")"#),
    ("open sound settings", r#"Open("ms-settings:sound")"#),
    ("buka pengaturan suara", r#"Open("ms-settings:sound")"#),
    ("open wifi settings", r#"Open("ms-settings:network-wifi")"#),
    ("open bluetooth settings", r#"Open("ms-settings:bluetooth")"#),
    ("open blutooth settings", r#"Open("ms-settings:bluetooth")"#),
    ("open windows update", r#"Open("ms-settings:windowsupdate")"#),
    ("open task manager", r#"Open("taskmgr.exe")"#),
    ("open control panel", r#"Open("control.exe")"#),
    // folders
    ("open downloads", r#"Open("shell:downloads")"#),
    ("open my downloads folder", r#"Open("shell:downloads")"#),
    ("buka unduhan", r#"Open("shell:downloads")"#),
    ("open documents", r#"Open("shell:personal")"#),
    ("buka dokumen", r#"Open("shell:personal")"#),
    ("open pictures", r#"Open("shell:my pictures")"#),
    ("open recycle bin", r#"Open("shell:recyclebinfolder")"#),
    ("open this pc", r#"Open("shell:mycomputerfolder")"#),
    ("open downlods", r#"Open("shell:downloads")"#),
    ("new folder called school", r#"NewFolder { name: "school", place: Desktop }"#),
    ("buat folder tugas", r#"NewFolder { name: "tugas", place: Desktop }"#),
    // volume
    ("volume up", r#"Press("volumeup")"#),
    ("volume down", r#"Press("volumedown")"#),
    ("volum up", r#"Press("volumeup")"#),
    ("turn up the volume", r#"Press("volumeup")"#),
    ("turn the volume down", r#"Press("volumedown")"#),
    ("naikkan volume", r#"Press("volumeup")"#),
    ("kecilkan volume", r#"Press("volumedown")"#),
    ("kecilkan suara", r#"Press("volumedown")"#),
    ("set volume to 30", "System(Volume(30))"),
    ("set volume to thirty", "System(Volume(30))"),
    ("volume 50 persen", "System(Volume(50))"),
    ("mute", r#"Press("volumemute")"#),
    ("bisukan", r#"Press("volumemute")"#),
    ("mute mic", "System(MicMute(true))"),
    ("unmute my mic", "System(MicMute(false))"),
    // media
    ("play", r#"Press("playpause")"#),
    ("pause", r#"Press("playpause")"#),
    ("jeda", r#"Press("playpause")"#),
    ("next song", "System(Media(Next))"),
    ("nex song", "System(Media(Next))"),
    ("lagu berikutnya", "System(Media(Next))"),
    ("previous song", "System(Media(Previous))"),
    ("pause the music", "System(Media(Pause))"),
    ("stop the music", "System(StopAll)"),
    ("what song is this", "System(Info(NowPlaying))"),
    // typing and keys
    ("type hello world", r#"Type("hello world")"#),
    ("ketik halo semua", r#"Type("halo semua")"#),
    ("tpye hello", r#"Type("hello")"#),
    ("type close chrome", r#"Type("close chrome")"#),
    ("type shut down", r#"Type("shut down")"#),
    ("copy", r#"Press("ctrl+c")"#),
    ("salin", r#"Press("ctrl+c")"#),
    ("paste", r#"Press("ctrl+v")"#),
    ("undo", r#"Press("ctrl+z")"#),
    ("select all", r#"Press("ctrl+a")"#),
    ("save", r#"Press("ctrl+s")"#),
    ("press enter", "agent"),
    ("new tab", r#"Press("ctrl+t")"#),
    ("tab baru", r#"Press("ctrl+t")"#),
    ("scroll down", "Scroll { dir: Down, amount: 3 }"),
    ("gulir ke atas", "Scroll { dir: Up, amount: 3 }"),
    ("take a screenshot", "Screenshot"),
    ("ambil screenshot", "Screenshot"),
    // web search
    ("search for cats", r#"OpenUrl("https://www.google.com/search?q=cats")"#),
    ("serach for cats", r#"OpenUrl("https://www.google.com/search?q=cats")"#),
    ("google weather today", r#"OpenUrl("https://www.google.com/search?q=weather+today")"#),
    ("cari resep nasi goreng", r#"OpenUrl("https://www.google.com/search?q=resep+nasi+goreng")"#),
    ("search for cats in chrome", r#"OpenIn("chrome", "https://www.google.com/search?q=cats")"#),
    ("cari kucing di chrome", r#"OpenIn("chrome", "https://www.google.com/search?q=kucing")"#),
    ("open chrome and search for cats", r#"OpenIn("chrome", "https://www.google.com/search?q=cats")"#),
    ("buka chrome lalu cari berita", r#"OpenIn("chrome", "https://www.google.com/search?q=berita")"#),
    ("search youtube for lofi", r#"OpenUrl("https://www.youtube.com/results?search_query=lofi")"#),
    ("open youtube", r#"OpenUrl("https://www.youtube.com")"#),
    ("go to github.com", r#"OpenUrl("https://github.com")"#),
    // harmless phrases close to destructive ones
    ("how do i close a sale", "agent"),
    ("close the deal", "agent"),
    ("close up photo tips", "agent"),
    ("shut the door", "agent"),
    ("shout down", "agent"),
    ("sleep well", "agent"),
    ("restart the song", "agent"),
    ("empty the report", "agent"),
    ("turn off the lights", "agent"),
    ("turn off wifi", "System(Switch(WiFi, false))"),
    ("open the close button guide", r#"Open("close button guide")"#),
    ("tutup mata", "agent"),
    ("kill time", "agent"),
    ("end task", "agent"),
    ("clear", "agent"),
    ("cloze", "agent"),
    ("chrome", "agent"),
    ("clone chrome", "agent"),
    ("chose spotify", "agent"),
    ("quiet spotify", "agent"),
    ("exist chrome", "agent"),
    ("kills chrome", "agent"),
    ("start the report", "agent"),
    // destructive, said on purpose
    ("shut down", "System(Power(ShutDown))"),
    ("matikan komputer", "System(Power(ShutDown))"),
    ("restart my pc", "System(Power(Restart))"),
    ("empty recycle bin", "System(Power(EmptyBin))"),
    ("close tab", r#"Press("ctrl+w")"#),
];

const DESTRUCTIVE: &[&str] = &["Close", "alt+f4", "ctrl+w", "Power("];

#[test]
fn basic_phrases_route() {
    let mut wrong = Vec::new();
    for (said, want) in CASES {
        let got = route(said);
        let bad = |r: &str| DESTRUCTIVE.iter().any(|d| r.contains(d));
        // typed text is literal, so it may hold the words
        let typed = got.starts_with("Type(");
        assert!(
            typed || !bad(&got) || bad(want),
            "harmless {said:?} is destructive: {got}"
        );
        if got != *want {
            wrong.push(format!("{said:?}\n   want {want}\n   got  {got}"));
        }
    }
    println!("{}/{} pass", CASES.len() - wrong.len(), CASES.len());
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
