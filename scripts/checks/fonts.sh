#!/bin/bash
# shellcheck shell=bash disable=SC2088,SC2154
# Sourced by scripts/check-desktop.sh (/usr/libexec/hayato/check/30-desktop.sh).

section "Fonts and icons"
# ---------------------------------------------------------------------------
if have fc-list; then
	_families="$(fc-list : family 2>/dev/null | tr ',' '\n' | sed 's/^ *//' | sort -u)"
	for _f in "JetBrains Mono" "FontAwesome" "Font Awesome 6 Free Solid" "Font Awesome 6 Brands Regular" "Material Design Icons" "Symbols Nerd Font" "Liberation Mono"; do
		if grep -qF "$_f" <<<"$_families"; then
			ok "font family present: $_f"
		else
			fail "font family missing: $_f"
		fi
	done
	if [ -e /etc/fonts/conf.d/10-nerd-font-symbols.conf ]; then
		fail "10-nerd-font-symbols.conf is active in /etc/fonts/conf.d: monospace queries resolve to symbols-only font"
	else
		ok "10-nerd-font-symbols.conf is disabled (monospace queries remain clean)"
	fi
	if have fc-match; then
		_mono_match="$(fc-match monospace -f '%{family}' 2>/dev/null || true)"
		if [ "$_mono_match" != "Symbols Nerd Font" ] && [ -n "$_mono_match" ]; then
			ok "monospace resolves to text font ($_mono_match)"
		else
			fail "monospace resolves to Symbols Nerd Font (code blocks will render as boxes)"
		fi

		_lib_match="$(fc-match "Liberation Mono" -f '%{family}' 2>/dev/null || true)"
		if [ "$_lib_match" != "Symbols Nerd Font" ] && [ -n "$_lib_match" ]; then
			ok "Liberation Mono resolves to text font ($_lib_match)"
		else
			fail "Liberation Mono resolves to Symbols Nerd Font (code blocks in Chromium render as boxes)"
		fi

		_roboto_match="$(fc-match "Roboto Mono" -f '%{family}' 2>/dev/null || true)"
		if [ "$_roboto_match" != "Symbols Nerd Font" ] && [ -n "$_roboto_match" ]; then
			ok "Roboto Mono resolves to text font ($_roboto_match)"
		else
			fail "Roboto Mono resolves to Symbols Nerd Font (code blocks in Chromium render as boxes)"
		fi
	fi
else
	skip "fc-list is not installed"
fi

# old picker library retirement witness (spec 014):
if [ ! -e "$HOME/.config/bin/lib-rofi.sh" ]; then
	ok "the old picker library is retired (native hayato glyph system in effect)"
fi

# The launcher shows application *images*, and Debian's Adwaita has none of this
# session's names, so the image ships the small Hayato theme (48x48 PNGs rendered
# from the Font Awesome codepoints). Without it every org.hayato.* row is a hole.
_icons=""
[ -d /usr/share/icons/Hayato ] || _icons="$_icons /usr/share/icons/Hayato"
[ -r /usr/share/icons/Hayato/index.theme ] || _icons="$_icons Hayato/index.theme"
_iconless=""
# The session's own entries, plus the viewer packages': their Icon= is not their
# binary name (imv asks for multimedia-photo-viewer, papers for org.gnome.Papers)
# and Adwaita 51 has neither, so the same hole appears on those rows.
for _d in /usr/share/applications/org.hayato.*.desktop \
	/usr/share/applications/org.gnome.Papers.desktop \
	/usr/share/applications/imv.desktop \
	/usr/share/applications/mpv.desktop; do
	[ -r "$_d" ] || continue
	_icon=""
	while IFS= read -r _line; do
		case $_line in Icon=*) _icon=${_line#Icon=}; break ;; esac
	done <"$_d"
	[ -n "$_icon" ] || continue
	[ -r "/usr/share/icons/Hayato/48x48/apps/$_icon.png" ] && continue
	# An application's own icon (hicolor, pixmaps) is fine too.
	[ -n "$(find /usr/share/icons /usr/share/pixmaps -name "$_icon.*" 2>/dev/null | head -1)" ] && continue
	_iconless="$_iconless $(basename "$_d" .desktop)=$_icon"
done
if [ -z "$_icons" ] && [ -z "$_iconless" ]; then
	ok "launcher icons complete (Hayato theme, every session entry resolves)"
elif [ -z "$_icons" ]; then
	fail "launcher entries without an icon:$_iconless (a hole in the launcher row)"
else
	fail "icon theme incomplete:$_icons (the launcher shows empty spaces)"
fi
# The command palette (Alt+Shift+D) asks the icon theme for an icon *named after the
# binary* it would run, not for a .desktop icon, so the
# command palette only has icons because make-icons.sh renders them under those
# names too.  Missing ones are a blank 26 px column, not an error.
_runless=""
for _c in foot btop htop lazygit tmux nvim fzf rg bat eza mpv imv chromium; do
	[ -r "/usr/share/icons/Hayato/48x48/apps/$_c.png" ] || _runless="$_runless $_c"
done
if [ -z "$_runless" ]; then
	ok "command palette icons present (the run mode resolves binaries by name)"
else
	warn "command palette icons missing for:$_runless (blank column, not a failure)"
fi





# ---------------------------------------------------------------------------
