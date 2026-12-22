# Glint

Glint is a Windows desktop assistant written in Rust. It is a rewrite of Opensky (Electron). It shows a small floating pill at the top of the screen that reports what the assistant is doing: listening, thinking, replying, or asking for approval.

Status: the pill UI exists. Tray, hotkey, audio, AI and screen control are not built yet.

## Run

```
cargo run -p glint-app
```

Click the pill or press keys 1 to 6 to switch state (idle, listening, thinking, reply, approval, settings). Press Esc twice to hide it. Drag the logo to move it.

## Layout

Crates are in `crates/`: `glint-app` (the app), `glint-core`, `glint-ai`, `glint-win`, `glint-audio`, `glint-vision`, `glint-cli`. See `docs/` for the spec and decisions.

## Icons

UI icons are from the free [Hugeicons](https://hugeicons.com) set (MIT, see `assets/icons/LICENSE`). Run `powershell -File scripts/make-icons.ps1` after you change an SVG in `assets/`.
