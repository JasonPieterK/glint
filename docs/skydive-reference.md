# ChatGPT Skydive reference

Research date: 2026-12-21. Skydive exists. This file separates sourced facts from guesses.

## Sources

| ID | Source | Type | Notes |
|---|---|---|---|
| S1 | [OpenAI announcement](https://openai.com/index/meet-skydive/) | Primary | Fetched. Has a 2026-12-18 update about Windows. |
| S2 | [ChatGPT help page](https://learn.chatgpt.com/docs/features/skydive) | Primary | Fetched. Setup, hotkeys, settings, interruption. |
| S3 | [DataCamp article](https://www.datacamp.com/blog/openai-skydive) | Secondary | Author says no hands-on use. Quotes OpenAI numbers. |
| S4 | [Captain Compliance](https://captaincompliance.com/news/openai-skydive-voice-computer-use-agent/) | Secondary | Privacy, permissions, admin controls. |
| S5 | [Opensky README](https://github.com/JasonPieterK/opensky) (local copy: `reference/opensky/README.md`) | Secondary | Comparison table. Says Skydive needs macOS 26. Older than S1 update. |
| S6 | [Every vibe check](https://every.to/vibe-check/vibe-check-open-ai-skydive), [TechRadar](https://www.techradar.com/ai-platforms-assistants/chatgpt/i-gave-chatgpt-skydive-control-of-my-mac-and-used-photoshop-without-touching-my-keyboard-it-was-as-wild-as-it-sounds) | Hands-on reviews | Only the intro was readable (paywall or truncation). No hands-on detail used. |

Rule: S1 and S2 are OpenAI pages. Speed and safety numbers are OpenAI claims from internal tests. No independent test was found. Several other web results looked like AI-written blogs. They are not used.

Conflicts between sources:
- Platform: S5 and S3 say Mac only. S1 and S2 say Windows 10 build 19041 or later is supported (S1 update dated 2026-12-18). Use S1 and S2. Windows rollout may reach accounts later (S2).
- Hotkey: S2 says Windows default is Ctrl+Shift+Space. A search summary said Ctrl+Space on Mac. The Mac shortcut is changeable (S2). S3 says Command+D switches voice and typing (unverified beyond S3).
- Stop on mouse move: S1 says moving the mouse takes control. S2 says the same. S3 and S4 say some actions may continue. Treat Stop and double Esc as the only sure stop.

## What it is

- A voice and text agent in the ChatGPT desktop app. It controls the desktop across apps (S2).
- In voice mode it gets live video of the whole desktop and the microphone audio (S1, S2).
- It can click, type, scroll while the user still talks (S2). It may start acting before the user finishes a sentence (S4).
- It can draw, circle, annotate and show text on the screen (S1, S2).
- Built on the GPT-6 family. The system card appendix names GPT-6.1 Terra (S1, S3).
- Release: 2026-12-14 on Mac (S1, S3, S4). Windows added 2026-12-18 (S1).
- Access: ChatGPT Pro 100, 200, 500 outside the EEA, UK and Switzerland. Business Premium seats everywhere. Not on Free, Go, Plus or Business Standard (S1, S2, S3, S4).
- Usage: draws from the ChatGPT and Codex limit. Weekly hours if all use goes to Skydive: Pro 100 5 h, Pro 200 10 h, Pro 500 Default 25 h, Pro 500 Fastest 2.7 h, Business Premium 5 h (S1).
- Background listening counts toward usage, even in silence (S2, S4).
- Fastest speed tier is only on Pro 500 at extra cost (S1).

## Feature list

Glint column uses `docs/spec.md` and the crates as they exist on 2026-12-21. "Partial" means code or a stub exists but I did not confirm a full end to end path. I did not run Glint.

| Feature | What Skydive does | Source | Glint has it |
|---|---|---|---|
| Launch from a hotkey | Reopens from a shortcut. Windows default Ctrl+Shift+Space. Changeable in Settings. | S2 | Partial. `glint-win/hotkey.rs` and `bind_hotkey` in `glint-app` exist. Spec default is Ctrl+Space. |
| Launch from tray or taskbar icon | Taskbar icon on Windows. Right click for Settings. | S2 | Partial. `make_tray` exists in `glint-app`. |
| Small pill at top center | Opens a small panel at top center of the screen. | S3 (attributed to OpenAI) | Yes. Pill window in `glint-app`, top center per spec. |
| Live screen video | Continuous video of the whole desktop, also while it acts. | S1, S2 | No. Glint captures screenshots (`glint-win/capture.rs`). `glint-ai/live.rs` streams to live APIs. Frame rate and wiring unverified. |
| Voice input straight to model | Audio goes to the model as audio tokens. No transcript step. | S1 | Partial. `live.rs` targets Gemini Live and OpenAI Realtime. Local Whisper in `glint-audio` is the default path. |
| Text input | Type any time. Switch between voice and text in one session. | S1, S2 | Partial. Pill has dictation. Text box and mode switch not confirmed. |
| Type follow ups while it works in other apps | Yes. Needs "Keep focus in Skydive" setting. | S2 | No. Not confirmed. |
| Click, type, scroll | Yes, across apps. | S1, S2 | Partial. `glint-win/input.rs` has click, scroll, type_text, key_press, move_to. |
| Own cursor, user mouse stays free | Own cursor with adjustable speed. Real mouse movement takes control back. | S1, S2 (cursor part also in search summary, unverified) | Partial. Spec says its own pointer and click-through overlay. `make_click_through` and `exclude_from_capture` exist. Overlay window not confirmed. |
| Mouse speed setting | Slow to as fast as possible. | S1, S2 | No. |
| Point, circle, draw, annotate | Overlays text, drawings and circles on screen. | S1, S2 | Partial. Badges and labels exist in `glint-vision/badges.rs`. No drawing. |
| Interrupt and steer mid action | Low latency. User can speak or type to steer. | S2 | Partial. `user_active_since` exists for takeover. Steering not confirmed. |
| Takeover by user input | Moving the mouse or typing in another app pauses it. It can resume when the user stops. Some actions may continue. | S1, S2, S3, S4 | Partial. `user_active_since` and `foreground_is_self` exist. Wiring unconfirmed. |
| Stop button | On screen Stop button cancels the action. | S1, S2 | No. Not confirmed in the pill. |
| Esc twice to stop | Two Esc presses within 1 second. On Windows outside the Skydive text box. | S1, S2 | No. Spec lists it. Not confirmed. |
| Spoken "Stop" | Not documented for Skydive. | unverified | No. Opensky has it with local Whisper (S5). |
| Review pause before risky steps | Pauses a few seconds before sending a message or permanently deleting files. | S1 | No. Spec lists an approval prompt. Not confirmed. |
| Real time safety monitor | Checks outputs and actions and can block or stop. Two tier probes then a reasoning monitor. | S1, S3 | No. Out of scope for a local app. |
| Model speed tiers | Default and Fastest. Applies at next stop. | S1, S2 | Partial. Providers are config values. No tier setting. |
| Custom instructions | User rules and preferences. | S2 | No. |
| Memory with reset | "Reset Skydive's memory". Contents not documented. | S2, S4 | No. |
| Settings page | Settings, Integrations, Skydive. | S2 | Partial. `config.rs` exists. No settings UI confirmed. |
| Microphone permission on first voice use | Typing needs no mic. | S2, S4 | Partial. `cpal` mic in `glint-audio/mic.rs`. |
| Screen recording permission prompt (Windows) | Prompts. Link to Windows Settings if off. | S2 | Not applicable. Windows capture needs no prompt in Glint. Unverified. |
| Multi app tasks | Works across apps. OSWorld 2.1 tasks about 2 min average. | S1 | Partial. `launch_app`, `list_windows`, `find_window` exist. |
| Browser use | No separate browser documented. Works in any app. | S2 | Partial. Spec lists a separate browser window. Not built. |
| Saved workflows | Not documented for Skydive. | unverified | No. Spec lists it. Opensky has it (S5). |
| Local no AI commands | Not documented for Skydive. | unverified | Partial. `glint-core/commands.rs` parses local commands. |
| Fully local mode | No. Uses OpenAI models only. | S5 | Partial. `glint-ai/local.rs` exists. |
| Drag | Not documented. | unverified | No drag function seen in `glint-win`. |

## UX details

Documented:
- Panel opens at the top center (S3).
- Mac: stop listening with the waveform control. Windows: Stop button (S2).
- Reopen from the taskbar icon or the shortcut (S2).
- On Windows the Esc double press must be outside the Skydive text box (S2). A draft in the text box can be cleared by Esc on Mac (search summary, unverified).
- Select the Skydive text box again to resume typing after switching apps (S2).
- Mouse speed is a setting (S1, S2).
- Model speed change applies the next time you stop Skydive (S2).
- Usage notices appear at 10 to 40 percent of the allowance. Skydive pauses past 50 percent (S3, from OpenAI per the article, unverified).

Not found: pill size, animation curves, state colors, sound cues, exact pause length ("a few seconds" only). Do not invent them. Glint uses its own spec (140x36 minimum, 400 ms ease-out) from `docs/spec.md`.

## Speed targets

All numbers are OpenAI claims from internal tests (S1, S3). No independent test.

| Metric | Value | Source |
|---|---|---|
| Versus existing ChatGPT computer use | "over 10x faster" | S1 |
| Response time, Default tier | 17x faster | S1 |
| Response time, Fastest tier | 26x faster | S1 |
| Baseline for the two lines above | GPT-6.1 Terra on Fast tier in existing computer use | S1 |
| OSWorld 2.1 average task time | about 2 min versus 11 min before ("over 5x") | S1 |
| Accuracy | "similar" to the old feature. No figure. | S1, S3 |
| Median human time on the same tasks | 1.6 hours | S1 |
| Review pause length | "a few seconds" | S1 |
| Esc double press window | 1 second | S1, S2 |
| Real world reports | One reviewer said a 15 minute session used 8 percent of the weekly allowance. Source is a search summary of PCWorld. Not read directly. | unverified |

Limit stated by OpenAI: speed is bounded by app and website response time. Some apps limit how fast users can operate them (S1).

Glint targets: see `docs/test-plan.md`. Time budgets there are Glint goals, not Skydive numbers.

## Safety model

Sourced:
- Real time checks on outputs and actions. They can block a response or stop an action (S1).
- User input has priority. Moving the mouse takes control (S1, S2).
- Review pause before sending a message or permanently deleting files (S1).
- Stop button and Esc twice (S1, S2).
- Permissions: Screen Recording and computer control (Accessibility on Mac). Microphone optional (S2, S4).
- Privacy: OpenAI says screen images, video and microphone audio are not saved, and Skydive data is not used for training. May keep a transcript, a text summary of the screen and an action record if a safety check flags a concern (S1, S4). Not independently verified.
- System card: 0 percent prohibited action completion in auto review tests (S3). 4,598 candidate jailbreaks from automated attackers, all critical ones assessed were mitigated (S3). Human red team: 31 findings (S4). Of 24 retested, 6 still reproduced, 2 partly, 16 did not (S3 says 6 of 24 reproduced, S4 gives the same split). OpenAI says results do not prove robustness against all attacks (S3).
- Prompt injection through on screen content is a named risk (S4).
- Admin: no documented workspace switch to disable it, no admin action log, no device management key (S4, with the caveat that absence from docs is not proof).

Glint model (from `docs/spec.md`): ask before send, buy, delete, move, record. Stop button, spoken Stop, Esc. Typing pauses an action. Review window for approvals. Not yet confirmed in the app.

## Known weaknesses

Sourced:
- Mouse move or typing may pause it, but some actions can continue (S3, S4).
- Speed is capped by the app or site (S1).
- Prompt injection and privacy leak findings in red teaming (S3, S4).
- Esc in the Skydive text box can clear a draft (search summary, unverified).
- Costly. Needs Pro or Business Premium. Idle listening spends allowance (S2, S3).
- Windows rollout may reach accounts later (S2).
- Accuracy not published (S3).

Not found: app by app failure lists, drag and drop quality, multi monitor behavior, high DPI behavior, games, admin windows (UAC), non English voice. All unverified.

## Open questions

1. Does Skydive move the real cursor or only draw its own? S1 and S2 say "its own cursor" and that mouse move takes control. Hands-on detail not read.
2. What is the frame rate of the live video? Not stated.
3. What does Skydive memory store and for how long? Not stated (S4).
4. Which apps work well or fail? No source readable.
5. Exact pause length and exact list of actions that trigger review. Only two examples given.
6. Does Skydive use UI Automation or pure pixels on Windows? Not stated.
7. How does Skydive handle UAC prompts and elevated windows? Not stated.
8. Windows hotkey conflict with Opensky default Ctrl+Space? Skydive Windows default is Ctrl+Shift+Space (S2). Glint should consider matching or letting the user choose.
9. Paywalled reviews (Every, TechRadar) may hold real failure data. Read them with a subscription.
