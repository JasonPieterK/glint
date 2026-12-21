# Glint audit of reference/opensky

Read-only audit by code reading. Nothing was run. Paths are relative to `reference/opensky`. Line numbers are from the cloned v0.9.9 tree after the deletions below.

## (a) Files deleted
- app/controls/linux.js
- app/controls/mac.js
- app/controls/window-mac.js
- app/gnome-portal.py
- app/gnome.js
- app/linux.js
- app/wayland.js
- packaging/entitlements.mac.plist
- packaging/omarchy/ (held opensky.lua)
- scripts/check-gnome.js
- scripts/check-linux-launch.js
- scripts/check-mac-launch.js
- scripts/check-mac-release.swift
- scripts/smoke-wayland.js
- scripts/verify-linux-launch.sh
- scripts/verify-mac.sh

Kept on purpose: `app/native.js`. It holds the Windows driver (`windows()`, line 125, user32.dll through koffi) and the macOS Quartz driver (`quartz()`, line 51). Line 14 sets `mac`. Line 269 picks the driver. Glint ports only `windows()`. `quartz()` is dead for Glint.

Not deleted, because the task named only files and scripts. These still hold mac or linux content:
- .github/ISSUE_TEMPLATE/bug-linux.yml, bug-macos.yml
- .github/workflows/linux-downloads.yml
- design/screens/linux-share.jpg, linux-voice.jpg, menu-mac.jpg
- docs/linux.md
- test/gnome-pointer.py, gnome.test.js, gtk-delivery.py, linux-controls.test.js, linux-launch.test.js, linux.test.js, mac-controls.test.js, mac-release-startup.test.js, mac-typing.test.js, wayland.test.js, x11-fields.py

Breakage after deletion (the reference tree no longer runs as-is, which is fine for a read-only source):
- app/controls/worker.js:4 `require("./mac")` (deleted).
- app/controls/platform.js:161 and :163 `require("./linux")` (deleted).
- app/headless/capture.js:8 `require("../linux")` (deleted).
- app/headless/cli.js:128 `require("../linux")` (deleted).
- app/main.js:20 `require("./linux")`, :139 `require("./gnome")`, :362 `require("./controls/window-mac")` (all deleted).
- scripts/verify-package.js:44 and :94 name packaging/omarchy and app/gnome-portal.py.
- package.json:81-82 name the deleted entitlements file. package.json:142 and :158 name gnome-portal.py and omarchy/opensky.lua.

## (b) Remaining files by area

### Shell, windows, bar
- app/main.js: Electron main process. Windows, IPC, action loop, tray, hotkey wiring, setup, updates (about 3400+ lines).
- app/bar.html, bar.css, bar.js: the pill UI and its sizing logic.
- app/bar-bounds.js: places the bar window, anchors top center, clamps size.
- app/ui.js, ui.css, tokens.css: small DOM builders, shared styles, design tokens.
- app/menu.html, menu.css, menu.js, menu-preload.js: the menu window.
- app/overlay.html, overlay.js, pointer.js, label.css, label.js, label-worker.js: transparent overlay, own pointer, number badges and label finder.
- app/preload.js, setup-preload.js: Electron preload bridges.
- app/visibility.js: show and hide logic for the bar.
- app/window-only.js: limit control to one chosen window.
- app/zoom.js: close-up crops for vision models.
- app/sky.js, wave.js: skyline art in setup and the voice ridge shape.
- app/hotkey.js: global shortcut parsing and labels.
- app/input-guard.js: pointer-mode and distance checks.
- app/permissions.js: OS permission prompts (macOS wording).
- app/helper.html, helper.js: drag tile for System Settings lists (macOS).

### Setup, settings, help
- app/setup.html, setup.css, setup.js, setup-window.js: first-run setup.
- app/coach.html, coach.js: practice tasks.
- app/settings.js, options.js: settings pages and their keys.
- app/examples.js, phrases.json: "Things you can say" drawings and phrases.
- app/i18n.js, languages.js: UI languages and the language list.
- app/trouble.js: error text and recovery steps.
- app/presence.js: which menu entries show now.
- app/updates.js: update check against GitHub Releases.
- app/login.js: open at login (win32, darwin, linux branches).
- app/diagnostics.js: Check my computer report.
- app/share.js: screen choice for the session.
- app/screen-sample.js: screen frame sampling.

### Commands and workflows
- app/commands.js: local no-AI commands and program names.
- app/complete.js: decides whether words are a whole built-in command.
- app/shortcuts.js: maps spoken phrases to actions.
- app/browser-commands.js: browser URL and tab commands.
- app/workflows.js, workflow-learning.js: saved and learned workflows.
- app/pointing.js: parses model pointing labels. Never turns a match into input.
- app/paste.js: paste through the clipboard and restore it.
- app/windows-apps.js: lists and launches Windows apps.
- app/native.js: user32 input driver through koffi (plus dead Quartz code).
- app/conversation.js: conversation state and corrections.

### Controls (action safety)
- app/controls/windows.js: Windows UI Automation through PowerShell and .NET.
- app/controls/platform.js: picks the control adapter per platform.
- app/controls/worker.js: runs accessibility calls off the UI thread (loads the mac adapter).
- app/controls/front.js: names the app that gets a key or click.
- app/controls/cost.js: decides if a mistake would cost something.
- app/controls/guard.js: stops a model from granting itself permission.
- app/controls/question.js, answer.js: approval wording and spoken answers.
- app/controls/detail.js, outcome.js, map.js, numbers.js: observation, result checks, click area compare, number selection.
- app/controls/review.html, review.css, review.js, review-preload.js, wave-view.js: the approval review window.

### Providers and AI
- app/ai.js, providers.js, connections.js, connector.js, codex.js: provider list, key check, Codex sign-in.
- app/openai.js, gemini.js, gemini-wire.js, openrouter.js, deepseek.js, trustedrouter.js, vercel.js: provider clients.
- app/chat-completions.js, chat-stream.js, gateway-url.js: OpenAI-compatible streaming and URL rules.
- app/realtime.js: OpenAI Realtime.
- app/local-services.js, local-vision.js, on-device.js, minicpm.js: local models and servers.
- app/audio.js, speech.js, whisper.js, download.js: mic blocks, speech, Whisper, pinned downloads.

### Headless CLI
- bin/opensky-cli.js: CLI entry.
- app/headless/approve.js, capture.js, cli.js, open.js, runner.js, target.js: Electron-free action loop for the CLI.

### Browser window
- app/browser/index.js, control.js: separate Chromium browser window and its control script.

### Packaging and scripts
- packaging/servers/parent.cmake, parent.cpp: whisper and llama server wrapper source.
- scripts/ (kept): assets.js, browser-fixture.js, browser-smoke.js, check-chatgpt.js, check-dependencies.js, check-gemini.js, check-languages.js, check-llama.js, check-local.js, check-lockfile.js, check-overlay-pixels.js, check-scroll.js, check-whisper.js, costs.js, covers.js, demo-previews.js, design-screens.js, design.js, desktop-bench*.js, figures.js, inventory-task.js, llama.js, native-build.js, pointing.js, post.js, report-task.js, results.js, run-window.js, screenshots.js, shopping-gif.js, smoke*.js, spoken-workflow.js, start.js, synthetic-speech.js, test-release.sh, test-windows-launch.ps1, verify-package.js, verify-programs.js, verify-sources.js, verify-windows.ps1, whisper.js, windows-*.js. Build, check, benchmark and smoke tools. The windows-* ones are the best reference for Windows input behavior.

### Tests, design, docs, root
- test/*.test.js: Node tests. Most for providers, controls, commands. windows-*.test.js cover Windows input and are the best parity checks.
- design/tokens.json, COMPONENTS.md, FLOWS.md, SCREENS.md, prototype.html, legacy.json, screens/: the design system. tokens.json drives Glint colors and motion.
- docs/: user docs and the website (index.html, site.css, site.js, many guides).
- assets/, demo/: icons, art, demo material.
- Root: AGENTS.md, CLAUDE.md, GEMINI.md, ANNOUNCEMENT.md, CONTRIBUTING.md, DESIGN.md, GOVERNANCE.md, PRODUCT.md, README.md, ROADMAP.md, SECURITY.md, LICENSE, package.json, package-lock.json.

## (c) Places that still branch on darwin, linux, or mac
Grep for `darwin`, `process.platform`, `mac`, `linux`, `wayland`, `gnome` in app/, bin/, package.json.

app/main.js
- 18-22 `waylandOnly`, `linux`, driver from linux.js
- 139 requires gnome
- 200 `if (!waylandOnly)` IPC register
- 206-211 `compositor`, `driver.hypr`, `driver.gnome`
- 215-216 `mac`, `windows` flags
- 242 `(mac ? "mac" : "win") + "-" + process.arch` (Whisper build folder)
- 245 `if (linux || ...) return`
- 313, 338 wayland branches
- 344, 348-374 mac and linux window identity and frame code (`window-mac`)
- 398, 402, 428-435 mac and linux screen and permission code
- 445, 452-453, 489 mac keepFront, gnome branches
- 559-564 process.platform and driver.gnome passed on
- 608, 683, 715-719, 748-755, 770-772, 785 wayland, gnome and linux in IPC data
- 1060-1097 mac permission actions and the Linux help link
- 1125-1153 gnome and mac permission flows
- 1178 `if (mac) bar.invalidateShadow()`
- 2623 Linux voiceGuide URL

app/bar.js
- 113, 124, 326, 434 `prefs?.wayland`

app/bar-bounds.js
- 100-103 `watchDisplays(screen, mac)` (mac-only layout check)

app/codex.js: 49 `win32`, 65 `darwin` (Homebrew PATH)
app/commands.js: 22 `win32` block, 167 `platform` argument
app/connector.js: 13-19 darwin build names, 34 `.exe`, 133, 144 platform-arch table
app/controls/cost.js: 166, 178, 199
app/controls/front.js: 5 `mac()`, 112, 129-133
app/controls/platform.js: 137-163 switch on darwin, win32, linux
app/controls/question.js: 41-47, 58, 128
app/controls/review-preload.js: 23
app/controls/review.js: 139-156 (`hasShadow: mac`), 142 key labels, 272
app/controls/worker.js: 4 `require("./mac")`
app/diagnostics.js: 15
app/headless/capture.js: 8, 171, 268 `mac()`, 424-431
app/headless/cli.js: 126-128
app/headless/open.js: 18, 21 `linuxFolder`, 36-46, 66-98
app/headless/runner.js: 39, 49, 192-197
app/hotkey.js: 7, 20, 25-29, 80-81, 98
app/input-guard.js: 3
app/login.js: 53, 68-77, 104, 138
package.json: `mac` build block (56-82), `dist:linux` (27), `verify:mac` (35), `linux` build block (140-158), `-linux-*` koffi excludes (94, 135)

Also: `app/native.js` 14, 51, 269 (Quartz driver), `app/permissions.js` and `app/helper.*` are macOS-only by purpose (not grep hits).

## (d) Cause of the clipped pill ("Th...")
Files: app/bar-bounds.js, app/bar.css, app/bar.js, plus main.js IPC.

1. The window starts and returns to a fixed rest size.
   - app/bar-bounds.js:2 `compact = { width: 240, height: 42 }`.
   - app/bar.css:8 `#bar { width: 240px }`.
   - app/bar.js:38 `size = { width: 240, height: 42 }`.
2. At 240 px the row has almost no room for text.
   - Logo: 28 px (bar.css:21-22). Gap 9 px (bar.css:13). Padding 6 px right, 7 px left (bar.css:15).
   - Wave canvas: fixed 104 px (bar.css:47-48), 56 px when `.heard` (bar.css:54).
   - Rec dot 9 px plus 2 px margins (bar.css:61-63). Gear 30 px when `.wide` (bar.css:79).
   - With logo, wave, gaps and padding, about 240 - 28 - 104 - 2*9 - 13 = 77 px stays for text. With the gear it is about 47 px. "Th..." is about that width.
3. Text cannot grow, it can only cut.
   - `#words` (bar.css:38-44) has `overflow: hidden; text-overflow: ellipsis; white-space: nowrap`. `#prompt` (bar.css:28-30) has `text-overflow: ellipsis`. So overflow shows as "Th...".
4. The width logic that should fix this has caps.
   - app/bar.js:42-55 `wantedWidth()` returns 240 in idle with no hint (line 45-46) and 190 for listening with no words (line 47). The 190 value is below the 240 CSS width, so it is only a window size, not a layout size.
   - For text it measures with a canvas at app/bar.js:49-53: `measureText(said || hint).width + extra`, `extra` is 180 (listening), `88 + carry` (paused), else 118. The result is clamped to 220..400 (bar.js:50-53).
   - Any text wider than 400 - 118 = 282 px (working) or 400 - 180 = 220 px (listening) is cut. Measuring uses the input's font (bar.js:49) but `#words` has `letter-spacing: -0.01em` (bar.css:40), so the measure is slightly off.
   - app/bar-bounds.js:26-27 clamps the window to 180..min(area width, 480) wide, and at least 42 high.
5. Race between CSS width and window size.
   - `fit()` (bar.js:63-71) sets `panel.style.width` at once, then sends `resize` over IPC (main.js:2628) and `main.js:1173-1178` calls `bar.setBounds`. CSS also animates `width` for the motion-move time (bar.css:7). The window is transparent and "must never be larger than what is drawn" (bar.js:36), so the grow step and the 430 ms shrink step (bar.js:70) can leave the window narrower than the pill for a frame. At fractional DPI Electron may report a larger size (bar-bounds.js:9).

Sizes that clip: any rest state at 240 px with a visible wave (104 px) plus gear, any text over about 77 px in rest/idle, text over 282 px in working mode, text over 220 px in listening mode, and any text at 400 px width or more. Glint fix: measure text with real font metrics, no fixed wave width at rest, grow the window with the content, wrap in the expanded card.

## (e) Features that look broken or unfinished (code only, nothing run)
1. Reference tree dangling requires after the deletions. See section (a). Expected for a read-only reference.
2. Update check, help and voice links still point to saadkamal/opensky: app/updates.js:4, app/main.js:1097, app/main.js:2623.
3. app/native.js `quartz()` and Quartz key tables (lines 51-124 area) are dead code on Windows.
4. Windows UI Automation runs through PowerShell and .NET (app/controls/windows.js:1 comment, spawn at :464 and :640). This is slow to start and fragile. Glint replaces it with the `windows` crate.
5. app/controls/worker.js:4 loads the mac adapter unconditionally. It is mac-only code that was never guarded for Windows.
6. ROADMAP.md:33 says a Windows 11 result with Smart App Control on is still missing, and :37 and :44 list open Windows launch and Chrome-off-PATH checks. Windows launch is not fully verified upstream.
7. Windows native input is held together with many fixture scripts and tests (windows-arrows, windows-wheel, windows-typing, windows-extended-keys, windows-handover). Releases 0.9.2 and 0.9.8 in ROADMAP.md fix missed arrow keys and false pauses on Windows. Expect edge cases in focus and key handling.
8. Model names and endpoints in the provider files cannot be checked offline. Treat them as config.
9. Local model builds need `vendor/whisper` and `vendor/llama` made by scripts/whisper.js and scripts/llama.js. Those folders are not in the repo.
10. Linux and macOS test files remain and fail without their deleted sources (list in section (a)).

Limits of this audit: no run, no profiler, no test result. Items 4 to 9 are risks from reading, not confirmed bugs.
