# What you can say

These commands run on the PC. They use no AI model.

## Open an app

`open <name>` or `buka <name>`. The name is any Start menu entry. Case and spaces do not matter.
Glint tries the exact name, then the start of a name, then whole words in a name.
If more than one app fits, Glint lists the names. Uninstall, repair and reset entries are never opened.

## Settings pages

`open <topic> settings`, `open settings <topic>`, `<topic> settings`, `buka pengaturan <topic>`.
Examples of topics: display, sound, bluetooth, wifi, vpn, battery, storage, default apps, taskbar,
mouse, printers, language, microphone, windows update, about.
Indonesian: layar, suara, jaringan, baterai, penyimpanan, warna, tema, bahasa, mikrofon, privasi, tentang.
The full list is in `crates/glint-core/src/catalog.rs`.

## Tools and folders

Say `open` or `buka` first: task manager, control panel, device manager, disk management, services,
command prompt, powershell, run, windows update, downloads, documents, pictures, desktop, this PC,
recycle bin. Indonesian: pengelola tugas, panel kontrol, pengelola perangkat, unduhan, dokumen,
gambar, tempat sampah.

`show desktop` (`tampilkan desktop`) and `task view` (`buka tampilan tugas`) press the Windows shortcut.

## Type text

`type <text>` or `ketik <text>` types the text into the front window. Glint does not press Enter.

- The text stays as you write it. Glint does not read it as a command.
- Without quotes, the text is the rest of the line. `open notepad then type salt and pepper` types `salt and pepper`.
- With quotes, more commands can follow: `type "hello" then copy`.
- `{{secret:NAME}}` types a saved secret. Glint asks first, and the log shows only the name.
- In a terminal, a code editor with a terminal, or the Run box, Glint asks for approval first, unless approval is off.
- A line break or a tab in the text sends the line to the AI model.

## Scroll

`scroll up`, `scroll down`, `scroll left`, `scroll right`, with an optional count from 1 to 50.
`scroll top` and `scroll bottom` (also `scroll to the top`, `gulir ke paling atas`, `gulir ke paling bawah`) turn the mouse wheel 5000 notches.
Glint moves the pointer to the center of the front window first. It does not move the text cursor.
A very long page can need a second command.

## Not included

Glint does not shut down, restart, sign out, empty the recycle bin or uninstall with these commands.

## Joined commands

Join 2 to 4 commands with `and`, `then`, `and then`, `lalu`, `terus`, `kemudian`, `dan` or a comma. Example: `open chrome and search for apple.com`.

- Each part must be a command from this page. If one part is not, the whole line goes to the AI model.
- Glint waits until the opened window is in front. It stops at the first failure.
- Glint asks for approval for each step that needs it.

## Typos

A name with one typo opens the match only when one match exists. Glint never opens an uninstaller.

## Dictation hotkey

If another program uses the dictation hotkey, Glint tries `ctrl+alt+d`, `ctrl+alt+m`, then `ctrl+alt+shift+space`. The pill shows the key in use.
