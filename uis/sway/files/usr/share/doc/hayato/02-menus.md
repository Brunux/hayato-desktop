# Menus & the `hayato` Framework

Every menu, launcher, picker, studio, and wizard in Hayato runs inside a single native Rust/Ratatui binary: `/usr/bin/hayato`. Legacy `hayato-*` and `bar-*` names remain as symlinks to `/usr/bin/hayato` so bindings, `.desktop` files, and scripts keep working seamlessly. Nothing stays resident after a menu closes.

## At a glance

| Shortcut | Command (`hayato`) | Window | What it opens |
|---|---|---|---|
| **Alt+Space** / **Search** | `hayato menu` (`bar-menu`) | Studio | Root menu: 20 curated rows across 6 groups + search across all tools, Settings rows, apps, themes, and AI |
| **Alt+D** | `hayato menu apps` (`hayato-apps`) | Pick | Applications launcher (`.desktop` entries with frecency ranking) |
| **Alt+Tab** | `hayato menu window` (`hayato-window`) | Pick | Open window switcher (focus or close via Sway IPC) |
| **Alt+Shift+D** | `hayato menu run` (`hayato-run`) | Pick | Command runner over `$PATH` (`Shift+Enter` runs in `foot`) |
| **Alt+/** | `hayato menu keys` (`hayato-keys`) | Studio | Searchable live keybinding table parsed from Sway config |
| **Alt+Shift+/** | `hayato menu learn` (`hayato-learn`) | Studio | Interactive manual (`01`–`13`) and system `man` pages |
| **Alt+O** | `hayato menu settings` (`hayato-settings`) | Studio | Unified Settings control center |
| **Alt+Escape** | `hayato menu power` (`hayato-power`) | Compact | Lock, suspend, hibernate, log out, reboot, shut down |
| **Alt+Ctrl+F** | `hayato menu files` (`hayato-files`) | Studio | TUI file browser with previews and tabs (`Browse`, `Find`, `Contents`, `Places`) |
| **Alt+Ctrl+G** | `hayato menu files --tab find` | Studio | Live file search across `$HOME` (`Ctrl+3` switches to `Contents`) |
| **Alt+Shift+F** | `hayato-filer "$HOME"` | GTK4 | Graphical file manager (drag-and-drop, trash, multi-select) |
| **Alt+Ctrl+C** | `hayato capture` (`hayato-capture`) | Studio | Capture hub: Shot, Record, Camera, Scan, Colour |
| **Alt+I** | `hayato capture --tab scan` | Studio | Local OCR, QR/barcode, URL cleanup, translate, save to Notes |
| **Alt+Ctrl+R** | `hayato capture --tab record` | Studio | Screen recording, webcam video, photo snap, and Live HUD |
| **Alt+Ctrl+U** | `hayato share` (`hayato-share`) | Wide | Share Sheet: LAN QR web card, LocalSend v2, offline QR, Phone |
| **Alt+M** | `hayato-cassette --toggle` | Scratchpad | Music player (local library and Spotify; see [Music](09-music.md)) |
| **Alt+Shift+N** | `hayato menu notes` (`hayato-notes`) | Studio | Markdown notes (`~/Documents/Notes`), ink notes, PDF signing |
| **Alt+C** | `hayato menu calc` (`hayato-calc`) | Compact | Live expression calculator (`Enter` copies the result) |
| **Alt+Ctrl+V** | `hayato menu clip` (`hayato-clip`) | Pick | Clipboard history (`Enter` copies back, `Del` deletes, `Ctrl+S` shares) |
| **Alt+Ctrl+E** | `hayato menu emoji` (`hayato-emoji`) | Pick | Emoji picker (`Enter` inserts via `wtype`, `Ctrl+Y` copies) |
| **Alt+Ctrl+N** | `hayato menu notify` (`hayato-notify-history`) | Pick | Notification history, restore (`Ctrl+Z`), and Do Not Disturb |
| **Alt+Shift+V** | `hayato menu vpn` | Pick | WireGuard and OpenVPN client over NetworkManager |
| **Alt+Shift+T** | `hayato menu theme` (`hayato-theme-picker`) | Studio | Dual-pane theme and wallpaper picker with live preview |
| **Alt+Shift+A** | `hayato menu agents` (`hayato-agents`) | Studio | AI coding agents selector, accounts, and installer |
| **Alt+grave** | `hayato quake` (`hayato-quake`) | Drop-down | Toggle the scratchpad agent console |
| **Alt+Ctrl+T** | `translate` (`hayato menu translate`) | Pick | Translate mouse selection or clipboard |

> [!NOTE]
> The legacy `rofi` package and `rofi-*` shell scripts have been completely removed. Every picker and launcher runs natively inside `hayato`, using floating `foot` windows with deterministic app-ids and sizes declared in the command table.

## The root menu (`Alt+Space`)

**Alt+Space** (or tapping the **Search key**) opens a curated 20-row menu organized into six groups, with an adaptive **Recent** slot on wider screens (promoted from `~/.local/state/hayato/frecency.json` after the 3rd launch, plus `Install Hayato` on live media or `Stop recording` while Studio records):

| Group | Fixed rows |
|---|---|
| **Work** | Terminal, Browser, Files, Filer, Notes, Reminders |
| **Capture & Share** | Capture, Share, Clipboard |
| **Play** | Music (Cassette), Games, Steam |
| **AI** | Agents, Ask, Dictation |
| **System** | Settings, Software, Help |
| **Session** | Power, All tools |

Start typing to search across **all five tiers** immediately — no separate command palette key needed:

1. **Tools** — every Hayato tool, including entries outside the fixed 20 rows (such as **Streaming** for DLNA/UPnP TV casting, **Places**, **Free space**, **Activity**, **DNS**, **Time zone**, **SSH**, **VNC**, **Developer**, **Download**, **Colour**, **Packages**, **About**, and **Welcome / Tour**).
2. **Deep links** — hub tabs (`Capture › Record`, `Files › Contents`, `Share › Phone`, `Software › Updates`, etc.) and every **Settings** row (`Settings › Network`, `Settings › Display & Sound`, etc.), deduplicated across tiers.
3. **Applications** — `.desktop` entries scanned asynchronously in the background.
4. **Themes** — all 17 built-in presets (`Theme: tokyo-night`, `Theme: nord`, ...).
5. **Ask fallback** — after 3+ characters, `Ask <agent>: "<query>"` appears at the bottom.

Inspect the full static index headlessly with:

```sh
hayato menu all            # open the full grouped command directory (alias: menu palette)
hayato menu --rows --all   # print the static index as text
```

**Power** (`Alt+Escape` or the **Power** row) lists Lock, Suspend, and Hibernate (immediate), followed by Log out, Reboot, and Shut down (each asks once more with **Cancel** pre-selected).

## Ask (single-question AI)

**Ask** (root menu → **Ask**, or `hayato ask` in a terminal) sends one question to your default coding agent (Claude Code or OpenCode; falls back to OpenCode when another agent is selected).

- Only your question leaves the machine: the agent runs once inside an empty temporary directory under `$XDG_RUNTIME_DIR` with no workspace files and no saved session.
- Press `Enter` to send, `c` to copy the answer, and arrow keys to scroll.
- Nothing stays running after you press `Esc` or `Ctrl+C`; any helper process started for the question is terminated immediately.

See [Agents](07-agents.md) for configuring coding agents, accounts, and offline local models.

## Files, search, and places

Hayato gives you both a fast keyboard-first TUI browser and a full GTK4 window, both sharing the same file-opener rules (`hayato open` / `hayato-view`):

| Entry point | Command | Best for |
|---|---|---|
| **Alt+Ctrl+F** | `hayato menu files` | Browsing folders with inline previews (sixel images/PDFs/video frames, text previews, folder counts) |
| **Alt+Ctrl+G** | `hayato menu files --tab find` | Live filename search across `$HOME` (`Ctrl+1` Browse, `Ctrl+2` Find, `Ctrl+3` Contents via `rg`, `Ctrl+4` Places) |
| **Alt+Shift+F** | `hayato-filer "$HOME"` | Drag-and-drop, multi-select, inline rename, and FreeDesktop Trash |
| Direct CLI | `hayato menu grep` / `hayato menu find` | Jumping straight to `ripgrep` content search or uncapped `fd` file walk |

- Press `Tab` on any row in `hayato menu files` to open contextual **file actions** (`hayato menu file-actions`): measure folder size, pack/unpack archives, loop-mount disk images, convert media with `ffmpeg`, copy path, or open a terminal there.
- `hayato menu files` remembers the last visited folder in `~/.local/state/hayato/files-last`.
- **Places** (`hayato menu files --tab places` or `hayato menu places`) lists user folders, mounted drives, unmounted removable disks (one-key mount), **Eject drive** (`Ctrl+E` or `Delete`, naming blocking processes via `fuser`), **Auxiliary swap** (`hayato menu swap`), and **Format a disk** (`hayato menu format`, exFAT/ext4, refusing system/boot/built-in disks).

Read [Files & Filer](10-files.md) for the full guide.

## Capture, Share, and Connect

- **Capture** (**Alt+Ctrl+C**, `hayato capture`) unifies still screenshots (`grimshot` + `swappy`), screen/webcam recording (`wf-recorder` with PipeWire mic/system/both audio and webcam PiP), camera snaps, OCR (`tesseract`), QR/barcode reading (`zbarimg`), QR generation (`qrencode`), and pixel color picking (`slurp -p` + `grim` + `ffmpeg`). See [Capture](11-capture.md).
- **Share** (**Alt+Ctrl+U**, `hayato share`) sends files, folders (auto-ZIP), clipboard text, Lens captures, notes, or stdin over a themed LAN QR web page (plain HTTP, 5-minute TTL, private `0600` uploads), zero-daemon LocalSend v2 (pinned TLS fingerprints), or instant offline QR. See [Share](12-share.md).
- **Connect** (`hayato connect`) provides an opt-in, zero-daemon phone workspace combining native **KDE Connect** (certificate-pinned) and an embedded TLS/WSS web app with QR pairing and 6-digit SAS verification. Per-device capability switches live in `~/.config/hayato/connect/devices.json`.

> [!WARNING]
> **Share** uses plain HTTP on your local Wi-Fi so phones open it without a certificate warning. Links expire after 5 minutes and are visible to anyone on the same network. Use **Connect** (encrypted TLS/WSS) for private transfers.

## Everyday utility menus

| Tool | Command | Highlights |
|---|---|---|
| **Clipboard** | `hayato menu clip` (**Alt+Ctrl+V**) | Backed by `cliphist` (`wl-paste --watch`, ~2 MB resident); toggle/clear in Settings → System → Clipboard history. `Ctrl+T` cleans tracking URLs or formats JSON; `Ctrl+W` saves images to `~/Pictures/clipboard/`. |
| **Emoji** | `hayato menu emoji` (**Alt+Ctrl+E**) | ~1,300 glyphs filtered against `fonts-noto-color-emoji` (`~/.config/emojis.tsv`); `Enter` inserts via `wtype` (`Shift+Insert`), `Ctrl+Y` copies only. |
| **Translate** | `translate` (**Alt+Ctrl+T**) | Translates primary mouse selection (or clipboard) into the language set in **Settings → Translate** (default: English) via Google `clients5` with MyMemory fallback. |
| **Download** | `hayato menu download` | Single video or audio-only (`.m4a`) download into `~/Downloads` via `yt-dlp` (`--no-playlist`, `--no-mtime`) as a stoppable task. |
| **Reminders** | `hayato menu remind` | Transient `systemd-run --user --collect` timers (delays, dates `YYYY-MM-DD HH:MM`, daily, weekday, weekly, or monthly 1–28), validated with `systemd-analyze calendar`. |
| **Colour** | `hayato menu colour` (`hayato-color`) | Picks a pixel `#rrggbb` with `slurp -p` + `grim` + `ffmpeg`, and lists the active theme's swatches. |
| **DNS** | `hayato menu dns` (`hayato-dns`) | Sets IPv4 DNS on the active NetworkManager connection (DHCP, Cloudflare, Google, Quad9, AdGuard, or custom) and reads back what is active. |
| **Time zone** | `hayato menu tz` (`hayato-tz`) | Filters `timedatectl list-timezones` and toggles `systemd-timesyncd`. |
| **Software & Packages** | `hayato menu software` / `hayato menu pkg` | Curated catalog, Installed, Updates, Cleanup, and raw APT search with `--no-install-recommends` and safety guards. See [Software](04-software.md). |
| **VPN** | `hayato menu vpn` (**Alt+Shift+V**) | Native WireGuard (`.conf`) and OpenVPN (`.ovpn`) manager over NetworkManager with keygen, clipboard paste, and Waybar indicator. See [The system](05-system.md#vpn-wireguard--openvpn). |
| **Activity** | `hayato menu kill` (`hayato-kill`) | User processes sorted by RAM with live memory gauge (`SIGTERM`/`SIGKILL`; `Ctrl+B` opens `btop`). |
| **Free space** | `hayato menu clean` (`hayato-clean`) | Measures and cleans APT cache, journal logs, thumbnails, and trash (`--dry-run` supported). |
| **Developer** | `hayato menu dev` (`hayato-dev`) | Encrypted profile export/restore (`hayato-profile`) and diagnostics bundle creation. |
| **About** | `hayato menu about` (`hayato-about`) | Model, build revision, kernel, uptime, memory/swap, disk, battery, compositor, and `fastfetch` launcher. |
| **Streaming** | `hayato streaming` | Cast local files or URLs to a DLNA/UPnP TV. See [Streaming](13-streaming.md). |
| **Steam** | `hayato menu steam` | Look up Steam depots via PICS and download into `~/Downloads/steam/<app-id>`. See [Games](08-games.md). |

## Busy states and task screens

Long-running operations report progress in two places so clicks never feel lost:

- **Toast + bar spinner (`busy` / `bar-busy`)**: a persistent `hayato-notify` card plus a braille spinner on Waybar. Clicking the spinner stops stoppable tasks (Wi-Fi scan/join, Bluetooth scan, Free space walk, active Dictation recording). Operations that should not be interrupted mid-flight (APT installs, DNS reactivation, radio toggles) say so instead.
- **Task screen (`hayato task attach <id>`)**: full checklist, progress bar, and scrollable live log stored under `~/.local/state/hayato/tasks/<id>.{json,log}`. Press `s` to stop a stoppable task (`SIGINT`, then `SIGTERM`), `Esc`/`q` to detach without cancelling, `l` to focus the log, and `c` to copy a failure message.

```sh
busy start demo Demo 'Working…' system-run
# ... work ...
busy end demo 'Finished'     # or: busy fail demo 'Reason'
```

## Themes, icons, and accessibility

`hayato theme` manages **17 built-in palettes** (default: `tokyo-night`), updating `foot`, `waybar`, `hayato-notify`, `starship`, `btop`, `lazygit`, `nvim`, `fzf`, `swaylock`, `sway`, and `hayato-filer`:

```sh
hayato theme list             # list built-in and user themes
hayato theme set nord         # switch immediately across desktop surfaces
hayato theme next             # cycle to the next theme (Alt+Ctrl+Shift+T)
hayato theme wallpaper next   # cycle wallpapers (Alt+Shift+W)
```

Built-in themes: `tokyo-night`, `solarized`, `catppuccin`, `rose-pine`, `nord`, `gruvbox`, `everforest`, `kanagawa`, `dracula`, `one-dark`, `hackerman`, `lumon`, `matte-black`, `obsidian`, `omacon`, `catppuccin-latte`, and `flexoki-light`.

Hayato automatically lifts secondary text to at least **4.5:1** contrast and card borders to **3:1** on every theme so neither dark nor light themes become unreadable.

## Calling `hayato` from the command line

```sh
hayato --help            # full command table from command.rs
hayato --version         # build version (0.8.0)
hayato --symlinks        # installed symlink -> command mappings
hayato menu              # opens floating window (or draws inline when HAYATO_UI=1)
hayato menu files ~/     # open Files directly at a path
hayato open file.pdf     # apply the desktop opener table (same as double-click)
```

Window geometry is declared once in `desktop/rust/crates/hayato-cli/src/command.rs` using five windowed shapes: `Compact` (`760×480`), `Pick` (`900×600`), `Task` (`940×620`), `Studio` (`1140×740`), and `Wide` (`1220×780`), plus `Full` (installer, greeter) and `Direct` (headless CLI).

## Adding apps and browsing with a gamepad

- **Add an app**: place a `.desktop` file in `~/.local/share/applications/` (set `Terminal=true` for TUI programs so `hayato menu apps` launches it in `foot`).
- **Browse with a controller**: `hayato gamepad` maps USB/Bluetooth pads to arrows, `Enter`, `Escape`, and `F21`–`F23` inside `hayato` windows. Configure bindings in **Settings → Input → Controller** (`~/.config/hayato/pad.json`); see [Shortcuts](03-shortcuts.md#gamepad-controls).
