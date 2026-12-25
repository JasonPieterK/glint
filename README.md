<p align="center"><img src="assets/glint.png" width="96" height="96" alt="Glint logo"></p>

<h1 align="center">Glint</h1>

<p align="center"><b>Say or type a task. Glint does it on your Windows PC.</b><br>
An open-source desktop agent in Rust that reads the screen, points, clicks and types.</p>

<p align="center">
  <img src="https://shieldcn.dev/badge/platform-Windows%2010%2F11-2563eb.svg" alt="Platform: Windows 10 and 11">
  <img src="https://shieldcn.dev/badge/built%20with-Rust-d97706.svg" alt="Built with Rust">
  <a href="LICENSE"><img src="https://shieldcn.dev/badge/license-MIT-7c3aed.svg" alt="License: MIT"></a>
  <img src="https://shieldcn.dev/badge/status-early-ca8a04.svg" alt="Status: early">
</p>

> **Status:** early. It can click the wrong control. Watch it work, and close private windows first.

## What it does

- **Pill at the top of the screen:** shows the current step, the last steps and a Stop button.
- **Text or voice:** `Ctrl+Space` opens the input, `Ctrl+Alt+Space` starts dictation. Dictation runs on your PC.
- **Built-in commands:** open apps, Windows settings pages and folders with no AI model. See [docs/commands.md](docs/commands.md).
- **Your choice of model:** a ChatGPT sign-in, an API key or a local model.
- **Approvals:** Glint asks before risky actions. Press `Esc` twice to stop.

## Providers

ChatGPT (sign-in), OpenAI, Google Gemini, OpenRouter, Vercel AI Gateway, DeepSeek, TrustedRouter, any OpenAI-compatible server, and a local Qwen3-VL 2B model. Details: [docs/providers.md](docs/providers.md).

The local model is small. Use a cloud model for long or unfamiliar tasks.

## Privacy

- With a cloud provider, your task, the names of controls and screenshots go to that provider.
- Live voice also sends microphone audio and pictures of your screen to the provider while the session is on.
- Password fields are blacked out in screenshots. Other private content on the screen can be visible.
- Dictation runs on your PC. If the local speech program does not start, Glint uses Windows speech, which can use Microsoft online speech recognition.
- Glint asks GitHub for a new version at most one time each day. You can turn this off in Settings.
- API keys are stored in Windows Credential Manager. Glint has no telemetry.

Details: [privacy policy](PRIVACY.md) and [terms of use](TERMS.md).

## Install

1. Download `Glint-<version>-win-x64-Setup.exe` from the [newest release](https://github.com/JasonPieterK/glint/releases/latest).
2. Open it. The file is not code signed, so Windows SmartScreen can show a warning. `SHA256SUMS` in the release lets you check the file.
3. Press `Ctrl+Space` and type a task.

For the local model, also download the two model files that the release names. Put them in the same folder as the setup file before you open it.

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
