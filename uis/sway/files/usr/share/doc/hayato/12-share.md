# Share & Phone Connect

Send files over Wi-Fi, receive browser uploads, pair a phone with encrypted TLS/WSS or KDE Connect, and generate offline QR codes — all without background daemons.

## At a glance

| Surface | Shortcut | CLI | What it does |
|---|---|---|---|
| **Share Hub** | **`Alt+Ctrl+U`** | `hayato share` | 4-tab hub: **Send**, **Receive**, **Phone**, and **QR** |
| **Send** | `Ctrl+1` | `hayato share --tab send [PATH...]` | Share files, folders, links, images, or clipboard text via LAN QR, Direct QR, or LocalSend v2 |
| **Receive** | `Ctrl+2` | `hayato share --tab receive` (`hayato menu drop`) | Ephemeral Wi-Fi upload server saving incoming files into `~/Downloads` |
| **Phone** | `Ctrl+3` | `hayato share --tab phone` (`hayato connect`) | Encrypted phone workspace (TLS 1.3/WSS + KDE Connect v7/v8) |
| **QR** | `Ctrl+4` | `hayato share --tab qr` (`hayato menu qr`) | Offline Wi-Fi, clipboard, or custom text QR codes (saveable as PNG) |

Switch tabs with **`Ctrl+1`–`Ctrl+4`**, **`Ctrl+PgDn` / `Ctrl+PgUp`**, gamepad **`F23`**, or by clicking any tab pill. Press **`?`** for keys and **`Esc`** to close.

## Zero-daemon lifecycle

No listener or discovery scanner runs while Share is closed. Switching away from **Send**, **Receive**, or an idle **Phone** tab tears down its local server and scanner immediately. If **Phone** has an active transfer or pairing approval in flight, it stays live until that finishes or the window closes.

## Sending & receiving (`hayato-share`)

`hayato-share` powers both **Send** and **Receive** with a shared ephemeral HTTP server and LocalSend v2 discovery/push:

- **LocalSend v2 discovery**: joins UDP multicast `224.0.0.167:53317` **only** while **Send** is open to discover nearby iOS, Android, macOS, and Linux LocalSend devices.
- **Cert-pinned HTTPS push**: pushes files or text to `/api/localsend/v2/prepare-upload` and `/upload` using `curl`. For `https` peers, Hayato verifies the peer certificate hash against the announced fingerprint and pins its public key (`--pinnedpubkey`). Upload tokens pass via stdin (`curl -K -`), never on the command line.
- **QR & Receive**: **Send** exposes a QR code for instant phone downloads; **Receive** serves a one-session upload page saving directly into `~/Downloads`.

## Phone workspace (`hayato-connect`)

The **Phone** tab (`hayato connect`) pairs securely over your local Wi-Fi using two supported transports:

- **Web App (TLS 1.3 / WSS)**: scan the one-time QR code and verify the 6-digit SAS code. No app install required on the phone.
- **KDE Connect v7/v8**: interoperates over LAN TLS TCP ports `1716–1764` using Hayato's existing `openssl` dependency.

### Pairing queue & trust store

- **Concurrent pairing queue**: incoming pairing requests queue in order (`pending_auth`) instead of overwriting each other, protected by per-address rate-limiting/back-off (`PairThrottle`).
- **Mode `0600` trust store**: paired devices are stored atomically with `0600` permissions in `~/.config/hayato/connect/devices.json`, recording each peer's secret hash (or pinned TLS cert SHA-256 fingerprint for KDE Connect) and per-device **capabilities** (`files`, `clipboard`, `links`, `media`, `camera`, `notifications`, `folder_sync`, `input`, `run_command`).
- **Features**: bidirectional file transfer, clipboard bridge, remote media controls, phone camera preview, folder sync, and scoped alerts — all enforced against the paired device's capability flags.

> [!NOTE]
> Waybar refreshes its Connect indicator via `RTMIN+8` when Phone Connect state changes.

## Casting to a TV

To cast a local video or URL to a DLNA/UPnP TV on the same Wi-Fi, use [Streaming](13-streaming.md) (`hayato streaming`), which follows the same ephemeral zero-daemon server rule.
