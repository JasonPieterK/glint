//! Approval classifier, stop control and the hooks the UI implements.
use crate::commands::Command;
use crate::config::AskBefore;
use crate::desktop::WindowInfo;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    Pay,
    Delete,
    /// Runs a command in a terminal.
    Run,
    Send,
    Record,
    Move,
    /// Closes a tab or window. It can lose the user's work.
    Close,
    Other,
}

impl Risk {
    /// i18n key of the approval question prefix.
    pub fn key(self) -> &'static str {
        match self {
            Risk::Pay => "approve.pay",
            Risk::Delete => "approve.delete",
            Risk::Run => "approve.run",
            Risk::Send => "approve.send",
            Risk::Record => "approve.record",
            Risk::Move => "approve.move",
            Risk::Close | Risk::Other => "approve.other",
        }
    }
}

// Words on buttons. A word must stand alone, so "Bookmarks" is not "book".
const PAY: &[&str] = &[
    "pay",
    "payment",
    "buy",
    "purchase",
    "checkout",
    "check out",
    "subscribe",
    "donate",
    "transfer",
    "withdraw",
    "book now",
    "book it",
    "reserve",
    "order now",
    "place order",
    "place your order",
    "complete order",
    "complete purchase",
    "submit order",
    "submit payment",
    "confirm order",
    "confirm payment",
    "pagar",
    "comprar",
    "payer",
    "acheter",
    "bezahlen",
    "kaufen",
];
const DELETE: &[&str] = &[
    "delete",
    "remove",
    "erase",
    "trash",
    "discard",
    "uninstall",
    "wipe",
    "destroy",
    "don't save",
    "don’t save",
    "clear all",
    "clear history",
    "clear data",
    "empty trash",
    "empty recycle bin",
    "close account",
    "deactivate account",
    "reset all",
    "reset everything",
    "reset this pc",
    "eliminar",
    "borrar",
    "supprimer",
    "löschen",
];
const SEND: &[&str] = &[
    "send", "post", "publish", "share", "submit", "tweet", "invite", "enviar", "publicar",
    "envoyer", "senden",
];
const RECORD: &[&str] = &["record", "start recording"];
const MOVE: &[&str] = &["move", "rename", "replace"];
// Scripts without spaces match anywhere in the name.
const PAY_CJK: &[&str] = &[
    "支付", "付款", "购买", "購買", "下单", "下單", "結帳", "结账", "支払", "결제", "구매", "주문",
];
const DELETE_CJK: &[&str] = &[
    "删除", "刪除", "移除", "清空", "卸载", "削除", "삭제", "제거",
];
const SEND_CJK: &[&str] = &[
    "发送",
    "發送",
    "傳送",
    "发布",
    "分享",
    "提交",
    "送信",
    "보내기",
    "전송",
    "공유",
];
const MOVE_CJK: &[&str] = &["移动", "移動", "重命名", "이동", "이름 변경"];
// These look costly but only open a page or sort a list.
const HARMLESS: &[&str] = &[
    "orders",
    "order by",
    "order history",
    "posts",
    "bookings",
    "payment",
    "shared",
    "move up",
    "move down",
];

fn has_phrase(hay: &str, p: &str) -> bool {
    let mut from = 0;
    while let Some(i) = hay[from..].find(p) {
        let s = from + i;
        let e = s + p.len();
        let before = hay[..s]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let after = hay[e..].chars().next().is_none_or(|c| !c.is_alphanumeric());
        if before && after {
            return true;
        }
        from = s + hay[s..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

fn hits(name: &str, words: &[&str], cjk: &[&str]) -> bool {
    words.iter().any(|w| has_phrase(name, w)) || cjk.iter().any(|w| name.contains(w))
}

/// Risk of a control by its own name. The most costly reading wins.
pub fn classify_name(name: &str) -> Risk {
    let n = name.trim().to_lowercase();
    if n.is_empty() || HARMLESS.iter().any(|h| n.starts_with(h)) {
        return Risk::Other;
    }
    if hits(&n, PAY, PAY_CJK) {
        Risk::Pay
    } else if hits(&n, DELETE, DELETE_CJK) {
        Risk::Delete
    } else if hits(&n, SEND, SEND_CJK) {
        Risk::Send
    } else if hits(&n, RECORD, &[]) {
        Risk::Record
    } else if hits(&n, MOVE, MOVE_CJK) {
        Risk::Move
    } else if ["close", "quit", "exit"].iter().any(|w| has_phrase(&n, w)) {
        Risk::Close
    } else {
        Risk::Other
    }
}

pub(crate) fn is_terminal(app: &str) -> bool {
    let a = app.to_lowercase();
    [
        "terminal",
        "powershell",
        "pwsh",
        "cmd.exe",
        "wezterm",
        "alacritty",
        "putty",
        "bash",
        "wsl",
        "code.exe",
        "cursor",
        "idea64",
        "pycharm",
    ]
    .iter()
    .any(|t| a.contains(t))
}

fn is_messenger(app: &str) -> bool {
    let a = app.to_lowercase();
    [
        "whatsapp", "telegram", "signal", "slack", "discord", "teams", "wechat", "kakao",
        "line.exe", "zoom", "skype", "outlook",
    ]
    .iter()
    .any(|t| a.contains(t))
}

/// What Enter does in the app in front.
fn submit_risk(app: &str) -> Risk {
    if is_terminal(app) {
        Risk::Run
    } else if is_messenger(app) {
        Risk::Send
    } else {
        Risk::Other
    }
}

pub fn classify_key(chord: &str, app: &str) -> Risk {
    let c = chord.to_lowercase();
    if c == "enter" || c == "space" {
        return submit_risk(app);
    }
    if c == "shift+enter" {
        return Risk::Other;
    }
    if c.ends_with("+enter") {
        return Risk::Send;
    }
    if c.ends_with("delete") && c != "backspace" {
        let explorer = app.to_lowercase().contains("explorer");
        if c == "delete" && !explorer {
            return Risk::Other;
        }
        return Risk::Delete;
    }
    let parts: Vec<&str> = c.split('+').collect();
    let has = |k: &str| parts.contains(&k);
    if ((has("ctrl") || has("primary")) && (has("w") || has("f4"))) || (has("alt") && has("f4")) {
        return Risk::Close;
    }
    // A paste into a terminal can carry a line break.
    if (c == "ctrl+v" || c == "primary+v") && is_terminal(app) {
        return Risk::Run;
    }
    Risk::Other
}

/// Risk of one command. `name` is the name of the control it aims at, when known.
pub fn classify(cmd: &Command, name: Option<&str>, app: &str) -> Risk {
    match cmd {
        Command::Record(true) => Risk::Record,
        Command::System(s) if s.needs_yes() => Risk::Delete,
        Command::Window(w) => w.risk(),
        Command::Click(_) | Command::DoubleClick(_) | Command::RightClick(_) => {
            name.map_or(Risk::Other, classify_name)
        }
        Command::Press(k) => classify_key(k, app),
        Command::Type(t) if t.contains(['\n', '\r']) => submit_risk(app),
        _ => Risk::Other,
    }
}

/// The Win+R box of the shell.
fn is_run_dialog(w: &WindowInfo) -> bool {
    w.app.eq_ignore_ascii_case("explorer.exe")
        && ["run", "jalankan", "실행", "运行", "執行"].contains(&w.title.to_lowercase().as_str())
}

/// Script and program endings the shell runs.
const PROGRAM_ENDS: &[&str] = &[
    ".exe",
    ".msc",
    ".bat",
    ".cmd",
    ".ps1",
    ".vbs",
    ".vbe",
    ".js",
    ".wsf",
    ".msi",
    ".scr",
    ".hta",
    ".lnk",
    ".com",
    ".cpl",
    ".pif",
    ".reg",
    ".jar",
    ".appref-ms",
];

/// True when `name` is a program or script file.
pub fn is_program_file(name: &str) -> bool {
    let n = name.trim_end_matches(['.', ' ', '"']).to_lowercase();
    PROGRAM_ENDS.iter().any(|e| n.ends_with(e))
}

/// True when text reads like a command line, not a search word.
fn command_like(text: &str) -> bool {
    const PROGRAMS: &[&str] = &[
        "cmd",
        "powershell",
        "pwsh",
        "wt",
        "wsl",
        "bash",
        "reg",
        "regedit",
        "msiexec",
        "mshta",
        "rundll32",
        "regsvr32",
        "shutdown",
        "logoff",
        "del",
        "erase",
        "rmdir",
        "format",
        "diskpart",
        "taskkill",
        "net",
        "sc",
        "schtasks",
        "curl",
        "wget",
        "certutil",
        "bitsadmin",
        "wscript",
        "cscript",
        "conhost",
        "vssadmin",
        "bcdedit",
        "cipher",
    ];
    let t = text.trim().to_lowercase();
    let first = t.split_whitespace().next().unwrap_or_default();
    let first = first.trim_matches('"');
    // ".com" alone is a web address
    let file = |w: &str| w.len() > 4 && !w.ends_with(".com") && is_program_file(w);
    PROGRAMS.contains(&first.strip_suffix(".exe").unwrap_or(first))
        || t.starts_with("\\\\")
        || t.split_whitespace().any(file)
        || t.contains(" /")
        || t.contains(['|', '>'])
}

/// Start search and an Explorer window (address bar) run what is typed.
fn is_launcher(app: &str) -> bool {
    [
        "explorer.exe",
        "searchhost.exe",
        "searchapp.exe",
        "searchui.exe",
        "startmenuexperiencehost.exe",
    ]
    .iter()
    .any(|a| app.eq_ignore_ascii_case(a))
}

/// `classify` against the front window. Text in a terminal or the Run box can become a command.
pub fn classify_in(cmd: &Command, name: Option<&str>, w: &WindowInfo) -> Risk {
    let runs = matches!(cmd, Command::Type(t)
        if is_terminal(&w.app) || is_run_dialog(w) || is_launcher(&w.app) && command_like(t));
    if runs {
        Risk::Run
    } else {
        classify(cmd, name, &w.app)
    }
}

/// True when the user must say yes before an input command runs.
pub fn needs_approval(level: AskBefore, risk: Risk) -> bool {
    match level {
        AskBefore::Nothing => false,
        AskBefore::Costly => matches!(risk, Risk::Pay | Risk::Delete | Risk::Run),
        AskBefore::Sensitive => risk != Risk::Other,
        AskBefore::Everything => true,
    }
}

/// Delete, discard and close ask even when nothing else does, unless the user turned that off.
pub fn confirm_destructive(risk: Risk, skip: bool) -> bool {
    !skip && matches!(risk, Risk::Delete | Risk::Close)
}

/// A secret name is 1 to 40 letters, digits, `_` or `-`.
pub fn valid_secret_name(n: &str) -> bool {
    (1..=40).contains(&n.len())
        && n.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Replace every `{{secret:NAME}}` with `f(NAME)`. A broken or unknown placeholder is an error,
/// so a placeholder is never typed as plain text.
pub fn replace_secrets(
    text: &str,
    mut f: impl FnMut(&str) -> Result<String, String>,
) -> Result<String, String> {
    const OPEN: &str = "{{secret:";
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find(OPEN) {
        out.push_str(&rest[..i]);
        let after = &rest[i + OPEN.len()..];
        let end = after.find("}}").ok_or("Broken secret placeholder.")?;
        let name = &after[..end];
        if !valid_secret_name(name) {
            return Err("Bad secret name.".into());
        }
        out.push_str(&f(name)?);
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Names used in `{{secret:NAME}}` placeholders. Empty for a broken placeholder.
pub fn secret_names(text: &str) -> Vec<String> {
    let mut v = Vec::new();
    let _ = replace_secrets(text, |n| {
        v.push(n.to_string());
        Ok(String::new())
    });
    v
}

/// Shared stop request. Clone it to the hotkey, the Stop button and the speech thread.
#[derive(Clone, Debug, Default)]
pub struct StopFlag(Arc<AtomicBool>);

impl StopFlag {
    pub fn request(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
    pub fn clear(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// True when a spoken or typed line only says "stop".
pub fn is_stop_phrase(text: &str) -> bool {
    let t: String = text
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    matches!(
        t.as_str(),
        "stop"
            | "stop it"
            | "stop that"
            | "stop please"
            | "please stop"
            | "stop glint"
            | "glint stop"
            | "cancel"
            | "halt"
            | "abort"
            | "멈춰"
            | "정지"
            | "중지"
            | "그만"
            | "停"
            | "停止"
            | "停下"
            | "别动"
            | "別動"
            | "取消"
    )
}

/// What the agent needs from the UI. The app wires these to the pill.
#[async_trait::async_trait]
pub trait UiHooks: Send + Sync {
    fn stop(&self) -> &StopFlag;
    /// Short progress text for the pill Thinking state.
    fn status(&self, text: &str);
    /// Show the Approval state and wait for the user. False means no.
    async fn approve(&self, question: &str, risk: Risk) -> bool;
    /// True while a yes or no question waits for the user.
    fn approval_open(&self) -> bool {
        false
    }
    /// Ask the user a question. None when stopped or no answer.
    async fn ask(&self, question: &str) -> Option<String>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Target;

    #[test]
    fn typing_into_a_command_window_asks() {
        let w = |app: &str, title: &str| WindowInfo {
            app: app.into(),
            title: title.into(),
            ..Default::default()
        };
        let text = Command::Type("dir".into());
        for front in [w("WindowsTerminal.exe", ""), w("explorer.exe", "Run")] {
            let risk = classify_in(&text, None, &front);
            assert!(needs_approval(AskBefore::default(), risk), "{front:?}");
        }
        for front in [w("notepad.exe", "Run"), w("explorer.exe", "Downloads")] {
            assert_eq!(classify_in(&text, None, &front), Risk::Other);
        }
    }

    #[test]
    fn a_command_in_start_search_or_explorer_asks() {
        for app in ["SearchHost.exe", "explorer.exe"] {
            let w = WindowInfo {
                app: app.into(),
                ..Default::default()
            };
            let risk = |t: &str| classify_in(&Command::Type(t.into()), None, &w);
            for t in [
                "cmd",
                "powershell -nop",
                "shutdown /s",
                "C:\\a\\b.bat",
                "\\\\host\\x",
            ] {
                assert_eq!(risk(t), Risk::Run, "{app} {t}");
            }
            for t in ["notepad", "holiday photos", "example.com"] {
                assert_eq!(risk(t), Risk::Other, "{app} {t}");
            }
        }
    }

    #[test]
    fn names() {
        assert_eq!(classify_name("Buy now"), Risk::Pay);
        assert_eq!(classify_name("Place your order"), Risk::Pay);
        assert_eq!(classify_name("Delete file"), Risk::Delete);
        assert_eq!(classify_name("Send"), Risk::Send);
        assert_eq!(classify_name("Rename"), Risk::Move);
        assert_eq!(classify_name("Bookmarks"), Risk::Other);
        assert_eq!(classify_name("Close Tab"), Risk::Close);
        assert_eq!(classify_name("Close"), Risk::Close);
        assert_eq!(classify_name("Order history"), Risk::Other);
        for n in ["Quit", "Exit", "Close window"] {
            assert_eq!(classify_name(n), Risk::Close, "{n}");
        }
        for n in ["Delete", "Discard", "Don't Save", "Don’t save"] {
            assert_eq!(classify_name(n), Risk::Delete, "{n}");
        }
        assert_eq!(classify_name("删除文件"), Risk::Delete);
        // Costly reading wins over a weaker one.
        assert_eq!(classify_name("Pay and send"), Risk::Pay);
    }

    #[test]
    fn keys_and_commands() {
        assert_eq!(classify_key("enter", "powershell.exe"), Risk::Run);
        assert_eq!(classify_key("enter", "slack.exe"), Risk::Send);
        assert_eq!(classify_key("enter", "notepad.exe"), Risk::Other);
        assert_eq!(classify_key("shift+enter", "slack.exe"), Risk::Other);
        assert_eq!(classify_key("ctrl+enter", "notepad.exe"), Risk::Send);
        for k in ["ctrl+w", "ctrl+f4", "alt+f4", "ctrl+shift+w"] {
            assert_eq!(classify_key(k, "notepad.exe"), Risk::Close, "{k}");
            assert!(needs_approval(AskBefore::default(), Risk::Close));
        }
        assert_eq!(classify_key("delete", "explorer.exe"), Risk::Delete);
        assert_eq!(classify_key("delete", "notepad.exe"), Risk::Other);
        let click = Command::Click(Target::Name("x".into()));
        assert_eq!(
            classify(&click, Some("Submit order"), "chrome.exe"),
            Risk::Pay
        );
        assert_eq!(classify(&Command::Record(true), None, ""), Risk::Record);
        assert_eq!(
            classify(&Command::Type("a\n".into()), None, "cmd.exe"),
            Risk::Run
        );
    }

    #[test]
    fn levels() {
        assert!(!needs_approval(AskBefore::Nothing, Risk::Pay));
        assert!(needs_approval(AskBefore::Costly, Risk::Delete));
        assert!(!needs_approval(AskBefore::Costly, Risk::Send));
        assert!(needs_approval(AskBefore::Sensitive, Risk::Move));
        assert!(!needs_approval(AskBefore::Sensitive, Risk::Other));
        assert!(needs_approval(AskBefore::Everything, Risk::Other));
    }

    #[test]
    fn destructive() {
        for r in [Risk::Delete, Risk::Close] {
            assert!(confirm_destructive(r, false));
            assert!(!confirm_destructive(r, true));
        }
        assert!(!confirm_destructive(Risk::Send, false));
    }

    #[test]
    fn secrets() {
        let r = replace_secrets("a {{secret:PW}} b {{secret:x-1}}", |n| Ok(format!("<{n}>")));
        assert_eq!(r.unwrap(), "a <PW> b <x-1>");
        assert_eq!(secret_names("{{secret:A}}{{secret:B}}"), vec!["A", "B"]);
        assert!(replace_secrets("{{secret:A", |_| Ok(String::new())).is_err());
        assert!(replace_secrets("{{secret:a b}}", |_| Ok(String::new())).is_err());
        assert!(replace_secrets("{{secret:A}}", |_| Err("Unknown secret A.".into())).is_err());
        assert_eq!(
            replace_secrets("plain", |_| Err("no".into())).unwrap(),
            "plain"
        );
    }

    #[test]
    fn stop_phrases() {
        assert!(is_stop_phrase("Stop!"));
        assert!(is_stop_phrase("  please, stop. "));
        assert!(is_stop_phrase("停止"));
        assert!(!is_stop_phrase("stop the music and open Spotify"));
        let f = StopFlag::default();
        let g = f.clone();
        g.request();
        assert!(f.is_set());
        f.clear();
        assert!(!g.is_set());
    }
}
