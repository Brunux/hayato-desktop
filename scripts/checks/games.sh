#!/bin/bash
# shellcheck shell=bash disable=SC2088,SC2154
# Sourced by scripts/check-desktop.sh (/usr/libexec/hayato/check/30-desktop.sh).

section "Games"
# ---------------------------------------------------------------------------
# The library is data plus a WebKit window: the binary, the page, the sample
# game and a scan that answers. The emulator stack (RetroArch and the cores) is
# the next phase; this section does not pretend it is installed.
if have hayato-games; then
	ok "the game library is installed"
	# The shelf is part of the image: a fresh account has one folder per
	# platform, bios/ and the README before the library is ever opened. The
	# list is a sample of the platform table; the library's own test covers
	# every row.
	_games_layout=ok
	for _d in nes snes psx n64 neogeo arcade bios; do
		[ -d "$HOME/Games/$_d" ] || _games_layout=
	done
	[ -f "$HOME/Games/HAYATO-GAMES.txt" ] || _games_layout=
	if [ -n "$_games_layout" ]; then
		ok "the ~/Games shelf exists (a folder per platform, bios/, and the README)"
	else
		_games_why=$(grep -s 'ensure-layout' /var/log/hayato/postinst.log | tail -n 1 || true)
		fail "~/Games is missing or incomplete: the library has nowhere to put a ROM (open Games once, or run hayato-games --ensure-layout)${_games_why:+; the install logged: $_games_why}"
	fi
	# The library spawns the host by name, so the first copy in PATH is the one
	# that runs. A stale build left in /usr/local/bin once shadowed the
	# installed one: its scan had no console zips, every launch answered "no
	# game with id" into /dev/null, and the window just closed.
	if [ -e /usr/local/bin/hayato-games ]; then
		fail "/usr/local/bin/hayato-games exists: it comes before /usr/bin in PATH, shadows the installed host and swallows launches"
	else
		_games_host=$(command -v hayato-games 2>/dev/null)
		if [ "$_games_host" = "/usr/bin/hayato-games" ]; then
			ok "the game host is the installed one ($_games_host)"
		else
			warn "hayato-games resolves to ${_games_host:-nothing}, not /usr/bin/hayato-games (a checkout earlier in PATH?)"
		fi
	fi
	_games_json="$(hayato-games --scan 2>/dev/null || true)"
	if [ -z "$_games_json" ]; then
		fail "hayato-games --scan printed nothing (the library cannot list its games)"
	elif ! printf '%s' "$_games_json" | jq -e . >/dev/null 2>&1; then
		fail "hayato-games --scan did not print JSON"
	else
		_games_count=$(printf '%s' "$_games_json" | jq -r '.games | length' 2>/dev/null || echo 0)
		ok "the library scan answers ($_games_count games)"
		printf '%s' "$_games_json" | jq -e '.games | any(.kind == "web")' >/dev/null 2>&1 &&
			ok "the sample Hayato game is listed" ||
			fail "no web game is installed under /usr/share/hayato/games/web"
		printf '%s' "$_games_json" | jq -e '[.games[] | select(.kind == "retro" and (.core == null))] | length == 0' >/dev/null 2>&1 &&
			ok "every retro row names a core" ||
			fail "a retro row has no core (the library would not know what to run)"
		printf '%s' "$_games_json" | jq -e '.roots | length > 0' >/dev/null 2>&1 &&
			ok "the ROM scan roots are reported" ||
			fail "the library reports no ROM scan root"
	fi
	# A zipped game is claimed by the folder the library made for its platform,
	# because a `.zip` has no extension that names one. The scan reads the
	# folder and never opens the archive, so a plain file stands in for a
	# compressed ROM here.
	_zip_root=$(mktemp -d)
	mkdir -p "$_zip_root/nes" "$_zip_root/psx"
	head -c 2048 /dev/zero > "$_zip_root/nes/Zip Fixture (USA).zip"
	head -c 2048 /dev/zero > "$_zip_root/psx/Zip Fixture.zip"
	_zip_json=$(HAYATO_GAMES_ROM_DIRS="$_zip_root" hayato-games --scan 2>/dev/null || true)
	if printf '%s' "$_zip_json" |
		jq -e '[.games[] | select(.title == "Zip Fixture" and .platform == "nes")] | length == 1' >/dev/null 2>&1; then
		ok "a zip in its platform folder is a game"
	else
		fail "a zip in nes/ is not listed: the folder schema is not used for archives"
	fi
	if printf '%s' "$_zip_json" |
		jq -e '[.games[] | select(.platform == "psx")] | length == 0' >/dev/null 2>&1; then
		ok "a zip on a disc platform is ignored (the cue inside cannot find its bins)"
	else
		fail "a zip in psx/ is listed: the cue inside cannot find its bins"
	fi
	rm -rf "$_zip_root"
	_games_missing=
	for _games_file in \
		/usr/share/hayato/games/theme-default.css \
		/usr/share/hayato/games/web/snake/game.toml \
		/usr/share/hayato/games/web/snake/index.html
	do
		[ -r "$_games_file" ] || _games_missing="$_games_missing $_games_file"
	done
	[ -z "$_games_missing" ] &&
		ok "the game theme and the sample game are installed" ||
		fail "the games data is incomplete:$_games_missing"
	_dz_dir="/usr/share/hayato/games/web/dev-zero"
	if [ ! -d "$_dz_dir" ] && [ -n "${DESKTOP_REPO:-}" ] &&
		[ -d "$DESKTOP_REPO/rust/crates/hayato-games/data/web/dev-zero" ]; then
		_dz_dir="$DESKTOP_REPO/rust/crates/hayato-games/data/web/dev-zero"
	fi
	if [ -r "$_dz_dir/game.toml" ] && [ -r "$_dz_dir/index.html" ] &&
		[ -r "$_dz_dir/logic.js" ] && [ -r "$_dz_dir/game.js" ]; then
		ok "/dev/zero cyberdeck raid assets are present ($_dz_dir)"
	else
		fail "/dev/zero game files are missing under $_dz_dir"
	fi
	if hayato menu games --rows >/dev/null 2>&1; then
		ok "the TUI library answers --rows"
	else
		fail "hayato menu games --rows failed (the library screen is not reachable)"
	fi
	if hayato menu controller --rows >/dev/null 2>&1; then
		ok "the Controller screen answers --rows"
	else
		fail "hayato menu controller --rows failed (the pad table is not reachable)"
	fi
	_controller_rows=$(hayato menu controller --rows 2>/dev/null | wc -l)
	if [ "${_controller_rows:-0}" -eq 16 ]; then
		ok "the pad table has sixteen buttons"
	else
		fail "the pad table has ${_controller_rows:-0} rows, expected 16"
	fi
	_hid_sony=
	if have modinfo && modinfo -F filename hid_sony >/dev/null 2>&1; then
		_hid_sony=1
	else
		for _hid_module in /lib/modules/"$(uname -r)"/kernel/drivers/hid/hid-sony.ko*; do
			[ -e "$_hid_module" ] && _hid_sony=1
		done
	fi
	if [ -n "$_hid_sony" ]; then
		ok "the kernel has the PlayStation HID driver (hid_sony)"
	else
		warn "no hid_sony module: a PlayStation pad may not appear"
	fi
	_hid_playstation=
	if have modinfo && modinfo -F filename hid_playstation >/dev/null 2>&1; then
		_hid_playstation=1
	else
		for _hid_module in /lib/modules/"$(uname -r)"/kernel/drivers/hid/hid-playstation.ko*; do
			[ -e "$_hid_module" ] && _hid_playstation=1
		done
	fi
	if [ -n "$_hid_playstation" ]; then
		ok "the kernel has the DualShock 4 driver (hid_playstation)"
	else
		warn "no hid_playstation module: a DualShock 4 may not appear"
	fi
	if [ -x /usr/libexec/bluetooth/bluetoothd ] &&
		grep -aq sixaxis /usr/libexec/bluetooth/bluetoothd; then
		ok "BlueZ can cable-pair a PlayStation pad (sixaxis is built in)"
	else
		warn "BlueZ has no sixaxis support: a DualShock 3 needs an external pairing tool"
	fi
	if have retroarch; then
		_ra_version="$(retroarch --version 2>/dev/null | sed -n 's/^Version: //p' | head -n 1)"
		ok "RetroArch is installed (${_ra_version:-version unknown})"
		if [ -r /etc/hayato/retroarch.cfg ] &&
			grep -q '^video_driver = "wayland"' /etc/hayato/retroarch.cfg; then
			ok "the kiosk RetroArch overlay is the Wayland one"
		else
			fail "/etc/hayato/retroarch.cfg is missing or is not the Wayland overlay"
		fi
		_libretro_dir="$(ls -d /usr/lib/*/libretro 2>/dev/null | head -n 1)"
		_cores_missing=
		for _core in nestopia snes9x gambatte mgba genesis_plus_gx mednafen_psx mednafen_pce_fast mednafen_vb mednafen_wswan fbneo; do
			[ -n "$_libretro_dir" ] && [ -f "$_libretro_dir/${_core}_libretro.so" ] ||
				_cores_missing="$_cores_missing $_core"
		done
		[ -z "$_cores_missing" ] &&
			ok "every libretro core the library lists is installed" ||
			fail "missing libretro cores:$_cores_missing"
		# RetroArch reads a pad itself; without a profile it falls back to the
		# kernel's button order and says so ("not configured"). The image ships
		# one for the DualShock 4 in the home tree, which is the directory
		# `joypad_autoconfig_dir` already names.
		_pad_profile=
		for _candidate in \
			"$HOME/.config/retroarch/autoconfig/udev/Sony DualShock 4.cfg" \
			"/usr/share/libretro/autoconfig/udev/Sony DualShock 4.cfg"; do
			[ -f "$_candidate" ] && _pad_profile="$_candidate"
		done
		if [ -n "$_pad_profile" ]; then
			ok "the DualShock 4 profile is installed"
		else
			fail "no DualShock 4 profile: RetroArch keeps the pad on its fallback mapping"
		fi
		if [ -n "$_pad_profile" ] && grep -q 'Name="Wireless Controller"' /proc/bus/input/devices 2>/dev/null; then
			_ra_cfg=$(mktemp)
			printf 'video_driver = "null"\naudio_driver = "null"\n' >"$_ra_cfg"
			_ra_log=$(timeout 30 retroarch --verbose --appendconfig "$_ra_cfg" 2>&1 || true)
			rm -f "$_ra_cfg"
			if printf '%s' "$_ra_log" | grep -q "Autoconf.*Wireless Controller configured"; then
				ok "RetroArch recognises the DualShock 4 in port 1"
			else
				fail "RetroArch leaves the DualShock 4 on its fallback mapping (the profile does not match)"
			fi
		fi
		if [ -n "$_libretro_dir" ] && [ -f "$_libretro_dir/mupen64plus_next_libretro.so" ]; then
			ok "the experimental N64 core is installed"
		else
			warn "no N64 core: N64 rows will say the core is missing (tools/mupen64plus-next/)"
		fi
		if [ -n "$_libretro_dir" ] && [ -f "$_libretro_dir/fbneo_libretro.so" ]; then
			ok "the arcade core is installed (FBNeo)"
		else
			fail "no arcade core: run scripts/build-fbneo.sh (tools/fbneo/)"
		fi
		if have wtype; then
			ok "wtype is installed (the controller mapper's key injector)"
		else
			fail "wtype is missing: the framework menus cannot be navigated with a gamepad"
		fi
		if pgrep -f 'hayato gamepad' >/dev/null 2>&1; then
			ok "the gamepad mapper is running"
			# Idle cost (HI-001): with no pad connected the mapper blocks in
			# poll(2) on /dev/input inotify and spawns nothing. The old loop
			# slept 8 ms (125 wakeups/s) and ran swaymsg get_tree every second.
			_gp_pad=no
			for _gp_dev in /sys/class/input/event*/dev; do
				[ -r "$_gp_dev" ] || continue
				grep -qs '^E:ID_INPUT_JOYSTICK=1' "/run/udev/data/c$(cat "$_gp_dev")" && _gp_pad=yes
			done
			_gp_pid=$(pgrep -of '^hayato gamepad' 2>/dev/null || true)
			if [ "$_gp_pad" = yes ]; then
				skip "a pad is connected: the gamepad idle-cost probe needs none"
			elif [ -n "$_gp_pid" ] && [ -r "/proc/$_gp_pid/status" ]; then
				_gp_cs() { awk '/^voluntary_ctxt_switches/ { print $2 }' "/proc/$_gp_pid/status" 2>/dev/null; }
				_gp_a=$(_gp_cs)
				sleep 5
				_gp_b=$(_gp_cs)
				if [ -n "$_gp_a" ] && [ -n "$_gp_b" ]; then
					_gp_d=$((_gp_b - _gp_a))
					if [ "$_gp_d" -lt 25 ]; then
						ok "the idle gamepad mapper woke $_gp_d times in 5 s (under 5/s with no pad)"
					else
						fail "the idle gamepad mapper woke $_gp_d times in 5 s with no pad (budget: under 25): it is polling"
					fi
				else
					skip "the gamepad mapper exited during the idle-cost probe"
				fi
			fi
		else
			fail "hayato gamepad is not running: the framework menus cannot be navigated with a gamepad"
		fi
	else
		fail "retroarch is not installed (run scripts/build-retroarch.sh && core/scripts/install-retroarch.sh)"
	fi
else
	fail "hayato-games is not installed (run scripts/build-hayato.sh && scripts/install-hayato.sh)"
fi

# ---------------------------------------------------------------------------
