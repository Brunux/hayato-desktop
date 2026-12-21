#!/bin/bash
# shellcheck shell=bash disable=SC2088,SC2154
# Sourced by scripts/check-desktop.sh (/usr/libexec/hayato/check/30-desktop.sh).

# The bar's menus are the whole port of Deboma's panels: each indicator draws
# from waybar and runs ~/.config/bin/bar-* on click.  A missing script or a
# missing tool does not log anything - the indicator still appears and every
# click is a silent no-op - so this is a FAIL, not a warning.
_missing_bar=""
for _c in jq nmcli bluetoothctl pactl brightnessctl foot hayato; do
	have "$_c" || _missing_bar="$_missing_bar $_c"
done
for _s in bar-menu bar-net bar-bt bar-key bar-audio bar-updates bar-power \
	bar-busy busy; do
	[ -r "$HOME/.config/bin/$_s" ] || _missing_bar="$_missing_bar bin/$_s"
done
if [ -z "$_missing_bar" ]; then
	ok "bar menus complete (framework plus nmcli, bluetoothctl, jq)"
else
	fail "bar menus broken:$_missing_bar (clicking those indicators does nothing)"
fi

# A hotel or airport Wi-Fi answers NetworkManager with `portal` or `limited`
# until its page is accepted. The Wi-Fi list then starts with a sign-in row;
# `hayato menu net --portal` is the same lookup without a window, so a fake
# nmcli/curl can prove the URL is found and only http(s) is accepted.
_portal_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-portal.XXXXXX" 2>/dev/null || true)
if [ -n "$_portal_tmp" ]; then
	mkdir -p "$_portal_tmp/bin"
	cat >"$_portal_tmp/bin/nmcli" <<-'NMCLI'
		#!/bin/sh
		case "$*" in
			*"-f CONNECTIVITY general"*) printf 'portal\n' ;;
			*) exit 1 ;;
		esac
	NMCLI
	cat >"$_portal_tmp/bin/curl" <<-'CURL'
		#!/bin/sh
		printf '302\nhttp://wifi.example/login\nhttp://connectivity-check.ubuntu.com/\n'
	CURL
	chmod +x "$_portal_tmp/bin/nmcli" "$_portal_tmp/bin/curl"
	_portal_url=$(PATH="$_portal_tmp/bin:$PATH" hayato menu net --portal 2>/dev/null || true)
	if [ "$_portal_url" = "http://wifi.example/login" ]; then
		ok "a captive Wi-Fi sign-in page is found from NetworkManager's redirect"
	else
		fail "hayato menu net --portal found '${_portal_url:-nothing}', not the portal redirect"
	fi
	rm -rf "$_portal_tmp"
else
	warn "could not make a fake portal: the sign-in probe was skipped"
fi

# The bar's busy card is also the stop button: config.jsonc's custom/busy
# on-click runs `bar-busy stop`, and a lost key leaves a spinner that draws and
# does nothing when clicked - which is indistinguishable from "this action
# cannot be stopped", the answer the card gives on purpose. Read the module
# object out of the file (it is JSON with comments, so jq cannot parse it): the
# block starts at its key and ends at the first line that is only `}`.
_busy_mod=""
[ -r "$HOME/.config/waybar/config.jsonc" ] &&
	_busy_mod=$(awk '/"custom\/busy"[[:space:]]*:[[:space:]]*\{/ { f = 1 }
		f && /^[[:space:]]*\}/ { print; exit }
		f' "$HOME/.config/waybar/config.jsonc" 2>/dev/null || true)
case $_busy_mod in
*'on-click'*bar-busy*stop*)
	ok "the bar's busy card is the stop button (custom/busy on-click)" ;;
'')
	warn "custom/busy is not readable in ~/.config/waybar/config.jsonc: the spinner may not be clickable" ;;
*)
	warn "custom/busy has no on-click stop: the spinner cannot be clicked" ;;
esac

# Both ends share one protocol, exercised here for real because it is invisible
# until it fails: `busy start` records BUSY_STOP - a shell line, not a pid - in
# <tag>.stop (0600, since something executes it), `bar-busy stop` removes the
# card and runs it, and `busy cancelled` then answers 0 so the producer reports
# nothing instead of half a result. The probe is one file in the runtime
# directory and it is removed before this block ends.
_busy_rt=${XDG_RUNTIME_DIR:-/tmp}/hayato-busy
_busy_bin="$HOME/.config/bin/busy"
if [ ! -d "${XDG_RUNTIME_DIR:-/tmp}" ] || [ ! -w "${XDG_RUNTIME_DIR:-/tmp}" ]; then
	skip "no writable runtime directory: the busy/stop protocol cannot be exercised here"
else
	if BUSY_STOP=: "$_busy_bin" start check-system Probe 'probe' >/dev/null 2>&1 &&
		[ -f "$_busy_rt/check-system.stop" ] &&
		[ "$(stat -c %a "$_busy_rt/check-system.stop" 2>/dev/null)" = 600 ]; then
		ok "busy records the stop command (mode 0600) the spinner runs"
		if "$_busy_bin" cancelled check-system >/dev/null 2>&1; then
			warn "busy cancelled says a running card is already gone (a stopped lookup looks finished)"
		else
			ok "busy cancelled tells a running task from a stopped one"
		fi
	else
		warn "busy does not record a stop command in $_busy_rt: the spinner cannot stop its task"
	fi
	"$_busy_bin" stop check-system >/dev/null 2>&1 || true
	if "$_busy_bin" cancelled check-system >/dev/null 2>&1; then
		ok "after a stop, busy says the task was cancelled (the producer reports nothing)"
	else
		warn "busy cancelled still sees the card after busy stop (the producer would report a half result)"
	fi
fi

# The click path, not just the files: `bar-busy stop` has to run the line the
# producer registered and leave no card behind. A private runtime directory
# keeps this probe away from a real task; the stop command only touches a
# marker in the same temporary directory.
_busy_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-busy-probe.XXXXXX" 2>/dev/null || true)
if [ -n "$_busy_tmp" ] && [ -x "$HOME/.config/bin/bar-busy" ]; then
	mkdir -p "$_busy_tmp/run"
	_busy_marker="$_busy_tmp/stopped"
	if BUSY_STOP="touch '$_busy_marker'" XDG_RUNTIME_DIR="$_busy_tmp/run" \
		"$_busy_bin" start probe Probe 'probe' >/dev/null 2>&1 &&
		XDG_RUNTIME_DIR="$_busy_tmp/run" "$HOME/.config/bin/bar-busy" stop >/dev/null 2>&1; then
		if [ -f "$_busy_marker" ] &&
			XDG_RUNTIME_DIR="$_busy_tmp/run" "$_busy_bin" cancelled probe >/dev/null 2>&1; then
			ok "bar-busy stop runs the registered stop line and clears the card"
		else
			fail "bar-busy stop did not run the stop line or left the card behind (the spinner cannot stop its task)"
		fi
	else
		warn "bar-busy stop could not be exercised in a private runtime directory"
	fi
	rm -rf "$_busy_tmp"
fi

# bar-updates is lazy (HI-003): every RTMIN+8 re-runs it, and apt list costs
# about 0.4 s of CPU. A fake apt counts the calls: a run with unchanged lists
# reads the cache and spawns no apt. The JSON must also parse (a bare % in the
# printf format once cut the tooltip short).
_bu_script=""
for _c in "${DESKTOP_REPO:+$DESKTOP_REPO/uis/sway/files/home/.config/bin/bar-updates}" "$HOME/.config/bin/bar-updates"; do
	[ -n "$_c" ] && [ -f "$_c" ] && { _bu_script=$_c; break; }
done
_bu_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-bar-updates.XXXXXX" 2>/dev/null || true)
if [ -n "$_bu_script" ] && [ -n "$_bu_tmp" ] && have python3; then
	mkdir -p "$_bu_tmp/bin" "$_bu_tmp/run" "$_bu_tmp/lists"
	: >"$_bu_tmp/status"
	printf '%s\n' '#!/bin/sh' 'echo call >>"$APT_LOG"' \
		"printf 'Listing...\\nfoo/forky 2 arm64 [upgradable from: 1]\\n'" >"$_bu_tmp/bin/apt"
	printf '%s\n' '#!/bin/sh' 'exit 0' >"$_bu_tmp/bin/pkill"
	chmod +x "$_bu_tmp/bin/apt" "$_bu_tmp/bin/pkill"
	_bu_run() {
		PATH="$_bu_tmp/bin:$PATH" APT_LOG="$_bu_tmp/apt.log" XDG_RUNTIME_DIR="$_bu_tmp/run" \
			BAR_UPDATES_LISTS="$_bu_tmp/lists" BAR_UPDATES_STATUS="$_bu_tmp/status" \
			BAR_UPDATES_DELAY=0 sh "$_bu_script" "$@" 2>/dev/null
	}
	# Seed the cache synchronously (the first-run path defers to the
	# background, which this probe must not race), then run as waybar does.
	_bu_run --count
	_bu_calls_a=$(wc -l <"$_bu_tmp/apt.log" 2>/dev/null || echo 0)
	_bu_second=$(_bu_run)
	_bu_calls_b=$(wc -l <"$_bu_tmp/apt.log" 2>/dev/null || echo 0)
	if [ "$_bu_calls_a" = 1 ] &&
		printf '%s' "$_bu_second" | python3 -c 'import json,sys; assert json.load(sys.stdin)["class"] == "pending"' 2>/dev/null &&
		[ "$_bu_calls_a" = "$_bu_calls_b" ]; then
		ok "bar-updates reads its cache while the package lists are unchanged (apt runs only when they move)"
	else
		fail "bar-updates ran apt on a cached run or printed invalid JSON (calls $_bu_calls_a -> $_bu_calls_b)"
	fi
fi
[ -n "$_bu_tmp" ] && rm -rf "$_bu_tmp"

# The idle screen is a foot window running ~/.config/bin/hayato-screensaver: a
# loop of tte effects over the Hayato wordmark, started by swayidle at 150 s.
# Each piece fails silently on its own: without tte or the art the static frame
# stays (the loop, which is the point of the entry, is gone), without the
# launcher the screen never appears, without the lock helper the 300 s timer
# does nothing, and without swayidle nothing starts at all.
_saver=""
have tte || _saver="$_saver tte"
have swayidle || _saver="$_saver swayidle"
[ -s "$HOME/.config/hayato/screensaver.txt" ] || _saver="$_saver .config/hayato/screensaver.txt"
[ -x "$HOME/.config/bin/hayato-screensaver" ] || _saver="$_saver bin/hayato-screensaver"
[ -x "$HOME/.config/bin/sway-lock" ] || _saver="$_saver bin/sway-lock"
[ -r "$HOME/.config/foot/screensaver.ini" ] || _saver="$_saver .config/foot/screensaver.ini"
if [ -z "$_saver" ]; then
	ok "idle screen complete (tte, Hayato art, launcher, sway-lock, terminal profile)"
else
	fail "idle screen incomplete:$_saver (the idle screen is blank or never starts)"
fi

# And the pointer has to end it.  A pty forwards the mouse only when the program
# inside asks for it, so the dismissal on a mouse move is one escape: DECSET 1003
# (all motion) with 1006 (the SGR encoding it is read in).  Without the first,
# the loop sees key bytes only - motion and clicks stay foot's own business (a
# click starts a selection) and the wordmark keeps animating with no log line
# anywhere, which is what the card reported.  Leaving the mode on is the other
# half: a `--run` in a real shell would then write escape sequences into the
# prompt for the rest of the session.
_saver_bin="$HOME/.config/bin/hayato-screensaver"
if [ -x "$_saver_bin" ]; then
	_saver_ptr=""
	grep -q '?1003h' "$_saver_bin" || _saver_ptr="no-1003h"
	grep -q '?1003l' "$_saver_bin" || _saver_ptr="$_saver_ptr no-1003l"
	case $_saver_ptr in
	'') ok "idle screen ends on the pointer too (mouse reporting on, and off again on exit)" ;;
	*no-1003h*)
		fail "idle screen does not ask the terminal for the mouse (?1003h): motion and clicks cannot end it" ;;
	*) warn "idle screen leaves mouse reporting on (?1003l): --run in a shell writes escapes into the prompt" ;;
	esac
fi

# Hiding the pointer while the idle screen is up is a session-wide seat setting,
# not a property of the window: sway offers no IPC read for it (get_seats
# reports only name, capabilities, focus and devices), so the value in effect
# before the saver is recovered from the merged config and the EXIT trap puts it
# back.  Without the restore, the seat keeps hiding the pointer after foot
# closes - the desktop pointer vanishing after every movement is the report this
# port got ("the mouse pointer disappears quickly").  Note sway clamps any
# non-zero timeout under 100 up to 100 ms, so `hide_cursor 1` is really 100.
if [ -x "$_saver_bin" ]; then
	_saver_cur=""
	grep -q 'hide_cursor 1' "$_saver_bin" || _saver_cur="$_saver_cur no-hide"
	grep -q 'prev_hide_cursor=' "$_saver_bin" || _saver_cur="$_saver_cur no-capture"
	grep -qF 'hide_cursor "$prev_hide_cursor"' "$_saver_bin" || _saver_cur="$_saver_cur no-restore"
	case $_saver_cur in
	'') ok "idle screen restores the pointer on exit (captures the prior hide_cursor and puts it back)" ;;
	*no-restore*)
		fail "idle screen hides the seat cursor and never resets it: the desktop pointer disappears after the saver" ;;
	*) warn "idle screen pointer-hide/restore drifted (capture or restore line changed)" ;;
	esac
fi

# The 150 s command has to return at once, or the rest of the chain never runs.
# swayidle runs it with `-w`, which blocks its whole event loop until the command
# exits (main.c, cmd_exec: waitpid), and a saver held in the foreground would
# keep the 300 s lock, the 360 s DPMS, the resume lines and before-sleep waiting
# for as long as the wordmark animated: the session would never lock, the panel
# would never go dark, and a lid close would sleep after logind's inhibitor
# timeout without the lock in front of it.  The stub foot sleeps, so a launcher
# that detaches returns in milliseconds and a foreground one cannot.  (Measured,
# not assumed: with `-w` a `timeout 1 'sleep 100'` kept a 2 s timeout from firing
# within 5 s; without `-w` it fired at 2 s.)
_saver_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-saver.XXXXXX" 2>/dev/null || true)
if [ -n "$_saver_tmp" ] && [ -x "$_saver_bin" ]; then
	if pgrep -x swaylock >/dev/null 2>&1 || pgrep -f '[o]rg.hayato.screensaver' >/dev/null 2>&1; then
		# Both make the launcher return before it reaches foot, which would be
		# an OK for the wrong reason.
		warn "idle screen launcher not tested: a lock or an idle screen is already up"
	else
		printf '%s\n' '#!/bin/sh' 'sleep 30' >"$_saver_tmp/foot"
		chmod +x "$_saver_tmp/foot"
		if PATH="$_saver_tmp:$PATH" timeout 5 "$_saver_bin" >/dev/null 2>&1; then
			ok "idle screen launcher returns at once (swayidle -w reaches the 300 s lock)"
		else
			fail "idle screen launcher stays in the foreground: with swayidle -w the lock, the panel-off timer and resume never run"
		fi
	fi
	pkill -f "$_saver_tmp/foot" 2>/dev/null || true
	rm -rf "$_saver_tmp"
fi

# The chain itself, read from the drop-in that owns it: a missing line means the
# screen never appears (150 s), the session never locks (300 s), the panel stays
# lit after the lock (360 s), the panel never comes back (resume) or the machine
# suspends before the lock is covered (before-sleep).  The numbers are compared,
# because a different timeout is the same as none.  The resume half is asked for
# twice on purpose: swayidle's own `resume` covers an idle period, and
# `after-resume` covers a suspend, which is not an idle timeout and would
# otherwise wake to a black panel that nothing turns back on.
_idle_cfg=/etc/sway/config.d/23-hayato-screensaver.conf
_idle=""
[ -r "$_idle_cfg" ] || _idle=" $_idle_cfg"
if [ -r "$_idle_cfg" ]; then
	grep -q "timeout 150 .*hayato-screensaver" "$_idle_cfg" || _idle="$_idle no-150s-screen"
	grep -q "timeout 300 .*sway-lock" "$_idle_cfg" || _idle="$_idle no-300s-lock"
	grep -q "timeout 360 .*power off" "$_idle_cfg" || _idle="$_idle no-360s-dpms"
	grep -q "^[[:space:]]*resume .*power on" "$_idle_cfg" || _idle="$_idle no-dpms-resume"
	grep -q "after-resume .*power on" "$_idle_cfg" || _idle="$_idle no-dpms-after-resume"
	grep -q "after-resume .*hayato-dp-resume" "$_idle_cfg" || _idle="$_idle no-external-display-after-resume"
	grep -q "before-sleep .*sway-lock --wait" "$_idle_cfg" || _idle="$_idle no-lock-before-sleep"
fi
pgrep -x swayidle >/dev/null 2>&1 || _idle="$_idle swayidle-not-running"
if [ -z "$_idle" ]; then
	ok "idle chain armed (150 s idle screen, 300 s lock, 360 s panel off, lock before sleep)"
else
	fail "idle chain broken:$_idle"
fi

# A fullscreen film or presentation must not be interrupted by the lock, and
# mpv asks the compositor for that itself (zwp_idle_inhibitor_v1); Chromium and
# papers ask org.freedesktop.portal.Inhibit instead, which this image has no
# backend for, so the compositor holds the inhibitor on their behalf.  Without
# those lines the screen locks in the middle of a video, with no error anywhere.
# The bar's coffee cup is the manual override (custom/awake -> hayato-awake),
# which also holds a systemd-logind handle-lid-switch inhibitor so closing the
# lid locks and turns off the display instead of suspending; a missing module
# leaves the "keep awake" toggle unreachable, which is a warning rather than a
# failure because the automatic rules still work.
_inhib_cfg=/etc/sway/config.d/32-idle-inhibit.conf
_inhib=""
if [ -r "$_inhib_cfg" ]; then
	grep -qs 'chromium.*inhibit_idle fullscreen' "$_inhib_cfg" ||
		_inhib="$_inhib no-chromium"
	grep -qs 'Papers.*inhibit_idle fullscreen' "$_inhib_cfg" ||
		_inhib="$_inhib no-papers"
	grep -qs 'mpv.*inhibit_idle visible' "$_inhib_cfg" ||
		_inhib="$_inhib no-mpv"
else
	_inhib="$_inhib $_inhib_cfg"
fi
if [ -z "$_inhib" ]; then
	ok "fullscreen video inhibits the idle chain (Chromium, papers, mpv)"
else
	fail "idle inhibition incomplete:$_inhib (the lock interrupts a film)"
fi
if ! grep -qs '"custom/awake"' "$HOME/.config/waybar/config.jsonc"; then
	warn "the bar has no custom/awake module: there is no way to keep the session awake by hand"
elif ! grep -qs 'custom-awake\.activated' "$HOME/.config/waybar/style.css" ||
	! grep -qs 'custom-awake\.deactivated' "$HOME/.config/waybar/style.css"; then
	warn "style.css has no #custom-awake.activated/.deactivated rule: the keep-awake cup does not show whether it is on"
elif [ ! -x "$HOME/.config/bin/hayato-awake" ]; then
	warn "hayato-awake is missing or not executable: the keep-awake cup cannot toggle lid/idle inhibition"
elif ! grep -qs '^\.modules-left' "$HOME/.config/waybar/style.css" || ! grep -qs '^\.modules-right' "$HOME/.config/waybar/style.css"; then
	warn "style.css lacks .modules-left/.modules-right 4px end spacing (run \`hayato theme set\`)"
else
	ok "the bar carries a keep-awake toggle (custom/awake) and 4px end spacing"
fi
if grep -qs '^LidSwitchIgnoreInhibited=no' /etc/systemd/logind.conf.d/60-hayato-lid.conf &&
	grep -qs 'bindswitch --locked lid:on.*hayato-awake lid-close' /etc/sway/config.d/29-lid.conf &&
	grep -qs 'bindswitch --locked lid:off.*hayato-awake lid-open' /etc/sway/config.d/29-lid.conf; then
	ok "keep-awake lid handling wired (logind honors inhibitor; lid locks & powers off display)"
else
	warn "keep-awake lid handling incomplete (60-hayato-lid.conf / 29-lid.conf)"
fi

# The brand is the mark, not a pill: `z` in the reading colour and the `_`
# cursor in the accent (the same accent as the current workspace chip).  The
# cursor is a second module only so it can carry a colour of its own, so both
# halves and the dot's rule have to be present; without the rule it falls back
# to `text` and the mark loses its one colour.
if grep -qs '"custom/brand"' "$HOME/.config/waybar/config.jsonc" &&
	grep -qs '"custom/brand-dot"' "$HOME/.config/waybar/config.jsonc" &&
	grep -qs '#custom-brand-dot' "$HOME/.config/waybar/style.css"; then
	ok "the brand is the mark z_ with its cursor in the accent"
else
	warn "the bar's brand lost its cursor half (custom/brand-dot in config.jsonc, #custom-brand-dot in style.css): the mark draws in one colour"
fi

# The on-screen display the volume and brightness keys draw.  The keys used to
# change the value and say nothing, and the only feedback was the bar's 12 px
# number - which a fullscreen window covers.  Three things break it silently: the
# helper loses its executable bit (the key presses and nothing appears), a
# binding goes back to the raw pactl/brightnessctl call (the value changes with
# no card), or the theme loses one of the three volume icons (the card is
# text-only, with no log line).  The mako side is asked too: without `icons=1`
# the icon is not drawn at all, and without a progress-color the `value` hint
# draws no bar.
_osd=""
[ -x "$HOME/.config/bin/osd" ] || _osd="$_osd bin/osd"
have notify-send || _osd="$_osd notify-send"
grep -qs 'bin/osd volume' /etc/sway/config.d/21-volume.conf ||
	_osd="$_osd config.d/21-volume.conf"
grep -qs 'bin/osd brightness' /etc/sway/config.d/20-brightness.conf ||
	_osd="$_osd config.d/20-brightness.conf"
for _i in audio-volume-muted audio-volume-low audio-volume-high display-brightness; do
	[ -r "/usr/share/icons/Hayato/48x48/apps/$_i.png" ] || _osd="$_osd icon:$_i"
done
if [ -z "$_osd" ]; then
	ok "volume and brightness keys draw an overlay (bin/osd, three volume icons, the theme's brightness icon)"
else
	fail "the volume/brightness overlay is incomplete:$_osd"
fi
if have hayato-notify; then
	ok "the overlay can carry its icon and its level bar (hayato-notify)"
elif [ -r "$HOME/.config/mako/config" ]; then
	if grep -qs '^icons=1' "$HOME/.config/mako/config" &&
		grep -qs '^progress-color=' "$HOME/.config/mako/config"; then
		ok "the overlay can carry its icon and its level bar (mako icons=1, progress-color)"
	else
		warn "mako/config loses icons=1 or progress-color: the overlay shows text only"
	fi
fi

# Both steps have to be in a form brightnessctl accepts.  A delta written with a
# leading hyphen is read by its getopt as an option ("invalid option -- '5'"), so
# `osd brightness down` returns 1, changes nothing and raises the error card while
# `up` works: one direction only, and the helper reads perfectly.  The stub
# records the arguments the helper really passes, so nothing is written and the
# helper's own code is what runs.
_osd_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-osd.XXXXXX" 2>/dev/null || true)
if [ -n "$_osd_tmp" ] && [ -x "$HOME/.config/bin/osd" ]; then
	printf '%s\n' '#!/bin/sh' 'printf "%s\n" "$*" >>"$OSD_TEST_LOG"' >"$_osd_tmp/brightnessctl"
	printf '%s\n' '#!/bin/sh' 'exit 0' >"$_osd_tmp/notify-send"
	chmod +x "$_osd_tmp/brightnessctl" "$_osd_tmp/notify-send"
	(
		export PATH="$_osd_tmp:$PATH" OSD_TEST_LOG="$_osd_tmp/args"
		: >"$_osd_tmp/args"
		"$HOME/.config/bin/osd" brightness down >/dev/null 2>&1 || true
		"$HOME/.config/bin/osd" brightness up >/dev/null 2>&1 || true
	)
	_osd_steps=$(grep -- '^set ' "$_osd_tmp/args" | tr '\n' ' ')
	_osd_steps=${_osd_steps% }
	if grep -q -- '^set -' "$_osd_tmp/args"; then
		fail "bin/osd passes brightnessctl a step starting with a hyphen ($_osd_steps): getopt reads it as an option, so that direction does nothing"
	elif [ "$(grep -c -- '^set ' "$_osd_tmp/args")" -lt 2 ]; then
		fail "bin/osd asks brightnessctl for fewer than two steps (${_osd_steps:-none}): a key changes nothing"
	else
		ok "both brightness directions pass a step brightnessctl accepts ($_osd_steps)"
	fi
	rm -rf "$_osd_tmp"
fi

# The night light is one helper now: the login line, the Settings switch and
# the after-resume hook all ask it, so a raw `exec wlsunset` and the switch's own
# copy of the coordinates are both regressions. The resume has to run after the
# screensaver kill, and that kill has to be bracketed: swayidle runs the chain
# with `/bin/sh -c`, whose own command line contains the pattern, so
# `pkill -f org.hayato.screensaver` kills the shell before `night-light resume`
# runs and the screen wakes at daylight colour while the switch says on.
_nl_cfg=/etc/sway/config.d/23-hayato-screensaver.conf
_night_light=""
[ -x "$HOME/.config/bin/night-light" ] || _night_light="$_night_light bin/night-light"
grep -qs '^exec .*/night-light login' /etc/sway/config ||
	_night_light="$_night_light config(night-light-login)"
grep -qs 'after-resume .*night-light resume' "$_nl_cfg" ||
	_night_light="$_night_light config.d/23-hayato-screensaver.conf(resume)"
settings_runs 'night-light apply' ||
	_night_light="$_night_light settings(start)"
if [ -x "$HOME/.config/bin/night-light" ]; then
	case $("$HOME/.config/bin/night-light" status 2>/dev/null || true) in
	on\ *|off|off\ *) ;;
	*) _night_light="$_night_light bin/night-light(status)" ;;
	esac
fi
if [ -z "$_night_light" ]; then
	ok "night light wired (helper, login line, after-resume, Settings switch)"
else
	fail "night light incomplete:$_night_light (the screen never warms, or it stays at daylight after a resume)"
fi
if grep -qs '^exec .*wlsunset' /etc/sway/config; then
	fail "/etc/sway/config starts wlsunset directly (the night-light helper is bypassed: the switch and the after-resume hook do not know the mode)"
fi
if grep -q 'after-resume .*pkill -f org\.hayato\.screensaver' "$_nl_cfg" 2>/dev/null; then
	fail "idle chain uses an unbracketed pkill -f org.hayato.screensaver (it matches its own sh -c and kills the chain before night-light resume)"
fi

# The status line is what the Settings switch and the bar read, and the four
# answers are distinct: off, off schedule (the client died), on warm, off warm.
# A fake pgrep makes the process half deterministic; the state file is the
# other half, in a private runtime directory.
_nl_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-night-light-probe.XXXXXX" 2>/dev/null || true)
if [ -n "$_nl_tmp" ] && [ -x "$HOME/.config/bin/night-light" ]; then
	mkdir -p "$_nl_tmp/run" "$_nl_tmp/bin"
	printf '%s\n' '#!/bin/sh' 'exit "${FAKE_WLSUNSET:-1}"' >"$_nl_tmp/bin/pgrep"
	printf '%s\n' '#!/bin/sh' 'exit 0' >"$_nl_tmp/bin/pkill"
	chmod +x "$_nl_tmp/bin/pgrep" "$_nl_tmp/bin/pkill"
	_nl_state="$_nl_tmp/run/hayato-night-light"
	_nl_off=$(XDG_RUNTIME_DIR="$_nl_tmp/run" PATH="$_nl_tmp/bin:$PATH" FAKE_WLSUNSET=1 \
		"$HOME/.config/bin/night-light" status 2>/dev/null || true)
	printf 'schedule\n' >"$_nl_state"
	_nl_off_schedule=$(XDG_RUNTIME_DIR="$_nl_tmp/run" PATH="$_nl_tmp/bin:$PATH" FAKE_WLSUNSET=1 \
		"$HOME/.config/bin/night-light" status 2>/dev/null || true)
	printf 'warm\n' >"$_nl_state"
	_nl_on=$(XDG_RUNTIME_DIR="$_nl_tmp/run" PATH="$_nl_tmp/bin:$PATH" FAKE_WLSUNSET=0 \
		"$HOME/.config/bin/night-light" status 2>/dev/null || true)
	_nl_off_warm=$(XDG_RUNTIME_DIR="$_nl_tmp/run" PATH="$_nl_tmp/bin:$PATH" FAKE_WLSUNSET=1 \
		"$HOME/.config/bin/night-light" status 2>/dev/null || true)
	if [ "$_nl_off" = off ] &&
		[ "$_nl_off_schedule" = 'off schedule' ] &&
		[ "$_nl_on" = 'on warm' ] &&
		[ "$_nl_off_warm" = 'off warm' ]; then
		ok "night-light status tells off, off schedule, on warm and off warm apart"
	else
		fail "night-light status states are wrong (off='$_nl_off' off-schedule='$_nl_off_schedule' on='$_nl_on' off-warm='$_nl_off_warm'): the switch and the bar cannot tell a dead client from a chosen mode"
	fi
	rm -rf "$_nl_tmp"
fi
# The Sunset place comes from the timezone (zone.tab), `lat=`/`lon=` in the
# conf override it, and an unknown zone falls back to a fixed schedule: never
# one person's city.
_nl_where_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-night-light-where.XXXXXX" 2>/dev/null || true)
if [ -n "$_nl_where_tmp" ] && [ -x "$HOME/.config/bin/night-light" ]; then
	mkdir -p "$_nl_where_tmp/hayato" "$_nl_where_tmp/zi"
	printf 'XX\t+4024-00341\tTest/Place\n' >"$_nl_where_tmp/zi/zone.tab"
	_nl_w_tz=$(TZ=Test/Place HAYATO_ZONEINFO_DIR="$_nl_where_tmp/zi" XDG_CONFIG_HOME="$_nl_where_tmp" \
		"$HOME/.config/bin/night-light" where 2>/dev/null || true)
	printf 'lat=10.5\nlon=-20\n' >"$_nl_where_tmp/hayato/night-light.conf"
	_nl_w_conf=$(TZ=Test/Place HAYATO_ZONEINFO_DIR="$_nl_where_tmp/zi" XDG_CONFIG_HOME="$_nl_where_tmp" \
		"$HOME/.config/bin/night-light" where 2>/dev/null || true)
	rm -f "$_nl_where_tmp/hayato/night-light.conf"
	_nl_w_none=$(TZ=Nowhere/Zone HAYATO_ZONEINFO_DIR="$_nl_where_tmp/zi" XDG_CONFIG_HOME="$_nl_where_tmp" \
		"$HOME/.config/bin/night-light" where 2>/dev/null || true)
	if [ "$_nl_w_tz" = '40.4000 -3.6833 timezone' ] &&
		[ "$_nl_w_conf" = '10.5 -20 config' ] &&
		[ "$_nl_w_none" = 'none none fixed' ]; then
		ok "night-light places the sunset by timezone, lat/lon override, fixed-time fallback"
	else
		fail "night-light where is wrong (tz='$_nl_w_tz' conf='$_nl_w_conf' none='$_nl_w_none')"
	fi
	rm -rf "$_nl_where_tmp"
fi
grep -qs 'wlsunset .*-l 20\.67' "$HOME/.config/bin/night-light" 2>/dev/null &&
	fail "night-light hard-codes Guadalajara coordinates again"

# The mode/warmth file is what the Settings row writes and the login line
# reads. `config` is the read-back, so a parser change cannot silently flip
# sunset to warm or ignore the Kelvin value.
_nl_conf_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-night-light-conf.XXXXXX" 2>/dev/null || true)
if [ -n "$_nl_conf_tmp" ] && [ -x "$HOME/.config/bin/night-light" ]; then
	mkdir -p "$_nl_conf_tmp/hayato"
	printf 'mode=warm\nwarmth=3500\n' >"$_nl_conf_tmp/hayato/night-light.conf"
	_nl_conf=$(XDG_CONFIG_HOME="$_nl_conf_tmp" "$HOME/.config/bin/night-light" config 2>/dev/null || true)
	if [ "$_nl_conf" = 'mode=warm warmth=3500' ]; then
		ok "night-light config reads the mode and warmth Settings writes"
	else
		fail "night-light config read '$_nl_conf', not 'mode=warm warmth=3500': the Settings row and the login line would disagree"
	fi
	rm -rf "$_nl_conf_tmp"
fi

# Notification and clipboard settings are read by the helpers, not by the
# Settings window. Ask each helper to read a private config so a parser change
# cannot silently ignore the value the menu writes.
_nc_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-notify-clip-probe.XXXXXX" 2>/dev/null || true)
if [ -n "$_nc_tmp" ]; then
	mkdir -p "$_nc_tmp/notify/hayato" "$_nc_tmp/clip/hayato" "$_nc_tmp/bin"
	printf 'default_timeout=8000\nmax_visible=3\ncard_width=380\nhistory_limit=500\n' \
		>"$_nc_tmp/notify/hayato/notify.conf"
	_notify_cfg=$(XDG_CONFIG_HOME="$_nc_tmp/notify" hayato-notify --config 2>/dev/null || true)
	if [ "$_notify_cfg" = 'default_timeout=8000 max_visible=3 card_width=380 history_limit=500 group_by_sender=yes collapse_repeats=yes' ]; then
		ok "hayato-notify reads the settings file the Settings menu writes"
	else
		fail "hayato-notify --config read '$_notify_cfg': the notification settings would be ignored"
	fi
	_control_usage=$(timeout 2 hayato-notify --control nope 2>&1 || true)
	case "$_control_usage" in
	*"unknown control word"*) ok "hayato-notify has the keyboard control client" ;;
	*) fail "hayato-notify --control is missing: the notification keys would do nothing" ;;
	esac
	_keys_conf=${DESKTOP_REPO:+$DESKTOP_REPO/uis/sway/files/etc/sway/config.d/24-keys.conf}
	[ -r "$_keys_conf" ] || _keys_conf="$HOME/.config/sway/config.d/24-keys.conf"
	[ -r "$_keys_conf" ] || _keys_conf=/etc/sway/config.d/24-keys.conf
	if grep -qs -- '--control act-newest' "$_keys_conf" &&
		grep -qs -- '--control dismiss-newest' "$_keys_conf" &&
		grep -qs -- '--control dismiss-all' "$_keys_conf"; then
		ok "the notification keys act on the newest card, dismiss it, or clear the stack"
	else
		fail "notification control keybindings are missing (Alt+comma family)"
	fi
	printf 'enabled=no\n' >"$_nc_tmp/clip/hayato/clipboard.conf"
	printf '%s\n' '#!/bin/sh' 'exit 1' >"$_nc_tmp/bin/pgrep"
	chmod +x "$_nc_tmp/bin/pgrep"
	_clip_status=$(XDG_CONFIG_HOME="$_nc_tmp/clip" PATH="$_nc_tmp/bin:$PATH" \
		"$HOME/.config/bin/hayato-clipboard" status 2>/dev/null || true)
	_clip_conf=${DESKTOP_REPO:+$DESKTOP_REPO/uis/sway/files/etc/sway/config.d/27-clipboard.conf}
	[ -r "$_clip_conf" ] || _clip_conf=/etc/sway/config.d/27-clipboard.conf
	if [ "$_clip_status" = 'enabled=no running=no' ] &&
		grep -qs 'hayato-clipboard' "$_clip_conf"; then
		ok "clipboard history can be paused and its watcher goes through the helper"
	else
		fail "clipboard helper/config is wrong (status='$_clip_status'): Settings cannot pause history"
	fi
	rm -rf "$_nc_tmp"
fi

# The Settings rows that open the existing system pickers. A lost row is a
# feature nobody can find from the menu, even though the helper is installed.
_settings_missing=""
for _settings_row in hayato-dns hayato-ssh hayato-tz touchpad.conf reduced-motion.conf localectl hostnamectl xdg-mime chpasswd notify.conf clipboard.conf 35-workspaces.conf; do
	settings_runs "$_settings_row" || _settings_missing="$_settings_missing $_settings_row"
done
settings_runs "hayato menu software --tab updates" || _settings_missing="$_settings_missing software-updates"
settings_runs "hayato menu software --tab cleanup" || _settings_missing="$_settings_missing software-cleanup"
if [ -z "$_settings_missing" ]; then
	ok "Settings exposes DNS, SSH, date & time, updates, storage, touchpad, reduced motion, language, hostname, default apps, password, notifications, clipboard history and per-monitor workspaces"
else
	fail "Settings lost row(s):$_settings_missing (the helper is installed but the menu cannot reach it)"
fi
_settings_sections="$(hayato menu settings --sections 2>/dev/null || true)"
_settings_sections_missing=""
for _settings_section in network display-sound appearance input power-idle system accessibility; do
	awk -F'\t' -v want="$_settings_section" '$1 == want { found = 1 } END { exit !found }' \
		<<<"$_settings_sections" || _settings_sections_missing="$_settings_sections_missing $_settings_section"
done
if [ -z "$_settings_sections_missing" ]; then
	ok "Settings has the seven sections (network, display-sound, appearance, input, power-idle, system, accessibility)"
else
	fail "Settings lost section(s):$_settings_sections_missing (the menu is flat or a section vanished)"
fi
# Appearance must expose the theme, wallpaper, bar and window-effect rows, and
# its status must read the same file the menu writes.
_settings_rows="$(hayato menu settings --rows 2>/dev/null || true)"
_settings_appearance_missing=""
for _appearance_row in wallpaper wallpaper-next wallpaper-theme bar-position bar-density bar-modules corners shadows blur animations; do
	awk -F'\t' -v want="$_appearance_row" '$1 == want { found = 1 } END { exit !found }' \
		<<<"$_settings_rows" || _settings_appearance_missing="$_settings_appearance_missing $_appearance_row"
done
if [ -z "$_settings_appearance_missing" ]; then
	ok "Appearance exposes theme, wallpaper, bar and window effects"
else
	fail "Appearance lost row(s):$_settings_appearance_missing"
fi
_appearance_status=$(hayato menu settings --status 2>/dev/null || true)
case "$_appearance_status" in
*"Appearance:"*) ok "Appearance status reads the effects and bar state" ;;
*) fail "hayato menu settings --status does not name Appearance" ;;
esac
# The idle/lock setting is a user-level override of the system swayidle chain.
# The helper must exist, the login drop-in must start it, and its config reader
# must answer the defaults and a written file without starting swayidle.
_idle_bin="$HOME/.config/bin/hayato-idle"
_idle_dropin="$HOME/.config/sway/config.d/36-idle.conf"
if [ -x "$_idle_bin" ] && grep -qs 'hayato-idle start' "$_idle_dropin"; then
	_idle_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-idle-probe.XXXXXX" 2>/dev/null || true)
	if [ -n "$_idle_tmp" ]; then
		mkdir -p "$_idle_tmp/empty" "$_idle_tmp/custom/hayato"
		printf 'screen_off=60\nlock=120\ndpms=180\n' >"$_idle_tmp/custom/hayato/idle.conf"
		_idle_default=$(XDG_CONFIG_HOME="$_idle_tmp/empty" "$_idle_bin" status 2>/dev/null || true)
		_idle_custom=$(XDG_CONFIG_HOME="$_idle_tmp/custom" "$_idle_bin" status 2>/dev/null || true)
		if [ "$_idle_default" = 'screen_off=150 lock=300 dpms=360' ] &&
			[ "$_idle_custom" = 'screen_off=60 lock=120 dpms=180' ]; then
			ok "idle/lock reads its config and defaults to the system 150/300/360 s"
		else
			fail "idle/lock status is wrong (default='$_idle_default' custom='$_idle_custom'): the Settings row would show or apply the wrong timeouts"
		fi
		rm -rf "$_idle_tmp"
	fi
else
	fail "idle/lock incomplete (bin/hayato-idle or config.d/36-idle.conf): the Settings row cannot change the swayidle chain"
fi

# The bug the guard in hayato-screensaver exists for: a saver left running under
# an active lock animates to nobody and spends CPU (it used to do exactly that
# for the 150 s between the two timers).
if pgrep -x swaylock >/dev/null 2>&1 && pgrep -f org.hayato.screensaver >/dev/null 2>&1; then
	warn "the idle screen is running under swaylock (invisible CPU; it should have refused)"
fi

# The CLI tools of packages/tools.list, wired by /etc/profile.d/90-cli-tools.sh
# and ~/.bashrc.  A missing binary is the quietest kind of breakage: the alias is
# simply not defined and `ls` silently falls back to coreutils, so this is a FAIL
# and not a warning.
_missing_tools=""
for _c in eza bat fd rg fzf zoxide starship tldr btop fastfetch inxi tmux \
	lazygit gum curl unzip whois socat inotifywait qrencode zbarimg tesseract \
	ffmpeg node npm col man; do
	have "$_c" || _missing_tools="$_missing_tools $_c"
done
[ -r "$HOME/.bashrc" ] || _missing_tools="$_missing_tools .bashrc"
[ -r /etc/profile.d/90-cli-tools.sh ] || _missing_tools="$_missing_tools profile.d/90-cli-tools.sh"
[ -r "$HOME/.config/starship.toml" ] || _missing_tools="$_missing_tools .config/starship.toml"
if [ -z "$_missing_tools" ]; then
	ok "CLI tools complete (eza, bat, fd, rg, fzf, zoxide, starship, btop, ...)"
else
	fail "CLI tools incomplete:$_missing_tools"
fi

# No accessibility bus (HI-008): while at-spi2-core is absent the profile
# exports NO_AT_BRIDGE/GTK_A11Y so GTK windows and portals stop logging a bus
# error on every start; with the launcher installed it must export nothing.
_a11y_profile=/etc/profile.d/90-cli-tools.sh
[ -n "$DESKTOP_REPO" ] && [ -r "$DESKTOP_REPO/uis/sway/files/etc/profile.d/90-cli-tools.sh" ] &&
	_a11y_profile="$DESKTOP_REPO/uis/sway/files/etc/profile.d/90-cli-tools.sh"
if [ -r "$_a11y_profile" ]; then
	_a11y=$(env -u NO_AT_BRIDGE HOME="${HOME:-/tmp}" sh -c '. "$1" >/dev/null 2>&1; printf %s "${NO_AT_BRIDGE:-}"' sh "$_a11y_profile")
	if [ -x /usr/libexec/at-spi-bus-launcher ]; then
		[ -z "$_a11y" ] && ok "at-spi2-core is installed and the profile leaves the accessibility bridge on" ||
			fail "the profile disables the accessibility bridge although at-spi2-core is installed"
	else
		[ "$_a11y" = 1 ] && ok "no accessibility bus: the profile sets NO_AT_BRIDGE=1 (no bus error per GTK start)" ||
			fail "at-spi2-core is absent but the profile does not set NO_AT_BRIDGE=1: every GTK start logs a bus error"
	fi
fi

# The prompt is a page of private-use codepoints, and a glyph no installed font
# draws is a missing-glyph box in the terminal - no log line, no error, and the
# same prompt can look whole in one emulator and broken in another.  That is not
# hypothetical: the `$os` block of the upstream prompt asked for Nerd Fonts v3
# `nf-md` glyphs (Linux U+F033D, Debian U+F08DA, ...), which live in plane 15 and
# which no package in forky provides because fonts-nerd-symbols is DFSG-stripped;
# 14 of its 44 codepoints had no font at all.  The quieter half is the second
# question: a codepoint that only some *other* family has is drawn from
# fontconfig's dynamic fallback at that family's size, so the icon comes out
# smaller than the cell next to it (foot draws the listed fonts first, in order).
# Both are asked of fontconfig, per codepoint, against the chain foot is given.
if [ ! -r "$HOME/.config/starship.toml" ]; then
	: # the CLI tools check above already FAILs on the missing file
elif ! have fc-list || ! have perl; then
	skip "fc-list or perl is missing: cannot confirm that every prompt glyph has a font"
else
	_star_cps=$(perl -CSD -ne 'while (/([\x{E000}-\x{F8FF}\x{F0000}-\x{FFFFD}])/g) { printf "%X\n", ord($1) }' \
		"$HOME/.config/starship.toml" 2>/dev/null | sort -u)
	_star_footfonts=$(sed -n 's/^[[:space:]]*font[[:space:]]*=[[:space:]]*//p' "$HOME/.config/foot/foot.ini" 2>/dev/null |
		tr ',' '\n' | sed 's/:.*//; s/^[[:space:]]*//; s/[[:space:]]*$//')
	_star_nofont="" _star_offchain="" _star_count=0
	for _cp in $_star_cps; do
		_star_count=$((_star_count + 1))
		_star_fams=$(fc-list ":charset=$_cp" family 2>/dev/null | cut -d, -f1 | sort -u)
		if [ -z "$_star_fams" ]; then
			_star_nofont="$_star_nofont U+$_cp"
			continue
		fi
		_star_listed=no
		while IFS= read -r _f; do
			[ -n "$_f" ] || continue
			if grep -qxF -- "$_f" <<<"$_star_fams"; then
				_star_listed=yes
				break
			fi
		done <<<"$_star_footfonts"
		[ "$_star_listed" = yes ] ||
			_star_offchain="$_star_offchain U+$_cp($(paste -sd/ - <<<"$_star_fams"))"
	done
	if [ -n "$_star_nofont" ]; then
		fail "the prompt asks for glyph(s) no installed font draws:$_star_nofont (fc-list :charset= answers nothing, so the terminal can only draw a missing-glyph box)"
	elif [ -n "$_star_offchain" ]; then
		warn "prompt glyph(s)$_star_offchain come from a family $HOME/.config/foot/foot.ini does not list: foot draws them from fontconfig's fallback at that family's size, so they render small (add the family to font=)"
	else
		ok "all $_star_count private-use glyphs of the prompt are drawn by fonts foot is given"
	fi
fi

if [ -r "$HOME/.config/foot/foot.ini" ]; then
	if grep -rqsE '^[[:space:]]*selection-target[[:space:]]*=[[:space:]]*(both|clipboard)' "$HOME/.config/foot/foot.ini"; then
		ok "foot automatically copies selection to clipboard (selection-target=both)"
	else
		fail "foot does not auto-copy selection: selection-target=both is missing from $HOME/.config/foot/foot.ini"
	fi
fi

# Non-Latin coverage in one question.  A file name, a web page or an EPUB in
# Arabic is a row of boxes when no installed font claims the script, and nothing
# logs it.  fonts-noto-core is the package that answers for Arabic, Hebrew,
# Devanagari, Thai and the rest of the non-CJK set; CJK is a documented
# `apt install` in 04-software.md (fonts-noto-cjk is 91 MB), so its absence is
# not a failure here.
if have fc-list; then
	_nl=$(fc-list :lang=ar 2>/dev/null)
	if [ -n "$_nl" ]; then
		ok "non-Latin text has a font (Arabic, Hebrew, Indic; CJK is an install away)"
	else
		warn "fc-list :lang=ar finds nothing: Arabic, Hebrew and Indic text render as boxes (package fonts-noto-core)"
	fi
fi

# The editors. /usr/bin/vi is the part that goes missing on its own: it is an
# update-alternatives link that vim's postinst registers, so a `vim` installed
# without its postinst running leaves `vim` working and `vi` absent, which only
# the script that calls vi notices.
_editors=""
for _c in nvim vim vi nano; do
	have "$_c" || _editors="$_editors $_c"
done
if [ -z "$_editors" ]; then
	ok "editors installed (nvim, vim, vi, nano)"
else
	fail "editor(s) missing:$_editors"
fi
# $EDITOR is what eff, `git commit` and `crontab -e` open, and it comes from
# /etc/profile.d/90-cli-tools.sh - which a session started by greetd does not
# source, so the question is asked of a login shell instead of this environment.
_editor=$(bash -lc 'printf %s "${EDITOR:-}"' 2>/dev/null || true)
if [ "$_editor" = nvim ]; then
	ok "EDITOR is nvim (eff, git commit, crontab -e)"
else
	warn "a login shell has EDITOR='${_editor:-unset}': eff and git open nano instead of nvim"
fi

# `ls` is the one people notice.  Ask an interactive bash what the alias is -
# that also proves ~/.bashrc is read at all - and match with a case statement:
# `producer | grep -q` is the pipefail trap this script documents at the top.
_ls_alias="$(bash -ic 'alias ls' 2>/dev/null || true)"
case "$_ls_alias" in
	*eza*) ok "ls is eza in an interactive shell" ;;
	*) warn "ls is not eza (alias: ${_ls_alias:-none}); ~/.bashrc is not being read" ;;
esac
# zoxide appends its hook to PROMPT_COMMAND and starship replaces it, so the
# init has to come last or the first `cd -` prints "zoxide: detected a possible
# configuration issue" and no jump is recorded. awk exits on the first match
# instead of feeding a pipe, so the script's pipefail rule is not at risk.
_zhook=$(awk '/zoxide init bash/ { print NR; exit }' "$HOME/.bashrc" 2>/dev/null || true)
_zstarship=$(awk '/starship init bash/ { print NR; exit }' "$HOME/.bashrc" 2>/dev/null || true)
if [ -n "$_zhook" ] && [ -n "$_zstarship" ] && [ "$_zhook" -gt "$_zstarship" ] &&
	grep -qs 'builtin cd -' "$HOME/.bashrc"; then
	ok "zoxide initialises after starship and cd - stays bash's (hook survives)"
else
	warn "~/.bashrc initialises zoxide before starship or lost zd's cd -: zoxide's hook is dropped"
fi

# The launcher is hayato menu apps (spec 012), the window switcher is
# hayato menu window, and the command palette is hayato menu run.
# Rofi has been retired from the shipping image (spec 014).
if command -v hayato >/dev/null 2>&1; then
	ok "launcher complete (native framework: hayato menu apps/window/run)"
else
	fail "launcher incomplete: hayato binary is missing"
fi

# The Search key (Super_L tap) opens the Menu (hardware alias of Alt+Space, R27).
# F20, Super_L+Mod1, and Super_L+Shift are intentionally left unbound for one
# release after folding file search into Files · Find (Alt+Ctrl+G).
if grep -qs 'Super_L exec .*bar-menu' "$HOME/.config/sway/config"; then
	ok "the Search key opens the Menu (bar-menu, hardware alias of Alt+Space)"
else
	fail "the Search key does not run 'bar-menu' in ~/.config/sway/config (R27)"
fi
if grep -qs 'F20 exec \|Super_L+Mod1 exec \|Super_L+Shift exec ' "$HOME/.config/sway/config"; then
	fail "freed Search chords (F20 / Super_L+Mod1 / Super_L+Shift) must stay unbound in ~/.config/sway/config (R27)"
else
	ok "freed Search chords stay unbound (R27)"
fi

# Alt+D stays the launcher even though the Search key opens the same menu: an
# overlay that unbinds it takes away the launcher key that does not go through
# keyd, and it reads as a key that does nothing.
if grep -qs '^unbindsym Mod1+d' "$HOME/.config/sway/config"; then
	fail "~/.config/sway/config still unbinds Alt+d: the launcher is gone"
else
	ok "Alt+d is not unbound (the launcher stays on \$mod+d)"
fi
grep -qs 'bindsym \$mod+d exec' /etc/sway/config.d/19-launcher.conf ||
	fail "/etc/sway/config.d/19-launcher.conf has no \$mod+d binding: Alt+d has nothing to run"

# The three search questions and the opener are the binary (spec 009): the
# list (Alt+Ctrl+F, Alt+Search), the walk (Search+Shift), the text inside the
# files (Alt+Ctrl+G) and what a double click or xdg-open runs. The old script
# names are links to /usr/bin/hayato, so the keys did not change - and a name
# that is a script again, or a link to something else, is the old surface
# back with a different opener table. Grepping a link to an ELF would match
# strings in the binary and prove nothing, so the binary is asked instead:
# `--help` lists the commands and `--symlinks` the links it installs.
_fs_help=$(hayato --help 2>/dev/null || :)
_fs_links=$(hayato --symlinks 2>/dev/null || :)
for _fs in "hayato-files:menu files" "hayato-find:menu find" "hayato-grep:menu grep" "hayato-view:open"; do
	_fs_name=${_fs%%:*}
	_fs_cmd=${_fs#*:}
	if ! grep -q "^  $_fs_cmd  " <<<"$_fs_help"; then
		fail "hayato has no \`$_fs_cmd\` (hayato --help): $_fs_name has nothing to run"
	elif [ "$(readlink -f "$HOME/.config/bin/$_fs_name" 2>/dev/null)" != /usr/bin/hayato ]; then
		fail "~/.config/bin/$_fs_name is not a link to /usr/bin/hayato: the old script, or nothing, answers it"
	elif ! grep -q "^$_fs_name	$_fs_cmd\$" <<<"$_fs_links"; then
		fail "hayato --symlinks does not install $_fs_name -> $_fs_cmd"
	else
		ok "$_fs_name is \`hayato $_fs_cmd\` (spec 009)"
	fi
done
# The walk and the list's --search need fd; without it both say so in the
# window, which still reads as a search that found nothing.
if have fd || have fdfind; then
	ok "file search available (fd), which the list's --search and the walk run"
else
	fail "fd is missing (package fd-find): Alt+Search and Search+Shift have nothing to walk with"
fi
# The preview's pictures are the XDG large thumbnails (256 px). A cache that
# cannot be written is a pane that says "making the thumbnail" for ever.
# The report changes nothing, so a cache that does not exist yet is judged by
# the nearest folder that does: the thumbnailer creates the rest.
_fs_cache="${XDG_CACHE_HOME:-$HOME/.cache}/thumbnails/large"
_fs_dir=$_fs_cache
while [ ! -d "$_fs_dir" ] && [ "$_fs_dir" != / ]; do _fs_dir=$(dirname "$_fs_dir"); done
if [ -w "$_fs_dir" ]; then
	ok "the preview's thumbnail cache is writable ($_fs_cache)"
else
	fail "$_fs_cache is not writable: the file preview can never show a picture"
fi

# Files · Find (Alt+Ctrl+G) replaces Search+Shift as the global file search key (R27).
if grep -qs 'Ctrl+g exec .*hayato menu files --tab find' /etc/sway/config.d/24-keys.conf; then
	ok "Alt+Ctrl+G opens Files · Find (R27)"
else
	fail "Alt+Ctrl+G is not bound to 'hayato menu files --tab find' in /etc/sway/config.d/24-keys.conf"
fi
if [ -f /etc/keyd/default.conf ]; then
	if grep -qs '^leftmeta = f20$' /etc/keyd/default.conf; then
		ok "keyd maps Alt+Search to F20"
	else
		fail "/etc/keyd/default.conf does not map leftmeta = f20: holding Alt and tapping Search does nothing"
	fi
else
	skip "/etc/keyd/default.conf not installed (board-specific keyboard mapping)"
fi

# Search inside files (Alt+Ctrl+G) is the other half of the file search (Alt+Search):
# the list finds a file by its name, grep by what is written in it. Two things
# take it away and neither says so - a missing binding (the key does nothing)
# or a missing ripgrep (the window says so, and it reads as "no matches").
if grep -rqsE 'Ctrl\+g exec .*(hayato-grep|hayato menu files --tab (find|contents))' /etc/sway/config.d/; then
	ok "Alt+Ctrl+G opens Files search (Files · Find / Contents)"
else
	fail "no 'Ctrl+g exec ...hayato menu files --tab find' binding in /etc/sway/config.d/: the key does nothing"
fi
have rg && ok "ripgrep present, which the search inside files runs" ||
	fail "ripgrep is missing (package ripgrep): Alt+Ctrl+G finds nothing"

# Download (the root menu and the launcher) is yt-dlp plus the two things that
# make it useful: ffmpeg to merge a video stream with its audio, and node as the
# JavaScript runtime /etc/yt-dlp.conf names for YouTube's challenges. Without node
# yt-dlp still runs and warns that "some formats may be missing", which reads as a
# site problem instead of a missing package.
_missing_dl=""
for _c in yt-dlp ffmpeg node; do have "$_c" || _missing_dl="$_missing_dl $_c"; done
[ -x "$HOME/.config/bin/hayato-download" ] || _missing_dl="$_missing_dl bin/hayato-download"
if [ -z "$_missing_dl" ]; then
	ok "download complete (yt-dlp, ffmpeg, node, hayato-download)"
else
	fail "download incomplete:$_missing_dl (the row opens a menu that cannot fetch)"
fi
grep -qs 'js-runtimes node' /etc/yt-dlp.conf && ok "yt-dlp is told to use node (JS runtimes)" ||
	warn "/etc/yt-dlp.conf does not name node: yt-dlp logs 'JS runtimes: none' and YouTube may withhold formats"

# The home folders the manual and the menus name (Documents, Downloads, Music,
# Videos) are created by rootfs-setup.sh rather than shipped in the tree, because
# git cannot carry an empty directory. A missing Downloads only moves the download
# (hayato-download creates it), so this warns instead of failing.
_missing_home=""
for _d in Documents Downloads Music Videos; do
	[ -d "$HOME/$_d" ] || _missing_home="$_missing_home $_d"
done
[ -z "$_missing_home" ] && ok "the home folders are there (Documents, Downloads, Music, Videos)" ||
	warn "home folders missing:$_missing_home (rootfs-setup.sh creates them; a download recreates Downloads)"

# The file list's Tab action hands the row to bin/hayato-file-actions, which
# is still a script: without it the key says the actions menu did not start.
_missing_actions=""
for _c in tar unzip ffmpeg udisksctl; do have "$_c" || _missing_actions="$_missing_actions $_c"; done
[ -x "$HOME/.config/bin/hayato-file-actions" ] || _missing_actions="$_missing_actions bin/hayato-file-actions"
if [ -z "$_missing_actions" ]; then
	ok "the file actions have their tools (tar, unzip, ffmpeg, udisksctl)"
else
	fail "file actions incomplete:$_missing_actions (Tab offers rows that cannot run)"
fi

