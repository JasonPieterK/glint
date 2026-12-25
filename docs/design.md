# Glint design system

Source: MEDIAGRAB (`crates/app/ui/theme.slint`, `docs/design/animation.md`). Change: yellow replaces blue.

## Color

| Token | Dark | Light |
|---|---|---|
| bg | #191919 | #ffffff |
| text | #e8e8e8 | #37352f |
| gray | #9b9b9b | #6f6e6b |
| muted | #979797 | #696967 |
| line | #373737 | #e9e9e7 |
| hover | #2f2f2f | #f1f1ef |
| off (control border, toggle track) | #7d7d7d | #827f77 |
| accent | #ffd23f | #ffd23f |
| on accent | #111111 | #111111 |
| accent as text | #ffd23f | #855b03 |
| red | #ff7369 | #b3261e |
| green | #4dab9a | #1d6b4a |
| track (progress bar) | #373737 | #37352f |

Follow the Windows app theme (dark or light). No glow. Neutral shadows only.

- Text has a contrast of 4.5:1 at least. A border or mark that carries meaning has 3:1 at least. A test in `theme.rs` computes both from the palette, for each theme and at the worst point of each gradient.
- `line` is for dividers and card outlines only, because they carry no meaning. A control uses `off` for its border. A mark on the page (sidebar marker, autonomous border, edge of a yellow button) uses `accent as text`, because yellow has no contrast on white.

### Gradients

Only these four places have a gradient. Each one has a purpose. All other parts stay flat.

| Token | Where | Purpose | Dark | Light |
|---|---|---|---|---|
| surface | Pill and cards, top to bottom | Depth | #262626 to #171717 | #ffffff to #f1f0ec |
| primary | Main button, top to bottom; progress bar, left to right | Shows the main action and the progress | #ffd23f to #ffb020 | same |
| header | Consent page header, left to right | Marks the one page about data | #453608 to #1c1b18 | #ffdf7a to #fff8e1 |

- Main button states: hover #ffe07a to #ffc24d, press #f0bd1f to #e89a0c.
- Use brand colors only: black, charcoal, yellow, amber. No gradient on text.
- `theme::gradient` paints each one. The graphics card blends two pixels of a texture, so there are no steps, and the corners are smooth at each radius.
- With Windows high contrast, both stops are equal and the surfaces are flat.

## Type and space

- Font: Segoe UI. Sizes: 12, 14, 18 (section title), 28 (page title). Weights 400, 500, 600.
- Spacing: 4, 8, 12, 16, 24, 32, 48.
- Radius: 4 (small), 6 (controls), 10 (cards, pill expanded). The rest pill is fully round.

## Components

- Settings window: left sidebar with an icon and label for each section, a marker that slides to the active item, content on the right in cards with 1 px line borders. Row = title, short help text, control on the right.
- Controls: segmented control for 2 to 4 choices, toggle for on/off, dropdown with logos for providers, 36 px high buttons and inputs, visible focus ring.
- One main button for each view. A question has its main button on "Allow", but the focus starts on "Do not allow".
- A note in Settings has an icon and a color: clock and gray while it waits, check and green for success, warning and red for an error.
- A delete asks in the same place where the user clicked. The focus starts on "Cancel". Close asks when there are unsaved edits.
- A toggle takes clicks in a height of 36 px.
- Every button with an action has an icon. Icon-only buttons have a tooltip.
- Icons: Hugeicons (free stroke set), 1.5 px stroke, 18 px, tinted with the text color.

## Consent page

- It opens before the first request to a cloud service, in Settings and in setup. Until the user agrees, Glint sends nothing to that service, not even the early connection.
- It names the service and what leaves the computer. It says that local mode sends nothing. For Gemini it also gives the age limit and the free tier conditions.
- Glint saves one consent for each provider. A custom address needs its own. A model on this PC or on the local network needs none.
- The Provider page has a row that opens the page again. "Do not agree" removes an earlier consent.

## Text

All text of the pill and Settings is in `strings.rs`, one row for each text with all languages. Do not write a text in the code of a view. No file paths of the developer, placeholder names or test results in the UI.

## Pill

- Rest: logo, state text, voice, mic, settings and close button. The settings button is there in every state.
- Close button (Hugeicons `cancel-01`): minimizes the pill so the user can see the content behind it. Ctrl+Space or the taskbar button shows it again. A running task continues. Glint has no tray icon.
- Expanded: header row (logo, state, voice, mic, settings, close) is aligned on one baseline. Input and Send button share one row. 12 px padding.
- The pill can be dragged to another position.
- Header and body share a fixed width of 380 px while a task runs. A long step ends with an ellipsis in the header, and a tooltip shows the full text. A note wraps. Step text never moves the pill.
- The voice transcript follows the newest line only while the user is at the bottom.
- A still voice icon marks an open microphone. The audio engines report no level, so nothing imitates one.

## Logo

One mark for all places: a yellow (#ffd23f) mouse cursor with two click ripples, outlined in #111111. No spark or star. Use it in the pill, taskbar, window icon, .ico, installer images and the overlay cursor (hot spot at 44% of the image).

## Motion

- ease-out `cubic-bezier(.23,1,.32,1)` for enter, exit, hover, press.
- ease-in-out `cubic-bezier(.77,0,.175,1)` for moves on screen.
- ease-drawer `cubic-bezier(.32,.72,0,1)` for the sidebar marker, segmented thumb and toast.
- Press scale 0.97, about 150 ms each way. A press and a toggle slow down toward the end and turn back from where they are. The toggle color moves with its thumb. Durations 60 to 320 ms, except the pill spring.
- Pill size: one critically damped spring moves width, height and radius (mass 1). Grow k=420 c=41, shrink k=625 c=50. A new target keeps the velocity. The path does not depend on the frame rate.
- Pill content: the old content fades out in 80 ms. The new content fades in over 160 ms after 40 ms and rises 4 px with ease-out. It has its final width from the first frame, and a clip keeps the 12 px padding free on the left, right and bottom, so no content covers a corner. A button and the round Send button also fade with the part that is visible. Logo, mic, live and close do not fade. Old content takes no clicks. Text that streams into the same view does not fade.
- Keyboard rule: a key never waits for motion. Ctrl+Space keeps the size morph, and the text box has the focus and accepts text from its first frame.
- Pointer: ease-in-out, 160 to 280 ms by distance, 70 to 110 ms before a click. A higher speed setting shortens this to 60 ms at least. A lower one never goes past 280 and 110 ms. A new target keeps the velocity. The ring starts when the pointer arrives. On a click the pointer dips to 0.9 for 80 ms.
- Reduced motion: no movement, no scale, no pulse. The pill takes its new size at once and the content fades in 120 ms. Keep opacity and color changes.
- Repaint only while something changes. During a morph the overlay and the pill take turns, so neither stops the other. While only the pointer moves, the busy pill gets a frame about each 50 ms, and the pointer gets the rest.
