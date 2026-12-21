# AGENTS.md — `hayato-desktop`

## Scope
Wayland desktop environment (`uis/sway/`), multi-call Rust UI/CLI suite (`rust/`), SwayFX/Workstyle
packaging (`compositors/`, `tools/`), brand artwork (`brand/`), CLI packages (`packages/tools.list`),
and session verification (`scripts/check-desktop.sh` + `scripts/checks/*.sh` -> `/usr/libexec/hayato/check/30-desktop.sh` + `desktop.d/`).

Hardware board definitions, kernels, keymaps, and ChromeOS quirks belong in `hayato-devices`.
Rootfs assembly, bootloaders, image creation, and eMMC installers belong in `hayato-core`.

## Rust Workspace & Performance Rules
- **Always pin builds/tests on 8-core ARM64 hosts (MT8192)**: use
  `taskset -c 4-7 cargo <build|clippy|test> --manifest-path rust/Cargo.toml -j 4` so efficiency cores
  0-3 stay responsive for Wayland. (Do **not** hardcode `taskset` in CI scripts running on 4 cores.)
- **Never drop a `Child` in a long-lived process** (Cassette, `hayato-notify`, Filer, the
  gamepad mapper): Rust does not reap it, so `let _ = cmd.spawn();` leaves a `<defunct>` entry
  per call. Use `hayato_ui::reap::spawn_reaped` (or `hayato_music_core::spawn_reaped` /
  `hayato-filer`'s `tools::spawn_reaped`, which do the same where `hayato-ui` is not a
  dependency); `hayato_ui::reap`'s unit test proves the child leaves `/proc`.
- **A Wayland client destroys what it creates** (`hayato-notify`): dropping a `wayland-client`
  proxy sends no request, so a `wl_shm_pool` or `wl_region` made per frame stays alive in sway
  (one `/tmp/#N (deleted)` fd and mapping each) until the client exits. Call `pool.destroy()`
  after `create_buffer` and `region.destroy()` after `set_input_region`; `check-desktop.sh` warns
  when sway holds 200 or more such fds.
- Workspace crates under `rust/crates/`:
  - `hayato-cli`: `hayato` multi-call binary (`argv[0]` symlink dispatch + subcommands), `hayato greeter`
    (pure-Rust `greetd` Unix socket client + Sway/inline fallback).
  - `hayato-ui`: Ratatui shell (`App` + `Screen` + `BodyCtx`), design tokens (`design.rs`), Nerd Font
    `Glyph` table (`glyphs/`), `ActionStrip` / `TaskView` / `ActionRunner`, `Card` notification &
    in-window panels, terminal raw-mode cleanup (`Drop` + panic hook + signal handlers).
  - `hayato-theme`: `theme.toml` palette compiler generating 15 surface configs idempotently (`SURFACES: [Surface; 15]`).
  - `hayato-mcp`: Read/propose-only MCP server (`never` add destructive apply tools).
  - `hayato-filer`: pure-Rust GTK4 dual-pane file manager (`hayato-filer`, `FilerWindow`) with archive, drag/drop, and undo stack.
  - `hayato-notify`: Layer-shell desktop notification card daemon (`hayato-notify`).
  - `hayato-games-core`: the game scan, ids and launch rules, with no UI toolkit; shared by the
    Ratatui library and the GTK host.
  - `hayato-games`: the GTK4 + WebKitGTK host that plays one HTML game fullscreen (`hayato-games`).
    `scheme.rs` maps `hayato-game://<id>/_shared/<file>` to `/usr/share/hayato/games/shared/` via
    `resolve_under` (strict path jail) so all built-in Phaser 3 ASCII arcade games share one offline
    `phaser.min.js` + `hayato-arcade.{css,js}` shell (17-theme WCAG contrast lift, DPR-aware
    cell-by-cell ASCII `CanvasTexture` baking, Web Audio synth, zero-`Alt` keyboard+gamepad input,
    canonical `Esc`/`P`/`R` lifecycle) and keep pure game rules in `logic.js` tested via `node --test`.
    `hayato-games --serve dev-zero` (`rust/crates/hayato-games/src/serve.rs`) provides an opt-in,
    zero-daemon HTTP/WebSocket multiplayer cell host for `/dev/zero` (`web:dev-zero`) enforcing
    `MAX_CONCURRENT_CONNS`, `HEADER_DEADLINE`, constant-time bearer room tokens, `resolve_under`
    asset sandboxing, anonymized `-0.04ms` hypervisor hop broadcasts, and clean `Drop` teardown.
  - `hayato-music-core`: pure-Rust audio engine (`symphonia` + `ffmpeg` Opus fallback + `cpal` ALSA/PipeWire),
    lock-free `rtrb` PCM tap + `realfft` 32-band spectrum & beat detector, `lofty` library scanner, `.lrc`
    lyrics, `zbus` MPRIS2 server (`org.mpris.MediaPlayer2.hayato_cassette`), and Spotify OAuth PKCE/Web API.
  - `hayato-cassette`: terminal-native Cyberdeck music player (`hayato-cassette`, symlink `hayato-music`,
    `Alt+M` Sway scratchpad toggle via direct `$SWAYSOCK` `i3-ipc`, Waybar `custom/cassette` pill, `SIGUSR1`
    live theme reload, `Design::ramp` zero-alloc beat-pulse/spectrum LUTs, and `hayato_ui::pictures` Sixel art).
    The embedded Spotify Connect receiver opens **no LAN listener** (Zeroconf mDNS + TCP) until the
    person picks This Device or librespot credentials already exist, and drops it on log out
    (`connect::discovery_after`, unit-tested). `Esc` hides to the scratchpad and the process lives
    until `q`, so the key bar, the in-window status line and the `custom/cassette` tooltip all say
    `q` quits. Setup is driven by the modular `hayato_music_core::setup::SetupBackend` trait
    (`builtin_backends()`, currently `Spotify` and `Local Music`) rendered generically inside
    `CassettePhase::SetupWizard` (`hayato-cassette/src/wizard.rs`, `--setup [service]`); canceling
    an in-flight browser OAuth wait flips a shared `AtomicBool` (`ProviderCmd::CancelAuth`) to
    release `127.0.0.1:8898` within `120 ms`. Played Spotify tracks cache locally under
    `~/.cache/hayato/cassette/librespot-audio` with a configurable LRU cap (`CassetteConfig.audio_cache_mb`,
    default `1024` MiB, cycled/cleared in Options) and playlist listings cache at `spotify-cache.json` (`0600`, 15 min TTL, bypassed on explicit refresh).
  - `spike-sixel`: Sixel image preview probe.

## Enforced Architecture & Design-System Invariants
Verified by workspace tests (`cargo test`) **and** `scripts/check-desktop.sh`:
0. **UI/UX Design Gate (Required Before Coding New Visual Features)**:
   Before implementing any new user-facing feature or redesign that adds or modifies a TUI screen,
   GTK4 surface, Waybar indicator, notification, greeter, or multi-step flow, first determine
   whether it needs a visual/interaction spec. If it does, delegate the design to a specialized
   **UI/UX Designer** subagent **before writing implementation code** and pass the full context
   bundle: this file (`desktop/AGENTS.md`), `hayato-ui` primitives (`widgets.rs`, `design.rs`,
   `glyphs.rs`), `hayato-theme` 17-theme dark/light contrast rules, the closest existing Hayato
   exemplars (e.g. `dns.rs`/`display.rs` studios, `vpn.rs`/`installer/ui.rs` multi-field forms,
   `hayato-filer` GTK4, `waybar/config.jsonc` indicators), and dual-grid/dual-density constraints
   (`80×24` & `152×45`, normal & tablet). The spec must explicitly evaluate the best UX paradigm
   (e.g. inline studio/form vs. linear wizard), provide compact & wide wireframes, specify the
   single `Phase` enum, non-`Alt` keybindings, pointer/touch hit targets, and ranked P0–P2 scope.
1. **`Color::Rgb` only in `design.rs`**: `hayato-ui/tests/colours.rs` fails on `Color::Rgb` or raw
   hex colors anywhere outside `hayato-ui/src/design.rs`. Widgets consume `ColorRole`.
2. **Shell owns `Frame`**: `hayato-cli` implements `Screen` rendering into `BodyCtx`. Mentioning
   `ratatui::Frame` or `&mut Frame` inside `hayato-cli/src/` fails `tests/frame.rs`.
3. **Zero allocations per steady-state frame**: `hayato-ui/tests/no_alloc.rs` asserts `0` frame
   allocations when redrawing cached rows. Pre-format widget state on events/state changes, not per tick.
4. **The resident set is this table, and nothing joins it without a row**: never add polling
   daemons or background units in `uis/sway/`. Tool discovery runs async in-window on open; progress
   lives in `TaskView` or in-window `ActionRunner` banners (`hayato-notify` is strictly for headless
   events). RSS is measured on google-asurada (audit 2026-11-28); the budget is the ceiling a
   change may not cross without updating the row. Started by the sway config (`exec`), so a reload
   does not duplicate them:

   | Process | RSS (budget) | Why it is resident |
   |---|---|---|
   | `sway` | 137-218 MB (250 MB) | the compositor; RssShmem is client buffers |
   | `waybar` | 104 MB (128 MB) | the statusline (invariant 21: signal-driven, no module under 5 s but busy) |
   | `hayato-notify` | 44 MB (64 MB) | the notification daemon (`org.freedesktop.Notifications`); idle in `poll(2)` |
   | `lxpolkit` | 34 MB (48 MB) | the polkit agent: an `pkexec`/udisks prompt needs a live agent |
   | `swaybg` | 17 MB (32 MB) | draws the wallpaper |
   | `hayato gamepad` | 6 MB (8 MB) | the one input helper (invariant 15): blocks in `poll(2)` + inotify, zero wakeups with no pad |
   | `workstyle` | 5 MB (8 MB) | workspace names from window icons |
   | `swayidle` | 3 MB (4 MB) | the idle/lock chain |
   | `wl-paste --watch cliphist store` | 1.5 MB (4 MB) | clipboard history, only while `clipboard.conf` enables it |
   | `wlsunset` | 2 MB (4 MB) | night light, only while a schedule is on |

   On demand, then idle out (systemd user units, allowlisted in `check-desktop.sh`): PipeWire,
   WirePlumber, the xdg portals, gvfs while Filer is open, dconf, gpg-agent/keyboxd, and
   `gnome-keyring-daemon.service` — **one** keyring: `/usr/local/share/dbus-1/services/
   org.freedesktop.secrets.service` routes Secret Service activation through that unit
   (`SystemdService=`), which `check-desktop.sh` asserts. A window that the person hides keeps its
   process: Cassette in the scratchpad lives until `q` and opens no LAN listener without the This
   Device opt-in. `hayato gamepad` reads `/dev/input` and injects arrows/Enter/Escape into the
   focused `hayato-*` window, because a USB or Bluetooth pad must navigate every framework menu,
   not only the Games library; its pid lock keeps it single.
5. **Dual density & dual-pane split contract**: `Screen::key` and `Screen::hit` receive
   `&Design` (`$XDG_RUNTIME_DIR/hayato-tablet`) rather than caching hit boxes across normal vs
   tablet row spacing. Dual-pane screens split horizontally at
   `system::DUAL_PANE_MIN_WIDTH` (`84` cols, shared via `system::split_panes` matching
   `files::PREVIEW_MIN_WIDTH`) so `900×600` (`hayato-pick`, ~94–98 cols opened via `Alt+Space`)
   shows side-by-side detail/preview panes while `80×24` stays single-pane; never hardcode
   `area.width >= 100` for dual-pane breakpoints.
6. **Generated glyph & icon tables**:
   - Glyph codepoints (`Symbols Nerd Font Mono` + `Font Awesome 6 Free Solid` + `Font Awesome 6 Brands Regular`, avoiding Codicons `ea60..ec1e` stripped in Debian `fonts-nerd-symbols 3.4.0+dfsg2-1`): edit `scripts/make-glyphs.sh`, never hand-edit `glyphs/table.rs`.
   - `hayato-notify` (`FontRenderer`) loads both `SymbolsNerdFontMono` and `Font Awesome 6` (`Solid`/`Brands`) and resolves UI glyph codepoints via `hayato_ui::Glyph`.
   - Greeter console power buttons (`^Z`/`^R`/`^P`) invoke `systemctl <verb> -i` with stdio redirected (never inheriting raw TTY over Ratatui), authorized for local active `_greetd` via `/etc/polkit-1/rules.d/49-hayato-greeter-power.rules`. `GreeterScreen` uses a minimalist layout: `Header::default()` (no top band/rule), themed pixel-hacker `Hayato _` wordmark (4-row half-block pixel art already formed on entry with a blinking pixel underscore cursor and subtle periodic randomized single-letter glitch pulse on `>= 44x26`, compact 1-line `Hayato _` on smaller grids, sharing the Plymouth boot splash bitmaps and honouring `reduced_motion`), a tight border-only login card with empty placeholders and no idle filler text, an optional centered icon-only action strip below the card (`^T`, `^Z`, `^R`, `^P`, no words, no `^G`, hidden as a unit when `show_power_actions = false`), an optional quiet bottom-right date & time (`show_clock`), centered power confirmation dialogs, and no bottom keybar in any mode. `hayato-greeter --session` uses a solid theme background (`solid_color`, opaque `foot` `alpha=1.0`, no per-boot PNG wallpaper generation) for faster startup and a flicker-free handoff. `GreeterSettingsScreen` places its action strip at the top and exposes only the five core options (`Follow user theme`, `Default theme`, `User pills`, `Date & time`, `Action buttons`). `Input::render_field` blinks the active cursor cleanly without an underline (`_`) fallback.
   - PNG app/notification icons: edit `scripts/make-icons.sh` tables and regenerate PNGs.
   - Brand SVGs -> PNGs: `scripts/make-brand.sh` (outputs `brand/apple-touch-icon.png`, wallpapers, wordmark).
   - Pixel-hacker Golden Eagle screensavers: `scripts/make-screensaver.py` generates three uniform-width half-block pixel artworks (`screensaver.txt` Heraldic Crest, `screensaver-dive.txt` Diving Raptor, `screensaver-head.txt` Cyber-Raptor Head) paired with the shared 5×8 pixel `Hayato _` wordmark; `hayato-screensaver` cycles through all three with pixel-hacker `tte` effects (`decrypt`, `beams`, `binarypath`, `rain`, `sweep`, `wipe`).
   - Plymouth boot splash: `scripts/make-plymouth.py` generates pure-Python pixel-art RGBA sprites (`letter-0.png`..`letter-5.png`, cyan decode `glitch-0.png`..`glitch-5.png`, and orange pixel underscore `cursor.png`) under `uis/sway/files/usr/share/plymouth/themes/hayato/` alongside `hayato.plymouth` and `hayato.script` (solid `#1a1b26` background for a flicker-free handoff into `hayato-greeter`); `build-hayato.sh` `postinst` and `core/scripts/rootfs-setup.sh` activate `plymouth-set-default-theme hayato`.
   - Theme templates: edit `rust/crates/hayato-theme/templates/` + `scripts/make-theme.sh` (Waybar outer end spacing lives in `.modules-left` / `.modules-right` to match `config.jsonc` `spacing: 4`, keeping edge pills inset cleanly even when terminal modules are hidden).
7. **Image codecs**: `image` crate features stay minimal (`png`, `jpeg`) to protect build time & binary size.
8. **Version invariant**: `VERSION` at the repo root is compiled into `hayato --version` via
   `include_str!`. Keep it valid semver `x.y.z` matching releases.
9. **Multi-input cursor & contrast contract**: Screens with multiple text inputs (`InstallerScreen`,
   `GreeterScreen`, `GreeterSettingsScreen`, `ExportSetupScreen`) must render via `Input::render_field(..., focused, blink_on, bg_role, ...)`
   so only the active input shows the accent bar and blinking 500 ms cursor (solid when
   `reduced_motion`), and inputs inside `ColorRole::Surface` cards use `ColorRole::Bg` to preserve
   palette contrast across themes where the two are close (they were identical in Solarized Dark,
   which is why the rule exists) and across light themes.
   Widgets never draw the raw `Dim` (`hayato-ui/tests/colours.rs` fails on `ColorRole::Dim`
   anywhere outside `design.rs`): `TextStyle::Dim` is `ColorRole::Muted` (4.5:1 on `Bg`), a
   card's border is `ColorRole::Border` (3:1), a selected row uses `SelectionText`/`SelectionDim`
   (4.5:1 on `Selection`), and the three status roles `Ok`/`Warn`/`Danger` are lifted to 4.5:1 on
   `Bg` because a status is text (“Done”, “Stopped”, an error summary); a tinted fill stays the
   palette's `danger_bg`, which is not derived.
   `Design` derives them once from the palette, never per frame, so a theme
   keeps writing `dim`/`selection` while the window draws what is readable on it;
   `every_builtin_theme_clears_the_derived_floors` fails a palette that cannot. The key bar draws a
   hint whole or not at all: it drops the middle to `…` and keeps the last hint (the way out) on
   the right.
10. **A recording is a file of the screen (`hayato-studio` & `hayato-capture`)**: `hayato menu studio`
    (`hayato-studio`, `Alt+Ctrl+R`, with `~/.config/bin/hayato-camera` wrapping `--mode photo`) unifies
    Screen Record (`wf-recorder`), Webcam Video (`ffmpeg`), and Photo Snap (`mpv.sock` zero-flicker
    viewfinder + `ffmpeg` fallback) using dynamic `/sys/class/video4linux` `uvcvideo` discovery (never
    hardcoding `/dev/video0`). Live PipeWire audio switching (`Off`/`Mic`/`System`/`Both`) uses an
    ephemeral `hayato_rec_mix` null-sink + dynamic `module-loopback` (never looping `hayato_rec_mix.monitor`
    back into itself). Waybar displays a minimal pulsing `custom/rec` icon next to `privacy` (0px when idle)
    whose left-click opens `LiveHudScreen` (`hayato menu studio --hud`) for hot audio switching and 60 FPS
    cubic-eased Sway IPC `hayato-webcam` PiP gliding (`sticky enable`, scratchpad Hide/Show, fullscreen warning).
    While `hayato_ui::recording::is_recording()` reports a live session (either `hayato-studio/session.json`
    or legacy `hayato-capture/recording.pid`), `hayato-notify` holds back non-critical cards so nothing
    contaminates the video, and the "saved" card fires only after the recorder exits.
10b. **System Share Sheet (`hayato share` / `hayato-share`)**: `system/share/` provides the OS-wide
    Share Sheet invoked from `hayato-files` (`Ctrl+S`), `file_actions`, `hayato-lens` (`s`), `hayato-clip`
    (`Ctrl+S`), `hayato-notes` (`Ctrl+S`), `hayato-capture` (`Ctrl+S`), `hayato-studio` (`Ctrl+S`), and CLI
    stdin/paths (`system/drop.rs` is a thin compatibility facade). Its ephemeral LAN HTTP server uses a
    128-bit `/dev/urandom` token, constant-time comparison, active-theme CSS injection, HTML escaping,
    Multi-file/folder ZIP streaming, two-way phone upload/clipboard push, and 5-min auto-expiry, alongside
    zero-daemon on-demand LocalSend v2 UDP multicast (`224.0.0.167:53317`) peer discovery.
    **LAN input bounds (shared with Connect)**: servers bind the detected LAN address (`bind_lan_listener`),
    cap live handlers (`ConnSlot`, `MAX_CONCURRENT_CONNS`), drop a request head slower than
    `HEADER_DEADLINE`, and admit uploads through `upload_admission` (per-file cap, per-session budget,
    `statvfs` free-space reserve). Received files are created `0600`. A URL payload from any source
    passes `is_safe_http_url` in `prepare_serve_kind` or is served as text, never as an href. ZIP
    bundles use `zip -r -y --`. Share stays plain HTTP by design (the bearer token is the boundary,
    5-min TTL); do not add a credential-bearing feature to it without TLS. LocalSend `https` pushes
    pin the peer's certificate to its announced fingerprint (`--pinnedpubkey`), and **no credential
    or session token is ever placed in a child process's argv** (`curl -K -` on stdin; same rule for
    `hayato-music-core` Spotify calls, whose token file is written 0600 + rename and whose OAuth
    callback ignores requests without the random `state`).
10c. **Hayato Connect (`hayato connect` / `hayato-connect`)**: `system/connect/` extends Hayato Share/Drop
    into an opt-in, zero-daemon encrypted (`openssl` ECDSA P-256 TLS 1.3 + `tungstenite` WSS, plus an
    optional pure-Rust KDE Connect v7/v8 UDP `1716` + TLS adapter in `kdeconnect.rs`) workspace that
    lives and dies with its TUI window (`AlertWatcher`, TLS/WSS + KDE loops, `CamSink` viewfinder/`v4l2`,
    and clipboard polling tear down on `Drop`). Web pairing is commit-then-reveal:
    `hello{pair_token, peer_commit}` -> `challenge{server_nonce}` -> `reveal{peer_nonce}`
    (`crypto::commit_matches`), then each side computes the 6-digit SAS itself (`crypto::derive_sas`
    over server fp, client fp, token and both nonces). **The SAS is computed only from material the
    page cannot choose** (the phone uses the QR `#fp=`, never the served `FP`) and the desktop never
    sends its code to the peer. A browser cannot read its TLS certificate, so the QR token stays the
    security boundary: it rotates after each pairing and every 10 min (`PAIR_TOKEN_TTL`), and prompts
    back off per address (`trust::PairThrottle`). KDE Connect pairs by RSA-2048 mutual cert pinning
    (verification key over both cert fps) via `AuthorizePeer`. **A self-asserted KDE `deviceId` is
    never authority**: `pair:false` unpairs only from the pinned cert (`peer_may_unpair`), and a
    session slot held by a trusted cert is not taken or removed by another connection
    (`may_take_session`, per-connection serial). Device tokens are `0600` (`trust.rs`); the device
    secret travels in headers only, and download links carry a one-time 60 s ticket
    (`POST /api/ticket`). Per-device `DeviceCapabilities` (`files`, `clipboard`, `links`, `media`, `camera`, `notifications`, `folder_sync`, `input`, `run_command`) are persisted in `devices.json` and enforced across every Web App HTTP/WS and KDE Connect handler (`403 Forbidden` / dropped on revoke, G-003). Built-in backup Web App mirrors Hayato landing page (`site/`)
    terminal-card aesthetic & multi-theme switcher while KDE Connect handles background notifications/battery/ring/Share Sheet.
    Clipboard sync hashes payloads (`last_clip_hash`) and skips `x-kde-passwordManagerHint`/binary MIME;
    `Remote` provides `playerctl`/`wpctl` MPRIS2 media control + phone `getUserMedia` camera & 24 kHz PCM mic (`hayato_phone_mic` PipeWire sink) streaming;
    `Alerts` relays session notifications via `system::say` (pausing during recording); `Transfer` validates on-demand
    folder sync paths strictly inside `sync_root` via `sync::safe_rel_path`, which refuses any
    symlink component, and **received files are committed by rename** (`sync::receive_into`: `O_EXCL`
    0600 temp beside the target, fsync, rename; a failure removes only the temp). Dropping the server
    removes `session.json` and its then-empty `$XDG_RUNTIME_DIR/hayato-connect`; probes read the pid
    in the marker, never the directory's existence. `org.hayato.connect.desktop` registers the launcher entry and Waybar `custom/connect` (`hayato connect --bar`) collapses cleanly when idle.
11. **A modal replaces the body; it never floats over a live list**: a `Confirm` or a
   `centered` card is drawn on its own screen (like the Ask strip and the kill screen), or the
   screen first clears the card area. At 80×24 a 56-wide card cuts list rows in half
   (`Hiber╭`, `Log o│t`); `tests/menu.rs` asserts the Power confirm contains no list text and
   the snapshots are regenerated at 80×24 and 152×45.
12. **One phase enum per surface**: a screen whose parts are mutually exclusive keeps one enum
   (`Mode` / `Stage` / `Phase`) that owns the data for that state. Do not encode "which mode" as a
   bool, a sentinel index, or a status string, and do not keep an `Option` beside a flag that says
   whether it is `Some`. Derived questions are methods (`is_recording`, `can_cancel`), transitions
   go through one `load` / `set_phase`, and IO stays at the edge. Current examples:
   `system/pick.rs` (`Current`), `menu/screen.rs` (`AnswerBody`), `system/pkg.rs`
   (`PkgStage::Installing(TaskView)`), `hayato-ui/src/recording.rs` (`Recorder`),
   `system/theme_picker.rs` (`PreviewPhase`), `system/dev.rs` (`ExportFocus`),
   `files/find.rs` (`Stage`), `hayato-ui/src/task.rs` (`StopPhase`),
   `system/media.rs` (`PlaybackState`), `hayato-ui/src/widgets.rs` (`RunnerState`),
   `system/dictate.rs` (`DictationPhase`), `installer/worker.rs` (`WorkerPhase`),
   `installer/ui.rs` (`LocFocus` / `UserFocus` / `DiskFocus`),
   `system/setup/mod.rs` (`SetupPhase`), `system/vpn.rs` (`VpnPhase`),
   `hayato-ui/src/privilege.rs` (`PrivPhase`), and
   `greeter/screen.rs` (`UserChoice` / `AuthPrompt`). Screens expose the phase
   through `Screen::phase()`; `HAYATO_DEBUG_STATE=1` appends transitions to
   `$XDG_STATE_HOME/hayato/state.log` (never stderr, which would paint over the
   frame).
12b. **Personal Setup Assistant (`hayato menu setup` / `hayato menu welcome`)**:
   `system/setup/` implements the 8-step optional, recoverable, resumable first-run wizard
   persisted atomically to `$XDG_STATE_HOME/hayato/setup.json` (keyed by `/etc/machine-id` and
   `/etc/hayato/installation` epoch). `SetupScreen` implements `needs_tick()` for background
   probing and async hardware/backup jobs, shares `compute_layout()` geometry between `draw()` and
   `hit()` (dual-pane `>= DUAL_PANE_MIN_WIDTH`, clickable single-pane compact step tabs below `84`
   cols), wraps step navigation across `Tab`/`BackTab`/`Left`/`Right`/`h`/`l`/`[`/`]`, omits `q`
   so `mpv` camera previews close cleanly, restores mouse capture around interactive child commands,
   and gates `Done` status on actual delegate exit codes (`Ok(0)`). Sub-screens run inline inside
   the same `foot` terminal via single-window delegation (`settings::run_key`, `net::menu`,
   `vpn::menu`, `theme_picker::menu`, etc.) with live `Design::for_session(None)` reload after theme
   switches; never duplicate Settings or picker UIs inside `setup/`. Every `Screen::key()` handler
   across TUI tools must pass `Ctrl+C` (`Outcome::Continue`) through modals and text inputs so
   `App::handle` can always unwind cleanly. `hayato-welcome` preserves `--print` and its RC=0/RC=1
   marker contract checked by `scripts/check-desktop.sh`.
12c. **Native VPN Client (`hayato menu vpn`) & Per-App Audio Mixer (`hayato menu audio`)**:
   `system/vpn.rs` manages WireGuard (`.conf`, native NetworkManager kernel backend) and OpenVPN
   (`.ovpn`, `network-manager-openvpn`) profiles via `nmcli` without spawning `nmtui`, reading
   live IPv4 and RX/TX counters from NetworkManager and `/sys/class/net/<dev>/statistics/` with
   zero resident daemons. `system/audio.rs` parses `pactl list sink-inputs` for inline per-app
   volume, mute, and sink routing without spawning `pavucontrol`.
12d. **APT Transaction Guard (`system/pkg_guard.rs`)**:
   Every UI `apt-get` install, removal, or `full-upgrade` (`software/`, `pkg.rs`,
   `setup/bundles.rs`, `vpn.rs`) must simulate first via `apt-get -s` (`pkg_guard::evaluate`)
   and always pass `--no-install-recommends`. Any plan that installs/upgrades
   `linux-image-*`/`linux-modules-*`/boot packages or removes core session packages (`hayato*`,
   `sway*`, `systemd`, etc.) is blocked in the UI; broad removals or large installs require
   a Cancel-first `Confirm` modal. Cleanup's two unnamed removals follow the same rule even though
   the person picked no package: `apt-get autoremove` is simulated with
   `pkg_guard::check_autoremove` and **skipped** when it would take a session package, and a
   residual (`rc`) purge is filtered through `pkg_guard::split_residual`, which keeps `hayato*` and
   `sway*`. `dpkg --purge` deletes conffiles, and `/etc/sway/config` — the file whose
   `include /etc/sway/config.d/*` starts the bar and binds every `$mod` key — used to belong to
   Debian's `sway`, so purging that residual deleted the whole desktop configuration. A skipped
   step keeps its own label and runs `/bin/true`, because `Task::spawn_steps` advances labels and
   commands by the same index.
12e. **Hayato Software Catalog (`hayato menu software`, `system/software/`)**:
   Intent-first Debian `forky` application discovery, updates, and cleanup. Curated intents and
   apps live in `packages/software/catalog.json` (embedded via `include_str!` and validated on
   load so missing packages, orphan intent refs, or kernel/protected packages fail unit tests;
   no `toml` crate needed). Never run background APT daemons or block `draw()` or `key()` on APT:
   load metadata, update/cleanup probes, Debian search, and `pkg_guard` simulations asynchronously
   via channel (`Phase::Simulating` in `software/mod.rs`, `PkgStage::Working` in `pkg.rs`) with
   live `BRAILLE_SPINNER` indicators (`80 ms` tick only while working, `0 Hz` idle), key disk
   cache (`$XDG_CACHE_HOME/hayato/software/meta/`) by `/var/lib/apt/lists` mtime, and route every
   APT install/update/remove/cleanup through `pkg_guard`. Catalog entries that are not packaged in
   Debian APT (33 user-local script tools spanning security scanners and awesome developer/Linux
   tooling across the 22 Discover intents: `nuclei`, `subfinder`, `feroxbuster`, `trivy`, `gitleaks`,
   `syft`, `bun`, `deno`, `biome`, `atac`, `bacon`, `cargo-binstall`, `cargo-nextest`, `watchexec`,
   `hyperfine`, `golangci-lint`, `air`, `goreleaser`, `task`, `zellij`, `helix`, `yazi`, `difftastic`,
   `k9s`, `helm`, `opentofu`, `lazydocker`, `dive`, `stern`, `sops`, `lazysql`, `grpcurl`, and
   `typst`) declare `install_script` + `installed_bin` pointing to zero-root user-local scripts under
   `/usr/share/hayato/software/installers/` that verify SHA-256 (when published upstream) and install
   into `~/.local/bin` via `Task::start_steps` (supporting `--remove`; `install-helix.sh` also syncs
   and removes `~/.config/helix/runtime`), validated by
   `catalog::tests::builtin_catalog_validates_cleanly`. Keep `bar-updates` and `hayato menu pkg`
   intact as the low-level package fallback. Every tabbed hub (`Software`, `Agents`, `Capture`,
   `Share`, `Help`, `Files`) wraps cleanly in both directions on `Ctrl+Tab`/`Ctrl+BackTab`
   (alongside `Ctrl+PageDown`/`Ctrl+PageUp` and `Ctrl+1..N`), and hubs whose tabs do not reserve
   plain `Tab` (`Software` including non-modal `Tab::Packages`, `Agents`) wrap across every tab on
   plain `Tab`/`BackTab`/`Shift+Tab`.
13. **A file card opens its folder**: a notification about a written file carries the
   `x-hayato-open-path` hint (`Card::open_path`, `hayato notify --open`, or `BUSY_OPEN` for a
   busy result). A left click on the card body runs `hayato-files <parent>`; grimshot predates the
   hint, so its absolute `app_icon` (the saved picture) is the fallback. The daemon never opens
   the file itself: Files is where the person decides what to do with it.
14. **The library is a TUI screen; GTK is only the game host**: the Games row runs
   `hayato menu games`, a Ratatui screen in `hayato-cli` (`system/games.rs`); the GTK + WebKit
   binary `hayato-games` plays one HTML game and has no library mode. The scan, ids and launch
   rules live in `hayato-games-core`, so neither UI owns them. The host gets a game id from the
   library's scan, never a path or a command; the library spawns it by name, so the first
   `hayato-games` in `PATH` is the one that runs — a stale copy in `/usr/local/bin` shadows
   `/usr/bin/hayato-games`, and `check-desktop.sh` fails when it does. The host's stderr goes to
   `~/.local/state/hayato/games/host.log` (overwritten per launch) because the library closes as
   soon as the host is spawned: without that file a host that dies says nothing at all.
   `hayato-game://` serves only inside that game's directory (canonicalise + prefix), and no ROM,
   BIOS or copyrighted art ships. The platform table is the only place a platform is declared:
   the scan (`platform::detect`), the manual's table and the launch core all read
   `platform::PLATFORMS`. A row with `folders` is claimed only
   inside those folder names — the six arcade boards are the case, because a `.zip` is a romset in
   `neogeo/`, `cps1/`, `cps2/`, `cps3/`, `pgm/` or `arcade/`. A row with `archive` is claimed by a
   `.zip` **only inside its own folder** (`nes/Mario.zip`): a zip's extension names no platform, so
   the folder schema is the whole rule, and RetroArch opens the archive and plays the first ROM
   inside it — hence one game per zip, said in the manual. A disc row is never claimed by a zip,
   because a `.cue` inside an archive cannot find the `.bin` files beside it. The first time the
   library opens it creates one folder per platform plus `bios/` and a generated
   `HAYATO-GAMES.txt`, so a new person only drops files in. The image build
   creates the shelf (`install-hayato.sh` runs `hayato-games --ensure-layout`,
   the same `library::ensure_layout` the library runs when it opens), so a fresh
   host has it before Games is ever opened. The library
   **exits before a game starts**; the host returns to a new `hayato menu games` window, so the
   TUI and the game window are never alive together on a 4 GB machine. Web games are trusted
   local data; the sandbox and per-origin storage are the boundary, not a second shell.
   **`m` opens the library's manual in the same screen** (`Mode::Manual`): where a ROM goes, the
   firmware names, the keys, the saves and the common failures, wrapped to the window and
   scrollable. Its platform table is generated from `platform::PLATFORMS` and asks
   `Library::core_present` per row, so the manual cannot drift from the scan or from Enter;
   never write a second copy of that table by hand. The prose is a short form of
   `08-games.md`, which stays the long reference.
   The shelf is a master-detail surface: the rail is the platform, the shelf (or the dense list)
   is the game, the hero is the selected one. `Ctrl+O` opens the four options — sort, layout, covers,
   hide missing cores — stored in `State::options` so they survive the next game; `Ctrl+G` opens the
   game's folder in Files, `Ctrl+B` toggles the favourite and `Ctrl+R` refreshes (rescans). The manual is markdown rendered by **glow** through the shared
   `system::manual` module (Learn uses the same renderer and ANSI parser), so its tables are real
   tables; it re-renders at the window width. The cartridge and the hero's monogram are generated
   from the title (`system/games/art.rs`), never an asset, so a library with no covers still looks
   like a shelf.
   Built-in Cyberdeck ASCII Phaser 3.90 games under `rust/crates/hayato-games/data/web/` share
   `_shared/hayato-arcade.js` (`HA.ascii.emitSparks` — never Phaser 3.90-unsafe `.ops.speed` — and
   `HA.fx` WebGL/Canvas-safe bloom, vignette, selective focal glow/shine `<= 5` sprites, additive
   sparks, shockwave rings, camera punch/flash, scanlines), derive 100% of colors from live theme
   tokens (zero raw hex in `game.js`), keep pure simulation in `logic.js` verified under
   `node --test rust/crates/hayato-games/tests/*.test.mjs`, and persist fair stage/sector/tier/wave
   checkpoints without `Alt` bindings. `/dev/zero` (`rust/crates/hayato-games/data/web/dev-zero/`,
   `rust/crates/hayato-games/tests/dev-zero.test.mjs`) pairs offline heuristic bot raids (`0` sockets)
   with on-demand `hayato-games --serve dev-zero` multiplayer cells, keeping a single `Phase` union,
   zero raw hex literals, zero kanji/kana (`RING_M1_GLYPHS` ASCII/Hex rain), and validated JSON sector mods.
15. **A controller is the session's input helper**: `hayato gamepad` reads `/dev/input` through
   evdev and injects arrows, Enter and Escape with `wtype` into the focused `hayato-*` window
   (the root menu, Settings, Files, the Games TUI). The library is one of those windows; its tabs
   are Left/Right and its list Up/Down. Its own surfaces get three buttons — X options (`Ctrl+O`),
   Y manual (`Ctrl+M`), L1 the folder in Files (`Ctrl+G`) — injected by `gamepad` as dedicated
   **F21 / F22 / F23** function keysyms via `crate::padmap::Action::pad_keysym()`, never bare letters
   (which type into filters) and never `Alt+<letter>` (since `Alt` is Sway's `$mod`).
   The table lives in `crate::padmap`, not in the mapper: the Controller screen (`menu controller`,
   Settings → Input, and `Ctrl+O` in Games) edits it and writes
   `~/.config/hayato/pad.json`, and the mapper reloads the file when its mtime changes, so a remap
   needs no restart and works with no pad connected. **Idle with no pad costs nothing**: the
   mapper blocks in `poll(2)` on the pad nodes plus one inotify fd (`/dev/input` for hotplug, the
   `pad.json` directory for remaps), sets a timer only for a held stick's auto-repeat, and asks
   sway for the focused window (`swaymsg -t get_tree`, cached 1 s) only when a pad event is about
   to send a key — never on a timer. `check-desktop.sh` fails when the idle mapper makes 25 or
   more voluntary context switches in 5 s with no joystick connected. The defaults are the console layout and cover
   a DualShock 4 (Cross confirm, Circle cancel), which pairs over Bluetooth (PS + Share) like any
   other pad (`bluetooth.rs` enables `pairable on` via an RAII guard, clears stale unbonded
   `Paired: yes`/`Trusted: yes` entries, and keeps `--agent NoInputNoOutput` active across
   `pair`/`connect` so BlueZ 5.8x writes a `[LinkKey]` without weakening `ClassicBondedOnly`); a
   DualShock 3 is the USB exception (BlueZ's sixaxis plugin writes the host address),
   never a scan. The mapper never touches RetroArch or the HTML host: they read the pad themselves
   (udev and the browser Gamepad API), so a press cannot move two things. RetroArch's own mapping
   ships as a udev autoconfig profile in the home tree
   (`~/.config/retroarch/autoconfig/udev/`), which is the directory `joypad_autoconfig_dir`
   already names; without it RetroArch logs `Autoconfig: … not configured` and falls back to the
   kernel's button order. The screen shows the charge `hid-playstation` publishes
   (`ps-controller-battery-<address>`) and says to charge a pad below 15 %, because a flat DualShock
   4 connects, lights up and hangs up within seconds and otherwise reads as a pairing failure. It is
   the one resident input helper; a pid lock keeps it single. The game stack itself is built, not
   installed from Debian: `tools/retroarch/` builds the slim emulator (no Qt, assets, FFmpeg, Vulkan or updater)
   and `tools/mupen64plus-next/` builds the N64 core Debian does not have; `tools/fbneo/`
   builds **FBNeo** (`REGEN_HEADERS=1`, the libretro fork) for every arcade board, because Debian
   has no arcade core either. The cores in `packages/games.list` Depends on
   `retroarch`, so `install-retroarch.sh` installs the Hayato package **first** and the cores
   after it; installing the session list first would pull Debian's retroarch, its 547 MB assets
   and Qt5.
16. **The game stack is built, not installed from Debian**: `tools/retroarch/` builds the slim
   emulator (no Qt, assets, FFmpeg, Vulkan or updater) and `tools/mupen64plus-next/` builds the
   N64 core Debian does not have. The cores in `packages/games.list` Depends on `retroarch`, so
   `install-retroarch.sh` installs the Hayato package **first** and the cores after it; installing
   the session list first would pull Debian's retroarch, its 547 MB assets and Qt5.
17. **Notes is a shelf beside a page, and the folder is still the state**: `system/notes.rs` reads
   the selected note once when the selection changes (`refresh_preview`) and caches the wrapped
   Markdown (`wrap`), so the draw loop copies strings and does no IO or allocation per frame. The
   page sits beside the shelf at 100 columns and wider and becomes a two-line strip on the 80×24
   window; the title prompt owns the shelf and swaps the key bar, so a key never means two things.
   Typing filters the list and the counter shows `visible / total`; Escape clears the filter before
   the shell sees it. Quick notes open in **editxr** (`tools/editxr/` pins the static aarch64
   release; core's rootfs setup installs it), with the notes folder as its vault; a search hit opens
   at the top because editxr has no line argument. `tests/notes.rs` snapshots both grids and is the
   layout's witness.

18. **One header grammar and no duplicate titles**: the header is `<product> · <surface>` on the
   left, the status on the right, and the card title is the context (the question, or what the
   card holds) - never the surface's own name. A picker whose question repeats its name draws no
   card title. The curated root menu stays **≤ 20 fixed rows** (including both `Files` and `Filer`
   plus `Reminders` in `Work`, `Games` and `Steam` in `Play`, `Dictation` in `AI`, with `All tools ›` as the 20th row; any other
   new tool goes to `All tools` / `PALETTE_EXTRA`, not `ROOT`). When the fixed rows and six group
   headings fit, the menu draws `Row::heading` lines and keeps them even if that means dropping
   the lowest-priority adaptive `Recent` rows; when even the headings cannot fit (80×24), group
   names move into a muted left gutter (`Row::gutter`) on each group's first row and the list
   scrolls by the three rows that grid cannot hold (20 rows need 27 lines with the header, filter
   and card borders). The root menu opens at Studio `1140×740` (125×36 cells, 29 row lines), which
   fits 20 fixed rows + 6 headings + Recent heading + 2 Recent rows with no blank line at the
   bottom, and adaptive `Recent`/tip slots use whatever lines remain (up to 5) beyond the fixed
   rows. A tool with a curated row carries its live state there -
   `Dictation` becomes `Stop dictation` while recording - instead of adding a second adaptive row.
   `ListState` skips headings and `Row::tip` lines on every move and click, `Recent` never
   duplicates a fixed root row, and `tests/menu.rs` snapshots the result at 80×24 and 152×45 and
   pins the 125×36 Studio grid (`studio_root_keeps_section_headings_and_fills_its_grid_with_three_recent`).

19. **A dead end offers the next step**: a finished task draws its outcome as a card in the
   outcome's colour (green Done, red Failed, amber Stopped), and a failure offers `c`/`Ctrl+Y` (copy
   the error, hinted `c/^Y`) beside `l` (focus the log). The log pane carries a scrollbar and `↑↓`/`End` in the key
   bar. A search whose tool is missing (`fd`, `ripgrep`) offers `Ctrl+I`, which opens
   `hayato menu pkg --search <package>` in a new window; the key bar drops the hints that cannot
   work (`open`, `copy path`) while the tool is missing. `tests/files.rs` proves the hand-off and
   the task snapshots prove the card.

20. **One legend per input device, and no state by colour alone**: an `ActionStrip` is the
   pointer/touch path and a key bar is the keyboard legend; a screen may carry both when each is a
   different path (About, Learn), but a screen with no pointer path draws no strip. Neither cuts a
   label — the strip drops a whole pill that does not fit, the key bar drops a whole hint. A state
   is always also a word (`Done`, `Failed`, `Stopped`, `connected`) or a number (`42%`); the
   selected row is an accent bar plus a bold label, never the fill alone. Motion that carries state
   (the progress spinner) is exempt from reduced motion because it is essential progress; the text
   cursor and every decorative animation honour it. The mechanical half of the rule is the derived
   floors: a status colour that cannot be read fails `cargo test`. A picker whose rows come from
   the machine builds them in a `questions(...)` function that takes that data as arguments
   (`places::questions(&places, note)`, `agents::questions(&installed, &accounts, default, note)`),
   so `tests/pickers.rs` draws the real screen at both grids without a mounted disk, a clipboard
   or an agent on `PATH`; `menu()` calls the same function and nothing else builds rows. A screen
   that writes to the terminal while being constructed gets a silent constructor for the net
   (`ThemePickerScreen::with_design_silent` skips the OSC preview), and one that reads the host
   takes its data as an argument (`InstallerScreen::from_preflight_isolated(preflight, true)`,
   `GreeterSetup` plus `set_clock_for_test`) instead of going untested. **Every screen is in
   `tests/screens.rs` or `tests/pickers.rs`; a new one lands with a render.**

21. **The bar is the session's statusline**: `~/.config/waybar/style.css` is generated from
   `templates/waybar-style.css.tpl`, and the shape is the contract. The bar floats 6px from
   the top and 12px from both sides (`config.jsonc` margins - the side inset matches a window's,
   gaps outer 4 + inner 8) with a 3px radius in `style.css` and a 1px border in the bar's own
   background colour, so the panel reads as one solid object with no edge drawn around it; the
   4px inset in `.modules-left` / `.modules-right` keeps the ends off the rounded corners. A
   module is a flat segment with no hover fill: pointing at an indicator must not light it up.
   Three things are filled and nothing else: the current workspace chip (solid `accent` fill,
   `background` label - the same readable pair as the busy chip), the work-in-progress chip
   (solid `warn_text` fill) and the mode chip. The brand at the left end is the wordmark's
   `H_` with no pill - `H` in `text`, the `_` cursor in `accent` (the same accent as the current
   chip), split across two modules only so the cursor can carry a colour - and both halves are
   the menu button. No indicator changes hue except the keep-awake cup: **a switch changes its
   glyph, not its colour** - the icon while
   the thing is on, the same icon with a slash through it while it is off, all three from the
   Material Design Icons font the image ships (`f00af`/`f00b2` Bluetooth, `f05a9`/`f05aa` wifi,
   `f057e`/`f0581` volume). Those glyphs live in plane 15, so `config.jsonc` writes them as a
   surrogate pair with the codepoint named in the comment; the Rust scripts write `\u{f00b2}`
   directly. The tooltip is the word. The cup is the one switch with a single glyph, so it
   states its two sides in colour instead - `dim` while the screen may sleep, `accent` while
   it is held awake - and its tooltip says the same in words. Every `custom/*`
   module is signalled by the window that changed it - `pkill -RTMIN+8 waybar`, the `signal: 8`
   in `config.jsonc` - so a toggle made in Hayato reaches the bar at once and the `interval` is
   only a safety net for a change made outside Hayato. **No module spawns a process more often
   than every 5 s unless it animates by re-running**: the state-file modules poll at 30 s
   (`custom/vnc`, `custom/vpn`, `custom/connect`, `custom/drives`, `custom/bluetooth`), the
   live ones at 5-10 s (`custom/rec`, whose pulse is CSS; `custom/cassette`, whose hairline moves
   in 5 % steps; `custom/sysmon`; `custom/keyboard-layout`), and `custom/busy` is the one 1 s
   exception because its braille spinner frame is the animation. The built-in `network` (3 s)
   and `backlight` (5 s) spawn nothing. Because one signal re-runs every signalled module,
   an expensive one caches: `bar-updates` counts with `apt list --upgradable` only when
   `/var/lib/apt/lists` or the dpkg status is newer than its cache, and the first count of a
   session is deferred off the login burst (`check-desktop.sh` proves the cached run spawns no
   apt). Offline,
   muted, a pending update and a served screen all stay in `text`; they say what they are with
   the glyph and the tooltip, never with a hue and never with a word - the right end is glyphs
   only, and the name lives in the tooltip. **The bar prints no number**: the battery's charge,
   wifi's signal, Bluetooth's state and the update count all live in the tooltip, so the line
   stays glyphs.
   The line is weight 500; emphasis is 700, and only on the current chip, the busy chip and the
   mode. An urgent tab that is not current takes `danger_text`; the current chip keeps its fill,
   because the fill is where you are. A status drawn as a word uses `ok_text`/`warn_text`/`danger_text` (the
   palette's colour lifted toward the theme's text until it clears 4.5:1 on the background,
   derived in `hayato-theme` and proven by `a_status_drawn_as_text_clears_the_body_text_floor`);
   the raw `ok`/`warn`/`danger` stay for icons, which only need 3:1. `text`, never `strong`, is
   the bar's reading colour: `strong` is the bright end of the palette, and on Catppuccin Latte
   it is the colour of the background. A new state is a word plus a colour, or a 2px bar - never
   a colour alone.

22. **The brand is one grid, and the mark does not follow the theme**: `brand/mark-48.txt` is the
   only source; `scripts/make-brand.py` samples it 1x1, 2x2 and 3x3 into the 48/24/16 px icons and
   into the fastfetch wordmark and the idle art, so no surface resamples another and the screensaver
   cannot drift from the launcher. `brand/hayato.svg`, `hayato-24.svg`, `hayato-16.svg`,
   `wallpaper.svg` and `social-preview.svg` are generated - edit the grid, never them. The mark is
   fixed to Tokyo Night (`#7dcfff` eagle on `#1a1b26`, `#ff9e64` cursor) because a logo does not
   change with the wallpaper; the wallpaper does follow the theme. No kanji or kana appear in the
   product: *hayato* is a word whose meaning is the philosophy, and the philosophy is stated in
   prose only. The serpent belongs to the idle screen and nowhere else. Every built-in theme cycles
   exactly three wallpapers, and `rust/crates/hayato-theme/tests/wallpapers.rs` fails a theme that
   declares another number, a file that is not in the tree, or a name carrying the old brand.

23. **The session PATH carries the sbin directories, and the agent config is V2**: greetd sources
    `/etc/profile`, whose non-root PATH omits `/usr/sbin` and `/sbin`, and every window inherits it.
    `uis/sway/files/etc/profile.d/90-cli-tools.sh` puts them back because `parted`, `mkfs.exfat`,
    `mkfs.ext2/4`, `mkswap`, `swapon`, `swapoff`, `blkid`, `blockdev`, `e2fsck`, `findfs` and
    `i2cset` live there; the disk menu, the installer pre-flight, the auto-mount helper and the
    Type-C mux resume hook call them by name, and without the block they answer "missing" while
    being installed. `~/.config/opencode/opencode.json` is OpenCode V2's shape -
    `mcp.servers.<name>`, with `disabled` rather than `enabled` - and the shipped file and
    `check-desktop.sh` move together. The release sanitizer strips `service.json` and `auth.json`
    from that directory, never the directory, so the registration reaches the image.
    The same file sets `NO_AT_BRIDGE=1` and `GTK_A11Y=none` **only while
    `/usr/libexec/at-spi-bus-launcher` is absent** (at-spi2-core is not shipped), and
    `config.d/49-no-a11y-bus.conf` imports the pair into the systemd user manager so the
    D-Bus-activated portals see it; installing at-spi2-core for a screen reader restores the
    bridge at the next login. `check-desktop.sh` asserts both sides.
 24. **The Files window is one surface with one state file per concern**: `hayato-filer` is the GTK4
    browser (`Alt+Shift+F`), the windowed companion of the `hayato menu files` TUI; the two
    share neither code nor state. Its UI choices (view mode, sort field and order, hidden files,
    compact sidebar, window size, and resizable list column widths `col_size_width`,
    `col_mtime_width`, `col_perms_width`, `col_owner_width`) persist in `~/.config/hayato/filer-state.json`
    (`prefs.rs`, read on launch, written on close) and pinned folders in
    `~/.config/hayato/filer-bookmarks.json`; a missing or corrupt file falls back to the
    defaults, never a second copy of the choice. In Quick Look (`quicklook.rs`),
    `Up`/`Down`/`PgUp`/`PgDn`/`Home`/`End` scroll text previews via `vadjustment` while
    `Left`/`Right` step folder items. The open
    folder is watched with `gio::FileMonitor` (inotify) and reloads itself, so **F5** is a fallback
    and not the mechanism. Undo is a session stack of `ops::UndoAction` (rename, move, trash, copy,
    new folder) applied by `ops::undo`; a permanent delete is deliberately not undoable. Archive work
    shells out to the system `tar`/`zip` (`fs/archive.rs`) and reuses the copy progress channel - it
    links nothing in. A drag that may navigate (spring-loaded tabs and folders) holds the source
    widget in `FilerWindow::drag_hold`, so a canvas rebuild cannot cancel the drag the person is
    still holding, and a spring-load timer clears its own stored `SourceId` when it fires, because
    removing an already-finished glib source panics and aborts the window. A drop moves when it
    carries its local `GdkDrag` (GDK reports every local drop as `COPY`, so the drag object, not
    `actions()`, is the signal) and copies when the source is another application or another
    filesystem; the shelf prunes a reference whose path is gone. Headerbar view controls include the
    synchronized eye toggle for hidden dotfiles (`Ctrl+H`, `hidden_btn`, `sort_btn` popover),
    List View columns (`NAME`, `SIZE`, `MODIFIED`, `PERMS`, `OWNER`) keep `hexpand(expand)` strictly
    on both header buttons and labels so `SizeGroup` aligns columns pixel-for-pixel with `.filer-list-header`
    padding (`4px 16px 4px 18px`), `PERMS` and `OWNER` left-align as distinct columns, and
    `format_mode_markup` renders permissions in theme-adaptive gray-scale Pango alpha levels, while
    common file operations surface transient feedback in the bottom status bar and reserve
    `notify-send` strictly for failures and drive-eject alerts. `hayato-filer --self-test` proves
    the CSS and the pure state/archive logic headlessly, and `check-desktop.sh` runs it.
 25. **Smart File Intent Router & Plug-and-Play Seams**:
    - `files::open::resolve()` keeps zero-latency direct `exec()` for ready local viewers, while
      routing `.deb` packages, archives, disk images (`.iso`/`.img`), missing-app files (matched to
      `software::catalog::Catalog`), foreign installers (`.exe`/`.dmg`/`.apk`), and unknown
      binaries to `FileOpenScreen` (`hayato menu open`, single `FileOpenPhase` enum) guarded by
      `pkg_guard`. `mimeapps.list` maps `.deb`/archives/`.iso`/Office MIME types to `org.hayato.view.desktop`.
    - `hayato-automount` sends click-to-open `--open "$MP"` notifications; `91-hayato-display-hotplug.rules`
      fires the one-shot `/usr/local/sbin/hayato-display-hotplug` (`hayato menu display --hotplug-check`),
      ignoring S3 wake via `$XDG_RUNTIME_DIR/hayato/dp-resume.stamp` (written in `23-hayato-screensaver.conf`)
      and remembering monitors in `$XDG_STATE_HOME/hayato/known-monitors.json`.

26. **Every persisted store uses temp + fsync + rename and `#[serde(default)]`**:
    user state and config go through `hayato_theme::store::write_atomic` (sibling
    `<name>.new`, `sync_all`, rename, directory sync); the two crates without that
    dependency (`hayato-music-core`, `hayato-games-core`) carry the same three steps
    inline. A struct read from disk is `#[serde(default)]` (an enum field that may
    gain variants deserializes leniently, `pad.json` is read entry by entry), and a
    file that does not parse is moved to `<name>.bad` (`store::keep_unparseable`, or
    `store::may_overwrite` before a write) - parse failure never leads to an
    overwrite. A writer that owns only some keys of a shared file
    (`night-light.conf`: `mode`/`warmth`; `lat=`/`lon=` are the helper's) is a
    read-modify-write that keeps every other line.
27. **Runtime state never falls back to `/tmp`**: `hayato_ui::runtime::runtime_dir()`
    treats an empty `XDG_RUNTIME_DIR` as unset and falls back to `/run/user/<uid>`
    or `~/.cache/hayato/run` (0700). The greeter's runtime dir is created 0700 and
    refused when it is a symlink or someone else's (`greeter::ensure_private_dir`).
28. **MCP tiers are UX gates, not a sandbox**: the agent's own shell runs as the
    user, so `hayato-mcp` read/act/propose limits what *the desktop's* tools do, not
    what the agent can do. Text that comes from outside the conversation (clipboard,
    window titles, task results) answers through `Reply::untrusted` (an
    `[untrusted content ...]` first line plus `"provenance": "untrusted"`);
    `view_open` refuses credential paths (`is_secret_path`: keys, the agent's auth,
    Connect identity/devices, browser profiles) and `desktop_screenshot` refuses
    while the focused title names one. Widen the lists, never narrow them.
    The shipped `opencode.json` carries OpenCode V2's `permissions` ruleset
    (`action`/`resource`/`effect`, effect `allow|deny|ask`, schema at
    `opencode.ai/config.json`): `external_directory` and `shell` `sudo *` are `ask`, so
    leaving the workspace or asking for root needs the person's yes. The two rules never
    overlap, so their order does not matter; keep it that way when adding one.
29. **A check probes the installed product, not the repo checkout or an old menu
    layout**: `check-desktop.sh` reads `/etc`, `/usr/local/sbin` and `/usr/lib*`
    first and the checkout only as a fallback; menu probes read the root menu
    *and* `hayato menu --rows --all` (`menu_runs`/`menu_label` over
    `ALL_MENU_ROWS`, with `menu all` / `menu palette` compatibility), and
    `tests/menu.rs`
    (`every_row_check_desktop_greps_is_in_the_root_menu_or_the_palette`) pins the
    keys the script greps. Every probe's `mktemp -d` lands under one trap-removed
    parent (`_HC_TMP`); never add a bare `/tmp/...` path. Package postinst steps that
    run per user log failures to `/var/log/hayato/postinst.log` instead of `|| true`
    alone.
30. **Root oneshots started by udev are sandboxed and return at once**:
    `hayato-automount@.service` and `hayato-display-hotplug.service` carry
    `NoNewPrivileges`, `PrivateNetwork`, `ProtectSystem=full` and the kernel/cgroup
    protections (`check-desktop.sh` probes three of them). Anything that waits for
    the person (the first-monitor card) runs in the session through
    `swaymsg exec`, with its text passed in a runtime file, never through `sh -c`.
    Automount skips a stick while logind's `LockedHint` is set and sanitizes the
    label before a card.
31. **Root goes through one gate.** Installed systems need a password for sudo; the live image
    does not. Suspend, hibernate, reboot and poweroff use logind (`systemctl`/`loginctl`), never
    sudo. Every other root action calls `system::privileged`: `probe()` (`sudo -n true`, never
    prompts), then the shared `PrivGate` card (`hayato-ui/src/privilege.rs`, one `PrivPhase`)
    that replaces the body, which primes sudo's timestamp with `sudo -S -p '' -v`. The command
    itself then runs unchanged as `sudo -n` (`run_cached`, `gated`, or a Task from
    `start_task`). Call `ensure` on the UI thread before the action, never inside an
    `ActionRunner` closure; the card runs its own `App` on the same tty and the host repaints
    (`request_full_redraw`). The password lives in a zeroed `Secret`, travels only over that one
    stdin pipe (`env_clear` + `PATH` + `LC_ALL=C`), and is never in argv, env, logs,
    `state.log` or frecency; a masked `Input` prints `Input(***)`. Probes and background polls
    never prompt; they show `needs admin`. Headless runs let the terminal's own `sudo` ask, or
    refuse with the `hayato: … needs administrator rights` sentence. `tests/privileged.rs`
    (fake `sudo` records argv/env/stdin; every `"sudo"` argv word is followed by `"-n"`) and
    `check-desktop.sh` § Admin rights enforce this.
32. **A picker that needs the network refreshes when it opens and says why it is
    empty**: Cassette's Audio Output picker (`hayato-cassette`, `d`) sends
    `ProviderCmd::RefreshDevices` on open, so a list cached before the receiver
    registered or before the network came up repairs itself. The device this
    machine owns (`This Device`, `Hayato Cassette`) is a row from
    `local_connect_ready` + `local_device_id` even before `GET /me/player/devices`
    lists it, so an offline start still leaves something to play on. A
    body-replacing modal hides the header where notices live, so the card draws
    its own notice: the refresh in flight, and the provider's error when the
    request fails, never a silent empty list. The key the keybar names is the key
    the handler accepts (`r`/`R`/`F5`, not `R` alone), and
    `screen::tests::the_device_picker_*` pin the row and the key.
33. **Every tool is reachable from `Alt+Space` by typing; nothing is palette-only**:
    `hayato-cli/src/tools.rs` holds the canonical alias table (`studio` →
    `capture:record`, `lens` → `capture:scan`, `pkg` → `software:packages`, …),
    extra catalog entries, and hub tab deep links. Typing on `Surface::Root`
    (`Alt+Space`) filters across 5 tiers — Tools, Deep links (hub tabs + all 54
    `Settings` rows via `hayato menu settings --row <key>`), `.desktop`
    Applications (scanned asynchronously on open), built-in Themes, and the 3+
    character `Ask` fallback — showing each hit's home in the detail column.
    `hayato menu all` replaces `menu palette` (alias kept), `hayato menu --rows`
    still prints Root, `hayato menu --rows --all` prints every static indexed
    row, and `Frecency::load` migrates legacy keys through `tools::canonical_key`
    without bumping `VERSION`.
34. **One name per tool, from `tools.rs`**: every non-hub tool's plain canonical
    name lives once in `hayato-cli/src/tools.rs` (`ToolId` + `tools::name`).
    Menu rows (`menu/table.rs`), screen `Header` subtitles, `.desktop` `Name=`
    entries, and the manual (`06-troubleshooting.md` old→new table) all use that
    exact string; brand names (`Cassette`, `Studio`, `Lens`, `Connect`) and old
    titles stay as search keywords and CLI aliases only. `tests/names.rs`
    enforces menu-label, header-subtitle, and `.desktop` equality in CI.
35. **`?` with an empty filter opens the screen's keys; Help owns Manual/Keys/Tour/About**:
    `hayato_ui::App` draws a body-replacing `?` key-help overlay (inv. 11) built
    solely from the active screen's `keybar()` (including hints dropped with `…`),
    the fixed in-window verb contract, and `Screen::help_session_keys()` — never a
    hand-written duplicate list (`tests/help.rs`). Screens with text/filter inputs
    override `Screen::allows_help_key()` to return `false` while typing. `HelpScreen`
    (`hayato menu help [--tab manual|keys|tour|about]`, aliases `menu learn`/`keys`/
    `about`/`welcome --briefing`) unifies Manual, Keys, Tour, and About behind one
    `HelpTab` enum with `Ctrl+1..4`, `Ctrl+PgDn/PgUp`, `F23`, and clickable pills.
36. **Capture hub owns Shot, Record, Camera, Scan, and Colour**: `CaptureHubScreen`
    (`hayato capture [--tab shot|record|camera|scan|colour]`, alias `hayato menu capture`)
    unifies screenshot (`CaptureScreen`), screen recording (`StudioScreen::Screen`),
    camera (`StudioScreen::Photo`), OCR/QR scanning (`ScanTabScreen`, delegating to
    `lens` subcommands), and colour picker (`ColourScreen`) behind one `CaptureTab`
    enum with `Ctrl+1..5`, `Ctrl+PgDn/PgUp`, `F23`, and clickable tab pills.
    Standalone aliases (`hayato menu record|camera|lens|colour`) remain valid;
    `CaptureScreen` keeps only Snapshot + Library (+ active recording stop) so OCR/QR
    and Record are never duplicated (`tests/capture.rs`, `11-capture.md`).
37. **Share hub owns Send, Receive, Phone, and QR with zero-daemon teardown**:
    `ShareHubScreen` (`hayato share [--tab send|receive|phone|qr]`) unifies
    `ShareScreen` (`Send`, `Receive`), `ConnectScreen` (`Phone`), and `QrScreen`
    (`QR`) behind one `ShareTab` enum (`Ctrl+1..4`, `Ctrl+PgDn/PgUp`, `F23`,
    clickable pills). Listeners (`ShareServer`, `PeerScanner`, `ConnectServer`)
    are created lazily only for the active tab and dropped immediately when
    leaving `Send`, `Receive`, or an idle `Phone` tab (`ConnectScreen::is_session_live`
    keeps an active transfer/pairing alive until completion or close;
    `tests/share_hub.rs`, `12-share.md`).
38. **Files hub owns Browse, Find, Contents, and Places**: `FilesHubScreen`
    (`hayato menu files [--tab browse|find|contents|places]`) unifies
    `FilesScreen` (`Browse`), `FindScreen` (`Find`), `GrepScreen` (`Contents`),
    and `PlacesScreen` (`Places`, including Eject/Swap/Format actions and
    opening a mounted drive directly in `Browse`) behind one `FilesTab` enum
    (`Ctrl+1..4`, `Ctrl+PgDn/PgUp`, `F23`, clickable pills). Leaving `Find` or
    `Contents` drops its background `fd`/`rg` walker cleanly. Standalone
    aliases (`menu find`, `menu grep`, `menu places`) remain valid; `Filer`
    (`hayato-filer`) remains the GTK4 companion (`tests/files_hub.rs`, `10-files.md`).
39. **Global key cleanup and zero-collision contract**: nine legacy bindings
    (`$mod+Ctrl+m`, `$mod+Ctrl+d`, `$mod+Shift+p`, `$mod+Ctrl+s`,
    `$mod+Ctrl+Shift+s`, `$mod+Ctrl+Escape`, `F20`, `Super_L+Mod1`,
    `Super_L+Shift`) stay unbound for one release. `Super_L` tap opens Menu
    (`bar-menu`, hardware alias of `Alt+Space`), while `Alt+Ctrl+G` opens
    `Files · Find`, `Alt+I` opens `Capture · Scan`, and `Alt+Ctrl+R` opens
    `Capture · Record`. `tests/keys_contract.rs` parses every Sway config file
    to enforce zero freed-key regressions and zero duplicate top-level bindings.
40. **Waybar click contract (left opens tool/tab, right does quick action)**:
    every Waybar module in `home/.config/waybar/config.jsonc` maps `on-click`
    to its tool or hub tab (`brand` → Menu, `drives` → `Files · Places`,
    `connect` → `Share · Phone`, `cassette` → Music, `updates` → `Software · Updates`,
    `battery` → Power, `backlight` → Displays) and `on-click-right` to the one
    quick action named in its tooltip (`brand` → All tools, `network`/`bluetooth`
    → toggle radio, `cassette` → play/pause, `updates` → refresh count,
    `drives` → eject, `backlight` → toggle night light, `battery` →
    `Settings › Power & Idle`). `tests/keys_contract.rs` enforces the contract
    on `config.jsonc`.
41. **Agents hub owns Agents, Console, and Local model**: `AgentsHubScreen`
    (`hayato menu agents [--tab agents|console|local]`) unifies `AgentsScreen`
    (`Agents`), the drop-down `hayato-quake` console (`Console`), and the
    offline Qwen3.5-0.8B model (`Local model`) behind one `AgentsTab` enum
    (`Ctrl+1..3`, `Ctrl+PgDn/PgUp`, `F23`, clickable pills) while preserving
    `--default`, `--env`, and `--new` CLI flags (`tests/agents_hub.rs`, `07-agents.md`).
42. **Software absorbs Packages as its 5th tab**: `SoftwareScreen`
    (`hayato menu software [--tab discover|installed|updates|cleanup|packages]`)
    embeds `PkgScreen` directly as `Tab::Packages` (`Ctrl+1..5`, `Ctrl+PgDn/PgUp`,
    `F23`, clickable pills). `hayato menu pkg` (`hayato-pkg`) opens Software
    directly on `Tab::Packages` (`software::menu_pkg_alias`), preserving the
    alias while removing the standalone modal hop (`tests/software_hub.rs`,
    `05-system.md`).
43. **A bar indicator opens a Hayato window, never an external TUI first**:
    Waybar's `custom/sysmon` left-click opens **Activity** (`hayato menu kill`),
    which offers **Open btop** (`Ctrl+B` / `ActionStrip`) inside the Hayato
    surface (`tests/keys_contract.rs`, `05-system.md`, `03-shortcuts.md`).
44. **Manual ships numbered chapters `01`–`13` with top-level headings**:
    `LearnScreen` (`Help · Manual`) discovers all 13 numbered chapters in
    `/usr/share/doc/hayato/` (`01`–`13`), and `tests/names.rs` +
    `check-desktop.sh` + `scripts/check-agents.sh` enforce the chapter count
    and heading presence.
45. **The gamepad reaches Enter/Tab/Esc/?/tabs on every screen (`F21`/`F22`/`F23`)**:
    `hayato_ui::App::handle` translates unhandled `F21` to `Tab` (row actions /
    action strip), handles `F22` as the `?` help overlay toggle, and translates
    unhandled `F23` to `Ctrl+PageDown` (next tab), while screens that claim
    those keys directly (such as Games) keep priority (`tests/pad_verbs.rs`,
    `03-shortcuts.md`).
46. **Filer cross-device moves preserve metadata and Rust pins `stable`**:
    `hayato-filer`'s `copy_recursive_with` preserves timestamps, permissions,
    ownership (`lchown`), and extended attributes (`llistxattr`/`lgetxattr`/
    `lsetxattr`) best-effort across filesystems while refusing special nodes
    (`C-011`, `10-files.md`). `desktop/rust/rust-toolchain.toml` pins the
    `stable` channel with `rustfmt` and `clippy`, and `desktop/rust/Cargo.toml`
    declares `rust-version = "1.85"`.
47. **Steam downloads are a standalone Studio binary over `steamroom`, never `steamcmd`**:
    `hayato-steam` (`rust/crates/hayato-steam`, invoked by `hayato menu steam` via
    `hayato_ui::launch::exec_tool`) resolves PICS metadata, filters depots by
    platform/language/public manifest, signs in with a QR challenge (or anonymously), and
    downloads verified files into `~/Downloads/steam/<app-id>` with a
    `.hayato-steam.json` marker for the library pane. Extracting it keeps `steamroom`,
    `steamroom-client`, `prost-build`, and `tokio` completely out of `hayato-cli`. Workers
    run on their own thread and report over a channel; only the refresh token and account
    name are stored at `~/.local/state/hayato/steam.json` via
    `hayato_theme::store::write_atomic_mode(..., 0o600)` (never a password), reusing
    `hayato_theme::xdg::Paths` and `hayato_ui::{term, launch}`. Pure-data parsing and depot
    selection live in `crates/hayato-steam/src/parse.rs`; `08-games.md` is the long reference.

## Developer Profile Export
- `hayato-profile export --include-home` streams the whole home through tar. The single
  `home_excludes` list in `bin/hayato-profile` is used by both the `du` size estimate and the
  `tar` command, so the two never disagree.
- It must skip rootless container storage (`~/.local/share/containers`, `~/.local/share/docker`,
  `~/.local/share/buildah`): those layers are owned by subuids, unreadable to the user, and tar
  aborts the whole archive with `Cannot open: Permission denied` after copying the rest.
  `check-desktop.sh` reproduces that with a `000` directory and asserts `Documents` still travels.

## Shell State Protocols
The session helpers keep runtime state in `$XDG_RUNTIME_DIR` (the welcome marker in
`$XDG_STATE_HOME`) and user choices in `~/.config/hayato` or
`~/.config/sway/config.d`. The menu, the bar and the login line read the same file. Treat
that file as the contract; never add a second one.

| Helper | State | Values |
|---|---|---|
| `night-light` | `$XDG_RUNTIME_DIR/hayato-night-light` + `~/.config/hayato/night-light.conf` | runtime `schedule`, `warm`; absent = off. Config `mode=auto\|warm\|off`, `warmth=2000..6500`, optional `lat=`/`lon=`. Sunset place: config, else timezone via `zone.tab`/`zone1970.tab`, else fixed 07:00-19:00 (`where` prints it). `apply` reads the config. |
| `hayato-idle` | `~/.config/hayato/idle.conf` | `screen_off`, `lock`, `dpms` in seconds; `0` = never. `start`/`restart` replaces the system swayidle chain. |
| `touchpad` | `~/.config/sway/config.d/36-touchpad.conf` | `tap`, `natural_scroll`, `dwt`, `pointer_accel`; Settings applies the same values with `swaymsg input`. |
| `workspaces` | `~/.config/sway/config.d/35-workspaces.conf` | `workspace N output NAME` for 1–10; Settings applies the same commands with `swaymsg workspace N output NAME`. Absent = Sway's focused-monitor default. |
| `reduced motion` | `~/.config/hayato/reduced-motion` | `1`/`yes`/`true` = on. `Design::for_session` reads it alongside `HAYATO_REDUCED_MOTION=1`. |
| `appearance` | `~/.config/hayato/appearance.conf` + `~/.config/sway/config.d/41-appearance.conf` + `~/.config/sway/config.d/36-custom-wallpaper.conf` | `corners=sharp\|rounded\|soft`, `shadows=on\|off`, `blur=off\|frosted\|xray`, `animations=off\|calm\|normal`, `wallpaper=theme\|/abs/path`; the 41 drop-in is the generated compositor copy, and the 36 drop-in is the custom image override (copied into `~/.local/share/hayato/wallpapers/`). Bar position/density/modules live in `~/.config/waybar/config.jsonc`, not here. |
| `hayato-notify` | `~/.config/hayato/notify.conf` + `$XDG_RUNTIME_DIR/hayato-notify.sock` | `default_timeout` (ms, 0 = never), `max_visible`, `card_width`, `history_limit`, `group_by_sender`, `collapse_repeats`. Read once at startup; Settings restarts the daemon after a save. The 0600 socket takes `act-newest`, `dismiss-newest`, `dismiss-all` from the keyboard keys and dies with the session. |
| `hayato-clipboard` | `~/.config/hayato/clipboard.conf` + `$XDG_STATE_HOME/hayato/clipboard.log` | `enabled=yes\|no`; the helper starts/stops `wl-paste --watch cliphist store`, logs the watcher's own errors and retries once (a session can start before the compositor socket answers). |
| `hayato-capture` | `~/.config/hayato/record.conf` + `$XDG_RUNTIME_DIR/hayato-capture/camera.pid` | `audio=off\|mic\|system`, `webcam=on\|off`; the camera pid is the mpv overlay, signalled with the recorder. |
| `hayato-vnc` | `$XDG_RUNTIME_DIR/hayato-vnc/{pid,wayvnc.log}` | the mode is the process, not a file: `status` and the bar read `/proc/<pid>/cmdline`, where `--disable-input` means read-only and its absence means remote control. Both bind 127.0.0.1 and are reached through the ssh tunnel; remote input is the explicit second start. |
| `notes` | `~/Documents/Notes` + `~/Documents/Signed` | `*.md` quick notes edited in `$EDITOR` (nvim), `*.xopp` ink notes opened in xournalpp, `README.md` generated once and skipped by the list; exported PDFs in `Signed`. No state file: the folder is the list. EPUB is Files/`open` → foliate, never the Notes menu. |
| `tablet-mode` | `$XDG_RUNTIME_DIR/hayato-tablet/` | `kbd.pid`, `poller.pid`, `out` while on; absent while off. `off` repairs a missing directory. |
| `busy` / `bar-busy` | `$XDG_RUNTIME_DIR/hayato-busy/<tag>.{label,id,icon,stop}` | `.stop` is the line the bar runs; `busy cancelled` says whether the card is gone. |
| `hayato-profile` | target archive + `$XDG_CACHE_HOME/hayato` | export writes `.partial` then renames; import backs up then extracts; `report` is one file. The archive list matches `*-profile-*.tar.zst*`, so a backup exported before the rebrand is still offered. |
| `auxiliary swap` | `/etc/fstab` marked block + `LABEL=hayato_swap` | the label is the contract: an existing swap area is adopted by relabelling it, `configured()` reads the block or a hand-written `LABEL=hayato_swap` line, and `pri=10` keeps it below zram's 100. |
| `sway-lock` | no file | lock/unlock belongs to the compositor; readiness is the fifo handshake. |
| `quake` console | no file | the window is the state: it waits in Sway's scratchpad while hidden, and `hayato quake --status` reads `swaymsg -t get_tree` for `absent`/`hidden`/`visible`. `34-agent-console.conf` owns its geometry (full width, 60% tall, top, no border) and `Alt+grave` toggles it. |
| `hayato-screensaver` | no file | one `foot` window; idempotent by `pgrep`. |
| `hayato-welcome` | `$XDG_STATE_HOME/hayato/welcome` | the machine id last shown; absent = show once. |

`check-desktop.sh` exercises the transitions that are invisible until they fail:
night-light status, tablet stale repair, busy stop/cancelled, and the profile export.
Add a probe when a new state is introduced.

## Settings Structure
- `system/settings.rs` has seven sections: Network, Display & Sound, Appearance, Input,
  Power & Idle, System, Accessibility. `rows()` is the flat canonical table for
  `check-system.sh`; `sections()` / `--sections` is the UI structure. Every row belongs to
  exactly one section (`every_settings_row_belongs_to_one_section`).
- A new setting writes a user config file and delegates to a helper (`hayato-idle`,
  `night-light`, `touchpad`, `reduced-motion`), rather than adding a second state file or a
  second copy of the command line.
- A section row's detail comes from the same reader the submenu uses; a top-level section
  stays cheap (no nmcli/systemctl probe storm) and the live status is one level down.
- System identity uses the system tools: `localectl` for language (next login),
  `hostnamectl` plus `/etc/hosts` for the name, `xdg-mime`/`gio` for default apps, and
  `chpasswd` with the password on stdin for the account password; changing the Idle & lock preset
  (`idle::write` / `settings --idle`) signals Waybar (`RTMIN+8`) so `custom/awake`
  (`hayato-awake status`) refreshes its live tooltip from `idle.conf`.
- **Keep-awake & lid-close behavior**: Waybar's coffee cup (`custom/awake` → `hayato-awake`) holds a
  `systemd-inhibit --what=handle-lid-switch` lock (honored via
  `/etc/systemd/logind.conf.d/60-hayato-lid.conf`, `LidSwitchIgnoreInhibited=no`) and reloads
  `hayato-idle` without idle timeouts while keeping `before-sleep`/`after-resume`. With keep-awake
  on, `bindswitch --locked lid:on/off` (`etc/sway/config.d/29-lid.conf`) locks and powers off the
  display on close without suspending and powers it back on when reopened; with keep-awake off, no
  inhibitor is held and `logind` suspends normally.
- **Universal mouse parity**: `hayato-ui`'s `App::dispatch` handles left-click to dismiss the `?`
  help overlay and routes `ScrollUp`/`ScrollDown` through `Screen::event` first and then
  `Screen::scroll` (defaulting to `Up`/`Down`, overridden where needed such as `StreamingScreen`'s
  `PlayingFocus::Controls`). Every production `Screen` (including `TaskView`, `LiveHudScreen`, and
  `SteamScreen`) implements `hit`/`click`.
- Notification and clipboard settings are user config files read by their helpers.
  `hayato-notify` reads its file once at startup; saving a notification setting restarts
  the daemon and clears visible cards (`CardTheme::from_theme` derives recessed `header_bg`,
  lifted `bg_elevated`, neutral >=3:1 `border_subtle`, solid-accent action hover fill with >=4.5:1
  inverted label, and >=4.5:1 lifted text/danger/warning roles across all 16 themes using
  `hayato_theme::contrast`). `hayato-clipboard` starts/stops the `cliphist`
  watcher from `clipboard.conf`.
- Captive portal sign-in is a read-only probe in `system::portal`: NetworkManager's
  `CONNECTIVITY` says whether a page is needed, and the URL comes from the connectivity
  endpoint's redirect. It opens only `http`/`https`, writes no state, and is reachable as
  `hayato menu net --portal` for checks.

## Cross-Repo Boundaries & Pure-Rust Installer (No Hardcoded Paths!)
- Never put device-specific keymaps, udev rules, IRQ tuning, or board hacks into `uis/sway/files/`.
- Pure-Rust installer (`hayato installer` / `hayato installer apply` under `src/installer/`) reads
  `/etc/hayato/deviceinfo` & `/etc/hayato/kernel-cmdline*.conf` directly (`BootType::{Depthcharge, Uefi, Extlinux}`),
  evaluates power via sysfs `type`/`scope` (recognizing ChromeOS `USB` / `Mains` PD chargers and
  ignoring `Device`-scoped stylus batteries), enforces `check_machine_safety` before writes in both TUI
  pre-flight and headless `apply`, spawns detached root work via `sudo -n setsid systemd-inhibit ... apply --stdin --state-dir /run/hayato-install`
  with secrets passed solely over stdin, enforces the `first_write` cancel gate, writes `/etc/hayato/installation`
  last, and triggers `[ Reboot System Now ]` on completion via `menu::run_session(SessionAction::Reboot)` (detached `setsid` `systemctl reboot`, which logind allows for the active session, never a child tied to the exiting `foot` PTY). `core/scripts/install-emmc.sh` stays intact only as a Hayato manual/debug fallback.
- **Installer safety checks fail closed.** `preflight::running_disks` resolves `/`, `/boot`,
  `/boot/efi` and `kern_guid` from `/proc/self/mountinfo` `major:minor` through
  `/sys/dev/block` and `slaves/` (dm, md, loop `backing_file`, overlay lower layers) to physical
  disks; the target resolves to a whole disk the same way. An unresolvable root, a partition or
  virtual target, or an empty running set is a refusal, never `Ok`. Never compare device path
  strings. Every write path (TUI, `--target`, `DEVICE_BLOCK`, the `/dev/mmcblk0` fallback,
  `--clone`, the worker) calls `check_machine_safety`. Pure tests use a fake sysfs tree.
- **The privileged worker never trusts the UI's validation**: `run_real_install` runs
  `InstallConfig::validate_for_worker` (locale/keymap charsets, timezone, full name, `/dev/`
  target), `validate_worker_password` (a Fresh install needs a password that is not `debian`) and
  `check_username_available_on_host` (no name owned by another account or group) before the first
  write. Cleanup unmounts are non-lazy on the success path and fail the install; lazy `-l` is only
  the `Drop` fallback, and its failures are reported.
- **Sudo and default-password contract (R5, owner decision)**: passwordless sudo exists only on
  the live image, as core's `/etc/sudoers.d/90-hayato-live`. The installer never writes a sudoers
  rule; `identity::drop_live_sudoers` removes that drop-in and any legacy drop-in whose only rule
  is `%sudo ALL=(ALL) NOPASSWD:ALL`, in Fresh and Clone mode. `/etc/hayato/default-password`
  (`system::ssh::DEFAULT_PASSWORD_MARKER`, empty, root-owned, shipped by the live image) means
  "the account may still have the default password": the installer removes it from the target when
  it sets the password, Settings > Change password removes it, and the SSH screen shows a
  Cancel-first `Confirm` (`SshMode::ConfirmDefaultPassword`) before enabling ssh while it exists.
  Nothing reads `/etc/shadow`.
- When desktop binaries invoke `hayato-core` system scripts (`install-boot.sh`, `backup-system.sh`),
  resolve `/usr/libexec/hayato/<script>` first, then `$HAYATO_CORE_DIR/scripts/`, then umbrella/sibling fallbacks.
- The installer's `rsync` excludes `/var/cache/*` but includes `/var/cache/fontconfig/**` first
  (rsync filters are first-match): the image builds the font cache once, and dropping it made the
  first window walk every font directory on the installed disk. `install-emmc.sh` carries the same
  pair. `identity::build_copy_rootfs_args` also passes `--no-inc-recursive` alongside
  `--info=progress2` and `worker::map_rsync_percent` clamps progress monotonically so the progress
  bar never jumps backward as `rsync` discovers new subdirectories.
- **Hibernate wiring (`installer/` + `system/swap.rs`, user-managed swap)**: The installer never
  creates an internal swap partition; swap storage stays user-managed (e.g. `hayato_swap` via
  Auxiliary Swap). Instead, `InstallConfig.enable_hibernate` (Step 4 toggle + `--hibernate` /
  `--no-hibernate` on `apply --clone`, defaulting to `preflight.hibernate_swap_detected`) wires
  `boot::resolve_resume_arg` (`resume=LABEL=hayato_swap`, or preserves the live session's `resume=`
  / `resume_offset=`) into all three boot backends (`Depthcharge`, `Uefi`, `Extlinux`). After
  installation, `system/swap.rs` (`SwapScreen`) surfaces live `HIBERNATE RESUME` status and a
  Cancel-first confirmed `Enable hibernate` / `Disable hibernate` action calling
  `sudo -n env CONFIRM=yes RESUME=yes|no /usr/libexec/hayato/install-boot.sh`, and strips `resume=`
  when turning off auxiliary swap so boot never stalls waiting for a removed swap card.
- **The browser is one indirection.** `~/.config/bin/hayato-browser` is the only reader of
  `xdg-settings get default-web-browser` (what Settings writes); the `$mod+Shift+Return` key, the
  `/usr/local/bin/xdg-open` shim, `system::portal` and Files' browser fallback all go through it.
  Never bind a key or spawn a browser by name again: `chromium` is the image's last resort, not
  the choice, and a literal there silently ignores Settings. Keep Hayato's Chromium tuning in
  conflict-free paths (`/etc/chromium.d/hayato` for Wayland/GPU/Memory/VerticalTabs flags,
  `/etc/chromium/policies/recommended/hayato.json` for non-locking Memory Saver & zero-background
  policies, and `uis/sway/files/home/.config/chromium/Default/Preferences` for seeded Vertical
  Tabs defaults — never overwrite `/etc/chromium/master_preferences`, which is owned by Debian's
  `chromium` package).
- Guard optional hardware resume hooks in Sway configs (e.g., `[ -x /usr/local/bin/hayato-dp-resume ]`),
  and detect both `eDP-*` and `DSI-*` internal panel outputs dynamically in `system::display`.
- **In-place `.deb` Packaging (`scripts/build-hayato.sh`, `scripts/build-fbneo.sh`, `scripts/build-mupen64plus-next.sh`)**:
  `build-hayato.sh` packages `hayato_<ver>-1hayato1_<arch>.deb` containing `/usr/bin/{hayato,hayato-notify,hayato-games}`,
  all `hayato --symlinks`, `/usr/share/hayato/games/`, `/usr/libexec/hayato/check/30-desktop.sh`,
  `uis/sway/files/{usr,etc}` (shipping `/etc/sway/config` as a real file of this package, with
  `Replaces: sway` so dpkg may take over a path another installed package owns, and no `Breaks:`:
  installing Hayato must never remove a compositor by itself, because `swayfx` already
  `Conflicts`/`Replaces` `sway`. Nothing that survives an install owns the file, and leaving it to
  Debian `sway`'s residual record is what let a cleanup purge delete the bar and every keybind;
  `/etc/yt-dlp.conf` and `/etc/environment` stay staged under `/usr/share/hayato/etc/` and installed
  in `postinst`, because those paths belong to `yt-dlp` and `libpam-modules`), and `uis/sway/files/home/` under `/usr/share/hayato/skel/` (whose `postinst` syncs
  `~/.config/bin/*`, `~/.config/opencode/{opencode.json,AGENTS.md}`, wallpapers, and DualShock 4 profiles
  while preserving `cli.json`/`service.json` and re-rendering the active theme headlessly). Git-pinned
  libretro core packages (`build-fbneo.sh`, `build-mupen64plus-next.sh`) prefix `Version:` with
  `1:<hayato_ver>+git.<shortrev>+hayato1` (and filename `<hayato_ver>+git.<shortrev>+hayato1`) so
  `dpkg` version comparisons remain strictly monotonic across pin bumps.

## Navigation, Shortcuts & Control Continuity (`Alt`-as-Super Rules)
1. **Zero `Alt` (`Mod1`) bindings inside windows**: Sway owns `Alt` (`$mod`). Never bind `KeyModifiers::ALT` (in Ratatui/`hayato-ui`), `Alt+...` GTK4 accelerators (`hayato-filer`), or `send_alt` (`hayato gamepad`) inside any Hayato application. `hayato gamepad` injects `F21`/`F22`/`F23` via `crate::padmap::Action::pad_keysym()`, GTK4 Filer uses `Ctrl+Left/Right/Up/I/Tab/PgUp/PgDn`, and TUI row actions use `Tab` or `Ctrl+<key>`.
2. **Sway `$mod` & ChromeOS `keyd` discipline**:
   - Always write `$mod+...` in `/etc/sway/config.d/*.conf`, never literal `Alt+...`.
   - Maintain a clean **single binding per action** across `/etc/sway/config` and `config.d/*.conf` (no duplicate `$mod` chords for the same tool).
   - Never bind chords swallowed or remapped by `keyd` on ChromeOS keyboards (`$mod+Ctrl+1..0`, `$mod+Ctrl+Backspace`, `$mod+Ctrl+F6`/`F7`).
   - Keep compositor bindings at 2–3 keys max; reserve 4-key chords (`$mod+Ctrl+Shift+...`) strictly for rare emergency recovery (`$mod+Ctrl+Shift+d` panel rescue) or direct theme cycling (`$mod+Ctrl+Shift+t`).
3. **Search-vs-hotkey separation & filter guards**:
   - Every list screen with `type_filter` owns all unmodified printable characters (`Char(_)` without `CTRL`/`ALT`) when typing into the filter. Single-letter action hotkeys (`Space`, `r`, `j`/`k`, etc.) are allowed ONLY on non-filter screens (`studio`, `lens`, `connect`, detail/pager views) OR guarded by `ctrl || filter.is_empty()` (`+`/`-`/`=` in `audio`). Filterable pickers (`theme_picker`, `games`, `notes`, `clip`, `emoji`, `software`) MUST use `Ctrl+<key>` for actions (`Ctrl+P` preview, `Ctrl+W` save/wallpaper, `Ctrl+S` share, `Ctrl+Y` copy) and guard `type_filter` with `!modifiers.contains(KeyModifiers::ALT)`.
4. **Unified `Esc` unwind & `Ctrl+C`/`Ctrl+Y`/`Ctrl+S` verb contract**:
   - **`Esc` unwind ladder**: clear non-empty filter -> exit sub-view / return to parent pane (`Settings` list -> rail or overlay -> list) -> close window (reverting temporary previews if unapplied).
   - **`Ctrl+C`**: universal process/window cancel & close — NEVER bind `Ctrl+C` to Copy!
   - **`Ctrl+Y`**: universal "yank / copy to clipboard" (`about`, `qr`, `emoji`, `find`, `clip`, `grep`).
   - **`Ctrl+S`**: universal Share Sheet trigger on browse/history/capture screens (or explicit Save inside modal editors/forms); **`Del`**: delete item; **`Tab`**: row actions menu.
   - **Verb table** (one key per verb): `Ctrl+R` refresh/rescan only (never restore, reset, reveal
     or a folder: Notifications restore is `Ctrl+Z`, Greeter settings reset `Ctrl+U`, the VPN
     secret reveal `Ctrl+T`, the Games folder `Ctrl+G`); `Ctrl+Q` quit only, in the windows that
     have one (Wi-Fi Share QR is `Ctrl+S`, Connect's pairing QR `Ctrl+K`); `Ctrl+F` find only; a
     copy is `Ctrl+Y`, with a bare `c` allowed as the alias on non-filter detail views (hinted
     `c/^Y`) and `Enter` only on pickers whose purpose is copying (clip, emoji, colour, keys). The
     GTK Filer's `Ctrl+C` = copy files is the one documented exception (GTK clipboard convention);
     `Ctrl+Y` copies the path there. A chord freed by a re-key stays unbound for one release.
   - **Hint notation**: key bars and action strips write `^X`; prose (status lines, manuals,
     placeholders) writes `Ctrl+X`.
   - **No bar-only function**: what a Waybar click does is also a menu or palette row
     (`sysmon` opens `btop`, `layout-next` runs `bar-key next`); `menu/mod.rs` tests both.
   - **Filer `Esc`**: clear a visible filter, then the selection; a multi-tab file manager does not
     close on `Esc` (`Ctrl+Q`/`Ctrl+W` do).
   - `hayato-cli/tests/keys.rs` reads every literal `KeyHint`/`ActionItem` and fails on `Ctrl+C`
     hinted for anything but cancel, a copy off `Ctrl+Y`, `Ctrl+R`/`Ctrl+Q`/`Ctrl+S`/`Ctrl+Y` with
     another verb, `Ctrl+X` notation in a key bar, a hinted `^X` with no `Char('x')` handler in its
     module, and an ALL CAPS or `BRAND // SURFACE` card title.
5. **Master-detail navigation contract (`hayato menu settings`, `hayato menu setup`, etc.)**:
   - Two-pane master-detail layouts use spatial `Left`/`Right` to cross between section/step rail and active item list without closing the window, keep cursor navigation (`Up`/`Down`/`Ctrl+P`/`Ctrl+N`) functional in both panes, support `Tab`/`BackTab`, `[` / `]`, and `Ctrl+1..N` section jumping, preserve section/item/filter/focus cursor state across spawned sub-panels (`SettingsResume`), and switch to grouped cross-section filtering when typing a search query.
6. **Terminal protocol & session launcher contracts**:
   - `term::Session::enter()` (and inline shell-out re-enters in `setup/mod.rs` and `vpn.rs`) pushes Kitty keyboard enhancement (`DISAMBIGUATE_ESCAPE_CODES` / `CSI > 1 u`) and `term::RESTORE` pops it (`CSI < u`) so `foot` delivers `Ctrl+1..N` cleanly instead of legacy VT bytes (`Ctrl+3` → `0x1B` `Esc`).
   - Any wrapper that opens its own `foot` window and runs `hayato` inside it (e.g. `hayato-welcome`) must export `HAYATO_UI=1` so `host::plan()` runs inline instead of spawning a nested `foot` and exiting `0` immediately. `hayato-welcome` opens `LiveWelcomeScreen` (`hayato menu welcome --live`) on live media (no `/etc/hayato/installation`) and the Personal Setup Assistant (`hayato menu setup`) on installed systems (`/etc/hayato/installation` present).
   - `build-hayato.sh` `as_user_logged()` passes `-- _ "$@"` to `su -s /bin/sh "$_user" -c "$_cmd"` because `su` consumes `--` itself and passes the first operand as `$0`.
   - Heavy multi-probe screens (`SettingsScreen`, `AboutScreen`) pre-warm in background threads using `std::thread::scope` across CPU cores and deliver results via `tick()` (stopping ticks once complete for zero idle wakeups), while `SetupSnapshot::collect`, `AudioScreen::reload`, `PlacesScreen::collect_places`, and `PkgScreen::search` fan out independent queries via `std::thread::scope` (`PlacesScreen` uses `libc::statvfs` instead of `df`).
   - Read-only session probes (`hayato_ui::recording::{read,read_studio_session,is_recording,clear}`) use `hayato_ui::runtime::runtime_dir_path()` / `resolve_path()` so they never create `~/.cache/hayato/run` on disk when `XDG_RUNTIME_DIR` is unset (preserving `a_menu_writes_nothing_to_disk`).
   - Waybar `custom/updates` maps left-click to `hayato menu software --tab updates` (never the headless `--updates` CLI query) and right-click to `~/.config/bin/bar-updates --refresh` (non-interactive `sudo -n apt-get update`, recount, `RTMIN+8`, synced `notify-send` card); `build-hayato.sh` `postinst` migrates legacy click strings in `~/.config/waybar/config.jsonc` in place. `scripts/e2e-desktop.py` provides an on-device Sway interactive E2E witness.
   - Release builds use `[profile.release]` (`opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = "symbols"`); `/etc/environment` sets `MALLOC_ARENA_MAX=2`; interactive terminals share one `foot --server` via `footclient -N -a foot "$@" || exec foot "$@"` (`-N` prevents `SIGHUP`/non-zero shell exit from tripping the `|| exec foot` respawn fallback).
   - **Deterministic window sizing & Hub chrome contract**: `command::Shape` owns spawn-time pixel geometry (`Compact` `760×480`, `Pick` `900×600`, `Task` `940×620`, `Studio` `1140×740` for all 6 hubs/wizards and the root menu, `Wide` `1220×780`, `Full` fullscreen via `18-framework-windows.conf`, plus `command::initial_size` flag overrides like `menu studio --hud` → `580×390` and the menu's own `--power` confirm → Pick `900×600`). `rust/crates/hayato-ui/src/app.rs` never fires a Frame-1 45ms resize thread (only runtime phase transitions call `request_window_size` via `spawn_reaped` targeting `[con_id=__focused__ app_id="^hayato-"]`). Every `foot --app-id=...` spawn (`hayato-welcome`, `hayato-model`, `hayato-display-hotplug`, `popup`, `hayato-cassette`) passes explicit `--window-size-pixels`; Sway rules float/center without overriding `resize set`. Hub wrappers (`Help`, `Capture`, `Share`, `Files`, `Agents`) forward `desired_size()`, suppress nested child tab bars when embedded (`StudioScreen::new_embedded`, `WelcomeScreen::new_embedded`, `AgentsScreen::new_embedded`), and Unified Search deduplicates ranked hits by canonical destination key (`SearchItem.canonical`). **A base phase never shrinks its window**: every screen's base `desired_size()` returns `None` (keep the spawn size) or exactly `Shape::px()` for the command's `Shape`; only a temporary phase (About detail `1080×720`, QR viewing, Net password, Games List `1000×640`, Studio HUD `580×390`) may ask for another size, and leaving it must restore the spawn size. `rust/crates/hayato-cli/tests/screens.rs` (`the_base_phase_keeps_the_window_the_command_opened`) and `command::tests::every_windowed_command_opens_at_its_shape_size` are the witnesses; `scripts/e2e-desktop.py` records the real mapped geometry, which differs from the request by foot's cell quantization (a few pixels).
   - **Local Agent Console & Quake Drop Sheet (`hayato agent-console`, `hayato-quake`)**: `quake.rs` reads `~/.config/hayato/quake.conf` (`backend=local` default — always launches `hayato agent-console --quake`, decoupled from external coding CLI defaults in `agents::get_default_agent()`; explicit opt-in via `backend=agent:<bin>` or `backend=shell`; `height=peek|tall` = 60% / 88%) and places `hayato-quake` on the focused workspace with 12 px side inset, 8 px Waybar clearance, `border pixel 2`, `--window-size-pixels`, and one atomic `swaymsg` command. `rust/crates/hayato-cli/src/system/agent_console/` uses a single `Phase` enum (including `FetchingModel` and interactive `Unavailable` setup), managed `127.0.0.1` `llama-server` pinned to big cores (`4-7`), zero-dep `TcpStream` SSE streaming for Qwen3.5-0.8B / Qwen3.5-1.7B, in-process `hayato-mcp` dispatch, `Confirm`-gated local workspace ops (`shell_exec`, `write_file`) defaulting to `Deny`, read-only public internet tools (`web_search`, `web_fetch` with syntactic + DNS loopback/LAN/private-IP SSRF guards and 15 s cancelable `curl`), intent-routed zero-idle-cost desktop/productivity tools (`extra_tools.rs`: `calc_eval`, `now_time`, `audio_control`, `media_control`, `display_control`, `notes_tool`, `reminders_tool`, `clipboard_write`, `open_url`, `net_status`, plus manifest-verified `MCP_KEYWORD_GROUPS`), empty-state starter launchpad (`^1..^4`/click), inline `/` autocomplete, and `^X`/`F11` Peek↔Tall toggling.
   - **Non-blocking working indicators & spinners across TUI and GTK4 apps**: Slow I/O, network, `nmcli`, `udisksctl`, `systemctl`, `zip`, `curl`, `apt`/`pkg_guard`, and wallpaper generation must run off the UI thread with live `BRAILLE_SPINNER` (80 ms tick while active, 0 Hz idle; exempt from `reduced_motion` per §20) or GTK4 `ProgressBar::pulse` / `Spinner`. `TaskView::tick()` advances spinners and clears expired messages on detached/reattached tasks as well as owned children; hub wrappers (`ShareHubScreen`, `SoftwareScreen`) forward `needs_tick()`/`tick()` to live child sessions; `hayato-filer` runs undo, empty-trash, restore, mount/eject, and SHA-256 asynchronously; `hayato-music-core` runs Spotify PKCE login on its own thread; `hayato-games` overlays a `gtk::Spinner` bound to WebKitGTK `load-changed`.

## Feature Witnesses
Every user-facing change ships with:
1. Automated test(s) in `rust/crates/*/tests/` and/or a probe in `scripts/check-desktop.sh`.
2. User documentation in `uis/sway/files/usr/share/doc/hayato/` (`01`–`13`).
3. A note in this file when adding or altering an architectural contract.

## Tests
- Rust unit tests live beside the module (`#[cfg(test)]`) when the logic is pure: task ids, notify
  argument parsing, built-in theme lookup and wallpaper gradient interpolation, plus the existing
  workspace suites.
- The procedural wallpaper scripts are imported by `scripts/tests/test_*.py`; keep generation behind
  `main()` so importing them does not write files or run `ffmpeg`. Run them with
  `python3 -m unittest discover -s scripts/tests -p 'test_*.py'`.
- **DLNA Streaming (`hayato streaming`, `hayato-streaming`)**: DLNA/UPnP casting ships as its own standalone binary (`rust/crates/hayato-streaming`, `/usr/bin/hayato-streaming`, matching `hayato-cassette`/`hayato-filer`; `hayato-cli` `exec`s the sibling or `PATH` binary before touching the terminal so DLNA/subtitle edits never recompile `hayato-cli`), is daemonless, and the TV is the transport authority. Discovery uses SSDP (`MediaRenderer` descriptions), controls use AVTransport/RenderingControl SOAP with a 120 s cancellable `TV_ACCEPT_WAIT` (`GuardedReader` polling every 200 ms for `WouldBlock`/`TimedOut` while a TV connection prompt is open; transient read-only status polls keep the last snapshot), and local playback is served by an ephemeral token-gated LAN HTTP server (`/dev/urandom` token, 8-connection cap, header deadline) with an `ffmpeg` remux/transcode fallback piped to MPEG-TS (video stream-copy into MPEG-TS is restricted to `h264`/`hevc`/`mpeg2video` via `is_mpegts_copy_video`; `decide()` validates `probe.container` alongside extension and remuxes audio-only mismatches to AAC; the TUI always casts with `ModeChoice::Auto` and neither TUI nor CLI persists a file's resolved mode into `last_mode` (preventing a prior `direct` cast from forcing raw playback of future `.avi`/XviD files); `ffmpeg` local inputs use `safe_input_arg` and `stream_ffmpeg` reads the first byte chunk before sending `200 OK`, returning `502` on startup failure; `mpeg4`/XviD, `vp8`/`vp9`, and `av1` in non-direct containers like `.avi` transcode to H.264 High@4.1/AAC with `-fflags +genpts` and `-mpegts_flags +resend_headers`; URL proxy pins `-protocol_whitelist http,https,tcp,tls,crypto` and `-rw_timeout`; `push_to_tv_with_sub` clears a stuck TV once via `stop_quick` + cancellable 400 ms delay on `UPnP error 701`; `CastSession` tracks `stream_base_secs` and a pause-aware `StreamClock` fallback (yielding whenever a renderer reports non-zero `RelTime`, since LG webOS reports `00:00:00` for chunked MPEG-TS pipes), reverts subtitle/`start_secs` on failed re-push, and aborts `apply_subtitle` if `position_info` fails; `CastWorker` threads `cancel` into `apply_subtitle` and emits non-fatal `CastEvent::ControlError` on transport control errors; `Phase::Failed` supports `↑`/`↓`/`j`/`k` cursor selection via `failed_cursor` before `Enter`; `hayato-streaming` opts into `hayato_ui::term::enable_graceful_shutdown()` (`sigaction` with `sa_flags = 0`, no `SA_RESTART`, allowing `SIGHUP` + follow-up `SIGTERM` when `Alt+Q` closes `foot` so `Drop` stops the TV, `mpv`, `ffprobe`, and `hayato-torrent` cleanly before a 3rd signal calls `_exit`; `CastSession::stop` uses 1500 ms `stop_quick` + `MediaServer::stop`)). Subtitles (`subtitles/`, `sub_ui.rs`) are local-first (`.srt`/`.vtt` normalized to UTF-8 SRT + `ffprobe` embedded text extraction) with optional **SubDL**, **Wyzie Subs** (`sub.wyzie.io` + zero-key IMDb suggest ID resolution; parse `release`→`fileName`→`media`→`display` since `display` holds the language name), and **OpenSubtitles.com** setup wizard/search via stdin-only `curl -K -` and bounded ZIP guards (`0600` `streaming.json`, masked `Debug`, zero keys in `argv`/TV URLs). `streaming.json` also persists per-movie `subtitle_history` (`USED`/`TRIED`/`BAD` out-of-sync toggle with `b`, filter `f`, sort `s`) and `SubtitleSearch` renders 2-line differentiating rows with a wide `Release details` inspector. Changing tracks or timing/FPS offset (`[`/`]`/`{`/`}`/`0`/`f`) serves `/s/<token>/sub-<gen>.srt` with DIDL-Lite `CaptionInfoEx` + `CaptionInfo.sec.samsung.com` and re-pushes at the current position (`Seek` direct, `-ss` remux/transcode). All `Playing` / TV-rail strings (`tv_ips`, `tv_models`, `tv_rail_title`, `ParsedMedia`, `cue_preview`, `cached_card_title`, `cached_tracks_title`) are cached off the draw path so `no_alloc.rs` stays ≤ 2.0 allocs/frame (`specs/028-streaming.md`, `tests/snapshots/streaming-*` including `subtitles`/`subtitle-search`/`subtitle-wizard`, `13-streaming.md`). Both `Phase::Source` and `Phase::Playing` split horizontally with zero layout jump across `File`/`URL`: `Source` pairs the upper input card with a lower **Recent videos** card supporting non-destructive history removal (`Del` / `[×]`, never deleting files on disk) and single-step `^Z`/`u` undo (`StoredState::{remove_recent,restore_recent}`, `SourceFocus::{Input,Recents}`); `Playing` pairs the upper transport card with a lower zero-alloc **Subtitles** card (`52/48` split on `inner.width >= 96`, stacked below, `PlayingFocus::{Controls,Subtitles}` with `↑`/`↓`/`Tab` focus and `Esc` unwinding `Subtitles` → `Controls` → close). In-window file browsing (`^O` → `Phase::PickFile` in `pick.rs`) and `hayato streaming --file <path>` (invoked from Files `Tab` → `Cast to TV…`, prefilling `Source` without auto-casting) keep Streaming single-window. **Torrents & magnet links (`rqbit_client.rs`, `hayato-torrent`, fallback `torrent.rs`)**: `.torrent` files and `magnet:` URIs are auto-detected in `Source` (including `Event::Paste` mode switch) and prefer the standalone **`hayato-torrent`** binary (`rust/crates/hayato-torrent`, `librqbit` v9 with `default-features = false, features = ["rust-tls", "disable-upload"]`, keeping `librqbit`/`tokio` out of `hayato-streaming`'s compile graph). `hayato-torrent` receives the raw input over stdin JSON lines (never `argv`), persists DHT under `~/.cache/hayato/rqbit-dht` (`0700`), serves strictly on `127.0.0.1:0` behind a `/dev/urandom` token-gated HTTP `Range` server backed by `librqbit::ManagedTorrent::stream(file_id)` (instant seek reprioritization, zero seeding, auto-deleting its `0700` cache dir on `stop`/stdin EOF/`Ctrl+C`). On `LocalMpv`, `mpv` reads that loopback URL directly; on DLNA TVs, `MediaServer` relays/transcodes via `ServeTarget::url_proxy_with_mode` (`media::ffmpeg_args_for_url`). Falls back to ephemeral `aria2c` RPC (`0600` temp conf, `--seed-time=0`, `--bt-prioritize-piece=head=32M,tail=2M`, `ServeTarget::piece_waiter`) if `hayato-torrent` is absent. Raw `magnet:` URIs are never persisted in `streaming.json` and always rendered through `sanitize_magnet_display`. Single-video torrents auto-buffer (`4–8 MiB` contiguous prefix); multi-file torrents open `Phase::PickTorrent` (`s` toggles samples when filter empty, hit IDs `9000..=9998`, bundled `.srt`/`.vtt` matched into `select-file`), and `MediaServer` gates sparse reads on `aria2c`'s bitfield via `ServeTarget::piece_waiter`. Missing `aria2c` opens `Phase::Failed` with `^I` (`hayato menu pkg --search aria2`, hit ID `4004`). **Local playback (`This device` via `mpv`, `mpv.rs`)**: pinned at the bottom of the `Outputs · N TVs` rail under `─── Local ───` (`Glyph::Desktop`, hit ID `4010`, `LOCAL_TARGET_ID = "hayato:local"`, CLI `--tv local`/`this-device`/`mpv`/`localhost`); cold start prefers a discovered TV and falls back to `This device` when 0 TVs reply (never dead-ending in `Phase::NoDevices` when `mpv` exists). Plain files/URLs skip `ffprobe`/`ffmpeg`/`MediaServer` (hiding URL proxy); torrents use `MediaServer::start_loopback` (`127.0.0.1:0` only) with `piece_waiter`. `mpv` runs with `--no-terminal`, `--sub-auto=no` (Hayato is the subtitle source of truth), `--force-window=immediate`, `--keep-open=no`, `--wayland-app-id=hayato-mpv` (floating centered + `inhibit_idle visible` in `18-framework-windows.conf`/`32-idle-inhibit.conf`), and a private `0600` JSON IPC socket inside a `0700` runtime dir (symlink/owner-checked, bounded `quit` → `kill` → `wait` + unlink on `Drop`, EOF treated as `CastEvent::LocalClosed` deleting torrent temp data). Local subtitles hot-reload live via `sub-add`/`sub-remove`/`sid=no`/`sub-delay` (unshifted SRT upload + `SetSubDelay(offset_ms)` so timing offsets never double-apply), and local volume is left to device controls (DLNA `Volume` row and `[-+]`/`m` controls hidden on `LocalMpv`). Missing `mpv` opens `Phase::Failed` with `^I` (`hayato menu pkg --search mpv`).
- **Shared LAN & Phone Workspace Crates (`hayato-share`, `hayato-connect`)**: `rust/crates/hayato-share` is the single source of truth for `SharePayload`, LocalSend v2 discovery/push (`--pinnedpubkey`, stdin `-K -` curl config, `create_new` `0600` staging), and the LAN HTTP share server (`constant_time_eq`, `generate_token`, `is_safe_http_url`, `free_space_bytes`, `create_unique_file`). `rust/crates/hayato-connect` depends on `hayato-share` + `hayato-ui` + `hayato-theme` (keeping `tungstenite` out of `hayato-cli`) and owns the TLS/WSS + KDE Connect v7/v8 workspace (`TrustStore` preserving corrupt `devices.json` as `.bad`, `0700` dirs + `0600` `write_atomic_bytes_mode`, pinned TLS client cert verification on `send_share_file`, complete-length + `sync_all()` checks on `receive_kde_payload`, `411 Length Required` + `sync_all()` on `/api/upload`, 2 MiB + 4 KiB `WebSocketConfig`, atomic `0600` `session.json` + `IpAddr`-validated `bar_json`, race-free `AlertWatcher::drop`, control/bidi alert sanitization). `hayato-cli` re-exports both via `system::{share,connect}` shims until `share_hub.rs` moves into a standalone binary.
- **Shared Privilege Gate & Software Hub (`hayato_ui::{launch,privileged}`, `hayato-software`)**: `hayato_ui::launch` owns `out`, `checked`, `missing`, `have_cmd`, `exec_tool`, `spawn_foot`, and `spawn_detached_argv` (strips `HAYATO_UI`, reaps via `spawn_reaped`); `hayato_ui::privileged` owns the single `sudo -n` / `PrivGate` gate (`LC_ALL=C` in `run_cached`). `rust/crates/hayato-software` owns `software/{apt,catalog,meta_cache,mod}.rs`, `pkg.rs`, `pkg_guard.rs`, and `clean.rs`: `pkg_guard` parses `Purg`, strips `:arch` suffixes, covers `systemd-boot`/`initramfs-tools-core`/`dbus`/`libssl3t64`/`seatd`/`elogind`/`waybar`/`ca-certificates`/`libc-bin`/`flash-kernel`/`efibootmgr`/`libwlroots*`/`firmware-*`/`grub`, and passes `--` before package names; `simulate_transaction` fails closed (`Verdict::Warn` on `Err`); `UpdateGuard` surfaces `Warn`/`Err`; `resolve_install_script` rejects `..`/absolute paths; `SoftwareScreen` hit IDs use `100_000+`/`200_000+` offsets to avoid row collisions. `hayato-cli` re-exports via thin shims.
- **Local Agent Console Crate (`hayato-agent`)**: `rust/crates/hayato-agent` owns `console.rs`, `engine.rs`, `tools.rs`, and `extra_tools.rs` (7.6k lines, zero dependency on `hayato-cli`), bridged to `hayato-cli`'s `hayato-mcp::Server<Desk>`, `calc`, `tz`, `night_light`, `notes`, `dictate`, and `quake` via the narrow `AgentHost` trait (`NoopHost` for tests, `CliAgentHost` in `system/agent_console/mod.rs`). Security invariants: `curl -q` first, trailing-dot/octal/hex/decimal IPv4 SSRF rejection, manual redirect loop with `--resolve` pinning in `run_web_fetch`, canonicalized `resolve_workspace_path` sensitive/system checks (covering `/.aws/`, `/.config/gh/`, `/etc/passwd`), canonicalized `.md`-only `notes_tool read`, `--` separator + control-char stripping on `notify-send` reminders, strict model `slug` validation, `HAYATO_LLM_URL` loopback-only check + exact HTTP status token + error on premature SSE EOF before `[DONE]`, `Drop for AgentConsoleScreen` cleanup of `boot_abort`/`Dictating` child/`wav_path`, and stdin-piped `wl-copy` with error toast.
- **Waybar `custom/sysmon` & static `H_` (`hayato sysmon --bar`)**: Stateless one-shot telemetry renders on `custom/sysmon` (`\uf4bc`, `dim` at rest, `accent` on hover, `.warn`/`.critical` colours at `>= 90%`/`95%` pressure) beside `clock` in `modules-center` (`[LMB]` `btop`, `[RMB]` `ncdu ~`), keeping `$XDG_RUNTIME_DIR/hayato/sysmon.stat` deltas non-blocking; `custom/brand` (`H`, reading colour) and `custom/brand-dot` (`_`, accent) stay static with the `HAYATO // DECK` quick-reference tooltip (`[LMB]` menu, `[RMB]` terminal).
- **Waybar `custom/cassette` progress hairline (`hayato-cassette --bar`)**: Single pill showing `\u{f001}` (`♫ <track>`, `accent`) when playing and `\u{00b7}` (`· <track>`, `dim`) when paused, emitting quantized 5% `p0..p100` classes styled as a `2 px` bottom `linear-gradient` hairline (`accent` playing, `dim` paused) with `[LMB]` open, `[RMB]` play/pause, `[SCR]` next/prev.
- **Live Welcome (`hayato menu welcome --live`) & Setup Assistant (`hayato menu setup`)**: `hayato-welcome` launches `LiveWelcomeScreen` (`system/live_welcome.rs`: `5×8` pixel `Hayato_` + Golden Eagle `tachyonfx` intro, live `t`/`T` 17-theme morph via `Screen::design()`, zero-alloc CPU/RAM HUD, 1-key Mission Dock) on live media and `SetupScreen` (`system/setup/mod.rs`: async post-delegate probing, `default_password_set()` risk check + Cancel-first `ConfirmFinish` guard, `Ctrl+PageDown` gamepad `F23` step cycling, `Software`/`Help` hub delegation, and no Debian Qt5 `retroarch` in `bundles.rs`) on installed systems.
- **`.github/workflows/rust.yml`** runs both `cargo test --workspace --all-targets` and the Python suite.

## Shipped-path & key-list rules
- Shipped files under `uis/sway/files` never name a user home: Sway/swayidle `exec` lines use
  `$HOME` (run through `sh`), `.desktop` `Exec=` names the helper bare (`Exec=hayato-about`,
  `Exec=hayato-view %U`): `Exec` expands neither `~` nor `$HOME` and the spec forbids single
  quotes, while `~/.config/bin` is on every session `PATH` (`profile.d/90-cli-tools.sh`), so a bare
  name works in Hayato's launcher and in gio/xdg-open alike; every entry passes
  `desktop-file-validate`. Theme-rendered files use `~`. `check-desktop.sh`
  fails on any `/home/<user>` literal outside `usr/share/doc/hayato/`.
- `set $mod` exists once, in `/etc/sway/00-logo-key.conf` (outside `config.d/` so `include /etc/sway/config.d/*` never reads it twice; `keys.rs` reads it directly). Key lists in the welcome card and
  README must match `24-keys.conf` (keys view is `Alt+/`; scratchpad is `Alt+minus`).
