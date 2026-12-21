#!/bin/bash
# shellcheck shell=bash disable=SC2088,SC2154
# Sourced by scripts/check-desktop.sh (/usr/libexec/hayato/check/30-desktop.sh).

section "Audio"
# ---------------------------------------------------------------------------
if have pactl; then
	if pactl info >/dev/null 2>&1; then
		ok "audio server: $(pactl info | sed -n 's/^Server Name: //p')"
		# PipeWire names an ALSA card after the platform device
		# (alsa_card.platform-sound), not after the codec, so the codec name is
		# asked of ALSA instead. What matters is that a card exists at all: with
		# no card there is no UCM boot sequence and no sink but Dummy Output.
		_cards="$(pactl list cards short 2>/dev/null)"
		if [ -z "$_cards" ]; then
			fail "no sound card in PipeWire at all (UCM boot sequence did not run?)"
		else
			ok "sound card: $(printf '%s\n' "$_cards" | head -1 | cut -f2)"
			_codec="$(grep -oE 'mt[0-9]+[a-z0-9_]*' /proc/asound/cards 2>/dev/null | sort -u | tr '\n' ' ')"
			[ -n "$_codec" ] && ok "ALSA codec: $(printf '%s' "$_codec" | sed 's/ $//')" ||
				warn "no MediaTek codec name in /proc/asound/cards"
		fi
		# The card's routing lives in a UCM BootSequence, which alsa-lib only
		# runs on an explicit `set _boot`; alsactl does it at card add. Without
		# it ACP marks HiFi unsupported and the sink is a Dummy Output.
		_profile="$(pactl list cards 2>/dev/null | grep -m1 'Active Profile:' | sed 's/.*: //')"
		case "$_profile" in
			"" | off) fail "card active profile is '${_profile:-none}': the UCM boot sequence did not run (alsa-utils)" ;;
			*)        ok "card active profile: $_profile" ;;
		esac
		_sinks="$(pactl list short sinks 2>/dev/null | awk '{print $2}' | tr '\n' ' ')"
		case "$_sinks" in
			"" | *auto_null*) fail "no real sink (found: ${_sinks:-none}): WirePlumber fell back to Dummy Output" ;;
			*)                ok "sinks: $_sinks" ;;
		esac
	else
		fail "pactl cannot reach the session PipeWire/PulseAudio server"
	fi
else
	skip "pactl is not installed (package pulseaudio-utils)"
fi
# ALSA-only programs need a usable `default` PCM, which pipewire-alsa supplies.
if have aplay; then
	_pcm="$(aplay -L 2>/dev/null || true)"
	if grep -qx default <<<"$_pcm"; then
		ok "alsa 'default' PCM available (pipewire-alsa)"
	else
		fail "no alsa 'default' PCM: aplay/emulators fail without an explicit -D"
	fi
else
	skip "aplay is not installed (package alsa-utils)"
fi


# Shipped files carry no per-user path: `exec` lines use $HOME, .desktop Exec
# lines name the helper bare (~/.config/bin is on the session PATH), and the
# modifier is defined once.  Needs a checkout.
if [ -n "${DESKTOP_REPO:-}" ] && [ -d "$DESKTOP_REPO/uis/sway/files" ]; then
	_home_lit=$(grep -rIlE '/home/[a-z]' "$DESKTOP_REPO/uis/sway/files" 2>/dev/null |
		grep -v '/usr/share/doc/hayato/' | head -n 5 | tr '\n' ' ' || true)
	if [ -z "$_home_lit" ]; then
		ok "no /home/<user> literal in the shipped session files"
	else
		fail "shipped files hard-code a home directory (use \$HOME or ~): $_home_lit"
	fi
	_mod_defs=$(grep -rhE '^[[:space:]]*set[[:space:]]+\$mod[[:space:]]' \
		"$DESKTOP_REPO/uis/sway/files/etc/sway" "$DESKTOP_REPO/uis/sway/files/home/.config/sway" 2>/dev/null | wc -l)
	if [ "$_mod_defs" = 1 ]; then
		ok "the sway modifier is defined once"
	else
		fail "expected exactly one \`set \$mod\` in the shipped sway files, found $_mod_defs"
	fi
fi

# The installed launcher entries follow the Desktop Entry spec, so gio and
# xdg-open start them as well as Hayato's own launcher does.
if have desktop-file-validate; then
	_bad_entries=""
	for _entry in /usr/share/applications/org.hayato.*.desktop; do
		[ -e "$_entry" ] || continue
		if desktop-file-validate "$_entry" 2>&1 | grep -q 'error:'; then
			_bad_entries="$_bad_entries ${_entry##*/}"
		fi
	done
	if [ -z "$_bad_entries" ]; then
		ok "every Hayato .desktop entry passes desktop-file-validate"
	else
		fail "launcher entries break the Desktop Entry spec (gio/xdg-open will refuse them):$_bad_entries"
	fi
else
	skip "desktop-file-validate is not installed (desktop-file-utils)"
fi

