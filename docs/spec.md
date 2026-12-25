# Glint spec

Glint is a Windows-only AI desktop agent written in Rust.

## Features
1. Floating bar, top center. Hotkey Ctrl+Space. Taskbar button, no tray icon. Esc twice hides. Drag to move.
2. Voice or text control of the desktop: open apps, point, click, scroll, type.
3. Live conversation. Gemini Live and OpenAI Realtime stream the mic and the screen.
4. Local speech-to-text (Whisper server). Local vision model (Qwen3-VL 2B through llama-server).
5. Providers: ChatGPT sign-in (Codex), OpenAI, Gemini, OpenRouter, Vercel AI Gateway, DeepSeek, TrustedRouter, custom OpenAI-compatible (Ollama, LM Studio, vLLM, Azure), fully local.
6. Local commands that need no AI: scroll, screenshot, open, label, click N, show numbers, expect selected, open a browser URL, record the screen.
7. Pointing and clicking. Read the active window UI tree first (UI Automation). Click without moving the mouse where possible. Number badges. OCR confirm.
8. Safety. Ask before send, buy, delete, move, record. Stop button, spoken "Stop", Esc. Typing pauses an action. Review window for approvals.
9. Screen share: pick a display, one-window mode, zoom close-up, screen recording to webm or mp4.
10. Separate browser window. Saved and replayable workflows.
11. Setup and practice flow. Settings. Open at login. Daily update check (opt-out). UI languages: en, ko, zh-Hans, zh-Hant.
12. CLI (`glint-cli`). Diagnostics. API keys stored encrypted.

## Non-goals
- No macOS or Linux build.
- No store listing. No marketing.

## Dynamic Island pill
- Rest: a small pill sized to its content (logo, state label, mic). Minimum about 140x36. Text never clips. Width equals measured text plus padding, clamped to the display width.
- States grow with one spring (see Motion in design.md) to: listening (voice icon), thinking (dots and step text), reply (card with max height, then scroll), approval (confirm buttons), settings.
- Long text wraps inside the expanded card. The rest pill never truncates. The header of a running task has a fixed width and ends a long step with an ellipsis. The pill shrinks when idle.
- Ctrl+Space keeps the size morph. The text box accepts text at once.
- Window: borderless, transparent, always on top, no taskbar entry, top-center anchor, per-monitor v2 DPI aware. The OS window keeps its size during a morph, and the pill is painted in its center. The window grows only before a morph to a target that does not fit. A window region passes clicks in the empty part to the window below.
- Overlay: a second full-display transparent click-through window (WS_EX_TRANSPARENT and WS_EX_LAYERED). It is hidden from capture (WDA_EXCLUDEFROMCAPTURE). It shows pointer, labels, badges. Each item uses the scale of its own monitor. It repaints only while something changes.
- Reduced motion: the size changes at once, the content fades in 120 ms, nothing pulses. High contrast: Windows system colors.
