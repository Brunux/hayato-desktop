# `hayato-desktop`

Wayland desktop environment, multi-call Rust UI/CLI suite, 17-theme engine, notifications,
boot greeter, music player, GTK4 file manager, and bundled user manual for
[Hayato](https://github.com/Brunux/Hayato).

The brand is a golden eagle on a pixel grid, the default theme is **Tokyo Night**, and the promise is
**light. fast. fun.** `brand/mark-48.txt` is the single source for the mark: `scripts/make-brand.sh`
samples it into the 16/24/48 px icons, wallpapers, social card, fastfetch wordmark, and Plymouth/greeter
pixel art. See [`brand/README.md`](brand/README.md) and [`AGENTS.md`](AGENTS.md) for the design contracts.

## Desktop Highlights

- **SwayFX + Waybar + `foot`**: Keyboard-first Wayland session with 17 light/dark themes (`hayato theme`), dual-density rendering (compact keyboard + tablet touch spacing), and low idle RAM.
- **Hayato Software (`hayato menu software`)**: 22 curated intent sections with **190+ tools** across Debian Forky `arm64` APT packages and **33 zero-root `~/.local/bin` installer scripts** (`uis/sway/files/usr/share/hayato/software/installers/`, SHA-256 verified when published upstream), wrapped in `pkg_guard` kernel/boot safety checks.
- **Unified Tabbed Hubs**: `Software`, `Files`, `Capture`, `Share`, `Agents`, and `Help` all share consistent `Ctrl+1..N`, `Ctrl+Tab` / `Ctrl+Shift+Tab`, and `Ctrl+PgDn` / `Ctrl+PgUp` wraparound navigation (plus plain `Tab` / `Shift+Tab` in `Software` and `Agents`).
- **AI Harness & Agents (`` Alt+` `` / `Alt+Shift+A`)**: Quake-style local AI console (`agent_console`) with web search/fetch, zero-idle-cost OS tools, and MCP integration, plus launchers for Claude Code, Codex, OpenCode, Gemini CLI, and GitHub Copilot.
- **Standalone Apps**:
  - `hayato-cassette` (`Alt+M`) — Local + Spotify Connect music player with modular setup wizard (`--setup`).
  - `hayato-filer` (`Alt+Shift+F`) — Lightweight native GTK4 file manager paired with the `hayato-files` TUI hub.
  - `hayato-notify` — Theme-aware `org.freedesktop.Notifications` daemon with inline actions and recording suppression.
  - `hayato-games` — GTK4/WebKitGTK host for HTML games alongside the RetroArch library (`hayato menu games`) and `hayato gamepad` controller mapper.
  - `hayato greeter` — Minimalist Sway + `foot` login greeter sharing Plymouth's pixel-hacker `Hayato _` wordmark.

## Repository Layout

- `rust/crates/` — Cargo workspace (11 crates):
  - `hayato-cli` — Multi-call `hayato` binary (root menu, Software, Files, Settings, Capture/Studio, Share/Connect, Agents/AI Console, Installer, Greeter, Help, Games library, Gamepad daemon)
  - `hayato-ui` — Shared Ratatui app shell, widgets (`ListState`, `Input`, `Confirm`, `ActionStrip`, `TaskView`), privilege gate, Nerd Font glyph table, contrast floors
  - `hayato-theme` — 17 built-in palettes and template renderer for Sway, Waybar, `foot`, `kitty`, GTK, and notifications
  - `hayato-cassette` & `hayato-music-core` — Music player UI, modular backend setup traits (`Spotify`, `Local`), and playback core
  - `hayato-filer` — Native GTK4 file manager
  - `hayato-notify` — Wayland layer-shell notification daemon
  - `hayato-games` & `hayato-games-core` — HTML game host and ROM/HTML library scanner
  - `hayato-mcp` — Model Context Protocol server exposing session tools
  - `spike-sixel` — Sixel image rendering spike/tool
- `packages/` — Curated manifests (`software/catalog.json`, `tools.list`, `games.list`)
- `uis/sway/` — SwayFX configs (`etc/sway/`), Waybar panels, software `~/.local/bin` installers, Plymouth theme, icons, and the 12-chapter user manual (`files/usr/share/doc/hayato/01`–`12`)
- `compositors/swayfx/` & `tools/` — Pinned SwayFX, SceneFX, Workstyle, OpenCode, RetroArch, FBNeo, and Mupen64Plus-Next build versions and hashes
- `brand/` — Master artwork and generated brand assets
- `scripts/` — Build & `.deb` packaging (`build-hayato.sh`, `stage-desktop.sh`), asset generators (`make-glyphs.sh`, `make-icons.sh`, `make-brand.sh`, `make-theme.sh`, `make-plymouth.py`, `make-screensaver.py`), Python tests (`scripts/tests/`), and runtime health witness (`check-desktop.sh`)

## Build, Package & Verify

```sh
# Format, lint, and test (pin to big cores 4-7 on 8-core ARM64; use -j 1 on 4 GB RAM hosts)
taskset -c 4-7 cargo fmt --manifest-path rust/Cargo.toml --all -- --check
taskset -c 4-7 cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -j 1 -- -D warnings
taskset -c 4-7 cargo test --manifest-path rust/Cargo.toml --workspace --locked -j 1

# Python generator tests & shell lint
python3 -m unittest discover -s scripts/tests -p 'test_*.py'
shellcheck -S error scripts/*.sh uis/sway/files/usr/share/hayato/software/installers/*.sh

# Build release binaries and pack hayato_*.deb (override BUILD_ROOT for isolated staging)
taskset -c 4-7 cargo build --release --locked --manifest-path rust/Cargo.toml -j 1
BUILD_ROOT=/tmp/hayato-deb SKIP_CARGO_BUILD=yes ./scripts/build-hayato.sh

# Run live desktop witnesses on a Hayato machine
./scripts/check-desktop.sh
```
