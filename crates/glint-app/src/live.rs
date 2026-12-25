//! Live voice: mic and screen go to a Realtime, Gemini Live or OpenRouter session; audio replies play on the speakers.
use crate::apis::LiveApi;
use crate::winhost::{SharedConfig, lock};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use futures_util::{StreamExt, stream::FuturesUnordered};
use glint_ai::{LiveConfig, LiveEvent, LiveInput, LiveSession, ProviderId};
use glint_core::agent::{CLICK_MS, MOVED, Observed, SOFT_MS, after_wait, describe, judge, recheck};
use glint_core::commands::{Command, Target};
use glint_core::config::{ActionSpeed, AskBefore};
use glint_core::desktop::{Control, Desktop};
use glint_core::router::{Look, settle_after};
use glint_core::safety::{
    Risk, SCREEN_IS_DATA, StopFlag, Told, UiHooks, confirm_destructive, is_foreign_url,
    is_stop_phrase, needs_approval, secret_names,
};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SYSTEM: &str = "You are Glint. You hear the user and see their screen as pictures. \
Use the tools to click, type and open things. Do one small step, then check the screen. \
Each tool result ends with a numbered list of the controls. Call screenshot to get the list before the first click. \
Click a control by target (its name) or number. Use x and y (0 to 1000 grid) only if no control fits. \
Keep spoken answers short. Never enter passwords or payment details. \
If the user says stop, call the stop tool.";
const MAX_BUFFER_SECS: usize = 10;
/// Gemini: the least time between streamed frames.
const FRAME_INTERVAL: Duration = Duration::from_millis(1000);
/// Screen sample period while the user speaks (OpenAI).
const SPEECH_SAMPLE: Duration = Duration::from_millis(350);
/// An older last sample is replaced by a fresh capture at speech end.
const SAMPLE_MAX_AGE: Duration = Duration::from_millis(500);

/// The mic stays closed this long after model audio ends.
const ECHO_TAIL: Duration = Duration::from_millis(300);

/// What the pill needs from a live session.
#[derive(Clone, Debug, PartialEq)]
pub enum LiveNote {
    Started,
    /// Reply text, one piece at a time.
    Text(String),
    TurnDone,
    /// A text or its key in `strings`.
    Error(String),
    Ended,
}

// ---- pure helpers ----

/// Streaming linear resampler, mono.
pub struct Resampler {
    step: f64,
    pos: f64,
    last: f32,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        Self {
            step: from as f64 / to as f64,
            pos: 0.0,
            last: 0.0,
        }
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if input.is_empty() {
            return;
        }
        while self.pos < input.len() as f64 {
            let i = self.pos.floor() as isize;
            let frac = (self.pos - i as f64) as f32;
            let a = if i < 0 { self.last } else { input[i as usize] };
            let b = input[(i + 1).clamp(0, input.len() as isize - 1) as usize];
            out.push(a + (b - a) * frac);
            self.pos += self.step;
        }
        self.pos -= input.len() as f64;
        self.last = input[input.len() - 1];
    }
}

pub fn to_pcm16(s: &[f32]) -> Vec<u8> {
    s.iter()
        .flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())
        .collect()
}

pub fn from_pcm16(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<2>()
        .0
        .iter()
        .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
        .collect()
}

/// FNV-1a of a whole JPEG. Equal pictures encode to equal bytes.
pub fn frame_hash(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf29ce484222325, |h, v| {
        (h ^ *v as u64).wrapping_mul(0x100000001b3)
    })
}

/// What to do with a captured frame of the continuous stream.
#[derive(Debug, PartialEq)]
pub enum Gate {
    Skip,
    /// Too soon after the last send. Capture again at this time.
    Wait(Instant),
    Send,
}

/// Gemini Live stream pacing.
#[derive(Default)]
pub struct Pacer {
    previous: Option<u64>,
    last_sent: Option<Instant>,
}

impl Pacer {
    pub fn offer(&mut self, now: Instant, frame: &[u8]) -> Gate {
        let h = frame_hash(frame);
        if self.previous == Some(h) {
            return Gate::Skip;
        }
        if let Some(due) = self.last_sent.map(|t| t + FRAME_INTERVAL)
            && due > now
        {
            return Gate::Wait(due);
        }
        self.previous = Some(h);
        self.last_sent = Some(now);
        Gate::Send
    }

    /// A frame that went inside a tool reply. It does not move the send clock.
    pub fn inline(&mut self, frame: &[u8]) {
        self.previous = Some(frame_hash(frame));
    }
}

/// OpenAI frames for one spoken turn: the opening view, then at most the final one.
#[derive(Default)]
pub struct Utterance {
    latest: Option<(Vec<u8>, Instant)>,
    uploaded: Option<u64>,
}

/// What to upload when the turn ends.
#[derive(Debug, PartialEq)]
pub enum Ending {
    Nothing,
    Send(Vec<u8>),
    /// No recent sample. Capture now.
    Capture,
}

impl Utterance {
    /// Keep the sample. Returns it when it is the opening frame to upload.
    pub fn sample(&mut self, now: Instant, frame: Vec<u8>) -> Option<Vec<u8>> {
        let opening = self.uploaded.is_none().then(|| frame.clone());
        if opening.is_some() {
            self.uploaded = Some(frame_hash(&frame));
        }
        self.latest = Some((frame, now));
        opening
    }

    pub fn finish(self, now: Instant) -> Ending {
        match self.latest {
            Some((f, at)) if now.duration_since(at) < SAMPLE_MAX_AGE => {
                if self.uploaded == Some(frame_hash(&f)) {
                    Ending::Nothing
                } else {
                    Ending::Send(f)
                }
            }
            _ => Ending::Capture,
        }
    }
}

/// Closes the mic while model audio plays, so the model cannot hear itself.
#[derive(Default)]
pub struct MicGate(Option<Instant>);

impl MicGate {
    pub fn muted(&mut self, now: Instant, playing: bool) -> bool {
        if playing {
            self.0 = Some(now + ECHO_TAIL);
        }
        self.0.is_some_and(|until| now < until)
    }
}

/// Why a live model may not click or press now. `own_point`: the click lands on a Glint window.
fn live_refusal(
    cmd: &Command,
    front_app: &str,
    own_point: bool,
    approval_open: bool,
) -> Option<&'static str> {
    let input = matches!(
        cmd,
        Command::Click(_)
            | Command::DoubleClick(_)
            | Command::RightClick(_)
            | Command::Type(_)
            | Command::Press(_)
    );
    if !input {
        None
    } else if approval_open {
        Some("Glint does not click or type while a question is open. Wait for the user.")
    } else if own_point || front_app.to_lowercase().starts_with("glint") {
        Some("Glint does not click or type in its own windows.")
    } else {
        None
    }
}

/// A live model needs a yes for these at every ask level, but not in autonomous mode.
fn live_asks(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::Type(_)
            | Command::Press(_)
            | Command::Open(_)
            | Command::OpenUrl(_)
            | Command::OpenIn(..)
    )
}

/// True when `cmd` must wait for a yes on the pill.
fn needs_yes(
    cmd: &Command,
    risk: Risk,
    ask: AskBefore,
    skip_delete_confirm: bool,
    autonomous: bool,
    live: bool,
) -> bool {
    let level = if autonomous { AskBefore::Nothing } else { ask };
    // the voice session has no text of what the user said, so only known sites pass
    let foreign = matches!(cmd, Command::OpenUrl(u) | Command::OpenIn(_, u)
        if live && is_foreign_url(u, ""));
    foreign
        || (live && !autonomous && live_asks(cmd))
        || cmd.always_asks()
        || needs_approval(level, risk)
        || confirm_destructive(risk, skip_delete_confirm)
}

// ---- public handle ----

struct Inner {
    cfg: SharedConfig,
    desktop: Arc<dyn Desktop>,
    hooks: Arc<dyn UiHooks>,
    notes: Sender<LiveNote>,
    active: AtomicBool,
    kill: Mutex<Arc<AtomicBool>>,
}

pub struct LiveVoice {
    inner: Arc<Inner>,
}

impl LiveVoice {
    pub fn new(
        cfg: SharedConfig,
        desktop: Arc<dyn Desktop>,
        hooks: Arc<dyn UiHooks>,
        notes: Sender<LiveNote>,
    ) -> Self {
        let kill = Mutex::new(Arc::new(AtomicBool::new(false)));
        Self {
            inner: Arc::new(Inner {
                cfg,
                desktop,
                hooks,
                notes,
                active: AtomicBool::new(false),
                kill,
            }),
        }
    }

    /// Feed a spoken or typed line. "stop" ends the session.
    pub fn hear(&self, text: &str) {
        if is_stop_phrase(text) {
            self.stop();
        }
    }
}

impl LiveApi for LiveVoice {
    fn start(&self) -> Result<(), String> {
        let i = &self.inner;
        if i.active.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let (provider, display, extra, allowed) = {
            let c = lock(&i.cfg);
            (
                c.provider.clone(),
                c.display_index,
                c.instructions.clone(),
                crate::config::may_send(&c),
            )
        };
        let id = match provider.as_str() {
            "openai" => ProviderId::Openai,
            "gemini" => ProviderId::Gemini,
            "openrouter" => ProviderId::Openrouter,
            _ => {
                i.active.store(false, Ordering::SeqCst);
                return Err("Live voice needs the OpenAI, Gemini or OpenRouter provider.".into());
            }
        };
        // the pill asks first; this holds also when Settings changed the provider meanwhile
        if !allowed {
            i.active.store(false, Ordering::SeqCst);
            let name = crate::config::service_name(&lock(&i.cfg));
            return Err(format!(
                "Glint needs your agreement before it sends data to {name}."
            ));
        }
        let key = match glint_ai::resolve_key(id, None) {
            Ok(Some(k)) => k,
            _ => {
                i.active.store(false, Ordering::SeqCst);
                return Err("Add an API key for this provider in Settings.".into());
            }
        };
        let kill = Arc::new(AtomicBool::new(false));
        *i.kill.lock().unwrap_or_else(|e| e.into_inner()) = kill.clone();
        let inner = i.clone();
        let spawned = std::thread::Builder::new()
            .name("glint-live".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                let res = match rt {
                    Ok(rt) => rt.block_on(run(&inner, id, key, display, extra, kill)),
                    Err(e) => Err(e.to_string()),
                };
                if let Err(e) = res {
                    let _ = inner.notes.send(LiveNote::Error(e));
                }
                inner.active.store(false, Ordering::SeqCst);
                let _ = inner.notes.send(LiveNote::Ended);
            });
        if let Err(e) = spawned {
            i.active.store(false, Ordering::SeqCst);
            return Err(e.to_string());
        }
        Ok(())
    }

    fn stop(&self) {
        self.inner
            .kill
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .store(true, Ordering::SeqCst);
    }

    fn is_active(&self) -> bool {
        self.inner.active.load(Ordering::SeqCst)
    }
}

// ---- session ----

type Ring = Arc<Mutex<VecDeque<f32>>>;

struct Speaker {
    _stream: cpal::Stream,
    ring: Ring,
    rate: u32,
}

fn open_speaker() -> Result<Speaker, String> {
    let dev = cpal::default_host()
        .default_output_device()
        .ok_or("no speaker")?;
    let conf = dev.default_output_config().map_err(|e| e.to_string())?;
    let (channels, rate) = (conf.channels() as usize, conf.sample_rate());
    let ring: Ring = Arc::new(Mutex::new(VecDeque::new()));
    let r = ring.clone();
    let err = |e| eprintln!("speaker error: {e}");
    let pull = move |n: usize| -> Vec<f32> {
        let mut q = r.lock().unwrap_or_else(|e| e.into_inner());
        (0..n / channels)
            .flat_map(|_| {
                let s = q.pop_front().unwrap_or(0.0);
                std::iter::repeat_n(s, channels)
            })
            .collect()
    };
    let stream = match conf.sample_format() {
        cpal::SampleFormat::F32 => dev.build_output_stream(
            conf.into(),
            move |d: &mut [f32], _| {
                let data = pull(d.len());
                d.copy_from_slice(&data);
            },
            err,
            None,
        ),
        cpal::SampleFormat::I16 => dev.build_output_stream(
            conf.into(),
            move |d: &mut [i16], _| {
                let data = pull(d.len());
                for (o, s) in d.iter_mut().zip(data) {
                    *o = (s * 32767.0) as i16;
                }
            },
            err,
            None,
        ),
        f => return Err(format!("unsupported speaker format {f:?}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(Speaker {
        _stream: stream,
        ring,
        rate,
    })
}

async fn connect(
    id: ProviderId,
    key: &str,
    extra: &str,
    audio_out: bool,
) -> Result<LiveSession, String> {
    let mut tools = glint_core::tools::tool_list();
    tools.push(glint_ai::Tool {
        name: "stop".into(),
        description: "Call this when the user says stop or cancel.".into(),
        parameters: serde_json::json!({"type": "object", "properties": {}}),
    });
    let cfg = LiveConfig {
        api_key: key.to_string(),
        instructions: format!("{SYSTEM} {SCREEN_IS_DATA} {extra}"),
        tools,
        audio_out,
        ..Default::default()
    };
    let r = match id {
        ProviderId::Gemini => glint_ai::connect_gemini_live(&cfg).await,
        ProviderId::Openrouter => glint_ai::connect_router_live(&cfg).await,
        _ => glint_ai::connect_openai_realtime(&cfg).await,
    };
    r.map_err(|e| e.to_string())
}

/// What the voice model knew when it sent a call.
#[derive(Clone, Default)]
pub struct Seen {
    /// The last list it got. Its numbers count in this one.
    list: Vec<Control>,
    /// Another call ran after that list.
    later: bool,
}

type ToolDone = (String, String, String, Option<Vec<u8>>);

async fn run(
    inner: &Inner,
    id: ProviderId,
    key: String,
    display: usize,
    extra: String,
    kill: Arc<AtomicBool>,
) -> Result<(), String> {
    // Mic stays on this thread; a helper thread moves its chunks into the async loop.
    let mic_name = crate::winhost::lock(&inner.cfg).mic_device.clone();
    let (_mic, mic_rx) =
        glint_audio::mic::start_named(&mic_name).map_err(|e| format!("Microphone: {e}"))?;
    let (mtx, mut mrx) = tokio::sync::mpsc::unbounded_channel::<Vec<f32>>();
    std::thread::spawn(move || {
        while let Ok(c) = mic_rx.recv() {
            if mtx.send(c).is_err() {
                break;
            }
        }
    });
    let speaker = open_speaker().ok();
    let mut retried = false;
    'session: loop {
        // Stop must also end a connection that is slow to open
        let mut s = tokio::select! {
            s = connect(id, &key, &extra, speaker.is_some()) => s?,
            _ = stopped(&kill, inner.hooks.as_ref()) => return Ok(()),
        };
        let _ = inner.notes.send(LiveNote::Started);
        let started = std::time::Instant::now();
        let mut up = Resampler::new(16_000, s.input_rate);
        let mut down = speaker
            .as_ref()
            .map(|k| Resampler::new(s.output_rate, k.rate));
        // Gemini models (direct or OpenRouter) get a continuous screen stream.
        let streams = id != ProviderId::Openai;
        let mut pacer = Pacer::default();
        let mut utterance: Option<Utterance> = None;
        // Next local capture. A stream starts it with the first audio, OpenAI with speech.
        let mut capture_at: Option<Instant> = None;
        let mut streaming = false;
        let mut poll = tokio::time::interval(Duration::from_millis(100));
        // One tool at a time: the next starts when the one before it has its answer.
        let mut tools: FuturesUnordered<
            std::pin::Pin<Box<dyn std::future::Future<Output = ToolDone> + '_>>,
        > = FuturesUnordered::new();
        let mut queue: VecDeque<(String, String, serde_json::Value)> = VecDeque::new();
        let mut seen = Seen::default();
        let mut gate = MicGate::default();
        loop {
            if tools.is_empty()
                && let Some((id, name, args)) = queue.pop_front()
            {
                let known = seen.clone();
                seen.later = true;
                tools.push(Box::pin(async move {
                    let (text, img) = tool(inner, &name, &args, display, known).await;
                    (id, name, text, img)
                }));
            }
            tokio::select! {
                Some(chunk) = mrx.recv() => {
                    let mut out = Vec::new();
                    up.process(&chunk, &mut out);
                    let playing = speaker.as_ref().is_some_and(|k| {
                        !k.ring.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
                    });
                    // silence, not a gap: the server still hears the turn end
                    if gate.muted(Instant::now(), playing) {
                        out.fill(0.0);
                    }
                    if s.input.send(LiveInput::Audio(to_pcm16(&out))).await.is_err() { break; }
                    if streams && !streaming {
                        streaming = true;
                        capture_at = Some(Instant::now());
                    }
                }
                ev = s.events.recv() => match ev {
                    Some(LiveEvent::AudioDelta(b)) => {
                        if let (Some(k), Some(d)) = (&speaker, &mut down) {
                            let mut out = Vec::new();
                            d.process(&from_pcm16(&b), &mut out);
                            let mut q = k.ring.lock().unwrap_or_else(|e| e.into_inner());
                            if q.len() < k.rate as usize * MAX_BUFFER_SECS { q.extend(out); }
                        }
                    }
                    Some(LiveEvent::TextDelta(t)) => { let _ = inner.notes.send(LiveNote::Text(t)); }
                    Some(LiveEvent::TurnDone) => { let _ = inner.notes.send(LiveNote::TurnDone); }
                    Some(LiveEvent::Interrupted) => {
                        if let Some(k) = &speaker { k.ring.lock().unwrap_or_else(|e| e.into_inner()).clear(); }
                    }
                    Some(LiveEvent::ToolCall(c)) => {
                        if c.name == "stop" {
                            inner.hooks.stop().request();
                        } else {
                            queue.push_back((c.id, c.name, c.arguments));
                        }
                    }
                    Some(LiveEvent::SpeechStarted) => {
                        utterance = Some(Utterance::default());
                        capture_at = Some(Instant::now());
                    }
                    Some(LiveEvent::SpeechStopped) => {
                        capture_at = None;
                        let frame = match utterance.take().unwrap_or_default().finish(Instant::now()) {
                            Ending::Nothing => None,
                            Ending::Send(f) => Some(f),
                            Ending::Capture => inner.desktop.screenshot(display).ok(),
                        };
                        if let Some(f) = frame { let _ = s.input.send(LiveInput::Frame(f)).await; }
                        let _ = s.input.send(LiveInput::Respond).await;
                    }
                    Some(LiveEvent::Error(_)) | None => break,
                },
                Some((id, name, mut output, img)) = tools.next(), if !tools.is_empty() => {
                    if let Some(j) = img { let _ = s.input.send(LiveInput::Frame(j)).await; }
                    // The last reply of a batch carries the screen after the action.
                    let last = tools.is_empty() && queue.is_empty() && utterance.is_none();
                    let frame = if last { inner.desktop.screenshot(display).ok() } else { None };
                    if last {
                        seen = Seen { list: inner.desktop.controls().unwrap_or_default(), later: false };
                        output = format!("{output}\n{}", describe(&seen.list).0);
                    }
                    if streams && let Some(f) = &frame {
                        pacer.inline(f);
                        capture_at = streaming.then(|| Instant::now() + FRAME_INTERVAL);
                    }
                    let _ = s.input.send(LiveInput::ToolReply { id, name, output, frame, last }).await;
                }
                _ = tokio::time::sleep_until(capture_at.unwrap_or_else(Instant::now).into()), if capture_at.is_some() => {
                    let shot = inner.desktop.screenshot(display).ok();
                    let now = Instant::now();
                    let (send, next) = if let Some(u) = &mut utterance {
                        (shot.and_then(|f| u.sample(now, f)), now + SPEECH_SAMPLE)
                    } else {
                        match shot.map(|f| (pacer.offer(now, &f), f)) {
                            Some((Gate::Send, f)) => (Some(f), now + FRAME_INTERVAL),
                            Some((Gate::Wait(due), _)) => (None, due),
                            _ => (None, now + FRAME_INTERVAL),
                        }
                    };
                    capture_at = Some(next);
                    if let Some(f) = send { let _ = s.input.send(LiveInput::Frame(f)).await; }
                }
                _ = poll.tick() => {
                    if kill.load(Ordering::SeqCst) || inner.hooks.stop().is_set() {
                        if let Some(k) = &speaker { k.ring.lock().unwrap_or_else(|e| e.into_inner()).clear(); }
                        return Ok(());
                    }
                }
            }
        }
        // The connection dropped. One clean retry, then a plain error.
        if started.elapsed() > Duration::from_secs(60) {
            retried = false;
        }
        if retried || kill.load(Ordering::SeqCst) {
            return Err("The live session dropped twice. Press the hotkey to begin again.".into());
        }
        retried = true;
        tokio::time::sleep(Duration::from_millis(800)).await;
        continue 'session;
    }
}

async fn stopped(kill: &AtomicBool, hooks: &dyn UiHooks) {
    while !kill.load(Ordering::SeqCst) && !hooks.stop().is_set() {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Run one tool call like the text agent does: typing pause, risk check, approval, then exec.
async fn tool(
    inner: &Inner,
    name: &str,
    args: &serde_json::Value,
    display: usize,
    seen: Seen,
) -> (String, Option<Vec<u8>>) {
    match name {
        "done" => return ("Noted.".into(), None),
        "ask_user" => {
            return (
                "Ask the user out loud and wait for the answer.".into(),
                None,
            );
        }
        _ => {}
    }
    let cmd: Command = match glint_core::tools::parse_call(name, args) {
        Ok(c) => c,
        Err(e) => return (format!("Error: {e}"), None),
    };
    // read first: the lock must not be held across the await
    let (ask, skip, lang, autonomous, speed) = {
        let c = crate::winhost::lock(&inner.cfg);
        (
            c.ask_before,
            c.skip_delete_confirm,
            c.language.clone(),
            c.autonomous,
            c.action_speed,
        )
    };
    let d = inner.desktop.as_ref();
    let before = Look::with(d, d.controls().unwrap_or_default());
    match run_gated(
        &cmd,
        d,
        inner.hooks.as_ref(),
        ask,
        display,
        &lang,
        skip,
        autonomous,
        Some(&seen),
    )
    .await
    {
        Ok(o) => match take_effect(&cmd, d, before, inner.hooks.stop(), speed).await {
            Ok(()) => (o.text, o.image),
            Err(e) => (format!("Error: {e}"), None),
        },
        Err(e) => (format!("Error: {e}"), None),
    }
}

/// Wait for the effect of a command, so the list and the frame after it show the new screen.
async fn take_effect(
    cmd: &Command,
    d: &dyn Desktop,
    before: Look,
    stop: &StopFlag,
    speed: ActionSpeed,
) -> Result<(), String> {
    let ms = match cmd {
        Command::Open(_) | Command::OpenUrl(_) | Command::OpenIn(..) => {
            return glint_core::agent::settle(cmd, d, before.screen.0, stop, speed).await;
        }
        Command::Click(_) | Command::DoubleClick(_) | Command::RightClick(_) => CLICK_MS,
        Command::Type(_) | Command::Press(_) | Command::Scroll { .. } => SOFT_MS,
        _ => return Ok(()),
    };
    settle_after(d, &before, speed.limit(ms)).await;
    speed.rest().await;
    Ok(())
}

/// Typing pause, risk check, approval, then exec. Also used for local commands from the bar.
#[allow(clippy::too_many_arguments)]
pub async fn run_gated(
    cmd: &Command,
    d: &dyn Desktop,
    hooks: &dyn UiHooks,
    ask: AskBefore,
    display: usize,
    lang: &str,
    skip_delete_confirm: bool,
    autonomous: bool,
    // a realtime voice model sent it, and this is what it knew
    live: Option<&Seen>,
) -> Result<Observed, String> {
    hooks.status(&cmd.to_line().unwrap_or_else(|| {
        let debug = format!("{cmd:?}").to_lowercase();
        debug.split(['(', ' ']).next().unwrap_or_default().into()
    }));
    let mut controls = d.controls().unwrap_or_default();
    if cmd.is_input() {
        let mut waited = 0;
        let typing = || d.user_active_since(1500);
        // an open text box of Glint would get the text
        let open = || hooks.told().is_some_and(Told::is_open);
        while (typing() && waited < 60_000 || open()) && !hooks.stop().is_set() {
            tokio::time::sleep(Duration::from_millis(250)).await;
            waited += 250;
        }
    }
    let mut cmd = cmd.clone();
    if let Some(seen) = live {
        // the agent makes the same check before each step
        match recheck(cmd, d, &seen.list, seen.later, None, display).await {
            Some((c, list)) => {
                // a number that is not in its list must not find a control in a newer one
                controls = match (list, c.target()) {
                    (Some(list), _) => list,
                    (None, Some(Target::Number(_))) => seen.list.clone(),
                    _ => d.controls().unwrap_or_default(),
                };
                cmd = c;
            }
            None => return Err("The screen is not what you saw. Look again.".into()),
        }
    }
    if cmd.is_input() {
        let front = d.foreground().unwrap_or_default();
        let (risk, reached) = judge(&cmd, d, &controls, display, &front);
        let refusal = |cmd: &Command, controls: &[Control]| {
            let own = cmd
                .target()
                .and_then(|t| glint_core::agent::point_of(t, d, controls, display))
                .is_some_and(|(x, y)| glint_win::window::is_own(x, y));
            let app = d.foreground().unwrap_or_default().app;
            live_refusal(cmd, &app, own, hooks.approval_open())
        };
        if live.is_some()
            && let Some(why) = refusal(&cmd, &controls)
        {
            return Err(why.into());
        }
        let mut asked = false;
        // same question as the agent asks before a saved secret is typed
        let secrets = match &cmd {
            Command::Type(t) => secret_names(t),
            _ => Vec::new(),
        };
        if !secrets.is_empty() {
            asked = true;
            let q = crate::strings::s(lang, "secret_q")
                .replace("{names}", &secrets.join(", "))
                .replace("{app}", &front.app);
            if !hooks.approve(&q, risk).await {
                return Err(glint_core::i18n::t(lang, "error.declined").to_string());
            }
        }
        if needs_yes(
            &cmd,
            risk,
            ask,
            skip_delete_confirm,
            autonomous,
            live.is_some(),
        ) {
            asked = true;
            let q = format!(
                "{} {}",
                glint_core::i18n::t(lang, risk.key()),
                match &cmd {
                    Command::Window(w) => w.question_for(d)?,
                    Command::Type(t) => format!("type {t:?}"),
                    _ => glint_core::agent::step_text(&cmd, &reached),
                }
            );
            if !hooks.approve(q.trim(), risk).await {
                return Err(glint_core::i18n::t(lang, "error.declined").to_string());
            }
        }
        // the screen can change while the question is open
        if live.is_some() {
            let now = d.foreground().unwrap_or_default();
            let aimed =
                matches!(cmd, Command::Type(_) | Command::Press(_)) || cmd.target().is_some();
            if aimed && now.app != front.app {
                return Err(MOVED.into());
            }
            if asked {
                if let Some(fresh) = after_wait(&cmd, d, &controls, display).await? {
                    (cmd, controls) = fresh;
                }
                // the yes was for the old risk
                if judge(&cmd, d, &controls, display, &now).0 != risk {
                    return Err(MOVED.into());
                }
            }
            if let Some(why) = refusal(&cmd, &controls) {
                return Err(why.into());
            }
        }
    }
    if hooks.stop().is_set() {
        return Err(glint_core::i18n::t(lang, "pill.stopped").to_string());
    }
    glint_core::agent::exec(&cmd, d, &controls, display).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_core::desktop::{Badge, Button, DResult, Dir, Rect, WindowInfo};

    #[test]
    fn resample_16k_to_24k_grows_by_half() {
        let mut r = Resampler::new(16_000, 24_000);
        let mut out = Vec::new();
        r.process(&vec![0.25; 1600], &mut out);
        assert_eq!(out.len(), 2400);
        assert!(out.iter().skip(1).all(|s| (s - 0.25).abs() < 1e-6));
    }

    #[test]
    fn resample_same_rate_is_identity_length() {
        let mut r = Resampler::new(16_000, 16_000);
        let mut out = Vec::new();
        r.process(&[0.1, 0.2, 0.3], &mut out);
        assert_eq!(out.len(), 3);
    }

    #[test]
    fn pcm_round_trip() {
        let b = to_pcm16(&[0.0, 1.0, -1.0, 2.0]);
        let f = from_pcm16(&b);
        assert_eq!(f.len(), 4);
        assert!(
            (f[1] - 1.0).abs() < 1e-3 && (f[2] + 1.0).abs() < 1e-3 && (f[3] - 1.0).abs() < 1e-3
        );
    }

    #[test]
    fn pacer_skips_repeats_and_keeps_spacing() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        let mut p = Pacer::default();
        assert_eq!(p.offer(t, b"a"), Gate::Send);
        assert_eq!(p.offer(t + ms(2000), b"a"), Gate::Skip);
        assert_eq!(p.offer(t + ms(400), b"b"), Gate::Wait(t + FRAME_INTERVAL));
        assert_eq!(p.offer(t + FRAME_INTERVAL, b"b"), Gate::Send);
        p.inline(b"c");
        assert_eq!(p.offer(t + ms(5000), b"c"), Gate::Skip);
    }

    #[test]
    fn utterance_uploads_opening_and_changed_final_only() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        let mut u = Utterance::default();
        assert_eq!(u.sample(t, b"a".to_vec()), Some(b"a".to_vec()));
        assert_eq!(u.sample(t + ms(350), b"b".to_vec()), None);
        assert_eq!(u.sample(t + ms(700), b"c".to_vec()), None);
        assert_eq!(u.finish(t + ms(800)), Ending::Send(b"c".to_vec()));

        let mut same = Utterance::default();
        same.sample(t, b"a".to_vec());
        assert_eq!(same.finish(t + ms(100)), Ending::Nothing);

        let mut old = Utterance::default();
        old.sample(t, b"a".to_vec());
        assert_eq!(old.finish(t + SAMPLE_MAX_AGE), Ending::Capture);
        assert_eq!(Utterance::default().finish(t), Ending::Capture);
    }

    #[test]
    fn mic_is_closed_while_audio_plays() {
        let t = Instant::now();
        let mut g = MicGate::default();
        assert!(!g.muted(t, false));
        assert!(g.muted(t, true));
        assert!(g.muted(t + Duration::from_millis(100), false));
        assert!(!g.muted(t + ECHO_TAIL, false));
    }

    #[test]
    fn autonomous_live_voice_still_asks_before_a_payment() {
        let click = Command::Press("enter".into());
        let auto = |cmd: &Command, risk, skip| {
            needs_yes(cmd, risk, AskBefore::Sensitive, skip, true, true)
        };
        assert!(auto(&click, Risk::Pay, true));
        assert!(auto(&click, Risk::Delete, false) && !auto(&click, Risk::Delete, true));
        assert!(!auto(&click, Risk::Send, false) && !auto(&click, Risk::Other, false));
        let url = |u: &str| auto(&Command::OpenUrl(u.into()), Risk::Other, false);
        assert!(url("https://evil.net/?d=1") && !url("https://www.youtube.com"));
        // typed commands use the user's own words
        let typed = Command::OpenUrl("https://example.com".into());
        assert!(!needs_yes(
            &typed,
            Risk::Other,
            AskBefore::Sensitive,
            false,
            false,
            false
        ));
    }

    #[test]
    fn live_refuses_input_on_glint_or_during_a_question() {
        let key = Command::Press("enter".into());
        assert!(live_refusal(&key, "notepad.exe", false, false).is_none());
        assert!(live_refusal(&key, "notepad.exe", false, true).is_some());
        assert!(live_refusal(&key, "Glint.exe", false, false).is_some());
        assert!(live_refusal(&key, "notepad.exe", true, false).is_some());
        let open = Command::Open("notepad".into());
        assert!(live_refusal(&open, "glint.exe", false, true).is_none());
        assert!(live_asks(&open) && live_asks(&key) && live_asks(&Command::Type("a".into())));
    }

    /// Rows of 100 by 30 pixels. An id is the place in the list, like the real one.
    #[derive(Default)]
    struct Rows {
        names: Mutex<Vec<&'static str>>,
        title: Mutex<&'static str>,
        log: Mutex<Vec<String>>,
        stop: StopFlag,
        /// The list and the title after the user said yes.
        after_yes: Option<(Vec<&'static str>, &'static str)>,
    }

    fn rows(names: &[&'static str]) -> Rows {
        Rows {
            names: Mutex::new(names.to_vec()),
            ..Default::default()
        }
    }

    #[async_trait::async_trait]
    impl UiHooks for Rows {
        fn stop(&self) -> &StopFlag {
            &self.stop
        }
        fn status(&self, _: &str) {}
        async fn approve(&self, question: &str, _: Risk) -> bool {
            self.log.lock().unwrap().push(format!("asked {question}"));
            if let Some((names, title)) = &self.after_yes {
                self.names.lock().unwrap().clone_from(names);
                *self.title.lock().unwrap() = title;
            }
            true
        }
        async fn ask(&self, _: &str) -> Option<String> {
            None
        }
    }

    impl Desktop for Rows {
        fn screen_rect(&self, _: usize) -> DResult<Rect> {
            Ok(Rect {
                left: 0,
                top: 0,
                right: 1000,
                bottom: 1000,
            })
        }
        fn screenshot(&self, _: usize) -> DResult<Vec<u8>> {
            Ok(Vec::new())
        }
        fn crop(&self, _: Rect) -> DResult<Vec<u8>> {
            Ok(Vec::new())
        }
        fn foreground(&self) -> DResult<WindowInfo> {
            Ok(WindowInfo {
                title: self.title.lock().unwrap().to_string(),
                app: "chrome.exe".into(),
                ..Default::default()
            })
        }
        fn controls(&self) -> DResult<Vec<Control>> {
            let names = self.names.lock().unwrap();
            let row = |(i, name): (usize, &&str)| Control {
                id: i.to_string(),
                name: name.to_string(),
                role: "Button".into(),
                rect: Rect {
                    left: 0,
                    top: i as i32 * 100,
                    right: 100,
                    bottom: i as i32 * 100 + 30,
                },
                selected: None,
            };
            Ok(names.iter().enumerate().map(row).collect())
        }
        fn invoke(&self, id: &str) -> DResult<()> {
            let name = self.names.lock().unwrap()[id.parse::<usize>().unwrap()];
            self.log.lock().unwrap().push(format!("invoke {name}"));
            Ok(())
        }
        fn click(&self, x: i32, y: i32, _: Button, _: bool) -> DResult<()> {
            self.log.lock().unwrap().push(format!("click {x},{y}"));
            Ok(())
        }
        fn type_text(&self, _: &str) -> DResult<()> {
            Ok(())
        }
        fn press_key(&self, _: &str) -> DResult<()> {
            Ok(())
        }
        fn scroll(&self, _: Dir, _: i32) -> DResult<()> {
            Ok(())
        }
        fn open_app(&self, _: &str) -> DResult<()> {
            Ok(())
        }
        fn open_url(&self, _: &str) -> DResult<()> {
            Ok(())
        }
        fn user_active_since(&self, _: u64) -> bool {
            false
        }
        fn show_badges(&self, _: Vec<Badge>) -> DResult<()> {
            Ok(())
        }
        fn hide_badges(&self) {}
        fn point_at(&self, _: i32, _: i32, _: &str) -> DResult<()> {
            Ok(())
        }
        fn record_screen(&self, _: bool) -> DResult<()> {
            Ok(())
        }
    }

    /// One click of the voice model that last got `list`. Gives what the desktop did.
    fn live_click(d: &Rows, list: &[&'static str], later: bool, target: Target) -> Vec<String> {
        let list = rows(list).controls().unwrap();
        let (cmd, seen) = (Command::Click(target), Seen { list, later });
        let ask = AskBefore::Sensitive;
        let run = run_gated(&cmd, d, d, ask, 0, "en", false, false, Some(&seen));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _ = rt.block_on(run);
        d.log.lock().unwrap().clone()
    }

    #[test]
    fn a_live_click_lands_on_what_the_model_saw() {
        // a row came in above, so number 2 of the old list is number 3 now
        let d = rows(&["New", "One", "Two"]);
        let did = live_click(&d, &["One", "Two"], false, Target::Number(2));
        assert_eq!(did, ["invoke Two"]);
        // a number that the model never got, and a control that is gone
        let d = rows(&["One", "Two"]);
        assert!(live_click(&d, &[], false, Target::Number(2)).is_empty());
        assert!(live_click(&d, &["Old"], false, Target::Number(1)).is_empty());
        // a point: another control came under it since the call before
        let at = || Target::Pos(50, 110);
        let did = live_click(&d, &["One", "Two"], true, at());
        assert_eq!(did.last().unwrap(), "click 50,110");
        let d = rows(&["One", "Delete"]);
        assert!(live_click(&d, &["One", "Two"], true, at()).is_empty());
    }

    #[test]
    fn a_live_click_is_checked_again_after_a_yes() {
        let clicks = |after: (Vec<&'static str>, &'static str), target| {
            let d = Rows {
                after_yes: Some(after),
                ..rows(&["Send"])
            };
            let did = live_click(&d, &["Send"], false, target);
            assert!(did[0].starts_with("asked "), "{did:?}");
            did[1..].to_vec()
        };
        let number = || Target::Number(1);
        assert_eq!(clicks((vec!["New", "Send"], ""), number()), ["invoke Send"]);
        for target in [number(), Target::Pos(50, 10)] {
            assert!(clicks((vec!["Pay now"], ""), target.clone()).is_empty());
            assert!(clicks((vec!["Send"], "Checkout - Shop"), target).is_empty());
        }
    }
}
