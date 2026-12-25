//! Pill texts that glint-core's table does not hold. A missing key falls back to English.
use glint_core::i18n::{t, tf};

type Table = &'static [(&'static str, &'static str)];

const EN: Table = &[
    ("paused", "Paused, you took over"),
    ("resume", "Resume"),
    ("auto", "Autonomous"),
    ("save_wf", "Save as workflow"),
    ("new_task", "New task"),
    ("skip_setup", "Skip setup"),
    ("open_settings", "Open Settings"),
    (
        "add_key",
        "No AI is set up. Add an API key or pick a provider in Settings. Direct commands still work.",
    ),
    ("voice_na", "Voice mode not ready"),
    ("voice", "Voice mode"),
    ("send", "Send"),
    ("skip", "Skip"),
    ("dismiss", "Dismiss"),
    ("asks", "Glint asks"),
    ("needs_ok", "Needs approval"),
    (
        "auto_q",
        "Turn on Autonomous mode? Glint will act without asking, including sends. It still asks before a payment, a saved secret, a PowerShell line, a web address you did not name, and a delete or close unless you turned that off. Stop and pressing Esc twice still work.",
    ),
    ("secret_q", "Type saved secret {names} into {app}?"),
    ("saved_wf", "Saved. Say: run workflow {name}"),
    (
        "wf_q",
        "Run workflow {name}? It has {n} steps. It still asks before steps that can pay, send or delete.",
    ),
    ("wf_none", "Nothing to save yet. Finish a task first."),
    ("wf_missing", "No workflow named {name}."),
    ("wf_list", "Workflows: {names}"),
    ("wf_empty", "No workflows saved."),
    ("wf_deleted", "Deleted workflow {name}."),
    ("wf_done", "Workflow done."),
    ("shot", "Screenshot saved to {path}"),
    ("tray_auto", "Autonomous mode"),
    ("tray_keep", "Keep autonomous after restart"),
    ("busy", "Glint is busy. Stop the task first."),
    ("hk_busy", "{key} is used by another app"),
    ("told", "Received: {text}"),
    ("hide", "Hide. Ctrl+Space shows Glint again."),
    ("working", "Glint is working"),
    ("update", "Glint {version} is available"),
    ("ask.0", "Nothing"),
    ("ask.1", "Costly"),
    ("ask.2", "Sensitive"),
    ("ask.3", "Everything"),
];

const KO: Table = &[
    ("paused", "일시 정지, 직접 조작 중"),
    ("resume", "계속"),
    ("auto", "자동 실행"),
    ("save_wf", "워크플로로 저장"),
    ("new_task", "새 작업"),
    ("skip_setup", "설정 건너뛰기"),
    ("open_settings", "설정 열기"),
    (
        "add_key",
        "AI가 설정되지 않았습니다. 설정에서 API 키를 추가하거나 제공업체를 고르세요. 직접 명령은 계속 작동합니다.",
    ),
    ("voice_na", "음성 모드를 사용할 수 없습니다"),
    ("send", "보내기"),
    ("skip", "건너뛰기"),
    ("dismiss", "닫기"),
    ("needs_ok", "승인 필요"),
    ("told", "받음: {text}"),
];

const ZH_HANS: Table = &[
    ("paused", "已暂停，你已接管"),
    ("resume", "继续"),
    ("auto", "自主模式"),
    ("save_wf", "保存为工作流"),
    ("new_task", "新任务"),
    ("skip_setup", "跳过设置"),
    ("open_settings", "打开设置"),
    (
        "add_key",
        "尚未设置 AI。请在设置中添加 API 密钥或选择提供商。直接命令仍可使用。",
    ),
    ("voice_na", "语音模式尚未就绪"),
    ("send", "发送"),
    ("skip", "跳过"),
    ("dismiss", "关闭"),
    ("needs_ok", "需要确认"),
    ("told", "已收到：{text}"),
];

const ZH_HANT: Table = &[
    ("paused", "已暫停，你已接手"),
    ("resume", "繼續"),
    ("auto", "自主模式"),
    ("save_wf", "儲存為工作流程"),
    ("new_task", "新任務"),
    ("skip_setup", "略過設定"),
    ("open_settings", "開啟設定"),
    (
        "add_key",
        "尚未設定 AI。請在設定中新增 API 金鑰或選擇提供商。直接指令仍可使用。",
    ),
    ("voice_na", "語音模式尚未就緒"),
    ("send", "傳送"),
    ("skip", "略過"),
    ("dismiss", "關閉"),
    ("needs_ok", "需要確認"),
    ("told", "已收到：{text}"),
];

fn find(tb: Table, key: &str) -> Option<&'static str> {
    tb.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// Text for `key`, then core text (`pill.*`, `approve.*`), then the key.
pub fn s(lang: &str, key: &str) -> String {
    let tb = match lang {
        "ko" => KO,
        "zh-Hans" => ZH_HANS,
        "zh-Hant" => ZH_HANT,
        _ => EN,
    };
    find(tb, key)
        .or_else(|| find(EN, key))
        .map(String::from)
        .unwrap_or_else(|| t(lang, key).to_string())
}

/// `s` with `{name}` replacements.
pub fn sf(lang: &str, key: &str, vars: &[(&str, &str)]) -> String {
    let mut out = s(lang, key);
    if out == key {
        return tf(lang, key, vars);
    }
    for (k, v) in vars {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}

/// An action line from the agent ("click Send") in words ("Clicking Send").
/// None for a status that is not an action, such as "Thinking".
pub fn step_words(line: &str) -> Option<String> {
    let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
    let rest = rest.trim();
    let words = match verb {
        "click" if rest.parse::<u32>().is_ok() => format!("Clicking item {rest}"),
        "click" => format!("Clicking {rest}"),
        "double_click" | "doubleclick" => "Double-clicking".into(),
        "right_click" | "rightclick" => "Right-clicking".into(),
        "type" => "Typing text".into(),
        "press" => format!("Pressing {rest}"),
        "scroll" => format!(
            "Scrolling {}",
            rest.trim_end_matches(|c: char| c.is_ascii_digit())
        ),
        "open" => match rest.strip_prefix("browser ") {
            Some(url) => format!("Opening {url}"),
            None => format!("Opening {rest}"),
        },
        "wait" => "Waiting".into(),
        "expect" => "Checking the selection".into(),
        "point" => "Pointing".into(),
        _ => return None,
    };
    let words = words.trim_end();
    Some(match words.char_indices().nth(48) {
        Some((i, _)) => format!("{}...", &words[..i]),
        None => words.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_in_words() {
        let w = |l| step_words(l).unwrap_or_default();
        assert_eq!(w("click Send"), "Clicking Send");
        assert_eq!(w("click 4"), "Clicking item 4");
        assert_eq!(w("open Chrome"), "Opening Chrome");
        assert_eq!(w("scroll down 3"), "Scrolling down");
        assert_eq!(w("type secret words"), "Typing text");
        assert!(w(&format!("click {}", "é".repeat(80))).ends_with("..."));
        assert_eq!(step_words("Thinking"), None);
    }

    #[test]
    fn fallbacks() {
        assert_eq!(s("ko", "resume"), "계속");
        assert_eq!(s("ko", "wf_done"), "Workflow done.");
        assert_eq!(s("en", "pill.stop"), "Stop");
        assert_eq!(
            sf("en", "wf_q", &[("name", "a"), ("n", "3")]),
            "Run workflow a? It has 3 steps. It still asks before steps that can pay, send or delete."
        );
    }
}
