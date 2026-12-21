#!/bin/bash
# shellcheck shell=bash disable=SC2088,SC2154
# Sourced by scripts/check-desktop.sh (/usr/libexec/hayato/check/30-desktop.sh).

section "The brand"
# ---------------------------------------------------------------------------
# /etc/os-release is Debian's symlink to /usr/lib/os-release, and base-files
# owns that file: a base-files upgrade can put the symlink back and the image
# then silently calls itself Debian.  The build writes a regular file; this is
# what notices when it is gone.
if [ -r /etc/os-release ]; then
	_os_id=$( (. /etc/os-release 2>/dev/null; printf '%s' "${ID:-}") )
	_os_name=$( (. /etc/os-release 2>/dev/null; printf '%s' "${PRETTY_NAME:-}") )
	_os_ver=$( (. /etc/os-release 2>/dev/null; printf '%s' "${VERSION_ID:-}") )
	if [ "$_os_id" = hayato ] && [[ $_os_name == Hayato* ]]; then
		ok "os-release says $_os_name (ID=$_os_id)"
	else
		fail "/etc/os-release is not Hayato (ID='${_os_id}', PRETTY_NAME='${_os_name}'): base-files may have restored its symlink"
	fi
	# The image's own record of what it was built from.  A hand edit of
	# os-release is allowed; saying a different version than the build did is
	# what this catches.
	_rev_ver=$(sed -n 's/^version //p' /etc/debian-aarch64-revision 2>/dev/null)
	if [ -n "$_rev_ver" ] && [ -n "$_os_ver" ] && [ "$_rev_ver" != "$_os_ver" ]; then
		warn "os-release says VERSION_ID=$_os_ver, but the image was built from version $_rev_ver"
	fi
else
	fail "/etc/os-release is missing"
fi

# The desktop wears the brand's keyboard wallpaper and the lock screen the
# session's own mountain photograph; a missing file leaves sway painting a flat
# colour with no message.
if [ -r "$HOME/Pictures/Wallpapers/hayato.png" ]; then
	ok "desktop wallpaper present"
else
	fail "missing Pictures/Wallpapers/hayato.png: the desktop falls back to a flat colour"
fi
if grep -rqsE 'output \* bg .*Pictures/Wallpapers/' /etc/sway/config "$HOME/.config/sway/config" \
	/etc/sway/config.d "$HOME/.config/sway/config.d" 2>/dev/null; then
	ok "sway paints the theme wallpaper"
else
	fail "no sway drop-in paints a Pictures/Wallpapers image (output * bg): the session falls back to a flat colour"
fi
if [ -r "$HOME/Pictures/Wallpapers/mountains.jpg" ]; then
	ok "lock screen wallpaper present"
else
	fail "missing Pictures/Wallpapers/mountains.jpg: the lock falls back to a flat colour"
fi
if grep -qs 'mountains.jpg' "$HOME/.config/bin/sway-lock" 2>/dev/null; then
	ok "lock screen keeps the mountain wallpaper"
else
	warn "sway-lock no longer names mountains.jpg: the lock falls back to a flat colour"
fi

# The mark itself: the About entry asks for Icon=hayato, and a theme without it
# draws a hole where a picture should be, quietly.
_missing_mark=""
for _f in 16x16/apps/hayato.png 24x24/apps/hayato.png 48x48/apps/hayato.png scalable/apps/hayato.svg; do
	[ -r "/usr/share/icons/Hayato/$_f" ] || _missing_mark="$_missing_mark $_f"
done
if [ -z "$_missing_mark" ]; then
	ok "the theme carries the mark at 16, 24 and 48 px (hayato.png, hayato.svg)"
else
	fail "the theme is missing the mark:$_missing_mark (About Hayato shows a hole)"
fi
# A directory the index does not list is a directory GTK never looks in, so the
# 16 px form would be drawn by scaling the 48 instead of from the grid.
for _d in 16x16/apps 24x24/apps 48x48/apps; do
	grep -qs "$_d" /usr/share/icons/Hayato/index.theme ||
		fail "index.theme does not list $_d: the mark is resampled, not sampled"
done

# The card the launcher's About row opens, and the logo fastfetch draws there.
if [ -r "$HOME/.config/fastfetch/config.jsonc" ]; then
	ok "fastfetch config present"
else
	warn "no ~/.config/fastfetch/config.jsonc: About shows Debian's swirl"
fi
if [ -r "$HOME/.config/hayato/wordmark.txt" ]; then
	ok "fastfetch wordmark present"
else
	warn "no ~/.config/hayato/wordmark.txt: fastfetch's logo has nothing to draw"
fi

# The greeter and the virtual terminals are the first and the cheapest surfaces
# a person sees, and both are files a later edit can quietly lose.
if grep -qsE 'hayato-greeter|light. fast. fun.' /etc/greetd/config.toml 2>/dev/null ||
	grep -qs 'light. fast. fun.' /etc/hayato/greeter.toml 2>/dev/null; then
	ok "the greeter is configured for Hayato"
else
	warn "the greeter configuration lost hayato-greeter / branding"
fi
grep -qs 'Hayato' /etc/issue 2>/dev/null &&
	ok "virtual terminals greet Hayato" ||
	warn "/etc/issue does not name Hayato"

# The rename was a clean break, so a surviving old name is a reference that was
# missed.  Scoped to the shipped surfaces on purpose: ~/Dev/Hayato carries the
# frozen release notes of the past, and reports/ is hardware evidence.
_stale=$(ls /usr/share/applications/org.nureb.*.desktop 2>/dev/null || true)
if [ -n "$_stale" ]; then
	fail "old desktop entries survive: $(printf '%s ' $_stale)"
else
	ok "no org.nureb.* entries survive"
fi
_stale=$(grep -rlis 'nureb' /usr/share/applications /usr/share/icons/Hayato \
	/usr/share/doc/hayato "$HOME/.config/bin" 2>/dev/null || true)
if [ -n "$_stale" ]; then
	warn "the old name still appears in: $(printf '%s\n' "$_stale" | sed -n '1,3p' | tr '\n' ' ')"
fi

# ---------------------------------------------------------------------------
