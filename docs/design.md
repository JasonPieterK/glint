# Glint design system

Source: MEDIAGRAB (`crates/app/ui/theme.slint`, `docs/design/animation.md`). Change: yellow replaces blue.

## Color

| Token | Dark | Light |
|---|---|---|
| bg | #191919 | #ffffff |
| text | #e8e8e8 | #37352f |
| gray | #9b9b9b | #6f6e6b |
| muted | #979797 | #6d6d6b |
| line | #373737 | #e9e9e7 |
| hover | #2f2f2f | #f1f1ef |
| off (toggle track) | #676767 | #949189 |
| accent | #ffd23f | #ffd23f |
| accent hover | #e6b800 | #e6b800 |
| on accent | #111111 | #111111 |
| accent as text | #ffd23f | #855b03 |
| red | #ff7369 | #5d1715 |
| green | #4dab9a | #1c3829 |

Follow the Windows app theme (dark or light). No gradients. No glow. Neutral shadows only.

## Type and space

- Font: Segoe UI. Sizes: 12, 14, 18 (section title), 28 (page title). Weights 400, 500, 600.
- Spacing: 4, 8, 12, 16, 24, 32, 48.
- Radius: 4 (small), 6 (controls), 10 (cards, pill expanded). The rest pill is fully round.

## Components

- Settings window: left sidebar with an icon and label for each section, a marker that slides to the active item, content on the right in cards with 1 px line borders. Row = title, short help text, control on the right.
- Controls: segmented control for 2 to 4 choices, toggle for on/off, dropdown with logos for providers, 36 px high buttons and inputs, visible focus ring.
- Every button with an action has an icon. Icon-only buttons have a tooltip.
- Icons: Hugeicons (free stroke set), 1.5 px stroke, 18 px, tinted with the text color.

## Pill

- Rest: logo, state text, mic button, close button.
- Close button (Hugeicons `cancel-01`): hides the pill so the user can see the content behind it. Ctrl+Space or the tray icon shows it again. A running task continues and the tray shows it.
- Expanded: header row (logo, state, mic, close) is aligned on one baseline. Input and Send button share one row. 12 px padding.
- The pill can be dragged to another position.
- Header and body share a fixed width of 380 px while a task runs. A long step ends with an ellipsis in the header, and a tooltip shows the full text. A note wraps. Step text never moves the pill.
- A still voice icon marks an open microphone. The audio engines report no level, so nothing imitates one.

## Logo

One mark for all places: a yellow (#ffd23f) mouse cursor with two click ripples, outlined in #111111. No spark or star. Use it in the pill, tray, window icon, .ico, installer images and the overlay cursor (hot spot at 44% of the image).

## Motion

- ease-out `cubic-bezier(.23,1,.32,1)` for enter, exit, hover, press.
- ease-in-out `cubic-bezier(.77,0,.175,1)` for moves on screen.
- ease-drawer `cubic-bezier(.32,.72,0,1)` for the sidebar marker, segmented thumb and toast.
- Press scale 0.97, 100 ms each way. Durations 60 to 320 ms, except the pill spring.
- Pill size: one critically damped spring moves width, height and radius (mass 1). Grow k=420 c=41, shrink k=625 c=50. A new target keeps the velocity. The path does not depend on the frame rate.
- Pill content: the old content fades out in 80 ms. The new content fades in over 160 ms after 40 ms and rises 4 px with ease-out. It has its final width from the first frame, and a clip keeps the 12 px padding free on the left, right and bottom, so no content covers a corner. A button and the round Send button also fade with the part that is visible. Logo, mic, live and close do not fade. Old content takes no clicks. Text that streams into the same view does not fade.
- Keyboard rule: a key never waits for motion. Ctrl+Space keeps the size morph, and the text box has the focus and accepts text from its first frame.
- Pointer: ease-in-out, 160 to 280 ms by distance, 70 to 110 ms before a click. A higher speed setting shortens this to 60 ms at least. A lower one never goes past 280 and 110 ms. A new target keeps the velocity. The ring starts when the pointer arrives. On a click the pointer dips to 0.9 for 80 ms.
- Reduced motion: no movement, no scale, no pulse. The pill takes its new size at once and the content fades in 120 ms. Keep opacity and color changes.
- Repaint only while something changes. During a morph the overlay and the pill take turns, so neither stops the other.
