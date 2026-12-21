# `desktop/rust/` — Hayato Rust Workspace

Cargo workspace (`resolver = "2"`) housing all **18 crates** behind the Hayato OS `0.8.0` desktop session, standalone apps, domain libraries, MCP server, and rendering spike.

`scripts/build-hayato.sh` builds the workspace in release mode, checks each versioned binary against `VERSION`, installs the 8 shipped binaries into `/usr/bin/`, creates the `hayato-music` symlink and `hayato --symlinks` multi-call links, and packs the `hayato_*.deb` package.

## Workspace Crates (18)

| Crate | Kind | Role |
|---|---|---|
| `hayato-agent` | lib | Local-model Agent Console: managed `127.0.0.1` `llama-server`, SSE streaming, hardened tool execution, and MCP host bridge |
| `hayato-cassette` | bin | Terminal-native local and Spotify cyberdeck music player (`hayato-cassette`, symlinked as `hayato-music`) |
| `hayato-cli` | bin | Multi-call `hayato` session binary (menu, hubs, settings, capture, share, agents, greeter, installer, gamepad, MCP host) |
| `hayato-connect` | lib | Zero-daemon encrypted phone-to-computer workspace (TLS/WSS + KDE Connect v7/v8) |
| `hayato-filer` | bin | Minimalistic native Rust GTK4 file browser (`hayato-filer`) |
| `hayato-games` | bin | GTK4 + WebKitGTK host for Hayato HTML games (`hayato-games`) |
| `hayato-games-core` | lib | Shared game scan, model, paths, platform, and launch rules for the TUI library and GTK host |
| `hayato-mcp` | lib | Model Context Protocol (MCP) server, tool manifest, and schema validator |
| `hayato-music-core` | lib | Audio engine, DSP spectrum/beat analyzer, library indexer, lyrics, MPRIS2, setup, and Spotify backend |
| `hayato-notify` | bin | Wayland layer-shell `org.freedesktop.Notifications` daemon (`hayato-notify`) |
| `hayato-share` | lib | Shared LAN HTTP share server, LocalSend v2 discovery/push, and `SharePayload` types |
| `hayato-software` | lib | Software Hub catalog, APT manager, fail-closed `pkg_guard` safety gate, and disk cleanup |
| `hayato-steam` | bin | Standalone Steam downloader: PICS depot lookup, QR sign-in, and CDN downloads (`hayato-steam`) |
| `hayato-streaming` | bin + lib | DLNA/UPnP TV casting Studio: SSDP discovery, SOAP controls, byte-range LAN HTTP server, and `ffmpeg` fallback (`hayato-streaming`) |
| `hayato-theme` | lib | 17 built-in palettes, 15 templated desktop surfaces, contrast checks, wallpaper management, atomic writes, and XDG paths |
| `hayato-torrent` | bin | Standalone sequential torrent/magnet streaming helper powered by `librqbit` v9 (pure Rust, zero seeding, token-gated `127.0.0.1:0` HTTP `Range` stream) |
| `hayato-ui` | lib | Shared Ratatui shell, design tokens, widgets, Nerd Font glyph table, privilege gate, terminal restore, and launcher helpers |
| `spike-sixel` | bin | Validation spike proving `foot` + `ratatui-image` sixel rendering (not shipped) |

## Shipped Binaries

`scripts/build-hayato.sh` defines the single source of truth for packaged executables:

| Binary | Package check | Notes |
|---|---|---|
| `hayato` | `--version` matches `VERSION` | Multi-call binary; `hayato --symlinks` populates `~/.config/bin/` / `/usr/bin/` aliases |
| `hayato-notify` | executable presence | Resident Wayland layer-shell notification daemon started by `20-notifications.conf` |
| `hayato-games` | `--version` matches `VERSION` | Ships alongside `crates/hayato-games/data/` in `/usr/share/hayato/games/` |
| `hayato-cassette` | `--version` matches `VERSION` | Also symlinked at `/usr/bin/hayato-music` |
| `hayato-filer` | `--version` matches `VERSION` | Native GTK4 file manager bound to `Alt+Shift+F` |
| `hayato-streaming` | `--version` matches `VERSION` | DLNA/UPnP casting Studio CLI & TUI |
| `hayato-torrent` | `--version` matches `VERSION` | Sequential torrent/magnet streaming helper (`librqbit` v9) used by `hayato-streaming` |
| `hayato-steam` | `--version` matches `VERSION` | Standalone Steam downloader extracted from `hayato-cli` |

## Core Framework Crates

### `hayato-cli` — multi-call session binary

Owns `argv[0]` / subcommand dispatch (`command`, `host`, `paths`, `term`, `version`), root menu and hub views (`menu`, `files`, `system`, `installer`, `greeter`, `gamepad`, `padmap`, `ask`, `notify`, `task_cmd`, `theme`, `tools`), and the `hayato mcp` host adapter (`mcp.rs`). Extracting domain logic into library and binary crates keeps `hayato-cli` free of heavy dependencies such as `tungstenite`, `steamroom`, `steamroom-client`, `tokio`, and `prost-build`.

### `hayato-ui` — design system, shell & helpers

Provides the shared window shell and primitives so surfaces never touch `ratatui::Frame` directly (enforced by `scripts/checks/framework.sh`):

- **Shell & tokens**: `app` (`App`, `BodyCtx`, `Screen`, `EmptyScreen`, `FailureScreen`, `Outcome`), `design` (`Border`, `ColorRole`, `Density`, `Design`, `Space`, `TextStyle`), `card`, `glyphs`, `pictures` (optional `ratatui-image` feature).
- **Widgets**: `widgets` (`ListState`, `Row`, `Header`, `KeyHint`, `Input`, `Confirm`, `ActionStrip`, `LogPane`, `QrCode`, `split_panes`, `wrap_lines`, `wrap_words`, signal bars, gauges, scrollbars, and progress).
- **Terminal & process helpers**:
  - `hayato_ui::term` — terminal session lifecycle (`active`, `Session::enter`, `restore`)
  - `hayato_ui::launch` — executable lookup and process helpers (`is_executable_file`, `sibling_or_path`, `exec_tool`, `have_cmd`, `out`, `checked`, `missing`, `spawn_detached_argv`, `should_spawn_foot`, `spawn_foot`)
  - `hayato_ui::privileged` — unified privilege gate wrappers (`probe`, `classify`, `verify`, `verify_in`, `run_cached`, `ensure`, `gated`, `run`, `start_task`, `refused_task`) paired with `privilege` (`PrivGate`, `PrivRequest`, `Secret`, `Verdict`)
  - `reap`, `recording`, `runtime`, `task` (`Task`, `TaskView`, `Step`).

### `hayato-theme` — 17-theme engine

Owns the 17 compiled-in palettes (`builtin`: `tokyo-night` default, `solarized`, `catppuccin`, `rose-pine`, `nord`, `gruvbox`, `everforest`, `kanagawa`, `dracula`, `one-dark`, `hackerman`, `lumon`, `matte-black`, `obsidian`, `omacon`, `catppuccin-latte`, `flexoki-light`) and renders **15 templated surfaces** (`SURFACES` in `store.rs`): `foot`, `waybar`, `mako`, `starship`, `btop`, `lazygit`, `nvim`, `fzf`, `swaylock`, `sway` (`~/.config/sway/config.d/35-theme.conf`), `greeter`, `gtk3`, `gtk4`, `games`, and `filer`.

Key shared utilities:

- `hayato_theme::store::write_atomic_mode` — atomic file write enforcing explicit Unix permissions on both creation and overwrite (plus `write_atomic_bytes_mode`).
- `hayato_theme::xdg::Paths` — XDG directory resolution (`resolve`, `from_process`, `ensure`).
- `contrast`, `render`, `theme` (`Theme`, `Roles`, `Motion`, `Hex`), and `wallpaper` (generation, thumbnails, lookup).

### `hayato-mcp` — desktop MCP server

Protocol framing (`server`), tool registry (`manifest`), and input validator (`schema`) used by `hayato mcp` and bridged into the local Agent Console via `hayato-agent`.

## Extracted Domain Crates

### `hayato-streaming` — DLNA/UPnP TV casting

Standalone binary and library (`cast`, `cli`, `http`, `media`, `pick`, `screen`, `server`, `session`, `ssdp`, `store`, `sub_ui`, `subtitles`, `upnp`, `xml`). Discovers MediaRenderers over SSDP, drives AVTransport/RenderingControl via SOAP, serves media through an ephemeral token-gated LAN HTTP server with byte ranges, and falls back to `ffmpeg` remux/transcode with `-progress` parsing. Teardown stops the TV, closes the listener, and reaps `ffmpeg` with no resident daemon.

### `hayato-steam` — Steam game downloads

Standalone binary (`parse`, `store`, `worker`) extracted from `hayato-cli` for PICS depot lookup, QR sign-in, and CDN downloads. Keeps `steamroom`, `steamroom-client`, `tokio`, and `prost-build` out of `hayato-cli`.

### `hayato-share` — LAN share server & LocalSend v2

Shared library owning `payload` (`SharePayload`), `localsend` (LocalSend v2 discovery/push with HTTPS certificate-fingerprint pinning), and `server` (token-gated LAN HTTP server helpers reused by `hayato-connect` and `hayato-cli`).

### `hayato-connect` — encrypted phone-to-computer workspace

Library crate owning the zero-daemon TLS/WSS and KDE Connect v7/v8 workspace (`alerts`, `camera`, `crypto`, `kdeconnect`, `media`, `screen`, `server`, `sync`, `trust`). Depends on `hayato-share`, `hayato-ui`, and `hayato-theme`, keeping `tungstenite` out of `hayato-cli`.

### `hayato-software` — Software Hub, `pkg_guard` & cleanup

Library crate owning `software` (`apt`, `catalog`, `meta_cache`), `pkg`, `pkg_guard` (fail-closed simulation, `Purg` and `:arch` protection, `--` argument separators), and `clean` (disk cleanup).

### `hayato-agent` — local-model Agent Console

Library crate owning `engine` (managed `127.0.0.1` `llama-server` + SSE streaming), `tools` / `extra_tools` (SSRF- and symlink-hardened tool execution), and `console` (`AgentConsoleScreen`), bridged to `hayato-cli`'s `hayato-mcp::Server` and desktop helpers.

## Media, Files, Notifications & Games Crates

- **`hayato-music-core`** — Playback `engine`, `dsp` spectrum/beat analyzer, `library` indexer, `lyrics`, `mpris`, `providers`, `connect`, modular `setup` flows, and `spotify` backend.
- **`hayato-cassette`** — Terminal-native music player UI (`screen`, `art`, `sway_ipc`, `wizard`).
- **`hayato-filer`** — Lightweight GTK4 file manager (`fs`, `ui`, `prefs`, `state`, `theme`, `tools`).
- **`hayato-notify`** — Wayland layer-shell notification daemon (`dbus`, `wayland`, `render`, `font`, `config`, `control`, `history`, `model`).
- **`hayato-games-core`** — Shared `library` scanner, `launch` rules, `paths`, and `platform` definitions.
- **`hayato-games`** — GTK4 + WebKitGTK HTML game runner (`app`, `scheme`, `serve`, `host.js`).

## `spike-sixel` — Validation Tool

Not shipped in the `.deb`. Validates that `foot` renders sixel images through `ratatui-image` (`default-features = false`, `features = ["crossterm"]` to avoid pulling `libchafa-dev`). Similarly, `hayato-cli` enables only `image`'s `png` feature to keep compile time and binary size minimal.

```sh
cargo build --profile quick --bin spike-sixel --manifest-path Cargo.toml
foot --app-id=spike-sixel --window-size-pixels=1100x650 \
  -e target/quick/spike-sixel \
     ../uis/sway/files/usr/share/icons/Hayato/48x48/apps/hayato.png \
     ../uis/sway/files/home/Pictures/Wallpapers/hayato.png
```

## Build Profiles & Verification

`Cargo.toml` defines two optimized profiles:

| Profile | Settings | Intended use |
|---|---|---|
| `[profile.release]` | `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = "symbols"` | Shipped CI images and `hayato_*.deb` packages |
| `[profile.quick]` | Inherits `release`, `opt-level = 2`, `lto = false`, `codegen-units = 4`, `incremental = true` | Fast local release-like iteration |

```sh
# From desktop/ (pin to big cores 4-7 on 8-core ARM64 hosts)
taskset -c 4-7 cargo fmt --manifest-path rust/Cargo.toml --all -- --check
taskset -c 4-7 cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -j 4 -- -D warnings
taskset -c 4-7 cargo test --manifest-path rust/Cargo.toml --workspace --locked -j 4

# Fast local binary iteration
taskset -c 4-7 cargo build --profile quick --locked --manifest-path rust/Cargo.toml -j 4

# Run framework checks after packaging or installing
./scripts/check-desktop.sh --only framework --only theme
```

Dependencies are pinned in `Cargo.lock`, which is committed for reproducible release builds.
