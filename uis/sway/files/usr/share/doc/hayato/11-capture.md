# Capture

**Capture** (`hayato capture`, `Alt+Ctrl+C`, or `Capture` in the root menu) is
the single hub for taking screenshots, recording the screen, snapping webcam
photos, scanning text or QR codes, and picking colours.

Switch tabs with **`Ctrl+1`–`Ctrl+5`**, **`Ctrl+PgDn` / `Ctrl+PgUp`**, gamepad
**`F23`**, or by clicking any tab pill. Press **`?`** for the window's keys.

## Tabs

| Tab | Deep link / alias | What it does |
|---|---|---|
| **Shot** (`Ctrl+1`) | `hayato capture --tab shot` (`hayato-capture`) | Whole screen, area (save or clipboard), window, or annotated area (`swappy`), saved under `~/Pictures/Screenshots/<date>/` |
| **Record** (`Ctrl+2`) | `hayato capture --tab record` (`hayato-studio`, `Alt+Ctrl+R`) | Screen recording and webcam video (`wf-recorder` to `~/Videos`; press `v` to switch between Screen and Webcam source) |
| **Camera** (`Ctrl+3`) | `hayato capture --tab camera` (`hayato-camera`) | Webcam photo snap to `~/Pictures` (`Space` snaps photo) |
| **Scan** (`Ctrl+4`) | `hayato capture --tab scan` (`hayato-lens`, `Alt+I`) | Drag an area to OCR text (`a`), decode a QR code (`q`), translate an area (`t`), or translate the clipboard (`c`) |
| **Colour** (`Ctrl+5`) | `hayato capture --tab colour` (`hayato-color`) | Pick a pixel colour, copy its hex value, and inspect the palette |

## Quick screenshot & REC HUD

- **Quick area shot (`Alt+Shift+S`)**: drags a region with `slurp`, saves and
  copies immediately with no menu window, and posts a notification card.
- **Live REC HUD**: once a screen recording starts, Capture closes and a pulsing
  **REC** indicator appears on Waybar — left-click opens the Live HUD for live
  PipeWire audio mixing (`Off` / `Mic` / `System` / `Both`) and webcam PiP
  corner positioning; right-click stops the recording cleanly.
