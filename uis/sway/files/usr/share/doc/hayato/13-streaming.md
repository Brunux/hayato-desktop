# Streaming (`hayato-streaming`)

Cast a local video, URL, `.torrent`, or `magnet:` link to a DLNA/UPnP TV on the same Wi-Fi **or** play it locally on **`This device`** (`mpv`) with live subtitle hot-reload — zero background daemon required.

## At a glance

| Entry | Command | Purpose |
|---|---|---|
| **Studio window** | `hayato streaming` or `hayato-streaming` | Pick a TV or `This device` (`mpv`), choose a file/URL/torrent, manage subtitles, and control playback |
| **Prefill a file** | `hayato streaming --file clip.mkv` | Open Studio with `clip.mkv` ready to play or cast |
| **From Files** | `Tab` on any video → **Cast to TV…** | Launch directly from [Files](10-files.md) |
| **Headless CLI** | `hayato streaming <subcommand>` | Script discovery, playback (`--tv local` for `mpv`), seeking, volume, and mute |
| **Self-test / Info** | `hayato-streaming --self-test` / `--version` / `--help` | Run smoke checks or inspect CLI usage |

## Finding an output & choosing a source

The window opens in **Discovering**, sending a 3-second SSDP scan while showing the left **`Outputs · N TVs`** rail with **`This device`** (`mpv · local display`) pinned at the bottom under a **`Local`** divider. On cold start (`last_tv` unset), a discovered TV is selected first; if no TV answers and `mpv` is installed, **`This device`** is auto-selected so you never hit a dead end. Press **`Ctrl+R`** to rescan, **`↑`/`↓`** to choose, and **`Enter`** to move to **Source**.

If no TV answers and `mpv` is missing, confirm the TV is awake on the same Wi-Fi and allows mobile connections (on LG webOS: *Connection → TV On With Mobile / Mobile Connection Management*), or press **`Ctrl+I`** to install `mpv`.

## Local playback (`This device` via `mpv`)

- **Native codecs & floating window**: plain local files and `http(s)` URLs launch `mpv` directly (no `ffprobe`, `ffmpeg`, or LAN HTTP listener; the URL proxy toggle is hidden). `mpv` opens with `--wayland-app-id=hayato-mpv` as a **floating centered window** (`inhibit_idle visible`) so the TUI split stays intact; press `f` inside `mpv` to fullscreen.
- **Torrents on `This device`**: `.torrent` files and `magnet:` links use a **loopback-only** (`127.0.0.1:0`) token-gated `MediaServer` protected by `aria2c`'s `piece_waiter` — no LAN port is opened.
- **Live subtitle hot-reload**: Hayato passes `--sub-auto=no` so the **Subtitles** card is the single source of truth (no duplicate tracks). Switching tracks or shifting timing (`[`/`]`, `{`/`}`, `0`) updates `mpv` live over a private `0600` JSON IPC socket (`sub-add`/`sub-remove`/`sub-delay`) with **zero video restart**.
- **Volume**: local volume is left to your device controls (no duplicate volume bar in the TUI when playing on `This device`).
- **Clean exit**: closing `mpv` directly (EOF, `q`, or window close) tears down `aria2c` and deletes torrent temp data, returning to **Source**. Closing `hayato-streaming` cleanly quits and reaps `mpv` as well.
- **Closing the laptop lid while casting**: toggle the Waybar **coffee cup** (`custom/awake`) **on** before closing the lid so the laptop stays awake on Wi-Fi — closing the lid locks the screen and turns off the display instead of suspending.

In **Source**, toggle between **File** and **URL** (`Tab` or click):

- **File mode**: type a path, pick recent files (`1`–`5`), or press **`Ctrl+O`** to open the built-in file picker (`^H` toggles dotfiles, type to filter, `Backspace` moves up, `Enter` casts, `Esc` returns). Local **`.torrent`** files are auto-detected (and shown in recents and `^O`). **Source** is split horizontally into the upper input card and a lower **Recent videos** card (stays visible in URL mode with zero layout jump). Press **`↓`** to focus **Recent videos**, **`Enter`** to cast, **`Del`** (or click **`[×]`**) to remove an entry from history **only** (files on disk are never deleted), **`Ctrl+Z`** / **`u`** to undo the last removal, and **`Esc`** to return to input. `ffprobe` automatically picks direct serve, MPEG-TS remux (`-c:v copy` with audio-to-AAC, restricted to H.264/HEVC/MPEG-2 and validated against both container format and extension), or H.264 High@4.1 + AAC transcode (used for XviD/MPEG-4, VP8/9, AV1 in non-direct containers like `.avi`, with `-fflags +genpts` and `-mpegts_flags +resend_headers`) over an ephemeral LAN HTTP server with a random one-session token and byte-range seeking. Stream startup verifies the first media byte before sending `200 OK` (`502 Bad Gateway` on immediate `ffmpeg` failure).
- **URL mode**: hands plain `http(s)` links directly to the TV. Press **`Ctrl+P`** (or `p` when empty) to toggle **Play through this laptop (proxy)** when the TV cannot reach or decode the URL (fetches locally via `ffmpeg` and relays MPEG-TS with `-protocol_whitelist http,https,tcp,tls,crypto` and `-rw_timeout`). **`magnet:`** links are auto-detected (pasting a magnet link or `.torrent` path anywhere in **Source** switches mode automatically), hide the proxy toggle, and redact trackers/passkeys from UI display and logs (raw magnet URIs are never saved to `streaming.json`).

## Torrents & magnet links (`hayato-torrent` / `librqbit`)

Casting a local `.torrent` file or `magnet:` link prefers the standalone **`hayato-torrent`** helper powered by **`librqbit` v9** (pure Rust, zero seeding, persistent DHT in `~/.cache/hayato/rqbit-dht`, JSON lines over stdin/stdout so raw magnet URIs never appear in `argv`), and falls back gracefully to `aria2c` if `hayato-torrent` is absent:

- **True sequential streaming & instant seeking**: `hayato-torrent` exposes a single token-gated `127.0.0.1:0` HTTP `Range` stream backed directly by `librqbit`'s sequential `FileStream`. Scrubbing cancels stale reads and immediately prioritizes pieces around the seek target. On **`This device` (`mpv`)**, `mpv` reads that loopback URL directly; on DLNA TVs, `ffmpeg` remuxes/transcodes straight from the blocking sequential stream (no sparse-hole reads).
- **Single vs. multi-file**: single-video torrents (including packs with one main video plus a small `<10%` sample/trailer) start automatically. Multi-file torrents open an in-window **Select video** picker showing sizes and bundled `.srt`/`.vtt` subtitle counts (`s` toggles samples/extras when filter is empty, type to filter, `Enter` plays/casts, `Esc` cancels).
- **Subtitles for magnets & torrents**: bundled `.srt`/`.vtt` files inside the torrent appear automatically in the **Subtitles** card, pressing **`o`** auto-populates the cleaned movie title with full release scoring, and downloaded subtitles are persisted under `~/.cache/hayato/subtitles/` (`0700`/`0600`) so they survive temp torrent cleanup and keep per-movie `USED`/`TRIED`/`BAD` history.
- **Auto-cleanup**: session data lives under `~/.cache/hayato/torrents/` (`0700`) and is **automatically deleted** when playback stops, fails, cancels, times out, or closes (including stdin EOF or `SIGTERM`).
- **Missing backend**: if neither `hayato-torrent` nor `aria2c` is installed, opens **Failed** with **`Ctrl+I`** (opens Software hub to install `aria2`).

Press **`x`** or **`Esc`** while **Casting** to cancel immediately back to **Source**. **Failed** supports **`↑`/`↓`** (or `j`/`k`) + **`Enter`** to choose **Retry**, **Change source**, or **Choose another TV** alongside direct shortcuts (`s`/`Esc`, `t`, and `?`). On `UPnP 701` ("TV busy / transition not available"), Hayato automatically sends a quick `Stop` and retries the push once before reporting failure.

## Live `Playing` split & controls

**Now playing** is split horizontally into the upper transport card (cached cinema poster monogram on wide windows, live status, progress scrubber, volume, and controls) and a lower **Subtitles** card (52/48 track list + cue preview + timing/search controls on wide windows, stacked on compact windows). Press **`↑`/`↓`** (or **`Tab`**) to focus the lower **Subtitles** card and **`Enter`** to apply a track; **`Esc`** unwinds **Subtitles → Controls → close**. All playback and subtitle-sync keys work from either pane. The TV is polled once per second so position, duration, volume, and mute stay authoritative. For live remux/transcode MPEG-TS streams where a TV (such as LG webOS) reports `00:00:00` while playing, Hayato pairs the probed duration with a pause-aware elapsed-time fallback that yields automatically if the TV reports a non-zero position.

| Key | Action |
|---|---|
| `Space` | Play / Pause |
| `←` / `→` | Seek −10 s / +10 s (or click anywhere along the progress scrubber bar) |
| `↑` / `↓` / `Tab` | Focus **Subtitles** card / navigate track list (`↑` at row 0 returns to **Now playing**; `Enter` applies) |
| `s` | Open full-pane **Subtitles** view |
| `o` | Jump directly to **SubtitleSearch** (or Setup Wizard if unconfigured) |
| `w` | Open subtitle **Setup Wizard** |
| `d` | Disable subtitles |
| `[` / `]` | Shift subtitle timing −0.5 s / +0.5 s |
| `{` / `}` | Shift subtitle timing −2.0 s / +2.0 s |
| `0` | Reset subtitle timing offset to `+0.0 s` |
| `f` | Cycle subtitle FPS drift fix (`Normal`, `23.976→25`, `25→23.976`) |
| `+` / `-` | Volume ±5% (also clickable inline `−` / `+` controls on the **Volume** row) |
| `m` | Mute / unmute toggle (clickable `[m] mute` badge on the **Volume** row) |
| `x` | Stop and return to **Source** |
| `t` | Stop and return to TV list |
| `Ctrl+R` | Poll TV state now |
| `?` | Toggle key help overlay |
| `Esc` | Close window and stop TV |

## Subtitles, search & history

Press **`s`** while playing to open **Subtitles**:

- **Local first**: sidecar `.srt`/`.vtt` files beside the movie load with zero network (`.vtt` converts to `.srt`; Windows-1252/BOM normalizes to UTF-8). Embedded text tracks extract via `ffprobe`; image tracks (`PGS`/`VOBSUB`) are marked burn-in only.
- **4-step Setup Wizard (`w`)**: configures **Wyzie Subs**, **SubDL**, or **OpenSubtitles.com** (`Provider` → `Language` → masked `API Key` → live `Test`).
  - **Wyzie Subs**: free API key, automatic IMDb lookup, broad catalog.
  - **SubDL**: API key, `.zip` downloads guarded against path traversal, symlinks, and size bombs.
  - **OpenSubtitles.com**: API key + optional login, pure-Rust 64 KB head + 64 KB tail movie hash matching.
- **2-pane `SubtitleSearch` (`o`)**: wide windows (`≥ 94` columns) split into a results list (`62%`) and a **Release details** card (`38%`) showing release name, format, encoding, `[HI]`/`[Forced]` tags, FPS, download count, and upstream source. Press **`Tab`** to edit the query, **`Enter`** to apply (saved beside the movie as `<title>.<lang>.srt`).
- **Per-movie `subtitle_history`**: tracked in `~/.local/state/hayato/streaming.json` with three states: **`USED`** (`✓`), **`TRIED`** (`◔`), and **`BAD`** (`✕`). Inside `SubtitleSearch`:
  - **`b`** — toggle `BAD` (out-of-sync) flag so bad releases stay dimmed on future searches.
  - **`f`** — cycle filter: `All` → `No HI` → `Hide bad`.
  - **`s`** — cycle sort: `Match` → `Popular` → `Name`.
- **Timing & FPS sync**: because UPnP `AVTransport` lacks live subtitle reload, changing a track, timing offset (`[`/`]`, `{`/`}`, `0`), or FPS fix (`f`) re-pushes the stream with DLNA `CaptionInfoEx` and `CaptionInfo.sec.samsung.com` headers under the same ephemeral token and seeks back to the current timestamp (or respawns `ffmpeg -ss` for remux/transcode streams).

> [!IMPORTANT]
> Subtitle API keys are stored in `~/.local/state/hayato/streaming.json` with mode `0600`, masked `Debug` output, and stdin-only `curl -K -` headers — never in `argv`, logs, or URLs sent to the TV.

## Command line

```sh
hayato streaming discover [--timeout SECS] [--json]
hayato streaming devices [--json]
hayato streaming status [--tv NAME|IP] [--json]
hayato streaming play <path|url|magnet|.torrent> [--tv NAME|IP|local] [--mode auto|direct|remux|transcode] [--proxy]
hayato streaming pause|resume|stop [--tv NAME|IP]
hayato streaming seek <±N|h:mm:ss> [--tv NAME|IP]
hayato streaming volume <0-100|+N|-N> [--tv NAME|IP]
hayato streaming mute <on|off|toggle> [--tv NAME|IP]
```

The standalone binary accepts the exact same commands (`hayato-streaming discover`, etc.). `--tv` defaults to the last TV used (pass `--tv local` — or `this-device`/`mpv`/`localhost` — to play locally in `mpv`). Exit codes: `0` success, `1` failure, `2` usage.

## Zero-daemon teardown

Closing the window (`Esc`, window close, or `Alt+Shift+Q`), pressing `x`/`t`, or sending `Ctrl+C`/`SIGINT`/`SIGTERM`/`SIGHUP` stops the TV via AVTransport (1.5 s bounded `Stop`), closes the LAN HTTP listener, and kills/reaps any `ffmpeg` child. Direct TV control commands (`status`, `pause`, `resume`, `stop`, `seek`, `volume`, `mute`) still work after closing the window. For phone-to-computer transfers, see [Share](12-share.md).
