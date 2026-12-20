# rust/

The Rust side of Hayato: the workspace that `docs/plan-ui.md` grows into the session UI
framework (`hayato-ui`, `hayato-theme`, `hayato` multi-call binary, `hayato mcp`).

It holds the workspace's 17 crates (`hayato-cli`, `hayato-ui`, `hayato-theme`,
`hayato-mcp`, `hayato-notify`, `hayato-filer`, `hayato-games-core`,
`hayato-games`, `hayato-music-core`, `hayato-cassette`, `hayato-streaming`,
`hayato-steam`, `hayato-share`, `hayato-connect`, `hayato-software`,
`hayato-agent`, and `spike-sixel`).
The framework is built by `scripts/build-hayato.sh` and installed by
`scripts/install-hayato.sh`; `hayato` reports the repository's `VERSION`
(compiled in), which is what `check-system.sh` compares with the image record.

## `crates/hayato-cli` - the binary

`hayato`, the session's multi-call binary (`specs/001-core.md`): the command
table, the `argv[0]`/words dispatch, the host (`foot` window or this terminal),
the terminal restore and the two states spec 001 draws. `cargo test -p
hayato-cli` runs the unit tests and `tests/cli.rs`, which drives the real binary
in a pty.

## `crates/hayato-ui` - the widgets

The frame's building blocks; spec 001 ships the empty state and the error card,
spec 002 (`specs/002-design-system.md`) grows the design system here.

## `crates/hayato-theme` - the palette

The colour roles a surface asks for (`Palette`, `Rgb`), Tokyo Night today.
Spec 004 turns it into the engine that owns `theme.toml` and the generated
palette files.

## `crates/hayato-streaming` - DLNA/UPnP TV casting

`hayato streaming` / `hayato-streaming` (spec 028): the Studio screen, SSDP
discovery of MediaRenderers, AVTransport/RenderingControl SOAP controls, an
ephemeral token-gated LAN HTTP server with byte ranges, and an `ffmpeg`
remux/transcode fallback with `-progress` parsing. The TV is the transport
authority and the single teardown path stops the TV, closes the listener and
reaps `ffmpeg` (no daemon).

## `crates/hayato-steam` - Steam game downloads

Standalone `hayato-steam` binary extracted from `hayato-cli` (removes
`steamroom`, `steamroom-client`, `tokio`, and `prost-build` from `hayato-cli`).

## `crates/hayato-share` - LAN share server & LocalSend v2

Shared library crate owning `SharePayload`, LocalSend v2 discovery/push with
HTTPS certificate-fingerprint pinning (`--pinnedpubkey`), and the token-gated
LAN HTTP server helpers reused by `hayato-connect` and `hayato-cli`.

## `crates/hayato-connect` - encrypted phone-to-computer workspace

Library crate owning the zero-daemon TLS/WSS + KDE Connect v7/v8 workspace
(`TrustStore`, `ConnectServer`, `KdeService`, folder sync, alerts, camera,
media, and `ConnectScreen`). Depends on `hayato-share`, `hayato-ui`, and
`hayato-theme` (keeps `tungstenite` out of `hayato-cli`).

## `crates/hayato-software` - Software Hub, `pkg_guard`, and cleanup

Library crate owning `software/{apt,catalog,meta_cache,mod}.rs`, `pkg.rs`,
`pkg_guard.rs` (fail-closed simulation, `Purg` + `:arch` protection, `--`
separators), and `clean.rs`.

## `crates/hayato-agent` - local-model Agent Console

Library crate owning managed `127.0.0.1` `llama-server`, SSE streaming, SSRF- and
symlink-hardened tool execution, and `AgentConsoleScreen`, bridged to
`hayato-cli`'s `hayato-mcp::Server<Desk>` and desktop helpers via `AgentHost`.

## `crates/spike-sixel`

The only technical risk of the UI plan, validated first: foot renders sixels natively, and
`ratatui-image` can draw the theme's PNGs and document pictures through them. The spike draws
the 48 px Hayato mark and a screenshot in one full-screen frame, prints the protocol the
terminal answered, and leaves its measurements behind.

```sh
cargo build --release
# in a real foot on the device:
foot --app-id=spike-sixel --window-size-pixels=1100x650 \
  -e rust/target/release/spike-sixel \
     uis/sway/files/usr/share/icons/Hayato/48x48/apps/hayato.png \
     docs/screenshots/hayato-r1-sway.png
```

It writes `/tmp/opencode/spike-drawn` when a frame is on screen (protocol, cell size,
terminal size, draw time), appends every event to `/tmp/opencode/spike-events`, and exits on
a key or after 30 s.

What it established (device: Hayato, foot 1.28, release build, 150x45 cells):

- `Picker::from_query_stdio()` gets `ProtocolType::Sixel` and a 9x20 cell.
- A 1366x912 picture fills the pane at full size; the first frame costs **169 ms**
  (resize + quantize + sixel encode), every later repaint of the same frame **1-2 ms**
  (the encoded protocol is an unchanged cell, so ratatui's diff sends nothing).
- The fixed `Image` widget **draws nothing** when the protocol does not fit the area; use
  `StatefulImage` with `new_resize_protocol` instead. `Resize::Fit` only shrinks — a hero
  that must fill its card needs `Resize::Scale`.
- `ratatui-image`'s default features pull `libchafa-dev` through `chafa-dyn`; sixel does not
  need it, so the dependency is declared with `default-features = false` and
  `features = ["crossterm"]`. The build host stays free of chafa.
- The `image` crate is declared with `png` + `jpeg` only: its default features are every codec
  it has (AVIF, EXR, TIFF, WebP, GIF, QOI, …), measured at +98 s of build and +1.4 MB of binary
  for formats nothing here opens (`docs/optimization.md` §13). A codec is opt-in.

## Building

`cargo build` in this directory builds the whole workspace. `target/` is ignored; build
scripts that ship binaries set `CARGO_TARGET_DIR` under `$WORK_DIR`
(`$HOME/.cache/debian-aarch64`) like every other build artifact in this repository.

Versions are pinned in `Cargo.lock` (committed: this workspace will ship binaries).
