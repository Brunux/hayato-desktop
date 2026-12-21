# Games & Steam

Browse retro ROMs and built-in Cyberdeck WebKit arcade games in one shelf, and download Steam depots natively on ARM64 without `steamcmd` or .NET.

## At a glance

| Surface | Open with | CLI | Purpose |
|---|---|---|---|
| **Games Library** | `Alt+Space` → *Games* | `hayato menu games` | Unified shelf over RetroArch ROMs (`~/Games`) and HTML/Phaser 3 arcade games |
| **Steam Downloader** | `Alt+Space` → *Steam* | `hayato menu steam` / `hayato-steam` | Pure-Rust (`steamroom`) PICS lookup, QR sign-in, and depot downloader to `~/Downloads/steam/<app-id>` |
| **Gamepad Daemon** | Starts at login | `hayato gamepad` | Maps USB/Bluetooth controllers to `hayato-*` TUI windows via `wtype` |

The Games Library exits before launching a game and reopens when you quit, so the TUI and game window never share RAM simultaneously on a 4 GB system.

## Games Library (`hayato menu games`)

The library uses a shelf layout (**1200×780** shelf view with generated title monogram and hero card, or **1000×640** dense list view; below ~100 columns the hero steps aside). It combines two backends managed by `hayato-games-core`:

- **Retro games**: ROM files under `~/Games`, launched by Hayato's slim Wayland/GLES RetroArch build (no Qt, assets, FFmpeg, Vulkan, or online updater).
- **Hayato Arcade games**: HTML/CSS/JS bundles played fullscreen in the GTK + WebKitGTK `hayato-games` host under an isolated `hayato-game://<id>/` origin.

### Keyboard & gamepad controls

| Key | Gamepad | Action |
|---|---|---|
| `←` / `→` | D-pad / L-stick | Switch tab (`All`, `Recent`, `Favourites`, consoles, `Hayato games`) |
| `↑` / `↓` (or `j`/`k`) | D-pad / L-stick | Select game |
| `Enter` | **A** / **Cross** / **Start** | Launch selected game |
| type | — | Filter current tab by title or platform |
| `Ctrl+B` | — | Favourite / unfavourite |
| `Ctrl+O` | **X** / **Square** (`F21`) | Options (sort, layout, covers, hide missing cores, controller) |
| `Ctrl+M` | **Y** / **Triangle** (`F22`) | Open embedded manual rendered with `glow` |
| `Ctrl+G` | **L1** (`F23`) | Open game's folder in Files |
| `Ctrl+R` | — | Refresh / rescan `~/Games` |
| `Esc` | **B** / **Circle** | Clear filter, then close library |
| `Alt+F` | — | Toggle fullscreen (compositor) |

Remap controller buttons anytime in **Settings → Input → Controller** or **`Ctrl+O` → Controller** (saved to `~/.config/hayato/pad.json`, hot-reloaded with no restart).

- **DualShock 4 Bluetooth pairing**: hold **PS + Share** until the light bar flashes, then pick **Wireless Controller** in **Settings → Network → Bluetooth**. A DS4 that turns off right after connecting is below ~15% battery — plug in USB.
- **DualShock 3 pairing**: plug in via USB, press **PS**, unplug, and press **PS** again.

> [!NOTE]
> `hayato gamepad` only sends keys to `hayato-*` TUI windows. Inside RetroArch, the pad uses `udev` and RetroArch's autoconfig (`F1` opens Quick Menu; `Esc` exits back to the library). Inside HTML games, WebKit's Gamepad API handles input directly (`Ctrl+Q` or **Select+Start** held 600 ms exits).

### Options (`Ctrl+O`)

| Row | Values | Description |
|---|---|---|
| **Sort** | Title, Recent, Platform | Shelf sort order |
| **Layout** | Shelf, List | Hero cards vs. dense one-line rows |
| **Covers** | On, Off | Generated cartridge art & monogram |
| **Hide missing cores** | Off, On | Hide platforms whose core is not installed |
| **Controller** | Enter | Open controller mapping screen |

State and favourites persist in `~/.local/state/hayato/games/state.json`.

## Retro games & platforms

Drop ROMs into `~/Games/<platform>/` and press **`Ctrl+R`** to rescan. Console extensions identify the platform automatically (except `.zip`, which takes its platform from its folder). Keep **one game per `.zip`**, leave PS1 discs loose or as `.chd`, and put copyrighted firmware unzipped in `~/Games/bios/`.

| Platform | Extensions / Folders | Core | Firmware (`~/Games/bios/`) |
|---|---|---|---|
| NES / Famicom | `nes`, `fds` | `nestopia` | `disksys.rom` (FDS) |
| Super Nintendo | `sfc`, `smc`, `swc`, `fig` | `snes9x` | — |
| Game Boy / Color | `gb`, `gbc` | `gambatte` | — |
| Game Boy Advance | `gba` | `mgba` | optional `gba_bios.bin` |
| Genesis / Mega Drive | `md`, `gen`, `smd`, `32x` | `genesis_plus_gx` | — |
| Master System / Game Gear | `sms`, `gg` | `genesis_plus_gx` | — |
| PlayStation | `cue`, `chd`, `pbp`, `m3u`, `toc`, `ccd` | `mednafen_psx` | `scph5501.bin` (US), `scph5502.bin` (EU), `scph5500.bin` (JP) |
| PC Engine / TurboGrafx-16 | `pce`, `sgx` | `mednafen_pce_fast` | `syscard3.pce` (CD) |
| Virtual Boy | `vb` | `mednafen_vb` | — |
| WonderSwan | `ws`, `wsc` | `mednafen_wswan` | — |
| Nintendo 64 *(experimental)* | `n64`, `z64`, `v64` | `mupen64plus_next` | — |
| Neo Geo | `.zip` in `neogeo/`, `mvs/`, `aes/` | `fbneo` | `neogeo.zip` |
| Capcom CPS1 / CPS2 / CPS3 | `.zip` in `cps1/`, `cps2/`, `cps3/` | `fbneo` | `qsound.zip` (CPS2), `cps3.zip` (CPS3) |
| IGS PGM | `.zip` in `pgm/` | `fbneo` | `pgm.zip` |
| Arcade (other) | `.zip` in `arcade/`, `mame/`, `fbneo/` | `fbneo` | board-specific |

> [!TIP]
> Arcade romsets (`mslug.zip`, `sf2.zip`, `kof98.zip`) must keep their short MAME/FBNeo driver names — do not rename them.

Saves live in `~/.local/share/hayato/games/saves` (battery RAM) and `~/.local/state/hayato/games/states` (save states, auto-load/save enabled). User RetroArch config sits at `~/.config/retroarch/retroarch.cfg`; Hayato appends `/etc/hayato/retroarch.cfg`.

## Built-in Hayato Arcade games

Built-in HTML/Phaser 3.90 games live in `/usr/share/hayato/games/web/<name>/` (shared runtime under `_shared/`) and inherit the live session palette from `~/.config/hayato/games.css`:

- **Breakout // ICE-Breach** (`web:breakout`) — 5 mainframe nodes, chain Logic-Bombs, 6 exploit capsules, stage checkpoints.
- **Pong // Netcat Duel** (`web:pong`) — 1P Daemon Gauntlet (`cron`/`sshd`/`systemd`) & 2P local, `SYN-FLOOD` smash, kernel bumper nodes.
- **Freeway // Kernel Bus** (`web:freeway`) — 10-lane runner with lateral weave and `nice -20` Phase Dash (`Space`), Timed and Sectors modes.
- **Asterix // Daemon Sweep** (`web:asterix`) — 4-way collector with `kill -9` Phase Blink, tactical chips (`EMP`, `MAG`, `FRZ`), tier checkpoints.
- **Seaquest // Deep Kernel** (`web:seaquest`) — 4-ring underwater rescue with Active Sonar (`Shift`/`E`), hull drops, wave checkpoints.
- **Pac-Man // Root Maze** (`web:pacman`) — 4 symmetric circuit mazes, deterministic daemons, `[EMP]` pulse (`Space`), `HACK`/`PURE` modes.
- **Frozen Bubble // Packet Purge** (`web:frozen-bubble`) — 8 puzzle nodes + Endless, color-blind-safe geometric packets, packet swap (`Shift`/`E`).
- **Snake // Root Worm** (`web:snake`) — 5 firewall sectors + Endless, 2-deep turn queue, Overclock Boost (`Space`), sector checkpoints.
- **/dev/zero // 2038 Hypervisor Cell** (`web:dev-zero`) — 3-Act simulated Linux hacking & Reverse-Turing social deduction raid playable offline vs. bots or online/LAN across 2–10 handles. Host a multiplayer cell on demand:

```sh
hayato-games --serve dev-zero [--bind ADDR:PORT] [--token HEX] [--sector MOD.json]
```

Add your own web games under `~/.local/share/hayato/games/web/<name>/` with a `game.toml` and `index.html`. The host injects `Hayato.quit()`, `Hayato.back()`, and `Hayato.exitCombo`.

## Steam Downloader (`hayato-steam`)

`hayato-steam` (also opened via `hayato menu steam` or `Alt+Space` → *Steam*) is a standalone Studio binary using pure-Rust `steamroom` to resolve Steam PICS metadata and download depots into `~/Downloads/steam/<app-id>`. It runs natively on `arm64` with zero `steamcmd` or .NET dependencies.

### CLI flags

```sh
hayato-steam               # open the Studio window (1140x740 in foot)
hayato menu steam          # same Studio screen via the hayato CLI
hayato-steam --self-test   # run URL parser & account round-trip smoke check
hayato-steam --version     # print version (-V)
hayato-steam --help        # print usage (-h)
```

### Workflow & keys

1. **Compose**: enter an app ID (`480`) or store URL (`https://store.steampowered.com/app/480/...`). Press `Tab` / `Shift+Tab` to pick **Linux**, **Windows**, or **macOS**. Use `↑`/`↓` to browse existing folders in `~/Downloads/steam`, `Ctrl+O` to open the selected folder in Files, `Ctrl+R` to rescan, or `Ctrl+L` for QR sign-in.
2. **Sign-in (`Ctrl+L`)**: scans a QR code with the Steam mobile app (`Ctrl+Y` copies the challenge link if needed). Only the account name and refresh token are stored atomically (`0600`) in `~/.local/state/hayato/steam.json` — never your password. Free apps work anonymously.
3. **Confirm**: reviews matching platform depots (English or language-neutral, skipping shared depots). Press `Enter` to start downloading, `Tab` to switch platform and re-query, or `Esc` to go back.
4. **Downloading**: shows progress bar, depot/file counters, and active file. Interrupted downloads resume cleanly using file verification. Press `Esc` or `Ctrl+N` to cancel; `.hayato-steam.json` records `downloading`, `partial`, or `complete` status in the folder.

## Troubleshooting

| Symptom | Fix |
|---|---|
| *Core not installed* | Install the missing Debian package (e.g. `sudo apt install libretro-snes9x`) |
| *RetroArch is not installed* | Build/install the slim package (`scripts/build-retroarch.sh` & `core/scripts/install-retroarch.sh`) |
| PS1 game will not start | Place unzipped BIOS (`scph5501.bin`, `scph5502.bin`, or `scph5500.bin`) in `~/Games/bios/` |
| Blank HTML game window | Launch with `HAYATO_GAMES_NO_ACCEL=1` to disable WebKit hardware acceleration |
| ROM missing from shelf | Verify extension, size floor, and `~/Games` (or `HAYATO_GAMES_ROM_DIRS`), then press **`Ctrl+R`** |
| Gamepad unresponsive | See [Troubleshooting](06-troubleshooting.md) |
