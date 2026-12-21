# Shortcuts

`$mod` on Hayato is **Alt**. Window management uses `Alt+<key>` and `Alt+Shift+<key>`, system panels and tools use `Alt+Ctrl+<key>`, and Hayato never binds `Alt` inside its own windows so Sway and apps never fight over chords.

Press **Alt+/** (`hayato menu keys`) anytime for the live, searchable list parsed straight from `/etc/sway/` and `~/.config/sway/`. Pressing `Enter` copies the binding's command.

## At a glance

| Action | Shortcut |
|---|---|
| Root menu (search tools, apps, settings, AI) | **Alt+Space** or **Search key** |
| Applications launcher (`.desktop` entries) | **Alt+D** |
| Window switcher / command runner (`$PATH`) | **Alt+Tab** / **Alt+Shift+D** |
| Terminal (`foot`) / Web browser | **Alt+Return** / **Alt+Shift+Return** |
| Close focused window | **Alt+Q** |
| Workspaces 1–10 / move window | **Alt+1..0** / **Alt+Shift+1..0** |
| Scratchpad toggle / move window to scratchpad | **Alt+minus** / **Alt+Shift+minus** |
| Keybindings / Interactive manual | **Alt+/** / **Alt+Shift+/** |
| Settings control center | **Alt+O** |
| Files hub / Files · Find / Filer (GTK4) | **Alt+Ctrl+F** / **Alt+Ctrl+G** / **Alt+Shift+F** |
| Capture hub / Quick area screenshot | **Alt+Ctrl+C** / **Alt+Shift+S** |
| Capture · Scan (Lens) / Capture · Record (Studio) | **Alt+I** / **Alt+Ctrl+R** |
| Share Sheet / Music (Cassette) | **Alt+Ctrl+U** / **Alt+M** |
| Power menu / Lock / Lock then suspend | **Alt+Escape** / **Alt+Ctrl+L** / **Alt+Shift+Escape** |

## Launching, menus, and tools

| Shortcut | Action | Command |
|---|---|---|
| **Search key** (`Super_L` tap) | Root menu (hardware alias of **Alt+Space**) | `bar-menu` |
| **Alt+Space** | Root menu | `bar-menu` |
| **Alt+D** | Applications launcher | `hayato menu apps` |
| **Alt+Tab** | Window switcher | `hayato menu window` |
| **Alt+Shift+D** | Command runner (`$PATH`; `Shift+Enter` runs in `foot`) | `hayato menu run` |
| **Alt+Return** | Terminal (`footclient` / `foot`) | `$term` |
| **Alt+Shift+Return** | Default web browser (`chromium` fallback) | `hayato-browser` |
| **Alt+/** | Searchable keybindings list | `hayato-keys` |
| **Alt+Shift+/** | Interactive manual (`01`–`13`) and `man` pages | `hayato-learn` |
| **Alt+O** | Settings control center | `hayato-settings` |
| **Alt+C** | Live calculator (`Enter` copies result) | `hayato-calc` |
| **Alt+Shift+N** | Quick notes (`~/Documents/Notes`), ink notes, PDF signing | `hayato-notes` |
| **Alt+Ctrl+F** | Files hub (`Browse`, `Find`, `Contents`, `Places`) | `hayato-files` |
| **Alt+Ctrl+G** | Files · Find (press `Ctrl+3` inside for `Contents` / `rg`) | `hayato menu files --tab find` |
| **Alt+Shift+F** | Hayato Files GTK4 file manager | `hayato-filer "$HOME"` |
| **Alt+Ctrl+V** | Clipboard history | `hayato-clip` |
| **Alt+Ctrl+E** | Emoji picker (`Enter` inserts via `wtype`, `Ctrl+Y` copies) | `hayato-emoji` |
| **Alt+Ctrl+T** | Translate selection (or clipboard) | `translate` |
| **Alt+M** | Toggle Hayato Cassette music player (scratchpad) | `hayato-cassette --toggle` |
| **Alt+Shift+A** | AI coding agents selector & accounts | `hayato-agents` |
| **Alt+grave** | Toggle drop-down agent console (Quake terminal) | `hayato-quake` |
| **Alt+Ctrl+X** | Dictation (hold for push-to-talk, or tap to toggle) | `dictate --press` / `--release` |
| **Alt+Shift+T** | Interactive theme & wallpaper picker | `hayato-theme-picker` |
| **Alt+Ctrl+Shift+T** | Cycle to next theme (on release) | `hayato theme next` |
| **Alt+Shift+W** | Cycle to next wallpaper of active theme (on release) | `hayato theme wallpaper next` |

> [!NOTE]
> The Search key (`Super_L`) fires on **release** without repeat so holding it for Chromebook function-key combos (`Search+top row` = `F1`–`F10` via `keyd`) never pops open the menu by mistake.

> [!IMPORTANT]
> Several legacy chords are intentionally unbound in `0.8.0` because their tools are reachable through unified hubs or **Alt+Space**: `Alt+Ctrl+M`, `Alt+Ctrl+D`, `Alt+Shift+P`, `Alt+Ctrl+S`, `Alt+Ctrl+Shift+S`, `Alt+Ctrl+Escape`, `F20`, `Search+Alt`, and `Search+Shift`.

## Capture, share, notifications, and panels

| Shortcut | Action | Command |
|---|---|---|
| **Alt+Ctrl+C** | Capture hub (`Shot`, `Record`, `Camera`, `Scan`, `Colour`) | `hayato-capture` |
| **Alt+Shift+S** | Quick area screenshot (save + notify) | `screenshot -n save area` |
| **Alt+I** | Capture · Scan (OCR, QR/barcode, URL, translate, Notes) | `hayato capture --tab scan` |
| **Alt+Ctrl+R** | Capture · Record (Studio + live recording HUD) | `hayato capture --tab record` |
| **Alt+Ctrl+U** | Share Sheet (LAN QR, LocalSend v2, offline QR, Phone) | `hayato share` |
| **Alt+Ctrl+A** | Audio output sinks, mute, and per-app mixer | `bar-audio` |
| **Alt+Ctrl+B** | Bluetooth panel (scan, connect, disconnect) | `bar-bt` |
| **Alt+Ctrl+W** | Wi-Fi network panel (strongest first) | `bar-net` |
| **Alt+Shift+V** | VPN client (WireGuard & OpenVPN) | `hayato menu vpn` |
| **Alt+Ctrl+N** | Notification history & Do Not Disturb | `hayato-notify-history` |
| **Alt+Comma** | Act on newest notification (default action / Files / dismiss) | `hayato-notify --control act-newest` |
| **Alt+Shift+Comma** | Dismiss newest notification | `hayato-notify --control dismiss-newest` |
| **Alt+Ctrl+Comma** | Clear all visible notifications | `hayato-notify --control dismiss-all` |
| **Alt+Ctrl+Shift+D** | Force internal panel back on (recovery from black screen) | `hayato-display --panel-on` |

## Windows, workspaces, and session

| Shortcut | Action |
|---|---|
| **Alt+H/J/K/L** or **Alt+Arrows** | Focus left / down / up / right |
| **Alt+Shift+H/J/K/L** or **Alt+Shift+Arrows** | Move window left / down / up / right |
| **Alt+1** … **Alt+0** | Switch to workspace 1–10 |
| **Alt+Shift+1** … **Alt+Shift+0** | Move focused window to workspace 1–10 |
| **Alt+B** / **Alt+V** | Split horizontally / vertically |
| **Alt+S** / **Alt+W** / **Alt+E** | Stacking / tabbed / toggle split layout |
| **Alt+F** | Toggle fullscreen |
| **Alt+Shift+Space** | Toggle floating |
| **Alt+A** | Focus parent container |
| **Alt+minus** | Show next scratchpad window (or hide focused scratchpad window) |
| **Alt+Shift+minus** | Move focused window into the scratchpad |
| **Alt+R** | Enter resize mode (arrows / `hjkl` resize by 10 px; `Return` or `Esc` exits) |
| **Alt+drag** (left / right mouse button) | Move / resize floating windows |
| **Alt+Q** | Close the focused window |
| **Alt+Shift+C** | Reload Sway configuration |
| **Alt+Shift+E** | Log out of the session (asks first) |
| **Alt+Escape** | Open the power menu |
| **Alt+Ctrl+L** | Lock the screen (`sway-lock`) |
| **Alt+Shift+Escape** | Lock the screen, then suspend (`sway-lock --wait && sway-suspend`) |
| **Lock key** (`XF86Sleep`) | Lock the screen (and `systemd-logind` suspends shortly after) |

## Hardware keys and touchpad gestures

All volume, brightness, and media bindings use `--locked`, so they work even on the lock screen.

| Input | Action |
|---|---|
| **Volume Up / Down** (`XF86AudioRaiseVolume` / `LowerVolume`) | Adjust sink volume ±5% (clamped at 100%) with OSD card |
| **Volume Mute** (`XF86AudioMute`) | Toggle output mute with OSD card |
| **Shift+Mute** (`Shift+XF86AudioMute`) | Open audio output switcher (`bar-audio`) |
| **Mic Mute** (`XF86AudioMicMute` or **Alt+Shift+M**) | Toggle default microphone mute with OSD card |
| **Brightness Down / Up** (`XF86MonBrightnessDown` / `Up`) | Adjust panel backlight ±5% with OSD card |
| **Play/Pause / Next / Prev** (`XF86AudioPlay`/`Pause`/`Next`/`Prev`) | MPRIS media transport (`playerctl`) |
| **Three-finger swipe left / right** | Next / previous workspace on output |
| **Three-finger swipe up / down** | Next / previous tab (`Ctrl+Tab` / `Ctrl+Shift+Tab`) when Chromium, Firefox, or LibreWolf is focused |
| **Ctrl+Alt+top row** (Chromebooks, via `keyd`) | Switch virtual terminals (`VT1`–`VT10`) |
| **Search+top row** (Chromebooks, via `keyd`) | Emit `F1`–`F10` |

> [!TIP]
> Browser tab swipes check `[app_id="(?i)^(chromium|firefox|librewolf)" con_id="__focused__"]` inside Sway and type via `wtype`. Browsers forced onto Xwayland do not expose a Wayland `app_id`, so keep Wayland enabled (`--ozone-platform-hint=auto`).

### Dictation (`Alt+Ctrl+X`)

Dictation supports both push-to-talk and hands-free capture without stealing focus from the destination window:

- **Hold `Alt+Ctrl+X`** while speaking, then **release** to transcribe with `whisper-cli` and type into the focused window.
- **Tap `Alt+Ctrl+X`** (or pick **Dictation** in **Alt+Space**) for hands-free recording. Stop anytime via the notification card's **Stop & Transcribe** / **Cancel** buttons, clicking the Waybar `busy` spinner, picking **Stop dictation** in **Alt+Space**, or pressing **Alt+Ctrl+X** again.

## Keys inside every Hayato window

Every `hayato` window shares the same keyboard contract, and pressing **`?`** (when not typing into a filter or input field) opens **Keys in this window** showing every hint for the current screen:

| Key | Action |
|---|---|
| **Esc** | Step back: clear filter, leave sub-view, or close window |
| **Ctrl+C** | Cancel and close immediately (never copies) |
| **Ctrl+Y** | Copy (bare `c` also copies on detail views like About, QR, and Lens; on copy pickers, `Enter` copies) |
| **Ctrl+S** | Share (or save inside a form; Share QR in Wi-Fi) |
| **Ctrl+R** | Refresh or rescan |
| **Tab** | Open row actions or focus the action strip |
| **Del** | Delete the selected item |
| **Ctrl+1 … Ctrl+N** / **Ctrl+PgDn / Ctrl+PgUp** | Switch tabs inside multi-tab hubs |
| **`?`** | Toggle the **Keys in this window** overlay |

Notable app-specific exceptions:
- **Hayato Files (GTK4, `Alt+Shift+F`)**: `Ctrl+C` copies files, `Ctrl+Y` copies paths, and `Esc` clears filter then selection without closing the window (see [Files & Filer](10-files.md)).
- **Web games**: capture `Esc`, so `Ctrl+Q` exits (see [Games](08-games.md)).
- **Special shortcuts**: Notifications **Restore** is `Ctrl+Z`; Greeter **Reset defaults** is `Ctrl+U`; VPN form **reveal secret** is `Ctrl+T`; Connect **pairing QR** is `Ctrl+K`; Games folder is `Ctrl+G`, favourite `Ctrl+B`, rescan `Ctrl+R`.

## Waybar click contract

Every pill on the top bar follows one rule: **left-click** opens the tool or tab, and **right-click** runs its single quick action:

| Module | Left click | Right click | Scroll |
|---|---|---|---|
| `H_` brand | Root menu (`bar-menu`) | All tools (`hayato menu all`) | — |
| `clock` | Toggle seconds format | Toggle year view | Shift calendar months |
| `custom/sysmon` | Activity (`hayato menu kill`) | Free space (`ncdu ~` in `foot`) | — |
| `custom/rec` | Capture · Record HUD | Stop recording | — |
| `custom/cassette` | Toggle Music (Cassette) | Play / pause | Next / previous track |
| `custom/busy` | Stop active stoppable task | — | — |
| `custom/keyboard-layout` | Next keyboard layout | Settings › Input (`layout`) | — |
| `custom/vnc` | Screen sharing (`hayato-vnc`) | Stop serving | — |
| `custom/drives` | Files · Places | Eject drives | — |
| `custom/bluetooth` | Bluetooth panel | Toggle Bluetooth radio | — |
| `custom/vpn` | VPN client | Disconnect VPN | — |
| `custom/connect` | Share · Phone | Stop listening | — |
| `network` | Wi-Fi panel | Toggle Wi-Fi radio | — |
| `pulseaudio` | Sound panel | Toggle mute | Volume ±5% |
| `backlight` | Displays (`hayato-display`) | Toggle night light | Backlight ±5% |
| `custom/awake` | Toggle keep-awake (lid locks & dims, no suspend) | Settings › Power & Idle | — |
| `battery` | Power panel | Settings › Power & Idle | — |
| `custom/updates` | Software · Updates | Refresh update count | — |

## Mouse & touch

Hayato is keyboard-first, and every tool window also supports mouse and touch input:

- **Left-click** selects rows, toggles pills/tabs, clicks action buttons (including the **Now playing** progress scrubber in [Streaming](13-streaming.md), audio/PiP controls in the live recording HUD, and result/log panes in task windows), or closes the `?` key-help overlay.
- **Scroll wheel** scrolls lists and log panes across every Hayato window (`Screen::scroll` defaults to `Up`/`Down` unless a screen handles wheel events directly, such as volume/seek in Cassette or pane scrolling in Agent Console).

## Tablet mode

On convertible devices, folding the keyboard back activates tablet mode: `wvkbd` (opaque, themed) rises over the bottom of the screen, the touchpad and typing keyboards are disabled (leaving `cros_ec_buttons` active so volume/power keys and the fold switch still work), and the accelerometer rotates the display once per second.

Folding the keyboard forward restores everything upright. If rotation ever looks upside down, open **Settings → Calibrate rotation** (or run `~/.config/bin/tablet-mode calibrate`), which saves your unit's mapping to `~/.config/hayato/tablet.conf`. To exit tablet mode manually, run `~/.config/bin/tablet-mode off` or toggle **Settings → Tablet mode**.

## Gamepad controls

`hayato gamepad` starts at login and translates USB/Bluetooth controllers inside `hayato` windows via `wtype` (leaving `foot` shells, HTML games, and RetroArch to handle their own input):

| Pad input | Action in Hayato windows |
|---|---|
| D-pad / left stick | Arrow keys |
| A / Cross / Start | `Enter` |
| B / Circle / Select+Start | `Escape` |
| X (`F21`) | Row actions / action strip (`Tab`) |
| Y (`F22`) | Toggle in-window `?` key help |
| L1 (`F23`) | Next hub tab (`Ctrl+PgDn`) |

Reassign buttons anytime in **Settings → Input → Controller** (`~/.config/hayato/pad.json`, hot-reloaded within two seconds). DualShock 4 pairs via Bluetooth (`PS + Share`); DualShock 3 pairs once over USB. See [Troubleshooting](06-troubleshooting.md) if a controller is unresponsive.
