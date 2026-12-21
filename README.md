# `hayato-desktop`

Wayland desktop environment, 17-crate Rust UI/CLI workspace, 17-theme engine, notification daemon, music player, GTK4 file manager, streaming/Steam tools, brand assets, and 13-chapter user manual for [Hayato OS](https://github.com/Brunux/Hayato) `0.8.0`.

The brand mark is a pixel-grid golden eagle drawn from `brand/mark-48.txt`, the default theme is **Tokyo Night**, and the promise is **light. fast. fun.** See [brand/README.md](brand/README.md), [rust/README.md](rust/README.md), [uis/sway/README.md](uis/sway/README.md), and [AGENTS.md](AGENTS.md) for the design and verification contracts.

## At a Glance

| Surface | Details |
|---|---|
| Release version | `0.8.0` (from `VERSION`, compiled into shipped binaries) |
| Compositor & bar | `swayfx` + `libscenefx-0.5`, Waybar, `foot --server` / `footclient`, `workstyle` |
| Rust workspace | **17 crates**, **7 shipped binaries** (`hayato`, `hayato-notify`, `hayato-games`, `hayato-cassette` + `hayato-music`, `hayato-filer`, `hayato-streaming`, `hayato-steam`) |
| Theme engine | **17 built-in themes** (including `obsidian`) generating **15 templated surfaces** |
| Software Hub | **22 intents**, **199 catalog apps** (`packages/software/catalog.json`), **33** zero-root `~/.local/bin` `install-*.sh` scripts + 1 shared helper (`github-release-tool.sh`) |
| User manual | **13 chapters** (`uis/sway/files/usr/share/doc/hayato/01`–`13`), rendered in-session via `Alt+Shift+/` |
| Runtime checks | `scripts/check-desktop.sh` with **14 modular check scripts** (`scripts/checks/*.sh`, selectable via `--only <domain>`) |

## Desktop Highlights

- **SwayFX + Waybar + `foot`**: Keyboard-first Wayland session with `Alt` as `$mod`, rounded corners, shadows, cached wallpaper blur for tiled windows, 17 light/dark themes (`hayato theme`), and dual-density TUI rendering (compact keyboard + touch spacing).
- **Hayato Software (`hayato menu software`)**: 22 intent categories covering 199 tools across Debian `arm64` APT packages and 33 zero-root `~/.local/bin` installer scripts (`uis/sway/files/usr/share/hayato/software/installers/`), wrapped in `hayato-software`'s fail-closed `pkg_guard` safety checks.
- **Unified Tabbed Hubs**: `Software`, `Files`, `Capture`, `Share`, `Agents`, and `Help` share consistent tabbed navigation alongside quick launch bindings (`Alt+Space` Menu, `Alt+D` Apps, `Alt+/` Keys, `Alt+O` Settings).
- **Local AI Console & Coding Agents (`Alt+\`` / `Alt+Shift+A`)**: Quake-style drop-down console powered by `hayato-agent` (managed `127.0.0.1` `llama-server`, SSE streaming, hardened tool execution, and `hayato-mcp` bridge) plus launchers for coding CLIs.
- **Modular Standalone Apps**:
  - `hayato-cassette` (`Alt+M`, symlinked as `hayato-music`) — Terminal-native local and Spotify music player backed by `hayato-music-core`.
  - `hayato-filer` (`Alt+Shift+F`) — Lightweight native GTK4 file manager paired with the `hayato menu files` TUI (`Alt+Ctrl+F`, Find tab on `Alt+Ctrl+G`).
  - `hayato-notify` — Theme-aware Wayland layer-shell `org.freedesktop.Notifications` daemon with inline actions (`Alt+,`, `Alt+Shift+,`, `Alt+Ctrl+,`).
  - `hayato-games` — GTK4/WebKitGTK host for HTML games alongside the RetroArch library and `hayato gamepad` mapper (`hayato-games-core`).
  - `hayato-streaming` — DLNA/UPnP TV casting Studio, SSDP discovery, and token-gated LAN media server.
  - `hayato-steam` — Standalone Steam PICS depot lookup, QR sign-in, and CDN downloader extracted from `hayato-cli`.
  - `hayato greeter` — Minimalist login greeter sharing Plymouth's pixel `Hayato _` wordmark.

## Repository Layout

- `rust/` — Cargo workspace (**17 crates**, see [rust/README.md](rust/README.md)):
  - **Core framework & MCP**: `hayato-cli`, `hayato-ui`, `hayato-theme`, `hayato-mcp`
  - **Extracted domain libraries**: `hayato-agent`, `hayato-connect`, `hayato-share`, `hayato-software`
  - **Standalone binaries & shared cores**: `hayato-cassette`, `hayato-music-core`, `hayato-filer`, `hayato-games`, `hayato-games-core`, `hayato-notify`, `hayato-steam`, `hayato-streaming`
  - **Validation tool**: `spike-sixel`
- `packages/` — Curated manifests (`software/catalog.json`, `tools.list`, `games.list`)
- `uis/sway/` — SwayFX configuration (`etc/sway/`), Waybar panels, `foot` config, `~/.local/bin` software installers, Plymouth splash, icons, wallpapers, and the 13-chapter user manual (`files/usr/share/doc/hayato/01`–`13`). See [uis/sway/README.md](uis/sway/README.md).
- `compositors/swayfx/` & `tools/` — Build recipes and pins for `swayfx`, `editxr`, `fbneo`, `mupen64plus-next`, `opencode`, `retroarch`, and `workstyle`.
- `brand/` — Master grid (`mark-48.txt`), generated SVGs/PNGs, brand guidelines ([brand/README.md](brand/README.md)), and wallpaper provenance ([brand/wallpapers.md](brand/wallpapers.md)).
- `scripts/` — Packaging (`build-hayato.sh`, `stage-desktop.sh`, `build-swayfx.sh`, `build-workstyle.sh`, emulator builders), asset generators (`make-brand.sh`, `make-brand.py`, `make-icons.sh`, `make-glyphs.sh`, `make-emojis.sh`, `make-theme.sh`, `make-plymouth.py`, `make-screensaver.py`, `fetch-wallpapers.py`, `make-new-wallpapers.py`, `generate-wallpaper-thumbnails.py`), Python unit tests (`scripts/tests/`), E2E harness (`e2e-desktop.py`), and modular runtime checks (`check-desktop.sh` + `scripts/checks/*.sh`).

## Build, Package & Verify

On 8-core ARM64 build hosts, pin Cargo jobs to the big cores (`taskset -c 4-7`); use `-j 1` on 4 GB RAM hosts.

```sh
# Format, lint, and test
taskset -c 4-7 cargo fmt --manifest-path rust/Cargo.toml --all -- --check
taskset -c 4-7 cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -j 4 -- -D warnings
taskset -c 4-7 cargo test --manifest-path rust/Cargo.toml --workspace --locked -j 4

# Fast local release-like iteration (no LTO, parallel codegen, incremental)
taskset -c 4-7 cargo build --profile quick --locked --manifest-path rust/Cargo.toml -j 4

# Python generator tests & shell lint
python3 -m unittest discover -s scripts/tests -p 'test_*.py'
shellcheck -S warning scripts/*.sh scripts/checks/*.sh uis/sway/files/usr/share/hayato/software/installers/*.sh

# Release build & .deb packaging (override BUILD_ROOT / SKIP_CARGO_BUILD for isolated runs)
taskset -c 4-7 cargo build --release --locked --manifest-path rust/Cargo.toml -j 4
BUILD_ROOT=/tmp/hayato-deb SKIP_CARGO_BUILD=yes ./scripts/build-hayato.sh
```

> [!TIP]
> `scripts/build-hayato.sh` uses `[profile.release]` (`opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = "symbols"`) for shipped images and `.deb` packages. Use `--profile quick` only for local edit-compile-test cycles.

### Modular Runtime Checks

`scripts/check-desktop.sh` runs all 14 check modules in `scripts/checks/` (installed to `/usr/libexec/hayato/check/desktop.d/` inside the `hayato` `.deb`) and accepts `--summary` or repeatable `--only <domain>` filters:

```sh
# Run the full desktop witness suite
./scripts/check-desktop.sh

# Run selected domains only
./scripts/check-desktop.sh --only framework --only theme
./scripts/check-desktop.sh --only=brand,fonts
```

Available domains: `session-core`, `session-bar`, `session-tools`, `session-capture`, `session-apps`, `framework`, `games`, `theme`, `mcp`, `brand`, `fonts`, `display-audio`, `admin`, `audio`.
