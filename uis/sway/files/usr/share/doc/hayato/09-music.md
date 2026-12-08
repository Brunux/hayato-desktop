# Hayato Cassette — Music Player

**Hayato Cassette** (`hayato-cassette`, also linked as `hayato-music`) is Hayato OS's
terminal-native music player combining a **streamlined deck + library layout** (Top Source Filter
Tabs `[ All ] [ Spotify ] [ Local ]` + Search Box, Left Library Sidebar, Persistent
`HAYATO // CASSETTE DECK` with Album Art, Transport Controls, Live Visualizer, Scrubber &
Volume, Center Track List, Toggleable Right Drawer, and Shortcut Keybar) with Hayato's
**Cyber-HUD** aesthetic (Sixel album art, 32-band FFT spectrum, and beat-reactive theme borders).

Built on a modular `MusicProvider` architecture (`hayato-music-core/src/providers/`), it
supports **Spotify** (OAuth 2.0 PKCE + 2026 Web API `/items` + Connect live sync + Liked Songs
+ `403` `context_uri` editorial playlist playback) and **Local Audio** (MP3, FLAC, OGG Vorbis,
Opus, WAV, M4A/AAC) side by side.

## Opening & Scratchpad

- Press **`Alt+M`** (or choose **Cassette** in `Alt+Space`) to summon Hayato Cassette.
- Press **`Alt+M`** or **`Esc`** on the library view to hide it to Sway's scratchpad while music keeps playing.
  Hiding does **not** quit: the process stays alive until you press `q`. The key bar shows both
  (`Esc hide` · `q quit`), and so does the bar pill's tooltip.
- Press **`q`** to stop playback and quit cleanly (zero background processes).
- Press **`w`** to toggle between the full Cyberdeck (`1120×680`) and the compact **Mini HUD** (`560×300`). Your chosen size persists across Waybar clicks, `Alt+M` toggles, and restarts.

## Controls (Simple Lowercase Keymap)

| Key | Action |
|---|---|
| `Space` | Play / Pause (active provider: Spotify Connect or Local) |
| `n` / `p` | Next / Previous track |
| `[` / `]` | Seek ±5s (`{` / `}` for ±30s) — works from any pane |
| `+` / `-` / `m` | Volume ±5% / Mute |
| `s` / `r` | Shuffle / Repeat (`Off → All → One`) |
| `F5` / `Ctrl+r` | Refresh playlists/devices & rescan local `~/Music` |
| `/` or `Ctrl+k` | Focus Search card |
| `d` | Open Audio Output / Device Picker |
| `l` | Toggle Synced Lyrics (local `.lrc` + LRCLIB online cache) |
| `o` or `,` | Toggle Options / Settings |
| `v` / `f` | Cycle Visualizer mode / Fullscreen Visualizer |
| `b` / `u` | Toggle Library Sidebar / Up Next Queue |
| `Tab` / `←` / `→` | Switch focus between visible panes |
| `Enter` / `a` | Play track (or open playlist) / Add track to queue |
| `Ctrl+s` | Share current track or Spotify link via **Hayato Share** |
| `:` / `?` / `q` | Command Palette / Keymap Help / Quit |

## Waybar & Media Keys

While Cassette is playing or paused, a compact **`♫ <track>`** pill (**`· <track>`** when paused)
appears on Waybar with a `2 px` bottom progress hairline and micro-HUD tooltip (`CASSETTE // PLAYING`):
- **Left-click** plays/pauses playback.
- **Right-click** toggles the Cassette window.
- **Scroll up/down** skips next/previous track.

Cassette exposes a standard MPRIS2 service (`org.mpris.MediaPlayer2.hayato_cassette`), so
hardware media keys (`XF86AudioPlay`, `Next`, `Prev`) and `playerctl` control it natively.

## Setup Wizard (Spotify & Local Music)

Cassette includes a **modular, backend-driven Setup Wizard** (`hayato-cassette --setup [spotify|local]`, or **Options (`o`) → Setup Wizard**, Command Palette **`:`**, or pressing **`d`** before signing in to Spotify). Every music backend plugs into the same resumable stepper so future services integrate without changing the UI:

1. **Music services hub**: Choose **Spotify** or **Local Music** and inspect live readiness progress.
2. **Spotify (4 steps, auto-resumes where you left off)**:
   - **Step 1 — Developer app & Client ID**: Press **`o`** to open Spotify's Developer Dashboard, **`y`** (or **`Ctrl+y`** while typing) to copy the Redirect URI (`http://127.0.0.1:8898/callback`), and paste your 32-character Client ID with live inline validation.
   - **Step 2 — Sign in (Browser PKCE)**: Press **`Enter`** to authorize in your browser with a live spinner and elapsed timer. Press **`Esc`** at any time to cancel waiting and release port `8898` immediately.
   - **Step 3 — This Device audio (optional, recommended for Premium)**: Enable the embedded `librespot` Spotify Connect receiver (**1-click browser pairing** or tapping **`Hayato Cassette`** in Spotify on your phone on the same Wi-Fi) so Spotify plays directly on this Chromebook with live 32-band FFT spectrum and defaults to **This Device** (`● This Device ▾`) on every launch, or press **`s`** to skip and use external speakers/phone Connect.
     **Nothing is advertised on the network until you opt in**: Cassette announces `Hayato Cassette` on the LAN (mDNS plus a listening port) only after you enable This Device audio, or on later launches once it holds This Device credentials. Signing out of Spotify removes those credentials and stops the announcement. Opening Cassette just to play local music never opens a LAN port.
   - **Step 4 — Verify & ready**: Live checklist of Client ID, account tier, This Device audio, and synced playlists/devices. Press **`Enter`** to refresh and start listening, or **`b`** to configure another backend.
3. **Local Music (3 steps)**: Add or remove music folders (`~` expansion with live existence checks), trigger a background library scan, and verify indexed tracks.
4. **Credential security**: Credentials are stored strictly at `~/.config/hayato/cassette/` (`0600`, written to a private temporary file and renamed into place). Tokens are passed to `curl` on its standard input, never on its command line, so other accounts cannot read them from `ps`. The sign-in callback on `127.0.0.1:8898` only accepts the answer carrying the random `state` Cassette sent; any other request is ignored.

## Audio Output / Device Picker

Press **`d`** to choose where Spotify plays. The picker asks Spotify for the current device
list as soon as it opens, so a stale or empty list fixes itself without leaving the card.

- **This Device** (`Hayato Cassette`) is listed as soon as its receiver is ready, even before
  Spotify has registered it — an offline start or a receiver that just came up always leaves
  something to choose.
- **`r`** (or **`R`**, or **`F5`**) asks Spotify again and keeps the picker open. The card shows
  `Refreshing…`, and if the request fails it shows the reason instead of an empty list.
- **`Enter`** switches playback to the highlighted device; **`e`** enables This Device audio.
- An empty card means Spotify genuinely lists no Connect devices: start playback somewhere, or
  press **`r`** once the network is back.

## Song & Playlist Cache

When playing Spotify on **This Device** (`Hayato Cassette`), played tracks are automatically
cached on disk under `~/.cache/hayato/cassette/librespot-audio/` so replaying previously heard
songs reads from local storage instead of re-streaming over the network, while Spotify playlist
and Liked Songs listings are cached in `~/.cache/hayato/cassette/spotify-cache.json` (`0600`,
15-minute TTL; press **`F5`** / **`Ctrl+r`** to force a live refresh).

- Open **Options (`o`) → Song Cache Limit** to inspect current disk usage and cached song count,
  and cycle the LRU cache budget (**`1 GB`** default ≈ 90–110 tracks at 320 kbps, **`2 GB`**,
  **`Off`**, **`256 MB`**, or **`512 MB`**).
- Choose **Options (`o`) → Clear Song & Playlist Cache** to free cached audio and playlist
  metadata without signing out.
