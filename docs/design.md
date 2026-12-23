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

## Logo

One mark for all places: a yellow (#ffd23f) mouse cursor with two click ripples, outlined in #111111. No spark or star. Use it in the pill, tray, window icon, .ico, installer images and the overlay cursor (hot spot at 44% of the image).

## Motion

- ease-out `cubic-bezier(.23,1,.32,1)` for enter, exit, hover, press.
- ease-in-out `cubic-bezier(.77,0,.175,1)` for moves on screen.
- ease-drawer `cubic-bezier(.32,.72,0,1)` for the sidebar marker, segmented thumb and toast.
- Press scale 0.97. Durations 90 to 320 ms. No animation on keyboard actions.
- Reduced motion: no movement and no scale. Keep opacity and color changes.
