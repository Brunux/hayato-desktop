# The system

Hayato pairs a clean Debian (`forky`, arm64) base with pluggable boot backends, memory tuning for 4 GB devices, a native Wayland idle and notification pipeline, and a pure-Rust installer that works across Chromebooks, UEFI machines, and U-Boot SBCs.

## At a glance

| Topic | Key path or command |
|---|---|
| Boot backend config | `/etc/hayato/deviceinfo` (`deviceinfo_boot_type`: `depthcharge`, `uefi`, `extlinux`) |
| Boot refresh helper | `sudo CONFIRM=yes /usr/libexec/hayato/install-boot.sh` |
| System health report | `check-system.sh` |
| Installer (TUI & headless) | `hayato installer` / `hayato installer --check` |
| Idle timeouts | `~/.config/hayato/idle.conf` (defaults: 150 s / 300 s / 360 s) |
| Notification log | `~/.local/state/hayato/notify/history.jsonl` (**Alt+Ctrl+N**) |
| Auxiliary swap & hibernate | `hayato menu swap` / `sway-hibernate --status` |
| VPN client | `hayato menu vpn` (**Alt+Shift+V**) |
| VNC screen sharing | `hayato-vnc status` (loopback `127.0.0.1:5900` only) |
| System backup / restore | `/usr/libexec/hayato/{backup,restore}-system.sh` |

## Disk layout by boot backend

Hayato reads `deviceinfo_boot_type` from `/etc/hayato/deviceinfo` instead of assuming ChromeOS partitions on every board:

| Backend | Targets | Partition layout |
|---|---|---|
| `depthcharge` | `google-asurada`, `google-kukui` | `p1` `pmOS_kernel` (128 MiB signed `lz4` FIT kpart), `p2` `pmOS_boot` (512 MiB ext2 at `/boot`), `p3` `pmOS_root` (ext4 root) |
| `uefi` | `arm64-uefi` | `p1` `hayato_efi` (512 MiB FAT32 `HAYATO_EFI`, `systemd-boot`), `p2` `hayato_root` (ext4 root) |
| `extlinux` | `arm64-extlinux` | 16 MiB U-Boot reservation, `p1` `hayato_boot` (512 MiB ext2, `/boot/extlinux/extlinux.conf`), `p2` `hayato_root` (ext4 root) |

On all three backends, `/etc/kernel/postinst.d/zz-hayato-boot` and `/etc/initramfs/post-update.d/zz-hayato-boot` invoke `/usr/libexec/hayato/install-boot.sh` automatically after kernel or initramfs updates. To refresh manually on a Chromebook:

```sh
sudo CONFIRM=yes /usr/libexec/hayato/install-kpart.sh
```

`install-kpart.sh` locates the active partition via `kern_guid` in `/proc/cmdline`, rebuilds and dev-signs the FIT image, backs up the previous image to `~/.cache/debian-aarch64/work/`, and writes it only when `CONFIRM=yes` is set.

## Boot splash, kernel, and memory

### Boot splash

Booting displays the minimalist pixel-art **Hayato** Plymouth splash (`/usr/share/plymouth/themes/hayato/`) on a Tokyo Night `#1a1b26` canvas, transitioning directly into `hayato-greeter` under `greetd`. It is enabled with `splash` and `plymouth.ignore-serial-consoles` in `/etc/hayato/kernel-cmdline.conf` so device-tree UARTs do not suppress the graphical splash.

### Kernel

- **`google-asurada` & `google-kukui`** run the custom **`mediatek-mt81` (`7.2.7`)** kernel built from `devices/kernels/mediatek-mt81/` with built-in MediaTek display, MMC, `panfrost` GPU, and `ext4`, plus **MGLRU** enabled, `schedutil` CPU governor, `1000 Hz` timers, full preemption, and `madvise` transparent huge pages.
- **`arm64-uefi` & `arm64-extlinux`** run Debian `forky`'s packaged `linux-image-arm64` kernel with broad multi-vendor firmware.

### Memory and zram

On 4 GB devices, `zram` provides **1.9 GB** of compressed swap (half of RAM, priority `100`). Capping zram at half of RAM prevents incompressible data from exhausting physical memory before overflowing to optional disk swap (priority `10`). Tuning keeps things responsive under pressure:

- `vm.page-cluster = 0` — decompress one 4 KB page at a time instead of thrashing LITTLE-core L1 caches.
- `vm.vfs_cache_pressure = 100` — reclaim clean directory cache before evicting process pages.
- `vm.watermark_boost_factor = 0` — reduce premature `kswapd` churn.
- `systemd-oomd` — terminates runaway processes at 50% memory pressure instead of freezing.

Inspect live usage with `swapon --show`, `zramctl`, and `cat /sys/block/zram0/mm_stat`.

## Idle, lock, and screen wake

The idle pipeline lives in `/etc/sway/config.d/23-hayato-screensaver.conf` and runs in three steps:

| Delay | Action |
|---|---|
| **150 s** | Launch fullscreen `hayato-screensaver` (`Hayato_` wordmark cycling eagle frames) |
| **300 s** | Lock the session (`sway-lock`, stops the screensaver first) |
| **360 s** | Power off the display (`swaymsg "output * power off"`) |

Customize delays in **Settings → Power & Idle → Idle & lock** (writes `~/.config/hayato/idle.conf`, loaded at login by `~/.config/bin/hayato-idle`; `0` disables a step). Any input wakes the screensaver and panel; `swaylock` requires your password to unlock.

Fullscreen videos/presentations in Chromium or `papers`, and videos in `mpv`, inhibit idle automatically (`/etc/sway/config.d/32-idle-inhibit.conf`). Click the **coffee cup** icon on Waybar to hold the screen awake manually (right-click opens Idle & lock settings).

## Notifications (`hayato-notify`)

`hayato-notify` renders anti-aliased Wayland layer-shell cards at top-right using the active theme palette, with urgency borders/dots (low, normal, critical), progress bars (`value:0..100` for volume/brightness OSD and long tasks), grouping, and repeat collapse badges (`×N`).

- **Left-click body**: opens the saved file's folder in Files (for file cards), runs the default action, or dismisses.
- **Left-click action pill / `✕`**: invokes that D-Bus action or closes the card.
- **Right-click / middle-click**: dismisses the card / dismisses all cards from that app.
- **Keyboard**: **Alt+Comma** acts on the newest card, **Alt+Shift+Comma** dismisses it, **Alt+Ctrl+Comma** clears the stack, and **Alt+Ctrl+N** opens history (`Enter` copies, `Ctrl+Z` restores the last toast, toggle Do Not Disturb).

History is stored in JSONL at `~/.local/state/hayato/notify/history.jsonl`. Secrets and generated passwords are never written to notification bodies.

## Health checks, caches, and backups

Two caches are pre-built into every image by `core/scripts/rootfs-setup.sh`: `/var/cache/fontconfig` and `/usr/share/icons/Hayato/icon-theme.cache`. Run `check-system.sh` after strange boots or upgrades to check firmware, input, idle hooks, caches, and stray daemons.

Back up or restore bare-metal partitions (preserving ACLs and xattrs, plus `README.md` and `SHA256SUMS`):

```sh
sudo /usr/libexec/hayato/backup-system.sh /media/you/BACKUP
sudo CONFIRM=yes /usr/libexec/hayato/restore-system.sh /media/you/BACKUP /dev/mmcblk0
```

`restore-system.sh` requires a target disk of matching size and refuses to overwrite the currently running disk.

## Remote login (SSH)

`openssh-server` (`ssh.service`) is enabled at boot as a recovery path.

> [!WARNING]
> Live images ship with passwordless login for `brunux` (press **Enter**; custom builds may set the legacy default `debian`) and passwordless `sudo` (`/etc/sudoers.d/90-hayato-live`), plus the marker file `/etc/hayato/default-password`. Installed systems remove passwordless `sudo` and require a non-default password. On a live image, change the password via **Settings → Change password** (which removes the marker) or run `passwd && sudo rm /etc/hayato/default-password`.

To disable SSH completely:

```sh
sudo systemctl disable --now ssh
```

## Administrator password

On installed systems, `hayato` prompts for elevation via a single **Admin password** card inside the window:

- Shows the exact command and reason before running.
- Feeds your password once to `sudo -v` (cached for ~15 minutes for that terminal only; commands then run with `sudo -n`).
- Never passes passwords via argv or temp files.
- Stops after 3 wrong attempts (`r` starts over); accounts outside the `sudo` group see instructions to run `sudo adduser <name> sudo`.
- Background reads never prompt — they display `needs admin` instead.
- If run in a plain terminal, `sudo` asks normally; with no terminal at all, `hayato` exits with a clear message instead of hanging.

Power actions (`suspend`, `hibernate`, `reboot`, `power off`) never ask for `sudo` because `systemd-logind` grants them to the active session.

## Time zone & DNS

- **Time zone** (**Settings → Time zone** or `hayato menu tz`): searches `timedatectl list-timezones`, runs `timedatectl set-timezone`, restarts `waybar` so the clock updates, and toggles `systemd-timesyncd`. Run `hayato menu tz --status` to inspect.
- **DNS** (**Settings → DNS** or `hayato menu dns`): sets IPv4 DNS (`ipv4.dns` / `ipv4.ignore-auto-dns`) on the active NetworkManager connection — Automatic (DHCP), Cloudflare, Google, Quad9, AdGuard, or custom — reactivates the connection, and reads back the active resolvers. Does not alter IPv6 DNS. Run `hayato menu dns --status` to inspect.

## VPN (WireGuard & OpenVPN)

`hayato menu vpn` (**Alt+Shift+V** or **Settings → Network → VPN**) manages WireGuard (`.conf`) and OpenVPN (`.ovpn`) tunnels directly through NetworkManager:

- **`n` / `e`**: create or edit a profile with inline protocol switch, live validation, WireGuard keygen (`Ctrl+G`), copyable public key (`Ctrl+Y`), secret reveal (`Ctrl+T`), and OpenVPN CA picker (`Ctrl+O`).
- **`v` / `Ctrl+V`**: paste a `.conf` or `.ovpn` directly from the clipboard into the form.
- **`i`**: import a `.conf` or `.ovpn` file through **Files**.
- **`Enter` / `c`**: connect or disconnect (shows live IPv4 address and TX/RX counters).
- **`a` / `u` / `d`**: toggle autoconnect, store OpenVPN credentials, or delete (Cancel-first confirmation).
- **Waybar**: `custom/vpn` stays hidden when disconnected and displays a shield icon while active (left-click opens VPN, right-click disconnects). Check status with `hayato menu vpn --status`.

### Hotel and airport Wi-Fi (captive portals)

When NetworkManager reports `portal` or `limited` connectivity, `hayato menu net` (**Alt+Ctrl+W**) surfaces a **Sign in to this network** row at the top that opens the redirect URL (`http`/`https` only) in Chromium. Run `hayato menu net --portal` to print the URL or `none`.

## Screen sharing (VNC over SSH)

`wayvnc` shares this session on **`127.0.0.1:5900` only** — never exposed on the LAN — using SSH as authentication and encryption. Start it from **Settings → Share this screen** or `hayato-vnc`:

- **Share this screen (default)**: read-only (`wayvnc --disable-input`), showing an eye icon on Waybar.
- **Allow remote control**: enables viewer keyboard and pointer input, showing a keyboard icon on Waybar.
- Right-click the Waybar icon or run `hayato-vnc stop` to end immediately. Nothing stays resident when off.

From another machine:

```sh
ssh -L 5900:127.0.0.1:5900 <user>@hayato
```

Then connect any VNC client to `localhost:5900` (video only — no audio). Check live state with `~/.config/bin/hayato-vnc status`.

## Suspend and hibernate

- **Suspend**: the Lock key (`XF86Sleep`) runs `sway-lock` while `systemd-logind` suspends. **Alt+Shift+Escape** runs `sway-lock --wait && sway-suspend` via `loginctl suspend` (logs to `~/.cache/sway-suspend.log`).
- **Hibernate**: enabled only when a disk swap partition labeled `hayato_swap` (2 GiB minimum recommended) **and** `resume=LABEL=hayato_swap` on the kernel command line are both present.

Use **Auxiliary swap** (`hayato menu swap` or **Places → Auxiliary swap**) to adopt an existing swap partition or create a new one (whole card or 2/4/8 GiB, priority `10` below zram's `100`). From the same screen you can enable or disable `resume=LABEL=hayato_swap`, or run directly:

```sh
sudo CONFIRM=yes RESUME=yes /usr/libexec/hayato/install-boot.sh
~/.config/bin/sway-hibernate --status
```

`install-boot.sh` preserves any existing `resume=` argument across kernel upgrades; pass `RESUME=no` to remove it. `sway-hibernate` refuses to hibernate if swap is missing, too small, or `resume=` points at an unreachable device.

## Installing Hayato (`hayato installer`)

`hayato installer` is a pure-Rust wizard (and headless CLI) supporting `depthcharge`, `uefi`, and `extlinux` targets:

```sh
hayato installer                                # interactive full-screen wizard
hayato installer --check                        # verify boot type and disk safety
hayato installer --dry-run                      # simulate the wizard non-destructively
sudo hayato installer apply --clone --confirm   # headless live-clone install
```

1. **Welcome & Pre-Flight** — reads `/etc/hayato/deviceinfo` safely, detects hardware, and enforces the strict safety invariant (resolving `/`, `/boot`, `/boot/efi`, and `kern_guid` via `/proc/self/mountinfo` and sysfs; refusing active disks, partitions, virtual devices, or unresolvable roots).
2. **Localization** — timezone, locale, and keyboard layout with live preview.
3. **User & Host** — account details, masked password piped to `chpasswd` (rejects `debian` and reserved usernames), hostname, and SSH host-key regeneration.
4. **Target Storage** — shows the boot-specific GPT layout, optional **Enable hibernate (`resume=LABEL=hayato_swap`)** toggle (`--hibernate` / `--no-hibernate` in `--clone` mode), starts focus on **Cancel / Back**, and unlocks erase only after typing the target short name (e.g. `mmcblk0`, `nvme0n1`) or `DESTROY`.
5. **Progress** — runs the root worker with `systemd-inhibit`, streams `rsync --info=progress2`, and locks cancellation once partitioning begins (`Esc` detaches cleanly).
6. **Completion** — writes `/etc/hayato/installation`, runs `e2fsck -f -n`, shows boot instructions, and offers reboot or stay.

On Chromebooks, `/usr/libexec/hayato/install-emmc.sh` remains available as a manual recovery script. ChromeOS developer mode boots internal eMMC with **Ctrl+D** and microSD/USB rescue media with **Ctrl+U**.

## Updates, Software, and Activity

```sh
sudo hayato-apt enable                     # enable Cloudsmith APT repo (once)
sudo apt update && sudo apt full-upgrade   # upgrade Debian + Hayato .debs
sudo hayato-apt upgrade-from-github        # or install directly from GitHub Release .debs
check-system.sh
```

- **Software** (`hayato menu software`): five tabs switched with `Ctrl+1` … `Ctrl+5` (`Discover`, `Installed`, `Updates`, `Cleanup`, `Packages`). See [Software](04-software.md).
- **Activity** (`hayato menu kill`): live memory gauge and user processes sorted by RSS (left-click Waybar `sysmon`; press `Ctrl+B` inside to launch `btop`).
