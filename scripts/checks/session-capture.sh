#!/bin/bash
# shellcheck shell=bash disable=SC2088,SC2154
# Sourced by scripts/check-desktop.sh (/usr/libexec/hayato/check/30-desktop.sh).

# The capture menu (Alt+Ctrl+C) is a list over external tools: grimshot for the
# screenshot, swappy to annotate, tesseract and zbarimg to read a region, and
# wf-recorder for the one action that outlives the menu. A missing binary is a
# row that does nothing when chosen, and a missing script is a key that does
# nothing at all, so both are FAILs.
_missing_capture=""
for _c in grimshot grim slurp tesseract zbarimg qrencode swappy wf-recorder; do
	have "$_c" || _missing_capture="$_missing_capture $_c"
done
for _s in hayato-capture hayato-qr screenshot; do
	[ -x "$HOME/.config/bin/$_s" ] || _missing_capture="$_missing_capture bin/$_s"
done
if [ -z "$_missing_capture" ]; then
	ok "capture menu complete (grimshot, swappy, tesseract, zbarimg, wf-recorder, qrencode)"
else
	fail "capture menu incomplete:$_missing_capture (Alt+Ctrl+C loses those rows)"
fi

# Screenshots land in ~/Pictures/Screenshots/<date>/, and grimshot only knows that
# when it is called through bin/screenshot: grimshot itself writes to $HOME on this
# image (there is no user-dirs.dirs), so one key that calls it directly drops the
# picture among the dotfiles again - which was the report.
# (`hayato menu capture`'s `screenshot_argv` is verified by
# `system::capture::tests::screenshot_uses_wrapper_in_config_bin`.)
grep -qs 'bin/screenshot' /etc/sway/config.d/90-screenshot-shortcuts.conf &&
	ok "the screenshot keys go through bin/screenshot" ||
	fail "90-screenshot-shortcuts.conf does not call bin/screenshot: the files land in \$HOME"
[ -z "$(grep -rs '^[[:space:]]*bindsym.*exec grimshot' /etc/sway/config.d/)" ] &&
	ok "no key calls grimshot directly" ||
	fail "a key calls grimshot directly: that screenshot lands in \$HOME"
if [ -r /usr/share/applications/org.hayato.screenshot-area.desktop ]; then
	grep -qsE '^Exec=([^[:space:]]*bin/)?screenshot([[:space:]]|$)' /usr/share/applications/org.hayato.screenshot-area.desktop &&
		ok "the Screenshot (area) launcher entry uses screenshot helper" ||
		fail "org.hayato.screenshot-area.desktop still runs grimshot: that entry saves into \$HOME"
fi

# A recording is a file of the screen, so two reported defects meet there: the
# pid Stop signals has to be wf-recorder itself (the old `eval ... &` saved the
# shell that wrapped it, and SIGINT went to the wrapper), and a card drawn while
# it runs is a card in the file (the persistent "Recording" toast sat in the
# top-right corner of every capture and looked like a broken region). The
# recorder is pure Rust now: the check reads the argv it builds, runs a fake
# session end to end, and then asks the notification daemon itself.
_rec_argv=$(hayato menu capture --argv "$HOME/Videos/a.mp4" 2>/dev/null || true)
_rec_argv_area=$(hayato menu capture --argv /tmp/a.mp4 "10,20 300x200" 2>/dev/null || true)
if [ "$(printf '%s\n' "$_rec_argv" | sed -n '1p')" = "wf-recorder" ] &&
	printf '%s\n' "$_rec_argv" | grep -qsx -- 'libx264' &&
	printf '%s\n' "$_rec_argv" | grep -qsx -- '-f' &&
	printf '%s\n' "$_rec_argv" | grep -qsx "$HOME/Videos/a.mp4"; then
	ok "the recorder is one argv (wf-recorder ... -f FILE), never a shell line"
else
	fail "hayato menu capture --argv is not wf-recorder's own argv: Stop cannot trust the pid"
fi
_rec_geom=$(printf '%s\n' "$_rec_argv_area" | awk '
	$0 == "-g" { g = NR }
	$0 == "-f" { f = NR }
	$0 == "10,20 300x200" { geom = NR }
	END { print (g && f && geom == g + 1 && g < f) ? "yes" : "no" }')
if [ "$_rec_geom" = "yes" ]; then
	ok "an area recording passes the slurp geometry as its own -g argument"
else
	fail "an area recording drops -g or puts it after the output file: the chosen region is not the recorded region"
fi

# The session itself: a fake `wf-recorder` (a script keeps `/proc/<pid>/comm`
# equal to its file name), a fake `slurp`, and a fake `busy` that records what
# it was told. The recorder writes the file named by `-f` and logs its argv, so
# the check can prove the area geometry reached the recorder itself.
_rec_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-record.XXXXXX" 2>/dev/null || true)
if [ -n "$_rec_tmp" ]; then
	mkdir -p "$_rec_tmp/bin" "$_rec_tmp/run/hayato-capture" "$_rec_tmp/home"
	cat >"$_rec_tmp/bin/wf-recorder" <<-'REC'
		#!/bin/sh
		trap 'exit 0' INT TERM
		out=""
		prev=""
		for arg in "$@"; do
			[ "$prev" = "-f" ] && out=$arg
			prev=$arg
		done
		printf '%s\n' "$*" >"${RECORDER_ARGV:?}"
		[ -n "$out" ] && printf 'fake recording\n' >"$out"
		while :; do sleep 0.1; done
	REC
	printf '#!/bin/sh\nprintf "10,20 300x200\\n"\n' >"$_rec_tmp/bin/slurp"
	printf '#!/bin/sh\nprintf "%%s\\n" "$*" >>"%s/busy.log"\n' "$_rec_tmp" >"$_rec_tmp/bin/busy"
	chmod +x "$_rec_tmp/bin/wf-recorder" "$_rec_tmp/bin/slurp" "$_rec_tmp/bin/busy"
	env HOME="$_rec_tmp/home" XDG_RUNTIME_DIR="$_rec_tmp/run" \
		PATH="$_rec_tmp/bin:$PATH" RECORDER_ARGV="$_rec_tmp/argv.log" \
		hayato menu capture --start area >/dev/null 2>&1 || true
	_rec_pid=$(cat "$_rec_tmp/run/hayato-capture/recording.pid" 2>/dev/null || true)
	_rec_file=$(cat "$_rec_tmp/run/hayato-capture/recording.file" 2>/dev/null || true)
	if [ -n "$_rec_pid" ] && [ "$(cat "/proc/$_rec_pid/comm" 2>/dev/null)" = "wf-recorder" ]; then
		ok "a recording saves the pid of wf-recorder itself (comm=wf-recorder)"
	else
		fail "a recording did not save a live wf-recorder pid (pid=${_rec_pid:-none}): Stop would signal the wrong process"
	fi
	if printf '%s\n' "$_rec_file" | grep -qs "^$_rec_tmp/home/Videos/hayato-.*\.mp4$"; then
		ok "the recording writes a timestamped mp4 under ~/Videos"
	else
		fail "the recording's output file is not ~/Videos/hayato-<date>-<time>.mp4 (${_rec_file:-none})"
	fi
	if grep -qs -- '-g 10,20 300x200' "$_rec_tmp/argv.log" 2>/dev/null; then
		ok "an area recording hands the slurp geometry to wf-recorder itself"
	else
		fail "the recorder never saw the slurp geometry: the chosen region is not the recorded region"
	fi
	_rec_status=$(env HOME="$_rec_tmp/home" XDG_RUNTIME_DIR="$_rec_tmp/run" \
		hayato menu capture --status 2>/dev/null || true)
	if printf '%s\n' "$_rec_status" | grep -qs '^recording'; then
		ok "hayato menu capture --status sees the live recorder"
	else
		fail "hayato menu capture --status does not see the recorder it just started (${_rec_status:-none})"
	fi
	if [ -n "$_rec_pid" ]; then
		env HOME="$_rec_tmp/home" XDG_RUNTIME_DIR="$_rec_tmp/run" PATH="$_rec_tmp/bin:$PATH" \
			hayato menu capture --stop-wait "$_rec_pid" "$_rec_file" >/dev/null 2>&1 || true
		_rec_after=$(env HOME="$_rec_tmp/home" XDG_RUNTIME_DIR="$_rec_tmp/run" \
			hayato menu capture --status 2>/dev/null || true)
		_rec_state=$(awk '{print $3}' "/proc/$_rec_pid/stat" 2>/dev/null || true)
		if [ "$_rec_after" = "idle" ] &&
			[ ! -e "$_rec_tmp/run/hayato-capture/recording.pid" ] &&
			{ [ -z "$_rec_state" ] || [ "$_rec_state" = "Z" ]; }; then
			ok "Stop finalises the recorder (SIGINT, then wait) and clears the state"
		else
			fail "Stop left the recorder or its state behind (status=${_rec_after:-?}, pid=$_rec_pid, state=${_rec_state:-gone})"
		fi
		if grep -qs 'end record' "$_rec_tmp/busy.log"; then
			ok "Stop reports the saved file only after the recorder is gone"
		else
			fail "Stop did not report the saved recording after the recorder exited"
		fi
	fi
	kill "$_rec_pid" 2>/dev/null || true
	rm -rf "$_rec_tmp"
else
	warn "could not make a fake recording session: the start/stop probe was skipped"
fi

# The webinar choices in ~/.config/hayato/record.conf: audio names a source
# (the default microphone or the default sink's monitor) and webcam starts an
# overlay. A fake pactl names the source, a fake mpv is the camera window and a
# fake swaymsg says it exists, so the check proves the recorder is handed
# --audio=<source> and that Stop ends the camera with the recorder.
_web_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-webinar.XXXXXX" 2>/dev/null || true)
if [ -n "$_web_tmp" ]; then
	mkdir -p "$_web_tmp/bin" "$_web_tmp/run/hayato-capture" "$_web_tmp/home/.config/hayato"
	cat >"$_web_tmp/bin/wf-recorder" <<-'REC'
		#!/bin/sh
		trap 'exit 0' INT TERM
		out=""
		prev=""
		for arg in "$@"; do
			[ "$prev" = "-f" ] && out=$arg
			prev=$arg
		done
		printf '%s\n' "$*" >"${RECORDER_ARGV:?}"
		[ -n "$out" ] && printf 'fake recording\n' >"$out"
		while :; do sleep 0.1; done
	REC
	cat >"$_web_tmp/bin/pactl" <<-'PACTL'
		#!/bin/sh
		case "$1" in
			get-default-source) printf 'fake_mic\n' ;;
			get-default-sink) printf 'fake_sink\n' ;;
			*) exit 1 ;;
		esac
	PACTL
	cat >"$_web_tmp/bin/mpv" <<-'MPV'
		#!/bin/sh
		printf '%s\n' "$*" >"${MPV_ARGV:?}"
		trap 'exit 0' INT TERM
		while :; do sleep 0.1; done
	MPV
	cat >"$_web_tmp/bin/swaymsg" <<-'SWAY'
		#!/bin/sh
		case "$*" in
			*get_tree*) printf '{"app_id":"hayato-webcam"}\n' ;;
			*get_workspaces*|*get_outputs*) printf '[{"focused":true,"rect":{"x":0,"y":0,"width":1366,"height":768}}]\n' ;;
			*) printf '[]\n' ;;
		esac
	SWAY
	cat >"$_web_tmp/bin/busy" <<-BUSY
		#!/bin/sh
		printf '%s\n' "\$*" >>"$_web_tmp/busy.log"
	BUSY
	chmod +x "$_web_tmp/bin/wf-recorder" "$_web_tmp/bin/pactl" \
		"$_web_tmp/bin/mpv" "$_web_tmp/bin/swaymsg" "$_web_tmp/bin/busy"
	_web_start() {
		env HOME="$_web_tmp/home" XDG_RUNTIME_DIR="$_web_tmp/run" \
			PATH="$_web_tmp/bin:$PATH" RECORDER_ARGV="$_web_tmp/argv.log" \
			MPV_ARGV="$_web_tmp/mpv.argv" \
			hayato menu capture --start >/dev/null 2>&1 || true
		_web_pid=$(cat "$_web_tmp/run/hayato-capture/recording.pid" 2>/dev/null || true)
		_web_file=$(cat "$_web_tmp/run/hayato-capture/recording.file" 2>/dev/null || true)
	}
	_web_stop() {
		if [ -n "${_web_pid:-}" ]; then
			env HOME="$_web_tmp/home" XDG_RUNTIME_DIR="$_web_tmp/run" \
				PATH="$_web_tmp/bin:$PATH" \
				hayato menu capture --stop-wait "$_web_pid" "$_web_file" >/dev/null 2>&1 || true
		fi
	}
	printf 'audio=mic\nwebcam=on\n' >"$_web_tmp/home/.config/hayato/record.conf"
	_web_start
	if grep -qs -- '--audio=fake_mic' "$_web_tmp/argv.log" 2>/dev/null; then
		ok "a microphone recording hands the default source to wf-recorder"
	else
		fail "a microphone recording did not pass --audio=<default source> to wf-recorder"
	fi
	if grep -qs -- 'hayato-webcam' "$_web_tmp/mpv.argv" 2>/dev/null; then
		ok "the webcam overlay starts as the hayato-webcam window"
	else
		fail "the webcam overlay did not start an mpv window with app_id hayato-webcam"
	fi
	_web_cam=$(cat "$_web_tmp/run/hayato-capture/camera.pid" 2>/dev/null || true)
	if [ -n "$_web_cam" ] && [ "$(cat "/proc/$_web_cam/comm" 2>/dev/null)" = "mpv" ]; then
		ok "the recording saves the webcam overlay's own pid"
	else
		fail "the recording did not save a live mpv camera pid (pid=${_web_cam:-none})"
	fi
	_web_stop
	sleep 0.3
	_web_state=$(awk '{print $3}' "/proc/$_web_cam/stat" 2>/dev/null || true)
	if [ -n "$_web_cam" ] && [ ! -e "$_web_tmp/run/hayato-capture/camera.pid" ] &&
		{ [ -z "$_web_state" ] || [ "$_web_state" = "Z" ]; }; then
		ok "Stop ends the webcam overlay and clears its pid"
	else
		fail "Stop left the webcam overlay running (pid=${_web_cam:-none}, state=${_web_state:-gone})"
	fi
	printf 'audio=system\nwebcam=off\n' >"$_web_tmp/home/.config/hayato/record.conf"
	rm -f "$_web_tmp/argv.log" "$_web_tmp/mpv.argv"
	_web_start
	if grep -qs -- '--audio=fake_sink.monitor' "$_web_tmp/argv.log" 2>/dev/null; then
		ok "system audio records the default sink's monitor source"
	else
		fail "system audio did not pass the default sink's .monitor source to wf-recorder"
	fi
	if [ ! -e "$_web_tmp/run/hayato-capture/camera.pid" ]; then
		ok "no camera starts when the webcam overlay is off"
	else
		fail "a recording with the webcam off still saved a camera pid"
	fi
	_web_stop
	printf 'audio=off\nwebcam=off\n' >"$_web_tmp/home/.config/hayato/record.conf"
	rm -f "$_web_tmp/argv.log"
	_web_start
	if [ -n "${_web_pid:-}" ] && ! grep -qs -- '--audio=' "$_web_tmp/argv.log" 2>/dev/null; then
		ok "audio off leaves wf-recorder with no audio source"
	else
		fail "audio off still passed an audio source to wf-recorder"
	fi
	_web_stop
	# A camera that exits instead of showing a window must stop the recording
	# from starting, not leave a silent file with no overlay.
	cat >"$_web_tmp/bin/mpv" <<-'MPV'
		#!/bin/sh
		exit 1
	MPV
	chmod +x "$_web_tmp/bin/mpv"
	printf 'audio=off\nwebcam=on\n' >"$_web_tmp/home/.config/hayato/record.conf"
	: >"$_web_tmp/busy.log"
	_web_start
	if [ ! -e "$_web_tmp/run/hayato-capture/recording.pid" ] &&
		grep -qs 'did not start' "$_web_tmp/busy.log"; then
		ok "a camera that exits fails the start instead of recording without an overlay"
	else
		fail "a camera that exits still started a recording, or did not report the failure"
	fi
	rm -rf "$_web_tmp"
else
	warn "could not make a fake webinar session: the audio/webcam probe was skipped"
fi

# The daemon's half: with a live process named wf-recorder behind the state
# file, a normal card is held back (the recorder would capture it) and a
# critical one still draws; once the process is gone, both draw again.
_rec_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-record.XXXXXX" 2>/dev/null || true)
if [ -n "$_rec_tmp" ] && have hayato-notify && [ -x /bin/sleep ]; then
	mkdir -p "$_rec_tmp/hayato-capture"
	cp /bin/sleep "$_rec_tmp/wf-recorder" 2>/dev/null || true
	if [ -x "$_rec_tmp/wf-recorder" ]; then
		"$_rec_tmp/wf-recorder" 30 &
		_rec_pid=$!
		printf '%s\n' "$_rec_pid" >"$_rec_tmp/hayato-capture/recording.pid"
		printf '%s\n' "$_rec_tmp/out.mp4" >"$_rec_tmp/hayato-capture/recording.file"
		sleep 0.1
		_rec_normal=$(XDG_RUNTIME_DIR="$_rec_tmp" hayato-notify --would-draw 2>/dev/null || true)
		_rec_critical=$(XDG_RUNTIME_DIR="$_rec_tmp" hayato-notify --would-draw --critical 2>/dev/null || true)
		_rec_status=$(XDG_RUNTIME_DIR="$_rec_tmp" hayato menu capture --status 2>/dev/null || true)
		kill "$_rec_pid" 2>/dev/null || true
		wait "$_rec_pid" 2>/dev/null || true
		_rec_after=$(XDG_RUNTIME_DIR="$_rec_tmp" hayato-notify --would-draw 2>/dev/null || true)
		if [ "$_rec_normal" = suppress ] && [ "$_rec_critical" = draw ] && [ "$_rec_after" = draw ]; then
			ok "no card is drawn into a recording (critical ones still show; nothing is held back after it stops)"
		else
			fail "hayato-notify would draw a card into a recording (normal=${_rec_normal:-?}, critical=${_rec_critical:-?}, after=${_rec_after:-?})"
		fi
		if printf '%s\n' "$_rec_status" | grep -qs "recording.*$_rec_tmp/out.mp4"; then
			ok "hayato menu capture --status names the recorder and its file"
		else
			fail "hayato menu capture --status did not report the live recorder: the bar and the check cannot see a capture"
		fi
	else
		warn "could not copy /bin/sleep to a wf-recorder name: the card-in-recording probe was skipped"
	fi
	rm -rf "$_rec_tmp"
fi

# Screen sharing (Settings > Share this screen, and the root menu) is wayvnc
# served on the loopback address (`hayato menu vnc`, unit-tested in
# `system::vnc::tests`). `--command` prints the exact wayvnc argv and the ssh
# tunnel command without opening a window.
_missing_vnc=""
have wayvnc || _missing_vnc="$_missing_vnc wayvnc"
[ -x "$HOME/.config/bin/hayato-vnc" ] || _missing_vnc="$_missing_vnc bin/hayato-vnc"
if [ -z "$_missing_vnc" ]; then
	ok "screen sharing complete (wayvnc, bin/hayato-vnc)"
else
	fail "screen sharing incomplete:$_missing_vnc (wayvnc is the server, bin/hayato-vnc is the menu)"
fi
_vnc_cmd=$(hayato menu vnc --command 2>/dev/null || :)
if [ -n "$_vnc_cmd" ]; then
	_vnc_view=$(printf '%s\n' "$_vnc_cmd" | sed -n 's/^view: //p')
	_vnc_control=$(printf '%s\n' "$_vnc_cmd" | sed -n 's/^control: //p')
	if printf '%s' "$_vnc_view" | grep -qs -- '--disable-input'; then
		ok "screen sharing defaults to read-only (wayvnc --disable-input)"
	else
		fail "hayato menu vnc lost --disable-input from the default start: a viewer could type into this session"
	fi
	if [ -n "$_vnc_control" ] &&
		! printf '%s' "$_vnc_control" | grep -qs -- '--disable-input'; then
		ok "remote control is the explicit second start (no --disable-input)"
	else
		fail "hayato menu vnc --command has no control line: remote control would have no way in"
	fi
	if printf '%s\n%s\n' "$_vnc_view" "$_vnc_control" | grep -qs '127\.0\.0\.1' &&
		! printf '%s\n%s\n' "$_vnc_view" "$_vnc_control" | grep -qs '0\.0\.0\.0'; then
		ok "both screen-sharing modes listen on the loopback address only"
	else
		fail "hayato menu vnc does not bind 127.0.0.1 only: that is an unauthenticated desktop on the network"
	fi
	if printf '%s\n' "$_vnc_cmd" | grep -qs 'ssh -L' &&
		grep -qs 'ssh -L 5900:127.0.0.1:5900' /usr/share/doc/hayato/05-system.md; then
		ok "the ssh tunnel command is on the menu row and in the manual (5900, loopback)"
	else
		warn "the tunnel command is missing from hayato menu vnc or from 05-system.md: the way in is undocumented"
	fi
fi
# A row and its arm, in both menus: a row whose key has no arm closes the list
# and does nothing, which is the quietest failure a menu can have.
settings_runs hayato-vnc &&
	ok "Settings carries the Share this screen row" ||
	fail "Settings (hayato menu settings) has no Share this screen row: the only way in would be the root menu"
menu_runs hayato-vnc &&
	ok "the menu (root or palette) reaches Share this screen" ||
	fail "neither the root menu nor the palette has a Share this screen row"
# The bar's eye is a module over a state file, so the two halves that can be
# dropped are its place in modules-right (the module then never runs) and the
# .empty rule (a card stays on the bar saying nothing).  A missing .empty is a
# cosmetic warning; a module that does not run is the indicator that never
# appears while the screen is being served.
if [ -r "$HOME/.config/waybar/config.jsonc" ]; then
	grep -qs '"custom/vnc"' "$HOME/.config/waybar/config.jsonc" &&
		ok "the bar has the screen-sharing indicator (custom/vnc)" ||
		fail "waybar config.jsonc has no custom/vnc: nothing on the bar says the screen is being shared"
fi
if [ -r "$HOME/.config/waybar/style.css" ]; then
	grep -qs '#custom-vnc.empty' "$HOME/.config/waybar/style.css" &&
		ok "the sharing indicator collapses when nothing is shared" ||
		warn "style.css has no #custom-vnc.empty: an empty card is left on the bar"
	grep -qs '#custom-vnc.control' "$HOME/.config/waybar/style.css" &&
		ok "the bar distinguishes remote control from read-only sharing" ||
		warn "style.css has no #custom-vnc.control: remote control looks like a read-only view"
fi
if [ -r "$HOME/.config/waybar/config.jsonc" ]; then
	grep -qs '"custom/sysmon"' "$HOME/.config/waybar/config.jsonc" &&
		ok "the bar carries the system monitor indicator (custom/sysmon)" ||
		warn "waybar config.jsonc has no custom/sysmon indicator beside the clock"
fi
if [ -r "$HOME/.config/waybar/style.css" ]; then
	grep -qs '#custom-sysmon.warn' "$HOME/.config/waybar/style.css" &&
		grep -qs '#custom-sysmon.critical' "$HOME/.config/waybar/style.css" &&
		ok "style.css styles custom/sysmon warning and critical pressure states" ||
		warn "style.css lacks #custom-sysmon.warn/.critical (run \`hayato theme set\`)"
fi
if command -v hayato >/dev/null 2>&1; then
	_sysmon_json=$(hayato sysmon --bar 2>/dev/null || true)
	if python3 -c 'import json, sys; d = json.loads(sys.argv[1]); assert "text" in d and "tooltip" in d' "$_sysmon_json" 2>/dev/null; then
		ok "hayato sysmon --bar emits valid JSON telemetry for waybar"
	else
		fail "hayato sysmon --bar did not return valid Waybar JSON"
	fi
fi
# Nothing starts it by itself.  A wayvnc in the session's startup - or one left
# behind by a script - is a screen served to whoever asks, and the menu would
# then offer to start a second one on a port already taken.  `status` is the
# same read the Settings row makes, so this compares the process with the state
# the menu reports instead of guessing.
_vnc_pid=$(pgrep -x wayvnc 2>/dev/null || true)
if [ -n "$_vnc_pid" ]; then
	_vnc_state=$("$HOME/.config/bin/hayato-vnc" status 2>/dev/null | head -n 1 || true)
	if [ "$_vnc_state" = off ]; then
		warn "wayvnc is running but hayato-vnc does not own it: the menu says off while the screen is being served (pid $_vnc_pid)"
	else
		info "the screen is being shared: $_vnc_state"
	fi
fi

# Clipboard history (Alt+Ctrl+V) and the emoji picker (Alt+Ctrl+E): each is a
# script over one tool and one file, and every half of it fails quietly. Without
# cliphist the list says so; without the watcher the list is simply empty and
# reads as "nothing was copied"; without the emoji table the picker refuses to
# open; without wtype the glyph reaches the clipboard but never the cursor.
_missing_clip=""
for _c in cliphist wl-paste wl-copy wtype; do
	have "$_c" || _missing_clip="$_missing_clip $_c"
done
[ -r "$HOME/.config/emojis.tsv" ] || _missing_clip="$_missing_clip .config/emojis.tsv"
for _s in hayato-emoji hayato-clip; do
	[ -x "$HOME/.config/bin/$_s" ] || _missing_clip="$_missing_clip bin/$_s"
done
if [ -z "$_missing_clip" ]; then
	ok "clipboard history and emoji picker complete (cliphist, wl-clipboard, wtype, emojis.tsv)"
else
	fail "clipboard/emoji incomplete:$_missing_clip (Alt+Ctrl+V and Alt+Ctrl+E fail or insert nothing)"
fi
# The watcher is the one part a binary cannot prove: it either is running or
# nothing is being stored.  `-fx` and not `-f`: pgrep -f matches this script's
# own command line, which contains the pattern, and would always answer "yes".
# The helper's own liveness test needs the same anchor, and for the same
# reason: sway starts it from a `sh -c` line that contains the watcher words,
# so an unanchored pattern matches the launcher and the watcher never starts.
if grep -qs "^watcher='\\^" "$HOME/.config/bin/hayato-clipboard"; then
	ok "the clipboard helper's watcher pattern is anchored (its launcher cannot match it)"
else
	fail "bin/hayato-clipboard uses an unanchored watcher pattern: the session's sh -c line matches it and the watcher is never started"
fi
if pgrep -fx 'wl-paste --watch cliphist store' >/dev/null 2>&1; then
	ok "clipboard watcher running (wl-paste --watch cliphist store)"
else
	warn "the cliphist watcher is not running: the clipboard list stays empty (config.d/27-clipboard.conf starts it with the session)"
fi
# "Save the newest image" names the file after the type `file` reports, and
# without it the picture is written with no extension at all - the viewer then
# refuses it, which reads as a broken clipboard rather than a missing package.
if have file; then
	ok "file(1) is installed (a clipboard image is saved with its extension)"
else
	warn "file(1) is missing (package file): an image saved from the clipboard has no extension"
fi
# An inserted emoji needs a colour font; fc-match says what would draw it.
if have fc-match; then
	_emoji_font=$(fc-match -f '%{family}' 'emoji' 2>/dev/null || true)
	case ${_emoji_font:-} in
	*Emoji*) ok "a colour emoji font is installed ($_emoji_font)" ;;
	*) fail "no colour emoji font (fc-match emoji -> '${_emoji_font:-none}'): every inserted emoji renders as tofu" ;;
	esac
else
	skip "fc-match is not installed"
fi
# The table is filtered against the font that draws it, and ~/.config/emojis.font
# pins the font it was built from. A font upgrade does not break an existing row,
# but the table stops offering the glyphs the new font added, and the pin is the
# only place that difference is visible.
if have fc-match && have sha256sum; then
	if [ ! -r "$HOME/.config/emojis.font" ]; then
		warn "$HOME/.config/emojis.font is missing: the emoji table cannot be compared with the font (regenerate it with scripts/make-emojis.sh)"
	else
		_emoji_file=$(fc-match -f '%{file}' emoji 2>/dev/null || true)
		_emoji_pin=$(sed -n 's/^sha256=//p' "$HOME/.config/emojis.font" 2>/dev/null || true)
		_emoji_sum=""
		if [ -n "$_emoji_file" ] && [ -r "$_emoji_file" ]; then
			_emoji_sum=$(sha256sum "$_emoji_file" 2>/dev/null || true)
			_emoji_sum=${_emoji_sum%% *}
		fi
		if [ -n "$_emoji_sum" ] && [ "$_emoji_sum" = "$_emoji_pin" ]; then
			ok "the emoji table matches the font it was filtered against"
		else
			warn "the emoji font changed since ~/.config/emojis.font was written: re-run scripts/make-emojis.sh on the build host to pick up its new glyphs"
		fi
	fi
else
	skip "fc-match or sha256sum is not installed"
fi

# The touchpad's three-finger swipes. The two vertical ones are the only place
# this port *types for the person*: sway has no command that hands a key to the
# focused client, so `wtype` drives the virtual keyboard protocol and the window
# receives a real Ctrl+Tab. Without it the swipe completes, sway logs
# `Command not found` and the tab does not change - the gesture looks broken
# while the binding is exactly as written. The two workspace swipes are checked
# with it because one file holds all four.
#
# The vertical two also carry the browser filter, and that half is checked too:
# `con_id="__focused__"` is what keeps the keys out of every other window (a
# criteria without it matches a window of that app even when it is not focused,
# measured), and it is sway's own check in-process - nothing is started when
# another application is focused. A binding that loses the criteria would type
# Ctrl+Tab into whatever is focused and look like a broken gesture everywhere
# else, so this FAILs when it goes missing.
_gest_cfg=/etc/sway/config.d/22-workspace-gestures.conf
_gest=""
[ -r "$_gest_cfg" ] || _gest="$_gest config.d/22-workspace-gestures.conf"
for _g in 'swipe:3:left workspace next_on_output' \
	'swipe:3:right workspace prev_on_output' \
	'swipe:3:up [app_id="(?i)^(chromium|firefox|librewolf)" con_id="__focused__"] exec wtype -M ctrl -k Tab -m ctrl' \
	'swipe:3:down [app_id="(?i)^(chromium|firefox|librewolf)" con_id="__focused__"] exec wtype -M ctrl -M shift -k Tab -m shift -m ctrl'; do
	grep -qsF "$_g" "$_gest_cfg" 2>/dev/null || _gest="$_gest ${_g%% *}"
done
have wtype || _gest="$_gest wtype"
if [ -z "$_gest" ]; then
	ok "touchpad swipes wired (3-finger left/right workspaces, up/down Ctrl+Tab / Ctrl+Shift+Tab in browser)"
else
	fail "touchpad swipes incomplete:$_gest (the swipe completes and nothing happens)"
fi

# A duplicate bindgesture is *not* a silent override the way a duplicate bindsym
# is. Measured on the maintainer's session: the same gesture in a user drop-in
# and in the system one still applies, and away from a running session nothing
# complains (`sway -C` accepts the files, and so does a fresh sway) - but a
# `swaymsg reload` counts it as a config error and puts the red "There are
# errors in your config file" bar across the top of the screen, where the only
# visible cause is a line that looks correct. That is how the temporary
# diagnostic behind the vertical swipes was found. It is a WARN and not a FAIL:
# the bindings work, the bar is the whole symptom.
_user_gestures=""
for _f in "$HOME/.config/sway/config" "$HOME"/.config/sway/config.d/*.conf; do
	[ -r "$_f" ] || continue
	while read -r _k; do
		[ -n "$_k" ] || continue
		grep -rqsF "bindgesture $_k " /etc/sway/config.d/ &&
			_user_gestures="$_user_gestures $_k(${_f##*/})"
	done <<<"$(sed -n 's/^[[:space:]]*bindgesture[[:space:]]\{1,\}\([^[:space:]]*\).*/\1/p' "$_f")"
done
if [ -z "$_user_gestures" ]; then
	ok "no user drop-in repeats a system bindgesture (a duplicate raises the red config-error bar on reload)"
else
	warn "a user drop-in repeats a system bindgesture:$_user_gestures - sway counts that as a config error and shows 'There are errors in your config file' on reload while 'sway -C' accepts it; edit the system file instead"
fi

# Tablet mode: the keyboard folded back. Four pieces have to be there for it to
# do anything - the switch, the script, the on-screen keyboard and the
# accelerometer - and each missing half is silent: no bindswitch means detaching
# the keyboard changes nothing, no wvkbd means the screen has no way to type, no
# accelerometer means the screen stays sideways. The accelerometer is read the
# same way the poller reads it (cros-ec-accel, in_accel_*_raw), so a kernel that
# renames or reorganises the devices is noticed here.
_tablet=""
have wvkbd-mobintl || _tablet="$_tablet wvkbd-mobintl"
[ -x "$HOME/.config/bin/tablet-mode" ] || _tablet="$_tablet bin/tablet-mode"
grep -rqs 'bindswitch tablet:' /etc/sway/config.d/ ||
	_tablet="$_tablet config.d/28-tablet.conf(bindswitch)"
if [ -z "$_tablet" ]; then
	ok "tablet mode wired (wvkbd-mobintl, tablet-mode, bindswitch tablet:on/off)"
else
	fail "tablet mode incomplete:$_tablet (detaching the keyboard does nothing, or the screen cannot type)"
fi
_accel=""
for _d in /sys/bus/iio/devices/iio:device*; do
	[ -r "$_d/name" ] || continue
	[ "$(cat "$_d/name" 2>/dev/null)" = cros-ec-accel ] || continue
	[ -r "$_d/in_accel_x_raw" ] && _accel=$_d && break
done
if [ -n "$_accel" ]; then
	ok "accelerometer present ($_accel, cros-ec-accel) for tablet rotation"
else
	for _d in /sys/bus/iio/devices/iio:device*; do
		[ -r "$_d/in_accel_x_raw" ] && _accel=$_d && break
	done
	if [ -n "$_accel" ]; then
		ok "accelerometer present ($_accel) for tablet rotation"
	else
		skip "no IIO accelerometer present (board-specific)"
	fi
fi
# The two physical inputs are switched off with the mode, and the on-screen
# keyboard comes up first: a card whose keyboard was disabled before wvkbd proved
# alive would be a touchscreen with no way to type. The mode is the only thing in
# the session that disables a keyboard, so the pattern is a fair test of the wiring.
#
# The keyboard is never switched off as `type:keyboard`: cros_ec_buttons is a
# keyboard (the power and volume keys) *and* the device that reports
# SW_TABLET_MODE, wlroots builds both halves over one libinput handle, and
# send-events belongs to that handle - so a type-wide disable suspends the switch
# too, `tablet:off` never arrives and the mode cannot be left by folding the
# keyboard back (the 2026-10-22 card). The script names each safe identifier
# instead and skips every identifier a switch also carries. The value is `$1` of
# inputs() and not the word `disabled`, so what is tested is the call
# (`inputs disabled`) and the order of the last one against `start_kbd`: `on`
# answers an already-running mode before it starts the keyboard, and that early
# `inputs disabled` is the one a plain line-order test would find.
_tm="$HOME/.config/bin/tablet-mode"
_tm_code=$(grep -v '^[[:space:]]*#' "$_tm" 2>/dev/null || true)
_tm_ids=$(sed -n '/^keyboard_ids() {/,/^}/p' "$_tm" 2>/dev/null || true)
_tm_inputs=$(sed -n '/^inputs() {/,/^}/p' "$_tm" 2>/dev/null || true)
_tm_ids_ok=0
_tm_inputs_ok=0
_tm_typewide=""
while IFS= read -r _line; do
	case $_line in
	*'input type:keyboard events enabled'*) ;;
	*'input type:keyboard events'*)
	_tm_typewide=${_line#"${_line%%[![:space:]]*}"}
	;;
	esac
done <<<"$_tm_code"
case $_tm_ids in
*'type == "switch"'*) _tm_ids_ok=1 ;;
esac
case $_tm_inputs in
*'keyboard_ids'*'events "$1"'*) _tm_inputs_ok=1 ;;
esac
if [ -n "$_tm_typewide" ]; then
	fail "bin/tablet-mode switches type:keyboard as a whole ($_tm_typewide): cros_ec_buttons is a keyboard and the tablet switch on one libinput device, so the switch is suspended and tablet:off never arrives (the mode cannot be left by folding the keyboard back)"
elif [ "$_tm_ids_ok" = 1 ] && [ "$_tm_inputs_ok" = 1 ]; then
	_after_kbd=$(grep -n 'inputs disabled' "$_tm" | tail -1 | cut -d: -f1)
	_start_kbd=$(grep -n 'start_kbd ||' "$_tm" | head -1 | cut -d: -f1)
	if [ -n "$_after_kbd" ] && [ -n "$_start_kbd" ] && [ "$_after_kbd" -gt "$_start_kbd" ]; then
		ok "tablet mode switches the physical keyboard off per identifier, leaving the tablet switch enabled (after wvkbd is up)"
	else
		fail "bin/tablet-mode disables the keyboard before wvkbd is confirmed alive: the touchscreen can be left unable to type"
	fi
else
	fail "bin/tablet-mode does not enumerate keyboards per identifier: disabling a keyboard by type can take the tablet switch with it"
fi
# The switch is only useful while it is enabled. `swaymsg -t get_inputs` reports
# libinput's send-events mode, which is what the switch half shares with the
# keyboard half of cros_ec_buttons, so this reads the state the next fold depends
# on. Outside a sway session there is nothing to ask.
_tm_sock=${SWAYSOCK:-}
if [ -z "$_tm_sock" ] || [ ! -S "$_tm_sock" ]; then
	for _s in "${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"/sway-ipc."$(id -u)".*.sock; do
		[ -S "$_s" ] || continue
		_tm_sock=$_s
		break
	done
fi
_tm_devs=""
if [ -n "$_tm_sock" ] && [ -S "$_tm_sock" ] && have swaymsg && have jq; then
	_tm_devs=$(SWAYSOCK="$_tm_sock" swaymsg -t get_inputs -r 2>/dev/null || true)
fi
if [ -z "$_tm_devs" ]; then
	skip "no sway session to ask which input devices are enabled (a suspended tablet switch cannot deliver tablet:off)"
else
	_tm_suspended=$(printf '%s\n' "$_tm_devs" |
		jq -r '.[] | select(.type == "switch" and .libinput.send_events == "disabled") | .identifier' 2>/dev/null || true)
	if [ -z "$_tm_suspended" ]; then
		ok "every switch device is enabled (the tablet switch is not suspended with a keyboard)"
	else
		fail "switch device(s) $_tm_suspended have send_events disabled: folding the keyboard back cannot deliver tablet:off"
	fi
fi
# Folding the keyboard back has to leave the screen upright even when the mode's
# state directory is gone: a session killed in tablet mode takes it with it, and
# the old off() answered that case first and returned before the rotation was
# undone. off() now asks the compositor for the focused output, so the undo needs
# nothing from $state; extract the function because the same words appear in
# comments and in on().
_tablet_off=$(sed -n '/^off() {/,/^}/p' "$HOME/.config/bin/tablet-mode" 2>/dev/null || true)
case $_tablet_off in
*'apply_transform normal'*)
	if grep -q '\[ -d "\$state" \] ||' <<<"$_tablet_off"; then
		fail "tablet-mode off() returns before restoring the rotation when the state is gone (the screen can stay sideways after a killed session)"
	else
		ok "tablet mode off restores the rotation without the state directory"
	fi
	;;
*)
	fail "tablet-mode off() does not apply 'transform normal': folding the keyboard back can leave the screen turned"
	;;
esac
if grep -q -- '--alpha' "$HOME/.config/bin/tablet-mode" 2>/dev/null; then
	warn "tablet-mode still passes --alpha to wvkbd (the keyboard is meant to be opaque: with transparency the window shows through the keys)"
fi
# The stale-session case exercised for real: no state directory, a focused
# output from a fake swaymsg, and `off` still has to put the screen upright and
# both inputs back. A private runtime directory keeps it away from the session.
_tm_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-tablet-probe.XXXXXX" 2>/dev/null || true)
if [ -n "$_tm_tmp" ] && [ -x "$HOME/.config/bin/tablet-mode" ]; then
	mkdir -p "$_tm_tmp/run" "$_tm_tmp/bin"
	printf '%s\n' \
		'#!/bin/sh' \
		'printf "%s\n" "$*" >>"$FAKE_SWAY_LOG"' \
		'case "$*" in' \
		'  "-t get_outputs -r") printf "[{\"name\":\"eDP-1\",\"focused\":true}]\n" ;;' \
		'  "-t get_inputs -r") printf "[]\n" ;;' \
		'esac' \
		'exit 0' >"$_tm_tmp/bin/swaymsg"
	printf '%s\n' '#!/bin/sh' 'exit 0' >"$_tm_tmp/bin/pkill"
	chmod +x "$_tm_tmp/bin/swaymsg" "$_tm_tmp/bin/pkill"
	_tm_log="$_tm_tmp/sway.log"
	XDG_RUNTIME_DIR="$_tm_tmp/run" PATH="$_tm_tmp/bin:$PATH" FAKE_SWAY_LOG="$_tm_log" \
		"$HOME/.config/bin/tablet-mode" off >/dev/null 2>&1 || true
	if [ -f "$_tm_log" ] &&
		grep -qx 'output eDP-1 transform normal' "$_tm_log" &&
		grep -qx 'input type:touchpad events enabled' "$_tm_log" &&
		grep -qx 'input type:keyboard events enabled' "$_tm_log" &&
		[ ! -d "$_tm_tmp/run/hayato-tablet" ]; then
		ok "tablet-mode off repairs a missing state directory (rotation upright, both inputs back)"
	else
		fail "tablet-mode off did not restore the rotation or both inputs without a state directory (a killed session can leave the screen sideways and the keyboard off)"
	fi
	rm -rf "$_tm_tmp"
fi
# The rotation reference is optional - the built-in -Y table is the default - but a
# file that does not parse is ignored in silence by orient(), which reads as "the
# rotation keeps turning back to the old way" after a calibration that claimed to work.
_calib_pose="${XDG_CONFIG_HOME:-$HOME/.config}/hayato/tablet.conf"
if [ ! -f "$_calib_pose" ]; then
	skip "no rotation calibration ($_calib_pose): the built-in -Y reference is in use"
else
	_calib_line=$(sed -n '1s/[[:space:]]*$//;1s/^[[:space:]]*//;1p' "$_calib_pose" 2>/dev/null || true)
	case $_calib_line in
	normal=[xXyY][+-]) ok "rotation calibration is valid ($_calib_line in $_calib_pose)" ;;
	*) fail "rotation calibration is malformed ('${_calib_line:-empty}' in $_calib_pose): orient() ignores it and the screen turns the built-in way (delete the file to say so out loud)" ;;
	esac
fi
# The keyboard belongs to tablet mode and nowhere else. One that is already
# running while the mode is off is either a leftover from a session that was
# killed mid-mode or something starting it at login; either way it covers the
# bottom of the screen for no reason.
if [ ! -d "${XDG_RUNTIME_DIR:-/tmp}/hayato-tablet" ]; then
	if pgrep -x wvkbd-mobintl >/dev/null 2>&1; then
		warn "wvkbd-mobintl is running outside tablet mode (config.d/28-tablet.conf starts it on the switch only)"
	fi
fi
