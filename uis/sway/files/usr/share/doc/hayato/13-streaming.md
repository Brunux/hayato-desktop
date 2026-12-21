# Streaming (`hayato-streaming`)

Cast a local video or `http(s)` URL to a DLNA/UPnP TV on the same Wi-Fi with automatic remuxing/transcoding, local and online subtitles, and live playback sync — zero background daemon required.

## At a glance

| Entry | Command | Purpose |
|---|---|---|
| **Studio window** | `hayato streaming` or `hayato-streaming` | Discover TVs, pick a file/URL, manage subtitles, and control playback |
| **Prefill a file** | `hayato streaming --file clip.mkv` | Open Studio with `clip.mkv` ready to cast |
| **From Files** | `Tab` on any video → **Cast to TV…** | Launch directly from [Files](10-files.md) |
| **Headless CLI** | `hayato streaming <subcommand>` | Script discovery, playback, seeking, volume, and mute |
| **Self-test / Info** | `hayato-streaming --self-test` / `--version` / `--help` | Run smoke checks or inspect CLI usage |

## Finding a TV & choosing a source

The window opens in **Discovering**, sending a 3-second SSDP scan and preselecting the last TV used. Press **`Ctrl+R`** to rescan, **`↑`/`↓`** to choose, and **`Enter`** to move to **Source**.

If no TV answers, confirm it is awake on the same Wi-Fi and allows mobile connections (on LG webOS: *Connection → TV On With Mobile / Mobile Connection Management*).

In **Source**, toggle between **File** and **URL** (`Tab` or click):

- **File mode**: type a path, pick recent files (`1`–`5`), or press **`Ctrl+O`** to open the built-in file picker (`^H` toggles dotfiles, type to filter, `Backspace` moves up, `Enter` casts, `Esc` returns). `ffprobe` automatically picks direct serve, MPEG-TS remux (`-c copy`), or H.264 + AAC transcode over an ephemeral LAN HTTP server with a random one-session token and byte-range seeking.
- **URL mode**: hands plain `http(s)` links directly to the TV. Press **`p`** to toggle **Play through this laptop (proxy)** when the TV cannot reach or decode the URL (fetches locally via `ffmpeg` and relays MPEG-TS).

Press **`x`** or **`Esc`** while **Casting** to cancel immediately back to **Source**. Missing `ffprobe`/`ffmpeg` opens **Failed** with retry (`Enter`), source (`s`/`Esc`), TV (`t`), and key help (`?`).

## Live `Playing` split & controls

On wide windows (`≥ 88` columns, height `≥ 16`), **Now playing** renders a split layout with a cached cinema poster monogram alongside live transport status, active subtitle cue preview, and controls. The TV is polled once per second so position, duration, volume, and mute stay authoritative.

| Key | Action |
|---|---|
| `Space` | Play / Pause |
| `←` / `→` | Seek −10 s / +10 s |
| `s` | Open **Subtitles** (local tracks, online search, sync, setup) |
| `o` | Jump directly to **SubtitleSearch** (or Setup Wizard if unconfigured) |
| `[` / `]` | Shift subtitle timing −0.5 s / +0.5 s |
| `{` / `}` | Shift subtitle timing −2.0 s / +2.0 s |
| `0` | Reset subtitle timing offset to `+0.0 s` |
| `f` | Cycle subtitle FPS drift fix (`Normal`, `23.976→25`, `25→23.976`) |
| `+` / `-` | Volume ±5% |
| `m` | Mute toggle |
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
hayato streaming play <path|url> [--tv NAME|IP] [--mode auto|direct|remux|transcode] [--proxy]
hayato streaming pause|resume|stop [--tv NAME|IP]
hayato streaming seek <±N|h:mm:ss> [--tv NAME|IP]
hayato streaming volume <0-100|+N|-N> [--tv NAME|IP]
hayato streaming mute <on|off|toggle> [--tv NAME|IP]
```

The standalone binary accepts the exact same commands (`hayato-streaming discover`, etc.). `--tv` defaults to the last TV used. Exit codes: `0` success, `1` failure, `2` usage.

## Zero-daemon teardown

Closing the window, pressing `x`/`t`/`Esc`, or sending `Ctrl+C`/`SIGINT`/`SIGTERM` to `play` stops the TV via AVTransport, closes the LAN HTTP listener, and kills/reaps any `ffmpeg` child. Direct TV control commands (`status`, `pause`, `resume`, `stop`, `seek`, `volume`, `mute`) still work after closing the window. For phone-to-computer transfers, see [Share](12-share.md).
