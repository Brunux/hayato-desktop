# Music (`hayato-cassette`)

Listen to local audio files and Spotify Connect together in a terminal-native cyberdeck player with Sixel album art, a 32-band FFT spectrum, and Waybar progress controls.

## At a glance

| Feature | Detail |
|---|---|
| **Open / Hide** | **`Alt+M`** (or `Alt+Space` → *Cassette*) — hides to scratchpad while audio keeps playing |
| **Quit cleanly** | **`q`** (stops playback and exits with zero background processes) |
| **Layout toggle** | **`w`** switches between Cyberdeck (`1120×680`) and Mini HUD (`560×300`) — size persists |
| **Local formats** | MP3, FLAC, OGG Vorbis, Opus, WAV, M4A/AAC (default folder `~/Music`) |
| **Spotify** | OAuth 2.0 PKCE + Web API + optional embedded `librespot` **This Device** receiver |
| **MPRIS2** | `org.mpris.MediaPlayer2.hayato_cassette` (`playerctl` + hardware media keys) |

## Command-line flags

```sh
hayato-cassette                    # launch player (also aliased as hayato-music)
hayato-cassette --toggle           # show/hide scratchpad window (used by Alt+M)
hayato-cassette --mini             # launch in compact Mini HUD (560x300)
hayato-cassette --play track.flac  # play a local file directly
hayato-cassette --bar              # emit Waybar JSON payload (used by Waybar)
hayato-cassette --setup            # open the Setup Wizard hub
hayato-cassette --setup spotify    # jump directly to Spotify setup
hayato-cassette --setup local      # jump directly to Local Music setup
```

> [!NOTE]
> Pressing **`Alt+M`** or **`Esc`** on the library view hides Cassette to Sway's scratchpad while music keeps playing. Press **`q`** to stop playback and quit completely.

## Controls

| Key | Action |
|---|---|
| `Space` | Play / Pause (active provider) |
| `n` / `p` | Next / Previous track |
| `[` / `]` | Seek ±5 s (`{` / `}` for ±30 s) — works from any pane |
| `+` / `-` / `m` | Volume ±5% / Mute |
| `s` / `r` | Shuffle / Repeat (`Off` → `All` → `One`) |
| `F5` / `Ctrl+R` | Refresh playlists/devices & rescan local `~/Music` |
| `/` or `Ctrl+K` | Focus search |
| `d` | Open Audio Output / Device Picker |
| `l` | Toggle synced lyrics (local `.lrc` + LRCLIB online cache) |
| `o` or `,` | Toggle Options / Settings |
| `v` / `f` | Cycle visualizer mode / Fullscreen visualizer |
| `b` / `u` | Toggle library sidebar / Up Next queue |
| `w` | Toggle Cyberdeck (`1120×680`) / Mini HUD (`560×300`) |
| `Tab` / `←` / `→` | Move focus between visible panes |
| `Enter` / `a` | Play track (or open playlist) / Add to queue |
| `Ctrl+S` | Share current track or Spotify link via [Hayato Share](12-share.md) |
| `:` / `?` / `q` | Command palette / Keymap help / Quit |

## Waybar indicator & progress hairline

When playing or paused, Waybar shows a compact `custom/cassette` pill (`♫ <track>` playing, `· <track>` paused) with a **2 px bottom progress hairline** and hover tooltip (`CASSETTE // PLAYING`). Cassette appears in **Full** and **Compact** Waybar module profiles and hides in **Minimal** (configurable in **Settings → Appearance → Bar modules**).

| Waybar input | Action |
|---|---|
| **Left-click** | Toggle Cassette window (`hayato-cassette --toggle`) |
| **Right-click** | Play / Pause (`playerctl -p hayato_cassette play-pause`) |
| **Scroll up / down** | Next / Previous track |

Hardware media keys (`XF86AudioPlay`, `XF86AudioPause`, `XF86AudioNext`, `XF86AudioPrev`) route through `playerctl` automatically.

## Setup wizard (`--setup`)

Launch with **`hayato-cassette --setup [spotify|local]`**, **Options (`o`) → Setup Wizard**, command palette **`:`**, or pressing **`d`** before signing in to Spotify. Progress resumes where you left off.

### Spotify (4 steps)

1. **Developer app & Client ID**: press **`o`** to open Spotify's Developer Dashboard, **`y`** (`Ctrl+Y` while typing) to copy the Redirect URI (`http://127.0.0.1:8898/callback`), and paste your 32-character Client ID with inline validation.
2. **Sign in (Browser PKCE)**: press **`Enter`** to authorize in your browser. Press **`Esc`** anytime to cancel and release port `8898` immediately.
3. **This Device audio (optional, Premium)**: enable the embedded `librespot` Spotify Connect receiver (**1-click browser pairing** or select **`Hayato Cassette`** on your phone on the same Wi-Fi) for local playback with 32-band FFT spectrum, or press **`s`** to skip and control external Connect devices.
4. **Verify & ready**: confirms Client ID, account tier, This Device status, and synced playlists/devices.

> [!IMPORTANT]
> Nothing is advertised on your LAN until you opt into **This Device** audio. Opening Cassette strictly for local music never opens a listening port or mDNS announcement, and signing out removes saved receiver credentials immediately.

### Local Music (3 steps)

Add or remove folders (with `~` expansion and live existence checks), trigger a background scan, and verify indexed tracks.

### Credential safety

Credentials live exclusively in `~/.config/hayato/cassette/` with mode `0600` (written atomically). OAuth tokens are passed to `curl` over stdin — never on the command line — and the `127.0.0.1:8898` callback accepts only requests carrying the random `state` token sent by Cassette.

## Audio output picker (`d`)

Press **`d`** to switch Spotify playback devices:

- **This Device** (`Hayato Cassette`) appears as soon as its receiver is ready, even before Spotify registers it online.
- **`r`** / **`R`** / **`F5`** refreshes the device list in place and surfaces errors instead of hiding them.
- **`Enter`** transfers playback to the selected device; **`e`** enables This Device audio.

## Song & playlist cache

- **Audio cache** (when using **This Device**): `~/.cache/hayato/cassette/librespot-audio/` — defaults to **`1 GB`** LRU budget (~90–110 tracks at 320 kbps). Adjust in **Options (`o`) → Song Cache Limit** (`Off`, `256 MB`, `512 MB`, `1 GB`, `2 GB`).
- **Playlist/metadata cache**: `~/.cache/hayato/cassette/spotify-cache.json` (`0600`, 15-minute TTL; press **`F5`** / **`Ctrl+R`** to force refresh).
- **Clear cache**: **Options (`o`) → Clear Song & Playlist Cache** frees disk space without signing out.
