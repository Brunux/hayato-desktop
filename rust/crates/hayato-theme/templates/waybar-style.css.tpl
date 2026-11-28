{{ header:/* }}
/* The bar is the session's statusline, not a shelf of widget cards.

   Hayato is a terminal-first desktop, so its bar follows the same grammar as
   every framework window: one continuous line, a rule under it, and colour
   that means a state instead of decorating an icon. A module is a segment of
   that line (flat, evenly padded, one hover fill). The brand sits at the left
   end with its cursor in the accent, the current workspace is a filled chip,
   and the busy and mode chips shout; nothing else is filled. A state word uses
   `*_text`, the readable form of a status colour; a switch changes its glyph,
   not its colour, except the keep-awake cup, which takes the accent while it
   is on.

   The palette comes from the active theme (spec 004) - this file is generated. */
* {
    font-family: "JetBrains Mono", monospace;
    font-size: 13px;
    font-weight: 500;
    min-height: 0;
    border: none;
    border-radius: 0;
    transition: background-color 120ms ease, color 120ms ease;
}

/* The bar is a layer-shell surface with alpha < 1 so that swayfx can blur the
   wallpaper behind it (layer_effects "waybar" in
   /etc/sway/config.d/26-swayfx.conf). The bar floats: `config.jsonc` insets it
   by 6px at the top and 12px on both sides - the same left/right inset as the
   windows under it - and this rule rounds it. The border is the
   bar's own background colour, so the panel reads as one solid object with no
   edge drawn around it; it stays 1px so the geometry does not change when the
   colour does. The alpha keeps `text` readable over any wallpaper. */
window#waybar {
    background: rgba({{ background:rgb }}, 0.88);
    color: {{ text }};
    border: 1px solid rgba({{ background:rgb }}, 0.88);
    border-radius: 3px;
}

/* A 4px inset at both ends, so the first glyph and the last value never sit
   against the edge of the screen. */
.modules-left {
    margin-left: 4px;
}

.modules-right {
    margin-right: 4px;
}

/* Terminal micro-HUD tooltips with 1px subtle border, 3px corners, and
   monospace telemetry grammar across all 16 themes. */
tooltip,
tooltip.background {
    background: rgba({{ surface:rgb }}, 0.97);
    color: {{ text }};
    border: 1px solid rgba({{ border:rgb }}, 0.92);
    border-radius: 3px;
    padding: 9px 13px;
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.28);
}

tooltip decoration {
    background: transparent;
    border: none;
    box-shadow: none;
}

tooltip > box {
    background: transparent;
    border: none;
    padding: 0;
    margin: 0;
}

tooltip label {
    color: {{ text }};
    font-family: "JetBrains Mono", monospace;
    font-size: 12px;
    font-weight: 500;
    padding: 0;
    margin: 0;
}

/* A segment: no card, no outline, the same padding for a built-in module and
   for one of the bar-* scripts. `text` is the reading colour and clears 4.5:1
   on the background in every built-in theme; `strong` is not used as a text
   colour here because it is the *bright* end of the palette, which on a light
   theme (Catppuccin Latte) is the colour of the background. Emphasis is
   weight. */
#custom-busy,
#custom-rec,
#custom-cassette,
#custom-sysmon,
#privacy,
#custom-updates,
#tray,
#custom-keyboard-layout,
#custom-bluetooth,
#custom-vnc,
#custom-vpn,
#custom-drives,
#network,
#pulseaudio,
#backlight,
#idle_inhibitor,
#battery {
    margin: 0;
    padding: 0 9px;
    background: transparent;
    border: none;
    border-radius: 0;
    color: {{ text }};
}

/* The brand, at the left end: the mark (`z_`, the lazy z and its cursor, the
   shape of brand/hayato.svg) with no pill - the `z` is the reading colour and
   the `_` cursor is the accent, the same accent as the current workspace chip.
   The word is split across two modules only so the cursor can carry a colour
   of its own; both halves are the menu button. */
#custom-brand {
    margin: 4px 0 4px 4px;
    padding: 0 0 0 9px;
    color: {{ text }};
    font-weight: 700;
}

#custom-brand-dot {
    margin: 4px 6px 4px 0;
    padding: 0 9px 0 0;
    color: {{ accent }};
    font-weight: 700;
}

/* The line is monochrome: an indicator is the reading colour, and the state is
   the picture. Bluetooth, wifi and the volume share one pattern from the
   Material Design Icons font the image already ships: the icon while the thing
   is on, the same icon with a slash through it while it is off
   (`f00af`/`f00b2`, `f05a9`/`f05aa`, `f057e`/`f0581`). The keep-awake cup is
   the one switch with a single picture, so it says its state in colour: `dim`
   while the screen may sleep (the usual case), the accent while it is holding
   the screen awake. That accent, the brand's cursor and the current workspace
   chip are the only colour on the line; nothing else changes hue. */

/* The keep-awake cup, both states of the one glyph: `dim` is the resting state,
   the accent (the current workspace's colour) is the promise. The tooltip says
   it in words too. */
#idle_inhibitor.deactivated {
    color: {{ dim }};
}

#idle_inhibitor.activated {
    color: {{ accent }};
}

/* System monitor icon beside the clock: muted `dim` at rest (matching the
   coffee cup when auto-sleep is enabled) and `accent` on pointer hover. */
#custom-sysmon {
    color: {{ dim }};
}

#custom-sysmon:hover {
    color: {{ accent }};
}

/* The battery icon stays in the reading colour above 5% and switches to the
   readable warning colour when discharging at <= 5%. */
#battery.critical:not(.charging) {
    color: {{ warn_text }};
}

/* No hover fill: pointing at an indicator must not light it up. The tooltip
   is the feedback, and the click does what the tooltip says. */

/* Work in progress is the one filled chip on the line, so the spinner and the
   task it names are the first thing the eye finds. The fill is the *readable*
   warning colour and the label is the background, a pair that clears 4.5:1 on
   every built-in theme; the plain `warn` would leave the label at 3.5:1 on a
   light one. It is also the stop button. */
#custom-busy {
    margin: 4px 4px 4px 0;
    padding: 0 8px;
    background: {{ warn_text }};
    color: {{ background }};
    font-weight: 700;
}

/* The StatusNotifier icons keep their own colours; only the slot is themed. */
#tray {
    padding: 0 8px;
    color: {{ text }};
}

#tray > .passive {
    -gtk-icon-effect: dim;
}

#tray > .needs-attention {
    background: {{ danger_bg }};
    border-left: 2px solid {{ danger }};
}

/* A module whose script reports nothing (no upgrades, a single keyboard
   layout) collapses to zero width instead of leaving an empty segment on the
   bar.  The class comes from the JSON the script prints. */
#privacy-item.screenshare {
    color: {{danger}};
}

#privacy-item.audio-in {
    color: {{warn}};
}

#custom-updates.empty,
#custom-busy.empty,
#custom-rec.empty,
#custom-cassette.empty,
#custom-keyboard-layout.empty,
#custom-vnc.empty,
#custom-vpn.empty,
#custom-drives.empty,
#custom-sysmon.empty {
    padding: 0;
    margin: 0;
    border: none;
    background: transparent;
    background-image: none;
}

#custom-cassette.playing {
    color: {{ accent }};
    font-weight: 600;
}

#custom-cassette.paused {
    color: {{ dim }};
}

#custom-cassette.playing,
#custom-cassette.paused {
    background-size: 100% 2px;
    background-repeat: no-repeat;
    background-position: bottom;
}

#custom-cassette.playing.p0 { background-image: linear-gradient(to right, rgba({{ border:rgb }}, 0.35), rgba({{ border:rgb }}, 0.35)); }
#custom-cassette.playing.p5 { background-image: linear-gradient(to right, {{ accent }} 5%, rgba({{ border:rgb }}, 0.35) 5%); }
#custom-cassette.playing.p10 { background-image: linear-gradient(to right, {{ accent }} 10%, rgba({{ border:rgb }}, 0.35) 10%); }
#custom-cassette.playing.p15 { background-image: linear-gradient(to right, {{ accent }} 15%, rgba({{ border:rgb }}, 0.35) 15%); }
#custom-cassette.playing.p20 { background-image: linear-gradient(to right, {{ accent }} 20%, rgba({{ border:rgb }}, 0.35) 20%); }
#custom-cassette.playing.p25 { background-image: linear-gradient(to right, {{ accent }} 25%, rgba({{ border:rgb }}, 0.35) 25%); }
#custom-cassette.playing.p30 { background-image: linear-gradient(to right, {{ accent }} 30%, rgba({{ border:rgb }}, 0.35) 30%); }
#custom-cassette.playing.p35 { background-image: linear-gradient(to right, {{ accent }} 35%, rgba({{ border:rgb }}, 0.35) 35%); }
#custom-cassette.playing.p40 { background-image: linear-gradient(to right, {{ accent }} 40%, rgba({{ border:rgb }}, 0.35) 40%); }
#custom-cassette.playing.p45 { background-image: linear-gradient(to right, {{ accent }} 45%, rgba({{ border:rgb }}, 0.35) 45%); }
#custom-cassette.playing.p50 { background-image: linear-gradient(to right, {{ accent }} 50%, rgba({{ border:rgb }}, 0.35) 50%); }
#custom-cassette.playing.p55 { background-image: linear-gradient(to right, {{ accent }} 55%, rgba({{ border:rgb }}, 0.35) 55%); }
#custom-cassette.playing.p60 { background-image: linear-gradient(to right, {{ accent }} 60%, rgba({{ border:rgb }}, 0.35) 60%); }
#custom-cassette.playing.p65 { background-image: linear-gradient(to right, {{ accent }} 65%, rgba({{ border:rgb }}, 0.35) 65%); }
#custom-cassette.playing.p70 { background-image: linear-gradient(to right, {{ accent }} 70%, rgba({{ border:rgb }}, 0.35) 70%); }
#custom-cassette.playing.p75 { background-image: linear-gradient(to right, {{ accent }} 75%, rgba({{ border:rgb }}, 0.35) 75%); }
#custom-cassette.playing.p80 { background-image: linear-gradient(to right, {{ accent }} 80%, rgba({{ border:rgb }}, 0.35) 80%); }
#custom-cassette.playing.p85 { background-image: linear-gradient(to right, {{ accent }} 85%, rgba({{ border:rgb }}, 0.35) 85%); }
#custom-cassette.playing.p90 { background-image: linear-gradient(to right, {{ accent }} 90%, rgba({{ border:rgb }}, 0.35) 90%); }
#custom-cassette.playing.p95 { background-image: linear-gradient(to right, {{ accent }} 95%, rgba({{ border:rgb }}, 0.35) 95%); }
#custom-cassette.playing.p100 { background-image: linear-gradient(to right, {{ accent }}, {{ accent }}); }

#custom-cassette.paused.p0 { background-image: linear-gradient(to right, rgba({{ border:rgb }}, 0.35), rgba({{ border:rgb }}, 0.35)); }
#custom-cassette.paused.p5 { background-image: linear-gradient(to right, {{ dim }} 5%, rgba({{ border:rgb }}, 0.35) 5%); }
#custom-cassette.paused.p10 { background-image: linear-gradient(to right, {{ dim }} 10%, rgba({{ border:rgb }}, 0.35) 10%); }
#custom-cassette.paused.p15 { background-image: linear-gradient(to right, {{ dim }} 15%, rgba({{ border:rgb }}, 0.35) 15%); }
#custom-cassette.paused.p20 { background-image: linear-gradient(to right, {{ dim }} 20%, rgba({{ border:rgb }}, 0.35) 20%); }
#custom-cassette.paused.p25 { background-image: linear-gradient(to right, {{ dim }} 25%, rgba({{ border:rgb }}, 0.35) 25%); }
#custom-cassette.paused.p30 { background-image: linear-gradient(to right, {{ dim }} 30%, rgba({{ border:rgb }}, 0.35) 30%); }
#custom-cassette.paused.p35 { background-image: linear-gradient(to right, {{ dim }} 35%, rgba({{ border:rgb }}, 0.35) 35%); }
#custom-cassette.paused.p40 { background-image: linear-gradient(to right, {{ dim }} 40%, rgba({{ border:rgb }}, 0.35) 40%); }
#custom-cassette.paused.p45 { background-image: linear-gradient(to right, {{ dim }} 45%, rgba({{ border:rgb }}, 0.35) 45%); }
#custom-cassette.paused.p50 { background-image: linear-gradient(to right, {{ dim }} 50%, rgba({{ border:rgb }}, 0.35) 50%); }
#custom-cassette.paused.p55 { background-image: linear-gradient(to right, {{ dim }} 55%, rgba({{ border:rgb }}, 0.35) 55%); }
#custom-cassette.paused.p60 { background-image: linear-gradient(to right, {{ dim }} 60%, rgba({{ border:rgb }}, 0.35) 60%); }
#custom-cassette.paused.p65 { background-image: linear-gradient(to right, {{ dim }} 65%, rgba({{ border:rgb }}, 0.35) 65%); }
#custom-cassette.paused.p70 { background-image: linear-gradient(to right, {{ dim }} 70%, rgba({{ border:rgb }}, 0.35) 70%); }
#custom-cassette.paused.p75 { background-image: linear-gradient(to right, {{ dim }} 75%, rgba({{ border:rgb }}, 0.35) 75%); }
#custom-cassette.paused.p80 { background-image: linear-gradient(to right, {{ dim }} 80%, rgba({{ border:rgb }}, 0.35) 80%); }
#custom-cassette.paused.p85 { background-image: linear-gradient(to right, {{ dim }} 85%, rgba({{ border:rgb }}, 0.35) 85%); }
#custom-cassette.paused.p90 { background-image: linear-gradient(to right, {{ dim }} 90%, rgba({{ border:rgb }}, 0.35) 90%); }
#custom-cassette.paused.p95 { background-image: linear-gradient(to right, {{ dim }} 95%, rgba({{ border:rgb }}, 0.35) 95%); }
#custom-cassette.paused.p100 { background-image: linear-gradient(to right, {{ dim }}, {{ dim }}); }

/* Studio recording icon: 0px when idle (.empty), pulsing danger glyph when live. */
@keyframes hayato-rec-pulse {
    0% { color: {{ danger }}; }
    50% { color: rgba({{ danger:rgb }}, 0.35); }
    100% { color: {{ danger }}; }
}

#custom-rec.recording {
    padding: 0 7px;
    color: {{ danger }};
    font-weight: 700;
    animation: hayato-rec-pulse 1.6s ease-in-out infinite;
}

#custom-rec.recording-static {
    padding: 0 7px;
    color: {{ danger }};
    font-weight: 700;
}

/* System monitor attention states (>= 90% CPU/RAM/disk): the glyph takes the
   warn/danger text colour, paired with an explicit status word in the tooltip. */
#custom-sysmon.warn {
    color: {{ warn_text }};
}

#custom-sysmon.critical {
    color: {{ danger_text }};
}

/* Remote control is the explicit second start (`--disable-input` absent), and
   the tooltip is the word. The state is a 2px bar in `danger`, never a hue on
   the glyph: a switch changes its glyph, not its colour. */
#custom-vnc.control {
    box-shadow: inset 0 -2px 0 {{ danger }};
}

/* The clock is the anchor of the line: the only larger text on the bar, bold
   and in `text`, so it reads on a light theme too. */
#clock {
    color: {{ text }};
    font-size: 14px;
    font-weight: 700;
    background: transparent;
    border: none;
    border-radius: 0;
    box-shadow: none;
    padding: 0;
    margin: 0;
}

/* Workspaces are the session's tabs, drawn the way the mockup draws them: a
   number, and the current one in a filled rounded chip with the background's
   colour as its label (the same pair the busy chip uses, which clears 4.5:1
   in every built-in theme). The chip is the only fill on the left end. */
#workspaces {
    margin: 4px 2px;
    padding: 0;
}

#workspaces button {
    min-width: 22px;
    padding: 0 9px;
    margin: 0 2px;
    background: transparent;
    color: {{ text }};
    border: none;
    border-radius: 5px;
    box-shadow: none;
}

#workspaces button.focused,
#workspaces button.active {
    background: {{ accent }};
    color: {{ background }};
    border-radius: 5px;
    box-shadow: none;
}

/* Urgency on a tab that is not the current one: the label takes
   `danger_text`. The current tab keeps its fill, because the fill is where
   you are. */
#workspaces button.urgent:not(.focused):not(.active) {
    color: {{ danger_text }};
    font-weight: 700;
}

#workspaces button label {
    font-size: 13px;
    font-weight: 500;
}

#workspaces button.focused label,
#workspaces button.active label,
#workspaces button.urgent label {
    font-weight: 700;
}

/* A mode (resize, move) is a filled chip in the readable warning colour, the
   second and last thing on the bar that is allowed to shout. */
#mode {
    margin: 4px 0;
    padding: 0 9px;
    color: {{ background }};
    background: {{ warn_text }};
    border: 1px solid {{ warn_text }};
    border-radius: 0;
    font-weight: 700;
}
