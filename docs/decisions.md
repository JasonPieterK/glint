# Glint decisions

## Key decisions
| Decision | Choice | Why |
|---|---|---|
| Language | Rust (stable, 2024 edition) | User request. |
| UI | Pure Rust, `egui` through `eframe` | MIT/Apache license fits an MIT project. Slint needs GPLv3 or a royalty-free terms agreement. Custom painting gives the pill animation. |
| UI fidelity | Redraw the look from `design/tokens.json` (gradient #22365f to #101c3a, radius 22, 1px line #ffffff1f, motion 200/400/700 ms, ease cubic-bezier(.2,.8,.2,1)) | Pure Rust cannot reuse HTML and CSS. A close match, not pixel-identical. |
| Windows API | `windows` crate (SendInput, UI Automation, GDI/DXGI capture, hotkey, layered windows) | Official bindings for every system call. |
| Screen capture | Windows Graphics Capture or DXGI through `windows-capture` | Fast. No ffmpeg. |
| Audio | `cpal` capture. Local `whisper-server.exe` child process. Dictation uses it first; Windows speech is the fallback | Whisper is offline. The installer has the CPU server and the base model. A source build can use large-v3-turbo on CUDA, which is more accurate. |
| Network and AI | `tokio`, `reqwest`, `tokio-tungstenite` | Realtime and Live WebSockets. |
| Secrets | Windows Credential Manager (`keyring`) or DPAPI | Encrypted by Windows for this user. |
| OCR | `tesseract` or `ocrs` crate | Reads text on screen. |
| Installer | NSIS, built by `cargo-packager` or a `makensis` script. Per-user install, Start Menu shortcut, uninstaller, autostart toggle | User request. |
| Updates | Check GitHub Releases of `JasonPieterK/glint`, opt-out | Releases live in the project repository. |
| Providers v1 | All | User choice. Built in phases. |

## Architecture (Cargo workspace)
```
glint/
  Cargo.toml (workspace)
  crates/
    glint-app      # eframe app, windows, pill, settings, review, setup, tray
    glint-core     # state machine, commands, safety levels, workflows, config
    glint-ai       # providers: openai, gemini(+live), realtime, openrouter, vercel, deepseek, trustedrouter, codex, custom, local
    glint-win      # input (SendInput), UI Automation tree, window list, capture, hotkey, DPI
    glint-audio    # cpal capture, whisper child process, VAD
    glint-vision   # OCR, pointing match, label and number badges
    glint-cli
  installer/       # NSIS script, icons
  docs/
```
## Open placeholders
- REPLACE_ME_GITHUB_OWNER_REPO: updater URL. Default JasonPieterK/glint.
- REPLACE_ME_CODE_SIGNING_CERT: the installer stays unsigned until a cert exists.
- REPLACE_ME_APP_ID: app id. Default app.glint.desktop.
- API keys only through settings. None in the repo.
