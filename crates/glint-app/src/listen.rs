//! Live mode: the microphone stays open and each utterance becomes a command.
use glint_audio::dictation::WhisperCfg;
use glint_audio::vad::{Segmenter, Utterance};
use glint_audio::whisper::{self, WhisperServer};
use glint_core::safety::is_stop_phrase;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

/// Silence that ends an utterance.
const PAUSE_MS: usize = 600;
/// How often the words are guessed while the user still speaks.
const PARTIAL_EVERY: Duration = Duration::from_millis(1200);

#[derive(Debug, PartialEq)]
pub enum Ev {
    Ready,
    /// A guess while the user speaks. Never run it.
    Partial(String),
    Heard(String),
    /// What the engine heard and details of the clip, for the log.
    Log(String, String),
    /// Live mode ended with this reason: a text or its key in `strings`.
    Failed(String),
}

/// Dropping it closes the microphone.
pub struct Listener {
    muted: Arc<AtomicBool>,
    _stop: Sender<()>,
    pub events: Receiver<Ev>,
}

impl Listener {
    pub fn start(cfg: WhisperCfg, wake: impl Fn() + Clone + Send + 'static) -> Self {
        let muted = Arc::new(AtomicBool::new(false));
        let (stop, stopped) = channel();
        let (tx, events) = channel();
        let m = muted.clone();
        std::thread::spawn(move || {
            if let Err(e) = run(&cfg, &tx, &stopped, &m, wake.clone()) {
                let _ = tx.send(Ev::Failed(e));
                wake();
            }
        });
        Self {
            muted,
            _stop: stop,
            events,
        }
    }

    pub fn muted(&self) -> bool {
        self.muted.load(Ordering::SeqCst)
    }

    /// Muting stops the microphone only. A running task goes on.
    pub fn toggle_mute(&self) {
        self.muted.fetch_xor(true, Ordering::SeqCst);
    }
}

fn run(
    cfg: &WhisperCfg,
    tx: &Sender<Ev>,
    stopped: &Receiver<()>,
    muted: &AtomicBool,
    wake: impl Fn() + Send + 'static,
) -> Result<(), String> {
    if !cfg.exe.is_file() || !cfg.model.is_file() {
        return Err("The speech model was not found. Check Settings, Voice.".into());
    }
    let server = whisper::shared(cfg).map_err(|e| e.to_string())?;
    // Transcribing runs apart, so the microphone is never left unread.
    let (work, jobs) = channel::<(Utterance, bool)>();
    let busy = Arc::new(AtomicBool::new(false));
    let (t, b, c) = (tx.clone(), busy.clone(), cfg.clone());
    std::thread::spawn(move || transcribe(&server, &c, jobs, &t, &b, wake));
    let mut mic = None;
    let mut seg = Segmenter::new(PAUSE_MS);
    let mut guessed = Instant::now();
    let _ = tx.send(Ev::Ready);
    let _ = tx.send(Ev::Log("mic".into(), glint_audio::mic::describe(&cfg.mic)));
    loop {
        if !matches!(stopped.try_recv(), Err(TryRecvError::Empty)) {
            return Ok(());
        }
        if muted.load(Ordering::SeqCst) {
            // closing the stream also turns off the Windows microphone sign
            mic = None;
            seg = Segmenter::new(PAUSE_MS);
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        if mic.is_none() {
            mic = Some(
                glint_audio::mic::start_named(&cfg.mic).map_err(|e| format!("Microphone: {e}"))?,
            );
        }
        let Some((_, chunks)) = &mic else { continue };
        match chunks.recv_timeout(Duration::from_millis(100)) {
            Ok(chunk) => {
                for u in seg.feed(&chunk) {
                    let _ = work.send((u, false));
                }
                if seg.speaking()
                    && guessed.elapsed() >= PARTIAL_EVERY
                    && !busy.load(Ordering::SeqCst)
                    && let Some(audio) = seg.current()
                {
                    guessed = Instant::now();
                    busy.store(true, Ordering::SeqCst);
                    let guess = Utterance {
                        audio,
                        quiet: true,
                        peak: 0.0,
                    };
                    let _ = work.send((guess, true));
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err("The microphone stopped.".into()),
        }
    }
}

fn transcribe(
    server: &WhisperServer,
    cfg: &WhisperCfg,
    jobs: Receiver<(Utterance, bool)>,
    tx: &Sender<Ev>,
    busy: &AtomicBool,
    wake: impl Fn(),
) {
    while let Ok((u, partial)) = jobs.recv() {
        let wav = glint_audio::wav_from_f32(&u.audio);
        if let Some(path) = cfg.save.as_ref().filter(|_| !partial) {
            let _ = std::fs::write(path, &wav);
        }
        let heard = server.transcribe(wav, cfg, u.quiet);
        if let Ok(h) = &heard
            && !partial
        {
            let info = glint_audio::clip_info(&h.language, u.audio.len(), u.peak);
            let _ = tx.send(Ev::Log(h.text.clone(), info));
        }
        match heard.map(|h| h.text) {
            Ok(text) if !whisper::is_invented(&text) => {
                let ev = if partial {
                    Ev::Partial(text)
                } else {
                    Ev::Heard(text)
                };
                let _ = tx.send(ev);
                wake();
            }
            Ok(_) => {}
            Err(e) => {
                let _ = tx.send(Ev::Failed(format!("Whisper failed: {e}")));
                wake();
            }
        }
        if partial {
            busy.store(false, Ordering::SeqCst);
        }
    }
}

/// What an utterance does.
#[derive(Debug, PartialEq)]
pub enum Said {
    /// End the running task and forget the waiting ones.
    Stop,
    /// A bare yes or no. Voice never answers an approval, and it is no command.
    Ignore,
    Run(String),
}

pub fn route(line: &str) -> Said {
    let words = line
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if is_stop_phrase(line)
        || matches!(
            words.as_str(),
            "berhenti" | "stop dulu" | "batal" | "batalkan" | "hentikan"
        )
    {
        return Said::Stop;
    }
    if words.is_empty()
        || matches!(
            words.as_str(),
            "yes" | "yeah" | "yep" | "no" | "ok" | "okay" | "oke" | "allow" | "ya" | "iya"
        )
    {
        return Said::Ignore;
    }
    // Whisper ends a sentence with a full stop, the command parser does not want it
    Said::Run(line.trim().trim_end_matches(['.', '!']).to_string())
}

/// A misheard app name after "open" or "buka", such as "Spitify". Only opening is
/// corrected: a wrong guess must never close something.
pub fn fix_app(line: &str, apps: &[String]) -> String {
    let Some((verb, name)) = line.split_once(' ') else {
        return line.into();
    };
    if !matches!(verb.to_lowercase().as_str(), "open" | "buka") {
        return line.into();
    }
    let low = name.trim().to_lowercase();
    let known = |n: &str| apps.iter().any(|a| a.to_lowercase() == n);
    // speech noise before the name: "open 10 file explorer"
    if let Some((first, rest)) = low.split_once(' ')
        && (first == "the" || first.chars().all(|c| c.is_ascii_digit()))
        && !known(&low)
    {
        let fixed = fix_app(&format!("{verb} {rest}"), apps);
        if fixed
            .split_once(' ')
            .is_some_and(|(_, n)| known(&n.to_lowercase()))
        {
            return fixed;
        }
    }
    // short names are too close to each other
    if low.chars().count() < 5 || apps.iter().any(|a| a.to_lowercase() == low) {
        return line.into();
    }
    let mut near = apps.iter().filter(|a| {
        let a = a.to_lowercase();
        a.chars().next() == low.chars().next() && distance(&a, &low) <= 2
    });
    match (near.next(), near.next()) {
        (Some(app), None) => format!("{verb} {app}"),
        _ => line.into(),
    }
}

/// Letters to change, add or remove to get from `a` to `b`.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let next = (diag + usize::from(x != *y))
                .min(row[j] + 1)
                .min(row[j + 1] + 1);
            diag = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixes_a_misheard_app_only_when_one_fits() {
        let apps = ["Spotify", "Steam", "Slack"].map(String::from);
        assert_eq!(fix_app("Open Spitify", &apps), "Open Spotify");
        assert_eq!(fix_app("Close Spitify", &apps), "Close Spitify");
        assert_eq!(fix_app("Open Steak", &apps), "Open Steam");
        assert_eq!(fix_app("Open the file", &apps), "Open the file");
    }

    #[test]
    fn drops_a_stray_word_before_an_app() {
        let apps = ["File Explorer", "Steps Recorder"].map(String::from);
        assert_eq!(fix_app("open 10 file expoler", &apps), "open File Explorer");
        assert_eq!(
            fix_app("open 20 File Explorer", &apps),
            "open file explorer"
        );
        assert_eq!(
            fix_app("open the File Explorer", &apps),
            "open file explorer"
        );
        assert_eq!(fix_app("open 10 things", &apps), "open 10 things");
    }

    #[test]
    fn routes_what_was_heard() {
        assert_eq!(route("Stop."), Said::Stop);
        assert_eq!(route("Berhenti!"), Said::Stop);
        assert_eq!(route("Cancel"), Said::Stop);
        assert_eq!(route("Yes."), Said::Ignore);
        assert_eq!(route("Iya"), Said::Ignore);
        assert_eq!(route("Open Spotify."), Said::Run("Open Spotify".into()));
    }
}
