# Software & Desktop Tools

Manage Debian packages safely, discover curated apps, and configure the core tools that ship with Hayato OS `0.8.0`.

## At a glance

| Surface | Open with | CLI | What it does |
|---|---|---|---|
| **Hayato Software** | `Alt+Space` → *Software* or click the Waybar updates pill | `hayato menu software` | Intent-first catalog (22 tasks, 199 apps), updates, safe cleanup, and raw APT search |
| **Terminal** | `Alt+Return` | `foot` | Themed Wayland terminal with auto-copy selection and Starship prompt |
| **Browser** | `Alt+Shift+Return` or `Alt+D` | `hayato-browser` (Chromium) | Native Wayland browser tuned for 4 GB RAM with Vertical Tabs |
| **Notes** | `Alt+Shift+N` | `hayato-notes` | Markdown notes (`editxr`), ink notes/PDF annotation (`xournalpp`), and search |
| **Settings** | `Alt+O` | `hayato-settings` | 7-section control center for network, display, appearance, input, power, system, and accessibility |
| **Theme Selector** | `Alt+Shift+T` | `hayato-theme-picker` | Live dual-pane selector for 17 themes and generated wallpapers |
| **Profile & Diagnostics** | `Alt+Ctrl+D` | `hayato-profile` | Encrypted profile export/restore and diagnostics bundle |

For dedicated hubs, see [Agents](07-agents.md), [Games](08-games.md), [Music](09-music.md), [Files](10-files.md), [Capture](11-capture.md), [Share](12-share.md), and [Streaming](13-streaming.md).

## Hayato Software (`hayato-software`)

Hayato runs Debian **forky** (`arm64`) with native `apt` — no Flatpak, no Snap, no AUR. Standard packages come from `deb.debian.org/debian forky main contrib non-free non-free-firmware`, while Hayato components (`hayato`, `hayato-core`, `hayato-device-<board>`, `linux-image-hayato-<flavor>`, `swayfx`, `workstyle`, `retroarch`, `hayato-libretro-fbneo`, `hayato-libretro-mupen64plus-next`) ship as signed `.deb` packages via the Cloudsmith APT repository (`/etc/apt/sources.list.d/hayato.sources`, key `/usr/share/keyrings/hayato-archive-keyring.gpg`) and GitHub Releases.

### The 5 tabs

Switch tabs with **`Ctrl+1`–`Ctrl+5`**, or open a tab directly with `--tab`:

| Tab | Key | CLI flag | Purpose |
|---|---|---|---|
| **Discover** | `Ctrl+1` | `--tab discover` | 22 curated tasks (*Edit videos*, *Program in Rust*, *Containers & Cloud*, *Offense security*, etc.) covering 199 apps plus 33 zero-root upstream installers |
| **Installed** | `Ctrl+2` | `--tab installed` | Manage installed apps and packages (Open, Update, Remove) |
| **Updates** | `Ctrl+3` | `--tab updates` | Review upgradable packages, security updates, and held kernel packages (Waybar updates pill left-click opens this tab; right-click refreshes) |
| **Cleanup** | `Ctrl+4` | `--tab cleanup` | Reclaim APT cache, `autoremove` orphans, residual `rc` configs, trash, and thumbnails |
| **Packages** | `Ctrl+5` | `--tab packages` | Direct raw Debian APT search, install, and upgrade (same engine as `hayato menu pkg`) |

In **Discover**, typing filters curated tasks and apps live; pressing **Enter** falls back to `apt-cache search --names-only`. App detail views show version, candidate, download/disk delta from `apt-get -s`, APT origin (*Debian official*, *Contrib*, *Non-free*, or *Hayato Cloudsmith*), and capability hints. Heavy suites (`texlive-latex-base`, `kicad`, `freecad`, `blender`) carry a `heavy · 4 GB note` badge.

Tools not packaged in Debian APT use 33 user-local installer scripts in `/usr/share/hayato/software/installers/install-*.sh`. They download official `arm64` releases with SHA-256 verification (when published) into `~/.local/bin` with no root required, and uninstall cleanly with `--remove`.

All background probes and `pkg_guard` simulations run off the UI thread with live spinners; press **Esc** to cancel.

### Transaction safety (`pkg_guard`)

> [!IMPORTANT]
> Every UI install, removal, upgrade, `autoremove`, and Setup bundle always passes **`--no-install-recommends`** and runs `apt-get -s` through `pkg_guard` before invoking `sudo`. Running raw `apt` in a terminal bypasses this guard.

`pkg_guard` parses `Inst`, `Remv`, and `Purg` simulation lines and strips multi-arch suffixes (such as `:arm64`) before matching package names:

- **Blocked outright**: installing or upgrading kernel/boot packages (`linux-image*`, `linux-modules*`, `linux-kbuild*`, `linux-binary*`, `linux-base*`, `firmware-*`, `u-boot*`, `grub*`, `vboot*`, `depthcharge*`, `cgpt`, `flash-kernel`, `efibootmgr`, `systemd-boot`), or removing protected core/session packages (`hayato*`, `sway*`, `libwlroots*`, `systemd`, `libc6`, `libc-bin`, `libssl3t64`, `apt`, `dpkg`, `ca-certificates`, `dbus`, `seatd`, `elogind`, `initramfs-tools`, `initramfs-tools-core`, `network-manager`, `sudo`, `greetd`, `waybar`, `foot`, `bash`, `coreutils`, `util-linux`).
- **Warning (Cancel selected first)**: transactions that remove extra packages you did not ask for.
- **Cleanup protection**: `autoremove` is skipped if it would remove any session package, and residual-config purging never touches `hayato*` or `sway*`. The Cleanup log names every package it kept and why.

### Command-line usage

```sh
# GUI / TUI entry points
hayato menu software --tab updates
hayato menu software --tab packages
hayato menu software --search "markdown"

# Headless queries (no window opened)
hayato menu software --status
hayato menu software --updates
hayato menu software --rows
hayato menu software --cleanup-dry

# Direct APT commands (remember --no-install-recommends)
sudo hayato-apt enable                               # enable Cloudsmith APT repo & refresh keys
sudo apt update
sudo apt install --no-install-recommends <package>
sudo apt remove <package>                            # add --purge to remove config files
sudo apt full-upgrade --no-install-recommends
sudo hayato-apt upgrade-from-github                  # fallback: install release .debs from GitHub
```

> [!TIP]
> Kernel and boot-chain updates intentionally stay held out of the regular Software tab. Use `hayato update` for kernel upgrades; see [The System](05-system.md) for boot-backend details.

### Image package lists

Editing package lists only affects future image builds; on a running system use `apt`.

| File | Contents |
|---|---|
| `core/packages/base.list` | Base system: `systemd`, `NetworkManager`, `ssh`, filesystems, audio, `zram` |
| `desktop/packages/tools.list` | Terminal CLI utilities |
| `desktop/uis/sway/packages.list` | Wayland session: `sway`, `waybar`, `foot`, `hayato-notify`, fonts |
| `devices/devices/<codename>/packages.list` | Board firmware, bootloader tools, or `linux-image-arm64` |

## Terminal & shell

**foot** is the default terminal (`Alt+Return`), themed to the active palette with JetBrains Mono and Nerd Font fallback. Mouse selection automatically copies to both PRIMARY and CLIPBOARD (`selection-target=both` in `~/.config/foot/foot.ini`).

| Keys (foot) | Action |
|---|---|
| Mouse drag / select | Auto-copy selection to clipboard and primary |
| `Ctrl+Shift+C` / `Ctrl+Shift+V` | Copy / paste |
| `Ctrl+Shift+N` | New window |
| `Ctrl+Plus` / `Ctrl+Minus` | Adjust text size |
| `Ctrl+Shift+PageUp` / `PageDown` | Scrollback (`Shift+PageUp` also works) |

**Optional `kitty`**: `sudo apt install kitty` arrives pre-themed via `~/.config/kitty/kitty.conf` (`Ctrl+Shift+T` new tab, `Ctrl+Shift+Z`/`X` jump prompts, `Ctrl+Shift+Up`/`Down` scroll, `Alt+Q` closes window).

### Starship prompt & shell aliases

Bash uses the powerline **starship** prompt (`~/.config/starship.toml`) with modern CLI replacements:

| Classic | Hayato tool | Usage |
|---|---|---|
| `ls` | **eza** | `ls`, `lsa`, `lt` (tree), `lta` |
| `cat` | **bat** | `cat file` (colored), `bat file` (paged) |
| `find` | **fd** | `fd name` |
| `grep` | **rg** | `rg pattern` (not aliased) |
| `cd` | **zoxide** | `cd path` still works; `cd -` uses bash `builtin cd -`; `z name` jumps by frecency |
| `Ctrl+R` | **fzf** | History search (`Ctrl+T` files, `Alt+C` dirs, `ff` preview, `eff` edit) |
| `tmux` | **tmux** | `t` attaches to or creates `main` |

Other bundled CLI tools include `btop`, `lazygit`, `gum`, `tldr` (run `tldr --update` once), `fastfetch`, `inxi`, `yt-dlp`, `ffmpeg`, `node`, `npm`, `tesseract`, `zbarimg`, `qrencode`, `socat`, `inotifywait`, `whois`, `unzip`, and `jq`.

> [!NOTE]
> Zoxide initializes at the very end of `~/.bashrc`, after starship and `~/.bash_aliases`, so starship does not overwrite zoxide's `PROMPT_COMMAND` hook.

## Editors, notes & documents

- **nano**: always available (`nano file`).
- **nvim** (`$EDITOR`): used by `eff`, `git commit`, and `crontab -e` (set via `/etc/profile.d/90-cli-tools.sh`). `vim`/`vi` is also installed.
- **editxr**: default Markdown note editor opened from **Notes** (`Alt+Shift+N`). Uses `~/Documents/Notes` as its vault with `[[wikilinks]]`, `Ctrl+K`, `Ctrl+S` save, `Ctrl+F` find, `Ctrl+E` HTML export, and `Ctrl+P` command/theme palette. Syncs automatically to matching themes (Tokyo Night, Nord, Gruvbox, Catppuccin, Dracula, One Dark) and falls back to System palette for others.
- **xournalpp** & **foliate**: handwriting/PDF annotation and EPUB reading, launched dark-themed (`GTK_THEME=Adwaita:dark`) from **Notes** and [Files](10-files.md).

In **Notes** (`Alt+Shift+N`, `hayato-notes`), typing filters the list and `Esc` clears the filter before closing:

| Entry | Action |
|---|---|
| `.md` / `.txt` note | Open in `editxr` (`Ctrl+P` previews with `glow`, `Del` moves to Trash) |
| **New quick note** / **Today's note** | Create `~/Documents/Notes/<date>-<title>.md` or `<date>.md` |
| `.xopp` / **New ink note** | Open or create a handwriting note in `xournalpp` |
| **Sign or annotate a PDF** / **Export ink to PDF** | Annotate PDFs and export to `~/Documents/Signed/<name>.pdf` |
| **Search the notes** | Search with `rg` across the notes folder |

## Browser & built-in desktop apps

**Chromium** (`Alt+Shift+Return` or `hayato-browser`) is configured via three non-locking files for native Wayland, GPU zero-copy compositing, a 4 GB RAM budget, and **Vertical Tabs**:

- `/etc/chromium.d/hayato` — `--ozone-platform-hint=auto`, `--enable-wayland-ime`, `--ignore-gpu-blocklist --enable-zero-copy`, `--renderer-process-limit=6`, 64 MB disk cache, `--enable-features=VerticalTabs,VerticalTabsLaunch`.
- `/etc/chromium/policies/recommended/hayato.json` — recommended Memory Saver, Battery Saver on battery, no background processes when closed, telemetry and preloading off.
- `~/.config/chromium/Default/Preferences` — seeds Vertical Tabs enabled and timer-based Memory Saver (10 min discard).

Toggle or customize freely in `chrome://settings`, or switch default browser in **Settings → System → Default apps**. Press `F11` or `Alt+F` for fullscreen with automatic idle inhibition.

| Built-in tool | Key / Entry | Notes |
|---|---|---|
| **Emoji picker** | `Alt+Ctrl+E` | Enter inserts at cursor; `Ctrl+Y` copies. Table `~/.config/emojis.tsv` is pre-filtered against `fonts-noto-color-emoji` |
| **Calculator** | `Alt+C` | Pratt parser (`+ - * / % ^`, `pi`/`e`/`tau`, trig, `sqrt`, `log`, `ln`, rounding) with copyable history |
| **Reminders** | `hayato menu reminders` | Transient `systemd` user timers validated with `systemd-analyze calendar` |
| **QR codes** | `Alt+Ctrl+U` → **QR** | See [Share](12-share.md) |
| **Capture & Scan** | `Alt+I` / `Alt+Ctrl+R` / `Alt+Ctrl+C` | See [Capture](11-capture.md) |
| **Games & Steam** | `Alt+Space` → *Games* / *Steam* | See [Games](08-games.md) |
| **Files & Filer** | `Alt+Ctrl+F` / `Alt+Ctrl+G` / `Alt+Shift+F` | See [Files](10-files.md) |

## Quick settings (`Alt+O`)

**Settings** (`hayato-settings`) organizes system controls into seven sections. Navigate with `←`/`→` or `Tab`, `[`/`]`, or `Ctrl+1`–`Ctrl+7`; type anywhere to search globally; press `Esc` to unwind.

| Section | Key controls |
|---|---|
| **Network** | Wi-Fi, Bluetooth, DNS, Remote login (SSH), Screen sharing (VNC) |
| **Display & Sound** | Night light (`~/.config/hayato/night-light.conf`), Display arrangement, Workspaces per monitor, Rotation, Sound & mixer, Media |
| **Appearance** | Theme, Wallpaper, Bar position/density/modules, SwayFX corners/shadows/blur/animations (`~/.config/hayato/appearance.conf`) |
| **Input** | Touchpad (`~/.config/sway/config.d/36-touchpad.conf`), Keyboard layout, Tablet mode, Controller |
| **Power & Idle** | Battery, Power menu, Idle & lock timeouts |
| **System** | Date & time, Language & region (`localectl`), Hostname (`hostnamectl`), Default apps (`xdg-mime`), Change password (`chpasswd`), Clipboard history, Notifications (`~/.config/hayato/notify.conf`), DND, Updates, Free space, USB auto-mount, Greeter, Translate |
| **Accessibility** | Reduced motion (`~/.config/hayato/reduced-motion`), On-screen keyboard (`wvkbd-mobintl`) |

`hayato-settings --status` prints a one-line summary of current switches.

> [!TIP]
> **Bar modules & sysmon**: In **Appearance → Bar modules**, cycle `Full` → `Compact` → `Minimal` (Cassette shows in `Full` and `Compact`). Hover the centered `custom/sysmon` icon for live CPU/thermal/RAM/swap/disk/uptime stats; left-click opens `btop`, right-click opens `ncdu ~`.

## Themes, wallpapers & greeter

Hayato derives every surface color — terminal, bar, notifications, lock screen, greeter, prompt, and wallpaper — from a single `theme.toml`. 17 themes ship built in (Tokyo Night default, Solarized, Catppuccin Mocha/Latte, Rose Pine, Nord, Gruvbox, Everforest, Kanagawa, Dracula, One Dark, Hackerman, Lumon, Matte Black, **Obsidian** OLED noir, Omacon, and Flexoki Light).

```sh
hayato menu theme                  # interactive selector (Alt+Shift+T / hayato-theme-picker)
hayato theme list                  # list themes (* marks active)
hayato theme set gruvbox           # apply palette and reload live surfaces
hayato theme next                  # cycle theme (Alt+Ctrl+Shift+T)
hayato theme wallpaper next        # cycle theme wallpaper (Alt+Shift+W)
hayato theme validate              # check parsing and WCAG contrast
hayato theme diff                  # verify generated configs match active theme
```

Inside the visual theme selector (`Alt+Shift+T`), type to filter, press **Enter** to apply, **`Ctrl+W`** to cycle wallpapers, and **`Ctrl+P`** for live desktop peek across real windows.

The boot greeter (`hayato-greeter`) runs fullscreen via `greetd` with VT7 fallback. Preview it anytime with `hayato greeter --preview` (`Esc` closes), or configure defaults from **Settings → System → Login screen (Greeter)** (`hayato menu greeter`).

## External monitors, night light & USB drives

- **External monitors (USB-C DisplayPort)**: Plug into either port; hotplug detects and configures `card1-DP-1`. First-time monitors show a prompt to **Arrange…** or **Mirror**; saved layouts live in `~/.config/sway/config.d/40-display.conf` and workspace splits in `~/.config/sway/config.d/35-workspaces.conf`. If you disable the internal panel and lose signal, press **`Alt+Ctrl+Shift+D`** to run `hayato-display --panel-on` blindly.
- **Night light**: `wlsunset` runs in `Off`, `Sunset` (timezone coordinates or custom `lat=`/`lon=` in `~/.config/hayato/night-light.conf`), or `Warm now` mode (`3500`/`4000`/`4500 K`). Note that MT8192 has a gamma LUT only on the internal panel's CRTC, so external monitors stay at their own color temperature.
- **USB auto-mount**: USB partitions auto-mount on plug-in as your user (never root, never internal eMMC/microSD, never while locked) via `udisksctl` and notify with a click-to-browse card. Toggle in **Settings → System → Auto-mount USB drives** (`~/.config/hayato/automount.conf`). Dirty vfat/exFAT drives mount read-only (`sudo fsck.vfat -a /dev/sdX1` to repair).
- **Auxiliary swap & Format a disk**: Available in [Files → Places](10-files.md). Swap cards get priority `10` behind zram's `100` (`nofail`, 15 s timeout). Format refuses mounted disks, boot/system disks, and ChromeOS kernel partitions.

## Profile backup & diagnostics (`Alt+Ctrl+D`)

Open **Developer** (`Alt+Ctrl+D`) or run `hayato-profile` to carry your account between machines or collect a bug report:

- **Export my profile**: Streams `tar | zstd -1 | gpg` directly to a USB stick or `~/Downloads` as `hayato-profile-<host>-<date>.tar.zst.gpg` plus a plaintext `.txt` manifest (preserving SSH/GPG file modes on exFAT). Check **Include user home folder** (`--include-home`) to back up `$HOME` excluding caches, Trash, container layers, and prior archives.
- **Restore a profile**: Prompts for the passphrase, warns with **Cancel** first, backs up overwritten files to `~/.cache/hayato/backups/profile-before-restore-<date>.tar.zst`, and extracts with original modes.
- **Save a diagnostics bundle**: Writes an unencrypted `hayato-report-<host>-<date>.tar.zst` containing `check-system.sh` output, the last 3000 journal lines, kernel log, and hardware/package facts.

```sh
~/.config/bin/hayato-profile export /run/media/$USER/STICK
~/.config/bin/hayato-profile export --include-home --passphrase-file FILE /run/media/$USER/STICK
gpg -d hayato-profile-20261023-1200.tar.zst.gpg | tar --zstd -x -C ~
```

> [!WARNING]
> Always inspect a diagnostics bundle before sharing it publicly — journal logs can include Wi-Fi SSIDs, local paths, and service errors.
