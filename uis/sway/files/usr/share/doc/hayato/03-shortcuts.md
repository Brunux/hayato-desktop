# Shortcuts

`$mod` is **Alt** on Hayato. Window and launcher actions use **Alt+<key>** (or **Alt+Shift+<key>**),
system panels and capture tools use **Alt+Ctrl+<letter>**, and zero `Alt` shortcuts are bound
inside applications (`Tab`, `Ctrl+<key>`, and gamepad `F21`–`F23` stay completely collision-free).

The live list is **Alt+/** (`hayato menu keys`, also linked as `hayato-keys`): it is parsed from the
configuration files, so it is never stale, it can be searched, and Enter copies
the command. Every row carries a glyph as well, so the list is scanned by shape before it is
read. This page is the tour.

## A gamepad

A USB or Bluetooth controller is a second way through the menus, not a
replacement for the keyboard.

| Pad | Every Hayato window (root menu, Settings, Files, Games, …) |
|---|---|
| D-pad / left stick | arrows: move the focused row |
| A / Cross / Start | Enter: open / play |
| B / Circle | Escape: back or close |
| Select + Start | Escape |
| X | options, in the Games library |
| Y | manual, in the Games library |
| L1 | the game's folder in Files, in the Games library |

`hayato gamepad` starts at login and reads the pad from `/dev/input`; it types
the arrows, Enter and Escape into the focused `hayato-*` window with `wtype`.
The game library is one of those windows, so its tabs are **← / →**, its list
is **↑ / ↓**, and the manual it opens with **Ctrl+M** (or **Y**) scrolls with the
same arrows. X, Y and L1 are sent as **F21**, **F22** and **F23** (matching **Ctrl+O**,
**Ctrl+M** and **Ctrl+G** inside Games): bare letters type into filters, and `Alt` belongs
to Sway.
Every button can be reassigned in **Settings → Input → Controller** (or **`Ctrl+O` →
Controller** in the game library). The screen shows the pad it found, or
**No controller connected** — the table is still editable with ←/→, so a pad can
be configured before it is paired. Changes are written to
`~/.config/hayato/pad.json` and `hayato gamepad` reloads it within two seconds.

A **DualShock 4** is already covered by the defaults and pairs over Bluetooth:
hold **PS + Share** until the light bar flashes, then choose **Wireless
Controller** in Settings → Network → Bluetooth. A **DualShock 3** has no
pairing mode and pairs once over USB instead: plug it in, press **PS**, unplug
it and press **PS** again (BlueZ's sixaxis support stores this machine's
address). `06-troubleshooting.md` has the checks when a pad does nothing.

The HTML game host and RetroArch keep their own input (the browser Gamepad API
and udev), and a plain `foot` shell and other applications are deliberately not
mapped.

## Getting around

| Keys | Does |
|---|---|
| Search key | launcher: every application, narrowed by typing (the same menu as Alt+D) |
| Alt+Search | file search: every file under your home, narrowed by typing (Enter opens it, Enter on a folder browses there) |
| Alt+Shift+F | the file manager in a window (Hayato Files): drag and drop, several files at once, rename, the trash |
| Alt+D | launcher: applications (the Search key opens the same menu) |
| Alt+Space | the root menu (the bar's menu button, on the keyboard) |
| Alt+Tab | window switcher |
| Alt+Shift+D | command palette (`$PATH`; Shift+Enter runs it in foot) |
| Alt+/ | every key binding, searchable, Enter copies the command |
| Alt+Shift+/ | Learn: interactive OS manual rendered with glow (`01`–`10`) |
| Alt+Ctrl+F | files: browse a directory with a preview, Enter opens the file, Tab acts on the row |
| Search+Shift | every file under your home (`hayato-find`): filtered while it is found, a preview on the right, Enter opens the file |
| Alt+Ctrl+G | search inside the files: ripgrep over your home, Enter shows the file at the matching line |
| Alt+Ctrl+D | developer: export your profile (keys, configs, packages) encrypted to a disk, restore one, or save a diagnostics bundle |
| Alt+Ctrl+T | translate the selected text (or the clipboard): the answer is copied, and the card names the direction |
| Alt+O | settings: the radio switches, night light, touchpad, rotation, display arrangement |
| Alt+Ctrl+Shift+D | bring the internal panel back when the screen is black (no menu needed: it works with nothing on screen) |
| Alt+Ctrl+N | notifications: the history, do-not-disturb, copy one |
| Alt+Shift+N | notes: quick Markdown (`editxr`), `xournalpp` ink notes, PDF signing |
| Alt+Shift+P | software catalog (`hayato menu software`) |
| Alt+Shift+V | VPN status & profiles (`hayato menu vpn`) |
| Alt+C | calculator: type it, Enter copies the result (`Ctrl+Y` copies directly too) |
| Alt+Ctrl+V | clipboard history: Enter puts an entry back, `Del` deletes it, `Ctrl+S` shares it via Hayato Share, `Ctrl+W` saves images |
| Alt+Ctrl+R | **Hayato Studio**: screen recording, webcam video, photo snap, and Live Recording HUD (also reachable by clicking the pulsing REC icon on Waybar) |
| Alt+M | **Hayato Cassette**: toggle the floating scratchpad music player (local library & Spotify; `09-music.md`) |
| Alt+Ctrl+E | emoji: type a name, Enter inserts the glyph at the cursor, `Ctrl+Y` copies it |
| Alt+Return | terminal (foot) |
| Alt+Shift+Return | the browser (default via `hayato-browser`, `chromium` fallback) |
| Alt+Q | close the focused window |
| Alt+Shift+C | reload the Sway configuration |
| Alt+Shift+E | exit the session (asks first) |
| Alt+grave | agent console: the default coding agent in a drop-down terminal (the same key hides it) |
| Alt+R | resize mode (arrows, Return or Escape to leave) |

The **Search key** (`Super_L` tap) opens **Menu** (`bar-menu`), the hardware
alias of **Alt+Space**: search tools, settings, apps, or ask a question from one
place. **Alt+D** opens **Applications** (`.desktop` entries only).

**Alt+Ctrl+G** opens **Files · Find** (`hayato menu files --tab find`) for live
filename search across `$HOME`; press **Ctrl+3** inside the window to switch to
**Contents** (`rg` text search inside files), or **Ctrl+1** for **Browse** and
**Ctrl+4** for **Places**.

**Alt+I** opens **Capture · Scan** (`hayato capture --tab scan`), **Alt+Ctrl+R**
opens **Capture · Record** (`hayato capture --tab record`), and **Alt+Shift+S**
takes a quick area screenshot. Nine legacy duplicate or rare chords
(`Alt+Ctrl+M`, `Alt+Ctrl+D`, `Alt+Shift+P`, `Alt+Ctrl+S`, `Alt+Ctrl+Shift+S`,
`Alt+Ctrl+Esc`, `F20`, `Search+Alt`, `Search+Shift`) are intentionally left
unbound for one release.

**Alt+Shift+F opens the file manager in a window** (**Hayato Files**), the Shift
variant of the Files key (`Alt+Ctrl+F` above) and the same window the root menu
(**Alt+Space**) and the launcher call **Files (window)**. It is what a list
cannot do - drag a file onto a folder, select several, rename in place, send to
the trash - and it opens a file with the rules above, so a double click lands
where Enter in either search lands.

The Search key's own three bindings are *release* bindings: Search alone opens
the launcher, Alt+Search the file list and Search+Shift the terminal search, and
which one fires is decided by the modifiers still down when Search comes up.
Release Shift first and the launcher opens, which answers a narrower question
rather than the wrong one.

**Alt+Ctrl+T translates what you selected.** The mouse selection *is* the text,
so the gesture is highlight-then-key in any window - foot, the browser, a
document - and with nothing selected it takes the clipboard. Everything goes
into the language **Settings → Translate** sets (English until it is set), the
translation is copied to the clipboard, and a long one opens in a read window
with the selection underneath it. `04-software.md` § Translate has the rest: the
two engines, what happens offline, and why `translate-shell` is not on the card.

**Alt+Ctrl+M is the local model.** It opens a model that runs on this machine -
no network, no account, one window - and the root menu's AI group carries the
same window as **Local model**. It runs four threads on purpose: eight measured
6.67 tokens/s on this chip against 11.19 for four. The weights are not shipped
(1.2 GB each), so the first use is `hayato-model --fetch`, which downloads the
recommended one and checks it against its pin. `04-software.md` § A local model
has the numbers, what it will not do, and why the answer arrives without a
thinking block.

**Alt+Ctrl+D is the developer menu**, and it is about your account rather than
the machine. *Export my profile* packs `~/.ssh`, `~/.gnupg`, the dotfiles and the
configuration of the tools this image ships into one archive on a disk you pick -
encrypted with a passphrase, because those are private keys - and writes a
manifest beside it. *Restore a profile* is the way back: it lists the archives it
can see, backs up the current profile first, and overwrites only what the
archive carries, so the wrong archive is undoable. *Save a diagnostics bundle*
collects the system report, this boot's journal and the hardware facts into one
file to attach to a bug report. `04-software.md` § *Your profile, on a stick*
has what is inside, what is deliberately not, and the command to do it from a
terminal (or over ssh).

## Keys inside every window

Every Hayato window answers the same keys for the same verb. The key bar at the
bottom writes a Ctrl chord as `^X` (`^Y` is **Ctrl+Y**); this manual writes it
out.

| Keys | Does |
|---|---|
| Esc | one step back: clear the filter, leave the sub-view, then close the window |
| Ctrl+C | cancel and close the window (it never copies) |
| Ctrl+Y | copy (a bare `c` also copies on detail views such as About, QR and Lens; on a copy picker such as Clipboard or Emoji, Enter copies) |
| Ctrl+S | share (save, inside a form) |
| Ctrl+R | refresh or rescan, and nothing else |
| Tab | the row's actions, or the action strip |
| Del | delete the item |
| type | filter the list |

The exceptions are named where they live: in the Files window (`Alt+Shift+F`)
`Ctrl+C` copies files, as in every GTK program, `Ctrl+Y` copies their path, and
Esc clears the filter, then the selection, without closing the window; a web
game swallows Esc, so `Ctrl+Q` leaves it. Keys that moved in v0.7.x:
Notifications **Restore** is `Ctrl+Z`, Greeter settings **Reset defaults** is
`Ctrl+U`, the VPN form's **reveal** is `Ctrl+T`, Wi-Fi **Share QR** is `Ctrl+S`,
Connect's **pairing QR** is `Ctrl+K`, and in Games the folder is `Ctrl+G`,
favourite `Ctrl+B` and rescan `Ctrl+R`.

## Panels, lock and power

These are the bar's panels and session controls on the keyboard:

| Keys | Does |
|---|---|
| Alt+Ctrl+A | audio output (sinks, volume per application, and the two mutes) |
| Alt+Ctrl+B | Bluetooth (scan, connect, disconnect) |
| Alt+Ctrl+W | network (Wi-Fi list, strongest first) |
| Alt+Escape | power menu: lock, suspend, hibernate, log out, reboot, shut down |
| Alt+Ctrl+L | lock the screen (the Lock key does the same and then suspends) |
| Alt+Ctrl+X | dictation on/off (the notification stays while it records; press again to stop) |
| Alt+Ctrl+M | the local model: Qwen3.5-0.8B on this machine, offline (see `04-software.md` § A local model) |
| Alt+Shift+A | agents (launch, accounts, install) |
| Alt+grave | the agent console: the default agent in a drop-down terminal, hidden again by the same key |
| Alt+O | settings: Wi-Fi and Bluetooth radios, night light, do-not-disturb, touchpad, tablet mode, rotation, display arrangement |
| Alt+Ctrl+Shift+D | the internal panel back on, with nothing on screen: the way out of a black screen (it runs a sway command, not a menu) |
| Alt+Ctrl+N | notifications: history, do-not-disturb, copy |
| Alt+Shift+N | notes: quick Markdown, ink notes, and PDF signing |
| Alt+Shift+P | software catalog |
| Alt+Shift+V | VPN status and profiles |
| Alt+Comma | act on the newest notification: its default action, its file's folder, or dismiss |
| Alt+Shift+Comma | dismiss the newest notification |
| Alt+Ctrl+Comma | clear the visible notification stack |
| Alt+C | calculator |
| Alt+Ctrl+V | clipboard history (`Enter` copies back, `Del` deletes, `Ctrl+S` shares, `Ctrl+W` saves images) |
| Alt+Ctrl+E | emoji picker (`Enter` inserts, `Ctrl+Y` copies only) |
| Alt+Shift+Escape / Alt+Ctrl+Escape | lock then suspend / suspend |

**An idle screen is three steps, not one.** After 2½ minutes the Hayato wordmark
starts looping; at five minutes the session locks; at six the panel itself goes
dark (DPMS), which is what actually saves the battery on a lit LCD. Any input
ends the wordmark at once - a key, a moving mouse, a tap on the screen - and the
same input brings the panel back on. The lock is the one step that answers
typing only: nothing on the lock surface reads the pointer, so there a mouse
move turns the screen back on and the password is what ends it.

Two applications are exempt while they are being watched: a **fullscreen video or
presentation** in Chromium or the document reader, and a video in **mpv**. They ask
the compositor to keep the screen awake, so the lock does not interrupt a film.

The **coffee cup on the bar** is the manual switch: while it takes the accent
colour of the current workspace the screen stays awake (a long download, a
recipe, a page you are reading from across the room), and a click on it dims
it, which means "let it sleep". It is the bar's own module and it starts
nothing.

## Windows

| Keys | Does |
|---|---|
| Alt+arrows (or Alt+H/J/K/L) | focus |
| Alt+Shift+arrows | move the window |
| Alt+1..0 | go to a workspace |
| Alt+Shift+1..0 | move the window there |
| Alt+B / Alt+V | split horizontally / vertically |
| Alt+S / Alt+W / Alt+E | stacking / tabbed / toggle split |
| Alt+F | fullscreen |
| Alt+Shift+Space | toggle floating |
| Alt+A | focus the parent container |
| three-finger swipe left/right | previous / next workspace (touchpad) |
| three-finger swipe up/down | next / previous tab in browser: Ctrl+Tab and Ctrl+Shift+Tab |

**Alt+Q closes the focused window**, and it is the key to remember for the
windows the About menu holds open: **The full picture** (fastfetch), **Boot
time** and **Devices** start a terminal that stays up until it is dismissed, and
each one ends with "close this window with Alt+Q". That is sway's own close
binding, the same one every other window answers to; foot's built-in close key
did not reach these windows on this keyboard, so the footer names the session's
key instead.

**The touchpad carries four three-finger swipes.** Left and right switch
workspaces. Up and down go to the next and the previous tab of **Chromium**
(and Firefox/LibreWolf if installed), because they type **Ctrl+Tab** and
**Ctrl+Shift+Tab** into it, and they do nothing at all in any other window: sway
checks that the focused window is a browser before it starts anything, so the
filter costs nothing when it is not. That is deliberate - a swipe that typed
Ctrl+Tab into every application would be a keyboard nobody asked for, and in a
terminal Ctrl+Tab means something else.

The keys themselves are typed with `wtype` (the same virtual keyboard the emoji
picker and dictation use), which is what makes them real for the focused window;
if it is missing the swipe completes and nothing happens, and `check-desktop.sh`
says so. A browser started under Xwayland (`--ozone-platform=x11`) has no
Wayland app id, and therefore gets no gesture: run it with `/etc/chromium.d/hayato`
Wayland defaults (`--ozone-platform-hint=auto`) and the swipes work.

## Sound, light and screenshots

| Keys | Does |
|---|---|
| the volume keys (or F1/F2 with the Search key) | volume -5% / +5% |
| Mute | mute · **Shift+Mute**: switch the audio output |
| the brightness keys (or F3/F4 with Search) | brightness -5% / +5% |
| Alt+Shift+S / Alt+Ctrl+Shift+S / Alt+Ctrl+S | screenshot area / full screen / copy area (each one says so in a notification: the file, or the clipboard) |
| Alt+Ctrl+C | capture menu: screenshot, annotate, OCR, QR code, record the screen |

**The volume and brightness keys draw an overlay** - a notification card with the
level as a bar, the icon for what changed and "Muted" when that is the answer. It
replaces itself on every press (holding the key moves one bar instead of stacking
twenty) and it is the only feedback that survives a fullscreen window, which is
where the bar's own number is covered. The card is the session's own notification
system - no extra program runs - and pressing a key while an overlay is up only
updates it.

**Volume per application** lives inside the audio panel itself (`Alt+Ctrl+A`), with
native sliders per playback stream and recording input alongside the output sinks
and mute toggles, so switching where an app plays stays in one window.

A saved screenshot goes to **`~/Pictures/Screenshots/<today>/`**, under the name
grimshot generates (`2026-10-21T18-04-11.png`), which is the name the
notification shows. Generated QR codes (**Make a QR code**, or **Share QR** in
Wi-Fi, which is **`Ctrl+S`** in the network list) save to the same daily folder
(`qr-<timestamp>.png` or `wifi-qr-<timestamp>.png`) when you press **`s`** (or
**`Ctrl+S`** in the QR window), **`Ctrl+Y`** (or **`c`**) copies the payload, and
**`o`** (or **`Ctrl+O`**) opens the saved file or folder. The capture menu's last row opens that folder.

Dictation (`Alt+Ctrl+X`) supports both **push-to-talk** and **hands-free**
capture without ever stealing focus from the window where the text will be typed:
* **Hold `Alt+Ctrl+X`** while speaking and **release** to immediately transcribe
  on the four Cortex-A76 performance cores (`taskset -c 4-7 whisper-cli -t 4`)
  and type the result into the focused window.
* **Tap `Alt+Ctrl+X` briefly** or pick **Dictation** from the root menu
  (`Alt+Space`) to record hands-free. Stop and transcribe at any time by
  clicking **`Stop & Transcribe`** (or **`Cancel`**) on the persistent
  notification card, clicking the **`⠋ Dictation · Recording`** spinner on the
  top bar, picking **Stop dictation** in the root menu, or pressing
  `Alt+Ctrl+X` again. The notification morphs in-place from *Recording* to
  *Transcribing…* and finally to the text it typed (also copied to the
  clipboard).

The top row of this keyboard sends action keys, not F1-F12: keyd turns
**Ctrl+Alt+top row** into virtual terminals 1-10 and **Search+top row** into
F1-F10. Without keyd there would be no way to reach a VT on this machine.

## Tablet mode

Fold the keyboard all the way back and the machine becomes a tablet: the
on-screen keyboard comes up over the bottom of the screen, the touchpad **and
the physical keyboard** are turned off (the touchpad is on the back now, and the
folded keys are under the screen, where a keystroke is a keystroke), and the
screen turns with the device. The rotation is read from the accelerometer once a
second and only while the keyboard is detached, so nothing about it runs in
laptop mode. Fold it back and all of it undoes itself, with the screen upright
again.

The keyboard is only switched off once the on-screen one is confirmed running,
so a keyboard that fails to start leaves you the physical one instead of only
the touchscreen. Lock still suspends the machine in tablet mode: logind reads
`/dev/input` itself, so the key reaches it even while sway has the keyboard
switched off.

The volume and power keys and the tablet switch are one device
(`cros_ec_buttons`), so the mode cannot simply switch "every keyboard" off: the
device would be suspended with the keys and folding the keyboard back would
never be seen. It names the typing keyboards one by one instead and leaves that
device alone, which is why the volume keys still work and the mode can always be
left. If it ever stays on after folding the keyboard back, **Settings → Tablet
mode** (or `~/.config/bin/tablet-mode off`, typed on the on-screen keyboard)
puts everything back, and `check-system.sh` FAILs when the switch itself is
suspended.

If the screen comes up **upside down**, or turns the wrong way, the accelerometer
in your unit's panel disagrees with the built-in mapping: **Settings → Calibrate
rotation** (only listed while tablet mode is on) reads the sensor in the pose you
are holding - screen facing you, upright - and stores it in
`~/.config/hayato/tablet.conf`, so the four positions are derived from your unit
from then on. It needs no rebuild. `~/.config/bin/tablet-mode calibrate` is the
same thing from a terminal, `tablet-mode calibration` says which mapping is in
use, and deleting the file goes back to the built-in one.

| Action | Does |
|---|---|
| the keyboard folded back | on-screen keyboard up, touchpad and keyboard off, the screen follows the device |
| the keyboard back in place | keyboard gone, both inputs back, screen upright |
| Settings → Tablet mode | the same switch from the mouse, when the keyboard is already detached and the mode did not follow |
| Settings → Calibrate rotation | (tablet mode only) teach it which way your unit's accelerometer says is up |
| Settings → Rotation | turn the screen by hand, four positions (this is not tablet mode, and it stays) |

The keyboard is `wvkbd` drawn in the session's palette and font. Its letters
layer is the mobile-international one, so accented characters are one **Cmp**
away: `Cmp` then `a` opens that key's variants (`á`, `à`, `â`, `ä`…) and the one
you tap is what gets typed; `Cmp` then `?` is how `¿` is reached. It types into
the focused window through the virtual-keyboard protocol, which is why it works
in foot, Chromium and the menu prompts alike.

The keyboard is **opaque**: with transparency the window underneath showed
through the keys, which is the opposite of what a keyboard is for. Folding it
back always leaves the screen upright, even after a session that died in tablet
mode - the rotation is undone by asking the compositor for the focused output,
not by reading the mode's state directory, which such a session takes with it.

## Quick reference summary

| Action | Shortcut |
|---|---|
| terminal | **Alt+Return** |
| apps | **Alt+D** or the **Search key** |
| root menu | **Alt+Space** |
| window switcher | **Alt+Tab** |
| keybindings | **Alt+/** (`Alt+K` is vim focus up, `Alt+Shift+K` moves the window) |
| learn / manual | **Alt+Shift+/** |
| settings / control centre | **Alt+O** |
| software / VPN / notes | **Alt+Shift+P** / **Alt+Shift+V** / **Alt+Shift+N** |
| calculator | **Alt+C** |
| notifications | **Alt+Ctrl+N** |
| clipboard history | **Alt+Ctrl+V** |
| emoji picker | **Alt+Ctrl+E** |
| dictation | **Alt+Ctrl+X** |
| agents | **Alt+Shift+A** |
| agent console (drop-down terminal) | **Alt+grave** |
| theme picker / next theme / next wallpaper | **Alt+Shift+T** / **Alt+Ctrl+Shift+T** / **Alt+Shift+W** |
| close window | **Alt+Q** |
| floating | **Alt+Shift+Space** |
| lock | **Alt+Ctrl+L** (and the Lock key) |
| power menu | **Alt+Escape** |
| audio / Bluetooth / network panels | **Alt+Ctrl+A** / **Alt+Ctrl+B** / **Alt+Ctrl+W** |
| browser | **Alt+Shift+Return** (`hayato-browser` / `chromium`) |
| screenshot (quick area) | **Alt+Shift+S** |
| capture hub (Shot, Record, Camera, Scan, Colour) | **Alt+Ctrl+C** |
| Capture · Record / Music / Capture · Scan / Share | **Alt+Ctrl+R** / **Alt+M** / **Alt+I** / **Alt+Ctrl+U** |
| files | **Alt+Ctrl+F**: Files hub (`Browse`, `Find`, `Contents`, `Places`); **Alt+Ctrl+G**: `Files · Find`; **Alt+Shift+F**: Filer (GTK4) |
| fullscreen | **Alt+F** |
| volume, brightness, media keys | **XF86 keys** |
| workspaces | **Alt+1..0** and three-finger swipe |
| layouts | **Alt+S** / **Alt+W** / **Alt+E** (stacking / tabbed / split) |

Clipboard history (`Alt+Ctrl+V`) is backed by `cliphist` fed by `wl-paste --watch`
— the one resident user process this session keeps (~2 MB) — and the emoji picker
(`Alt+Ctrl+E`) inserts via the clipboard plus a virtual `Shift+Insert`.

Everything else lives in the root menu (`Alt+Space`): Places, Media, Date & time,
Free space, Activity, Remote login, DNS, Packages, Colour, Reminders, and **Help**
(`hayato menu help`, with tabs `Manual`, `Keys`, `Tour`, and `About` — switch with
`Ctrl+1..4` or `Ctrl+PgDn`/`Ctrl+PgUp`). Press `Alt+Space`, type a few letters of
the name, and press Enter.

## In-window keys (`?`)

Inside any Hayato window, pressing **`?`** (when not typing into a filter or text
field) replaces the body with **Keys in this window**: every key hint the screen
exposes (including hints the bottom key bar dropped with `…`), the standard
in-window verbs (`Esc` back/close, `Ctrl+C` hard cancel, `Ctrl+Y` copy, `Ctrl+S`
share/save, `Ctrl+R` refresh, `Tab` row actions, `Ctrl+1..N` hub tabs), and
session shortcuts. Press **`?`** or **`Esc`** to return; press **`Alt+/`** at any
time for the full keybinding index (`Help · Keys`).

## Waybar click contract

Every pill on the top bar follows one rule: **left-click** opens the tool (or its
hub tab), and **right-click** performs the one quick action named in its tooltip:

| Module | Left click | Right click |
|---|---|---|
| `H_` brand | Menu | All tools |
| `network` / `bluetooth` / `pulseaudio` | Wi-Fi / Bluetooth / Sound | toggle Wi-Fi / toggle BT / mute |
| `vpn` / `vnc` | VPN / Screen sharing | disconnect / stop serving |
| `connect` | Share · Phone | stop listening |
| `rec` | Capture · Record HUD | stop recording |
| `drives` | Files · Places | eject drives |
| `cassette` | Music (Cassette) | play / pause |
| `updates` | Software · Updates | refresh update count |
| `sysmon` | Activity (`hayato menu kill`, `^B` opens `btop`) | Free space (`ncdu ~`) |
| `battery` / `backlight` | Power / Displays | Settings › Power & Idle / toggle night light |
| `keyboard-layout` | next layout | Settings › Input |

## Gamepad verbs (`F21` / `F22` / `F23`)

`hayato gamepad` maps controller buttons to the standard Hayato window verbs
handled by `hayato-ui` on every screen:

* **`F21`** (Options) — row actions / action strip (`Tab`)
* **`F22`** (Manual) — toggle the **`?`** in-window key help overlay
* **`F23`** (Next tab) — advance to the next hub tab (`Ctrl+PgDn`)
