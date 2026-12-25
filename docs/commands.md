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

## Files

Glint looks only in Desktop, Documents, Downloads, Pictures, Music and Videos. It never deletes or replaces a file.

- `find file <name>` (`cari file <name>`) lists up to 5 matches.
- `open last download` (`buka unduhan terakhir`). Glint asks first if the file type can run code or is not a known document type.
- `new folder <name>`, `new folder <name> in documents` (`buat folder <name> di dokumen`). The default place is the Desktop.
- `zip folder <name>` (`kompres folder <name>`) makes `<name>.zip` next to the folder.

## Write with the AI model

- `make a new notepad, write a paragraph about photosynthesis, then save it as photosintesis on desktop`
- `buat notepad baru tulis paragraf tentang fotosintesis lalu simpan dengan nama fotosintesis di desktop`
- `write a short poem about rain in notepad` opens an unsaved draft. `save it as <name>` keeps the last written text.

The model gets the topic only and returns plain text. Glint writes the `.txt` file (Desktop, Documents or Downloads; Desktop when you name none) and opens it in Notepad. It never replaces a file: a taken name gets ` (2)`. A request with more steps goes to the AI agent.

## Selection and screen

- `fix grammar` (`perbaiki tata bahasa`) replaces the selected text and puts the clipboard text back.
- `draft a polite reply to the message on screen` (`buatkan balasan sopan`) shows a draft. Glint never sends it.
- `explain the error on screen` (`jelaskan error di layar`) explains the error.
- `make 10 quiz questions from <file>` (`buat 10 soal dari file <file>`) reads a .txt, .md, .csv, .docx or .pdf file and saves the quiz in Documents.
- `read the text on screen and save it` (`baca teks di layar`), `read text in picture <name> and save it as <name>`.
- `screenshot this window and save as <name>.png` (`screenshot jendela ini simpan sebagai <name>`). The default place is the Desktop. Password fields are black.

Text recognition runs on the PC. Before screen, selection or file text goes to a cloud model, Glint asks. No file is replaced.

## Timers and notes

- `remind me in 5 minutes to <text>`, `remind me to <text> in 2 hours`, `ingatkan saya dalam 10 menit untuk <text>`.
- `timer 30 seconds`, `set a timer for 25 minutes`, `pasang timer 5 menit`. The longest timer is 24 hours.
- A timer ends if you quit Glint.
- `quick note <text>`, `note <text>`, `catat <text>` adds a line to `Documents\Glint notes.txt`.
- `show clipboard` (`tampilkan clipboard`) shows the text in the pill. Glint does not log it or send it to a model.

## Browser tabs

The browser must be in front.

- `reopen tab`, `switch tab`, `tab 3`, `duplicate tab`, `pin tab`, `unpin tab`. Use `new tab` and `close tab` as before.
- `zoom in`, `zoom out`, `reset zoom`.
- `save page` or `download page`, `bookmark this page`, `show history`, `browser downloads`.
- `private window` (`jendela privat`).

Named site sets:

- `save school tabs classroom.google.com github.com`
- `open my school tabs` (`buka tab school`)

## Clipboard and selected text

- `paste as plain text` (`tempel teks biasa`). The clipboard then holds plain text only.
- `uppercase selection` (`huruf besar`), `lowercase selection` (`huruf kecil`).
- `count words` (`hitung kata`), `save selection` (`catat pilihan`).
- `copy last answer` (`salin jawaban terakhir`).
- `translate selection to <language>` (`terjemahkan pilihan ke <bahasa>`). This command uses the AI model. Glint always asks before it sends text to a cloud model.

These commands do not work in a terminal or a code editor. If the clipboard held an image or files, a command that copies the selection replaces them.

## Routines

- `when I say study time do open my school tabs and set a timer for 25 minutes`
- `kalau saya bilang <name> lakukan <step> lalu <step>`
- `list routines`, `delete routine <name>`.

A routine holds 1 to 8 commands from this page. A routine cannot hold a task for the AI model. Glint saves routines and site sets in `config.json`. A step that needs approval still asks.

## Not included

Glint does not uninstall with these commands. Shut down, restart, sign out, sleep and empty recycle bin always ask first.

## Joined commands

Join 2 to 4 commands with `and`, `then`, `and then`, `lalu`, `terus`, `kemudian`, `dan` or a comma. Example: `open chrome and search for apple.com`.

- Each part must be a command from this page. If one part is not, the whole line goes to the AI model.
- Glint waits until the opened window is in front. It stops at the first failure.
- Glint asks for approval for each step that needs it.

## Typos

A name with one typo opens the match only when one match exists. Glint never opens an uninstaller.

## Dictation hotkey

If another program uses the dictation hotkey, Glint tries `ctrl+alt+d`, `ctrl+alt+m`, then `ctrl+alt+shift+space`. The pill shows the key in use.

## Live mode

Press `ctrl+alt+l`, or use the voice button on the pill. The microphone stays open.
A pause of 0.6 s ends an utterance, and Glint runs it as a command. A new utterance waits for the running task.
Say "stop", "berhenti" or "cancel" to stop the task. Mute stops listening only. Press Esc twice to stop all.
Live mode asks for approval like typed commands do. With Autonomous mode on, it still asks before a payment, a saved secret, a PowerShell line, and a delete or close unless you turned that off. A spoken "yes" does not approve.

## Sums, browsers and free commands

- "cube root of 765", "akar pangkat tiga dari 27", "10 persen dari 50", "2 plus 3 times 4": answered without a model. After "open calculator and", the sum or result is typed there.
- "open chrome and search for X", "search for X in edge": the address opens in the named browser.

## Free commands

When no other tool fits a system task, a cloud model may propose one PowerShell line. Glint shows the exact line and one sentence about it, and runs it only after a click, also in autonomous mode. It is not offered to local models or in live mode. Settings has a switch (on by default).

Glint refuses lines that delete or format, write under HKLM, change Defender, the firewall or UAC, download or run remote code, hide code, touch credentials or accounts, or ask for administrator rights. More than one line or `;` is refused. It does not run when Glint itself runs as administrator. The limit is 20 seconds. The line is written to the action log and the output is shown.

The list of refused words is a second net, not a sandbox. Read the line before you click.

## Windows

These commands move and close app windows. English and Indonesian.

- `split all my windows on my first monitor`, `split all windows`, `bagi semua jendela di layar 2`. Each open window of that monitor gets a part of the screen, up to 12. Minimized windows stay minimized.
- `split chrome and claude`, `bagi chrome dan claude`. Add `on my first monitor`, `on monitor 2`, `di layar 2`.
  `horizontally` or `side by side` puts them left and right. `vertically` or `atas bawah` puts them top and bottom.
  With neither, a portrait monitor uses top and bottom. You can name 2 to 4 apps.
- `move chrome to monitor 2`, `move chrome to the other monitor`, `pindahkan chrome ke monitor 2`.
- `move chrome to the left half` (also `right half`, `top half`, `bottom half`, `left third`, `middle third`,
  `right third`, `center`, `full screen`). `geser chrome ke kiri`. `center chrome`.
- `swap them` swaps the two front windows. `swap chrome and word`.
- `minimize chrome`, `maximize chrome`, `restore chrome`, `minimize all except chrome`.
- `close chrome`, `tutup chrome`. Glint asks, unless you turned off the question for delete and close.
- `force close chrome`, `tutup paksa chrome`. Glint always asks. Unsaved work is lost.
  Glint does not force close Explorer, Windows system programs, packaged Windows apps or Glint.
- `save this layout as coding`, then `open my coding layout` (`simpan layout ini sebagai coding`, `buka layout coding`).

`close` closes every window of the program. Glint finds it by program name, product name or window title.
If two programs fit, Glint names them and does nothing.

`open <name>` also finds programs outside the Start menu: App Paths, installed programs, shortcuts,
Steam and Epic games, and the Program Files folders. Uninstallers, updaters and helpers are skipped.

`this` or `ini` means the front window. `cloud` means Claude when no app has the name Cloud.
Split and move open an app that has no window. A saved workflow does not keep window commands.
The primary monitor is monitor 1. The others count from left to right.

## System and settings

These commands use no AI model. English and Indonesian.

- Theme and look: `dark mode`, `light mode` (`mode gelap`, `mode terang`), also with `turn on|off`. `turn on|off` `transparency`, `animations`, `night light`.
- Brightness: `brightness 50`, `brightness up|down`. Only a built-in screen supports it.
- Switches: `turn on|off` `wifi`, `bluetooth`, `do not disturb`, `airplane mode`, `hotspot`, `taskbar auto hide`.
- Taskbar and Explorer: `center the taskbar`, `taskbar left`, `show|hide file extensions`, `show|hide hidden files`, `show|hide desktop icons`.
- Mouse and keyboard: `mouse speed 10` (1 to 20), `swap mouse buttons`, `restore mouse buttons`, `next|previous keyboard layout`.
- Wallpaper: `set wallpaper to <file name in Pictures or full path>`, `restore wallpaper`.
- Screen: `resolution 1920x1080`, `refresh rate 144`, `rotate screen portrait|landscape`, `extend display`, `duplicate display`, `pc screen only`, `second screen only`.
  The change goes back after 15 seconds. Say `keep display settings` to keep it, or `revert display`.
- Power: `power mode balanced|best performance|best efficiency`, `power plan balanced|high performance|power saver`, `sleep after 30 minutes`, `screen off after 10 minutes`, `never sleep`.
- Power actions (always ask): `shut down`, `restart`, `sign out`, `sleep`, `empty recycle bin`. They cannot be part of a joined line.
- Manual only: `change accent color`, `change text size`, `change display scale`, `start focus session` open the page. Windows has no reliable call for them.
- Settings pages: `open <topic> settings` opens the page. `lock screen`, `show desktop` and `take a screenshot` work as before.

Night light, do not disturb, airplane mode and hotspot use the switch in the Settings app. Glint reads the switch again and tells you if it did not change.

## Media and audio

- `pause music`, `resume`, `next song`, `previous song`, `stop all media`, `what is playing`, `skip forward 30 seconds`, `rewind 10 seconds`.
- `volume 40`, `max volume`, `spotify volume 30`, `mute chrome`, `unmute chrome`. `volume up|down` and `mute` work as before.
- `switch output to <device name>`, `switch mic to <device name>`, `mute mic`, `unmute mic`, `mic status`.
- `go to youtube and search for jazz` searches on YouTube. `open chrome, go to youtube, then search for jazz` does it in Chrome.
- `open the website agoda` searches the web for the name. With an address (`agoda.com`) it opens the address.
- `play <song> on spotify` opens the search in Spotify. Glint does not press play. `play <song> on youtube` opens the results page.

## Status

`battery`, `disk space`, `ip address` (local address), `what time is it`, `what is the date`, `memory usage`.

## Bigger file commands

- `sort downloads` (`rapikan unduhan`). Moves the files in Downloads into Images, Documents, Videos, Audio, Archives, Installers and Other.
- `rename photos by date` (`ganti nama foto berdasarkan tanggal`), also `in downloads`. The camera date, else the last change date. Name: `2026-12-23 14.05.09.jpg`. The default folder is Pictures.
- Both show a list and wait for your click, also when approval is off. A spoken "yes" does not approve. No file is replaced: a taken name gets ` (2)`.
- `undo file changes`, `undo sort`, `undo rename` (`batalkan pengurutan`, `batalkan ganti nama`) reverses the last change, after a list and a click. Plain `undo` still presses Ctrl+Z. The undo log is `%APPDATA%\Glint\file-undo.json`.
- `find duplicate files` (`cari file duplikat`), also `in documents`. Compares size, then content. It lists only and never deletes. It skips online-only cloud files.
- `compare a.txt and b.txt` (`bandingkan file a dengan file b`). Lists different lines for plain text files. For other files it says only if they are the same.
- `research <topic> and save a report` (`riset tentang <topic> lalu simpan laporan`). Needs a cloud model and the internet. The only sources are up to 4 English Wikipedia pages. The report is saved in Documents. The topic goes to Wikipedia and to the model.
- `study for 25 minutes with notepad and chrome` (`mulai sesi belajar 25 menit`). Opens the Do not disturb settings page, opens the apps and starts a timer. You turn on Do not disturb yourself.
- `what did i do today` (`apa yang saya lakukan hari ini`). Counts from Glint's action log, plus sorted and renamed files. It never shows typed text, window titles or command lines.

## Documents

English and Indonesian. New files never replace a file: a taken name gets ` (2)`. Glint asks before it sends file or screen text to a cloud model.

- Word: `write a letter about sick leave and save it as leave`, `write an essay about rain as a word document` (`buat surat tentang izin sakit lalu simpan sebagai izin`).
- Slides: `make a 7 slide presentation about volcanoes` (`buat presentasi 3 slide tentang banjir`). Default 5 slides, at most 20.
- Table or budget (.xlsx): `make a budget for my trip to Bali` (`buat tabel tentang jadwal piket`).
- PDF: `save that as a pdf called notes`, `save selection as pdf`, `save "some text" as pdf`, `write an essay about cats and save it as a pdf`. Latin letters only.
- Summarize a PDF: `summarize the pdf report` (`ringkas pdf terbaru`). No name means the newest PDF in Downloads. Glint saves `<name> notes.docx` in Documents.
- Summarize the front window: `summarize this page` (`ringkas halaman ini`). Add `and save it` for a Word file. Glint uses select all and copy.
- Translate a file (.docx, .txt, .md, .pdf): `translate the file essay.docx to japanese` (`terjemahkan dokumen laporan ke bahasa inggris`). The copy is next to the original. A Word copy keeps the text only, not the layout. A PDF becomes a .docx file.

Files go to the Desktop unless you say `on documents` or `in downloads`. Limits: a summary reads about 48,000 characters; translation refuses a longer file.

## Watch me, then repeat

English and Indonesian. No AI model is used.

- Start: `watch me` (`perhatikan saya`). The pill shows "Watching you" until you stop.
- Stop: `stop watching` (`selesai`), the Stop button, or Escape twice.
- Name: `save steps as invoices` (`simpan langkah sebagai faktur`).
- Run: `run workflow invoices` (`jalankan workflow faktur`).
- Next list item: `repeat for the next item` (`ulangi untuk item berikutnya`).

Glint stores the program, name and type of each element, not the screen position. A replay stops when an element is missing or not unique. Send, delete and pay steps ask each time. Glint does not store passwords or text typed in a terminal: you type those during the replay.

Not recorded: scrolling, dragging, and input from an input method such as Japanese or Chinese.
