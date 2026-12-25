//! Error codes for the user. The rest of Glint passes plain English texts: the agent loop compares
//! them and the model reads them. The app and the CLI turn such a text into a code here, at the edge.
use crate::i18n::{LANGS, t, tf};

pub struct Code {
    pub id: &'static str,
    /// Keys of the message and the next step in `i18n`.
    pub message: &'static str,
    pub next: &'static str,
    /// The same action can work without a change.
    pub retryable: bool,
    /// The internal texts of this error. `{name}` goes to the message, `{}` only to the log.
    texts: &'static [&'static str],
}

const fn code(
    id: &'static str,
    message: &'static str,
    next: &'static str,
    retryable: bool,
    texts: &'static [&'static str],
) -> Code {
    Code {
        id,
        message,
        next,
        retryable,
        texts,
    }
}

/// An error without a code of its own.
pub const UNKNOWN: &str = "GL-INT-001";
/// A panic.
pub const CRASH: &str = "GL-INT-002";
/// The user stopped the task.
pub const STOPPED: &str = "GL-SAF-005";
/// Another program has the hotkey.
pub const HOTKEY_TAKEN: &str = "GL-CFG-007";

/// Every code. An id never changes and is never used again. docs/errors.md explains them.
pub static CODES: &[Code] = &[
    code(
        "GL-CFG-001",
        "err.cfg.save",
        "next.disk",
        true,
        &["Could not save: {}", "The settings were not saved: {}"],
    ),
    code(
        "GL-CFG-002",
        "err.cfg.values",
        "next.settings_check",
        false,
        &["Some settings are not valid and have their default value now: {name}."],
    ),
    code(
        "GL-CFG-003",
        "err.cfg.damaged",
        "next.settings_check",
        false,
        &[
            "The settings file is damaged. Glint uses the last saved copy. Save the settings to repair the file.",
            "The settings file is damaged and there is no saved copy. Glint uses the default settings.",
            "Bad config.",
        ],
    ),
    code(
        "GL-CFG-004",
        "err.cfg.provider",
        "next.provider",
        false,
        &[
            "Pick a provider.",
            "Pick a provider in Settings.",
            "Unknown provider: {}",
        ],
    ),
    code(
        "GL-CFG-005",
        "err.cfg.hotkey",
        "next.hotkey",
        false,
        &[
            "{} is not valid. Example: Ctrl+Space.",
            "This combination is not allowed. Record a new one.",
            "That key cannot be used. Use a letter, digit, F key, Space, Enter or Tab.",
            "Hold Ctrl, Alt or Win with that key.",
            "bad hotkey text",
        ],
    ),
    code(
        "GL-CFG-006",
        "err.cfg.hotkey_same",
        "next.hotkey",
        false,
        &[
            "The two hotkeys must differ.",
            "Both hotkeys are the same. Change one.",
        ],
    ),
    code(
        "GL-CFG-007",
        "err.cfg.hotkey_taken",
        "next.hotkey",
        false,
        &["hotkey thread died"],
    ),
    code(
        "GL-CFG-008",
        "err.cfg.url",
        "next.url",
        false,
        &[
            "Enter a base URL like https://gateway.example.com/v1.",
            "Use a base URL without credentials, a query or a fragment.",
            "The base URL has no host.",
            "Use https://. Plain http is only allowed on your own network.",
            "Enter a base URL.",
            "Bad Realtime URL.",
            "The Realtime URL must start with wss://.",
            "Bad OpenRouter live URL.",
            "The OpenRouter live URL must start with wss://.",
            "Bad Gemini Live URL.",
            "The Gemini Live URL must start with wss://.",
            "Bad live URL.",
            "--url needs local-fake and an address on this computer.",
            "Enter the base URL without spaces or repeated paths.",
        ],
    ),
    code(
        "GL-CFG-009",
        "err.cfg.value",
        "next.value",
        false,
        &[
            "Pick a language.",
            "Pointer speed runs from 0.5 to 3.",
            "Use true or false.",
            "Use a whole number.",
            "Not a valid value for {}.",
        ],
    ),
    code(
        "GL-CFG-010",
        "err.cfg.unknown",
        "next.config_get",
        false,
        &["Unknown setting: {name}"],
    ),
    code(
        "GL-CFG-011",
        "err.cfg.locked",
        "next.app",
        false,
        &[
            "version is read-only.",
            "{} cannot be set from the CLI.",
            "Autonomous mode cannot be changed from the CLI.",
        ],
    ),
    code(
        "GL-CFG-012",
        "err.cfg.model",
        "next.model",
        false,
        &[
            "No model is set. Pick one.",
            "Open Settings and pick a ChatGPT model that reads images.",
            "No ChatGPT vision model is available.",
            "The provider lists no usable models.",
            "Ollama cloud models are disabled. Choose a local model.",
            "No model.",
            "\"{}\" can't see pictures, so it can't help on screen.",
        ],
    ),
    code(
        "GL-CFG-013",
        "err.cfg.folders",
        "next.signout",
        false,
        &[
            "APPDATA is not set.",
            "No user folder.",
            "No SystemRoot.",
            "Could not find the Glint data folder.",
            "Glint has no folder for the undo log.",
            "No folder for layouts.",
        ],
    ),
    code(
        "GL-CFG-014",
        "err.cfg.login",
        "next.win_settings",
        false,
        &["Saved, but Windows refused the open at login change."],
    ),
    code(
        "GL-KEY-001",
        "err.key.none",
        "next.key_add",
        false,
        &[
            "No API key for {}. Save one in Settings or set its environment variable.",
            "Add an OpenAI API key in Settings.",
            "Add a Gemini API key in Settings.",
            "OpenRouter has no key yet. Save one in Settings.",
            "Add an API key for this provider in Settings.",
            "No key given.",
        ],
    ),
    code(
        "GL-KEY-002",
        "err.key.refused",
        "next.key_paste",
        false,
        &[
            "Check your {} API key.",
            "{} rejected the key. Paste the full key, then retry.",
            "The key was refused for this live model.",
            "The API key has invalid characters.",
            "This server needs a key, or didn't accept the one you entered.",
        ],
    ),
    code(
        "GL-KEY-003",
        "err.key.other",
        "next.key_match",
        false,
        &[
            "This looks like a {label} key. Choose {} for it.",
            "This looks like an {label} key. Choose {} for it.",
        ],
    ),
    code(
        "GL-KEY-004",
        "err.key.wrong",
        "next.key_match",
        false,
        &[
            "Vercel AI Gateway needs its own key, not this one.",
            "OpenRouter keys start with sk-or-. This one does not.",
            "This is not a Gemini key. Create one in Google AI Studio.",
            "That key is for another service. Fix it, clear the box, or skip setup.",
            "{} needs no API key.",
        ],
    ),
    code(
        "GL-KEY-005",
        "err.key.store",
        "next.signout",
        true,
        &[
            "Key store error: {}",
            "The key store is not available.",
            "Could not save the secret list.",
            "Could not save the secret.",
            "Could not delete the secret.",
        ],
    ),
    code(
        "GL-KEY-006",
        "err.key.signin",
        "next.signin",
        false,
        &["Sign in with ChatGPT in Glint Settings."],
    ),
    code(
        "GL-KEY-007",
        "err.key.signin_failed",
        "next.signin",
        true,
        &[
            "The sign-in link points to an unknown site.",
            "You cancelled the sign-in.",
            "Sign-in took too long. Start it again.",
        ],
    ),
    code(
        "GL-KEY-008",
        "err.key.secret_name",
        "next.secret_name",
        false,
        &[
            "Use 1 to 40 letters, digits, - or _ for the name.",
            "Broken secret placeholder.",
            "Bad secret name.",
        ],
    ),
    code(
        "GL-KEY-009",
        "err.key.secret_same",
        "next.other_name",
        false,
        &["That name exists already."],
    ),
    code(
        "GL-KEY-010",
        "err.key.secret_none",
        "next.secret_add",
        false,
        &["Unknown secret {name}."],
    ),
    code(
        "GL-NET-001",
        "err.net.offline",
        "next.online",
        true,
        &[
            "Request failed: {}",
            "No route to {}. Make sure you are online, then retry.",
            "Glint could not open the live connection. Are you online?",
            "Network error: {}",
            "The server at this address did not reply.",
        ],
    ),
    code(
        "GL-NET-002",
        "err.net.timeout",
        "next.online",
        true,
        &[
            "The request took too long.",
            "The live connection timed out. Try again.",
            "The model went silent. Try again.",
        ],
    ),
    code(
        "GL-NET-003",
        "err.net.dropped",
        "next.retry",
        true,
        &[
            "The reply was cut off. The network may have dropped.",
            "The live connection failed.",
            "The live connection dropped.",
            "The session closed. Start it again.",
            "The live session dropped twice. Press the hotkey to begin again.",
            "The ChatGPT reply was cut off.",
            "The Gemini Live session is ending. Reconnect.",
        ],
    ),
    code(
        "GL-NET-004",
        "err.net.server",
        "next.wait",
        true,
        &["{} has a server problem. Retry in a moment."],
    ),
    code(
        "GL-NET-005",
        "err.net.page",
        "next.online",
        true,
        &[
            "the page did not load.",
            "No web access, so no report was made: {}",
        ],
    ),
    code(
        "GL-AI-001",
        "err.ai.credit",
        "next.credit",
        false,
        &[
            "{} has no credit left. Add credit to the account.",
            "{} knows the key, but the account has no credit left or hit a limit.",
            "The OpenRouter account has no credit left.",
            "ChatGPT error: {}usage limit{}",
        ],
    ),
    code(
        "GL-AI-002",
        "err.ai.rate",
        "next.wait",
        true,
        &[
            "{} is limiting requests. Wait a little, then retry.",
            "Too many requests or quota used up. Wait, then retry.",
        ],
    ),
    code(
        "GL-AI-003",
        "err.ai.model",
        "next.model",
        false,
        &[
            "The key has no access to this model. Pick a different model.",
            "{} did not accept the live setup. Check the model and key.",
            "Gemini Live did not accept the setup. Check the model and key.",
            "The server rejected \"{}\". Is the model name correct?",
        ],
    ),
    code(
        "GL-AI-004",
        "err.ai.refused",
        "next.account",
        false,
        &[
            "{} returned {status}. The model may be unavailable.",
            "{} refused the request. Make sure the account has access, then retry.",
            "Google does not offer this service where you are.",
            "The live connection was refused ({status}).",
            "ChatGPT error: {}",
        ],
    ),
    code(
        "GL-AI-005",
        "err.ai.reply",
        "next.retry",
        true,
        &[
            "Glint could not read the model's reply.",
            "The reply stopped with a model error.",
            "The reply from the model is over the size limit.",
            "Invalid response from the model.",
            "{} sent an invalid model list.",
            "its reply was empty.",
            "The AI model sent an empty reply.",
            "The AI model returned no report.",
            "The Realtime response failed.",
            "Gemini Live returned an error.",
            "No user message to send.",
            "The AI model reply was not usable. Nothing was saved. Try again.",
            "The model didn't give a usable answer.",
            "The model asked for a tool Glint does not have.",
            "OpenAI Realtime returned an error.",
            "OpenAI sent tool arguments that Glint cannot read.",
        ],
    ),
    code("GL-AI-006", "err.ai.steps", "next.smaller", false, &[]),
    code(
        "GL-AI-007",
        "err.ai.repeat",
        "next.say_next",
        false,
        &["I stopped: \"{}\" would repeat on the same screen."],
    ),
    code(
        "GL-AI-008",
        "err.ai.cloud",
        "next.cloud",
        false,
        &[
            "Research needs a cloud model. Choose one in Settings.",
            "I could not confirm that the goal is done: \"{}\".",
        ],
    ),
    code(
        "GL-AI-009",
        "err.ai.codex",
        "next.codex",
        true,
        &[
            "Sign in with ChatGPT needs the Codex CLI. Install it first.",
            "Codex did not start. Is the Codex CLI installed correctly?",
            "Could not open the Codex pipe.",
            "The link to Codex dropped.",
            "Codex exited. Install the newest Codex CLI, then retry.",
            "Codex gave no reply to {} in time.",
            "Codex did not start a thread.",
        ],
    ),
    code(
        "GL-AI-010",
        "err.ai.codex_install",
        "next.online",
        true,
        &[
            "The Codex download changed. Try again.",
            "Could not write the Codex files.",
            "Could not create the Codex folder.",
            "The Codex download failed. Try again.",
            "The Codex download stalled.",
            "The Codex download stopped. Try again.",
            "The Codex download did not match its checksum. Nothing was installed.",
            "Could not read the Codex download.",
            "The Codex install stopped.",
            "The Codex install is incomplete.",
            "This computer type is not supported by the Codex CLI.",
        ],
    ),
    code(
        "GL-AI-011",
        "err.ai.live",
        "next.live_provider",
        false,
        &["Live voice needs the OpenAI, Gemini or OpenRouter provider."],
    ),
    code(
        "GL-LOC-001",
        "err.loc.files",
        "next.local_files",
        false,
        &[
            "The local model files were not found. Set them in Settings.",
            "Local mode needs server and model paths.",
            "Bad local model path.",
        ],
    ),
    code(
        "GL-LOC-002",
        "err.loc.start",
        "next.local_test",
        true,
        &[
            "Could not start the local model server. Check its path.",
            "The local model server stopped. Check the model files.",
            "The local model server did not become ready in time.",
            "No free local port: {}",
            "Start the local server to test it.",
        ],
    ),
    code(
        "GL-LOC-003",
        "err.loc.speech",
        "next.voice_files",
        false,
        &[
            "The speech model was not found. Check Settings, Voice.",
            "Whisper server not found at {}. Set it in Settings, Voice.",
            "Whisper model not found at {}. Set it in Settings, Voice.",
        ],
    ),
    code(
        "GL-LOC-004",
        "err.loc.engine",
        "next.retry",
        true,
        &[
            "Speech engine stopped while starting.",
            "Whisper failed: {}",
            "Windows speech failed: {}",
            "Windows speech stopped (status {}).",
            "no segments in the reply",
            "whisper-server exited early: {}",
            "whisper-server did not become ready in 60 s",
        ],
    ),
    code(
        "GL-LOC-005",
        "err.loc.win_speech",
        "next.win_speech",
        false,
        &[
            "Online speech recognition is off. Turn it on in Windows Settings, Privacy and security, Speech.",
        ],
    ),
    code(
        "GL-MIC-001",
        "err.mic.none",
        "next.mic",
        false,
        &["no microphone", "Microphone: no microphone"],
    ),
    code(
        "GL-MIC-002",
        "err.mic.failed",
        "next.mic",
        true,
        &[
            "Microphone: {}",
            "The microphone stopped.",
            "unsupported mic format {}",
        ],
    ),
    code(
        "GL-MIC-003",
        "err.mic.speaker",
        "next.sound",
        false,
        &[
            "no speaker",
            "unsupported speaker format {}",
            "No audio device.",
        ],
    ),
    code(
        "GL-UIA-001",
        "err.uia.none",
        "next.see_name",
        true,
        &[
            "No control named \"{name}\". Use a number or x and y.",
            "I cannot find \"{name}\".",
            "I cannot find {} \"{name}\".",
            "I cannot find a chat named \"{name}\". I typed no message.",
            "{name} is gone.",
            "{name} is not selected.",
            "I opened Settings but found no {name} switch. Nothing changed.",
        ],
    ),
    code(
        "GL-UIA-002",
        "err.uia.many",
        "next.which",
        false,
        &[
            "Several controls match \"{name}\". Use a number.",
            "Several controls match \"{name}\".",
            "Several fields match \"{name}\".",
            "Several chats match \"{name}\".",
            "There is more than one {} \"{name}\".",
            "I need to know which one you mean: {name}.",
        ],
    ),
    code(
        "GL-UIA-003",
        "err.uia.gone",
        "next.look",
        true,
        &[
            "The control is covered, off screen or gone. Nothing was clicked.",
            "Bad control id.",
            "No control number {}.",
            "The switch is gone.",
            "I found no message box. I typed no message.",
        ],
    ),
    code(
        "GL-UIA-004",
        "err.uia.no_effect",
        "next.look",
        false,
        &[
            "I clicked {name}, but could not confirm that it did anything.",
            "I clicked {name} and saw no change. I did not click again, because it may pay, send or delete.",
            "I clicked {name} two ways and nothing changed. I stopped.",
            "I typed into {name} two ways and nothing changed. I stopped.",
            "I pressed the {name} switch, but it did not change.",
        ],
    ),
    code(
        "GL-UIA-005",
        "err.uia.disabled",
        "next.look",
        true,
        &["{} \"{name}\" is disabled."],
    ),
    code(
        "GL-UIA-006",
        "err.uia.busy",
        "next.restart_app",
        true,
        &[
            "The front program does not answer.",
            "The window does not respond.",
        ],
    ),
    code(
        "GL-UIA-007",
        "err.uia.password",
        "next.self",
        false,
        &[
            "Cannot check for password fields: {}",
            "The password check took too long.",
        ],
    ),
    code(
        "GL-UIA-008",
        "err.uia.wait",
        "next.retry",
        true,
        &["Timed out waiting for {}."],
    ),
    code(
        "GL-INP-001",
        "err.inp.key",
        "next.rephrase",
        false,
        &["Unknown key: {}", "unknown key chord", "Invalid key chord."],
    ),
    code(
        "GL-INP-002",
        "err.inp.blocked",
        "next.front",
        true,
        &[
            "SendInput blocked",
            "no window to scroll",
            "A Windows panel has the focus. I typed nothing.",
        ],
    ),
    code(
        "GL-INP-003",
        "err.inp.clipboard",
        "next.retry",
        true,
        &["The clipboard is busy.", "GlobalLock failed"],
    ),
    code(
        "GL-INP-004",
        "err.inp.hook",
        "next.restart_glint",
        false,
        &[
            "Glint cannot see the Esc key. Esc twice does not stop a task. Use the Stop button.",
            "Windows refused to let me watch the keyboard and mouse.",
        ],
    ),
    code(
        "GL-INP-005",
        "err.inp.bad",
        "next.rephrase",
        false,
        &[
            "Missing {}.",
            "Position must be 0 to 1000.",
            "Give target, number, or x and y.",
            "Zoom needs x, y, w and h.",
            "Zoom area is outside the screen.",
            "Invalid text.",
            "Direction must be up, down, left or right.",
            "Unknown tool {}.",
            "Missing command.",
            "Missing explanation.",
            "{} is named twice.",
            "bad app name",
            "The app runs this command.",
        ],
    ),
    code(
        "GL-INP-006",
        "err.inp.typing",
        "next.retry",
        true,
        &["You are typing, so I did not try a second way."],
    ),
    code(
        "GL-INP-007",
        "err.inp.select",
        "next.select",
        false,
        &[
            "Select some text first.",
            "The clipboard has no text.",
            "Glint does not copy from a terminal or code editor.",
        ],
    ),
    code(
        "GL-WIN-001",
        "err.win.moved",
        "next.front",
        true,
        &[
            "The front window changed. Nothing was sent. Look again.",
            "The window did not come to the front. I stopped there.",
            "The chat app is not in front. I typed nothing.",
            "{} is not in front.",
            "Bring a browser to the front first.",
            "Bring the page or document to the front first.",
        ],
    ),
    code(
        "GL-WIN-002",
        "err.win.none",
        "next.front",
        false,
        &[
            "No front window.",
            "No open window.",
            "The window is gone.",
            "There is no window to save.",
            "I need two open windows to swap.",
        ],
    ),
    code(
        "GL-WIN-003",
        "err.win.app",
        "next.app_name",
        false,
        &[
            "No open window of {name}.",
            "{name} did not show a window.",
            "{name} is not a known browser.",
            "{name} is not playing sound.",
            "No app named {name}.",
        ],
    ),
    code(
        "GL-WIN-004",
        "err.win.apps",
        "next.which",
        false,
        &[
            "More than one program matches {}: {names}. Say which one.",
            "More than one app matches {}: {names}. Say the full name.",
            "Say one of these devices: {names}.",
        ],
    ),
    code(
        "GL-WIN-005",
        "err.win.monitor",
        "next.monitor",
        false,
        &[
            "No monitor.",
            "No such monitor.",
            "no such monitor",
            "There is no monitor {}.",
        ],
    ),
    code(
        "GL-WIN-006",
        "err.win.capture",
        "next.retry",
        true,
        &[
            "The screen capture failed.",
            "empty capture rect",
            "GetDIBits failed",
            "bad buffer",
            "jpeg encode failed",
            "Cannot make the picture: {}",
        ],
    ),
    code(
        "GL-WIN-007",
        "err.win.protected",
        "next.self",
        false,
        &[
            "Glint does not {}close {}: Windows or Glint needs that program.",
            "Glint does not end itself.",
            "Glint does not sign out or shut down the computer.",
            "Glint does not open uninstallers.",
        ],
    ),
    code(
        "GL-WIN-008",
        "err.win.refused",
        "next.win_settings",
        true,
        &[
            "Windows refused the request.",
            "Windows does not allow access to the radios.",
            "Windows did not change the radio state.",
            "Windows did not start sleep.",
            "Windows did not change the power mode.",
            "Windows gave no display mode.",
            "I have no earlier wallpaper to restore.",
            "No display change is waiting.",
        ],
    ),
    code(
        "GL-WIN-009",
        "err.win.feature",
        "next.none",
        false,
        &[
            "This screen does not let Windows set its brightness.",
            "This PC has no such radio.",
            "This Windows version has no power mode setting.",
            "This PC has no network connection.",
            "The screen does not support that mode.",
            "Windows cannot use that display mode here.",
            "This PC does not have that power setting.",
            "This PC reports no battery.",
        ],
    ),
    code(
        "GL-WIN-010",
        "err.win.media",
        "next.play",
        true,
        &[
            "No app is playing media.",
            "The media app did not accept the request.",
            "The media app does not support seek.",
            "Spotify is not installed.",
        ],
    ),
    code(
        "GL-WIN-011",
        "err.win.command",
        "next.retry",
        true,
        &[
            "Only one line can run.",
            "PowerShell did not start.",
            "PowerShell did not take the command.",
            "The command failed.",
            "The command took too long and was stopped.",
            "{} failed.",
            "No output.",
        ],
    ),
    code(
        "GL-WIN-012",
        "err.win.here",
        "next.app",
        false,
        &[
            "Window commands are not available here.",
            "System commands are not available here.",
            "This desktop cannot run system commands.",
            "this PC cannot read web pages here.",
            "Reading the screen is not available here.",
            "Screenshots are not available here.",
            "Sideways scroll is not supported in the CLI.",
            "Screen recording needs the Glint app.",
            "Glint has no action log here.",
        ],
    ),
    code(
        "GL-WIN-013",
        "err.win.start",
        "next.app_name",
        true,
        &[
            "Windows did not open {}.",
            "app scan failed",
            "Saved {}, but Notepad did not open: {}",
            "Saved {}, but it did not open: {}",
            "Cannot open {}: {}",
        ],
    ),
    code(
        "GL-WIN-014",
        "err.win.layout",
        "next.layout_save",
        false,
        &["No layout named {name}."],
    ),
    code(
        "GL-WIN-015",
        "err.win.layout_file",
        "next.layout_save",
        false,
        &[
            "The layouts file is broken.",
            "Cannot read the layouts file: {}",
            "Cannot save the layout: {}",
            "Layout {}: could not place {}.",
        ],
    ),
    code(
        "GL-WIN-016",
        "err.win.tab",
        "next.look",
        false,
        &[
            "Cannot find the active tab. Right-click the tab to pin it.",
            "The tab menu has no such item.",
        ],
    ),
    code("GL-WIN-017", "err.win.old", "next.win_new", false, &[]),
    code(
        "GL-WIN-018",
        "err.win.closest",
        "next.which",
        false,
        &["No app named {name}. Closest: {names}."],
    ),
    code(
        "GL-FIL-001",
        "err.fil.none",
        "next.full_path",
        false,
        &[
            "No file \"{name}\" in your folders.",
            "No file \"{name}\" of type {} in your folders.",
            "No folder \"{name}\" in your folders.",
        ],
    ),
    code(
        "GL-FIL-002",
        "err.fil.many",
        "next.full_path",
        false,
        &[
            "More than one file fits \"{}\". Say the full path.\n{name}",
            "More than one file fits:\n{name}",
            "More than one folder fits:\n{name}",
        ],
    ),
    code(
        "GL-FIL-003",
        "err.fil.read",
        "next.disk",
        true,
        &[
            "Cannot read {}: {}",
            "Cannot open the picture: {}",
            "Cannot read the text of {}.",
        ],
    ),
    code(
        "GL-FIL-004",
        "err.fil.write",
        "next.disk",
        true,
        &[
            "Cannot save in {}: {}",
            "Cannot make {}: {}",
            "Cannot create {}: {}",
            "Cannot create the video file: {}",
            "Cannot write the note: {}",
            "Cannot build the file: {}",
            "Cannot zip this folder.",
            "Cannot write the undo log: {}",
            "Cannot save next to this file.",
        ],
    ),
    code(
        "GL-FIL-005",
        "err.fil.large",
        "next.small_file",
        false,
        &[
            "{} is over 5 MB.",
            "The files differ in too many lines to list.",
            "The file is too large for a quiz.",
            "The file is too large.",
            "The file is longer than {} characters. Glint translates whole files only.",
        ],
    ),
    code(
        "GL-FIL-006",
        "err.fil.empty",
        "next.do_first",
        false,
        &[
            "There is no text to save.",
            "There is no answer to copy yet.",
            "There is no written text to save yet.",
            "The Downloads folder has no file.",
            "Downloads has no .{} file.",
        ],
    ),
    code(
        "GL-FIL-007",
        "err.fil.undo_none",
        "next.none",
        false,
        &["There are no file changes to undo."],
    ),
    code(
        "GL-FIL-008",
        "err.fil.undo",
        "next.self",
        false,
        &[
            "The undo log is damaged: {}",
            "Cannot read the undo log: {}",
        ],
    ),
    code(
        "GL-FIL-009",
        "err.fil.name",
        "next.other_name",
        false,
        &[
            "\"{}\" is not a folder name.",
            "\"{}\" is not a file name.",
            "Too many files with this name.",
            "Too many zip files with this name.",
        ],
    ),
    code(
        "GL-FIL-010",
        "err.fil.text",
        "next.retry",
        false,
        &[
            "Glint found no text there.",
            "Windows OCR failed: {}",
            "{} has no text. A scanned page is a picture, not text.",
        ],
    ),
    code(
        "GL-FIL-011",
        "err.fil.latin",
        "next.word",
        false,
        &["The PDF holds Latin letters only. Save this text as a Word file."],
    ),
    code(
        "GL-FIL-012",
        "err.fil.source",
        "next.rephrase",
        false,
        &["No source was found for this topic, so no report was made."],
    ),
    code(
        "GL-FIL-013",
        "err.fil.picture",
        "next.full_path",
        false,
        &["I found no picture with that name."],
    ),
    code(
        "GL-FIL-014",
        "err.fil.type",
        "next.file_type",
        false,
        &["Glint reads .{} files in your user folders only."],
    ),
    code(
        "GL-SAF-001",
        "err.saf.declined",
        "next.allow",
        false,
        &["You did not approve this step."],
    ),
    code(
        "GL-SAF-007",
        "err.saf.told",
        "next.retry",
        true,
        &["Not run: the user gave a new instruction."],
    ),
    code(
        "GL-SAF-002",
        "err.saf.address",
        "next.https",
        false,
        &[
            "Only http and https addresses can be opened.",
            "Use an http or https address.",
            "Glint does not open a path or address as an app.",
        ],
    ),
    code(
        "GL-SAF-003",
        "err.saf.live",
        "next.answer",
        false,
        &[
            "Glint does not click or type while a question is open. Wait for the user.",
            "Glint does not click or type in its own windows.",
        ],
    ),
    code(
        "GL-SAF-004",
        "err.saf.command",
        "next.self",
        false,
        &[
            "Glint does not run this: only simple read commands and a few safe settings can run.",
            "The goal does not ask for that button.",
        ],
    ),
    code(
        "GL-SAF-005",
        "err.saf.stopped",
        "next.stopped",
        false,
        &["Stopped."],
    ),
    code(
        "GL-SAF-006",
        "err.saf.consent",
        "next.consent",
        false,
        &["Glint needs your agreement before it sends data to {name}."],
    ),
    code(
        "GL-WFL-001",
        "err.wfl.none",
        "next.wf_list",
        false,
        &["No workflow named {name}."],
    ),
    code(
        "GL-WFL-002",
        "err.wfl.empty",
        "next.do_first",
        false,
        &[
            "Nothing to save yet. Finish a task first.",
            "I saw no steps. Nothing was saved.",
        ],
    ),
    code(
        "GL-WFL-003",
        "err.wfl.step",
        "next.look",
        false,
        &["Step {n} failed: {e}", "Step {n} of {}: {e} I stopped."],
    ),
    code(
        "GL-WFL-004",
        "err.wfl.command",
        "next.wf_edit",
        false,
        &[
            "Step {} is not a known command: {}",
            "Routine \"{}\": \"{}\" is not a command.",
        ],
    ),
    code(
        "GL-WFL-005",
        "err.wfl.next",
        "next.wf_run",
        false,
        &[
            "There is no next item in the list.",
            "There is no next one.",
            "These steps pick no list item, so there is no next one.",
            "Run saved steps first, then ask for the next item.",
            "I have no earlier click in this window to repeat.",
        ],
    ),
    code(
        "GL-WFL-006",
        "err.wfl.busy",
        "next.stop_first",
        true,
        &["Stop the running task first."],
    ),
    code(
        "GL-WFL-007",
        "err.wfl.tabs",
        "next.tabs",
        false,
        &["No \"{name}\" tabs. Say \"save {} tabs a.com b.com\"."],
    ),
    code(
        "GL-WFL-008",
        "err.wfl.routine",
        "next.other_name",
        false,
        &["No routine \"{name}\"."],
    ),
    code(
        "GL-WFL-009",
        "err.wfl.save",
        "next.other_name",
        true,
        &["bad workflow name"],
    ),
    code(
        "GL-UPD-001",
        "err.upd.check",
        "next.upd_page",
        true,
        &["GitHub answered {}.", "Release has no {}."],
    ),
    code(
        "GL-UPD-002",
        "err.upd.download",
        "next.upd_page",
        true,
        &[
            "Cannot create the download folder: {}",
            "Cannot write the installer: {}",
            "Download failed: {}",
            "Cannot save the installer: {}",
        ],
    ),
    code(
        "GL-UPD-003",
        "err.upd.checksum",
        "next.upd_page",
        false,
        &[
            "The download does not match SHA256SUMS. It was deleted.",
            "SHA256SUMS has no valid entry for {}.",
            "Refused download host for {}.",
            "The installer must be an .exe file.",
        ],
    ),
    code(
        "GL-UPD-004",
        "err.upd.start",
        "next.upd_page",
        true,
        &["Cannot start the installer: {}"],
    ),
    code(
        "GL-INT-001",
        "err.int.unknown",
        "next.report",
        true,
        &["Use ProviderRegistry::build for this provider."],
    ),
    code("GL-INT-002", "err.int.crash", "next.report", true, &[]),
];

/// Texts that reach the edge already translated.
const TRANSLATED: &[(&str, &str)] = &[
    ("error.declined", "GL-SAF-001"),
    ("error.left_app", "GL-WIN-001"),
    ("error.step_limit", "GL-AI-006"),
    ("error.repeat", "GL-AI-007"),
    ("error.need_cloud", "GL-AI-008"),
    ("error.generic", "GL-AI-005"),
    ("error.no_key", "GL-KEY-001"),
    ("error.network", "GL-NET-001"),
    ("pill.stopped", "GL-SAF-005"),
];

/// Texts around another error. The inner error decides.
const AROUND: &[&str] = &[
    "The AI model did not write the text: {e} Nothing was saved.",
    "The AI model did not answer: {e} Nothing was saved.",
    "{e} Fallback: {}",
];

/// One error for the user. The cause goes to the log only.
pub struct GlintError {
    pub code: &'static Code,
    args: Vec<(&'static str, Arg)>,
    pub cause: String,
}

enum Arg {
    Text(String),
    /// The error inside this one, shown in the language of the user.
    Error(Box<GlintError>),
}

impl GlintError {
    /// The error `id`. An unknown id gives `UNKNOWN`.
    pub fn new(id: &str, cause: impl Into<String>) -> Self {
        let find = |id: &str| CODES.iter().find(|c| c.id == id);
        Self {
            code: find(id)
                .or_else(|| find(UNKNOWN))
                .expect("the table holds UNKNOWN"),
            args: Vec::new(),
            cause: cause.into(),
        }
    }

    pub fn id(&self) -> &'static str {
        self.code.id
    }

    pub fn message(&self, lang: &str) -> String {
        let vars: Vec<(&str, String)> = self
            .args
            .iter()
            .map(|(k, a)| match a {
                Arg::Text(v) => (*k, v.clone()),
                Arg::Error(e) => (*k, e.message(lang)),
            })
            .collect();
        let vars: Vec<_> = vars.iter().map(|(k, v)| (*k, v.as_str())).collect();
        tf(lang, self.code.message, &vars)
    }

    pub fn next(&self, lang: &str) -> &'static str {
        t(lang, self.code.next)
    }

    /// The message and the next step.
    pub fn text(&self, lang: &str) -> String {
        format!("{} {}", self.message(lang), self.next(lang))
    }

    /// The solution is in Settings.
    pub fn in_settings(&self) -> bool {
        ["GL-CFG", "GL-KEY", "GL-LOC", "GL-MIC", "GL-SAF-006"]
            .iter()
            .any(|g| self.id().starts_with(g))
    }

    /// The error that `text` stands for. None when no code has this text.
    pub fn known(text: &str) -> Option<Self> {
        let text = text.trim();
        for (key, id) in TRANSLATED {
            if LANGS.iter().any(|lang| t(lang, key) == text) {
                return Some(Self::new(id, text));
            }
        }
        for around in AROUND {
            if let Some(args) = captures(around, text) {
                let inner = args.iter().find(|(k, _)| *k == "e").map(|(_, v)| *v)?;
                let mut e = Self::from(inner);
                e.cause = text.into();
                return Some(e);
            }
        }
        // the text with the most fixed letters fits best
        let (_, code, args) = CODES
            .iter()
            .flat_map(|c| c.texts.iter().map(move |t| (c, t)))
            .filter_map(|(c, t)| Some((fixed(t), c, captures(t, text)?)))
            .max_by_key(|(n, ..)| *n)?;
        if let Some((_, s)) = args.iter().find(|(k, _)| *k == "status") {
            return Some(Self::new(for_status(s.parse().unwrap_or(0)), text));
        }
        let args = args
            .into_iter()
            .filter(|(k, _)| !k.is_empty())
            .map(|(k, v)| match k {
                "e" => (k, Arg::Error(Box::new(v.into()))),
                _ => (k, Arg::Text(v.into())),
            })
            .collect();
        Some(Self {
            code,
            args,
            cause: text.into(),
        })
    }
}

impl From<&str> for GlintError {
    fn from(text: &str) -> Self {
        Self::known(text).unwrap_or_else(|| Self::new(UNKNOWN, text))
    }
}

impl From<String> for GlintError {
    fn from(text: String) -> Self {
        text.as_str().into()
    }
}

impl From<glint_ai::Error> for GlintError {
    fn from(e: glint_ai::Error) -> Self {
        use glint_ai::Error::*;
        let text = e.to_string();
        if let Some(known) = Self::known(&text) {
            return known;
        }
        let id = match e {
            MissingKey(_) => "GL-KEY-001",
            Config(_) => "GL-CFG-012",
            Status(s, _) => for_status(s),
            Http(_) => "GL-NET-001",
            Stream(_) => "GL-AI-005",
            Process(_) => UNKNOWN,
            Keyring(_) => "GL-KEY-005",
            Auth(_) => "GL-KEY-007",
        };
        Self::new(id, text)
    }
}

fn for_status(status: u16) -> &'static str {
    match status {
        401 | 403 => "GL-KEY-002",
        402 => "GL-AI-001",
        404 => "GL-AI-003",
        408 => "GL-NET-002",
        429 => "GL-AI-002",
        500.. => "GL-NET-004",
        _ => "GL-AI-004",
    }
}

/// The fixed parts of a text and the names between them.
fn parts(text: &'static str) -> (Vec<&'static str>, Vec<&'static str>) {
    let (mut fixed, mut names, mut rest) = (Vec::new(), Vec::new(), text);
    while let Some((before, name, after)) = rest
        .split_once('{')
        .and_then(|(b, r)| r.split_once('}').map(|(n, a)| (b, n, a)))
    {
        fixed.push(before);
        names.push(name);
        rest = after;
    }
    fixed.push(rest);
    (fixed, names)
}

fn fixed(text: &'static str) -> usize {
    parts(text).0.iter().map(|p| p.len()).sum()
}

/// What stands at each `{..}` of `pattern` in `text`. None when the fixed parts differ.
fn captures<'a>(pattern: &'static str, text: &'a str) -> Option<Vec<(&'static str, &'a str)>> {
    let (fixed, names) = parts(pattern);
    let (first, last) = (fixed[0], fixed[fixed.len() - 1]);
    if names.is_empty() {
        return (text == pattern).then(Vec::new);
    }
    let mut rest = text.strip_prefix(first)?.strip_suffix(last)?;
    let mut out = Vec::new();
    for (name, end) in names.iter().zip(&fixed[1..names.len()]) {
        let (value, after) = rest.split_once(end)?;
        out.push((*name, value));
        rest = after;
    }
    out.push((names[names.len() - 1], rest));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn id(text: &str) -> &'static str {
        GlintError::from(text).id()
    }

    #[test]
    fn ids_are_unique_and_well_formed() {
        let mut seen = HashSet::new();
        for c in CODES {
            assert!(seen.insert(c.id), "{} is there twice", c.id);
            let [gl, group, n] = c.id.split('-').collect::<Vec<_>>()[..] else {
                panic!("{}", c.id);
            };
            assert!(gl == "GL" && n.len() == 3 && n.parse::<u16>().is_ok());
            assert!(group.chars().all(|c| c.is_ascii_uppercase()));
        }
        for used in TRANSLATED
            .iter()
            .map(|t| t.1)
            .chain([UNKNOWN, CRASH, STOPPED, HOTKEY_TAKEN])
        {
            assert!(seen.contains(used), "{used}");
        }
        for status in 0..600 {
            assert!(seen.contains(for_status(status)));
        }
    }

    #[test]
    fn every_code_has_text_in_each_language() {
        for c in CODES {
            let names = |text: &str| {
                let text: &'static str = Box::leak(text.to_string().into_boxed_str());
                parts(text).1.into_iter().collect::<HashSet<_>>()
            };
            for key in [c.message, c.next] {
                for lang in LANGS {
                    let text = t(lang, key);
                    assert!(text != key && !text.contains('—'), "{lang} {key}");
                    assert!(*lang == "en" || text != t("en", key), "{lang} {key}");
                    assert_eq!(names(text), names(t("en", key)), "{lang} {key}");
                }
            }
            for text in c.texts {
                let got = names(text);
                assert!(names(t("en", c.message)).is_subset(&got), "{} {text}", c.id);
            }
        }
    }

    #[test]
    fn the_document_lists_every_code() {
        let doc = include_str!("../../../docs/errors.md");
        for c in CODES {
            let row = doc
                .lines()
                .find(|l| l.starts_with(&format!("| {} |", c.id)))
                .unwrap_or_else(|| panic!("{} is not in docs/errors.md", c.id));
            assert!(row.contains(t("en", c.message)), "{row}");
            assert!(row.contains(t("en", c.next)), "{row}");
        }
        let rows = doc.lines().filter(|l| l.starts_with("| GL-")).count();
        assert_eq!(rows, CODES.len());
    }

    /// A changed text in another crate would lose its code without a sign.
    #[test]
    fn the_source_still_has_every_text() {
        fn read(dir: &std::path::Path, out: &mut String) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    read(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs")
                    && !p.ends_with("errors.rs")
                    && !p.ends_with("i18n.rs")
                    && !p.ends_with("strings.rs")
                {
                    out.push_str(&std::fs::read_to_string(p).unwrap());
                }
            }
        }
        let mut source = String::new();
        read(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".."),
            &mut source,
        );
        let source = source.replace("\\\"", "\"").replace("\\n", "\n");
        let lost: Vec<_> = CODES
            .iter()
            .flat_map(|c| c.texts)
            .chain(AROUND)
            // OpenAI writes the end of the first, and the second is made from two texts
            .filter(|text| {
                ![
                    "ChatGPT error: {}usage limit{}",
                    "Microphone: no microphone",
                ]
                .contains(text)
            })
            .filter(|text| !parts(text).0.iter().all(|p| source.contains(p.trim())))
            .collect();
        assert!(lost.is_empty(), "no source has {lost:#?}");
    }

    #[test]
    fn texts_become_codes() {
        for (text, want) in [
            ("Check your OpenAI API key.", "GL-KEY-002"),
            (
                "OpenAI returned 404. The model may be unavailable.",
                "GL-AI-003",
            ),
            (
                "OpenAI returned 503. The model may be unavailable.",
                "GL-NET-004",
            ),
            (
                "OpenAI returned 418. The model may be unavailable.",
                "GL-AI-004",
            ),
            ("Request failed: error sending request", "GL-NET-001"),
            ("Microphone: no microphone", "GL-MIC-001"),
            ("Microphone: device lost", "GL-MIC-002"),
            (crate::agent::MOVED, "GL-WIN-001"),
            (crate::desktop::NOT_CLICKED, "GL-UIA-003"),
            (t("ko", "error.declined"), "GL-SAF-001"),
            (t("zh-Hant", "error.step_limit"), "GL-AI-006"),
            ("tar.exe failed.", "GL-WIN-011"),
            ("", UNKNOWN),
            ("no such text", UNKNOWN),
        ] {
            assert_eq!(id(text), want, "{text}");
        }
        let e = GlintError::from(
            "The AI model did not write the text: Check your X API key. Nothing was saved.",
        );
        assert_eq!(e.id(), "GL-KEY-002");
        let e = GlintError::from(glint_ai::Error::Status(401, "new words".into()));
        assert_eq!(e.id(), "GL-KEY-002");
    }

    #[test]
    fn the_message_has_names_but_not_the_cause() {
        let e = GlintError::from("Step 3 failed: No file \"a.txt\" in your folders.");
        assert_eq!(e.id(), "GL-WFL-003");
        assert_eq!(
            e.message("en"),
            "Step 3 failed. Glint cannot find \"a.txt\" in your folders."
        );
        let e = GlintError::from("Windows did not open https://a.com/?token=abc.");
        assert_eq!(
            e.text("en"),
            "Windows did not open it. Make sure that the program is installed and open, then use its exact name."
        );
        assert!(e.cause.contains("token"));
        let e = GlintError::from("secret detail");
        assert!(!e.text("en").contains("secret") && e.cause == "secret detail");
    }
}
