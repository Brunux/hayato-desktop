# Capture

Take screenshots, record your screen or webcam, snap camera photos, OCR text or QR codes, and pick pixel colours from one tabbed hub.

## At a glance

| Entry | Shortcut | CLI | What it opens |
|---|---|---|---|
| **Capture · Shot** | **`Alt+Ctrl+C`** | `hayato capture --tab shot` | Screenshot menu (also `hayato-capture`) |
| **Capture · Record** | **`Alt+Ctrl+R`** | `hayato capture --tab record` | Screen & webcam recorder (also `hayato-studio`) |
| **Capture · Scan** | **`Alt+I`** | `hayato capture --tab scan` | Region OCR, QR decode, and translate (also `hayato-lens`) |
| **Quick area shot** | **`Alt+Shift+S`** | `screenshot -n save area` | Immediate drag-to-capture with no hub window |

Switch tabs inside Capture with **`Ctrl+1`–`Ctrl+5`**, **`Ctrl+PgDn` / `Ctrl+PgUp`**, **`Tab` / `Shift+Tab`**, gamepad **`F23`**, or by clicking a tab pill. Press **`?`** for in-window help and **`Esc`** to close.

## Tabs

| Tab | Key | CLI / Alias | Action & output |
|---|---|---|---|
| **Shot** | `Ctrl+1` | `hayato capture --tab shot` (`hayato-capture`) | Whole screen, area (save or clipboard), window, or annotated area (`swappy`) → `~/Pictures/Screenshots/<date>/` |
| **Record** | `Ctrl+2` | `hayato capture --tab record` (`hayato-studio`) | Screen recording and webcam video via `wf-recorder` → `~/Videos/` (press `v` to toggle Screen vs. Webcam) |
| **Camera** | `Ctrl+3` | `hayato capture --tab camera` (`hayato-camera`) | Webcam photo snap → `~/Pictures/` (`Space` captures) |
| **Scan** | `Ctrl+4` | `hayato capture --tab scan` (`hayato-lens`) | Quick picks: **`a`** OCR (`tesseract`), **`q`** QR decode (`zbarimg`), **`t`** translate area, **`c`** translate clipboard |
| **Colour** | `Ctrl+5` | `hayato capture --tab colour` (`hayato-color`) | Pick a screen pixel colour, copy its hex value, and inspect the palette |

## Quick screenshot & Live REC HUD

- **Quick area shot (`Alt+Shift+S`)**: selects a region with `slurp`, saves directly to `~/Pictures/Screenshots/<date>/`, copies to the clipboard, and posts a clickable notification card (left-click opens the folder in [Files](10-files.md)).
- **Live REC HUD**: starting a recording closes Capture and shows a pulsing **REC** pill on Waybar while suppressing normal notifications (critical alerts still appear):
  - **Left-click** opens the Live HUD to toggle PipeWire audio (`Off` / `Mic` / `System` / `Both`) and webcam PiP corner position.
  - **Right-click** stops the recording cleanly.

> [!TIP]
> Default audio source and webcam overlay state are saved in `~/.config/hayato/record.conf`. For area recordings, the webcam overlay window is positioned inside the selected capture area.

For sharing captured files or QR codes with another device, see [Share](12-share.md).
