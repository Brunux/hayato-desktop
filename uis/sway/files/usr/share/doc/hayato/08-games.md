# Games

The **Games** row in the root menu opens the library. The library is a
**Ratatui screen**, the same framework as every other Hayato menu, so it looks
and navigates the same in its window and fullscreen. It lists two kinds of game:

- **retro games**: ROM files under `~/Games`, run by RetroArch with one libretro
  core per platform;
- **Hayato games**: folders of HTML, CSS and JavaScript, played fullscreen in a
  **GTK + WebKitGTK** host. Ships built-in Cyberdeck ASCII Phaser 3 arcade games
  (**Breakout**, **Pong**, **Freeway**, **Asterix**, **Seaquest**, **Pac-Man**,
  **Snake**, **Frozen Bubble**, and **/dev/zero**).

It is a **shelf**: a rail of platforms at the top, a card per game down the left
(the cartridge, the title, the core and the size, the path) and a **hero** on the
right with the selected game big — its generated monogram, platform, core, size,
folder, when you last played it, and a **PLAY** button. The window is wide
because the hero is the point: **1200×780** for the shelf, **1000×640** for the
dense list, and it re-centres itself when the layout changes. Under about 100
columns the hero steps aside and the shelf keeps the whole window.

The cartridge and the monogram are **drawn from the game's own title**, not
loaded from a file: a library with no cover art still looks like a shelf, and a
theme switch repaints it with everything else.

The GTK/WebKit window exists only for playing an HTML game. The library itself
never loads a web page; its scan, ids and launch rules live in
`hayato-games-core`, shared by the TUI and the host.

## Keys and gamepad

| Keys | Does |
|---|---|
| ← / → | previous / next tab: All games, Recent, Favourites, each console, Hayato games |
| ↑ / ↓ | move through the games in the tab |
| Enter | play the selected game |
| type | filter the current tab by title or platform |
| **Ctrl+B** | favourite / unfavourite |
| **Ctrl+O** | **options**: sort, layout, covers, hide missing cores |
| **Ctrl+M** | **this manual**, inside the library: scroll it, Esc goes back |
| **Ctrl+G** | open the game's folder in Files |
| **Ctrl+R** | refresh: rescan `~/Games` |
| Esc | clear the filter, then close the library |
| Alt+F | fullscreen on or off (the compositor) |

A gamepad is optional. The framework's own windows, including this screen, are
navigated by **`hayato gamepad`**: it reads a USB or Bluetooth pad from
`/dev/input` and injects arrows, Enter and Escape with `wtype` into the focused
`hayato-*` window. D-pad/left stick are the arrows, A/Start is Enter, B is
Escape. The same pad therefore moves the root menu, Settings, Files and this
library without a separate mode.

In the Games library three more buttons carry its own actions: **X** opens the
options, **Y** the manual and **L1** the game's folder in Files. They are sent
as **F21**, **F22** and **F23**, not as bare letters or `Alt+...`, because a bare
letter types into filters and Sway reserves `Alt` as `$mod`; `F21`–`F23` are
unbound everywhere else, so a press still cannot move two things at once.
**Ctrl+B** (favourite) and **Ctrl+R** (refresh) are keyboard
keys. They follow the desktop's verb table: `Ctrl+R` refreshes in every window,
`Ctrl+S` shares and `Ctrl+F` finds, so the library binds neither of the last two
(until v0.7 they were rescan and favourite).

Those are the defaults, and they fit a **DualShock 4** as well as an Xbox pad:
**Cross** confirms, **Circle** cancels, **Square** opens the options,
**Triangle** the manual, **L1** the folder. Every button can be reassigned in
**Settings → Input → Controller**, or from the library's **`Ctrl+O` → Controller**
row, which opens the same screen in its own window. The screen works with no
pad connected — the action is chosen with ←/→ — so a preconfigured pad can be
edited before it is paired. Changes go to `~/.config/hayato/pad.json` and
`hayato gamepad` reads the file again as soon as it is saved; no restart.

A **DualShock 4** pairs over Bluetooth: hold **PS + Share** until the light bar
flashes, then choose **Wireless Controller** in **Settings → Network →
Bluetooth**. The mapper picks it up as soon as it appears, and the same pad
works in RetroArch and the HTML game host through their own input.

A **DualShock 3** is the exception: it has no pairing mode, so it pairs once
over USB — plug it in, press **PS**, unplug it and press **PS** again. BlueZ's
sixaxis support writes this machine's address into it.

**Inside a game the pad is RetroArch's own.** `hayato gamepad` stops at the
framework windows, so RetroArch reads the pad through udev and maps it from its
own profile: the image ships one for the DualShock 4 in
`~/.config/retroarch/autoconfig/udev/`, so **Cross** is the first arcade
button, **Circle** the second, **Square** the third and **Triangle** the fourth,
with both sticks, both triggers, Share, Options and PS mapped. RetroArch's own
menu still confirms with **A** — Circle — because that is its layout; **Settings
→ Input → Swap OK/Cancel Buttons** makes Cross confirm there. A change for one
game belongs in a remap (**F1 → Quick Menu → Controls → Save Game Remap**), not
in the profile. Rumble needs the cable: over Bluetooth the pad reports no
force-feedback effects.

A pad that connects, lights up and then goes dark within seconds is nearly
flat, not mis-paired: **Settings → Input → Controller** shows its charge, and
below about 15 % a DualShock 4 hangs up. Plug it in by USB — it works wired
while it charges.

The Games library does **not** use the browser's Gamepad API; the HTML game
does. RetroArch reads the pad through udev and its own autoconfig, so a pad
never moves two things at once.

## Steam downloader

**Steam** in the root menu's *Play* group (`hayato menu steam`, also the
**Steam** launcher entry) opens a separate Studio screen that downloads Steam
games into `~/Downloads/steam/<app-id>`. It uses pure-Rust `steamroom` for PICS
metadata and CDN manifests, so no `steamcmd` or .NET runtime is needed and it
runs on arm64. The screen never plays a game; it fetches the depots a person
asks for.

**Compose** has a single field that takes a bare app ID (`480`) or a store link
(`https://store.steampowered.com/app/480/...`), a platform switch for **Linux**,
**Windows** or **macOS** (Tab / Shift+Tab), and the library of folders already
under `~/Downloads/steam`. Enter looks up the app on Steam; `Ctrl+R` rescans the
library; `Ctrl+O` opens the selected game folder in Files; `Ctrl+L` starts QR
sign-in; Esc clears the field, then closes the window. Up/Down moves through the
library list.

**Sign-in** is a Steam QR code (the preferred way): `Ctrl+L` fetches a challenge
link from Steam, draws it as a QR code for the Steam mobile app, and waits for
approval. `Ctrl+Y` copies the sign-in link to the clipboard if the phone camera
cannot reach the screen or `qrencode` is missing (the link is then shown as
text). Once approved, only the account name and the refresh token are saved,
atomically with mode `0600`, in `~/.local/state/hayato/steam.json`; the password
is never stored. Free apps work anonymously with no sign-in. If a saved token
stops working, the next lookup reports the failure and points at `Ctrl+L`
instead of silently falling back to anonymous access.

**Confirm** lists the depots selected for the chosen platform: real depots of
the app with a public manifest, matching `oslist` (or empty, meaning all
platforms) and English (or no language). Shared depots (`sharedinstall` /
`depotfromapp`) and other languages are skipped. Enter starts the download;
Tab changes the platform and looks the app up again; Esc goes back.

**Downloading** shows the byte progress bar, depot and file counters, the
current file and the destination. Files are written into
`~/Downloads/steam/<app-id>` with verification enabled, so an interrupted
download resumes and skips files that already match the manifest. Esc (or
`Ctrl+N`) cancels and leaves a partial install; a `.hayato-steam.json` marker in
the folder records the app name, platform, status (`downloading`, `partial`,
`complete`) and depot manifests, which is what the library pane reads to label
entries **ready**, **partial** or **files on disk**.

## Options

**`Ctrl+O`** (`F21` on pad) opens four settings and one action — the rest are keys, not
preferences:

| Row | Values | Does |
|---|---|---|
| **Sort** | Title, Recent, Platform | the order of the shelf |
| **Layout** | Shelf, List | rich cards, or the dense one-line list |
| **Covers** | On, Off | the cartridge and the hero's monogram |
| **Hide missing cores** | Off, On | hide a game whose core is not installed |
| **Controller** | Enter | the pad's buttons, in their own window |

↑/↓ pick a row, ←/→ (or Enter/Space) change a value, **Esc** goes back. Every
value is saved in `~/.local/state/hayato/games/state.json` with the favourites
and the position, so the library opens the way you left it, and the window
resizes when you switch between Shelf and List. **Controller** is the one row
that opens a screen instead of changing a value: it is the same
`Settings → Input → Controller` screen, which remaps the pad and explains the
DS4/DS3 pairing.

## The manual, inside the library

**`Ctrl+M`** (`F22` on pad) opens a manual over the library: where a ROM goes, the platform table
with its extensions and core, the firmware files, the steps to play, the keys,
the save locations and the fixes for the common failures. ↑/↓ scroll a line,
**PgUp/PgDn** a page, **Home/End** the ends, and **Esc** (or `Ctrl+M`) goes back to
the list. It is the same information as this page, short enough to read without
leaving the window.

The manual is **markdown rendered by glow** — the same renderer and the same
`dark` style the Learn pages use — so the platform and key tables are real
tables with borders and aligned columns, and inline code is styled. The page
re-renders at the window width, so fullscreen re-flows it.

The table is not a copy: it is built from `platform::PLATFORMS`, the table the
scan itself uses, and each row asks the library whether that core is installed
— so a row that says **core missing** here is the same answer Enter gives.
Adding a platform to that table adds it to the manual, the scan and the launch
path at once.

## Retro games

Put a ROM in a platform folder, then press **s** (or reopen the library):

```
~/Games/snes/Super Mario World.sfc
~/Games/nes/Metroid.nes
~/Games/gb/Tetris.gb
~/Games/psx/Final Fantasy VII (Disc 1).cue
```

The folder name does not matter for a ROM; the extension selects the platform.
A file is ignored when it is smaller than the smallest real ROM for that
platform, which is what keeps a `README.md` out of the Genesis shelf (`.md` is
also a Mega Drive extension). A `.zip` is the one exception, because its
extension names no platform: it belongs to the folder it sits in.

**The folders are already there.** The image build creates one folder per
platform and `bios/`, plus `~/Games/HAYATO-GAMES.txt` with the same table as
below, so all you have to do is drop files in. Opening the library runs the
same function, so a home that lost the folders gets them back. A `.zip` in a
console platform's folder is one of its games:

```
~/Games/nes/Mega Man 2 (USA).zip
```

RetroArch opens the archive itself and plays the first ROM inside it, so keep
**one game per zip** — a zip holding a whole set becomes one row that plays
whichever file is first. PlayStation is the exception: a `.cue` inside an
archive cannot find the `.bin` files beside it, so disc games stay loose or as
`.chd`. Arcade romsets keep their own rule: they stay zipped, and the **folder**
names the board (`neogeo/`, `cps1/`, `cps2/`, `cps3/`, `pgm/`, `arcade/`); a
`.zip` outside a platform folder is not a game.

| Platform | Extensions | Core | Firmware |
|---|---|---|---|
| NES / Famicom | `nes`, `fds` | nestopia | `disksys.rom` for FDS |
| Super Nintendo | `sfc`, `smc`, `swc`, `fig` | snes9x | — |
| Game Boy / Color | `gb`, `gbc` | gambatte | — |
| Game Boy Advance | `gba` | mgba | optional `gba_bios.bin` |
| Genesis / Mega Drive | `md`, `gen`, `smd`, `32x` | genesis_plus_gx | — |
| Master System / Game Gear | `sms`, `gg` | genesis_plus_gx | — |
| PlayStation | `cue`, `chd`, `pbp`, `m3u`, `toc`, `ccd` | mednafen_psx | `scph5501.bin` (US), `scph5502.bin` (EU), `scph5500.bin` (JP) |
| PC Engine / TurboGrafx-16 | `pce`, `sgx` | mednafen_pce_fast | `syscard3.pce` for CD |
| Virtual Boy | `vb` | mednafen_vb | — |
| WonderSwan | `ws`, `wsc` | mednafen_wswan | — |
| Nintendo 64 | `n64`, `z64`, `v64` | mupen64plus_next | — |
| Neo Geo | `zip` in `neogeo/`, `mvs/`, `aes/` | fbneo | `neogeo.zip` (MVS BIOS) |
| Capcom CPS1 | `zip` in `cps1/` | fbneo | — |
| Capcom CPS2 | `zip` in `cps2/` | fbneo | `qsound.zip` |
| Capcom CPS3 | `zip` in `cps3/` | fbneo | `cps3.zip` |
| IGS PGM | `zip` in `pgm/` | fbneo | `pgm.zip` |
| Arcade (everything else) | `zip` in `arcade/`, `mame/`, `fbneo/` | fbneo | some boards |

Firmware goes in `~/Games/bios/`. It is not shipped: a BIOS is copyrighted, and
a PS1 game without one simply does not start. Firmware is never zipped: the
library skips `bios/` when it scans, and a core looks for the BIOS by name. A
zipped ROM is not unpacked by the library either — RetroArch reads the archive
and plays the first ROM inside, which is why one game per zip is the rule.

**Nintendo 64 is experimental.** Debian has no N64 core, so the image builds
Mupen64Plus-Next with the AArch64 dynarec and GLideN64 on GLES3 for the
Mali-G57. Many games run at 640×480; some do not reach full speed. The library
marks an N64 row whose core is missing instead of pretending it can start.

**Arcade is its own kind of game.** Debian has no arcade core either, so the
image builds **FBNeo** (`tools/fbneo/`), one core for every board it knows. A
game is the usual MAME/FBNeo romset — `mslug.zip`, `sf2.zip`, `kof98.zip`,
`dino.zip` — and the library lists the set's own short name as the title:

```
~/Games/neogeo/mslug.zip          # Neo Geo MVS
~/Games/cps1/dino.zip             # Capcom CPS1
~/Games/cps2/sf2.zip              # Capcom CPS2
~/Games/bios/neogeo.zip           # the MVS BIOS set, not the game
```

The folder names the board, so a set dropped in the wrong folder is listed under
the wrong platform (and the core will still refuse it). The BIOS zip must come
from the same MAME set and live in `~/Games/bios/`: `neogeo.zip` for MVS/AES,
`qsound.zip` for CPS2, `cps3.zip` for CPS3, `pgm.zip` for PGM. The romset must
match the core's driver names — a set renamed to `Metal Slug.zip` is not found —
so keep the short name. Saves are the core's NVRAM and states, in the same two
folders as every other platform.

RetroArch is the **slim** build in `tools/retroarch/`: Wayland, GLES, no Qt, no
assets, no FFmpeg, no Vulkan, no online updater. The host passes
`/etc/hayato/retroarch.cfg` with `--appendconfig`, so your own
`~/.config/retroarch/retroarch.cfg` is still read first and the menu still saves
there. **F1** opens the in-game menu (RGUI in Tokyo Night Dark); **Escape** leaves
the game and the TUI library reopens in a new window.

Saves are the emulator's: battery-backed RAM in
`~/.local/share/hayato/games/saves`, save states in
`~/.local/state/hayato/games/states`. Auto-load and auto-save are on, so a game
continues where you left it. A row with a save shows **save** in its detail.

## Hayato games

A Hayato game is a directory with a `game.toml` and an `index.html`. Put yours in
`~/.local/share/hayato/games/web/<name>/` (user) or, for something that ships
with the image, `/usr/share/hayato/games/web/<name>/`.

```toml
id = "snake"              # lower-case slug; it becomes the page's origin
title = "Snake"
entry = "index.html"      # relative, inside this directory
art = "art.svg"           # optional
author = "Hayato"         # optional
description = "..."       # optional
```

The page is served from `hayato-game://<id>/` by the GTK host, not `file://`.
That gives it a real origin, so `localStorage` and `IndexedDB` belong to that
game alone, and a `../` in a path is a 404. The host injects a small API at
document start:

```js
Hayato.quit()            // leave the game (the TUI library reopens)
Hayato.back()            // the same
Hayato.exitCombo = false // a game where Select+Start is a move
```

`Ctrl+Q` and **Select+Start** (held 600 ms) leave a game; **Escape** belongs to
the game here, unlike RetroArch. The library's detail card says which way out
the selected game takes before you press Enter, and the TUI library reopens
when the host exits. The window is fullscreen, so a game should use
`100vw`/`100vh`, `overscroll-behavior: none` and `touch-action: none`; any
folder under `/usr/share/hayato/games/web/` is a complete working reference
(Phaser 3, keyboard, gamepad, touch, theme tokens, and `localStorage`).

The game pages read the session palette from CSS variables in
`~/.config/hayato/games.css`, written by `hayato-theme` (surface `games`). A
theme switch repaints them on the next open. The TUI library uses the same
palette through the framework's design tokens.

Built-in Hayato Arcade games share an offline **Phaser 3.90** runtime, Cyberdeck
ASCII renderer, and WebGL/Canvas-safe visual FX layer (`HA.fx`: bloom, vignette,
selective focal glow/shine, additive sparks, shockwave rings, camera punch/flash,
and subtle scanlines) served from `hayato-game://<id>/_shared/`
(`/usr/share/hayato/games/shared/`: `phaser.min.js`, `hayato-arcade.css`,
`hayato-arcade.js`).

- **Breakout // ICE-Breach** (`web:breakout`): Cyberdeck Hacker ICE-Breach
  Breakout across 5 handcrafted mainframe nodes (DMZ Proxy, Hayato Wing, Twin
  Vaults, Kernel Lattice, Root Mainframe) with looping difficulty, multi-HP
  Armor/Reactor ICE, explosive 3×3 chain-detonating **Logic-Bombs** (`[!X!]`),
  **Encrypted Vaults** (`[#◆#]`), **6 Exploit Capsules** (`[FRK]` Multi-Ball
  Fork Bomb, `[EXP]` Buffer Expand, `[LSR]` Twin Lasers, `[PIN]` Magnet Catch,
  `[$SU]` Sudo Pierce, `[SLW]` Clock Throttle), Overclock Root Surge combos,
  live ICE Integrity & Breach Log telemetry, and **stage-checkpoint
  continuation** (continuing from the node you lost on or jumping straight to
  any unlocked node). Controls: **`←`/`→`** or **`A`/`D`** (or pointer drag /
  gamepad) to move, **`Space`/`Enter`** (or tap) to launch / release catch /
  fire lasers, **`P`** to pause, **`R`** to reset to Stage 01, **`M`** to mute
  synth SFX, and **`Esc`** to pause / return to the library.
- **Pong // Netcat Duel** (`web:pong`): Cyberdeck Hacker packet duel supporting
  **1P Daemon Gauntlet** (`cron` / `sshd` / `systemd` with beaten-tier
  persistence and instant **`N`** Next Tier progression) and **2P Local** modes,
  `MODS: HACK | PURE` toggle, configurable winning score (`5` / `7` / `11` /
  `15`), timed **`SYN-FLOOD` Smash** (`Space` for P1, `Right Shift` for P2),
  **4 mid-court Kernel Nodes** (`[MTU]` paddle expand, `[FW]` owner-only
  reflective center bumper, `[LAG]` opponent paddle throttle, `[SYN]` packet
  overclock), escalating Rally Heat, live `LINK:` & `> NET_LOG:` bezels, and
  port gutters (`:0022..:9000`). Controls: **`W`/`S`** for P1 (and **`↑`/`↓`**
  in 1P), **`↑`/`↓`** for P2 in 2P, **`Space`** / **`Right Shift`** to serve &
  `SYN-FLOOD` smash, **`P`** to pause, **`R`** to restart, **`T`** for setup,
  **`M`** to mute, and **`Esc`** to pause / return to the library.
- **Freeway // Kernel Bus** (`web:freeway`): 10-lane divided Kernel Bus runner
  with 4-way **lateral weave**, **`nice -20` Phase Dash** (`Space`, invulnerable
  burst with near-miss `-0.6s` cooldown refund), 4 Linux bus vehicle classes
  (`[DMA]`, `[SSH]`, `[TCP]`, `[ISO-BUS]`) with headlight beams and guaranteed
  passable gaps, bounded tactical pickups (**`[KEY]`** `×1..×4` score multiplier
  and **`[SLP]`** `SIGSTOP` `-32%` traffic throttle), live `> DMESG_LOG:` & hex
  bus gutters (`0x00..0x09`), and both **Timed** (`60s` / `90s` / `120s`) and
  **Sectors** campaign modes with **sector-checkpoint continuation**. Controls:
  **`WASD`** or **Arrow keys** (or gamepad/pointer) to weave, **`Space`** for
  Phase Dash, **`P`** to pause, **`R`** to restart, **`N`** for a new run on
  failure, **`T`** for setup, **`M`** to mute, and **`Esc`** to pause / return.
- **Asterix // Daemon Sweep** (`web:asterix`): 4-way Cyberdeck arena collector
  with **`kill -9` Phase Blink** (`Space`, invulnerable dash with ghost
  afterimages, `-0.5s` pickup refund, and `PHANTOM GRAZE +50`), tiered relics,
  Rootkey Artifacts, Aegis Shield Prisms, **3 bounded tactical exploit chips**
  (**`[EMP]`** radial daemon-to-shard purge, **`[MAG]`** `8s` Heap Vacuum,
  **`[FRZ]`** `6s` `SIGSTOP` 50% daemon throttle), `WORM` / `FORK` / `CRON`
  telegraphed daemons, live `> AUDIT_LOG:` & memory gutters (`0x10..0x90`), and
  **Tier Checkpoint Continuation** (resuming on the tier reached + Title
  `START TIER` picker). Controls: **`WASD`** or **Arrow keys** (or gamepad) to
  move, **`Space`** to Phase Blink, **`P`** to pause, **`R`** to restart,
  **`N`** for a new run on Game Over, **`T`** for setup, **`M`** to mute, and
  **`Esc`** to pause / return.
- **Seaquest // Deep Kernel** (`web:seaquest`): Theme-adaptive Deep Kernel
  Sub-Shell underwater rescue mission across 4 ring depth bands (`RING-0 -25M`
  to `RING-3 -100M`) with an upgraded 3-well console (`O2 BUFFER`, `PID BAY`,
  `SONAR + MODS`) and live `sub0@ring0` `> KERNEL_LOG:`. Battle sharks,
  torpedo-firing enemy subs, and surface firewall cutters; capture tactical
  drops from sunk subs (**`[TWIN]`** dual-core torpedoes, **`[O2+]`** `+30%`
  buffer flush, **`[SHD]`** 1-hit hull shield + radial shockwave); fire **Active
  Sonar** (`Shift` / `E` / Pad `X`) to halve enemy torpedo speed and lock active
  PID divers for `+50` bonus; rescue 6 PIDs and surface for a 2× full-haul bonus
  + wave advance with **Wave Checkpoint Continuation**. Controls: **`WASD`** or
  **Arrow keys** to pilot, **`Space`** to fire, **`Shift`** / **`E`** for Active
  Sonar, **`P`** to pause, **`R`** to restart, **`N`** for a new run on Game
  Over, **`T`** for setup, **`M`** to mute, and **`Esc`** to pause / return.
- **Pac-Man // Root Maze** (`web:pacman`): Cyberdeck ASCII maze runner across 4
  handcrafted symmetric circuit-trace nodes (**DMZ Ring**, **Kernel Lattice**,
  **Firewall Cross**, **Root Sanctum**) with buffered cornering, horizontal warp
  tunnels, 4 deterministic daemons (**`ROOT`**, **`FORK`**, **`PIPE`**,
  **`CRON`**) with authentic Scatter/Chase waves, Cruise Elroy acceleration, and
  shortest-path BFS returning eyes to `/var/run`. Grab corner **`[SU]`** Sudo
  Root Pellets for `200 → 400 → 800 → 1600` daemon chains; trigger **`[EMP]`**
  SIGTERM Pulse (`Space` in `HACK` mode) to reboot nearby daemons cleanly for a
  Clean Route Bonus; collect Bonus Exploit chips (**`[SSH]`**, **`[GPG]`**,
  **`[KEY]`**, **`[0DAY]`**) to score and restore EMP charges; choose `MODS:
  HACK | PURE`, `SPEED: CLASSIC | TURBO`, and any unlocked `START NODE` with
  **Stage Checkpoint Continuation**. Controls: **`WASD`** or **Arrow keys** (or
  gamepad) to navigate, **`Space`** for `[EMP]` SIGTERM Pulse, **`P`** to pause,
  **`R`** to restart, **`N`** for a new run on Game Over, **`T`** for setup,
  **`M`** to mute, and **`Esc`** to pause / return.
- **Frozen Bubble // Packet Purge** (`web:frozen-bubble`): Cyberdeck ASCII
  staggered-hex bubble shooter (`8/7` columns) across **8 handcrafted puzzle
  nodes** (`INIT HANDSHAKE`, `PORT TUNNEL`, `BRIDGE ARCH`, `HEX MATRIX`,
  `FIREWALL GATE`, `DAEMON SPINE`, `CRYPTO LATTICE`, `ROOT KERNEL`) plus
  **Endless Survival** with parity-safe top-row injection. Features 6
  color-blind-safe geometric+ASCII packet classes (`◆ SIG`, `▲ SYN`, `■ BLK`,
  `◉ NOD`, `× XOR`, `◇ HEX`), live extinct-color pruning, a marching bank-shot
  laser aiming guide (`AIM: BANK | SHORT`), movable hydraulic compressor ceiling
  (`PRESSURE: CLASSIC | HARD`), ceiling-BFS avalanche drop bonuses, and
  **Stage Checkpoint Continuation**. In `HACK` mode, swap loaded/next packets
  (**`Shift`** / **`E`** / Pad `X`) and charge bounded exploit payloads
  (**`[SU]`** multi-pair wildcard, **`[EMP]`** 1-ring radial purge, **`[FRZ]`**
  `+3` shots cryo-lock). Controls: **`←`/`→`** or **`A`/`D`** to aim (no mouse
  aiming), **`↓`** or **`S`** to center aim at `0°`, **`Space`/`↑`/`Enter`** to
  fire, **`Shift`/`E`** to swap, **`P`** to pause, **`R`** to restart, **`N`**
  for a new run on Game Over, **`T`** for setup, **`M`** to mute, and **`Esc`**
  to pause / return.
- **Snake // Root Worm** (`web:snake`): Cyberdeck ASCII Snake across **5
  handcrafted 4-way symmetric firewall sectors** (`OPEN SUBNET`, `GATEWAY
  PILLARS`, `FIREWALL RAILS`, `KERNEL CROSS`, `ROOT VAULT`) plus **Endless**
  mode on a `27×19` grid with smooth 60 FPS sub-cell interpolation, connected
  box-drawing circuit-bus body conduits (`═ ║ ╔ ╗ ╚ ╝`), digestion pulse waves,
  and a deterministic **2-deep anti-180° turn queue** (`BUF` indicator). Choose
  `WALLS: SOLID | WRAP`, `MODS: HACK | PURE`, and configurable speed cap (`CAP:
  NORMAL | FAST | TURBO`: `10.5 / 13.5 / 16.5` TPS). In `HACK` mode, hold
  **`Space`** (or Pad `A`) to engage **Overclock Boost** (`1.45×` speed, `2×`
  score, rechargeable capacitor), chain `×1..×5` **Flow**, hunt timed golden
  **`[0DAY]`** payloads, grab bounded exploit chips (**`[TRIM]`** tail GC,
  **`[SLW]`** `0.62×` throttle, **`[GHOST]`** self-body phase), and resume from
  **Sector Checkpoints**. Controls: **`WASD`** / **Arrow keys** (or gamepad /
  swipe) to steer, hold **`Space`** to Overclock, **`P`** to pause, **`R`** to
  restart, **`N`** for a new run on Game Over, **`T`** for setup, **`M`** to
  mute, and **`Esc`** to pause / return.
- **/dev/zero // 2038 Hypervisor Cell** (`web:dev-zero`): 3-Act simulated Linux
  hacking and Reverse-Turing social deduction raid (`Ring 3` DMZ → `Ring 0`
  Kernel Vaults → `Ring -1` ASCII/Hex Hypervisor code-rain) playable offline
  against heuristic crew and **`PID 0` Watchdog Mimic** bots (`0` sockets
  opened) or online/LAN across 2–10 handles. First launch opens a 4-beat
  **Cold-Open Story Transmission**, pre-raid **Role & Objective Briefing**
  cards, and an interactive **5-Step Guided Boot-Wizard** (`F5`/`Ctrl+H`
  auto-step assist). Features a dual-density 4-pane
  cyberdeck (**Topology Map**, **Visual Deck & Packet Waterfall**, **Tactile
  CLI** with `+20%` execution speed and `Tab` autocomplete, and **`ORACLE-CLI`
  AI Copilot + `#dev-zero` IRC**), three roles (**Operator**, **`PID 0`
  Watchdog**, and 8-handle **`Sleeper Fork`** `gdb --purge-fork` vs `exec pid0`
  fracture), adversarial **`[ORACLE_OVERRIDE]`** log-spoofing vs raw CLI
  verification (`packets --neg-rtt` catching `-0.04ms` air-gap hops,
  `logs --verify`, `autopsy`), 30-second dual-node grid crises, 60-second
  **`SIGSTOP` Tribunal** quarantine votes, Declassified Hypervisor Truth
  Replays, and custom `.json` Sector Mod loading. To host an on-demand
  multiplayer cell (zero idle daemon, constant-time bearer room token, browser
  join URL, and optional `--sector MOD.json` auto-sync), run
  `hayato-games --serve dev-zero [--bind ADDR:PORT] [--token HEX] [--sector MOD.json]`.
  Controls: **`T`** for the 5-Step Guided Boot-Wizard, **`I`** for Story Intro,
  **`F5`/`Ctrl+H`** to auto-run the active wizard step, **`Ctrl+1..4`** (or Pad
  **`L1`/`R1`**) to switch panes, **`Tab`** for CLI autocomplete,
  **`Ctrl+D`/`F3`** to toggle Deck/Waterfall, **`Ctrl+O`/`F4`** for `ORACLE`
  summary, **`Ctrl+Y`** (or Pad **Square**) to cite forensic clues,
  **`F2`/`Ctrl+E`** (or Pad **Triangle**) for `SIGSTOP` Audit, **`F1`/`?`** for
  keys, **`Ctrl+M`** to mute, **`Esc`** to unwind / pause, and **`Ctrl+Q`** to
  return to the library.

## How the pieces fit

| Piece | Where |
|---|---|
| library screen | `hayato menu games` (`hayato-cli/src/system/games.rs`) |
| scan, ids, launch rules | `hayato-games-core` |
| GTK + WebKit game host | `hayato-games` (`desktop/rust/crates/hayato-games/`) |
| sample game and theme fallback | `/usr/share/hayato/games/` |
| user web games and saves | `~/.local/share/hayato/games/` |
| library state (tab, position, favourites) | `~/.local/state/hayato/games/state.json` |
| RetroArch (slim) | `desktop/tools/retroarch/`, `/etc/hayato/retroarch.cfg` |
| N64 core | `desktop/tools/mupen64plus-next/` |
| other cores | `desktop/packages/games.list` (Debian packages) |
| controller | `hayato gamepad` (`hayato-cli/src/gamepad.rs`), `wtype` |

The library **exits before a game starts**: it starts `hayato-games --play
<id>` (or the host starts RetroArch) and closes. When the game ends, the host
opens `hayato menu games` in a new window with the saved tab and position. The
TUI and the game window are never alive together on a 4 GB machine.

## When something does not work

- **"Core not installed"** — the platform's libretro core is missing. The image
  installs them from `desktop/packages/games.list`; on a checkout run
  `sudo apt install libretro-snes9x` (or the core named in the row).
- **"RetroArch is not installed"** — the slim package is missing. Build and
  install it with `scripts/build-retroarch.sh` and
  `core/scripts/install-retroarch.sh`.
- **A PS1 game asks for a BIOS** — put `scph5501.bin` (US) in `~/Games/bios/`.
- **An N64 game is slow** — it is the experimental platform. Lower the core's
  resolution in the F1 menu; some games will not reach full speed.
- **The game window is blank or the GPU misbehaves** — start it with
  `HAYATO_GAMES_NO_ACCEL=1` to turn off WebKit's hardware acceleration. 2D
  canvas games still work; WebGL games may not.
- **No sound in a game** — RetroArch uses the ALSA default PCM, which is
  PipeWire through `pipewire-alsa`; check `pactl info` first.
- **A ROM does not appear** — check its extension, its size floor, and that it
  is under `~/Games` (or a root in `HAYATO_GAMES_ROM_DIRS`), then press **s**.
- **The controller does nothing** — see `06-troubleshooting.md`; the TUI uses
  `hayato gamepad`, the HTML game uses WebKit's Gamepad API, and RetroArch uses
  udev.
