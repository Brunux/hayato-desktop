# The menus: the native framework (hayato)

**The framework** (`hayato`) draws every session list in a dedicated, floating
terminal window: one row per item, a Nerd Font glyph, and case-folded filtering as you type.
The old `rofi` menus and their shell library have been retired (spec 014), and all
interactive menus, pickers, and launcher surfaces run natively in Rust/Ratatui.
Nothing stays resident after its window closes. The session names are
`hayato-*` (or `hayato menu <name>`); the `bar-*` helpers the bar calls remain as
symlinks to `/usr/bin/hayato`.

| You press | What opens | What it lists |
|---|---|---|
| **Alt+D** | `hayato menu apps` (`hayato-apps`) | the applications: the `.desktop` entries, including this image's own (Hayato Menu, Settings, Wi-Fi, Bluetooth, audio, media, notifications, power, Files, Camera, Games, Learn, Keys, Dictate, Agents…) |
| **Alt+Tab** | `hayato menu window` (`hayato-window`) | the open windows (sway has no switcher of its own; this uses wlroots' foreign-toplevel protocol) |
| **Alt+Shift+D** | `hayato menu run` (`hayato-run`) | every executable in `$PATH`. **Enter** runs it, **Shift+Enter** runs it in foot |
| **Alt+Space** | `hayato menu` (`bar-menu`) | the root menu: what opens something, the AI rows (Ask among them), the system panels, and the session actions - type to narrow it |
| **Alt+/** | `hayato menu keys` (`hayato-keys`) | every key binding this session defines, parsed from `/etc/sway` and `~/.config/sway`. Enter copies the command |
| **Alt+Shift+/** | `hayato menu learn` (`hayato-learn`) | these interactive manual pages, rendered with glow and searchable across every section |
| **Alt+Shift+F** | `hayato-filer` | **Hayato Files** GTK4 dual-pane/window file manager (drag, multi-select, archive extract, properties via `Ctrl+I`) |
| **Alt+Ctrl+F** | `hayato menu files` (`hayato-files`) | the TUI file browser with inline preview: directories first, sizes and dates dimmed. Enter opens a directory or the file; dotfiles are `Ctrl+H` away |
| **Alt+Ctrl+G** | `hayato menu grep` (`hayato-grep`) | **search inside the files**: ripgrep over your home, one row per match; Enter opens the file at that line, in the same window |
| **Alt+Ctrl+D** | `hayato menu dev` (`hayato-dev`) | **developer**: export your profile (keys, configs, package list) into an encrypted archive on a disk, restore one, or save a diagnostics bundle |
| **Download** (root menu, launcher) | `hayato menu download` (`hayato-download`) | a link - or the one in the clipboard - kept in `~/Downloads`, as a video or as audio |
| **Alt+Ctrl+C** | `hayato menu capture` (`hayato-capture`) | **capture**: a screenshot (screen, area or window), annotate it, read the text or a QR code out of a region, and start or stop a recording |
| **Alt+Ctrl+R** | `hayato menu studio` (`hayato-studio`) | **Studio**: unified Screen Record, Webcam Video, and Photo Snap deck (`hayato-camera` opens Photo Snap). While recording, a minimal pulsing REC icon appears on Waybar — left-click opens the Live HUD for hot PipeWire audio mixing (Off / Mic / System / Both) and smooth Sway IPC webcam PiP corner gliding; right-click stops |
| **Alt+M** | `hayato-cassette --toggle` (`hayato-music`) | **Cassette**: terminal-native local (FLAC/MP3/OGG/Opus) & Spotify cyberdeck music player in a Sway scratchpad with Sixel album art, 32-band FFT spectrum, synced `.lrc` lyrics, MPRIS2, and Waybar `custom/cassette` pill (`09-music.md`) |
| **Share** (root menu / `Ctrl+S` in apps) | `hayato share` (`hayato-share`) | **Share Sheet**: send files, folders (auto-ZIP), Lens captures, clipboard, notes, or stdin to phones via themed LAN QR web card (with 2-way upload & clipboard push), zero-daemon LocalSend v2 discovery, instant offline QR, or local targets |
| **Connect** (root menu / `hayato connect`) | `hayato connect` (`hayato-connect`) | **Hayato Connect**: zero-daemon encrypted phone-to-computer workspace supporting native **KDE Connect** apps (auto-discovery, touchpad/keyboard, presenter, curated run commands, battery, ring-phone, Share Sheet) alongside an embedded zero-install **Hayato Web App** (QR pairing, two-way files/clipboard/links, MPRIS2 media remote, phone camera + mic PipeWire sink, scoped alerts, 1-shot folder diff sync) and collapsible Waybar pill (`01-welcome.md`) |
| **Alt+O** | `hayato menu settings` (`hayato-settings`) | **Settings**: seven sections - Network, Display & Sound, Appearance, Input, Power & Idle, System, Accessibility - each holding the switches and panels for that subject |
| **Alt+Shift+P** | `hayato menu software` | **Hayato Software**: intent-first Debian `forky` app catalog, access/trust details, updates, and system cleanup (`04-software.md`) |
| **Alt+Shift+V** | `hayato menu vpn` | **Hayato VPN**: one-window VPN status, profile import, and Tailscale / WireGuard / OpenVPN toggle |
| **Alt+Escape** | `hayato menu power` (`hayato-power`) | **power**: lock, suspend, hibernate, log out, reboot, shut down - the last three ask once more |
| **Alt+Ctrl+N** | `hayato menu notify` (`hayato-notify-history`) | the notification history, with do-not-disturb and "copy this notification" |
| **Alt+Shift+N** | `hayato menu notes` (`hayato-notes`) | **Notes**: quick Markdown notes, `xournalpp` ink notes, and document workspace |
| **Alt+C** | `hayato menu calc` (`hayato-calc`) | a calculator: type `(3*4)/2` or `2**8`, Enter copies the result |
| **Alt+Ctrl+V** | `hayato menu clip` (`hayato-clip`) | **clipboard history**: what was copied, Enter puts it back, `Ctrl+S` shares it, `Del` deletes that entry |
| **Alt+Ctrl+E** | `hayato menu emoji` (`hayato-emoji`) | **emoji**: type a name, Enter inserts the glyph at the cursor, `Ctrl+Y` copies it |
| **Alt+Ctrl+T** | `hayato menu translate` (`translate`) | **translate** the selected text (or the clipboard) into the language Settings sets, English until it is set; the answer is copied, and a long one opens in a read window |
| **Alt+Shift+T** | `hayato menu theme` (`hayato-theme-picker`) | interactive dual-pane theme picker with live preview and wallpaper switching |
| **Alt+Ctrl+Shift+T** / **Alt+Shift+W** | `hayato theme next` / `hayato theme wallpaper next` | step straight to the next theme or next wallpaper |
| **Alt+I** | `hayato menu lens` | local "Circle to Search": drag a region for OCR text, QR/barcode scan, URL, or translate |
| **Alt+Ctrl+U** | `hayato share` | send/receive files, links, clipboard text, and Wi-Fi QR codes with a phone or nearby device |
| **Alt+Shift+A** | `hayato menu agents` (`hayato-agents`) | AI agents workspace (launch, install, or switch coding agents) |

The root menu is also a launcher entry: **Hayato Menu** (`Alt+D`, type
`lazy`). It runs the same `bar-menu` that **Alt+Space** opens, so the list is
one row away for someone who does not know the key yet, and the launcher is not
only applications - the bar's left-most button and this entry open the same
window.

## The root menu, the palette and Ask

**The root menu (`Alt+Space`)** is a curated 20-row window arranged into six
groups (*Work* — including both **Files** and **Filer**, and **Reminders** — *Capture & Share*, *Play* —
including **Games** and **Steam** — *AI* — including **Dictation** — *System*, *Session*) plus a trailing **All tools ›** row and an
adaptive **Recent** slot at the top. The root menu opens at `1140×740` and `152×45` shows all
twenty rows with section headings; at 80×24 normal density group names move into a muted left
gutter (`work`, `capture`, `play`, `ai`, `system`, `session`), the list scrolls three rows, and
that grid has no room left for the Recent slot. On wider grids each
group draws its full section heading (`Row::heading`) alongside the adaptive **Recent** slot; the headings win over extra Recent rows, so the default Studio grid (`125×36` cells, 29 row lines) shows the 20 fixed rows, 6 group headings, the **Recent** heading and the first 2 Recent rows with every line filled. The **Recent** slot shows
`Install Hayato` on live media, `Stop recording` while a Studio recording is
active, and up to 5 promoted non-root tools from frecency (`~/.local/state/hayato/frecency.json`,
promoted from the 3rd launch and never duplicating a fixed root row), capped to
the lines left after the headings. On a cold
start it displays a non-selectable tip line that disappears as soon as anything
is promoted. While dictation records, the fixed **Dictation** row becomes
**Stop dictation**, so the state is one row, not a duplicate. **Type to narrow it** — case does not matter — and the best match
moves to the top so `wifi` Enter opens Wi-Fi and `lock` Enter locks. Arrows
move, **Enter** opens, **Escape** clears the filter or closes and changes
nothing. A row starts its program directly, never through a shell, after the
menu's window is gone.

**Power** opens the three rows that end the session - log out, reboot, shut
down - inside the same window, and each one asks once more with **Cancel**
selected: a stray Enter answers Cancel. Escape goes back one step (from the
question to the list, from the list to the menu) before it closes anything.

**The command directory (`hayato menu all`, alias `hayato menu palette`)** and
**root menu search** (`Alt+Space`, then type) index everything in one place
across five tiers:

1. **Tools**: every Hayato tool (`ROOT`, `PALETTE_EXTRA`, plus `Browser`, `Find`, `Translate`, `Controller`, `Quake console`, and `Welcome / Tour`) — including the **Streaming** row in *Play* that opens the Studio window for casting a local movie or URL to a DLNA/UPnP TV (`13-streaming.md`).
2. **Deep links**: hub tabs (`Capture › Record`, `Files › Contents`, `Share › Phone`, `Software › Installed`, `Agents › Coding`, ...) and all **Settings** rows (`Settings › Network`, `Settings › Display & Sound`, ...; `Enter` opens Settings straight on that row). Results are deduplicated by canonical destination across tiers so each tool appears once, and legacy names (`studio`, `lens`, `grep`, `pkg`, `drop`, `connect`, `kill`, `palette`, ...) and casting keywords (`cast`, `dlna`, `tv`, `television`, ...) match through aliases and keywords.
3. **Applications**: `.desktop` launchers scanned asynchronously when the menu opens (`Alt+Space` finds `firefox`, `tmux`, `lazygit`, ... without a daemon).
4. **Themes**: every built-in `Theme: <name>` preset.
5. **Ask fallback**: once you type 3 or more characters, `Ask <agent>: "<query>"` sits at the bottom (and becomes the only row when nothing else matches).

While typing, each row shows its home in the detail column (`System`, `Settings › Network`, `Capture`, `Applications`). Inspect the full static index headlessly with `hayato menu --rows --all`.

**Ask** (the *ai* group, or the **Ask** launcher entry, or `hayato ask` in a
terminal) is one question to an AI, answered in the same window. The header
says **AI** and names the agent before anything is sent: the default the Agents
menu marks with `●` when that is Claude Code or OpenCode, and otherwise
OpenCode, with a line saying why (Codex, Gemini and Copilot have no one-question
mode here). **What leaves the machine is the question, and nothing else**: the
agent runs once in an empty private directory under `$XDG_RUNTIME_DIR`, so it
has no files to read, and Claude Code runs with no tools at all and saves no
session. **Enter** sends it; the window shows the agent working, then the answer
- **c** copies it, the arrows scroll - or, when it fails, the agent's own error
line (not signed in, no network, a rate limit). **What it costs** is what the
agent's own account charges for one question: the image ships no model and no
key, the answer comes from whatever you signed the agent in with. Nothing stays
afterwards: the agent, and anything it started (an `opencode serve`), is ended
when the answer is in, when you press **Escape** or **Ctrl+C**, and when the
window is closed in any other way. `check-system.sh` fails if one was left
behind. It is one question, not a conversation: the next one starts fresh.

The rest of the menus live in the root menu and the launcher: **Places**

(home, documents, downloads, pictures, every mounted disk, and a **Mount** row
for each unmounted one - an SD card in the internal slot, or a stick when
Settings' *Auto-mount USB drives* is off - where Enter mounts it and opens it in
Files and **Ctrl+E** (or **Delete**) safely unmounts and powers off a disk; a USB stick is already in that list by the
time you open it, because plugging one in mounts it and raises an **eject icon** on Waybar
(`custom/drives`, showing a drive count when multiple drives are mounted — click to choose a drive to
safely eject, right-click to open Places). You can also open the **Eject drive** studio directly from
the main menu (`Alt+Space` → *Eject drive*) or `hayato menu places --eject`; if a process holds the
mount busy, it names the blocking process via `fuser`. Its last two rows are the disk
actions, **Auxiliary swap** (a card as more memory, activated on every boot) and
**Format a disk**, and both list only disks with nothing mounted on them, no
ChromeOS kernel partition, and that are neither built into the machine nor the
disk this system runs from, so the eMMC and the card this system boots from are
never candidates - and Format asks twice with Cancel as the first answer, and
writes exFAT (no 4 GB file limit, and Windows, macOS and Linux all read it) or
ext4),
**Notes** (quick Markdown notes in `~/Documents/Notes`, ink notes and PDF signing
through xournalpp; EPUB opens in foliate from Files; `04-software.md` § *Notes
and documents*),
**Media** (what is
playing, play/pause/next/previous), **Games** (the library: retro ROMs from
`~/Games` and Hayato HTML games; see `08-games.md`), **Time zone** (with network time),
**Free space** (what is using the disk, one action per row), **End a process**
(the heaviest twenty), **Calculator**, **Password** (32 random characters from
the kernel's generator, straight into the clipboard: hex, so there is no shift key and no `+`,
`/` or `=` to re-quote when it is pasted into a file or a URL, and the value never
appears in a notification - mako keeps a history, and a password in it is a
password on disk), **SSH** (hosts from `~/.ssh/config`),
**Remote Desktop (VNC)** (Settings → Network and Command Palette: `wayvnc` serves the session
read-only on the loopback address, so another machine can look at it through the
ssh login — the menu carries the tunnel command, and `05-system.md` has the how
and the why),
**DNS** (which resolver this connection uses), **Packages** (search the archive
and install one), **Developer** (Alt+Ctrl+D: your profile into an encrypted
archive on a stick, the way back from it, and a diagnostics bundle for a bug
report - `04-software.md` has the detail), **Colour** (the hex of any pixel, and
the palette this session is drawn with), **Reminders** (be told later), **About**
(kernel, uptime, memory, battery, the revision this image was built from, and the
errors since this boot).

## The menus are becoming one program

Everything in the table above used to be a shell script that started a picker and exited. The
next version of the session replaces that plumbing with **one binary**,
`/usr/bin/hayato`, and the old names become symlinks to it: the binding, the
`.desktop` entry and the manual keep saying `hayato-files` while the program
behind the name is the framework. The point is not fewer files - it is that a
menu becomes a *window that changes state* (a list, then a prompt, then a
progress row, then the result) instead of a process that can only answer once.

You can call it yourself, today:

```sh
hayato --help        # the commands this build carries, from the same table
                     # the session's checks and the installer read
hayato --version     # the version this image was built from
hayato menu          # opens one floating window; Esc closes it
```

From the session (a sway binding, a `.desktop` entry, or the frame's host) that
last line asks `foot` for the window itself, with the app-id and the
size its command table declares, and returns immediately - so the key is never
blocked by a window. From a terminal that already is one, it draws in place;
`HAYATO_UI=1` is how a process tells the framework "I am already the UI, do not
open another window", and the framework sets it for the child it starts. Run
`hayato menu` inside foot and press Escape: the prompt comes back with the
cursor where it was, which is the whole terminal contract in one try.

Which menus answer today: the two the table lists (`menu` and `menu files`),
each with an empty-state card naming the version that fills it in. They are the
skeleton, not the product - and `check-system.sh` fails if the binary is missing,
if a symlink the installer creates points at a command `--help` does not list,
or if sway lost the rule that floats the window.

## Something is happening

A scan or a connection takes seconds, and a menu that answers only when it is
finished looks like a click that was never registered. Every slow action says so
in two places at once:

* a **mako notification** that does not expire while the action runs, and then
  becomes the result - the same card reads "Looking for networks…", "9 networks
  in range" or "Connected to Home". Errors are the same card in red (critical);
* a **spinner on the bar**, left of the updates indicator: a braille frame with
  the name of the task in yellow, so it is visible even when the notification has
  already scrolled away.

Both come from `~/.config/bin/busy` (`start`, `update`, `stop`, `end`, `fail`)
and `~/.config/bin/bar-busy`; nothing of either stays after the action. Wiring a
new action in is two lines:

```sh
busy start wifi Wi-Fi 'Looking for networks…' network-wireless
out=$(nmcli device wifi list --rescan yes)
busy end wifi '9 networks in range'      # or: busy fail wifi "$out"
```

The state is a file per task in `$XDG_RUNTIME_DIR/hayato-busy`, and the bar card
disappears on its own if a script dies without ending it.

The spinner is also a button: **click it to stop what it names**. The card and
its notification turn into "Stopped Wi-Fi" (or Bluetooth, Free space, Dictation)
instead of a second toast appearing, and the menu that was waiting opens nothing
- a stopped scan does not show you half a list of networks.

| Card | Clicking it |
|---|---|
| **Wi-Fi** · scanning or connecting | stops waiting. The scan is NetworkManager's, and a join it has already started finishes on its own, so the network may still come up a moment later |
| **Bluetooth** · scanning | stops the three-second scan |
| **Free space** | stops measuring, so nothing is listed (nothing was deleted) |
| **Dictation** | stops the recording and does what the shortcut's second press does: transcribes and types what you said |
| **Packages**, **DNS**, **Wi-Fi** on/off, **Bluetooth** on/off or connecting | says that it cannot be stopped, and keeps going - an `apt` install cut in the middle leaves dpkg's lock behind, and the DNS switch has already written the profile by then |

The tooltip of a stoppable card ends with "click to stop"; the others show the
task alone.

## The task screen

A slow action that takes more than a moment gets a **task window** instead of a
toast. It is part of the same `hayato` binary the menus are moving to, and it
keeps the person in the loop: the checklist, the progress bar and the live log
stay visible until the action ends, and the result is shown in the same window.
Run `hayato task attach <id>` to reopen a task after closing it; the state lives
in `~/.local/state/hayato/tasks/<id>.json` and the log in
`~/.local/state/hayato/tasks/<id>.log`, so reattaching after the action finishes
still shows what happened. While a task runs, **s** stops it if it is stoppable
(SIGINT first, SIGTERM after two seconds, and the final state is always
`Stopped`, never `Failed`); **Esc** or **q** closes the window without cancelling
the task. The bar's spinner is the same busy state the old menus use, so a click
on it stops a stoppable task the same way **s** does. The outcome is a card in
its own colour - green **Done**, red **Failed**, amber **Stopped** - and the word
is always there, so the colour is never the only signal. A failure keeps its
error in that card, in a colour that clears 4.5:1 on every built-in theme:
**c** copies that error, **l** focuses the log.
The log carries a scrollbar; **Up/Down** and PageUp/PageDown move it, **End**
follows the tail again.

## Browsing files

Three keys ask three different questions about your files, and each one is a
window of the session framework (`hayato`) with the list on the left and a
**preview** on the right once the window is wide enough:

| Key | Asks | Answers with |
|---|---|---|
| **Alt+Ctrl+F** | *what is in this folder?* | one folder at a time, where you left it |
| **Alt+Search** | *which file was it?* | the newest 500 files of your home, filtered as you type |
| **Search+Shift** | *I will know it when I see it* | every file under your home, filtered while it is still being found |
| **Alt+Ctrl+G** | *where did I write this?* | every line that matches, opened at that line |

Use the first when you know where to look, the second for something you made
or downloaded lately, the third when the name is half remembered or very old,
and the last when you remember a word *inside* the file and not its name.

**The list** (`hayato menu files`, the old name `hayato-files` still works):

* **every row has a picture** from the session's alphabet - a folder, a page, a
  picture, a film, an archive, a program - so the names line up under one
  column and the list says what things are before you read them;
* directories come first with a trailing `/`, then files with their size and
  day in the dim colour; a link to a directory is a directory, and a broken one
  says so; the first row is the parent, the last one the dotfiles (also
  **Ctrl+H**), and **Backspace** with nothing typed goes up a level;
* typing filters it, upper or lower case alike; a path that matches no row is
  taken literally, so `/etc/sway/config.d` or `~/notes.md` can be typed and
  opened with Enter;
* **the preview** shows a picture, a video's frame or a PDF's first page as a
  picture (sixel in foot, half blocks in a terminal that cannot draw them), the
  first lines of a text file, the names in a folder, or what can be said about
  anything else - its kind, size, date and permissions. A picture is made once
  by `hayato-thumbnail` into `~/.cache/thumbnails/large` and never again; while
  it is being made the pane says so;
* the header says where you are, how many folders and files there are and how
  much space is left.

**Enter opens with the program that fits** - the same table for the list, the
walk, the search inside files, a double click in the window manager and
`xdg-open` (`hayato open`, the old name `hayato-view`): text is read with `bat`
in the floated popup (paged, in the terminal's own colours), a **document**
(PDF, DjVu, a comic) opens in **papers**, a **picture** in **imv** (zoom, pan,
rotate, the arrow keys walk the folder; `chafa`'s sixels when imv cannot
start), a **video** in **mpv**, and a `.deb` or anything else binary asks
Chromium, which is a download prompt - still an answer.

**It opens where you left it.** The first time, Files starts in your home
directory; after that it starts in the folder you were last browsing, and
opening a file remembers that file's folder instead. The memory is one line in
`~/.local/state/hayato/files-last`; deleting it sends the list back home.
Alt+Search always searches all of your home and does not move that memory.

**Tab acts on the row instead of opening it.** It opens the actions menu for
that file or folder: measure a folder, pack it into `name.tar.xz`, unpack an
archive, mount a disk image, convert a video or a song, copy the path, open a
terminal there. Nothing is touched until you pick something, an existing name
is refused rather than overwritten, and the long ones are `busy` cards with the
bar's spinner. (In `hayato` lists, **Tab** is the universal actions trigger because
Sway reserves `Alt` as `$mod`.)

**Alt+Search: which file was it.** One list of the newest 500 files under your
home (the caches and build trees left out: `.cache`, `.git`, `node_modules`,
`.local/share/containers`), newest first and filtered as you type; Enter opens
the choice exactly like a row of the folder list. Without `fd` the window says
which package is missing instead of showing an empty list.

**Search+Shift: every file, while it is found.** The walk (`hayato menu find`,
the old name `hayato-find`) has no cap: `fd` walks the whole tree under your
home - dotfiles included, the same four trees left out - and the rows appear as
it finds them, so you can type before it is done and the best match rises to
the top (a name, a word of it, or its letters in order: `nts` finds `notes.md`).
The first rows are up in milliseconds even on a home of a hundred thousand
files. **Ctrl+Y** copies the selected path, and **Escape stops the walk** and
closes the window - nothing keeps walking after it.

**Alt+Ctrl+G: the text inside the files.** `hayato menu grep` (the old name
`hayato-grep`) asks for a word or a pattern, runs `ripgrep` over your home and
lists one row per match: the matching **text** on the row, which is what tells
two matches apart, and `path:line` beside it. Enter opens the file **at that
line, in the same window**, with the line marked and in view; PageUp/PageDown
move through it, **o** opens it with its program, and Escape goes back to the
matches. It is bounded like the list - three matches per file, 400 rows, the
same four trees left out - so type one more word to narrow a wide search. A
pattern ripgrep cannot read is answered in ripgrep's own words, and Escape
while it is still searching stops it. When `ripgrep` (or `fd`, for the file
walk) is not installed, the window says which package provides it and
**Ctrl+I** opens the package search on that package, so the fix is one key away
instead of a dead end.

`xdg-open` exists too (`/usr/local/bin/xdg-open`, two dozen lines): a URL goes to
Chromium, and a path goes to the same rule table a double click in the window uses
(`hayato-view`), so a file opened from a script lands where it would from the
desktop. That is what foot's ctrl+click and the CLI tools that print a URL call.

It is the same trade as everything else here: 16 MB while open, nothing
afterwards.

**Alt+Shift+F: the same files in a window.** **Hayato Files**
(`hayato-filer`, the root menu's **Filer** row, `Filer` in the
launcher) is a real file manager for the things a list cannot do - drag a file
onto a folder, select several, rename in place, send to the trash - and it opens
a file with exactly the rules above: a double click reaches
`~/.config/bin/hayato-view`, so text goes to `bat`, a document to `papers`, a
picture to `imv` (or `chafa`'s sixels when imv cannot start), a video to `mpv`
and an HTML page, an EPUB or a `.deb` to Chromium (the list itself reads an HTML
file as text). Its colours are the session's too (background window, cyan
selection, JetBrains Mono, the same icons), rendered into
`~/.config/hayato/filer.css` from the active theme and re-read in place when the
theme changes. It is one GTK4 window, so the palette arrives as CSS rather than
as a stylesheet of its own, and the trash is the FreeDesktop one it writes
directly (`gvfs` is not needed); SMB and phone mounts are not installed, so its
Network places are off. `10-files.md` is its manual and `04-software.md` § *Files
in a window* has the rest.

## Phones: Share and Connect

**Pairing a phone with Connect.** Scan the QR code on the Connect window. The
phone page and the desktop each show a 6-digit code; approve only when the two
are the same. Each side works its code out on its own and the desktop never
sends its code to the phone, so a code that appears on both screens was not
copied from one to the other. The phone page uses the fingerprint in the QR
code you scanned, not one the page was sent. A browser cannot see the
certificate it is talking to, so the QR code is still what you trust: scan it
only from the Connect window, and press Deny when you did not just scan it.
The QR code changes after every pairing and every 10 minutes. After a denied
or unanswered request, the same address must wait before it can ask again
(10 s, doubling up to 5 minutes).

**KDE Connect phones** are pinned to their certificate. A device on the Wi-Fi
that only borrows a paired phone's name cannot unpair it or take its place.
Per-device capability switches in `~/.config/hayato/connect/devices.json`
(`files`, `clipboard`, `links`, `media`, `camera`, `notifications`,
`folder_sync`, `input`, `run_command`) are enforced by every handler.

**What the desktop accepts.** Share and Connect answer only on the Wi-Fi
address in the QR code. Share itself is plain HTTP so phones open it without a
certificate warning: anyone on the same Wi-Fi could read what you share while
the session is open, and the link stops working after 5 minutes. Use Connect,
which is encrypted, for anything private. Each session accepts up to 2 GiB of uploads (512 MiB
per file) and leaves at least 256 MiB free on the disk. Received files are
private to you (`0600`). A folder-sync upload goes to a temporary file first
and replaces your copy only once the whole file has arrived, so a dropped
connection never empties or deletes it. Sync refuses any path that goes
through a symbolic link. Download links on the phone page work once and expire
after 60 seconds; your device secret never goes in a URL. A shared link has to
start with `http://` or `https://`; anything else is shared as plain text.
Shared folders are zipped with their symbolic links stored as links, so the
files those links point to are not included.

**LocalSend.** Sending to an `https` LocalSend device checks that its
certificate matches the fingerprint it announced, and stops if it does not.

## Screenshot, Studio, Lens & Share

**Alt+Ctrl+C** (`hayato-capture`, **Screenshot** in `Alt+Space`) snaps still images (whole screen, area, window) and annotates with `swappy`. For screen recording or webcam video/photos use **Studio** (**Alt+Ctrl+R**), for OCR / QR scanning use **Lens** (**Alt+I**), and for sending/receiving files, clipboard text, or Wi-Fi QR codes use **Share** (**Alt+Ctrl+U**).
is the list behind the screenshot keys. Everything on it is one command that
ends before the list closes again:

| Row | What it does |
|---|---|
| **Screenshot** · the whole screen / an area / a window | `grimshot`, through `~/.config/bin/screenshot`, saves it to `~/Pictures/Screenshots/<today>/` and names the file in a notification, which also carries the image; click the card to open that folder in Files |
| **Screenshot · an area, to the clipboard** | the same, straight to the clipboard (what **Alt+Ctrl+S** also does) |
| **Annotate an area** | `grimshot` saves it and **swappy** opens it: arrows, rectangles, text, blur, crop. Enter saves back over the same file |
| **Text from an area** | `slurp` picks the region, `tesseract` reads it, and the text lands in the clipboard, with the first line in the notification. English is what the image ships (`tesseract-ocr-eng`); other languages are one `apt install` away |
| **QR code from an area** | `zbarimg` reads a QR code (or an EAN/Code-128 barcode) from the region and copies what it says |
| **Make a QR code** | the Wi-Fi network's password (read from the saved profile, so it is not typed again) or any text, drawn in a floating terminal by `qrencode`; nothing is left on disk |
| **Recording audio** | cycles **no audio** → **microphone** → **system audio (line out)**; the choice is saved for the next recording |
| **Webcam overlay** | on/off; on starts an mpv camera preview in the bottom-right corner, and `wf-recorder` records it as part of the screen |
| **Record** · the whole screen / an area | `wf-recorder` starts writing an `.mp4` into `~/Videos` with the chosen audio and camera, and the same menu row turns into **Stop recording**; the saved card opens that folder in Files |

The recording is the one thing that outlives the list, so it says so on the bar:
the spinner carries `Recording` until it is stopped. **No card is drawn while a
capture runs** - a card is part of the screen, so it would be in the file (the
old "Recording" toast sat in the top-right corner of every video and looked
like a broken region). Other notifications are held back for the same reason
and still land in the notification history; critical ones (a failing disk, a
dying battery) still show. It encodes with x264 on the CPU because this SoC has
no hardware encoder (`veryfast`, crf 28, 30 fps - the point where a full-screen
recording still leaves the compositor its frame budget). **Recording audio**
uses the default PipeWire source for **microphone** or the default sink's
`.monitor` source for **system audio (line out)**; `wf-recorder` writes it into
the same `.mp4`. **Webcam overlay** auto-detects the `uvcvideo` V4L2 capture node under `/sys/class/video4linux` (skipping `mtk-vcodec-*` hardware codec nodes and UVC metadata nodes) and starts `mpv` as a floating
bottom-right window, so the camera is part of the recorded screen; for an area
recording the overlay is placed inside the selected area. The options are saved
in `~/.config/hayato/record.conf` and shown in the record row. The file is
finalised on SIGINT, which is what Stop sends to `wf-recorder` itself; the menu
starts the recorder as its own process (never through a shell), so the pid it
saves is the recorder's and Stop cannot signal a wrapper. If it ignores SIGINT,
Stop sends SIGTERM and then kills it, and says the file may be incomplete
instead of claiming success. The "saved" card appears only after the recorder
is gone, so
it is not in the video either.

The QR the Wi-Fi row shows is the phone-readable `WIFI:T:WPA;S:…;P:…;;`, with
`\`, `;`, `,` and `:` escaped. It contains the password, so the temporary file it
is drawn from is created `0600` and removed when the window closes.

Everything this menu needs is already in the image: `grimshot`, `swappy`,
`tesseract`, `zbar-tools`, `qrencode` and `wf-recorder`; `check-system.sh`
fails when one of them is missing, because a row that does nothing is worse than
a row that is not there.

Every screenshot this menu takes - like every one the keys take - lands in
`~/Pictures/Screenshots/<the date>/`, one folder per day, under grimshot's own
file name; the last row opens that folder (or `~/Pictures` before the first
screenshot).

## Download

**Download** (`hayato-download`, in the root menu and the launcher) takes a link and
leaves the file in `~/Downloads`: paste it, or pick **the link in the clipboard**
when the clipboard holds one. Then choose **video** (the best picture and sound it
can merge) or **audio only** (an `.m4a`, without the picture). It is `yt-dlp`,
which needs no daemon and no configuration: one process per link, and it exits
when the file is on disk.

Three things it does not do. It does not take a playlist (`--no-playlist`), so a
shared link to a video inside a list downloads that video and not the thousand
next to it. It does not date the file by the upload (`--no-mtime`), so the newest
download is the newest file. And it does not pretend: the notification names the
file it wrote, and a failure is the last lines of yt-dlp's own message
("Video unavailable"), not a traceback. A download can take minutes, so it is a
`busy` card with a stop button — and stopping it says the `.part` file is still in
`~/Downloads` instead of claiming a file. `ffmpeg` merges the streams, and `node`
is the JavaScript runtime `/etc/yt-dlp.conf` names, which is what makes YouTube
offer the high-quality formats at all (`[debug] JS runtimes: node-24.21.0`).

## Clipboard history

**Alt+Ctrl+V** (`hayato-clip`, and "Clipboard" in the root menu and the launcher)
lists what has been copied since the session started. Enter puts an entry back on
the clipboard, ready to paste; `Del` deletes that one entry (`Ctrl+S` shares it, `Ctrl+W` saves images).

The history is kept by `cliphist`, which is fed by `wl-paste --watch cliphist
store` through `~/.config/bin/hayato-clipboard` — one line in
`etc/sway/config.d/27-clipboard.conf`, and the only long-running process this
session has (about 2 MB). **Settings → System → Clipboard history** can pause
the watcher (`enabled=no` in `~/.config/hayato/clipboard.conf`) or clear the
database. `wl-clipboard` alone only ever knows the current selection, so a
history needs something watching it; there is no way to have one without that
watcher. The database is `~/.cache/cliphist/db`, it holds **everything** copied
— a password from a password manager included — and both the menu and Settings
can clear it.

Rows are classified by their content: text, a link (starts with `http`) or an
image. An image is listed by what `cliphist` knows about it (`[[ binary data 64000
png 640x480 ]]`) rather than by a thumbnail, because a menu row is one line of
text. **Save the newest image** decodes it into `~/Pictures/clipboard/` with the
extension its MIME type implies and hands it to `xdg-open`, which is the same
`hayato-view` a double click in Hayato Files uses — so a picture opens in **imv**, not
in a browser tab; the decoded file is what survives, and the entry itself stays
in the history until deleted or cleared.

## Emoji

**Alt+Ctrl+E** (`hayato-emoji`, and "Emoji" in the root menu and the launcher) is
the same list shape over `~/.config/emojis.tsv`: about 1300 rows of *name*,
*glyph* and *block*. Typing filters by any word of the name, and since the block
is in the row too, `faces`, `transport` or `dingbats` narrow it to a category.
The table is generated on the build host by `desktop/scripts/make-emojis.sh` from
Python's Unicode database and shipped as a file, so the image needs no Python and
no extra package for it. It is filtered against the font that draws it: only the
codepoints `fonts-noto-color-emoji` actually carries become rows, because a
symbol the font does not draw is inserted as an empty box. `~/.config/emojis.font`
next to the table pins that font's SHA256 and family, which is how
`check-system.sh` notices that a font upgrade made the table stale - re-running
the script on a build host with `fontconfig` and the font rebuilds it.

Enter inserts the glyph at the cursor: the glyph goes to
the clipboard and a virtual **Shift+Insert** is typed with `wtype`, which every
toolkit here understands as paste. Typing the character itself would need a
keysym for its codepoint, and most emoji have none in the current keymap. **Ctrl+Y**
is the clipboard write alone, for a program that refuses a virtual keyboard. What
draws the glyph is `fonts-noto-color-emoji`; without it an emoji is a tofu box,
which is why `check-system.sh` asks `fc-match emoji`.

## Translate

**Alt+Ctrl+T** is not a menu: it translates **the text you selected with the
mouse** (or, with nothing selected, the clipboard) into one language, copies the
answer and names the direction in a notification - `Spanish → English`. The only
thing to configure is which language that one is, and it is a row in
**Settings**: **Translate** shows the current one and opens the list of the
twenty-six languages both engines take, with the how-to on the same screen
(`~/.config/bin/translate config` is that list from a terminal). Until it is set,
everything goes into **English**.

The engine is chosen for this machine, not by taste: Google's JSON endpoint first
(`clients5`, the one that also detects the language), MyMemory without a key
second (in 450-character pieces; 500 is its ceiling), and a card that says the
network is the reason when neither answers. `translate-shell` is not installed
because the endpoint it uses answers this machine with a captcha page. A
translation longer than a few lines opens in a read window instead of a toast;
the full page is `04-software.md` § Translate, including why a translated secret
is a secret in the clipboard history.

## Colour, DNS, packages, reminders and about

Five more lists in the root menu, each one screen of answers about the machine:

* **Colour** (`hayato-color`) reads a pixel with `slurp -p` and `grim`, turns the
  1×1 PNG into three bytes with `ffmpeg` — no ImageMagick, no extra package — and
  copies `#rrggbb`. The rest of the list is the sixteen tokyo-night colours this
  session is drawn with, each row a swatch in that colour; Enter copies its hex.
* **DNS** (`hayato-dns`) points the connection that is up at Cloudflare, Google,
  Quad9, AdGuard, a list you type, or back at what DHCP hands out. It sets
  `ipv4.dns`/`ipv4.ignore-auto-dns` on the NetworkManager connection and brings it
  up again, which is why it shows a busy card and then reads back the servers in
  use instead of repeating what was asked for. It does not touch IPv6 DNS.
* **Packages** (`hayato-pkg`) searches the archive with `apt-cache search` and
  simulates every install, removal, or `full-upgrade` with `apt-get -s` before
  running `sudo`. Installs always pass `--no-install-recommends` (preventing
  unrelated kernel or bootloader packages from entering via *Recommends*);
  transactions affecting `linux-image-*`, `linux-modules-*`, bootloaders, or
  `hayato*`/`sway*` removals are blocked in the UI, and broad removals ask for a
  Cancel-first confirmation. Installed packages are marked before they are
  picked; the quick rows update the package lists or upgrade installed packages.
* **Reminders** (`hayato-remind`) writes nothing to disk: it starts a transient
  `systemd-run --user --collect` timer that fires a `notify-send` and is
  collected, and the list is read back from systemd, so choosing a reminder
  cancels it and a reminder lives as long as the session's user manager does. It
  asks for a title, then for an optional note — Enter or Escape there leaves it
  empty, and neither cancels the reminder — then for when. Besides the five
  delays it can repeat: on a date and time, every day at a time, every weekday
  (Monday to Friday), every week on a chosen weekday, or every month on a day
  1-28. Every date is put through `systemd-analyze calendar` before anything is
  created, so a typo is refused with systemd's own message and the next
  occurrence is shown for confirmation; the reminder then keeps the title and the
  note in the timer's own description, which is what the list shows on a second,
  dimmer line. "At 09:00" means the next nine in the morning, once.
* **About** (`hayato-about`) is one screen of read-only facts — model, the revision
  this image was built from, kernel, uptime, memory and swap, disk, battery,
  network, compositor, process count — plus two rows: copy the summary as text,
  or open `fastfetch` in a terminal for the pretty version.

They are all native subcommands in `hayato`, they all use single-advance Nerd Font glyphs, and none of them stays running.

**Reminders: what the prompts expect.** The When menu has a **How do I fill
these in?** row that says this in a notification and reopens the menu, so the
answer is one keystroke away while the title and note are still known. The five
delays need nothing typed. A date is `YYYY-MM-DD HH:MM`, for example
`2026-12-24 19:00` (anything `date -d` understands also works). A time is
24-hour `HH:MM`, for example `09:00` or `18:30`. Weekdays and days of the month
are picked from a list, not typed. A repeating reminder repeats while the
session's user manager lives - logging out stops it, the same lifetime as the
one-shot ones.

## The manual, rendered

`hayato-learn` lists `usr/share/doc/hayato/*.md` and opens the chosen page with
**glow**, so it is a document (headings, tables, inline code, lists) instead of
markdown source. The style is `~/.config/glow/tokyo-night.json`, the same palette
as everything else: headings carry a cyan/blue bar, inline code and fenced
blocks sit on base02, and code is highlighted with the tokyo-night token colours.
The first row searches all pages with ripgrep and opens the one that matches.

The second row is the *other* manual on the machine: **A program's manual** asks
for a word and lists every installed manual page whose description mentions it
(`apropos`), one row per page with the section in brackets and the description in
the dim colour; Enter opens `man` in a terminal, where `MANPAGER` (`col -bx | bat
-l man -p`, from `etc/profile.d/90-cli-tools.sh`) renders the page in the same
palette as everything else. The same name in two sections (`printf (1)` and
`printf (3)`) is two rows, because `man` has to be told which one.

`glow -p` pages through `less`, so the page scrolls with the usual keys and
leaves nothing behind when it closes.

## The theme and the icons

The theme engine (`hayato-theme`) manages the unified palette across all
desktop surfaces: `foot`, `waybar`, `mako`, `starship`, `btop`, `lazygit`,
`nvim`, `fzf`, and `swaylock`.

Two kinds of picture:

* the framework lists draw a single-advance **Nerd Font codepoint** per row
  (Symbols Nerd Font Mono). It costs zero allocations per frame, follows the palette,
  and is filtered as you type;
* **desktop launcher and notification cards** show an **image icon** looked up
  in the `Hayato` theme (/usr/share/icons/Hayato) or standard system icons.

Debian's Adwaita ships only monochrome symbolic icons and none of this session's
names, so the image carries a small **Hayato** icon theme: rendered once to 48×48 PNGs
by `desktop/scripts/make-icons.sh`. Its `index.theme` inherits Adwaita and hicolor, so an
application that brings its own icon still shows it in colour.

The windows derive two readable roles from the theme instead of trusting it:
secondary text (a size, a date, a hint) is lifted to 4.5:1 against the window,
and a card's border to 3:1. A selected row keeps the theme's fill, adds the
accent bar and a bold label, and lifts its own text to 4.5:1 on that fill. The
theme file still writes `dim` and `selection`; the window computes what it
draws, so a palette that looks good in `foot` cannot make a menu unreadable.

The bar gets the same treatment from the template: a status colour used as a
word asks for `ok_text`, `warn_text` or `danger_text` - the palette's colour
moved toward the theme's text until it clears 4.5:1 on the background - while an
icon can keep the raw status colour, which only has to clear 3:1. A filled chip
inverts the pair (its fill is `warn_text` and its label the background colour),
so the one loud element on the line is readable on a light theme too.

## Adding things to the launcher

* **An application**: drop a `.desktop` file in `~/.local/share/applications/`.
  For a terminal program, `Terminal=true` is enough - `hayato menu apps` starts it in foot.
  This is how `org.hayato.*` entries are made (they live in `/usr/share/applications/`, shipped by the image).
* **An icon for it**: put the name in its `Icon=`, and either let the application ship the
  image or add a line to `desktop/scripts/make-icons.sh` and run it on the build host.
* **A menu or tool**: implement a native subcommand in `hayato` using `hayato-ui` design
  system components (`List`, `Picker`, `Task`, `Card`).

The menus are also browsable with a USB or Bluetooth gamepad. `hayato gamepad`
maps the pad to arrows, Enter and Escape in every `hayato-*` window, including
the Games library (a Ratatui screen: **← / →** tabs, **↑ / ↓** list, Enter
plays). The GTK + WebKit host and RetroArch keep their own input. The pad table
is in `03-shortcuts.md`; every button can be reassigned in Settings → Input →
Controller. A DualShock 4 pairs over Bluetooth (PS + Share); a DualShock 3 pairs
once over USB.

## The retirement of rofi (Spec 014)

With all surfaces running natively in the multi-call binary `hayato`, the
`rofi` package and its shell library have been removed from the shipping system:
* The `rofi` package is not installed and `~/.config/rofi/` is gone.
* All launcher (`apps`), switcher (`window`), command palette (`run`), and bar panel
  interactions execute purely via `hayato`.
* The old `rofi-*` command names are retired; the session uses `hayato-*`
  names (and `bar-*` for the bar helpers), all symlinks to `/usr/bin/hayato`.

## The migrated interactive surfaces (Spec 017)

The final 10 interactive surfaces have migrated from shell scripts into native `hayato menu <subcommand>` surfaces in the multi-call binary:

* **Wi-Fi and Network (`hayato menu net`)**: replaces `bar-net`. Scans access points with `nmcli`, displays signal strength gauge, security status, and active connection indicator. Selecting an unconfigured secured network provides masked password input (`*`). When the connection reports `portal` or `limited`, the list starts with **Sign in to this network**; Enter opens the hotel/airport page in Chromium. Headless `hayato menu net --status` outputs waybar-compatible JSON, and `--portal` prints the sign-in URL or `none`.
* **AI Agents (`hayato menu agents`)**: replaces the old agents menu. Lists configured agents (Claude Code, OpenCode, Codex, Gemini, Copilot), marks active default, manages account directories, and provides `--default` for direct session launches.
* **Places and Disks (`hayato menu places`)**: replaces the old places menu. Lists standard user directories (`~/Downloads`, `~/Documents`, etc.) and mounted filesystems; unmounted block devices are offered for one-click mounting via `udisksctl`. Headless `hayato menu places --rows` outputs tabular place entries.
* **Disk Cleaner (`hayato menu clean`)**: replaces the old clean menu. Calculates reclaimable sizes for apt archives, systemd journal logs, thumbnail cache, and user trash, requiring explicit user confirmation before purging. Headless `hayato menu clean --dry-run` prints cache estimations.
* **Process Manager (`hayato menu kill`)**: replaces the old kill menu. Lists user processes sorted by resident memory with PID and command name; typing filters the list, and selecting terminates with `SIGTERM` (with prompt to force `SIGKILL` if still alive).
* **Media Downloader (`hayato menu download`)**: replaces the old download menu. Prompts for URL (auto-filled from clipboard if available) and profile (video vs audio-only), spawning `yt-dlp` in `~/Downloads/`.
* **Keyboard Layout (`hayato menu layout`)**: replaces the old layout menu. Parses xkb `evdev.lst` and switches the active layout via Sway IPC (`swaymsg input type:keyboard xkb_layout`), persisting the choice to `~/.config/sway/config.d/90-keyboard-layout.conf`.
* **Contextual File Actions (`hayato menu file-actions <path>`)**: replaces the old file-actions menu. Offers contextual actions for browser selections: disk usage calculation (`du -sh`), archive packaging (`tar`), archive extraction, disk image loop mounting (`udisksctl loop-setup`), and ffmpeg media conversion.
* **Translate (`hayato menu translate`)**: replaces `translate`. Translates primary mouse selection or clipboard into the configured target language using Google / MyMemory fallback. Headless `--languages` and `--target-name` queries output language facts.
* **Dictate (`hayato menu dictate`)**: replaces `dictate`. Instant speech-to-text dictation toggle using `parecord`, `ffmpeg`, `whisper-cli`, and `wtype`.

Beyond those ports, **Steam Downloader (`hayato menu steam`)** looks up a Steam app ID or store link through PICS, picks Linux/Windows/macOS depots, signs in with a QR code (or uses Steam anonymously for free apps), and downloads the depots into `~/Downloads/steam/<app-id>` via `steamroom` (see `08-games.md`).
