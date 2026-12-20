# Streaming

**Streaming** (`hayato streaming`, or the standalone `hayato-streaming`) casts a
local movie or a URL to a TV on the same Wi-Fi using DLNA/UPnP. The TV does the
decoding; this machine only finds it, hands it the address, and - when the file
is not something the TV can fetch and play as-is - relays it with `ffmpeg`.

Open it from the **Play** group of the All tools palette, or in a terminal:

```sh
hayato streaming          # the Studio window
hayato-streaming          # the same window
```

## Finding the TV

The window opens in **Discovering** and sends one SSDP search (3 seconds).
Every MediaRenderer that answers appears in the TV rail, with its name, IP and
model; the TV used last time is preselected. `Ctrl+R` rescans, `↑`/`↓` moves and
**Enter** picks the TV and moves to **Source**.

If nothing answers, **No TV found** says what to check: the TV must be on the
same network, awake, and allow mobile connections (on LG webOS: *Connection →
TV On With Mobile / Mobile Connection Management*). **Enter** or **Ctrl+R**
scans again.

## Casting

In **Source** the mode chips switch between **File** and **URL** (`Tab` or a
click). Type or paste a path or a link and press **Enter**.

- **File** - `ffprobe` decides whether the TV can fetch the file directly, needs
  a remux (`-c copy` into MPEG-TS), or needs a transcode (H.264 + AAC). The
  **Casting** card shows which step is running; `x` cancels it. The file is
  served by an ephemeral HTTP server on this machine, reachable only by the TV,
  with a random one-session token in the URL and byte ranges for seeking.
  Recent files are one key away (`1`–`5`).
- **URL** - a plain `http(s)` link is handed straight to the TV, which fetches
  it itself. Tick **Play through this laptop (proxy)** (`p`) when the TV cannot
  reach the address, cannot decode the container, or the link needs the
  request to come from this machine; the relay runs `ffmpeg` and serves
  MPEG-TS. HTTPS links are fetched by this machine in proxy mode, so a private
  URL never leaves the house.

A missing file or a non-`http(s)` URL is an inline error and stays in
**Source**; a missing `ffprobe`/`ffmpeg` opens **Failed** with
`install ffmpeg`. **Failed** offers **Enter** (retry), `s` (change source) and
`t` (another TV).

## While it plays

| Key | What it does |
|---|---|
| `Space` | pause / resume |
| `←` / `→` | seek 10 seconds back / forward |
| `+` / `-` | volume ±5 % |
| `m` | mute on/off |
| `x` | stop, back to **Source** |
| `t` | stop, back to the TV list |
| `Ctrl+R` | read the TV state now |
| `Esc` | close the window (stops the TV) |

The TV is the transport authority: position, duration, volume and mute are read
from the TV once a second, so the window and the TV never disagree for long.
A cast of a local file keeps the ephemeral server and `ffmpeg` alive only while
the window is open.

## Command line

The same engine answers headlessly:

```sh
hayato streaming discover [--timeout 3] [--json]
hayato streaming devices [--json]
hayato streaming status [--tv NAME|IP] [--json]
hayato streaming play <path|url> [--tv NAME|IP] [--mode auto|direct|remux|transcode] [--proxy]
hayato streaming pause|resume|stop [--tv NAME|IP]
hayato streaming seek <±N|h:mm:ss> [--tv NAME|IP]
hayato streaming volume <0-100|+N|-N> [--tv NAME|IP]
hayato streaming mute <on|off|toggle> [--tv NAME|IP]
```

`--tv` defaults to the last TV used. `discover` remembers what it finds, so
`status` and the transport commands work later without a scan. `play` runs in
the foreground: `Ctrl+C` (or `SIGINT`/`SIGTERM`) sends **Stop**, kills `ffmpeg`
and closes the server. Exit codes are `0` success, `1` failure (message on
stderr) and `2` usage.

`status`, `pause`, `resume`, `stop`, `seek`, `volume` and `mute` keep working
after the window is closed, because they talk to the TV directly. Resuming a
*locally served* file after close is not possible without a daemon: reopen the
window and cast it again.

Saved TVs and recent files live in `~/.local/state/hayato/streaming.json`;
deleting that file forgets them.

## Stopping and undo

Nothing stays resident. Closing the window, `x`, `t`, `Esc`, `Ctrl+C` and the
end of a `play` all run the same teardown: AVTransport **Stop** when the TV is
reachable, the LAN listener closed, and any `ffmpeg` child killed and reaped.
Afterwards `ss -ltnup` shows no streaming listener and `pgrep -f ffmpeg` is
empty. To stop playback from another terminal without the window:

```sh
hayato streaming stop
```

For sharing files with a phone rather than a TV, see `12-share.md`; the
ephemeral server rules are the same.
