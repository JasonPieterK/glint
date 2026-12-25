<p align="center"><img src="assets/glint.png" width="96" height="96" alt="Glint logo"></p>

<h1 align="center">Glint</h1>

<p align="center"><b>The open-source desktop agent for Windows</b><br>
Say or type a task. Glint reads the screen, points, clicks and types to do it on your PC.</p>

<p align="center">
  <a href="https://glint.360framed.com"><b>Website</b></a> &nbsp;|&nbsp;
  <a href="https://github.com/JasonPieterK/glint/releases/download/v0.1.0/Glint-0.1.0-win-x64-Setup.exe"><b>Download for Windows</b></a> &nbsp;|&nbsp;
  <a href="docs/commands.md">Commands</a> &nbsp;|&nbsp;
  <a href="https://glint.360framed.com/agents.html">For AI agents</a>
</p>

<p align="center">
  <img src="https://shieldcn.dev/badge/platform-Windows%2010%2F11-2563eb.svg" alt="Platform: Windows 10 and 11">
  <img src="https://shieldcn.dev/badge/built%20with-Rust-d97706.svg" alt="Built with Rust">
  <a href="LICENSE"><img src="https://shieldcn.dev/badge/license-MIT-7c3aed.svg" alt="License: MIT"></a>
  <img src="https://shieldcn.dev/badge/status-early-ca8a04.svg" alt="Status: early">
</p>

> **Version 0.1.0, early.** Glint can click the wrong control. Watch it work, and close private windows first.

## What you can say

| Say or type | What happens | AI model |
|---|---|---|
| `open notepad then type buy milk and bread` | Notepad opens and the text is typed | No |
| `turn on night light` | The Windows setting changes | No |
| `split chrome and word` | The two windows go next to each other | No |
| `set a timer for 25 minutes` | A timer starts | No |
| `summarize this page` | You get a summary of the front window | Yes |
| `fill in this form for Sam, 2 guests, Friday at 19:00` | The form is filled in, for you to read and send | Yes |

All commands: [docs/commands.md](docs/commands.md).

## How Glint works

- **See each step, and stop it.** A small bar at the top of the screen shows the current step and the last steps. Select Stop, or press `Esc` twice.
- **You approve the risky part.** Glint asks before risky actions, such as closing a program or typing a saved secret. You choose how much it asks in Settings. A shutdown or a force close always asks.
- **Type it, or say it.** `Ctrl+Space` opens the input. `Ctrl+Alt+Space` starts dictation, which runs on your PC.
- **Bring your own model.** Sign in with ChatGPT, use an API key, connect your own OpenAI-compatible server, or run a small model on your PC.

## Install

1. Download [the setup file](https://github.com/JasonPieterK/glint/releases/download/v0.1.0/Glint-0.1.0-win-x64-Setup.exe) (116 MB). You need Windows 10 or 11, 64-bit.
2. Open it. The installer is not signed, so Windows SmartScreen can show a warning. `SHA256SUMS` in the [release](https://github.com/JasonPieterK/glint/releases/latest) lets you check the file.
3. Press `Ctrl+Space` and type a task. Built-in commands work without an AI model. For other tasks, select a provider or the local model in Settings.

For the local model, also get the two model files that the release page names. Put them in the same folder as the setup file before you open it.

## Models

OpenAI (API key or ChatGPT sign-in), Google Gemini, OpenRouter, Vercel AI Gateway, DeepSeek, TrustedRouter, any OpenAI-compatible server, and Qwen3-VL 2B on your PC. Details: [docs/providers.md](docs/providers.md).

The local model is small and suits short tasks. Use a cloud model for long or unfamiliar ones.

## Where your data goes

With a **cloud model**, Glint sends data from your PC to the provider that you select. The app shows you what it sends and asks for your agreement before the first request:

- The text of your task, and your extra instructions from Settings
- Names and types of the controls in the active window
- Screenshots, when the model needs to see the screen
- Text from documents, web pages, a selection or the screen, when you ask Glint to use it
- Microphone audio and pictures of the screen, while live voice is on
- Your API key, and the names of your saved secrets, not their values

With the **local model**, tasks do not go to an AI provider.

- Password fields are blacked out in each picture that Glint sends or saves. Other private content on your screen can be visible, so close private windows first.
- If the local speech program does not start, Glint uses Windows speech, which can use Microsoft online speech recognition.
- Glint asks GitHub for a new version at most one time each day. You can turn that off.
- API keys are in Windows Credential Manager. Glint has no telemetry, no accounts and no server of its own.

Details: [privacy policy](PRIVACY.md) and [terms of use](TERMS.md).

## For AI agents

Another agent can run Glint with `glint-cli.exe`. It gives JSON, stable error codes and exit codes.

```powershell
& "$env:LOCALAPPDATA\Programs\Glint\glint-cli.exe" --json run "open display settings"
```

Read the reference as a [web page](https://glint.360framed.com/agents.html), as [plain text](https://glint.360framed.com/llms-full.txt) or [here](docs/for-agents.md).

## Build from source

You need Windows, a current Rust toolchain and [NSIS 3](https://nsis.sourceforge.io).

```powershell
powershell -ExecutionPolicy Bypass -File scripts\fetch-vendor.ps1
powershell -ExecutionPolicy Bypass -File scripts\fetch-redist.ps1
powershell -ExecutionPolicy Bypass -File scripts\build-installer.ps1
```

The first script downloads large speech and vision files. The installer appears in `dist\`. It is not code signed, so Windows SmartScreen can show a warning.

To run without the installer: `cargo run -p glint-app`.

## Layout

| Crate | Purpose |
|---|---|
| `glint-app` | Pill, settings, tray, setup |
| `glint-core` | Agent loop, built-in commands, safety rules |
| `glint-ai` | Model providers |
| `glint-win` | Windows input, capture and UI Automation |
| `glint-audio` | Microphone and speech |
| `glint-vision` | On-screen text and numbering |
| `glint-cli` | Command line and benchmark |
| `glint-update` | Update check |

## Credits and licence

Glint began as a Rust rewrite of Opensky (MIT). Released under the [MIT licence](LICENSE).

Icons are from [Hugeicons](https://hugeicons.com) and [LobeHub](https://github.com/lobehub/lobe-icons). Bundled third-party software keeps its own licences. See [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).

Glint is an independent open-source project. It is not affiliated with, endorsed by or sponsored by OpenAI, Google or any other provider. Names and logos belong to their owners.
