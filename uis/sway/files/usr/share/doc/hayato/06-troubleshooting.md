# Troubleshooting

Symptom-first diagnostics and recovery steps for Hayato OS `0.8.0`.

Start with the built-in health report and the current boot's error log — both answer faster than guessing from symptoms:

```sh
check-system.sh
journalctl -b -p err --no-pager | tail -50
```

`FAIL` marks a regression of a shipped invariant; `WARN` is usually informational (such as regulatory domain `country 00`). Attach the full output when reporting an issue.

## At a Glance: Symptom-First Quick Diagnostics

| Symptom | First command or escape | Jump to |
|---|---|---|
| Black screen (both panels off) | `Alt+Ctrl+Shift+D` (`hayato-display --panel-on`) | [Display & Boot](#boot-display-and-black-screen-recovery) |
| Screen stays black after kernel update | `CONFIRM=yes /usr/libexec/hayato/install-kpart.sh` | [Display & Boot](#boot-display-and-black-screen-recovery) |
| No sound or *Dummy Output* | `pactl list cards short` and `sudo alsactl restore` | [Audio, Wi-Fi, DNS, and Bluetooth](#audio-wi-fi-dns-and-bluetooth) |
| Wi-Fi or DNS failing | `ip -br addr`, `ping -c3 1.1.1.1`, `dig example.com +short` | [Audio, Wi-Fi, DNS, and Bluetooth](#audio-wi-fi-dns-and-bluetooth) |
| Bluetooth gamepad won't bond | `bluetoothctl show`, re-pair via **Bluetooth** panel | [Audio, Wi-Fi, DNS, and Bluetooth](#audio-wi-fi-dns-and-bluetooth) |
| `hayato-apt` or Software refuses install | Read `pkg_guard` / signature message; check `hayato-apt status` | [Packages, `hayato-apt`, and `pkg_guard`](#packages-hayato-apt-and-pkg_guard) |
| TV not found or Wyzie Subs error | `hayato-streaming discover`, check API key (`w`) | [Streaming and Wyzie Subs](#streaming-and-wyzie-subs) |
| Steam lookup or sign-in failing | `hayato-steam --self-test`, re-auth with `Ctrl+L` | [Steam Downloader](#steam-downloader) |
| Phone pairing vanished / `devices.json.bad` | `hayato connect --status` and inspect `~/.config/hayato/connect/` | [Phone Connect and `devices.json.bad`](#phone-connect-and-devicesjsonbad-recovery) |
| Agent `llama-server` or SSRF error | Check `HAYATO_LLM_URL`, `hayato-model --fetch`, public HTTP(S) URL | [Local Agent, `llama-server`, and SSRF Errors](#local-agent-llama-server-and-ssrf-errors) |
| Red Sway config error bar | `sway -C -c ~/.config/sway/config` | [Compositor, Bar, Keys, and Gestures](#compositor-bar-keys-and-gestures) |
| Icons or web code blocks show boxes | `fc-match 'Symbols Nerd Font Mono'` and `fc-match monospace` | [Fonts, Icons, Theme, and GTK4](#fonts-icons-theme-and-gtk4) |
| Fast targeted desktop check | `desktop/scripts/check-desktop.sh --only <domain>` | [Targeted Desktop Checks](#targeted-desktop-checks-check-desktopsh) |

## Targeted Desktop Checks (`check-desktop.sh`)

Run the full desktop suite or isolate specific domains with `--only <domain>` (repeat `--only` or pass space-separated names via `--only="a b"`). Add `--summary` to hide `OK`/`SKIP`/`INFO` lines and print only warnings, failures, and totals:

```sh
./desktop/scripts/check-desktop.sh --summary
./desktop/scripts/check-desktop.sh --only display-audio --only audio
./desktop/scripts/check-desktop.sh --only="fonts theme brand"
```

All 14 check modules in `desktop/scripts/checks/` run in this order:

| Module | What it verifies |
|---|---|
| `session-core` | `greetd` (`vt = 7`), Wayland session tools, `hayato-notify` owning `org.freedesktop.Notifications` |
| `session-bar` | Waybar helpers (`bar-*`), OSD (`osd`), `hayato-notify --config` / `--control`, clipboard, VNC, toggles |
| `session-tools` | `hayato-notes`, `hayato-settings`, `hayato-places`, `hayato-tz`, `hayato-kill`, `hayato-clean`, PATH resolution |
| `session-capture` | `grimshot`, `grim`, `slurp`, `tesseract`, `zbarimg`, `qrencode`, `swappy`, `wf-recorder`, camera scripts |
| `session-apps` | First-boot welcome (`hayato-welcome`), launcher/manual hooks, app integrations |
| `framework` | `hayato` binary, symlink dispatch, menu tables, `hayato-notify` icon/glyph resolution, floating window rules |
| `games` | `hayato-games` binary, `~/Games` shelf folders, RetroArch/core checks |
| `theme` | Active theme state, generated surface drift (`hayato theme diff`) |
| `mcp` | `hayato mcp` handshake and read/propose-only tool manifest safety |
| `brand` | `/etc/os-release` identity, wallpapers, `Hayato` icon mark, greeter branding, stale name checks |
| `fonts` | Required font families, `10-nerd-font-symbols.conf` disabled, monospace fallback, emoji, iconless `.desktop` entries |
| `display-audio` | Display arrangement config, `wdisplays`, `hayato-display --panel-on`, `Alt+Ctrl+Shift+D`, suspend helper |
| `admin` | `sway-suspend` / `sway-hibernate` never call `sudo`; helpers use `sudo -n` without prompting |
| `audio` | PipeWire/PulseAudio server, active card profile, non-`auto_null` sink, ALSA `default` PCM, no hard-coded home paths |

> [!TIP]
> You can also run `./desktop/scripts/check-desktop.sh /path/to/desktop` standalone from a checkout; it automatically prepends `rust/target/release` or `rust/target/debug` to `PATH` and cleans up its temporary probe directory on exit.

## Boot, Display, and Black-Screen Recovery

### Both screens are black ("Only the monitor")

If **Only the monitor** turned off the internal panel and the external display stopped answering (unplugged cable or lost crosspoint link), no menu can draw. Use the direct compositor escape:

| Recovery path | Command or shortcut |
|---|---|
| Direct shortcut (no menu) | `Alt+Ctrl+Shift+D` (runs `~/.config/bin/hayato-display --panel-on`) |
| With a working screen | `Alt+O` → **Displays** → **Bring the internal panel back** |
| Blind over SSH | `swaymsg output eDP-1 enable` (`DSI-1` on MT8183 tablets) |
| Last resort | Reboot (the off state is never written to `40-display.conf`) |

### External monitor shows no signal

On Type-C DisplayPort docks, the chip crosspoint routes lanes independently of the kernel connector state:

```sh
cat /sys/class/drm/card1-DP-1/status
wc -c < /sys/class/drm/card1-DP-1/edid      # 256 bytes = monitor answers EDID
ls -d /sys/class/typec/*-partner
sudo i2cget -f -y 7 0x2c 0xb4                 # 0x21 = left port, 0x12 = right port
```

- If EDID is present but the register names the other port, run `sudo /usr/local/sbin/hayato-dp-mux port1-partner.0` and replug.
- If the helper failed, inspect `journalctl -t hayato-dp-mux` (typically missing `i2c-tools`).
- If the external screen stays black after resume, run `/usr/local/bin/hayato-dp-resume` (check `journalctl -t hayato-dp-resume`).
- Saved display layout lives in `~/.config/sway/config.d/40-display.conf`; validate with `sway -C -c ~/.config/sway/config` or delete it to reset to Sway's default.

> [!NOTE]
> Night light and panel brightness do not apply to the external CRTC; adjust brightness on the monitor itself.

### Black screen after a kernel update

On Depthcharge devices, firmware boots partition `p1`, not `/boot`. Rewrite the kernel partition if the machine falls back to the firmware menu or boots an older kernel:

```sh
CONFIRM=yes /usr/libexec/hayato/install-kpart.sh
```

For verbose boot messages (never append a bare `debug`, which redirects initramfs-tools output to a file inside the initramfs):

```sh
KERNEL_CMDLINE_OVERRIDE="console=tty0 ignore_loglevel loglevel=7" \
  sudo -E ~/Dev/Hayato/core/scripts/make-kpart.sh
```

### Idle screen, lock, and DPMS issues

The idle chain in `/etc/sway/config.d/23-hayato-screensaver.conf` is **150 s** idle screen, **300 s** `swaylock`, and **360 s** panel off (DPMS).

```sh
pgrep -af swayidle
pgrep -x swaylock
swaymsg -t get_outputs | grep -i power
```

- **Screen turns off during video**: Fullscreen Chromium/papers and mpv inhibit idle via `/etc/sway/config.d/32-idle-inhibit.conf`. Background tabs and Xwayland windows (`--ozone-platform=x11`) do not inhibit; use the Waybar coffee-cup toggle as a manual override.
- **Screen stays lit after lock**: Confirm `swayidle` includes `timeout 360 'swaymsg "output * power off"'`.
- **Never locks past the idle screen**: `swayidle -w` waits for foreground commands; `hayato-screensaver` must launch its window and exit immediately.
- **Pointer disappears after closing the idle screen**: `hayato-screensaver` restores `hide_cursor` on `EXIT`.
- **Lock ignores mouse**: Intentional — type your password to unlock `swaylock`.

## Audio, Wi-Fi, DNS, and Bluetooth

### No sound or "Dummy Output"

On MT8192 (`mt8192_mt6359_rt1015p_rt5682`), `alsactl restore` must run the UCM boot sequence from udev to connect front-end and back-end DAIs:

```sh
pactl list cards short        # card should show active profile HiFi
wpctl status                  # expect Built-in Audio Speaker, not Dummy Output
sudo alsactl restore          # re-run the UCM boot sequence manually
```

- If `alsactl` fails because `/run/lock` is missing, check root ownership: `stat -c '%a %U:%G' / /etc /usr` (all must be `755 root:root`). A bad `rsync -a <tree>/ /` changes `/` ownership, causes `systemd-tmpfiles-setup` to exit `73`, and strips setuid bits from `sudo`/`su`; repair from the rescue card with `~/restore-permissions.sh`.
- ALSA-only programs failing with *audio open error: No such file or directory* need `pipewire-alsa`.
- Restore missing UCM packages with `sudo apt install alsa-utils alsa-ucm-conf`.

### Wi-Fi and network link

```sh
nmcli device wifi list
nmtui
ip -br addr
ip route
ping -c3 1.1.1.1              # link + gateway without DNS
ping -c3 deb.debian.org       # DNS + internet
ss -tunlp                     # listening TCP/UDP ports (e.g., SSH on 22)
```

`country 00` in regulatory status is normal until NetworkManager or the AP sets a country code. A saved profile that refuses to connect is often pinned with `interface-name=wlan0` (shipped profiles strip that line).

### DNS resolution

Hayato uses NetworkManager's resolver (not `systemd-resolved`, so `resolvectl` is intentionally absent):

```sh
dig example.com +short
dig @1.1.1.1 example.com
nmcli -f ipv4.dns,ipv4.ignore-auto-dns connection show \
  "$(nmcli -g GENERAL.CONNECTION device show wlp1s0)"
```

Change resolvers via `Alt+Space` → **DNS**, which updates the NetworkManager profile rather than editing the regenerated `/etc/resolv.conf`.

### Bluetooth and gamepads

```sh
bluetoothctl show             # expect Powered: yes
btmgmt info
journalctl -u bluetooth
```

If `Powered: no`, verify `bluez` and RTL8822CS firmware (`serial0-0` / `hci0`). Under BlueZ 5.8x (`ClassicBondedOnly=true`), controllers such as DualShock 4 (**PS + Share** to pair) require a cryptographic bond; re-selecting the controller in the **Bluetooth** panel (`Alt+Ctrl+B`) clears stale unbonded entries, enables pairing temporarily, bonds, trusts, connects, and restores `pairable off`.

## Packages, `hayato-apt`, and `pkg_guard`

Hayato wraps UI package actions (`hayato menu pkg`, Setup bundles, VPN plugins, `.deb` installs) in **`pkg_guard`**, which simulates every transaction with `apt-get -s` before calling `sudo`.

### Common `pkg_guard` blocks and warnings

- **Always uses `--no-install-recommends`** — Prevents unrelated tools (such as `wireguard-tools`) from pulling in `linux-image-arm64` via *Recommends*.
- **Hard `Block` (no continue button)** — Triggered whenever a transaction would:
  - install or upgrade kernel/boot packages (`linux-image*`, `linux-modules*`, `linux-kbuild*`, `linux-binary*`, `linux-base*`, `firmware-*`, `u-boot*`, `grub*`, `vboot*`, `depthcharge*`, `cgpt`, `flash-kernel`, `efibootmgr`, `systemd-boot`), or
  - remove protected core/session packages (`hayato*`, `systemd`, `libc6`, `apt`, `dpkg`, `dbus`, `seatd`, `elogind`, `initramfs-tools*`, `network-manager`, `sudo`, `greetd`, `waybar`, `foot`, `bash`, `coreutils`, `util-linux`).
- **`Warn` (Cancel preselected)** — Triggered when removing extra packages beyond what was requested or executing an unusually large change.

> [!WARNING]
> `pkg_guard` protects UI paths only. Running raw `apt` or `apt-get` in a shell bypasses it — always pass `--no-install-recommends` when installing manually, and update kernels only through the system updater.

### `hayato-apt` commands and signature failures

```sh
hayato-apt status
sudo hayato-apt enable
sudo hayato-apt disable
sudo hayato-apt upgrade-from-github --dry-run
```

| Error message | Cause and fix |
|---|---|
| `no InRelease in <dir>: refusing unsigned release packages` | Unsigned or incomplete release folder; download a full signed GitHub release (must include `InRelease`, `Packages`, and `SHA256SUMS`). |
| `GPG signature verification failed on <dir>/InRelease` | Release signature does not match `/usr/share/keyrings/hayato-archive-keyring.gpg`; do not bypass signature checks. |
| `Packages does not match the signed Release` / `<pkg>.deb does not match` | Corrupted or tampered download; re-fetch the release assets cleanly. |
| `neither gpgv nor gpg is installed` | Reinstall `gpgv` or `gnupg` before upgrading. |
| `gh CLI is required to download release assets` | Install `gh` or pass `--dir <LOCAL_DIR>` with verified release files. |

If `/etc/sway/config` was purged by an older residual-config cleanup, restore it with:

```sh
sudo apt install --reinstall hayato
swaymsg reload
```

See [Software](04-software.md) and [System](05-system.md) for the full package and update model.

## Streaming and Wyzie Subs

**Streaming** (`hayato streaming` / `hayato-streaming`) runs zero-daemon DLNA/UPnP casting with an ephemeral local HTTP server.

```sh
hayato-streaming discover --timeout 3
hayato-streaming devices
hayato-streaming status
hayato-streaming play ~/Videos/clip.mkv --mode auto
hayato-streaming stop
```

Exit codes are `0` (success), `1` (failure, message on stderr), and `2` (usage).

### TV discovery and playback issues

- **No TV found**: TV must be on the same Wi-Fi, awake, and allowing mobile control (LG webOS: *Connection → TV On With Mobile / Mobile Connection Management*). Press `Ctrl+R` to rescan.
- **Failed: `install ffmpeg`**: Install `ffmpeg` (provides both `ffprobe` and `ffmpeg`).
- **Remux/transcode or unreachable URL**: Press `p` (or `--proxy`) in **Source** mode so the laptop relays MPEG-TS over HTTP.
- **Leftover server or playback**: Press `x`, `t`, `Esc`, `Ctrl+C`, or run `hayato-streaming stop`. Verify teardown with `ss -ltnup` and `pgrep -f ffmpeg`.

### Subtitle and Wyzie Subs errors

| Symptom / error | Cause and fix |
|---|---|
| `Wyzie Subs requires an API key — press w to run Setup` | Provider key missing; press `w` in **Subtitles** (`s`) to run the 4-step Setup Wizard (**Service → Language → API Key → Test**). |
| `401 Unauthorized` / `403 Unauthorized · check API key (press w)` | Invalid or revoked API key for Wyzie Subs, SubDL, or OpenSubtitles.com; re-enter via `w`. |
| `429 Rate limited · retry in 60s` | Provider quota/rate limit hit; wait 60 s or switch provider/local sidecar. |
| `refusing non-HTTP subtitle URL` | Download link did not use `http://` or `https://` and was blocked. |
| Out-of-sync or wrong release | Press `b` in **Search Online** to mark the release `BAD` (`✕`), then adjust offset live with `[`/`]` (±0.5 s), `{`/`}` (±2 s), `0` (reset), or `f` (`Normal`, `23.976→25`, `25→23.976`). |
| Image-based track (`PGS` / `VOBSUB`) | Marked burn-in only; choose a text `.srt`/`.vtt` sidecar or search online (`o`). |

Subtitle API keys, saved TVs, recent files, and per-movie subtitle history (`USED` / `TRIED` / `BAD`) live in `~/.local/state/hayato/streaming.json` with mode `0600`. Delete that file to reset saved state. See [Streaming](13-streaming.md) for full details.

## Steam Downloader

**Steam** (`hayato-steam`, pure-Rust `steamroom` downloader) fetches depots into `~/Downloads/steam/<app-id>` without `steamcmd` or .NET.

```sh
hayato-steam --self-test
```

| Symptom / error | Cause and fix |
|---|---|
| `Enter a Steam app ID ...` or `not a Steam app ID or store link` | Enter a bare numeric ID (`480`) or a store link like `https://store.steampowered.com/app/480/`. |
| `Steam has no metadata for app <id>` | Check connectivity, verify the app ID exists, or sign in for non-public/owned apps. |
| Saved token rejected on lookup | Only account name and refresh token are saved in `~/.local/state/hayato/steam.json` (`0600`). Press `Ctrl+L` to start a new QR sign-in. |
| Phone camera cannot scan QR (or `qrencode` missing) | Press `Ctrl+Y` to copy the Steam sign-in URL and open it on your phone. |
| Folder missing from library pane | Press `Ctrl+R` to rescan `~/Downloads/steam`; press `Ctrl+O` to open the selected folder. |

> [!NOTE]
> Free apps download anonymously without sign-in. Passwords are never stored. See [Games](08-games.md#steam-downloader).

## Phone Connect and `devices.json.bad` Recovery

**Phone** (`hayato share --tab phone`, alias `hayato connect`) is strictly opt-in and zero-daemon: its TLS/WSS server, KDE Connect LAN listener, and discovery scanner stop when you close the window or switch away from an idle tab.

### Quick status and forced stop

```sh
hayato connect --status     # prints paired=<N> store=<path>
hayato connect --devices    # prints <id>\t<name>\t<user_agent>
hayato connect --stop       # stops live session (SIGTERM + removes session.json)
```

Live runtime metadata lives in `$XDG_RUNTIME_DIR/hayato-connect/session.json`.

### Recovering a corrupt trust store (`devices.json.bad`)

If `~/.config/hayato/connect/devices.json` contains invalid JSON, `TrustStore::load_from` **does not silently overwrite it**: it preserves the corrupt file at `~/.config/hayato/connect/devices.json.bad` and starts with an empty trust store so you can inspect or recover paired entries.

1. Check the preserved backup:
   ```sh
   cat ~/.config/hayato/connect/devices.json.bad
   ```
2. If you can repair the JSON (for example, fix a trailing comma or truncation), validate and restore it with mode `0600`:
   ```sh
   jq . ~/.config/hayato/connect/devices.json.bad > ~/.config/hayato/connect/devices.json
   chmod 600 ~/.config/hayato/connect/devices.json
   hayato connect --status
   ```
3. Otherwise, delete `devices.json.bad` once inspected and re-pair your phone with a fresh 6-digit SAS code in `hayato share --tab phone`.

See [Share](12-share.md) for tab shortcuts and lifecycle rules.

## Local Agent, `llama-server`, and SSRF Errors

The local agent console (`Alt+`` `, `hayato-quake` / `hayato menu agents`) runs GGUF models (`Qwen3.5-0.8B` or `Qwen3-1.7B`) through a managed `llama-server` on `127.0.0.1` pinned to big cores `4-7`.

### `llama-server` errors

| Error message | Cause and fix |
|---|---|
| `llama-server is not installed — run hayato-model --fetch or install llama.cpp` | Install `llama.cpp` or fetch the runtime/model via `hayato-model --fetch` (or `hayato menu agents --tab local`). |
| `llama-server exited early (<code>)` | Usually out of memory, missing GGUF file, or incompatible flags. Quit unused heavy apps (`Ctrl+Q` in the console drops `llama-server` to free RAM) and press `Ctrl+R` to reload. |
| `llama-server did not become healthy within 25 s` | Model load exceeded the 25 s startup window (slow storage or CPU contention). Retry with `Qwen3.5-0.8B` or reload with `Ctrl+R`. |
| `cannot connect to llama-server` / `closed stream before [DONE]` | The local process exited or was killed by `systemd-oomd` mid-stream. Reload with `Ctrl+R`. |
| `HAYATO_LLM_URL must use http://loopback:port` or `refused non-loopback host` | `HAYATO_LLM_URL` only accepts loopback `http://` endpoints (`127.0.0.1`, `localhost`, or `[::1]`). Unset it or point it to a local loopback port. |

### SSRF URL-fetch guard errors

The agent's web-fetch tool enforces a strict syntactic SSRF guard allowing only public `http://` and `https://` URLs:

- `only http:// and https:// URLs are allowed` — Rejects `file://`, `ftp://`, `gopher://`, and other schemes.
- `refused local/private host` — Blocks `localhost`, `*.localhost`, `*.local`, `*.internal`, and `*.home.arpa`.
- `refused non-public or non-canonical IP` — Blocks hex (`0x...`), octal (`0177.0.0.1`), and single-decimal IPv4 bypass forms.
- `refused non-public IP` — Blocks loopback (`127.0.0.0/8`, `::1`), RFC 1918 private ranges, CGNAT (`100.64.0.0/10`), link-local, unspecified, multicast, documentation, and IPv6 ULA/link-local addresses.

To verify the MCP safety manifest (read/propose-only, no destructive apply tools), run:

```sh
./desktop/scripts/check-desktop.sh --only mcp
```

See [Agents](07-agents.md) for local model setup and permissions.

## Compositor, Bar, Keys, and Gestures

- **Missing bar and shortcuts**: Verify `/etc/sway/config` exists (`sway -C -c /etc/sway/config`). If missing, run `sudo apt install --reinstall hayato && swaymsg reload`. If the bar hangs waiting for the portal, inspect `journalctl --user -u xdg-desktop-portal -n 20` and confirm `/etc/sway/config.d/00-session-env.conf` imports `WAYLAND_DISPLAY`.
- **Red config error bar**: Run `sway -C -c ~/.config/sway/config`. Note that while duplicate `bindsym` silently overrides, a duplicate `bindgesture` triggers the error bar on `swaymsg reload` — keep gestures in `/etc/sway/config.d/22-workspace-gestures.conf` and edit that regex rather than duplicating it.
- **Three-finger up/down swipes do nothing**: By design they only fire in focused browser windows (`app_id` matching `^(chromium|firefox|librewolf)`). Confirm `command -v wtype` and check focused `app_id` with `swaymsg -t get_tree | jq -r '.. | objects | select(.focused==true) | .app_id'`. Keep `/etc/chromium.d/hayato` so Chromium stays on Wayland rather than Xwayland.
- **Key does nothing (`keyd`)**: Run `sudo keyd.rvaiya reload` after editing `/etc/keyd/default.conf`. Press `backspace+escape+enter` to force `keyd` to exit and release the keyboard if a mapping locks you out.
- **Bar spinner never stops**: Clear stale busy markers with `rm -rf "$XDG_RUNTIME_DIR/hayato-busy"/* && pkill -RTMIN+8 waybar` (markers also auto-expire after five minutes).
- **Launcher empty or missing icons**: Check `/usr/share/applications` for visible `.desktop` entries and `/usr/share/icons/Hayato` for PNG icons (rebuilt on the host with `desktop/scripts/make-icons.sh`).
- **Manual closes immediately**: Test `glow /usr/share/doc/hayato/01-welcome.md`; `~/.config/glow/glow.yml` must point at `~/.config/glow/tokyo-night.json` by absolute path.
- **Wrong app opens a file**: Check `command -v chromium papers imv mpv chafa bat`.

## Notifications, OSD, and VNC Sharing

### No notifications (`hayato-notify`)

`hayato-notify` (not `mako`) owns `org.freedesktop.Notifications` on the session bus and starts from `/etc/sway/config.d/20-notifications.conf`:

```sh
busctl --user list | grep Notifications
pgrep -a hayato-notify || exec hayato-notify
hayato-notify --config
```

Use `Alt+Ctrl+N` for notification history and do-not-disturb, `Alt+,` to act on the newest notification, `Alt+Shift+,` to dismiss it, and `Alt+Ctrl+,` to clear the stack.

### Volume or brightness keys show no overlay / fail one direction

- Confirm `~/.config/bin/osd` is executable and `hayato-notify` is running.
- Brightness writes require `video` group permissions (`sudo udevadm control --reload && sudo udevadm trigger`).
- `brightnessctl` rejects `-5%` as an option flag; `~/.config/bin/osd` uses the trailing-sign form `5%-`.

### Screen sharing (VNC) shows nothing

1. Check `hayato-vnc status` (expect `localhost:5900 · read-only`). If missing, install `wayvnc`.
2. Inspect `$XDG_RUNTIME_DIR/hayato-vnc/wayvnc.log` and `ss -ltnp | grep 5900`.
3. `wayvnc` binds only to `127.0.0.1:5900` by design (never `0.0.0.0`). Forward over SSH from the viewing machine:
   ```sh
   ssh -L 5900:127.0.0.1:5900 <user>@hayato
   ```
4. Input is disabled (`--disable-input`, view-only). Refresh the bar indicator with `pkill -RTMIN+8 waybar`.

## Fonts, Icons, Theme, and GTK4

### Terminal or menu icons render as boxes

Verify fontconfig resolves the exact symbol families listed in `~/.config/foot/foot.ini`:

```sh
fc-match 'Symbols Nerd Font Mono'          # SymbolsNerdFontMono-Regular.ttf
fc-match 'Font Awesome 6 Brands Regular'   # fa-6.7.2-brands-400.ttf
fc-match emoji                             # Noto Color Emoji
fc-list :lang=ar                           # non-empty = fonts-noto-core present
```

Reinstall missing packages with `sudo apt install fonts-nerd-symbols fonts-font-awesome-legacy`, then log out and back in. For CJK text, install `fonts-noto-cjk` (deliberately excluded from the base image due to size).

### Code blocks in Chromium render as boxes or blank spaces

Debian's `fonts-nerd-symbols` ships `/etc/fonts/conf.d/10-nerd-font-symbols.conf`, which hijacks monospace families (`Liberation Mono`, `Roboto Mono`, `Fira Code`) to the symbols-only font. Hayato disables that file, ships `fonts-liberation`, and installs `/etc/fonts/conf.d/46-monospace-aliases.conf`. If an APT upgrade restores it:

```sh
sudo rm -f /etc/fonts/conf.d/10-nerd-font-symbols.conf
fc-cache -f
```

### Locale warning in `foot`

If `foot` prints `warning: foot: 'C' is not a UTF-8 locale, falling back to 'C.UTF-8'`, ensure `/etc/pam.d/greetd` includes:

```text
session	required	pam_env.so readenv=1
session	required	pam_env.so readenv=1 envfile=/etc/default/locale
```

Log out and back in afterwards.

### White GTK4 windows, missing Print, or screen readers

- **White GTK4 window (`papers`)**: Ensure `~/.config/gtk-4.0/settings.ini` and `~/.config/gtk-4.0/gtk.css` exist (run `./desktop/scripts/check-desktop.sh --only theme` or check `hayato theme diff`).
- **Print reports no print service**: `cups` is not preinstalled; run `sudo apt install cups` if you need printing.
- **Screen reader finds nothing**: `at-spi2-core` is omitted by default (session sets `NO_AT_BRIDGE=1` and `GTK_A11Y=none` while missing). Install `sudo apt install at-spi2-core orca` and log in again.

## Camera, Clipboard, Translate, and Tablet Mode

### Camera shows nothing

```sh
lsusb | grep -i cam                         # 0408:30d5 ... UVC WebCam
sudo dmesg | grep -i uvc
ffmpeg -f v4l2 -i /dev/video0 -frames:v 1 /tmp/cam.png
```

- Missing `/dev/video0` with USB present: `sudo modprobe uvcvideo`; check `video` group membership (`id`, then `sudo usermod -aG video "$USER"` and re-login).
- Black `guvcview` preview: adjust exposure in **Image Controls** or wait a second for auto-exposure.
- Busy device: V4L2 opens exclusively — close the browser tab or other app (`Alt+Q`) holding `/dev/video0`.
- Flatpak apps cannot see the camera (no `org.freedesktop.portal.Camera` backend); native apps (`guvcview`, Chromium, `ffmpeg`) work directly.

### Clipboard history is empty

```sh
pgrep -fx 'wl-paste --watch cliphist store' || echo 'watcher not running'
cliphist list | head
```

History lives in `~/.cache/cliphist/db`; open and clear it with `Alt+Ctrl+V`.

### Translation fails

`Alt+Ctrl+T` tries Google's JSON endpoint, then MyMemory. If offline, `ping -c1 1.1.1.1` confirms connectivity. When the card title ends in **(MyMemory)**, set the fallback source language if auto-guess is wrong:

```sh
printf 'fallback_source=es\n' >> ~/.config/hayato/translate.conf
```

The full translation is always copied to the clipboard (`wl-paste -n`).

### Tablet mode and rotation

```sh
grep -A5 cros_ec_buttons /proc/bus/input/devices   # expect SW=3 (lid + tablet)
~/.config/bin/tablet-mode status
~/.config/bin/tablet-mode calibration
```

- Toggle manually with **Settings → Tablet mode** or `~/.config/bin/tablet-mode on|off`.
- Calibrate upright while holding the device in portrait/tablet mode: `~/.config/bin/tablet-mode calibrate` (writes `normal=<axis><sign>` to `~/.config/hayato/tablet.conf`; delete the file to restore default).
- Never disable `cros_ec_buttons` as a keyboard — it carries the tablet switch too (`check-system.sh` flags suspended switches as `FAIL`).

## Storage, Swap, Hibernation, and Profiles

### USB drive does not auto-mount

```sh
systemctl status 'hayato-automount@*'
journalctl -b -u 'hayato-automount@*'
```

- No unit fired: check `/etc/udev/rules.d/90-hayato-automount.rules` and run `sudo udevadm control --reload`.
- `Not authorized`: confirm `plugdev` group (`id -nG`; fix with `sudo usermod -aG plugdev "$USER"` and re-login) and `systemctl is-active polkit`.
- Mounted `(read-only)`: run `sudo fsck.vfat -a /dev/sdX1` (or `fsck.exfat`).
- Toggle off: check **Settings → Auto-mount USB drives** or `enabled=no` in `~/.config/hayato/automount.conf`.
- Drives inserted before boot and internal SD cards are mounted manually via **Places**.

### Hibernation refuses or boots fresh

Inspect every precondition without hibernating:

```sh
~/.config/bin/sway-hibernate --status
```

- `swap` empty: zram cannot hold a resume image — create disk swap in **Places → Swap**.
- `swap_kb < need_kb`: resize swap above the kernel image requirement (~2/5 of RAM).
- `resume=no`: bake the resume spec into `p1` with `CONFIRM=yes RESUME=yes /usr/libexec/hayato/install-kpart.sh`.
- `resume_broken=yes`: relabel the card (`sudo swaplabel -L hayato_swap <device>`) or remove resume (`CONFIRM=yes RESUME=no /usr/libexec/hayato/install-kpart.sh`).

### Profile export/restore issues

- **Stick missing from Export**: Read-only dirty FAT/exFAT (`fsck`), root-owned ext4 (`ls -ld /run/media/$USER/<LABEL>`), unmounted (pick **Mount LABEL**), or the boot/root disk (intentionally excluded).
- **SSH/GPG errors after restore**: `chmod 700 ~/.ssh && chmod 600 ~/.ssh/id_*` and `gpgconf --kill gpg-agent`.
- **Undo a restore**: Pre-restore backup is saved at `~/.cache/hayato/backups/profile-before-restore-<date>.tar.zst` (pass to `hayato-profile import` or extract with `tar --zstd -x -C ~`).
- **Auxiliary swap / Format tools "missing"**: The `hayato` binary appends `/usr/sbin:/sbin` and `~/.config/bin` to `PATH` automatically.

### Machine thrashing / low memory

`systemd-oomd` terminates runaway hogs at 50 % memory pressure. Inspect consumers and exit if stuck:

```sh
ps -eo pid,rss,comm --sort=-rss | head
cat /proc/pressure/memory
```

Use `Alt+Shift+E` to log out or switch to a VT (`Ctrl+Alt+top row` with `keyd`).

## Games and Gamepads

See [Games](08-games.md) for the full library guide.

- **Missing core badge**: Install the named `libretro-*` package (for example `sudo apt install libretro-snes9x`).
- **Missing RetroArch**: Build with `scripts/build-retroarch.sh` and install via `core/scripts/install-retroarch.sh`.
- **BIOS files**: PS1 needs `scph5501.bin` (US) in `~/Games/bios/`; PC Engine CD needs `syscard3.pce`; N64 needs none.
- **Zipped ROMs**: Place inside the platform directory (`~/Games/nes/game.zip`), one ROM per zip; keep PS1 `.cue`/`.bin` and `bios/` files unzipped.
- **Library blank / GPU issue**: Launch with `HAYATO_GAMES_NO_ACCEL=1`; inspect `~/.local/state/hayato/games/host.log` and confirm `command -v hayato-games` prints `/usr/bin/hayato-games`.
- **Gamepad unresponsive in menus**: Verify `pgrep -f 'hayato gamepad'`, `command -v wtype`, and focused `hayato-*` window (start manually with `hayato gamepad` if needed).
- **DualShock 4 / DualShock 3**: DS4 pairs with **PS + Share** (disconnects quickly below ~15 % battery; USB enables rumble). DS3 pairs once over USB with **PS**. Remap buttons in **Settings → Input → Controller** (for Hayato menus) or RetroArch **F1 → Quick Menu → Controls → Save Game Remap** (for games).
- **No raw events**: Run `evtest /dev/input/eventX` to confirm `BTN_DPAD_*` or `ABS_HAT0*` events arrive.

## Renamed Tools (Old Name to Canonical Name)

Old CLI names, symlinks, and search keywords continue to work as aliases:

| Old name / brand | Canonical name | CLI (aliases kept) |
|---|---|---|
| Files (window) | **Filer** | `hayato-filer` |
| Cassette | **Music** | `hayato-cassette` |
| Audio output / Audio & Per-App Mixer | **Sound** | `hayato menu audio`, `bar-audio` |
| Theme Selector / Theme & Appearance | **Themes** | `hayato menu theme`, `hayato-theme-picker` |
| Developer | **Backup & Health** | `hayato menu dev`, `hayato-dev` |
| End a process / Processes | **Activity** | `hayato menu kill`, `hayato-kill` |
| Time zone / Date & Time Studio | **Date & time** | `hayato menu tz`, `hayato-tz` |
| Display arrangement / Display Studio | **Displays** | `hayato menu display`, `hayato-display` |
| Remote Desktop (VNC) / Screen Share (VNC) | **Screen sharing** | `hayato menu vnc`, `hayato-vnc` |
| SSH / Remote Login (SSH) | **Remote login** | `hayato menu ssh`, `hayato-ssh` |
| Auxiliary swap / Memory & Swap Studio | **Swap** | `hayato menu swap`, `hayato-swap` |
| Format a disk / Format Studio | **Format** | `hayato menu format`, `hayato-format` |
| Window switcher | **Windows** | `hayato menu window`, `hayato-window` |
| Run command | **Run** | `hayato menu run`, `hayato-run` |
| Setup Assistant / Personal Setup Assistant | **Setup** | `hayato menu setup` |
| System Installer | **Install Hayato** | `hayato installer`, `hayato-installer` |
| Greeter settings / Greeter Settings | **Login screen** | `hayato menu greeter` |
| Translate Studio | **Translate** | `hayato menu translate`, `translate` |
| Power menu | **Power** | `hayato menu power`, `hayato-power` |
| Lock screen | **Lock** | `sway-lock` |
| About Hayato | **About** | `hayato menu about`, `hayato-about` |
| Hayato Menu | **Menu** | `hayato menu`, `bar-menu` |

## Related Chapters

- [Shortcuts](03-shortcuts.md) — full keybinding reference (`Alt+/`, `Alt+Q`, `Alt+minus`, `Alt+Space` / `Alt+D`)
- [Software](04-software.md) — installed applications, `hayato-apt`, and `pkg_guard`
- [System](05-system.md) — boot chain, kernel updates, SSH, and power management
- [Agents](07-agents.md) — local models, `hayato-quake`, and MCP tools
- [Games](08-games.md) — RetroArch, native HTML games, and `hayato-steam`
- [Share](12-share.md) — Send, Receive, Phone Connect, and QR codes
- [Streaming](13-streaming.md) — DLNA/UPnP casting and subtitle setup
