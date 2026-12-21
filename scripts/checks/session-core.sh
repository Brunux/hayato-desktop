#!/bin/bash
# shellcheck shell=bash disable=SC2088,SC2154
# Sourced by scripts/check-desktop.sh (/usr/libexec/hayato/check/30-desktop.sh).

section "Session"
# ---------------------------------------------------------------------------
check_svc greetd "greetd is active"
if [ -r /etc/greetd/config.toml ]; then
	# Debian's greetd creates the _greetd user and its unit conflicts with
	# getty@tty7, so vt must be 7; with any other name the service dies and the
	# machine falls back to a console login (AGENTS.md).
	_vt="$(sed -n 's/^vt *= *//p' /etc/greetd/config.toml | tr -d '"')"
	_user="$(sed -n 's/^user *= *//p' /etc/greetd/config.toml | tr -d '"')"
	[ "$_vt" = 7 ] && ok "greeter vt = 7" ||
		fail "greeter vt = ${_vt:-unset} (must be 7: greetd conflicts with getty@tty7)"
	getent passwd "$_user" >/dev/null 2>&1 && ok "greeter user $_user exists" ||
		fail "greeter user '${_user:-unset}' does not exist: greetd exits and the greeter never shows"
	grep -qs 'hayato-greeter' /etc/greetd/config.toml 2>/dev/null &&
		ok "greetd invokes native hayato-greeter" ||
		warn "/etc/greetd/config.toml does not invoke hayato-greeter yet"
else
	fail "/etc/greetd/config.toml is missing"
fi
if have hayato-greeter; then
	ok "hayato-greeter is installed"
	hayato-greeter --check >/dev/null 2>&1 &&
		ok "hayato-greeter --check passes" ||
		fail "hayato-greeter --check failed"
	if have dpkg-query; then
		if [ "$(dpkg-query -W -f='${Status}' hayato 2>/dev/null || true)" = "install ok installed" ]; then
			ok "hayato desktop framework is registered as a Debian package ($(dpkg-query -W -f='${Version}' hayato 2>/dev/null))"
		else
			warn "hayato is not yet registered in dpkg (run desktop/scripts/build-hayato.sh && core/scripts/install-hayato.sh /)"
		fi
	fi
	printf '%s\n' "$SETTINGS_ROWS" | grep -q '^greeter	' &&
		ok "Settings exposes Login screen (Greeter) defaults" ||
		fail "Settings (hayato menu settings) lost the 'greeter' row: greeter defaults are unreachable"
else
	fail "hayato-greeter is not installed (run scripts/build-hayato.sh && scripts/install-hayato.sh)"
fi
if [ -f /usr/share/plymouth/themes/hayato/hayato.plymouth ] &&
	[ -f /usr/share/plymouth/themes/hayato/hayato.script ]; then
	ok "Hayato Plymouth boot splash theme is installed"
	if have plymouth-set-default-theme; then
		_plymouth_theme="$(plymouth-set-default-theme 2>/dev/null || true)"
		if [ "$_plymouth_theme" = "hayato" ]; then
			ok "Plymouth default theme is hayato"
		else
			warn "Plymouth default theme is '${_plymouth_theme:-unset}' (expected 'hayato')"
		fi
	else
		warn "plymouth-set-default-theme is missing (install plymouth and plymouth-themes)"
	fi
else
	warn "Hayato Plymouth boot splash theme is not installed"
fi
# greetd hands the session only the PAM environment, so pam_env is what puts the
# locale there; without it every terminal warns "'C' is not a UTF-8 locale" and
# sorting/matching run on the C locale.
case "${LANG:-}" in
*UTF-8* | *utf8*) ok "session locale is UTF-8 (${LANG})" ;;
*) fail "session LANG is '${LANG:-unset}': greetd needs pam_env in /etc/pam.d/greetd (terminals warn and sorting is C)" ;;
esac
if have sway; then
	# The session runs the wlroots fork built by scripts/build-swayfx.sh, not
	# Debian's plain sway: 26-swayfx.conf needs it (corners, shadows, the blur
	# tuning and the layer_effects).  The version string is the only cheap way to
	# tell the two /usr/bin/sway binaries apart, and plain sway would start but
	# silently ignore the effects.
	_sway_version="$(sway --version 2>/dev/null | head -n1)"
	case "$_sway_version" in
	*swayfx*) ok "compositor is $_sway_version" ;;
	*) fail "compositor is '${_sway_version:-unknown}', not swayfx: rounded corners and shadows are missing (run scripts/install-swayfx.sh)" ;;
	esac
	# The renderer the session actually got. PanVK has no Mali-G57 support
	# ("vulkaninfo: Mali-G57 not supported") and SceneFX only implements a GLES
	# renderer, so panfrost through EGL is the whole stack. A forced
	# LIBGL_ALWAYS_SOFTWARE, a broken firmware load or a Mesa regression would
	# silently drop the session onto llvmpipe/swrast, where every frame and the
	# blur are drawn on the CPU - eglinfo reports the renderer without needing a
	# display, and it ships in mesa-utils (already a package here).
	if have eglinfo; then
		_gpu_renderer="$(eglinfo -B 2>/dev/null | awk -F': ' '/OpenGL ES profile renderer/ { print $2; exit }')"
		_dev_codename="$(tr -d ' \t\r\n' </etc/hayato/device 2>/dev/null || echo generic)"
		case "$_gpu_renderer" in
		*Panfrost*) ok "GPU renderer is $_gpu_renderer" ;;
		"") warn "eglinfo reported no renderer: cannot confirm the GPU driver" ;;
		*llvmpipe*|*swrast*|*softpipe*)
			case "$_dev_codename" in
			google-asurada|google-kukui)
				fail "GPU renderer is '$_gpu_renderer', not Panfrost: the session is drawing on software (check LIBGL_ALWAYS_SOFTWARE and the GPU firmware)" ;;
			*)
				warn "GPU renderer is software '$_gpu_renderer' (normal under VM/simpledrm without 3D accel)" ;;
			esac
			;;
		*)
			case "$_dev_codename" in
			google-asurada|google-kukui)
				fail "GPU renderer is '$_gpu_renderer', not Panfrost: the session is drawing on software (check LIBGL_ALWAYS_SOFTWARE and the GPU firmware)" ;;
			*)
				ok "GPU renderer is $_gpu_renderer" ;;
			esac
			;;
		esac
	else
		skip "eglinfo is missing (mesa-utils): cannot confirm the GPU driver"
	fi
	if XDG_RUNTIME_DIR="$RUNTIME" WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 \
		sway -C -c /etc/sway/config >/dev/null 2>&1; then
		ok "sway configuration is valid"
	else
		fail "sway -C rejected /etc/sway/config"
	fi
	# /etc/sway/config is the file whose `include /etc/sway/config.d/*` starts the
	# bar (20-waybar.conf) and binds every $mod key (24-keys.conf). It must be a
	# file of this package. Debian's sway owned it once; apt swapped sway for
	# swayfx and left the conffile in "config-files" state, and Settings ->
	# Software -> Cleanup ("purge residual configs") then deleted it - the
	# session started with its wallpaper and nothing else.
	if [ -r /etc/sway/config ]; then
		ok "/etc/sway/config is present (it includes config.d)"
		if have dpkg-query; then
			_sway_owner="$(dpkg-query -S /etc/sway/config 2>/dev/null | head -n1 | cut -d: -f1)"
			case "$_sway_owner" in
			hayato) ok "the hayato package owns /etc/sway/config" ;;
			*) fail "/etc/sway/config is owned by '${_sway_owner:-nothing}': purging that package deletes the bar and every keybind (rebuild and install the hayato package)" ;;
			esac
		fi
	else
		fail "/etc/sway/config is missing: config.d is never read, so there is no bar and no \$mod binding (install the hayato package)"
	fi
	# sway is a child of PAM, so systemd --user starts before the compositor and
	# never learns WAYLAND_DISPLAY. The portal then exits with "cannot open
	# display", and waybar 0.15 waits on org.freedesktop.portal.Desktop for ~25 s
	# and quits without drawing. 00-session-env.conf copies the environment in,
	# and it has to be read before the bar starts.
	_env_conf=${DESKTOP_REPO:+$DESKTOP_REPO/uis/sway/files/etc/sway/config.d/00-session-env.conf}
	[ -r "$_env_conf" ] || _env_conf=/etc/sway/config.d/00-session-env.conf
	_env_name="$(basename "$_env_conf")"
	if [ -r "$_env_conf" ] && grep -qs 'systemctl --user import-environment' "$_env_conf"; then
		if [[ "$_env_name" < "20-waybar.conf" ]]; then
			ok "the session imports WAYLAND_DISPLAY for systemd --user ($_env_name, before the bar)"
		else
			fail "$_env_name imports the environment after 20-waybar.conf: the bar starts before the portal knows the display"
		fi
	elif [ -r "$_env_conf" ]; then
		fail "$_env_name does not import WAYLAND_DISPLAY: systemd --user never gets it, the portal cannot start and waybar exits"
	else
		fail "/etc/sway/config.d/00-session-env.conf is missing: systemd --user never gets WAYLAND_DISPLAY, the portal cannot start and waybar exits without drawing"
	fi
	# sway starts Xwayland itself (it is not in the configuration), so a missing
	# package shows up only as two red lines in the journal and as X11 programs
	# that cannot launch (see AGENTS.md).
	if grep -rqsE '^[[:space:]]*xwayland[[:space:]]+disable' /etc/sway/config /etc/sway/config.d 2>/dev/null; then
		skip "Xwayland disabled in the sway configuration"
	elif [ -x /usr/bin/Xwayland ]; then
		ok "Xwayland present (X11 programs can run)"
	else
		warn "Xwayland is missing: sway logs a startup error and X11 programs cannot run"
	fi
fi
_missing_cmds=""
for _c in waybar foot swaylock swaynag swaybg brightnessctl grimshot wlsunset wpctl pactl hayato-notify; do
	have "$_c" || _missing_cmds="$_missing_cmds $_c"
done
if [ -z "$_missing_cmds" ]; then
	ok "every command the sway configuration invokes is installed"
else
	warn "commands referenced by the sway configuration are missing:$_missing_cmds"
fi

# Workspace icons: workstyle renames every workspace to "<number>: <icons>" and
# the bar draws that name back ("format": "{value}"). Four things have to hold at
# once, and each one of them fails silently on its own: the binary, the exec line
# that starts it, a pill that is not trimmed back to its number, and glyphs that
# the menus' own alphabet carries (a codepoint from nowhere else is a tofu box in
# the pill, and nothing logs it).
if [ ! -x /usr/bin/workstyle ]; then
	fail "/usr/bin/workstyle is missing: every pill keeps its bare number and the workspace names stay bare (run scripts/install-workstyle.sh)"
else
	ok "workstyle installed ($(/usr/bin/workstyle --version 2>/dev/null | head -n1))"
	if grep -rqsE '^[[:space:]]*exec(_always)?[[:space:]]+.*workstyle' \
		/etc/sway/config /etc/sway/config.d 2>/dev/null; then
		ok "the sway configuration starts workstyle"
	else
		fail "no exec line starts workstyle (/etc/sway/config.d/02-workstyle.conf): the workspace names are never rewritten"
	fi
	if pgrep -x workstyle >/dev/null 2>&1; then
		ok "workstyle is running"
	else
		warn "workstyle is not running: the workspace names stay as they are until it starts (swaymsg reload starts it again)"
	fi
	_bar_cfg="$HOME/.config/waybar/config.jsonc"
	if grep -A 14 '"sway/workspaces"' "$_bar_cfg" 2>/dev/null | grep -q 'persistent-workspaces'; then
		warn "the bar's workspaces module still carries persistent-workspaces: it is matched by workspace *name*, so every renamed workspace draws a duplicate pill beside it"
	fi
	if grep -A 14 '"sway/workspaces"' "$_bar_cfg" 2>/dev/null | grep -q '"format": "{value}"'; then
		ok "the bar draws the whole workspace name (number and icons)"
	elif [ -r "$_bar_cfg" ]; then
		warn "the bar's workspaces format is not \"{value}\": {name} keeps only what is after the colon, so the number disappears from the pill"
	fi
	_ws_conf="$HOME/.config/workstyle/config.toml"
	if [ ! -r "$_ws_conf" ]; then
		fail "$_ws_conf is missing: workstyle writes its own default there, which knows none of this session's apps"
	else
		# The glyphs are \uXXXX escapes, so the file stays ASCII (a literal
		# private-use character does not survive every editor, which is how an
		# earlier glyph table in this repository shipped as empty spans).
		_ws_hexes="$(sed -n 's/.*"\\u\([0-9a-fA-F]\{4\}\)".*/\1/p' "$_ws_conf" | tr 'A-F' 'a-f' | sort -u)"
		if [ -z "$_ws_hexes" ]; then
			fail "no glyph parsed from $_ws_conf (every pill would show a bare number)"
		else
			ok "workspace icons use $(printf '%s\n' $_ws_hexes | wc -l) codepoints in workstyle configuration"
		fi
		# A line this check cannot read is either a typo or a construct the daemon
		# parses differently. A TOML parse error is loud in the journal (one retry
		# per second) and silent in the bar (the old names stay), so it is worth
		# saying once here.
		_ws_bad="$(grep -vE '^[[:space:]]*(#|$)' "$_ws_conf" |
			grep -cvE '^("[^"]*"[[:space:]]*=[[:space:]]*"\\u[0-9a-fA-F]{4}"|\[other\]|[a-z_]+[[:space:]]*=[[:space:]]*("[^"]*"|true|false))[[:space:]]*(#.*)?$' ||
			true)"
		[ "${_ws_bad:-0}" -eq 0 ] ||
			warn "$_ws_bad line(s) of $_ws_conf do not look like \"pattern\" = \"\\uXXXX\": a parse error leaves workstyle retrying once a second"
	fi
fi
# workstyle renames workspaces, so a command that names one ("workspace 3")
# targets a name that is about to change; `workspace number 3` is the form that
# keeps working, and it is what this configuration already uses everywhere.
_ws_named="$(grep -rnE '^[[:space:]]*[^#[:space:]][^#]*workspace[[:space:]]+[0-9]' \
	/etc/sway/config /etc/sway/config.d 2>/dev/null | head -n 3 || true)"
if [ -z "$_ws_named" ]; then
	ok "sway addresses workspaces by number, so renaming them does not break a binding"
else
	fail "a command names a workspace instead of its number: $(printf '%s' "$_ws_named" | tr '\n' ' ')(workstyle renames workspaces, so that name will not exist)"
fi

# kitty is the optional second terminal: nothing in the session starts it (foot is
# $term, the bar's popups, and every menu that needs a terminal) and no package
# list installs it, but the image ships its configuration so that `apt install
# kitty` does not put a second, unthemed palette on the wallpaper.  A kitty with a
# broken configuration looks *fine*: an unknown key is only a stderr line
# ("Ignoring unknown config key") and a value that does not parse - a mistyped
# colour, a font size that is not a number - is dropped in favour of the default.
# So the check asks kitty's own parser what the file resolves to, with no window
# (kitty +runpy, ~0.1 s, writes nothing), and compares that with the theme rather
# than grepping the file for the keys it is supposed to have.
if ! have kitty; then
	skip "kitty is not installed (the session terminal is foot)"
elif [ ! -r "$HOME/.config/kitty/kitty.conf" ]; then
	fail "$HOME/.config/kitty/kitty.conf is missing: kitty opens on its own palette beside a solarized foot"
else
	_kitty_out=$(LZY_KITTY_CONF="$HOME/.config/kitty/kitty.conf" kitty +runpy '
import os
from kitty.config import load_config
bad = []
o = load_config(os.environ["LZY_KITTY_CONF"], accumulate_bad_lines=bad)
print("bad=%d" % len(bad))
print("bg=%06x" % o.background.rgb)
print("fg=%06x" % o.foreground.rgb)
print("opacity=%s" % o.background_opacity)
# `font_family` resolves to a FontSpec namedtuple (family, system, postscript
# name, ...), so ask it for .system: a bare %s of the spec is a TypeError and the
# report then says the font is missing when it is right there.
print("font=%s" % o.font_family.system)
print("symbols=%d" % len(o.symbol_map))
for b in bad:
    print("badline=%d %s: %s" % (b.number, b.line, b.exception))
' 2>"$RUNTIME/kitty.err")
	_kitty_rc=$?
	_kitty_unknown=$(sed -n 's/.*Ignoring unknown config key: *//p' "$RUNTIME/kitty.err" | paste -sd, -)
	_kitty_badlines=$(sed -n 's/^bad=//p' <<<"$_kitty_out")
	_kitty_first=$(sed -n 's/^badline=[0-9]* //p' <<<"$_kitty_out" | head -n 1)
	if [ "$_kitty_rc" -ne 0 ] && [ -z "$_kitty_out" ]; then
		warn "kitty +runpy failed, cannot confirm the configuration: $(head -n 1 "$RUNTIME/kitty.err")"
	elif [ "${_kitty_badlines:-?}" != 0 ] || [ -n "$_kitty_unknown" ]; then
		fail "kitty ignores part of its configuration:${_kitty_unknown:+ unknown key(s) $_kitty_unknown;} ${_kitty_first:-no value reported} (the default is used instead, so the palette or the alpha is not what the theme says)"
	else
		_kitty_bg=$(sed -n 's/^bg=//p' <<<"$_kitty_out")
		_kitty_fg=$(sed -n 's/^fg=//p' <<<"$_kitty_out")
		_kitty_op=$(sed -n 's/^opacity=//p' <<<"$_kitty_out")
		_kitty_font=$(sed -n 's/^font=//p' <<<"$_kitty_out")
		_kitty_sym=$(sed -n 's/^symbols=//p' <<<"$_kitty_out")
		_kitty_off=
		[ "$_kitty_bg" = 1a1b26 ] || [ "$_kitty_bg" = 002b36 ] ||
			_kitty_off="$_kitty_off background=#$_kitty_bg (not session default)"
		[ "$_kitty_fg" = c0caf5 ] || [ "$_kitty_fg" = 93a1a1 ] ||
			_kitty_off="$_kitty_off foreground=#$_kitty_fg (not session default)"
		awk -v o="$_kitty_op" 'BEGIN { exit !(o > 0 && o < 1) }' ||
			_kitty_off="$_kitty_off opacity=$_kitty_op (opaque: swayfx has no blur to draw behind it)"
		[ "$_kitty_font" = "JetBrains Mono" ] ||
			_kitty_off="$_kitty_off font=$_kitty_font (not the theme's type)"
		[ "${_kitty_sym:-0}" -ge 2 ] ||
			_kitty_off="$_kitty_off symbol_maps=$_kitty_sym (Nerd Font glyphs render double width)"
		if [ -z "$_kitty_off" ]; then
			ok "kitty carries the session palette (solarized base03/base1, alpha $_kitty_op, $_kitty_font, $_kitty_sym symbol map(s))"
		else
			fail "kitty is not themed like the session:$_kitty_off"
		fi
	fi
fi

# Notifications: hayato-notify owns org.freedesktop.Notifications on the session bus. If
# the daemon is not running (crashed, or never started) nothing logs it and
# every application's notifications silently disappear, so ask the bus.
if have busctl; then
	_notify_name="$(busctl --user list --no-legend 2>/dev/null | awk '$1 == "org.freedesktop.Notifications" { print $1 }')"
	if [ -n "$_notify_name" ]; then
		ok "a notification daemon owns org.freedesktop.Notifications (hayato-notify)"
	else
		warn "no notification daemon on the session bus: hayato-notify is not running, notifications are lost"
	fi
else
	skip "busctl is not installed"
fi

# A notification icon is a name looked up in the theme or rendered as a glyph.
# The names are verified against hayato --icon-names.
if command -v hayato >/dev/null 2>&1 && [ -d /usr/share/icons/Hayato ]; then
	_missing_icon=
	for _n in $(hayato --icon-names 2>/dev/null); do
		ls /usr/share/icons/Hayato/*/apps/"$_n".png >/dev/null 2>&1 ||
			_missing_icon="$_missing_icon $_n"
	done
	[ -z "$_missing_icon" ] &&
		ok "notification icons resolve in the Hayato theme (hayato --icon-names)" ||
		warn "notification icon(s) missing from /usr/share/icons/Hayato:$_missing_icon (scripts/make-icons.sh)"
fi

# The other half of the same rule: a name only draws if the call asks for one.
# A `notify-send -a APP` without `-i` is a text-only card with no log line, and
# the file browser's eight messages were the last ones without a picture.
_notify_calls=$(grep -rn 'notify-send .*-a [A-Za-z]' "$HOME/.config/bin" 2>/dev/null || true)
_notify_noicon=$(printf '%s\n' "$_notify_calls" | grep -v -- ' -i ' || true)
if [ -z "$_notify_noicon" ]; then
	ok "every notification in ~/.config/bin carries an icon"
else
	warn "notification(s) without -i, so a text-only card: $(printf '%s\n' "$_notify_noicon" | sed 's#.*/bin/##' | tr '\n' ' ')"
fi

if have hayato-notify; then
	ok "notifications can carry a picture (hayato-notify native rendering)"
	[ -f /usr/share/dbus-1/services/org.freedesktop.Notifications.service ] &&
		ok "D-Bus service auto-activation is configured for hayato-notify"
elif [ -r "$HOME/.config/mako/config" ]; then
	_mako_icons=$(sed -n 's/^icons=//p' "$HOME/.config/mako/config" | head -1)
	_mako_path=$(sed -n 's/^icon-path=//p' "$HOME/.config/mako/config" | head -1)
	if [ "$_mako_icons" = 1 ] && [ -n "$_mako_path" ] && [ -d "$_mako_path" ]; then
		ok "notifications can carry a picture (icons=1, icon-path=$_mako_path)"
	else
		warn "mako draws no picture: icons=1 and an existing icon-path are missing from ~/.config/mako/config"
	fi
fi

