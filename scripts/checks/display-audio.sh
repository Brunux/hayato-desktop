#!/bin/bash
# shellcheck shell=bash disable=SC2088,SC2154
# Sourced by scripts/check-desktop.sh (/usr/libexec/hayato/check/30-desktop.sh).

section "Desktop Display & Audio Stack"
# ---------------------------------------------------------------------------
# The arrangement menu and the file it writes.  A runtime `output position` does
# not survive a logout, so the menu saves one; a file the session's config does
# not include is the same as none, and a Settings row that is gone leaves the
# menu with no way in.
_disp="$HOME/.config/bin/hayato-display"
if [ -x "$_disp" ]; then
	ok "hayato-display is executable"
	if settings_runs hayato-display; then
		ok "Settings has the display arrangement row"
	else
		fail "Settings (hayato menu settings) has no display arrangement row: the menu is unreachable"
	fi
	if grep -qs 'config\.d' "$HOME/.config/sway/config"; then
		ok "the saved arrangement is read at login (config.d included)"
	else
		fail "$HOME/.config/sway/config does not include config.d/: a saved arrangement is never applied"
	fi
else
	fail "$_disp is missing or not executable: the monitor can only be arranged until the next logout"
fi
if have wdisplays; then
	ok "wdisplays is installed (manual arrangement)"
else
	fail "wdisplays is missing: the menu's manual row cannot open it"
fi

# The one state with no other exit: the panel off and no monitor.  That is a
# black screen, so the menu has to keep offering the row that brings the panel
# back - and a missing row is invisible until the day it is needed.  Exercised
# with a stub swaymsg (the real one would change the session) via `--rows` and
# `--status` (which run before the host and never open a window).
if [ -x "$_disp" ]; then
	_bt=$(mktemp -d "${TMPDIR:-/tmp}/hayato-display.XXXXXX" 2>/dev/null || true)
	if [ -n "$_bt" ]; then
		mkdir -p "$_bt/bin"
		cat >"$_bt/bin/swaymsg" <<'SH'
#!/bin/sh
case $1 in
-t) printf '%s\n' '[{"name":"eDP-1","active":false,"rect":{"x":0,"y":0,"width":0,"height":0},"scale":1.0,"current_mode":null,"modes":[]}]' ;;
esac
exit 0
SH
		chmod 0755 "$_bt/bin/swaymsg" 2>/dev/null || true
		_black=$(
			export PATH="$_bt/bin:$PATH"
			"$_disp" --rows 2>/dev/null | grep -qs 'Bring the internal panel back' && printf 'ok '
			"$_disp" --status 2>/dev/null
		)
		case $_black in
		'ok internal panel off')
			ok "the display menu brings the panel back with no monitor (no dead end)" ;;
		*)
			fail "the display menu has no way back with the panel off and no monitor ('${_black:-nothing}'): that is a black screen and the power key" ;;
		esac
		rm -rf "$_bt"
	fi
fi

# The blind key.  With every output off there is nowhere to draw a menu - sway
# lets the last output be turned off (measured) - so the recovery has to be a
# command, and both halves matter: a binding whose mode is gone does nothing,
# and a mode nobody binds is unreachable with a black screen.
if grep -qs 'hayato-display --panel-on' /etc/sway/config.d/*.conf \
	"$HOME/.config/sway/config.d"/*.conf 2>/dev/null; then
	ok "a key turns the internal panel back on with no picture (blind recovery)"
else
	fail "no binding runs 'hayato-display --panel-on': a black screen has no way back"
fi
case "$("$_disp" --panel-on --command 2>/dev/null)" in
"swaymsg output "*+" enable"|"swaymsg output "*" enable")
	ok "hayato-display --panel-on exists" ;;
*)
	fail "$_disp has no --panel-on mode: the recovery key would run nothing" ;;
esac


[ -x "$HOME/.config/bin/sway-suspend" ] && ok "sway-suspend helper is executable" ||
	warn "~/.config/bin/sway-suspend is missing or not executable"

