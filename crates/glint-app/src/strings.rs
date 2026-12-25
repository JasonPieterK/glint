//! Texts of the pill and of Settings that glint-core's table does not hold.
use glint_core::i18n::{t, tf};

/// Key, en, ko, zh-Hans, zh-Hant. The array type makes a missing language a compile error.
const ROWS: &[[&str; 5]] = &[
    ["resume", "Resume", "계속", "继续", "繼續"],
    ["auto", "Autonomous", "자동 실행", "自主模式", "自主模式"],
    [
        "save_wf",
        "Save as workflow",
        "워크플로로 저장",
        "保存为工作流",
        "儲存為工作流程",
    ],
    ["new_task", "New task", "새 작업", "新任务", "新任務"],
    [
        "told",
        "Received: {text}",
        "받음: {text}",
        "已收到：{text}",
        "已收到：{text}",
    ],
    [
        "skip_setup",
        "Skip setup",
        "설정 건너뛰기",
        "跳过设置",
        "略過設定",
    ],
    [
        "open_settings",
        "Open Settings",
        "설정 열기",
        "打开设置",
        "開啟設定",
    ],
    ["voice", "Voice mode", "음성 모드", "语音模式", "語音模式"],
    ["send", "Send", "보내기", "发送", "傳送"],
    ["skip", "Skip", "건너뛰기", "跳过", "略過"],
    ["dismiss", "Dismiss", "닫기", "关闭", "關閉"],
    [
        "asks",
        "Glint asks",
        "Glint의 질문",
        "Glint 提问",
        "Glint 提問",
    ],
    [
        "needs_ok",
        "Needs approval",
        "승인 필요",
        "需要确认",
        "需要確認",
    ],
    [
        "auto_q",
        "Turn on Autonomous mode? Glint will act without asking, including sends. It still asks before a payment, a saved secret, a PowerShell line, a web address you did not name, and a delete or close unless you turned that off. Stop and pressing Esc twice still work.",
        "자율 모드를 켤까요? Glint가 전송을 포함해 묻지 않고 동작합니다. 결제, 저장된 비밀 값, PowerShell 명령, 직접 말하지 않은 웹 주소는 계속 먼저 묻습니다. 삭제와 닫기도 해당 확인을 끄지 않았다면 먼저 묻습니다. 중지 버튼과 Esc 두 번 누르기는 계속 작동합니다.",
        "要开启自主模式吗？Glint 会不经询问就执行操作，包括发送。付款、使用已保存的机密、运行 PowerShell 命令、打开你没有提到的网址之前仍会询问。删除或关闭之前也会询问，除非你已关闭该确认。停止按钮和按两次 Esc 仍然有效。",
        "要開啟自主模式嗎？Glint 會不經詢問就執行動作，包括傳送。付款、使用已儲存的機密、執行 PowerShell 指令、開啟你沒有提到的網址之前仍會詢問。刪除或關閉之前也會詢問，除非你已關閉該確認。停止按鈕和按兩次 Esc 仍然有效。",
    ],
    [
        "secret_q",
        "Type saved secret {names} into {app}?",
        "저장된 비밀 값 {names}을(를) {app}에 입력할까요?",
        "要在 {app} 中输入已保存的机密 {names} 吗？",
        "要在 {app} 中輸入已儲存的機密 {names} 嗎？",
    ],
    [
        "saved_wf",
        "Saved. Say: run workflow {name}",
        "저장했습니다. 이렇게 말하세요: run workflow {name}",
        "已保存。请说：run workflow {name}",
        "已儲存。請說：run workflow {name}",
    ],
    [
        "wf_q",
        "Run workflow {name}? It has {n} steps. It still asks before steps that can pay, send or delete.",
        "워크플로 {name}을(를) 실행할까요? {n}단계입니다. 결제, 전송, 삭제가 가능한 단계 전에는 계속 묻습니다.",
        "运行工作流 {name} 吗？共 {n} 步。在可能付款、发送或删除的步骤之前仍会询问。",
        "執行工作流程 {name} 嗎？共 {n} 步。在可能付款、傳送或刪除的步驟之前仍會詢問。",
    ],
    [
        "wf_list",
        "Workflows: {names}",
        "워크플로: {names}",
        "工作流：{names}",
        "工作流程：{names}",
    ],
    [
        "wf_empty",
        "No workflows saved.",
        "저장된 워크플로가 없습니다.",
        "没有已保存的工作流。",
        "沒有已儲存的工作流程。",
    ],
    [
        "wf_deleted",
        "Deleted workflow {name}.",
        "워크플로 {name}을(를) 삭제했습니다.",
        "已删除工作流 {name}。",
        "已刪除工作流程 {name}。",
    ],
    [
        "wf_done",
        "Workflow done.",
        "워크플로를 완료했습니다.",
        "工作流已完成。",
        "工作流程已完成。",
    ],
    [
        "shot",
        "Screenshot saved to {path}",
        "스크린샷을 {path}에 저장했습니다",
        "屏幕截图已保存到 {path}",
        "螢幕截圖已儲存到 {path}",
    ],
    [
        "tray_auto",
        "Autonomous mode",
        "자율 모드",
        "自主模式",
        "自主模式",
    ],
    [
        "tray_keep",
        "Keep autonomous after restart",
        "다시 시작해도 자율 모드 유지",
        "重启后保持自主模式",
        "重新啟動後保持自主模式",
    ],
    [
        "busy",
        "Glint is busy. Stop the task first.",
        "Glint가 작업 중입니다. 먼저 작업을 중지하세요.",
        "Glint 正忙。请先停止任务。",
        "Glint 正忙。請先停止任務。",
    ],
    [
        "hide",
        "Hide. Ctrl+Space shows Glint again.",
        "숨기기. Ctrl+Space를 누르면 다시 나타납니다.",
        "隐藏。按 Ctrl+Space 可再次显示 Glint。",
        "隱藏。按 Ctrl+Space 可再次顯示 Glint。",
    ],
    [
        "working",
        "Glint is working",
        "Glint가 작업 중입니다",
        "Glint 正在工作",
        "Glint 正在工作",
    ],
    [
        "update",
        "Glint {version} is available",
        "Glint {version}을(를) 사용할 수 있습니다",
        "Glint {version} 已发布",
        "Glint {version} 已推出",
    ],
    ["ask.0", "Nothing", "없음", "从不", "從不"],
    ["ask.1", "Costly", "비용·위험", "高代价", "高代價"],
    ["ask.2", "Sensitive", "민감", "敏感", "敏感"],
    ["ask.3", "Everything", "모두", "全部", "全部"],
    // pill
    [
        "watching",
        "Watching you",
        "동작을 보는 중",
        "正在观察你的操作",
        "正在觀察你的操作",
    ],
    [
        "watch_body",
        "{n} steps. Say \"stop watching\" when done.",
        "{n}단계. 끝나면 \"stop watching\"이라고 말하세요.",
        "{n} 步。完成后请说“stop watching”。",
        "{n} 步。完成後請說「stop watching」。",
    ],
    [
        "stop_watching",
        "Stop watching",
        "보기 중지",
        "停止观察",
        "停止觀察",
    ],
    [
        "watch_saw",
        "I watched {n} steps. Say: save steps as <name>.",
        "{n}단계를 보았습니다. 이렇게 말하세요: save steps as <name>",
        "已观察 {n} 步。请说：save steps as <name>",
        "已觀察 {n} 步。請說：save steps as <name>",
    ],
    [
        "dict_start",
        "Starting dictation",
        "받아쓰기 시작 중",
        "正在启动听写",
        "正在啟動聽寫",
    ],
    [
        "dict_on",
        "Dictating",
        "받아쓰는 중",
        "正在听写",
        "正在聽寫",
    ],
    [
        "speech_load",
        "Loading speech model",
        "음성 모델 불러오는 중",
        "正在加载语音模型",
        "正在載入語音模型",
    ],
    [
        "speech_slow_esc",
        "The speech model is slow to load. Esc cancels.",
        "음성 모델을 불러오는 데 시간이 걸립니다. Esc를 누르면 취소됩니다.",
        "语音模型加载缓慢。按 Esc 取消。",
        "語音模型載入緩慢。按 Esc 取消。",
    ],
    [
        "speech_slow",
        "The speech model is slow to load. Typing works now.",
        "음성 모델을 불러오는 데 시간이 걸립니다. 입력은 지금 할 수 있습니다.",
        "语音模型加载缓慢。现在可以打字。",
        "語音模型載入緩慢。現在可以打字。",
    ],
    [
        "voice_connect",
        "Connecting voice",
        "음성 연결 중",
        "正在连接语音",
        "正在連接語音",
    ],
    [
        "voice_slow",
        "The voice service is slow to answer. Stop cancels.",
        "음성 서비스의 응답이 늦습니다. 중지를 누르면 취소됩니다.",
        "语音服务响应缓慢。按停止可取消。",
        "語音服務回應緩慢。按停止可取消。",
    ],
    [
        "hk_title",
        "Hotkey already in use",
        "이미 사용 중인 단축키",
        "快捷键已被占用",
        "快速鍵已被佔用",
    ],
    ["hk_taken", "taken", "사용 중", "已占用", "已佔用"],
    [
        "hk_fallback",
        "starts dictation for now",
        "지금은 이 키로 받아쓰기 시작",
        "暂时用它开始听写",
        "暫時用它開始聽寫",
    ],
    [
        "live_mode",
        "Live mode",
        "라이브 모드",
        "实时模式",
        "即時模式",
    ],
    [
        "live_start",
        "Starting live mode",
        "라이브 모드 시작 중",
        "正在启动实时模式",
        "正在啟動即時模式",
    ],
    ["muted", "Muted", "음소거됨", "已静音", "已靜音"],
    ["mute", "Mute", "음소거", "静音", "靜音"],
    ["unmute", "Unmute", "음소거 해제", "取消静音", "取消靜音"],
    [
        "end_live",
        "End live",
        "라이브 종료",
        "结束实时模式",
        "結束即時模式",
    ],
    [
        "hears",
        "Glint is listening",
        "Glint가 듣고 있습니다",
        "Glint 正在聆听",
        "Glint 正在聆聽",
    ],
    [
        "heard",
        "Heard: {text}",
        "들은 말: {text}",
        "听到：{text}",
        "聽到：{text}",
    ],
    [
        "waiting",
        "Waiting: {n}",
        "대기 중: {n}",
        "等待中：{n}",
        "等待中：{n}",
    ],
    ["secs", "{s} s", "{s}초", "{s} 秒", "{s} 秒"],
    ["step_n", "Step {n}", "{n}단계", "第 {n} 步", "第 {n} 步"],
    [
        "step_of",
        "Step {n} of {t}",
        "{t}단계 중 {n}단계",
        "第 {n} 步，共 {t} 步",
        "第 {n} 步，共 {t} 步",
    ],
    ["now", "Now", "지금", "现在", "現在"],
    [
        "failed_at",
        "Failed at",
        "실패한 단계",
        "失败步骤",
        "失敗步驟",
    ],
    ["finished", "Finished", "완료", "已完成", "已完成"],
    [
        "not_finished",
        "Not finished",
        "완료하지 못함",
        "未完成",
        "未完成",
    ],
    [
        "sum_one",
        "{head}: 1 step, {s} s",
        "{head}: 1단계, {s}초",
        "{head}：1 步，{s} 秒",
        "{head}：1 步，{s} 秒",
    ],
    [
        "sum_many",
        "{head}: {n} steps, {s} s",
        "{head}: {n}단계, {s}초",
        "{head}：{n} 步，{s} 秒",
        "{head}：{n} 步，{s} 秒",
    ],
    [
        "slow_model",
        "The AI model is still loading or answering. Stop cancels.",
        "AI 모델이 아직 준비 중이거나 답하는 중입니다. 중지를 누르면 취소됩니다.",
        "AI 模型仍在加载或回答。按停止可取消。",
        "AI 模型仍在載入或回答。按停止可取消。",
    ],
    [
        "slow_action",
        "This action is slow. Stop cancels.",
        "이 동작이 오래 걸립니다. 중지를 누르면 취소됩니다.",
        "此操作较慢。按停止可取消。",
        "此動作較慢。按停止可取消。",
    ],
    [
        "slow_read",
        "The AI model or the screen read is slow. Stop cancels.",
        "AI 모델이나 화면 읽기가 오래 걸립니다. 중지를 누르면 취소됩니다.",
        "AI 模型或屏幕读取较慢。按停止可取消。",
        "AI 模型或螢幕讀取較慢。按停止可取消。",
    ],
    [
        "routine_save",
        "Save the routine \"{name}\"? Steps: {steps}.",
        "루틴 \"{name}\"을(를) 저장할까요? 단계: {steps}",
        "保存例程“{name}”吗？步骤：{steps}",
        "儲存例行程序「{name}」嗎？步驟：{steps}",
    ],
    [
        "routine_delete",
        "Delete the routine \"{name}\"?",
        "루틴 \"{name}\"을(를) 삭제할까요?",
        "删除例程“{name}”吗？",
        "刪除例行程序「{name}」嗎？",
    ],
    [
        "time_up",
        "Time is up.",
        "시간이 다 되었습니다.",
        "时间到了。",
        "時間到了。",
    ],
    [
        "reminder",
        "Reminder: {text}",
        "알림: {text}",
        "提醒：{text}",
        "提醒：{text}",
    ],
    [
        "speech_stopped",
        "Speech engine stopped while starting.",
        "음성 엔진이 시작 중에 멈췄습니다.",
        "语音引擎在启动时停止。",
        "語音引擎在啟動時停止。",
    ],
    // steps in words
    [
        "do.click_item",
        "Clicking item {x}",
        "항목 {x} 클릭 중",
        "正在点击第 {x} 项",
        "正在點擊第 {x} 項",
    ],
    [
        "do.click",
        "Clicking {x}",
        "{x} 클릭 중",
        "正在点击 {x}",
        "正在點擊 {x}",
    ],
    [
        "do.double",
        "Double-clicking",
        "두 번 클릭 중",
        "正在双击",
        "正在按兩下",
    ],
    [
        "do.right",
        "Right-clicking",
        "오른쪽 클릭 중",
        "正在右键点击",
        "正在按右鍵",
    ],
    [
        "do.type",
        "Typing text",
        "텍스트 입력 중",
        "正在输入文字",
        "正在輸入文字",
    ],
    [
        "do.press",
        "Pressing {x}",
        "{x} 누르는 중",
        "正在按 {x}",
        "正在按 {x}",
    ],
    [
        "do.scroll",
        "Scrolling {x}",
        "스크롤 중 ({x})",
        "正在滚动（{x}）",
        "正在捲動（{x}）",
    ],
    [
        "do.open",
        "Opening {x}",
        "{x} 여는 중",
        "正在打开 {x}",
        "正在開啟 {x}",
    ],
    ["do.wait", "Waiting", "기다리는 중", "正在等待", "正在等待"],
    [
        "do.expect",
        "Checking the selection",
        "선택 항목 확인 중",
        "正在检查所选内容",
        "正在檢查所選內容",
    ],
    [
        "do.point",
        "Pointing",
        "가리키는 중",
        "正在指示",
        "正在指示",
    ],
    // settings: help and labels
    [
        "provider.help",
        "The service that runs the model.",
        "모델을 실행하는 서비스입니다.",
        "运行模型的服务。",
        "執行模型的服務。",
    ],
    [
        "model.help",
        "Leave empty to use the default model.",
        "비워 두면 기본 모델을 사용합니다.",
        "留空则使用默认模型。",
        "留空則使用預設模型。",
    ],
    ["speed", "Speed", "속도", "速度", "速度"],
    ["speed.standard", "Standard", "표준", "标准", "標準"],
    ["speed.priority", "Priority", "우선", "优先", "優先"],
    ["speed.ultrafast", "Ultrafast", "초고속", "超快", "超快"],
    [
        "speed.fast",
        "Fast (double price)",
        "빠름 (두 배 요금)",
        "快速（双倍价格）",
        "快速（雙倍價格）",
    ],
    [
        "url.help",
        "The address of your gateway.",
        "게이트웨이 주소입니다.",
        "你的网关地址。",
        "你的閘道位址。",
    ],
    [
        "key.help",
        "Kept in Windows Credential Manager.",
        "Windows 자격 증명 관리자에 보관됩니다.",
        "保存在 Windows 凭据管理器中。",
        "儲存在 Windows 認證管理員中。",
    ],
    [
        "key.count",
        "{n} characters",
        "{n}자",
        "{n} 个字符",
        "{n} 個字元",
    ],
    [
        "key.env",
        "Glint uses the key in {name}.",
        "Glint가 {name}의 키를 사용합니다.",
        "Glint 使用 {name} 中的密钥。",
        "Glint 使用 {name} 中的金鑰。",
    ],
    [
        "codex.help",
        "Use your ChatGPT account. Glint opens auth.openai.com in your browser. It needs the Codex program from OpenAI.",
        "ChatGPT 계정을 사용합니다. Glint가 브라우저에서 auth.openai.com을 엽니다. OpenAI의 Codex 프로그램이 필요합니다.",
        "使用你的 ChatGPT 账户。Glint 会在浏览器中打开 auth.openai.com。需要 OpenAI 的 Codex 程序。",
        "使用你的 ChatGPT 帳戶。Glint 會在瀏覽器中開啟 auth.openai.com。需要 OpenAI 的 Codex 程式。",
    ],
    [
        "codex.yes",
        "Codex is installed",
        "Codex가 설치되어 있습니다",
        "已安装 Codex",
        "已安裝 Codex",
    ],
    [
        "codex.no",
        "Codex is not installed",
        "Codex가 설치되어 있지 않습니다",
        "未安装 Codex",
        "未安裝 Codex",
    ],
    [
        "codex.ask",
        "Install Codex?",
        "Codex를 설치할까요?",
        "安装 Codex 吗？",
        "安裝 Codex 嗎？",
    ],
    [
        "codex.about",
        "Glint downloads the Codex program of OpenAI from the npm registry and keeps it in its own folder. The progress shows while it runs. Nothing else is installed.",
        "Glint가 npm 레지스트리에서 OpenAI의 Codex 프로그램을 내려받아 자체 폴더에 보관합니다. 진행 상황이 표시됩니다. 다른 것은 설치하지 않습니다.",
        "Glint 会从 npm 仓库下载 OpenAI 的 Codex 程序，并保存在自己的文件夹中。下载时会显示进度。不会安装其他内容。",
        "Glint 會從 npm 儲存庫下載 OpenAI 的 Codex 程式，並保存在自己的資料夾中。下載時會顯示進度。不會安裝其他內容。",
    ],
    [
        "codex.get",
        "Download and install",
        "내려받아 설치",
        "下载并安装",
        "下載並安裝",
    ],
    ["cancel", "Cancel", "취소", "取消", "取消"],
    [
        "hybrid.help",
        "Off: a cloud provider does all of the work. On: the model on this PC picks single clicks first, which is less accurate.",
        "끔: 클라우드 제공업체가 모든 작업을 합니다. 켬: 이 PC의 모델이 단일 클릭을 먼저 고르며 정확도가 낮습니다.",
        "关：全部由云端提供商完成。开：先由本机模型选择单次点击，准确度较低。",
        "關：全部由雲端供應商完成。開：先由本機模型選擇單次點擊，準確度較低。",
    ],
    [
        "loop.help",
        "For a model on this PC or network. Off: a small step by step loop, clicks run, typing and Enter ask. On: the full loop, which asks before every click and key.",
        "이 PC나 네트워크의 모델에 적용됩니다. 끔: 작은 단계별 실행. 클릭은 바로 하고 입력과 Enter는 묻습니다. 켬: 전체 실행. 모든 클릭과 키 입력 전에 묻습니다.",
        "用于本机或本地网络上的模型。关：小型逐步循环，点击直接执行，输入和 Enter 会询问。开：完整循环，每次点击和按键前都会询问。",
        "用於本機或區域網路上的模型。關：小型逐步迴圈，點擊直接執行，輸入和 Enter 會詢問。開：完整迴圈，每次點擊和按鍵前都會詢問。",
    ],
    [
        "free.help",
        "Cloud models only. A model may suggest one PowerShell line. You read it and click to allow it, every time.",
        "클라우드 모델만 해당합니다. 모델이 PowerShell 명령 한 줄을 제안할 수 있습니다. 매번 직접 읽고 클릭해 허용합니다.",
        "仅限云端模型。模型可以建议一行 PowerShell 命令。每次都由你阅读并点击允许。",
        "僅限雲端模型。模型可以建議一行 PowerShell 指令。每次都由你閱讀並點擊允許。",
    ],
    [
        "file.server",
        "Local model program (llama-server.exe)",
        "로컬 모델 프로그램 (llama-server.exe)",
        "本地模型程序（llama-server.exe）",
        "本機模型程式（llama-server.exe）",
    ],
    [
        "file.vision",
        "Vision model (.gguf)",
        "비전 모델 (.gguf)",
        "视觉模型（.gguf）",
        "視覺模型（.gguf）",
    ],
    [
        "file.speech",
        "Speech program (whisper-server.exe)",
        "음성 프로그램 (whisper-server.exe)",
        "语音程序（whisper-server.exe）",
        "語音程式（whisper-server.exe）",
    ],
    [
        "file.speech_model",
        "Speech model (.bin)",
        "음성 모델 (.bin)",
        "语音模型（.bin）",
        "語音模型（.bin）",
    ],
    [
        "file.help",
        "Leave empty to use the file that comes with Glint.",
        "비워 두면 Glint에 포함된 파일을 사용합니다.",
        "留空则使用 Glint 自带的文件。",
        "留空則使用 Glint 內附的檔案。",
    ],
    [
        "file.hint",
        "Full path of the file",
        "파일의 전체 경로",
        "文件的完整路径",
        "檔案的完整路徑",
    ],
    ["file.found", "Found", "찾음", "已找到", "已找到"],
    [
        "file.missing",
        "Not found",
        "찾을 수 없음",
        "未找到",
        "找不到",
    ],
    [
        "local.title",
        "Local server",
        "로컬 서버",
        "本地服务器",
        "本機伺服器",
    ],
    [
        "local.help",
        "Start it once to check the files.",
        "한 번 시작해 파일을 확인합니다.",
        "启动一次以检查文件。",
        "啟動一次以檢查檔案。",
    ],
    [
        "skip.help",
        "Off: delete, discard and close ask first, also in autonomous mode and workflows.",
        "끔: 삭제, 취소, 닫기 전에 먼저 묻습니다. 자율 모드와 워크플로에서도 같습니다.",
        "关：删除、放弃和关闭前会先询问，在自主模式和工作流中也一样。",
        "關：刪除、捨棄和關閉前會先詢問，在自主模式和工作流程中也一樣。",
    ],
    [
        "keep.help",
        "Without this, autonomous mode turns off when Glint restarts.",
        "이 설정이 없으면 Glint를 다시 시작할 때 자율 모드가 꺼집니다.",
        "如果不开启，Glint 重启后自主模式会关闭。",
        "如果不開啟，Glint 重新啟動後自主模式會關閉。",
    ],
    [
        "secret.none",
        "No saved secrets yet.",
        "저장된 비밀 값이 아직 없습니다.",
        "还没有已保存的机密。",
        "還沒有已儲存的機密。",
    ],
    [
        "secret.name_help",
        "Letters, digits, - or _.",
        "영문자, 숫자, - 또는 _.",
        "字母、数字、- 或 _。",
        "字母、數字、- 或 _。",
    ],
    [
        "secret.value_help",
        "Saved in Windows Credential Manager. Never shown again.",
        "Windows 자격 증명 관리자에 저장됩니다. 다시 표시되지 않습니다.",
        "保存在 Windows 凭据管理器中。不会再次显示。",
        "儲存在 Windows 認證管理員中。不會再次顯示。",
    ],
    [
        "hk.bar",
        "Shows the Glint bar.",
        "Glint 막대를 표시합니다.",
        "显示 Glint 输入栏。",
        "顯示 Glint 輸入列。",
    ],
    [
        "hk.dictate",
        "Starts and stops dictation.",
        "받아쓰기를 시작하고 멈춥니다.",
        "开始和停止听写。",
        "開始和停止聽寫。",
    ],
    [
        "hk.press",
        "Press the keys now. Esc cancels.",
        "지금 키를 누르세요. Esc를 누르면 취소됩니다.",
        "现在按下按键。按 Esc 取消。",
        "現在按下按鍵。按 Esc 取消。",
    ],
    ["hk.reset", "Reset", "초기화", "重置", "重設"],
    [
        "hk.wait",
        "Press keys...",
        "키를 누르세요...",
        "请按键...",
        "請按鍵...",
    ],
    [
        "hk.tip",
        "Click, then press the new keys",
        "클릭한 다음 새 키를 누르세요",
        "点击，然后按下新的按键",
        "點擊，然後按下新的按鍵",
    ],
    ["mic", "Microphone", "마이크", "麦克风", "麥克風"],
    [
        "mic.help",
        "Used by dictation, live mode and voice.",
        "받아쓰기, 라이브 모드, 음성에 사용합니다.",
        "用于听写、实时模式和语音。",
        "用於聽寫、即時模式和語音。",
    ],
    [
        "mic.default",
        "Windows default",
        "Windows 기본값",
        "Windows 默认",
        "Windows 預設",
    ],
    [
        "speech.lang",
        "Speech language",
        "말하는 언어",
        "语音语言",
        "語音語言",
    ],
    [
        "speech.help",
        "The language you speak when you dictate.",
        "받아쓰기할 때 말하는 언어입니다.",
        "听写时你说的语言。",
        "聽寫時你說的語言。",
    ],
    ["speech.auto", "Auto", "자동", "自动", "自動"],
    [
        "speech.save",
        "Save last dictation audio",
        "마지막 받아쓰기 음성 저장",
        "保存最近一次听写录音",
        "儲存最近一次聽寫錄音",
    ],
    [
        "speech.save_help",
        "Keeps only the last recording, to check accuracy. It stays on this PC.",
        "정확도를 확인하기 위해 마지막 녹음만 보관합니다. 이 PC에만 남습니다.",
        "只保留最近一次录音，用于检查准确度。录音只留在本机。",
        "只保留最近一次錄音，用於檢查準確度。錄音只留在本機。",
    ],
    [
        "monitor",
        "Monitor {n}",
        "모니터 {n}",
        "显示器 {n}",
        "螢幕 {n}",
    ],
    [
        "display.help",
        "Glint sees this screen.",
        "Glint가 이 화면을 봅니다.",
        "Glint 会看到此屏幕。",
        "Glint 會看到此螢幕。",
    ],
    [
        "pointer.help",
        "How fast the Glint pointer glides.",
        "Glint 포인터가 움직이는 속도입니다.",
        "Glint 指针移动的速度。",
        "Glint 指標移動的速度。",
    ],
    [
        "lang.help",
        "Used in the pill and in Settings.",
        "Glint 막대와 설정에 사용합니다.",
        "用于 Glint 输入栏和设置。",
        "用於 Glint 輸入列和設定。",
    ],
    [
        "login.help",
        "Start Glint when you sign in to Windows.",
        "Windows에 로그인하면 Glint를 시작합니다.",
        "登录 Windows 时启动 Glint。",
        "登入 Windows 時啟動 Glint。",
    ],
    [
        "update.help",
        "Glint tells you about a new version. It never installs one on its own.",
        "새 버전이 나오면 알려 줍니다. 스스로 설치하지 않습니다.",
        "有新版本时 Glint 会告诉你。它不会自行安装。",
        "有新版本時 Glint 會告訴你。它不會自行安裝。",
    ],
    [
        "instructions.help",
        "Glint adds these to every task.",
        "Glint가 모든 작업에 이 내용을 추가합니다.",
        "Glint 会将这些内容加入每个任务。",
        "Glint 會將這些內容加入每個任務。",
    ],
    [
        "about.text",
        "An open-source desktop agent for Windows.",
        "Windows용 오픈 소스 데스크톱 에이전트입니다.",
        "适用于 Windows 的开源桌面助手。",
        "適用於 Windows 的開放原始碼桌面助理。",
    ],
    ["about.version", "Version", "버전", "版本", "版本"],
    ["about.license", "License", "라이선스", "许可证", "授權"],
    ["about.source", "Source", "소스 코드", "源代码", "原始碼"],
    // settings: notes
    [
        "note.models",
        "{n} models. Using {name}.",
        "모델 {n}개. {name} 사용 중.",
        "{n} 个模型。正在使用 {name}。",
        "{n} 個模型。正在使用 {name}。",
    ],
    [
        "note.works",
        "The connection works.",
        "연결이 정상입니다.",
        "连接正常。",
        "連線正常。",
    ],
    [
        "note.key_ok",
        "The connection works. Key saved.",
        "연결이 정상입니다. 키를 저장했습니다.",
        "连接正常。密钥已保存。",
        "連線正常。金鑰已儲存。",
    ],
    [
        "note.browser",
        "Finish the sign-in in your browser.",
        "브라우저에서 로그인을 완료하세요.",
        "请在浏览器中完成登录。",
        "請在瀏覽器中完成登入。",
    ],
    [
        "note.signed",
        "Signed in with ChatGPT.",
        "ChatGPT로 로그인했습니다.",
        "已使用 ChatGPT 登录。",
        "已使用 ChatGPT 登入。",
    ],
    [
        "note.typed_key",
        "Saved, but the typed API key is not saved yet. Press the key button under it.",
        "저장했지만 입력한 API 키는 아직 저장되지 않았습니다. 아래의 키 저장 버튼을 누르세요.",
        "已保存，但输入的 API 密钥尚未保存。请按其下方的密钥按钮。",
        "已儲存，但輸入的 API 金鑰尚未儲存。請按其下方的金鑰按鈕。",
    ],
    [
        "note.cancelled",
        "Cancelled.",
        "취소했습니다.",
        "已取消。",
        "已取消。",
    ],
    [
        "note.testing",
        "Testing the connection...",
        "연결을 테스트하는 중...",
        "正在测试连接...",
        "正在測試連線...",
    ],
    [
        "note.loading",
        "Loading the model list...",
        "모델 목록을 불러오는 중...",
        "正在加载模型列表...",
        "正在載入模型清單...",
    ],
    [
        "note.signing",
        "Starting sign-in...",
        "로그인을 시작하는 중...",
        "正在开始登录...",
        "正在開始登入...",
    ],
    [
        "note.downloading",
        "Downloading Codex...",
        "Codex를 내려받는 중...",
        "正在下载 Codex...",
        "正在下載 Codex...",
    ],
    [
        "note.local",
        "Starting the local server...",
        "로컬 서버를 시작하는 중...",
        "正在启动本地服务器...",
        "正在啟動本機伺服器...",
    ],
    [
        "note.local_ok",
        "The local server works. Model: {name}",
        "로컬 서버가 정상입니다. 모델: {name}",
        "本地服务器正常。模型：{name}",
        "本機伺服器正常。模型：{name}",
    ],
    [
        "wait.reopen",
        "Open sign-in page again",
        "로그인 페이지 다시 열기",
        "重新打开登录页面",
        "重新開啟登入頁面",
    ],
    [
        "wait.slow",
        "{s} s. The server, download or sign-in above is slow to answer.",
        "{s}초. 위의 서버, 다운로드 또는 로그인의 응답이 늦습니다.",
        "{s} 秒。上述服务器、下载或登录响应缓慢。",
        "{s} 秒。上述伺服器、下載或登入回應緩慢。",
    ],
    // settings: questions
    [
        "sure.secret",
        "Delete the secret {name}? You cannot undo this.",
        "비밀 값 {name}을(를) 삭제할까요? 되돌릴 수 없습니다.",
        "删除机密 {name} 吗？此操作无法撤销。",
        "刪除機密 {name} 嗎？此動作無法復原。",
    ],
    [
        "sure.key",
        "Delete the saved API key? You cannot undo this.",
        "저장된 API 키를 삭제할까요? 되돌릴 수 없습니다.",
        "删除已保存的 API 密钥吗？此操作无法撤销。",
        "刪除已儲存的 API 金鑰嗎？此動作無法復原。",
    ],
    [
        "sure.close",
        "You have changes that are not saved.",
        "저장하지 않은 변경 사항이 있습니다.",
        "你有未保存的更改。",
        "你有未儲存的變更。",
    ],
    [
        "sure.save",
        "Save and close",
        "저장하고 닫기",
        "保存并关闭",
        "儲存並關閉",
    ],
    [
        "sure.discard",
        "Discard changes",
        "변경 사항 버리기",
        "放弃更改",
        "捨棄變更",
    ],
    [
        "sure.keep",
        "Keep editing",
        "계속 편집",
        "继续编辑",
        "繼續編輯",
    ],
    // consent
    [
        "ok.title",
        "Before Glint uses {name}",
        "Glint가 {name}을(를) 사용하기 전에",
        "在 Glint 使用 {name} 之前",
        "在 Glint 使用 {name} 之前",
    ],
    [
        "ok.lead",
        "To do your tasks, Glint sends these items from this PC to {name}:",
        "작업을 하기 위해 Glint는 이 PC에서 {name}(으)로 다음 항목을 보냅니다.",
        "为了完成任务，Glint 会将以下内容从本机发送到 {name}：",
        "為了完成任務，Glint 會將以下內容從本機傳送到 {name}：",
    ],
    [
        "ok.screen",
        "Pictures of your screen",
        "화면 사진",
        "屏幕图片",
        "螢幕圖片",
    ],
    [
        "ok.screen_help",
        "Glint blacks out password fields. Other private content on the screen can be visible.",
        "Glint는 비밀번호 칸을 검게 가립니다. 화면의 다른 개인 정보는 보일 수 있습니다.",
        "Glint 会涂黑密码框。屏幕上的其他私人内容可能可见。",
        "Glint 會塗黑密碼欄位。螢幕上的其他私人內容可能可見。",
    ],
    [
        "ok.controls",
        "Names of controls",
        "컨트롤 이름",
        "控件名称",
        "控制項名稱",
    ],
    [
        "ok.controls_help",
        "The buttons, fields and links in the window that you use.",
        "사용 중인 창의 버튼, 입력란, 링크입니다.",
        "你正在使用的窗口中的按钮、输入框和链接。",
        "你正在使用的視窗中的按鈕、輸入欄位和連結。",
    ],
    [
        "ok.goals",
        "Your tasks",
        "작업 내용",
        "你的任务",
        "你的任務",
    ],
    [
        "ok.goals_help",
        "What you type or say as a task, and text that you ask Glint to use.",
        "작업으로 입력하거나 말한 내용과 Glint에 사용을 요청한 텍스트입니다.",
        "你输入或说出的任务，以及你要求 Glint 使用的文字。",
        "你輸入或說出的任務，以及你要求 Glint 使用的文字。",
    ],
    ["ok.voice", "Your voice", "음성", "你的声音", "你的聲音"],
    [
        "ok.voice_help",
        "Microphone sound, only while voice mode is on.",
        "음성 모드가 켜져 있는 동안의 마이크 소리입니다.",
        "仅在语音模式开启时发送麦克风声音。",
        "僅在語音模式開啟時傳送麥克風聲音。",
    ],
    [
        "ok.terms",
        "{name} uses this data under its own terms. Glint has no server and gets no copy.",
        "{name}은(는) 자체 약관에 따라 이 데이터를 사용합니다. Glint에는 서버가 없으며 사본을 받지 않습니다.",
        "{name} 按其自己的条款使用这些数据。Glint 没有服务器，也不会收到副本。",
        "{name} 依其自己的條款使用這些資料。Glint 沒有伺服器，也不會收到副本。",
    ],
    [
        "ok.gateway",
        "{name} is a gateway. It can pass the data to the company that runs the model.",
        "{name}은(는) 게이트웨이입니다. 모델을 운영하는 회사에 데이터를 전달할 수 있습니다.",
        "{name} 是网关。它可能将数据转交给运行模型的公司。",
        "{name} 是閘道。它可能將資料轉交給執行模型的公司。",
    ],
    [
        "ok.local",
        "Local mode sends nothing to an AI service. Select Local as the provider to use it.",
        "로컬 모드는 AI 서비스에 아무것도 보내지 않습니다. 사용하려면 제공업체로 Local을 선택하세요.",
        "本地模式不会向 AI 服务发送任何内容。要使用它，请选择 Local 作为提供商。",
        "本機模式不會向 AI 服務傳送任何內容。要使用它，請選擇 Local 作為供應商。",
    ],
    [
        "ok.age",
        "You must be 18 or older to use the Gemini API.",
        "Gemini API를 사용하려면 만 18세 이상이어야 합니다.",
        "你必须年满 18 岁才能使用 Gemini API。",
        "你必須年滿 18 歲才能使用 Gemini API。",
    ],
    [
        "ok.free",
        "On the free tier, Google can use your content to improve its products, and human reviewers can read it. Do not send private data on the free tier.",
        "무료 등급에서는 Google이 제품을 개선하기 위해 콘텐츠를 사용할 수 있고 검토자가 읽을 수 있습니다. 무료 등급에서는 개인 정보를 보내지 마세요.",
        "在免费层级，Google 可以使用你的内容改进其产品，人工审核员也可能阅读。请勿在免费层级发送私人数据。",
        "在免費層級，Google 可以使用你的內容改進其產品，人工審查員也可能閱讀。請勿在免費層級傳送私人資料。",
    ],
    [
        "ok.region",
        "In the European Economic Area, the United Kingdom and Switzerland, use only the paid tier.",
        "유럽 경제 지역, 영국, 스위스에서는 유료 등급만 사용하세요.",
        "在欧洲经济区、英国和瑞士，请仅使用付费层级。",
        "在歐洲經濟區、英國和瑞士，請僅使用付費層級。",
    ],
    [
        "ok.link",
        "Read the Gemini API terms",
        "Gemini API 약관 읽기",
        "阅读 Gemini API 条款",
        "閱讀 Gemini API 條款",
    ],
    [
        "ok.agree",
        "Agree and continue",
        "동의하고 계속",
        "同意并继续",
        "同意並繼續",
    ],
    [
        "ok.agree_age",
        "I am 18 or older and I agree",
        "만 18세 이상이며 동의합니다",
        "我已年满 18 岁并同意",
        "我已年滿 18 歲並同意",
    ],
    [
        "ok.refuse",
        "Do not agree",
        "동의 안 함",
        "不同意",
        "不同意",
    ],
    [
        "ok.row",
        "Data sent to {name}",
        "{name}(으)로 보내는 데이터",
        "发送到 {name} 的数据",
        "傳送到 {name} 的資料",
    ],
    [
        "ok.yes",
        "You agreed to this.",
        "동의했습니다.",
        "你已同意。",
        "你已同意。",
    ],
    [
        "ok.no",
        "You have not agreed. Glint sends nothing to this service.",
        "아직 동의하지 않았습니다. Glint는 이 서비스에 아무것도 보내지 않습니다.",
        "你尚未同意。Glint 不会向此服务发送任何内容。",
        "你尚未同意。Glint 不會向此服務傳送任何內容。",
    ],
    [
        "ok.read",
        "Read and decide",
        "읽고 결정하기",
        "阅读并决定",
        "閱讀並決定",
    ],
];

/// Text for `key`, then core text (`pill.*`, `approve.*`), then the key.
pub fn s(lang: &str, key: &str) -> String {
    let at = match lang {
        "ko" => 2,
        "zh-Hans" => 3,
        "zh-Hant" => 4,
        _ => 1,
    };
    match ROWS.iter().find(|r| r[0] == key) {
        Some(r) => r[at].to_string(),
        None => t(lang, key).to_string(),
    }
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
pub fn step_words(lang: &str, line: &str) -> Option<String> {
    let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
    let rest = rest.trim();
    let (key, x) = match verb {
        "click" if rest.parse::<u32>().is_ok() => ("do.click_item", rest),
        "click" => ("do.click", rest),
        "double_click" | "doubleclick" => ("do.double", ""),
        "right_click" | "rightclick" => ("do.right", ""),
        "type" => ("do.type", ""),
        "press" => ("do.press", rest),
        "scroll" => (
            "do.scroll",
            rest.trim_end_matches(|c: char| c.is_ascii_digit()).trim(),
        ),
        "open" => ("do.open", rest.strip_prefix("browser ").unwrap_or(rest)),
        "wait" => ("do.wait", ""),
        "expect" => ("do.expect", ""),
        "point" => ("do.point", ""),
        _ => return None,
    };
    let words = sf(lang, key, &[("x", x)]);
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
        let w = |l| step_words("en", l).unwrap_or_default();
        assert_eq!(w("click Send"), "Clicking Send");
        assert_eq!(w("click 4"), "Clicking item 4");
        assert_eq!(w("open Chrome"), "Opening Chrome");
        assert_eq!(w("scroll down 3"), "Scrolling down");
        assert_eq!(w("type secret words"), "Typing text");
        assert!(w(&format!("click {}", "é".repeat(80))).ends_with("..."));
        assert_eq!(step_words("en", "Thinking"), None);
    }

    #[test]
    fn languages_have_the_same_names_to_fill_in() {
        let names = |text: &str| {
            let mut v: Vec<String> = text
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(n, _)| n.to_string()))
                .collect();
            v.sort();
            v
        };
        for (i, [key, en, rest @ ..]) in ROWS.iter().enumerate() {
            assert!(
                ROWS[..i].iter().all(|r| r[0] != *key),
                "{key} is there twice"
            );
            for text in rest {
                assert!(
                    !text.is_empty() && names(text) == names(en),
                    "{key}: {text}"
                );
            }
        }
    }

    #[test]
    fn fallbacks() {
        assert_eq!(s("ko", "resume"), "계속");
        assert_eq!(s("fr", "wf_done"), "Workflow done.");
        assert_eq!(s("en", "pill.stop"), "Stop");
        assert_eq!(
            sf("en", "wf_q", &[("name", "a"), ("n", "3")]),
            "Run workflow a? It has 3 steps. It still asks before steps that can pay, send or delete."
        );
    }
}
