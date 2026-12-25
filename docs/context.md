# Glint context

## Background
- Glint is a voice and text AI agent that sees the screen, points, clicks, and types.
- Windows only. Native Rust. NSIS installer, taskbar button, autostart, uninstall.
- The pill is sized from its content, so its text never clips.

## Risks
- Scope. A full build with a pure-Rust UI takes months. Mitigation: vertical slices. Pill and one provider first.
- egui transparent borderless windows with per-pixel alpha can flicker on Windows 11. Mitigation: prototype first. Fallback is raw `winit` with `wgpu` or `tiny-skia`.
- Codex ChatGPT sign-in needs the Codex app-server binary and Node. Mitigation: run it as a child process. If blocked, defer it.
- Model names (gpt-6.1-terra, gemini-4-neon, and others) cannot be verified. Make them config values.
