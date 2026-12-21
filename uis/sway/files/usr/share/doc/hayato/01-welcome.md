# Welcome to Hayato 0.8.0

Hayato is a lightweight, keyboard-first Debian (`forky`, arm64) desktop built on `swayfx` and a unified Rust framework (`hayato`) — designed to be light, fast, and fun on ARM64 laptops, tablets, and SBCs.

It ships first for the **Google Asurada** Chromebook (ASUS Chromebook Detachable CM3, MediaTek **MT8192**) and extends to the **Google Kukui** Chromebook family (`google-kukui`, MediaTek **MT8183**), **ARM64 UEFI** (`arm64-uefi`), and **ARM64 U-Boot/SBC** (`arm64-extlinux`) targets. Asurada and Kukui run the tuned `mediatek-mt81` kernel (`7.2.7`); generic ARM64 targets run Debian's `linux-image-arm64`.

## At a glance

| Need | Shortcut or command | Where to go next |
|---|---|---|
| Root menu (search tools, apps, settings, or ask AI) | **Alt+Space** or **Search key** | [Menus](02-menus.md) |
| Applications launcher (`.desktop` entries) | **Alt+D** | [Menus](02-menus.md) |
| Open a terminal (`foot`) | **Alt+Return** | [Shortcuts](03-shortcuts.md) |
| Open the web browser | **Alt+Shift+Return** | [Software](04-software.md) |
| Every key binding, searchable | **Alt+/** (`hayato menu keys`) | [Shortcuts](03-shortcuts.md) |
| This manual, interactive | **Alt+Shift+/** (`hayato menu learn`) | [Troubleshooting](06-troubleshooting.md) |
| Settings control center | **Alt+O** (`hayato menu settings`) | [The system](05-system.md) |
| Close the focused window | **Alt+Q** | [Shortcuts](03-shortcuts.md) |
| Toggle scratchpad window | **Alt+minus** | [Shortcuts](03-shortcuts.md) |
| Power menu (lock, suspend, reboot, shut down) | **Alt+Escape** | [The system](05-system.md) |

## Your first five minutes

1. **Log in.** On live media, the default user account is `brunux` with passwordless login (press **Enter**; custom builds with a default password use `debian`). When installing to internal storage, the installer asks for your own password and requires `sudo` authentication.
2. **Open the launcher.** Press **Alt+Space** (or tap the **Search key**) to open the root menu and start typing — it searches tools, Settings rows, installed apps, themes, and AI questions in one place. Use **Alt+D** for applications only.
3. **Open a terminal.** Press **Alt+Return** to open `foot` (backed by a shared `foot --server` to save memory).
4. **Learn the keys as you go.** Press **Alt+/** anytime to search every active binding parsed directly from `/etc/sway/` and `~/.config/sway/`. Press **`?`** inside any Hayato window for that screen's own key help.
5. **Check system health.** Run `check-system.sh` in a terminal to verify firmware, input, audio, idle timers, caches, and desktop rules.

> [!TIP]
> On live media, `sudo` does not ask for a password. On an installed system, Hayato windows show a single **Admin password** card once per window, and terminals prompt via `sudo` as usual. See [The system](05-system.md#administrator-password).

## Live Welcome & Personal Setup Assistant

What `hayato-welcome` opens depends on whether you are booting live media or an installed system:

- **Live SD/USB boot** (no `/etc/hayato/installation`): opens the interactive **Live Welcome** cockpit (`hayato menu welcome --live`) with a live CPU/RAM readout, live 17-theme morphing (`t` / `T`), and single-key launches into **Install Hayato** (`Enter`), **Local AI Console** (`c`), **Games Shelf** (`g`), **Setup Live Session** (`s`), and **Help & Manual** (`h`).
- **First boot after install** (`/etc/hayato/installation` present): opens the 8-step **Personal Setup Assistant** (`hayato menu setup`), also reachable anytime via **Settings → System → Setup Assistant** or `hayato menu welcome`. Every step is optional and resumable; progress is saved to `~/.local/state/hayato/setup.json`.

| Step | What you configure |
|---|---|
| **1. Welcome** | Device identification, install provenance, Theme and Agent Console launches, live status checklist |
| **2. Security** | Password change (`chpasswd`), `/etc/hayato/default-password` risk check, disk encryption status, UFW firewall, SSH/VNC, idle lock |
| **3. Connectivity** | Wi-Fi, Bluetooth, DNS resolvers, and VPN (WireGuard / OpenVPN) |
| **4. Personalization** | Live 17-theme and wallpaper picker, timezone/NTP, locale, keyboard layout, touchpad |
| **5. Hardware** | Speaker chime test, 3 s mic record/playback, webcam preview, touchscreen check, external display, audio mixer |
| **6. Software** | Curated capability bundles (Office, Media, Developer, Terminal Utils, Offline AI/Voice), Software catalog, default apps |
| **7. Privacy** | Local vs. cloud AI posture, clipboard history toggle/wipe, mic mute default, USB auto-mount, notifications/DND |
| **8. Protection** | Encrypted profile backup (`hayato-profile`), full image backup (`backup-system.sh`), recovery guidance, auxiliary swap, cleanup |

```sh
hayato menu welcome --live            # open the Live Welcome cockpit
hayato menu setup --step connectivity # jump straight to a setup step
hayato menu setup --status            # print progress (e.g. X/8 steps done)
hayato menu welcome --briefing        # open the 4-tab Mission Briefing card
```

Inside the Setup Assistant, press `1`–`8` (or `Tab`/`Shift+Tab`, `[`/`]`, `Ctrl+PageDown`/`Ctrl+PageUp`) to switch steps, `Enter`/`Space` to run an action, `d` to mark a step done, `s` to skip it, `f` to finish first-run setup, and `Esc` to pause without losing progress.

## What is on the screen

| Component | Program | Role |
|---|---|---|
| Top bar | `waybar` | Floating statusline with the `H_` menu mark, workspace pills, clock, telemetry (`sysmon`), privacy dot, active-task indicators, system switches, battery, updates, and tray |
| Compositor | `swayfx` | Tiling Wayland compositor with rounded corners, shadows, and blur over translucent surfaces |
| Terminal | `foot` | Fast, low-memory Wayland terminal (`foot --server` + `footclient`) themed to the active palette |
| Menus & studios | `hayato` | Unified Rust/Ratatui binary powering every launcher, menu, picker, installer, and studio window |
| Notifications | `hayato-notify` | Layer-shell notification cards at top-right with urgency colors, progress bars, action pills, and history |
| Login & idle | `greetd` + `swayidle` | `hayato-greeter` handles login; `swayidle` runs the idle wordmark at 150 s, locks at 300 s, and turns the panel off at 360 s |

**Workspace pills tell you what is open.** `workstyle` (configured in `~/.config/workstyle/config.toml`) appends one icon per kind of window to each numbered workspace pill, leaving empty workspaces as bare numbers. Changes take effect on the next window or workspace event without restarting.

**The top bar stays quiet.** Only the active workspace chip, running tasks (`custom/busy` / `custom/rec`), and active modes (`resize`) are filled. Everything on the right is glyph-only with structured hover tooltips. Left-click opens a tool; right-click performs its single quick action (see [Shortcuts — Waybar click contract](03-shortcuts.md#waybar-click-contract)).

## How Hayato windows work

Every `hayato` window uses the same three-band layout so an unfamiliar screen reads naturally on the first try:

| Band | Purpose |
|---|---|
| **Top** | Title and context, plus a right-aligned status or count over a thin divider |
| **Middle** | Filterable list or studio body; the selected row carries a left accent bar |
| **Bottom** | Context-sensitive key hints in brackets (press **`?`** anytime for the full list) |

Navigation stays consistent across windows: type to filter (case-insensitive), use `Up`/`Down` (or `j`/`k`) to move, `Enter` to open, `Tab` for row actions, and `Esc` to step back or close. Hayato never binds `Alt` inside its own windows because Sway reserves `Alt` as `$mod`. Touching a row selects and activates it; folding the keyboard back into tablet mode enlarges rows for finger taps.

Icons inside terminal windows use **Symbols Nerd Font Mono** and **Font Awesome 6** glyphs configured after JetBrains Mono in `foot.ini`, with compact ASCII fallbacks if a font is ever missing. Windows fade in gently; set `HAYATO_REDUCED_MOTION=1` or create `~/.config/hayato/reduced-motion` to disable transitions.

## Built-in studios & everyday tools

| Tool | Shortcut or command | What it does |
|---|---|---|
| **Capture** | **Alt+Ctrl+C** (`hayato capture`) | Unified hub for screenshots, screen/webcam recording, camera snaps, OCR/QR scanning, and color picking ([Capture](11-capture.md)) |
| **Capture · Scan (Lens)** | **Alt+I** (`hayato capture --tab scan`) | Drag a region to extract OCR text, read QR/barcodes, clean/open URLs, translate, or append to `~/Documents/Notes/Lens.md` |
| **Capture · Record (Studio)** | **Alt+Ctrl+R** (`hayato capture --tab record`) | Screen recording, webcam video, photo snap, and a minimal pulsing Waybar REC indicator with live HUD |
| **Share & Connect** | **Alt+Ctrl+U** (`hayato share` / `hayato connect`) | LAN QR web share, LocalSend v2, offline QR, KDE Connect, and encrypted TLS/WSS phone workspace ([Share](12-share.md)) |
| **Cassette** | **Alt+M** (`hayato-cassette --toggle`) | Scratchpad music player for local FLAC/MP3/OGG/Opus libraries and Spotify with album art and lyrics ([Music](09-music.md)) |
| **Files & Filer** | **Alt+Ctrl+F** / **Alt+Shift+F** | TUI file browser with previews (`hayato-files`), live search (`Alt+Ctrl+G`), and GTK4 window manager (`hayato-filer`) ([Files & Filer](10-files.md)) |
| **Streaming** | `hayato streaming` (search **Alt+Space**) | Cast local media files or URLs to DLNA/UPnP TVs ([Streaming](13-streaming.md)) |
| **Games & Steam** | `hayato menu games` / `hayato menu steam` | Retro ROMs, HTML games, and Steam depot downloader with gamepad support ([Games](08-games.md)) |
| **Agents & Local AI** | **Alt+Shift+A** / **Alt+grave** | Coding agent selector, drop-down agent console, Ask, and offline local models ([Agents](07-agents.md)) |
| **Smart Clipboard** | **Alt+Ctrl+V** (`hayato menu clip`) | Searchable clipboard history by kind, image save, share, and tracking-parameter cleanup |
| **Notes** | **Alt+Shift+N** (`hayato menu notes`) | Markdown notes in `~/Documents/Notes`, `xournalpp` ink notes, and PDF signing |
| **Mic Privacy** | **Alt+Shift+M** | Instant default microphone mute/unmute toggle with OSD card |

## Brand, idle screen, and philosophy

Hayato means "falconer" in old Japanese — chosen as a word, not a visual theme. Its mascot is a golden eagle on a pixel grid, its wordmark is `Hayato_`, its default theme is **Tokyo Night** (one of 17 built-in themes), and its tagline is **light. fast. fun.**

After **150 s** without input, the fullscreen **Hayato_** idle animation starts cycling pixel-art eagle frames with terminal text effects. Any key, pointer movement, or touch wakes it. At **300 s**, `swaylock` locks the session; at **360 s**, the display powers off (`output * power off`). Pressing any key or moving the pointer wakes the display, and your password unlocks the session.

Clicking the **coffee cup** (`custom/awake`) on Waybar keeps the session awake and holds a `handle-lid-switch` inhibitor: idle timers pause, and closing the lid **locks the screen and turns off the display without suspending** (opening the lid turns the display back on). Turning the coffee cup off restores normal idle timers and lid-close suspend.

## Where things live

| Path | Contents |
|---|---|
| `/etc/sway/` | System Sway configuration (`config`, `00-logo-key.conf`, `config.d/*.conf`) |
| `~/.config/sway/` | Personal Sway overlay (`config` and `config.d/*.conf` drop-ins) |
| `~/.config/bin/` | Session helpers and symlinks to `/usr/bin/hayato` |
| `~/.config/{waybar,foot,hayato}/` | Appearance and state configs (`theme`, `idle.conf`, `notify.conf`, `reduced-motion`, `pad.json`) |
| `~/.local/state/hayato/` | Runtime history and wizard progress (`setup.json`, `frecency.json`, `files-last`, `tasks/`) |
| `/usr/share/doc/hayato/` | This user manual (`01`–`13`) |
| `/etc/hayato/` | Board metadata (`deviceinfo`, `kernel-cmdline*.conf`, `installation`) |
| `/usr/libexec/hayato/` | Installed runtime helpers (`install-boot.sh`, `install-kpart.sh`, `backup-system.sh`, `restore-system.sh`, fallback `install-emmc.sh`) |

> [!NOTE]
> Every installed system runs standalone without a source checkout. If you develop on Hayato, keep an optional umbrella checkout at `~/Dev/Hayato/` with the `core/`, `desktop/`, and `devices/` submodules.

## Health check and power

```sh
check-system.sh
```

`check-system.sh` prints one line per check (`OK`, `WARN`, `FAIL`, `SKIP`) covering firmware, audio UCM, backlight permissions, input/keyd, idle chain, caches, and desktop invariants. Include its output when asking for help.

- **Lock key** (`XF86Sleep`, top-right key on Chromebooks): locks the screen immediately and lets `systemd-logind` suspend.
- **Alt+Ctrl+L**: lock the screen without suspending.
- **Alt+Shift+Escape**: lock the screen, then suspend.
- **Alt+Escape**: open the power menu (lock, suspend, hibernate, log out, reboot, shut down).

Hibernate is offered only when disk swap (`hayato_swap`) and `resume=` are both configured. See [The system](05-system.md#suspend-and-hibernate).
