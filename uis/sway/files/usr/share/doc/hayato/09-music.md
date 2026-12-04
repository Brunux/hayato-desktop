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

## Spotify Setup & This Device Audio

1. Press **`4`** (Settings) and choose **Spotify Developer Client ID** to paste your Client ID
   (set redirect URI to `http://127.0.0.1:8898/callback`).
2. Press **`Enter`** on **Sign in with Spotify (Browser PKCE)** — your browser opens to authorize
   and returns automatically.
3. To play Spotify audio directly on **this Chromebook** (instead of remote speakers like Echo
   or your phone), press **`Enter`** on **This Device Audio (Spotify Connect)** (or press
   **`D`** → **`E`** in the Device Picker) for 1-click pairing — or tap **`Hayato Cassette`**
   in Spotify on your phone on the same Wi-Fi. Once paired, Cassette defaults Spotify playback
   to **This Device** (`● This Device ▾`) on every launch and shuts down cleanly when closed.
   **Nothing is advertised on the network until you do this**: Cassette announces
   `Hayato Cassette` on the LAN (mDNS plus a listening port) only after you choose This Device
   Audio, or on later launches once it holds This Device credentials. Signing out of Spotify
   removes those credentials and stops the announcement. Opening Cassette just to play local
   music never opens a LAN port.
4. Credentials are stored strictly at `~/.config/hayato/cassette/` (`0600`, written to a
   private temporary file and renamed into place). Tokens are passed to `curl` on its
   standard input, never on its command line, so other accounts cannot read them from `ps`.
   The sign-in page on `127.0.0.1:8898` only accepts the answer that carries the random
   `state` Cassette sent; any other request to that port is ignored.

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
