# Glint context

## Background
- Source: https://github.com/JasonPieterK/opensky (fork of saadkamal/opensky, v0.9.9, MIT). Electron and plain JS.
- Opensky is an open-source alternative to ChatGPT "Skydive". It is a voice and text AI agent that sees the screen, points, clicks, and types.
- Goal: a new app named Glint. Windows only. Native Rust. Same look as the original pill. It acts like a real Windows app: NSIS installer, tray, autostart, uninstall.
- Bug report: the pill shows "Th..." and the text is clipped. Cause is in `docs/audit.md`. Glint fixes this by sizing the pill from its content.
- Local folder: `C:\Users\jason\Desktop\AI CODES\JASON\!!PROJECTS\glint`. The Opensky source lives in `reference/opensky` as plain files.

## Risks
- Scope. A full port with a pure-Rust UI takes months. Mitigation: vertical slices. Pill and one provider first.
- egui transparent borderless windows with per-pixel alpha can flicker on Windows 11. Mitigation: prototype first. Fallback is raw `winit` with `wgpu` or `tiny-skia`.
- Codex ChatGPT sign-in needs the Codex app-server binary and Node. Mitigation: run it as a child process. If blocked, defer it.
- Model names in the original (gpt-6.1-terra, gemini-4-neon, and others) cannot be verified. Make them config values.
- With no Mac or Linux, the upstream tests for those systems give no cross-check.
