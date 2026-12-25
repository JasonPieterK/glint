# Landing page

Goal: a visitor sees in one screen what Glint does, and can download it or read the source.
Approved: 2026-12-25. The folder is `site/`. Plain HTML, CSS and JavaScript, no build step.

## Look

The feel of tasteskill.dev, with our own code, text, pictures and colors. Do not copy its code, text, logo, pictures or sponsors.

- Page gradient, top to bottom: charcoal `#14120c`, brown `#4a2c08`, amber `#ffb020`, yellow `#ffd23f`, warm white `#fbf8ef`. Fine grain on it.
- Dark floating menu bar, 640 px wide, radius 16 px.
- Content width 1080 px. Reading width 880 px. White cards, radius 28 px, with an inset picture panel.
- Font: Onest (OFL), in the repository. Commands: JetBrains Mono (OFL).
- Text on yellow and amber is `#111111`. Yellow text only on charcoal.

## Sections

1. Hero: "The open-source desktop agent for Windows". Buttons: "Download for Windows", "View source".
2. Live demo of the pill on a desktop. Tabs: Open an app, Change a setting, Fill a form, Ask first.
3. How Glint works: steps and Stop, approvals, speak or type, choice of model.
4. Where your data goes: one task, the local path and the cloud path.
5. Local mode: a dark card with an amber glow.
6. Install: three steps, what you need, the unsigned installer warning.
7. Common questions.
8. "Try saying": large text that changes between real commands.
9. Footer: links, licence, privacy, terms, a large "Glint".

## Rules

- Each claim is in README.md, PRIVACY.md or docs/. No invented users, reviews, stars or numbers.
- The page says that Glint is early and can click the wrong control.
- Reduced motion: no movement. Each loop that is longer than 5 s has a pause button.
- It works from 320 px, by keyboard, with contrast 4.5:1 or more.

## Motion

Glint operates its own page. `site/motion.js` and `site/motion.css` hold all of it. Lenis (`site/assets/lenis.min.js`, MIT) makes the scroll smooth.

- First screen: the words rise, a scan line puts numbered boxes on the real controls, then the Glint pointer clicks the download button. No click is sent.
- The pointer goes with the reader and clicks one control in each section. The password field turns black on that click.
- The four cards are a deck: each one stays while the next slides over it. This needs a window wider than 900 px and higher than 640 px.
- Scroll drives these: the tilt of the demo, the words of "Where your data goes", the size of the local mode section, the install lines, the two rows of commands and the letters of "Glint".
- Only `transform`, `opacity` and `clip-path` move. Without JavaScript, or with reduced motion, the page is complete and still.

## Page for AI agents

`site/agents.html` and `site/llms-full.txt` come from `docs/for-agents.md`, `docs/commands.md` and `docs/errors.md`.
After a change in one of them, run `python scripts/build-agents-page.py`. Do not edit the two output files.
`site/llms.txt` is a short index, written by hand. The README repeats the text of the landing page: change both together.

## Hosting

Address: https://glint.360framed.com. cPanel, Git Version Control, branch `deploy-web`. That branch holds only `site/`.

1. Commit the change in `site/`.
2. Run `git subtree push --prefix=site origin deploy-web`. Never force-push it: cPanel can only fast-forward.
3. In cPanel, open Git Version Control, `glint`, Pull or Deploy.
4. Select "Update from Remote", then "Deploy HEAD Commit". `site/.cpanel.yml` copies the files.

A deploy does not delete old files from the server.

## Not done

- Analytics and translations.
