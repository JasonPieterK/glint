//! Live dictation. Local Whisper (mic + VAD) first; Windows speech recognition as fallback.
use crate::{
    Result, SAMPLE_RATE, mic,
    vad::{Vad, VadEvent, trim_speech},
    whisper::{self, WhisperServer},
};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::Duration;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::SpeechRecognition::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::{HSTRING, Interface, Ref};

#[derive(Clone, Debug, PartialEq)]
pub enum DictationEvent {
    /// Live guess. Never type it.
    Partial(String),
    /// A finished segment.
    Final(String),
    Error(String),
}

pub use crate::whisper::WhisperCfg;

/// Running dictation. Dropping it stops the engine.
pub struct Dictation {
    _stop: Sender<()>,
}

type Ready = Sender<std::result::Result<(), String>>;

/// The speech API says this when "Online speech recognition" is off.
const PRIVACY_NOT_ACCEPTED: u32 = 0x8004_5509;
const ONLINE_OFF: &str = "Online speech recognition is off. Turn it on in Windows Settings, Privacy and security, Speech.";
// Whisper needs context: a short cut splits words and it guesses the rest.
const CUT_SECS: usize = 15;
const PRE_ROLL: usize = SAMPLE_RATE as usize * 3 / 10;

impl Dictation {
    /// Windows speech only.
    pub fn start() -> Result<(Dictation, Receiver<DictationEvent>)> {
        Self::start_with(None)
    }

    /// Whisper first when `whisper` is set; Windows speech if it fails to start.
    pub fn start_with(
        whisper: Option<WhisperCfg>,
    ) -> Result<(Dictation, Receiver<DictationEvent>)> {
        let (tx, rx) = channel();
        let mut first = String::new();
        if let Some(cfg) = whisper {
            match launch(tx.clone(), move |tx, stop, ready| {
                run_whisper(cfg, tx, stop, ready)
            }) {
                Ok(stop) => return Ok((Dictation { _stop: stop }, rx)),
                Err(e) => first = format!("{e} Fallback: "),
            }
        }
        match launch(tx, run_windows) {
            Ok(stop) => Ok((Dictation { _stop: stop }, rx)),
            Err(e) => Err(format!("{first}{e}").into()),
        }
    }
}

/// Run an engine on its own thread and wait until it says it is ready.
fn launch<F>(tx: Sender<DictationEvent>, engine: F) -> std::result::Result<Sender<()>, String>
where
    F: FnOnce(Sender<DictationEvent>, Receiver<()>, Ready) + Send + 'static,
{
    let (stop_tx, stop_rx) = channel();
    let (ready_tx, ready_rx) = channel();
    std::thread::spawn(move || engine(tx, stop_rx, ready_tx));
    match ready_rx.recv() {
        Ok(Ok(())) => Ok(stop_tx),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("Speech engine stopped while starting.".into()),
    }
}

fn explain(e: &windows::core::Error) -> String {
    if e.code().0 as u32 == PRIVACY_NOT_ACCEPTED {
        ONLINE_OFF.into()
    } else {
        format!("Windows speech failed: {e}")
    }
}

fn run_windows(tx: Sender<DictationEvent>, stop: Receiver<()>, ready: Ready) {
    let (rec, session) = match setup_windows(&tx) {
        Ok(v) => v,
        Err(e) => {
            let _ = ready.send(Err(explain(&e)));
            return;
        }
    };
    let _ = ready.send(Ok(()));
    let _ = stop.recv(); // returns when Dictation is dropped
    if let Ok(op) = session.StopAsync() {
        let _ = op.join();
    }
    let _ = rec.Close();
}

fn setup_windows(
    tx: &Sender<DictationEvent>,
) -> windows::core::Result<(SpeechRecognizer, SpeechContinuousRecognitionSession)> {
    // SAFETY: first COM call on this fresh thread.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let rec = SpeechRecognizer::new()?;
    let topic = SpeechRecognitionTopicConstraint::Create(
        SpeechRecognitionScenario::Dictation,
        &HSTRING::from("dictation"),
    )?;
    rec.Constraints()?
        .Append(&topic.cast::<ISpeechRecognitionConstraint>()?)?;
    if rec.CompileConstraintsAsync()?.join()?.Status()? != SpeechRecognitionResultStatus::Success {
        return Err(windows::core::Error::new(
            windows::Win32::Foundation::E_FAIL,
            "speech grammar failed to compile",
        ));
    }
    let t = tx.clone();
    rec.HypothesisGenerated(&TypedEventHandler::new(
        move |_, args: Ref<SpeechRecognitionHypothesisGeneratedEventArgs>| {
            if let Some(a) = args.as_ref() {
                let _ = t.send(DictationEvent::Partial(
                    a.Hypothesis()?.Text()?.to_string_lossy(),
                ));
            }
            Ok(())
        },
    ))?;
    let session = rec.ContinuousRecognitionSession()?;
    // 100 ns ticks. The default 20 s silence timeout would end a long dictation.
    session.SetAutoStopSilenceTimeout(TimeSpan {
        duration: 36_000_000_000,
    })?;
    let t = tx.clone();
    session.ResultGenerated(&TypedEventHandler::new(
        move |_, args: Ref<SpeechContinuousRecognitionResultGeneratedEventArgs>| {
            if let Some(a) = args.as_ref() {
                let r = a.Result()?;
                if r.Confidence()? != SpeechRecognitionConfidence::Rejected {
                    let _ = t.send(DictationEvent::Final(r.Text()?.to_string_lossy()));
                }
            }
            Ok(())
        },
    ))?;
    let t = tx.clone();
    session.Completed(&TypedEventHandler::new(
        move |_, args: Ref<SpeechContinuousRecognitionCompletedEventArgs>| {
            if let Some(a) = args.as_ref() {
                let s = a.Status()?;
                if s != SpeechRecognitionResultStatus::Success
                    && s != SpeechRecognitionResultStatus::UserCanceled
                {
                    let _ = t.send(DictationEvent::Error(format!(
                        "Windows speech stopped (status {}).",
                        s.0
                    )));
                }
            }
            Ok(())
        },
    ))?;
    session.StartAsync()?.join()?;
    Ok((rec, session))
}

fn run_whisper(cfg: WhisperCfg, tx: Sender<DictationEvent>, stop: Receiver<()>, ready: Ready) {
    let (server, _mic, chunks) = match setup_whisper(&cfg) {
        Ok(v) => v,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    let _ = ready.send(Ok(()));
    let mut vad = Vad::new(0.02);
    let (mut buf, mut speaking) = (Vec::<f32>::new(), false);
    loop {
        if !matches!(stop.try_recv(), Err(TryRecvError::Empty)) {
            return;
        }
        let chunk = match chunks.recv_timeout(Duration::from_millis(50)) {
            Ok(c) => c,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        buf.extend_from_slice(&chunk);
        let ev = vad.feed(&chunk);
        if ev == Some(VadEvent::SpeechStart) {
            speaking = true;
        }
        if !speaking {
            // keep a short lead-in, because the VAD needs 150 ms to notice speech
            let extra = buf.len().saturating_sub(PRE_ROLL);
            buf.drain(..extra);
            continue;
        }
        let ended = ev == Some(VadEvent::SpeechEnd);
        if ended || buf.len() >= CUT_SECS * SAMPLE_RATE as usize {
            if ended {
                speaking = false;
            }
            let audio = std::mem::take(&mut buf);
            let Some((speech, quiet)) = trim_speech(&audio) else {
                continue;
            };
            match server.transcribe(crate::wav_from_f32(speech), &cfg.language, quiet) {
                Ok(t) if !t.is_empty() => {
                    let _ = tx.send(DictationEvent::Final(t));
                }
                Ok(_) => {}
                Err(e) => {
                    let _ = tx.send(DictationEvent::Error(format!("Whisper failed: {e}")));
                }
            }
        }
    }
}

type Capture = (Arc<WhisperServer>, mic::Mic, Receiver<Vec<f32>>);

fn setup_whisper(cfg: &WhisperCfg) -> std::result::Result<Capture, String> {
    if !cfg.exe.is_file() {
        return Err(format!(
            "Whisper server not found at {}. Set whisper_exe in %APPDATA%\\Glint\\config.json.",
            cfg.exe.display()
        ));
    }
    if !cfg.model.is_file() {
        return Err(format!(
            "Whisper model not found at {}. Set whisper_model in %APPDATA%\\Glint\\config.json.",
            cfg.model.display()
        ));
    }
    let server = whisper::shared(cfg).map_err(|e| e.to_string())?;
    let (mic, chunks) = mic::start().map_err(|e| e.to_string())?;
    Ok((server, mic, chunks))
}
