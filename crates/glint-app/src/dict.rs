//! Dictation session for the pill: event handling, typing, and the pure text rules.
use glint_audio::dictation::{Dictation, DictationEvent, WhisperCfg};
use std::sync::mpsc::{Receiver, channel};

const STOP_PHRASE: &str = "stop dictation";
const SHOWN_MAX: usize = 240;

type Boot = Result<(Dictation, Receiver<DictationEvent>), String>;

pub struct Dict {
    pub shown: String,
    pub partial: String,
    /// Words said while Glint itself had the keyboard, for its text box.
    pub held: String,
    typing: bool,
    session: Option<Dictation>,
    rx: Option<Receiver<DictationEvent>>,
    boot: Option<Receiver<Boot>>,
}

pub enum Poll {
    Running,
    /// Done. The text is a reason to show the user, or its key in `strings`.
    Stopped(Option<String>),
}

impl Dict {
    /// Start the real engines on a worker thread, so the UI never waits for them.
    pub fn start(cfg: WhisperCfg) -> Self {
        let (tx, boot) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(Dictation::start_with(Some(cfg)).map_err(|e| e.to_string()));
        });
        // GLINT_NO_TYPE=1 skips typing, for tests
        Self::new(
            std::env::var_os("GLINT_NO_TYPE").is_none(),
            None,
            Some(boot),
        )
    }

    fn new(
        typing: bool,
        rx: Option<Receiver<DictationEvent>>,
        boot: Option<Receiver<Boot>>,
    ) -> Self {
        Self {
            shown: String::new(),
            partial: String::new(),
            held: String::new(),
            typing,
            session: None,
            rx,
            boot,
        }
    }

    pub fn starting(&self) -> bool {
        self.boot.is_some()
    }

    /// Text for the pill: recent finals plus the live guess.
    pub fn text(&self) -> String {
        let all = join(&self.shown, &self.partial);
        let skip = all.chars().count().saturating_sub(SHOWN_MAX);
        all.chars().skip(skip).collect()
    }

    pub fn poll(&mut self) -> Poll {
        if let Some(b) = &self.boot {
            match b.try_recv() {
                Ok(Ok((session, rx))) => {
                    (self.session, self.rx, self.boot) = (Some(session), Some(rx), None);
                }
                Ok(Err(e)) => return Poll::Stopped(Some(e)),
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(_) => {
                    return Poll::Stopped(Some("Speech engine stopped while starting.".into()));
                }
            }
        }
        while let Some(ev) = self.rx.as_ref().and_then(|r| r.try_recv().ok()) {
            match ev {
                DictationEvent::Partial(p) => self.partial = p,
                DictationEvent::Error(e) => return Poll::Stopped(Some(e)),
                DictationEvent::Log(text, info) => {
                    let said = crate::actionlog::heard(&text);
                    crate::actionlog::note(&format!("dictation: {said}"), &info);
                }
                DictationEvent::Final(f) => {
                    self.partial.clear();
                    let (text, stop) = strip_stop(&f);
                    if let Some(t) = spoken(&text) {
                        self.shown = join(&self.shown, &t);
                        // never type into Glint itself: its text box takes the words from `held`
                        let own = glint_win::shell::foreground_is_self();
                        if own {
                            self.held = join(&self.held, &t);
                        }
                        let flyout = glint_win::apps::foreground()
                            .is_some_and(|w| crate::desktop::is_flyout(&w.process_name));
                        if self.typing && !flyout && !own {
                            let _ = glint_win::input::type_text(&t);
                        }
                    }
                    if stop {
                        return Poll::Stopped(None);
                    }
                }
            }
        }
        Poll::Running
    }
}

/// Remove a trailing "stop dictation" (any case, any trailing punctuation).
/// Returns the text before it and whether it was said.
pub fn strip_stop(seg: &str) -> (String, bool) {
    let t = seg.trim().trim_end_matches(|c: char| !c.is_alphanumeric());
    let lower = t.to_ascii_lowercase();
    if let Some(cut) = lower
        .len()
        .checked_sub(STOP_PHRASE.len())
        .filter(|_| lower.ends_with(STOP_PHRASE))
    {
        let head = &t[..cut];
        if head.chars().last().is_none_or(|c| !c.is_alphanumeric()) {
            return (head.trim_end().to_string(), true);
        }
    }
    (seg.trim().to_string(), false)
}

/// The segment as typed: trimmed, with one trailing space. None if empty.
pub fn spoken(seg: &str) -> Option<String> {
    let t = seg.trim();
    (!t.is_empty()).then(|| format!("{t} "))
}

/// Append a segment to shown text with exactly one space between them.
pub fn join(a: &str, b: &str) -> String {
    match (a.trim_end(), b.trim()) {
        ("", b) => b.to_string(),
        (a, "") => a.to_string(),
        (a, b) => format!("{a} {b}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_stop_phrase() {
        assert_eq!(strip_stop("Stop dictation."), (String::new(), true));
        assert_eq!(
            strip_stop("hello there. Stop dictation"),
            ("hello there.".into(), true)
        );
        assert_eq!(
            strip_stop("nonstop dictation"),
            ("nonstop dictation".into(), false)
        );
        assert_eq!(strip_stop("hello world"), ("hello world".into(), false));
    }

    #[test]
    fn spacing() {
        assert_eq!(spoken("  hi there "), Some("hi there ".into()));
        assert_eq!(spoken("   "), None);
        assert_eq!(join("", "a"), "a");
        assert_eq!(join("a ", " b"), "a b");
        assert_eq!(join("a", ""), "a");
    }
}
