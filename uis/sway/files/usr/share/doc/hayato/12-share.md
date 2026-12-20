# Share

**Share** (`hayato share`) unifies sending files, receiving uploads over Wi-Fi,
encrypted phone pairing, and offline QR codes in one tabbed window.

## Tabs

Switch tabs with **`Ctrl+1` … `Ctrl+4`**, **`Ctrl+PgDn` / `Ctrl+PgUp`**,
gamepad **`F23`**, or by clicking a tab pill:

1. **Send** (`hayato share --tab send [PATH...]`) — Share files, folders,
   images, links, or clipboard text via LAN QR, Direct QR, LocalSend v2,
   Clipboard, or Notes.
2. **Receive** (`hayato share --tab receive`, alias `hayato menu drop`) — Start
   an ephemeral Wi-Fi upload server and save incoming files into `~/Downloads`.
3. **Phone** (`hayato share --tab phone`, alias `hayato connect`) — Encrypted
   phone-to-computer workspace (TLS/WSS + KDE Connect LAN protocol) with
   6-digit SAS pairing, file transfer, clipboard bridge, remote media, phone
   camera, and scoped alerts.
4. **QR** (`hayato share --tab qr`, alias `hayato menu qr`) — Generate Wi-Fi
   network, clipboard, or custom text QR codes and optionally save them as PNGs.

## Zero-Daemon Lifecycle

No background listener stays running when Share is closed. Switching away from
**Send**, **Receive**, or an idle **Phone** tab stops its local server and
discovery scanner immediately; if a phone transfer or pairing approval is in
progress, **Phone** stays live until it completes or the window closes.

## Casting to a TV

Casting a movie or URL to a DLNA/UPnP TV (`hayato streaming`) is a separate
window with the same rule: the ephemeral LAN server lives only while a cast is
open and is torn down when the window closes. See `13-streaming.md`.
