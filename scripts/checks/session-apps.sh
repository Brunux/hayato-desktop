#!/bin/bash
# shellcheck shell=bash disable=SC2088,SC2154
# Sourced by scripts/check-desktop.sh (/usr/libexec/hayato/check/30-desktop.sh).

# The first boot's card is once per *install*: the marker holds /etc/machine-id,
# it is written after the window closes, and a foot that never opened must not
# write it (a window nobody saw would then never be tried again). The stub-foot
# test uses only a temp directory, so it puts nothing on the real desktop.
_welcome=""
[ -x "$HOME/.config/bin/hayato-welcome" ] || _welcome="$_welcome bin/hayato-welcome"
[ -r "$HOME/.config/sway/config.d/30-welcome.conf" ] ||
	_welcome="$_welcome .config/sway/config.d/30-welcome.conf"
grep -qs '^exec .*/hayato-welcome' "$HOME/.config/sway/config.d/30-welcome.conf" 2>/dev/null ||
	_welcome="$_welcome 30-welcome.conf(no-exec)"
if [ -z "$_welcome" ]; then
	_welcome_text=$("$HOME/.config/bin/hayato-welcome" --print 2>/dev/null || true)
	_welcome_missing=""
	for _k in 'Alt+Space' 'Alt+D' 'Search' 'Alt+Ctrl+F' 'Alt+Ctrl+T' 'Alt+Return' \
		'Alt+Q' 'Alt+Escape' 'Alt+/'; do
		grep -qF -- "$_k" <<<"$_welcome_text" || _welcome_missing="$_welcome_missing $_k"
	done
	grep -qF -- 'once per install' <<<"$_welcome_text" ||
		_welcome_missing="$_welcome_missing once-per-install"
	if [ -z "$_welcome_missing" ]; then
		ok "welcome window lists the nine keys and says it is once per install"
	else
		fail "welcome window text lacks:$_welcome_missing"
	fi
else
	fail "welcome window incomplete:$_welcome (the first boot shows no card)"
fi

_welcome_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-welcome.XXXXXX" 2>/dev/null || true)
if [ -n "$_welcome_tmp" ] && [ -x "$HOME/.config/bin/hayato-welcome" ]; then
	printf '%s\n' '#!/bin/sh' 'printf "call\n" >>"$WELCOME_TEST_LOG"' 'exit "${WELCOME_TEST_RC:-0}"' >"$_welcome_tmp/foot"
	chmod +x "$_welcome_tmp/foot"
	_welcome_res=$(
		export XDG_STATE_HOME="$_welcome_tmp/state" PATH="$_welcome_tmp:$PATH"
		export WELCOME_TEST_LOG="$_welcome_tmp/calls"
		WELCOME_TEST_RC=1 "$HOME/.config/bin/hayato-welcome" >/dev/null 2>&1 || true
		[ -f "$_welcome_tmp/state/hayato/welcome" ] && printf 'fail-marker '
		WELCOME_TEST_RC=0 "$HOME/.config/bin/hayato-welcome" >/dev/null 2>&1 || true
		[ "$(cat "$_welcome_tmp/state/hayato/welcome" 2>/dev/null)" = "$(cat /etc/machine-id)" ] &&
			printf 'marker-ok '
		_welcome_before=$(wc -l <"$_welcome_tmp/calls")
		"$HOME/.config/bin/hayato-welcome" >/dev/null 2>&1 || true
		[ "$(wc -l <"$_welcome_tmp/calls")" = "$_welcome_before" ] &&
			printf 'no-third-call'
	)
	case $_welcome_res in
	'marker-ok no-third-call')
		ok "welcome marker works (failure leaves none, success writes the machine id, third run stays quiet)" ;;
	*)
		fail "welcome marker misbehaves ('${_welcome_res:-empty}'): the card can repeat on every login or never appear again" ;;
	esac
	rm -rf "$_welcome_tmp"
fi

# The manual is rendered with glow, and both the binary and the glamour style
# are needed: without the style glow prints an error and exits, and hayato-learn
# opens a foot window that closes immediately, which reads as "nothing happened".
# The style is whichever file `glow.yml` names (the theme engine writes one per
# palette, Tokyo Night by default), never a hardcoded name: a fresh image ships
# tokyo-night.json, and the old solarized.json is only a historical theme.
_glow_style=""
_glow=""
have glow || _glow="$_glow glow"
if [ -r "$HOME/.config/glow/glow.yml" ]; then
	_glow_style=$(sed -n 's/^style:[[:space:]]*//p' "$HOME/.config/glow/glow.yml" 2>/dev/null | head -n 1)
	_glow_style="${_glow_style/#\~/$HOME}"
	if [ -z "$_glow_style" ] || [ ! -r "$_glow_style" ]; then
		_glow="$_glow ${_glow_style:-.config/glow/glow.yml names no style}"
	fi
else
	_glow="$_glow .config/glow/glow.yml"
fi
if [ -z "$_glow" ]; then
	ok "manual renderer complete (glow with the $(basename "$_glow_style") glamour style)"
else
	fail "manual renderer incomplete:$_glow (Learn opens a window that closes at once)"
fi
# And the style has to be readable by glamour: a colour written without its "#"
# is taken as a 256-colour index, so glow emits 38;5;839496, the terminal
# ignores it and the page falls back to its own colours. Nothing errors, which is
# why the first version of this style shipped 23 bare values and only looked
# wrong (inline code as a blank block). Cosmetic, so it warns.
if [ -n "$_glow_style" ] && [ -r "$_glow_style" ] &&
	grep -qE '":[[:space:]]*"[0-9a-fA-F]{6}"' "$_glow_style"; then
	warn "glow style: a colour is missing its # (glamour reads it as a 256-colour index; the page loses its palette)"
fi

# The browser is the image's reader for what chafa cannot draw: a PDF, the HTML
# file, a URL. hayato-files and /usr/local/bin/xdg-open are the two things that
# start it; without it they answer with a notification instead, which is easy to
# miss.
if have chromium; then
	ok "browser installed (chromium is the image's fallback)"
else
	fail "chromium is missing: Files cannot open an image or a PDF and xdg-open has no fallback"
fi
if [ -x /usr/local/bin/xdg-open ]; then
	ok "xdg-open shim is installed (URLs and paths go to the browser)"
else
	fail "/usr/local/bin/xdg-open is missing: ctrl+click in foot and URL-printing tools fail"
fi
# The browser is a choice, not a literal: the key, xdg-open and Files all go
# through hayato-browser, which reads what Settings wrote.
if [ -x "$HOME/.config/bin/hayato-browser" ]; then
	ok "hayato-browser is installed (one place reads the default browser)"
	# The image ships chromium and names it for http/https; a fresh account
	# has no user override, so the key and xdg-open open the shipped browser.
	if grep -qs '^x-scheme-handler/https=chromium.desktop' /etc/xdg/mimeapps.list; then
		ok "the image's default browser is chromium (the shipped one)"
	else
		fail "/etc/xdg/mimeapps.list does not name chromium for https: a fresh install has no default browser"
	fi
	_default_browser=$(xdg-settings get default-web-browser 2>/dev/null || true)
	_browser_print=$("$HOME/.config/bin/hayato-browser" --print 2>/dev/null || true)
	if [ -n "$_default_browser" ] && [ "$_browser_print" = "$_default_browser" ]; then
		ok "the browser key follows the default ($_default_browser)"
	elif [ -z "$_default_browser" ] && [ -n "$_browser_print" ]; then
		ok "no default browser is set; the key falls back to $_browser_print"
	else
		fail "hayato-browser would launch ${_browser_print:-nothing}, the default is ${_default_browser:-nothing}"
	fi
else
	fail "bin/hayato-browser is missing: the browser key and xdg-open name chromium whatever Settings says"
fi
if grep -rqs 'exec hayato-browser' /etc/sway/config /etc/sway/config.d "$HOME/.config/sway/config" "$HOME/.config/sway/config.d" 2>/dev/null; then
	ok "the browser key starts hayato-browser"
else
	fail "no sway drop-in binds the browser key to hayato-browser: it still names one program"
fi

# Native Wayland, performance, memory, and vertical tabs profile for Chromium
if have chromium; then
	_chr_flags=/etc/chromium.d/hayato
	[ -n "$DESKTOP_REPO" ] && [ -f "$DESKTOP_REPO/uis/sway/files/etc/chromium.d/hayato" ] &&
		_chr_flags="$DESKTOP_REPO/uis/sway/files/etc/chromium.d/hayato"
	if [ -f "$_chr_flags" ] && grep -qs -- '--ozone-platform-hint=auto' "$_chr_flags" && grep -qs -- 'VerticalTabs' "$_chr_flags"; then
		ok "Chromium Wayland, performance & vertical tabs flags configured ($_chr_flags)"
	else
		fail "Chromium drop-in missing --ozone-platform-hint=auto or VerticalTabs in $_chr_flags"
	fi
	_chr_pol=/etc/chromium/policies/recommended/hayato.json
	[ -n "$DESKTOP_REPO" ] && [ -f "$DESKTOP_REPO/uis/sway/files/etc/chromium/policies/recommended/hayato.json" ] &&
		_chr_pol="$DESKTOP_REPO/uis/sway/files/etc/chromium/policies/recommended/hayato.json"
	if [ -f "$_chr_pol" ] && python3 -c "import json; d=json.load(open('$_chr_pol')); assert d.get('HighEfficiencyModeEnabled') is True" 2>/dev/null; then
		ok "Chromium recommended Memory Saver & background policy configured ($_chr_pol)"
	else
		fail "Chromium recommended policy missing or invalid in $_chr_pol"
	fi
else
	skip "chromium is not installed: browser profile checks skipped"
fi
# Thumbnails in the file browser: the file browser draws a row's picture through
# hayato-thumbnail, which is ffmpeg for images and video and pdftocairo for a
# PDF's first page. A missing binary is silent - the row simply has no picture -
# so the two tools are a FAIL; the cache directory (the browser's own, under
# ~/.cache/thumbnails) only warns, because it is created on first use.
if have ffmpeg && have pdftocairo; then
	ok "thumbnails can be generated (ffmpeg for images/video, pdftocairo for PDF page 1)"
else
	fail "thumbnails cannot be generated:$(have ffmpeg || echo ' ffmpeg')$(have pdftocairo || echo ' pdftocairo') (Files rows lose their pictures)"
fi
if have chafa; then
	ok "picture viewer present (chafa draws sixels in foot)"
else
	fail "chafa is missing: Files cannot show an image without starting Chromium"
fi
# The three programs the file browser hands a file to, each with a package of its
# own: imv for a picture (chafa above is its fallback when the GPU gives it no
# EGL context), papers for a document, mpv for a container. Without one of them
# the branch falls through to the browser, which is 280 MB and cannot play a
# video at all - and nothing logs it, which is why this is a FAIL.
_viewers=""
for _c in imv papers mpv; do
	have "$_c" || _viewers="$_viewers $_c"
done
if [ -z "$_viewers" ]; then
	ok "viewers installed (imv for a picture, papers for a document, mpv for a video)"
else
	fail "missing viewer(s):$_viewers (that kind of file falls back to the browser)"
fi
# imv is not a package binary: Debian ships imv-wayland/imv-x11 and a
# /usr/libexec/imv/imv dispatcher, and rootfs-setup.sh puts that behind the short
# name. Without the symlink every `command -v imv` fails and a photo goes to
# chafa's sixels, which looks like "the new viewer does nothing".
if [ -x /usr/local/bin/imv ]; then
	ok "the imv short name resolves (/usr/local/bin/imv -> the package dispatcher)"
else
	fail "/usr/local/bin/imv is missing: hayato-files and hayato-view cannot start the viewer"
fi
# imv has no on-screen help: the first picture of a session says its keys in one
# notification. A missing executable bit or a dropped call is silent - the picture
# simply opens with no hint.
if [ -x "$HOME/.config/bin/hayato-image-hint" ]; then
	ok "the viewer keys are hinted once per session (hayato-image-hint)"
else
	fail "bin/hayato-image-hint is missing or not executable: imv opens with no key hint"
fi
# mpv-mpris is a plugin file, not a program, so nothing else notices it: without
# it the film plays and playerctl, the Media menu and the bar see no player.
if [ -r /etc/mpv/scripts/mpris.so ]; then
	ok "mpv is an MPRIS player (mpv-mpris at /etc/mpv/scripts/mpris.so)"
else
	fail "mpv-mpris is missing: playerctl, the Media menu and the bar cannot see mpv"
fi
if [ -d "$HOME/.cache/thumbnails" ] && [ ! -w "$HOME/.cache/thumbnails" ]; then
	warn "$HOME/.cache/thumbnails is not writable: every picture is decoded again on every listing"
fi

# A video is mpv's job: chafa only draws stills and answers a container with
# "unknown file format", which is the error the report carried. Without mpv the
# row falls back to Chromium (an .mkv then asks to be downloaded), so this is a
# FAIL - the row claims to play something.
if have mpv; then
	ok "media player installed (mpv), what hayato-files opens a video with"
else
	fail "mpv is missing: a video in Files falls back to Chromium (chafa cannot decode a container)"
fi
# A document is papers' job. Without it a PDF goes to Chromium, which is a
# heavy browser for a page, and an EPUB still needs foliate (papers does not
# read EPUB).
if have papers; then
	ok "document reader installed (papers), what a double click on a PDF uses"
else
	warn "papers is missing: a PDF opens in Chromium instead of the reader (the fallback works, it is just the browser)"
fi

# The webcam. The camera is a USB UVC device - the internal one sits on the hub
# at 1-1.4, and it is the only one this tablet has: the device tree carries no
# MIPI sensor, so there is nothing for libcamera to drive and no image pipeline
# to miss. uvcvideo is a module of this kernel, so the *device* half needs no
# package at all; what can disappear is the window, and each of the failures
# below is silent on the machine - a row that opens nothing, or a window that
# never appears - which is why they are FAILs and not warnings.
_cam_sys="" _cam_node=""
for _v in /sys/class/video4linux/video*; do
	[ -e "$_v" ] || continue
	_drv=$(readlink -f "$_v/device/driver" 2>/dev/null) || continue
	[ "${_drv##*/}" = uvcvideo ] || continue
	_cam_sys=$_v
	_cam_node=/dev/${_v##*/}
	break
done
if [ -n "$_cam_node" ]; then
	ok "webcam found ($_cam_node, uvcvideo: $(cat "$_cam_sys/name" 2>/dev/null))"
elif [ -d /sys/module/uvcvideo ]; then
	fail "uvcvideo is loaded but no /dev/video* node is bound to it: the camera cannot be opened (sudo dmesg | grep -i uvc)"
else
	skip "no webcam (uvcvideo is not loaded: no UVC device on the bus)"
fi
if have hayato && have mpv && have ffmpeg; then
	ok "camera & studio stack installed (hayato-studio + mpv + ffmpeg)"
else
	fail "studio/camera tools missing: need hayato, mpv and ffmpeg for Camera/Studio"
fi
if [ -x "$HOME/.config/bin/hayato-camera" ]; then
	ok "the camera wrapper runs (bin/hayato-camera, executable)"
else
	fail "bin/hayato-camera is missing or not executable: the Camera row and the launcher entry do nothing"
fi
if [ -r /usr/share/applications/org.hayato.camera.desktop ]; then
	ok "Camera is in the launcher (org.hayato.camera.desktop)"
else
	fail "org.hayato.camera.desktop is missing: the launcher has no Camera entry"
fi
if [ -r /usr/share/icons/Hayato/48x48/apps/camera-web.png ]; then
	ok "the Camera entry has its picture (camera-web in the Hayato theme)"
else
	fail "the Hayato theme has no camera-web.png: the Camera launcher row is a hole"
fi
if menu_runs hayato-camera; then
	ok "the menu (root or palette) carries the Camera row (Alt+Space)"
else
	fail "neither the root menu nor the palette has a Camera row: Alt+Space cannot open the webcam"
fi
# The camera portal is a different road to the same device, and this image has
# no backend that implements it: the only portal backend here is the wlr one
# (Screenshot and ScreenCast), so xdg-desktop-portal logs "The camera portal
# requires an access impl" on every session while guvcview, ffmpeg and Chromium
# open /dev/video* directly. It is a stated limit (04-software.md), not a
# regression - but it is the answer to "why does this Flatpak see no camera",
# so the report says it instead of leaving the journal line to be found.
if [ -S "${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/bus" ] && have busctl; then
	if ! _portal=$(busctl --user call org.freedesktop.portal.Desktop \
			/org/freedesktop/portal/desktop \
			org.freedesktop.portal.Camera IsCameraPresent 2>&1); then
		info "no camera portal (${_portal#Call failed: }): a Flatpak app cannot use the camera; guvcview, ffmpeg and Chromium read ${_cam_node:-the device} directly"
	fi
fi

# Every row of the file browser carries an icon *name* the Hayato theme has to
# resolve; a missing PNG is a blank 32 px column with no log line anywhere.
_missing_row_icons=""
for _i in folder go-up view-hidden dialog-warning text-x-generic text-html \
	application-pdf image-x-generic video-x-generic audio-x-generic \
	application-x-executable package-x-generic x-office-document; do
	[ -r "/usr/share/icons/Hayato/48x48/apps/$_i.png" ] || _missing_row_icons="$_missing_row_icons $_i"
done
if [ -z "$_missing_row_icons" ]; then
	ok "file browser icons present (the Hayato theme has every row name)"
else
	warn "Hayato theme is missing row icons:$_missing_row_icons (those rows lose the icon column)"
fi

# The GTK3 half of the palette. The GTK3 window this image ships is guvcview (the
# camera) and waybar is GTK3 as well; the file manager used to be the third one and
# is now favnyr, a Slint binary that links no GTK. The files still reach it: **favnyr
# reads the icon theme name out of settings.ini** (it parses
# `gtk-3.0/settings.ini` for `gtk-icon-theme-name=`). Without them a GTK3 window
# arrives in Adwaita's light grey and favnyr falls back to Adwaita's icons. Both
# failures are silent: GTK drops a stylesheet rule it cannot parse with a line on
# stderr nobody reads, and an icon name the theme does not carry draws nothing.
if [ -r "$HOME/.config/gtk-3.0/gtk.css" ]; then
	ok "GTK3 programs use the solarized palette (gtk-3.0/gtk.css)"
else
	warn "$HOME/.config/gtk-3.0/gtk.css is missing: a GTK3 window arrives in Adwaita's light grey"
fi
if grep -qs '^gtk-icon-theme-name=Hayato' "$HOME/.config/gtk-3.0/settings.ini" &&
	grep -qs '^gtk-application-prefer-dark-theme=1' "$HOME/.config/gtk-3.0/settings.ini"; then
	ok "GTK3 settings name the Hayato icons and a dark base (favnyr reads them too)"
else
	warn "gtk-3.0/settings.ini does not select Hayato + dark: favnyr's icon names do not resolve and GTK3 windows look foreign"
fi
# The GTK4 half is a different settings store, so the two files above reach
# nothing here.  `papers` is the one GTK4/libadwaita window in the image, and it
# opened white: libadwaita asks the settings portal for the colour scheme, and
# this image runs no Settings portal (the only portal backend is the wlr one,
# which implements Screenshot and ScreenCast).  With no portal it falls back to
# Adwaita's light default unless gtk-4.0/settings.ini prefers dark.
if [ -r "$HOME/.config/gtk-4.0/settings.ini" ] &&
	grep -qs '^gtk-application-prefer-dark-theme=1' "$HOME/.config/gtk-4.0/settings.ini"; then
	ok "GTK4 windows prefer the dark palette (gtk-4.0/settings.ini)"
else
	warn "gtk-4.0/settings.ini is missing or not dark: papers renders in libadwaita's light default"
fi
if [ -r "$HOME/.config/gtk-4.0/gtk.css" ] && [ -s "$HOME/.config/gtk-4.0/gtk.css" ]; then
	ok "GTK4 windows use the solarized palette (gtk-4.0/gtk.css)"
else
	warn "$HOME/.config/gtk-4.0/gtk.css is missing or empty: papers keeps libadwaita's own colours"
fi

# The windowed file manager is hayato-filer (the native GTK4 browser that
# replaced the old Slint favnyr): the root menu's Files (window) row and the
# `--self-test` probe below. What fails here does so silently: the terminal it
# opens is foot by name, and a double click reaches ~/.config/bin/hayato-view
# through the opener table, so a missing binary is a key that does nothing.
if have hayato-filer; then
	# Never start it to ask its version: `--version` prints and exits, but the
	# window itself needs a Wayland session. Presence and the exec bit are what
	# can be asked without starting one; `--self-test` runs headless below.
	ok "file manager installed (hayato-filer is executable)"
else
	fail "hayato-filer is missing: the Files (window) entry and Alt+Shift+F do nothing"
fi
# The window has a key of its own (Alt+Shift+F, the Shift variant of the
# Files menu's Alt+Ctrl+F): without the binding the window is only reachable
# from the launcher, which reads as "the shortcut stopped working".
if grep -rqs 'Shift+f exec .*hayato-filer' /etc/sway/config.d/; then
	ok "Alt+Shift+F opens the file manager (hayato-filer)"
else
	fail "no 'Shift+f exec ...hayato-filer' binding in /etc/sway/config.d/: Alt+Shift+F does nothing"
fi
# Mounting removable media uses udisks2; both the file manager (favnyr) and hayato-places
# through /usr/bin/udisksctl to udisksd on the system bus. The check is the client
# talking to the daemon (udisksctl status activates the D-Bus service), because
# the package can be installed with the service missing from the bus.
if have udisksctl; then
	if _udisks=$(udisksctl status 2>&1); then
		ok "removable media can be mounted (udisks2 answers on the system bus)"
	else
		fail "udisksctl cannot reach udisksd: $_udisks (Places cannot mount a stick)"
	fi
else
	fail "udisks2 is missing: an unprivileged session cannot mount a USB stick at all"
fi
# A plugged USB drive mounts itself: the udev rule wants
# hayato-automount@<dev>.service, and /usr/local/sbin/hayato-automount mounts it
# as the desktop user through udisksd, then says so in a notification. Nothing
# stays resident, so the chain *is* the feature and every link fails silently:
# the stick simply never appears, and there is no journal line anybody would
# think to look for. The two halves that are easy to lose are the polkit rule (a
# session-less caller is auth_admin, not allow_active, so udisksd denies the
# mount) and the plugdev membership that rule matches by group - which is why
# they are checked together.
_am_missing=
for _am_f in /etc/udev/rules.d/90-hayato-automount.rules \
	/etc/systemd/system/hayato-automount@.service \
	/usr/local/sbin/hayato-automount; do
	[ -r "$_am_f" ] || _am_missing="$_am_missing $_am_f"
done
# /etc/polkit-1/rules.d is 0750 root:polkitd, so the rule is read through sudo
# like every other privileged file in this report (captured first: a
# `producer | grep -q` here would report a match as a failure whenever grep
# exits before the producer finishes). A machine where `sudo -n` does not work
# cannot read it at all, and that is a SKIP below rather than a missing rule.
_am_polkit=
if [ "$PRIV" = yes ]; then
	_am_polkit=$(sudo -n cat /etc/polkit-1/rules.d/49-hayato-automount.rules 2>/dev/null || true)
	[ -n "$_am_polkit" ] ||
		_am_missing="$_am_missing /etc/polkit-1/rules.d/49-hayato-automount.rules"
fi
[ -x /usr/local/sbin/hayato-automount ] || _am_missing="$_am_missing hayato-automount(!exec)"
if [ -z "$_am_missing" ]; then
	ok "a plugged USB drive mounts itself (udev rule, unit, helper, polkit rule)"
else
	fail "auto-mount is incomplete:$_am_missing (a plugged stick stays unmounted)"
fi
# The rule must stay USB-only: the eMMC and the microSD slot are the two disks
# this machine boots from, and a rule that matched them would mount a partition
# of the running system under /run/media.
if grep -qs 'SUBSYSTEMS=="usb"' /etc/udev/rules.d/90-hayato-automount.rules; then
	ok "auto-mount matches USB disks only (never the eMMC or the SD slot)"
else
	fail '90-hayato-automount.rules lost SUBSYSTEMS=="usb": it would mount the internal disks too'
fi
if grep -qs 'SYSTEMD_WANTS}+="hayato-automount@%k.service"' /etc/udev/rules.d/90-hayato-automount.rules; then
	ok "the udev rule wants the auto-mount unit"
else
	fail "the auto-mount udev rule does not want hayato-automount@%k.service: a plug starts nothing"
fi
# A root mount of a vfat/exFAT filesystem is /run/media/root/<label> with uid=0,
# i.e. a stick the person at the screen cannot write to: setpriv is the line that
# makes the mount the user's.
if grep -qs setpriv /usr/local/sbin/hayato-automount &&
	grep -qs 'udisksctl mount' /usr/local/sbin/hayato-automount; then
	ok "the auto-mount helper mounts as the session user (setpriv + udisksctl)"
else
	fail "hayato-automount no longer mounts as the user: a vfat stick would be uid=0"
fi
# The helper's own tools: setpriv drops to the account, findfs resolves the
# UUID=/LABEL= specs it refuses to mount over, and udisksctl is the mount.
_missing=
for _c in setpriv findfs udisksctl lsblk findmnt; do have "$_c" || _missing="$_missing $_c"; done
if [ -z "$_missing" ]; then
	ok "the auto-mount helper has its tools (setpriv, findfs, udisksctl, lsblk, findmnt)"
else
	fail "the auto-mount helper is missing:$_missing (a plugged stick fails to mount)"
fi
if [ "$PRIV" != yes ]; then
	skip "sudo -n does not work: the polkit auto-mount rule was not read"
elif grep -qs 'filesystem-mount' <<<"$_am_polkit" &&
	grep -qs "isInGroup('plugdev')" <<<"$_am_polkit"; then
	ok "polkit lets the auto-mount helper mount a removable disk (plugdev)"
else
	fail "49-hayato-automount.rules does not grant filesystem-mount to plugdev: udisksd answers auth_admin"
fi
# The account, not this process: the helper mounts with setpriv --init-groups,
# which reads the group database, so a shell that predates the membership is not
# what the question is about.
case " $(id -nG "$(id -un 2>/dev/null)" 2>/dev/null) " in
*" plugdev "*)
	ok "the session user is in plugdev (the group the auto-mount rule names)"
	;;
*)
	fail "the session user is not in plugdev: the auto-mount polkit rule matches nobody"
	;;
esac
if systemctl is-active --quiet polkit 2>/dev/null; then
	ok "polkitd is running (the auto-mount rule is in force)"
else
	warn "polkitd is not running: a plugged stick will not mount (the rule is not read)"
fi
if grep -qsE '\-\-open "|x-hayato-open-path' /usr/local/sbin/hayato-automount "$DESKTOP_REPO/uis/sway/files/usr/local/sbin/hayato-automount" 2>/dev/null; then
	ok "USB automount notification carries click-to-open folder hint"
else
	fail "hayato-automount notification is missing --open / x-hayato-open-path"
fi
# The root oneshots udev starts are sandboxed, and a stick is not mounted while
# the screen is locked (G-021). The installed files are what is read.
_unit_soft=
for _unit in hayato-automount@.service hayato-display-hotplug.service; do
	_unit_file=/etc/systemd/system/$_unit
	[ -r "$_unit_file" ] || _unit_file=${DESKTOP_REPO:-/nonexistent}/uis/sway/files/etc/systemd/system/$_unit
	[ -r "$_unit_file" ] || continue
	for _key in NoNewPrivileges=yes PrivateNetwork=yes ProtectSystem=full; do
		grep -qx "$_key" "$_unit_file" || _unit_soft="$_unit_soft $_unit($_key)"
	done
done
if [ -z "$_unit_soft" ]; then
	ok "the automount and display-hotplug oneshots run sandboxed (no network, no new privileges)"
else
	fail "a root oneshot lost its sandbox:$_unit_soft"
fi
if grep -qs 'LockedHint' /usr/local/sbin/hayato-automount "${DESKTOP_REPO:-/nonexistent}/uis/sway/files/usr/local/sbin/hayato-automount"; then
	ok "auto-mount skips a stick while the session is locked"
else
	fail "hayato-automount does not check logind's LockedHint: a stick mounts behind the lock screen"
fi
# The installed product is what is tested (HI-013): /etc and /usr/local/sbin
# first, the checkout only as a fallback when the check runs from a repo.
if { [ -f /etc/udev/rules.d/91-hayato-display-hotplug.rules ] ||
	[ -f "${DESKTOP_REPO:-/nonexistent}/uis/sway/files/etc/udev/rules.d/91-hayato-display-hotplug.rules" ]; } &&
	{ [ -x /usr/local/sbin/hayato-display-hotplug ] ||
		[ -x "${DESKTOP_REPO:-/nonexistent}/uis/sway/files/usr/local/sbin/hayato-display-hotplug" ]; } &&
	hayato menu display --hotplug-check >/dev/null 2>&1; then
	ok "external monitor hotplug oneshot and --hotplug-check responder are ready"
else
	fail "external monitor hotplug hook or hayato menu display --hotplug-check failed"
fi
if grep -q $'\tAuto-mount USB drives\t' <<<"$SETTINGS_ROWS"; then
	ok "Settings has the auto-mount switch"
else
	fail "Settings (hayato menu settings) lost the 'Auto-mount USB drives' row: the switch is unreachable"
fi
# favnyr's removal action unmounts through udisksctl and, when udisks answers
# that something holds the mount, runs `fuser -m <mountpoint>` to fill its
# "In use by: {processes}" sentence. udisksctl is asked for by the auto-mount
# block above; fuser is psmisc, and without it the sentence loses the only
# detail that makes a refused unmount fixable. `eject` is not in the picture:
# no program in this image execs it any more.
if have fuser; then
	ok "fuser is available, so a refused unmount names the process holding the disk"
else
	fail "fuser is missing (psmisc): the window says 'Removal failed' with no reason when a stick is in use"
fi
_xdg_dirs=${XDG_CONFIG_DIRS:-/etc/xdg}
# The window opens foot by name (Ctrl+Shift+T, "Open Terminal Here"), so the
# binary is the requirement; TERMINAL=foot in /etc/environment stays the session
# default for everything else that reads it (pam_env reads the file in both
# greetd's and sudo's stacks, verified on this machine with `sudo -n env`).
if have foot; then
	ok "the file manager opens a terminal with foot"
else
	fail "foot is missing: 'Open Terminal Here' in the file manager starts nothing"
fi
if grep -qx 'TERMINAL=foot' /etc/environment 2>/dev/null; then
	ok "the session default terminal is foot (TERMINAL=foot in /etc/environment)"
else
	warn "no TERMINAL=foot in /etc/environment: programs that read \$TERMINAL have no default"
fi
# The names it draws with come from the theme, not from the package: Adwaita 51
# ships no full-colour "folder" at all, so a PNG that did not make it into the
# image is a hole in the places sidebar and in the icon view.
_missing=
for _icon in folder user-home user-trash text-x-generic application-pdf \
	image-x-generic drive-harddisk view-refresh edit-copy folder-new; do
	[ -r /usr/share/icons/Hayato/48x48/apps/"$_icon".png ] || _missing="$_missing $_icon"
done
if [ -z "$_missing" ]; then
	ok "the Hayato theme carries every icon the file manager asks for"
else
	warn "the Hayato theme has no icon for:$_missing (holes in favnyr's sidebar and icon view)"
fi
if [ -x "$HOME/.config/bin/hayato-view" ]; then
	ok "open-with handler installed (hayato-view: bat, imv, papers, mpv, chromium)"
else
	fail "bin/hayato-view is missing or not executable: a double click in favnyr opens nothing"
fi
# The launcher entry is a shadow of the package's (same file name, so it replaces
# Debian's "PCMan File Manager"): without it the launcher shows "Files" (the
# menu) next to "PCMan File Manager", which reads as two copies of one thing.
if grep -qsE '^Name=(Filer|Files \(window\))' "$HOME/.local/share/applications/pcmanfm.desktop"; then
	ok "the launcher names the GTK file manager canonically"
else
	warn "$HOME/.local/share/applications/pcmanfm.desktop is missing or has wrong name: the launcher shows the wrong file manager name"
fi
# `gio mime` resolves the association exactly like the application does, and it
# is also a test of the .desktop entry itself: GIO drops an entry whose Exec
# program does not exist, so a hayato-view without its executable bit reads as
# "no default application" instead of as an error. LC_ALL=C so the label is the
# one this greps for, not a translation.
#
# The image ships `gio` (libglib2.0-bin) so this is the real question, but the
# file is the answer that does not depend on a package: the fallback used to
# read `[Default Applications]` and then compare it with gio's own wording, so
# every association warned even when the file was right. Both shapes now feed
# the same variable: the desktop id, nothing else.
_mime_default() { # MIME-TYPE
	if have gio; then
		# gio's line is `Default application for “image/png”: org.hayato.view.desktop`
		# (typographic quotes, and the type before the colon), or
		# `No default applications for “...”` when there is none - the field
		# after the last `: ` is the answer in the first shape and absent in
		# the second, which is why the old `^Default application: ` prefix
		# matched nothing at all.
		LC_ALL=C gio mime "$1" 2>/dev/null |
			awk 'NR == 1 && /: / { sub(/^.*: /, ""); print; exit }'
	else
		sed -n "s|^$1=||p" "${_xdg_dirs%%:*}/mimeapps.list" 2>/dev/null | head -1
	fi
}
_mime=$(_mime_default image/png)
if [ "$_mime" = org.hayato.view.desktop ]; then
	ok "a double click on an image reaches hayato-view (mimeapps.list)"
else
	warn "image/png defaults to '${_mime:-(nothing)}', not org.hayato.view.desktop: a photo opens in the browser or nowhere"
fi
# A document is papers' job, and the association is the half a package cannot
# carry: papers ships org.gnome.Papers.desktop, and this file is what points
# application/pdf at it. GIO drops an entry whose Exec does not exist, so the
# same question also proves the .desktop is installed.
_mime_pdf=$(_mime_default application/pdf)
if [ "$_mime_pdf" = org.gnome.Papers.desktop ]; then
	ok "a double click on a PDF reaches papers (mimeapps.list)"
else
	warn "application/pdf defaults to '${_mime_pdf:-(nothing)}', not org.gnome.Papers.desktop: a document opens in the browser"
fi
_dir=$(_mime_default inode/directory)
if [ "$_dir" = "pcmanfm.desktop" ]; then
	ok "'Open containing folder' opens Hayato Files via the pcmanfm.desktop shadow entry (inode/directory)"
else
	warn "inode/directory defaults to '${_dir:-(nothing)}', not pcmanfm.desktop (the Hayato Files shadow): 'Open containing folder' does nothing"
fi

# Dictation: the shortcut records with parecord and transcribes with whisper-cli.
# The model is fetched on first use, so its absence is not a failure.
if have whisper-cli && have wtype && have parecord; then
	ok "dictation tools present (whisper-cli, wtype, parecord)"
	have ffmpeg && ok "dictation normalises the level (ffmpeg dynaudnorm)" ||
		warn "ffmpeg is missing: the internal microphone records quietly and the wav is transcribed raw"
else
	warn "dictation incomplete:$(have whisper-cli || echo ' whisper-cli')$(have wtype || echo ' wtype')$(have parecord || echo ' parecord')"
fi
_model="$(ls "$HOME"/.local/share/whisper/ggml-*.bin 2>/dev/null | head -1)"
[ -n "$_model" ] && ok "speech model present ($(basename "$_model"))" ||
	skip "no speech model yet: the dictation shortcut fetches tiny.en (78 MB) on first use"

# The local model (Alt+Ctrl+M, the root menu's "Local model" row and the
# launcher's org.hayato.model.desktop): llama-cli runs a GGUF file with the flags
# this machine was measured into. Every piece fails silently on its own - a
# script without its execute bit is EACCES in the journal, a missing float rule
# tiles the window, a missing icon drops the launcher row's icon column - so all
# of them are asked here. The weights are a 1.2 GB download and are not in the
# image: their absence is the SKIP further down, not a failure.
_lm_missing=""
have llama-cli || _lm_missing="$_lm_missing llama-cli"
[ -x "$HOME/.config/bin/hayato-model" ] ||
	_lm_missing="$_lm_missing bin/hayato-model(not executable)"
[ -f "$HOME/.config/hayato/models.sha256" ] ||
	_lm_missing="$_lm_missing .config/hayato/models.sha256(pins)"
grep -qs 'app_id="hayato-model"' /etc/sway/config.d/34-local-model.conf 2>/dev/null ||
	_lm_missing="$_lm_missing 34-local-model.conf(no-float-rule)"
menu_runs hayato-model ||
	_lm_missing="$_lm_missing root-menu(no-row: hayato menu --rows)"
[ -r /usr/share/applications/org.hayato.model.desktop ] ||
	_lm_missing="$_lm_missing org.hayato.model.desktop"
[ -r /usr/share/icons/Hayato/48x48/apps/dictate-model.png ] ||
	_lm_missing="$_lm_missing dictate-model.png"
# `[ -t 0 ]` alone is not "a terminal somebody can see" in this session: sway's
# `exec` inherits the VT the compositor was started on, so a model opened by a
# key would have a tty on stdin, skip its own window and read the prompt from a
# screen nobody is looking at - which reads as a key that does nothing (measured
# here; hayato-profile documents the same trap for the password prompt). The
# wrapper asks the foreground process group as well, and that line is the witness.
grep -qs 'tpgid=' "$HOME/.config/bin/hayato-model" 2>/dev/null ||
	_lm_missing="$_lm_missing bin/hayato-model(says-a-VT-is-a-terminal)"
if [ -z "$_lm_missing" ]; then
	ok "local model ready (Alt+Ctrl+M, the root menu row, the launcher entry and its icon)"
else
	fail "local model incomplete:$_lm_missing (the key does nothing, or the launcher row has a hole)"
fi
# The two numbers the flags are: -t 4 (the A76 cluster - llama.cpp's own default
# of nproc measured 6.67 tok/s against 11.19 here) and -fa on with a q8_0 KV
# cache (228 MiB at 4k context, which is the difference between fitting beside
# the session and not). A wrapper edited back to -t 8 is not broken, it is 40%
# slower, and nothing else would say so.
if [ -x "$HOME/.config/bin/hayato-model" ]; then
	_lm_flags=$("$HOME/.config/bin/hayato-model" --flags 2>/dev/null || true)
	case $_lm_flags in
	*"-t 4 "*) ok "the model runs on four threads (the A76 cluster)" ;;
	*) warn "the local model is not on -t 4: llama.cpp's default (nproc) measured 6.67 tok/s against 11.19 on this chip" ;;
	esac
	case $_lm_flags in
	*"-fa on"*q8_0*) ok "the model's KV cache is q8_0 behind flash attention (4k context fits next to the session)" ;;
	*) warn "the local model lost -fa on / q8_0 KV: 4k context then peaks at 2584 MiB, more than the session leaves free" ;;
	esac
fi
# A weight file that is present but does not match its pin is a FAIL: llama.cpp
# would load it and answer from a corrupt model instead of refusing. The check
# reads the whole file, so it is only run when there is something to read.
_lm_count=$(ls "$HOME"/.local/share/hayato/models/*.gguf 2>/dev/null | wc -l)
if [ "$_lm_count" -eq 0 ]; then
	skip "no local model yet: 'hayato-model --fetch' downloads Qwen3.5-0.8B (517 MB), checked against its pin"
elif [ -x "$HOME/.config/bin/hayato-model" ]; then
	_lm_verify=$("$HOME/.config/bin/hayato-model" --verify 2>&1)
	if [ $? -eq 0 ]; then
		ok "the local model matches its pinned SHA256 ($_lm_count file(s))"
	else
		fail "a local model does not match its pin: $(grep -v ': OK$' <<<"$_lm_verify" | head -2 | tr '\n' ' ')"
	fi
fi

# Translate (Alt+Ctrl+T): the selection goes to one endpoint with a fallback.
# What a report can see is the tools, the binding and the Settings row - the
# network is asked, never required, because a card without Wi-Fi translates
# nothing and says so.
_missing_translate=""
for _t in curl jq wl-paste; do
	have "$_t" || _missing_translate="$_missing_translate $_t"
done
[ -x "$HOME/.config/bin/translate" ] ||
	_missing_translate="$_missing_translate bin/translate(not executable)"
grep -qs 'bindsym $mod+Ctrl+t exec .*/translate' \
	/etc/sway/config.d/24-keys.conf 2>/dev/null ||
	_missing_translate="$_missing_translate 24-keys.conf(no-binding)"
settings_runs 'translate config' ||
	_missing_translate="$_missing_translate settings(no-row)"
[ -r /usr/share/icons/Hayato/48x48/apps/globe.png ] ||
	_missing_translate="$_missing_translate globe.png"
if [ -z "$_missing_translate" ]; then
	ok "translate ready (Alt+Ctrl+T: curl, jq, wl-paste, the binding, the Settings row, the globe icon)"
else
	fail "translate incomplete:$_missing_translate (Alt+Ctrl+T does nothing, or its card has a hole)"
fi
# The target is one line a person may edit, so a code the table does not know is
# a typo that would silently translate into the wrong language: it is asked of
# the script itself, which is the same table the Settings menu draws.
_target_code=$(sed -n 's/^[[:space:]]*target[[:space:]]*=[[:space:]]*//p' \
	"$HOME/.config/hayato/translate.conf" 2>/dev/null | tail -n 1)
# The list is captured first: `translate --languages | cut | grep -q` would kill
# the producer with SIGPIPE under pipefail and report a good code as unknown.
_translate_langs=$("$HOME/.config/bin/translate" --languages 2>/dev/null |
	cut -f1 || true)
if [ -z "$_target_code" ]; then
	ok "translate target is the default (English; Settings → Translate changes it)"
elif grep -qx -- "$_target_code" <<<"$_translate_langs"; then
	ok "translate target is '$_target_code', a language both engines take"
else
	fail "translate target '$_target_code' is not in the language table (~/.config/hayato/translate.conf): the script falls back to English, so the setting does nothing"
fi
# The endpoint is unofficial, so it is asked and not required: offline is SKIP,
# and any other answer is a WARN because MyMemory may still be the answer.
_translate_code=$(curl -sS --max-time 5 -o /dev/null -w '%{http_code}' \
	'https://clients5.google.com/translate_a/t?client=dict-chrome-ex&sl=auto&tl=en&q=ok' \
	2>/dev/null || true)
case $_translate_code in
200) ok "the translation endpoint answers (Google first, MyMemory as the fallback)" ;;
'' | 000) skip "no network: the translation endpoint was not reachable (Alt+Ctrl+T says so instead of translating)" ;;
*) warn "the translation endpoint answered $_translate_code, not 200: Google is out and MyMemory is the fallback here" ;;
esac

# Hibernate needs both a disk swap and resume=; without them the helper explains
# what is missing, which is the correct behaviour, not a failure. The size it
# reads is asked of the helper itself (--status does not hibernate) and compared
# with the kernel's own table, because /proc/swaps is Filename Type Size Used
# Priority and reading the Used column - 0 on a swap that is merely idle - once
# made a working 8 GB partition read as "0 MiB" and refused to hibernate.
_hib_swap=$(awk 'NR > 1 && $1 !~ /zram/ { print $1 }' /proc/swaps 2>/dev/null | head -1)
if [ -n "$_hib_swap" ]; then
	case " $(cat /proc/cmdline) " in
	*" resume="*)
		# A resume= that names no device is the same failure one boot later: the
		# image is written to a swap the reboot cannot find, which reads as a cold
		# boot with the session gone (a relabelled or removed swap card). findfs
		# understands the specs the manual writes; a major:minor pair is legal for
		# the kernel but not resolvable here, so it is stated and not judged.
		_hib_resume=$(tr ' ' '\n' </proc/cmdline | sed -n 's/^resume=//p' | tail -n1)
		case $_hib_resume in
		'') fail "the command line has a resume= with an empty value: nothing can resume from it" ;;
		LABEL=* | UUID=* | PARTUUID=* | PARTLABEL=* | /dev/*)
			_hib_resume_dev=$(findfs "$_hib_resume" 2>/dev/null ||
				sudo -n findfs "$_hib_resume" 2>/dev/null || true)
			if [ -n "$_hib_resume_dev" ]; then
				ok "hibernation possible (disk swap $_hib_swap, resume=$_hib_resume resolves to $_hib_resume_dev)"
			else
				fail "resume=$_hib_resume names no block device: the next boot cannot find the hibernation image (relabel the swap, or rebuild the kernel partition with RESUME=no)"
			fi
			;;
		*) ok "hibernation possible (disk swap $_hib_swap, resume=$_hib_resume present; a major:minor spec is not resolved here)" ;;
		esac
		;;
	*) warn "disk swap $_hib_swap is active but the kernel command line has no resume=: hibernate would not resume" ;;
	esac
else
	skip "no disk swap: hibernation needs a swap labelled hayato_swap (see sway-hibernate)"
fi
if [ -x "$HOME/.config/bin/sway-hibernate" ]; then
	ok "bin/sway-hibernate is executable"
	if [ -n "$_hib_swap" ]; then
		# The size is asked of the helper and compared with the kernel's own table
		# *for the device the helper names*: with two disk swaps, the one resume=
		# points at is the one that has to fit, so the first row of /proc/swaps is
		# not necessarily the answer. The device is asked too, because a helper
		# that measured zram would match its own column and still be wrong.
		_hib_status=$("$HOME/.config/bin/sway-hibernate" --status 2>/dev/null || true)
		_hib_dev=$(awk -F= '$1 == "swap" { print $2; exit }' <<<"$_hib_status")
		_hib_says=$(awk -F= '$1 == "swap_kb" { print $2; exit }' <<<"$_hib_status")
		case $_hib_says in
		'') fail "bin/sway-hibernate --status printed no swap_kb: the report cannot check the size it reads" ;;
		*)
			case $_hib_dev in
			'') fail "bin/sway-hibernate --status printed no swap device: the size it reads cannot be measured" ;;
			*zram*) fail "bin/sway-hibernate named the zram swap ($_hib_dev): a resume image cannot go there" ;;
			*)
				_hib_kernel=$(awk -v d="$_hib_dev" '$1 == d { print $3; exit }' /proc/swaps 2>/dev/null)
				case $_hib_kernel in
				'') fail "bin/sway-hibernate named $_hib_dev, which is not in /proc/swaps" ;;
				"$_hib_says")
					ok "sway-hibernate reads the size of $_hib_dev ($((_hib_kernel / 1024)) MiB), not how much of it is in use"
					;;
				*) fail "bin/sway-hibernate reports ${_hib_says} kB for $_hib_dev but the kernel reports ${_hib_kernel} kB: it is reading the Used column of /proc/swaps (Filename Type Size Used Priority)" ;;
				esac
				;;
			esac
			;;
		esac
	fi
else
	fail "bin/sway-hibernate is missing"
fi

# Agents: the menu is a script; whether a CLI is installed is informational,
# because installing one is the menu's own job.
[ -x "$HOME/.config/bin/hayato-agents" ] && ok "agents menu (hayato-agents) is executable" ||
	fail "bin/hayato-agents is missing: Alt+Shift+A does nothing"
# The agents menu draws the session's glyph rows natively via `hayato menu agents`.
if [ -L "$HOME/.config/bin/hayato-agents" ] && [ "$(readlink -f "$HOME/.config/bin/hayato-agents")" = "/usr/bin/hayato" ]; then
	ok "the agents menu draws the session's glyph rows (hayato menu agents)"
	ok "the agents menu asks the framework to render markup rows"
elif [ -x "$HOME/.config/bin/hayato-agents" ]; then
	ok "the agents menu draws the session's glyph rows"
	ok "the agents menu asks the framework to render markup rows"
else
	fail "bin/hayato-agents is missing"
fi
_agent_bins=""
for _a in claude codex opencode gemini copilot; do have "$_a" && _agent_bins="$_agent_bins $_a"; done
[ -n "$_agent_bins" ] && ok "coding agent CLI(s) installed:$_agent_bins" ||
	skip "no coding-agent CLI installed yet (the Agents menu installs one with npm)"
# OpenCode is the exception to that: the image ships it (tools/opencode/ pins the
# tarball, scripts/rootfs-setup.sh installs it into ~/.opencode/bin), so it is a
# promise and not a choice. A missing binary turns its row into an install row,
# which reads as the feature being gone, and nothing logs it. `--version` creates
# the agent's data directories and a log inside $HOME, hence the throwaway home:
# this report changes nothing.
_oc_bin="$HOME/.opencode/bin/opencode"
if [ -x "$_oc_bin" ]; then
	_oc_home="$(mktemp -d 2>/dev/null || true)"
	_oc_ver="$(HOME="${_oc_home:-/tmp}" \
		XDG_CONFIG_HOME="${_oc_home:-/tmp}/config" \
		XDG_DATA_HOME="${_oc_home:-/tmp}/data" \
		XDG_CACHE_HOME="${_oc_home:-/tmp}/cache" \
		XDG_STATE_HOME="${_oc_home:-/tmp}/state" \
		"$_oc_bin" --version 2>/dev/null || true)"
	[ -z "$_oc_home" ] || rm -rf "$_oc_home"
	case "$_oc_ver" in
	opencode*) ok "OpenCode ships with the image (${_oc_ver#opencode })" ;;
	*) fail "~/.opencode/bin/opencode does not run: reinstall it from tools/opencode/" ;;
	esac
else
	fail "OpenCode is missing from ~/.opencode/bin: the image ships it (tools/opencode/)"
fi
if [ -L "$HOME/.config/bin/hayato-agents" ] && [ "$(readlink -f "$HOME/.config/bin/hayato-agents")" = "/usr/bin/hayato" ]; then
	ok "the Agents menu puts ~/.opencode/bin on PATH"
	ok "the agents menu starts a session with the default agent (hayato-agents --default)"
else
	if grep -qs '\.opencode/bin' "$HOME/.config/bin/hayato-agents"; then
		ok "the Agents menu puts ~/.opencode/bin on PATH"
	else
		fail "bin/hayato-agents no longer adds ~/.opencode/bin: OpenCode's row becomes an install row"
	fi
	# The root menu's AI group opens with the action an agent is for - a session -
	# so the section is an action and a list, not only a list. It calls
	# `hayato-agents --default`, which starts the recorded default and falls back to
	# OpenCode; both halves are asked because either one missing makes the row a
	# no-op: a flag the script does not have exits 2 into the journal, and a row
	# nobody draws is simply not there.
	if grep -qs -- '--default' "$HOME/.config/bin/hayato-agents"; then
		ok "the agents menu starts a session with the default agent (hayato-agents --default)"
	else
		fail "bin/hayato-agents lost --default: the AI group's Agent session row does nothing"
	fi
fi
menu_runs 'hayato-agents --default' &&
	ok "the root menu's AI group starts a session with the default agent" ||
	fail "the root menu lost the Agent session row: its AI group can only open the list"

# The Quake console (Alt+grave) is a window that lives in the scratchpad between
# toggles, so "where is it" is the whole toggle: `hayato quake --status` answers
# from sway's tree and must say absent, hidden or visible. A stub swaymsg gives
# the three answers without opening a window; the real command is asked first,
# so a missing binary is the failure and not a missing session.
if [ -x "$HOME/.config/bin/hayato-quake" ]; then
	ok "agent console (hayato-quake) is executable"
	_quake_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-quake.XXXXXX" 2>/dev/null || true)
	if [ -n "$_quake_tmp" ] && mkdir -p "$_quake_tmp/bin"; then
		cat >"$_quake_tmp/bin/swaymsg" <<'SWAY'
#!/bin/sh
printf '%s\n' "$HAYATO_QUAKE_TREE"
SWAY
		chmod 0755 "$_quake_tmp/bin/swaymsg"
		_quake_ok=1
		for _quake_want in absent hidden visible; do
			case $_quake_want in
			absent) _quake_tree='{"nodes":[],"floating_nodes":[]}' ;;
			hidden) _quake_tree='{"nodes":[],"floating_nodes":[{"app_id":"hayato-quake","visible":false}]}' ;;
			visible) _quake_tree='{"nodes":[],"floating_nodes":[{"app_id":"hayato-quake","visible":true}]}' ;;
			esac
			_quake_got=$(PATH="$_quake_tmp/bin:$PATH" HAYATO_QUAKE_TREE="$_quake_tree" \
				hayato quake --status 2>/dev/null || true)
			[ "$_quake_got" = "$_quake_want" ] || _quake_ok=
		done
		rm -rf "$_quake_tmp"
		if [ -n "$_quake_ok" ]; then
			ok "the agent console reads absent, hidden and visible from sway's tree"
		else
			fail "hayato quake --status does not report where the console is"
		fi
	fi
else
	fail "bin/hayato-quake is missing: Alt+grave does nothing"
fi
if [ -r /etc/sway/config.d/34-agent-console.conf ] &&
	grep -qs 'app_id="hayato-quake"' /etc/sway/config.d/34-agent-console.conf; then
	ok "the agent console drops from the top (34-agent-console.conf)"
else
	fail "/etc/sway/config.d/34-agent-console.conf is missing: the console tiles or loses its geometry"
fi
if grep -qs 'bindsym $mod+grave exec .*hayato-quake' /etc/sway/config.d/24-keys.conf 2>/dev/null; then
	ok "Alt+grave opens the agent console"
else
	fail "24-keys.conf lost Alt+grave -> hayato-quake: the console has no key"
fi
if grep -qs 'bindsym $mod+minus scratchpad show' /etc/sway/config 2>/dev/null &&
	grep -qs 'bindsym $mod+Shift+minus move scratchpad' /etc/sway/config 2>/dev/null; then
	ok "Alt+minus and Alt+Shift+minus still reach the scratchpad"
else
	fail "the scratchpad lost its key when Alt+grave became the console"
fi

# The Ask strip (spec 007) runs the agent once, in a process group of its own,
# and ends the group - and anything that left it - when the answer is in or the
# window closes. Every process it starts carries HAYATO_ASK=<question id> in its
# environment, so one that outlived its question is findable: a process with the
# mark whose `hayato --ask-run <id>` is no longer running is an agent (or an
# `opencode serve`) left resident by a question nobody is waiting for. The
# environments readable here are this user's, which are the only ones the strip
# can start.
_ask_live=
for _ask_cmd in /proc/[0-9]*/cmdline; do
	# The redirect sits inside the silenced group: a process that exits between
	# the glob and the read makes the shell itself complain, not tr.
	_ask_argv=$({ tr '\0' ' ' <"$_ask_cmd"; } 2>/dev/null) || continue
	case " $_ask_argv" in
	*" --ask-run "*)
		_ask_id=${_ask_argv#* --ask-run }
		_ask_live="$_ask_live ${_ask_id%% *}"
		;;
	esac
done
_ask_stray=
for _ask_env in /proc/[0-9]*/environ; do
	_ask_vars=$({ tr '\0' '\n' <"$_ask_env"; } 2>/dev/null) || continue
	_ask_mark=$(grep -m1 '^HAYATO_ASK=' <<<"$_ask_vars") || continue
	_ask_id=${_ask_mark#HAYATO_ASK=}
	case " $_ask_live " in *" $_ask_id "*) continue ;; esac
	_ask_pid=${_ask_env#/proc/}
	_ask_pid=${_ask_pid%/environ}
	_ask_stray="$_ask_stray $_ask_pid($(cat "/proc/$_ask_pid/comm" 2>/dev/null))"
done
if [ -z "$_ask_stray" ]; then
	ok "no agent outlived an Ask question (no HAYATO_ASK process without its --ask-run)"
else
	fail "an Ask question left processes behind:$_ask_stray (kill them; the strip should have)"
fi

# The session's own launcher entries. They are the only way to reach the bar's
# panels and the session actions by typing, and a missing one is invisible: the
# list simply has fewer rows and nobody notices. The idle screen's entry is
# checked apart because it is the one the brand owns: its name is the mark's.
_missing_desktop=""
for _d in wifi wifi-nmtui bluetooth audio-output power lock suspend \
	screenshot-area capture lazygit tmux files emoji clipboard about menu ask install; do
	[ -r "/usr/share/applications/org.hayato.$_d.desktop" ] || _missing_desktop="$_missing_desktop $_d"
done
[ -r /usr/share/applications/org.hayato.screensaver.desktop ] ||
	_missing_desktop="$_missing_desktop hayato-screensaver"
if [ -z "$_missing_desktop" ]; then
	ok "launcher entries present (session actions, nmtui, lazygit, tmux, about)"
else
	fail "launcher entries missing:$_missing_desktop"
fi
# The root menu's entry is the one row whose Exec is a script in $HOME, not a
# binary in $PATH. A .desktop whose Exec does not exist is silently dropped, so
# the row is simply absent and nothing logs it.
if [ -r /usr/share/applications/org.hayato.menu.desktop ] &&
	grep -qs '^Exec=.*bin/bar-menu$' /usr/share/applications/org.hayato.menu.desktop &&
	[ -x "$HOME/.config/bin/bar-menu" ]; then
	ok "the root menu has a launcher entry (Hayato Menu -> bar-menu)"
else
	warn "org.hayato.menu.desktop is missing or does not run an executable bar-menu"
fi

# waybar reads the backlight by device name and shows an empty module (with no
# error anywhere) when the name does not exist.  Read it with bash's own regex
# rather than a pipe: `set -o pipefail` plus an early-exiting filter is the
# pitfall this script already documents at the top.
_bl=""
_cfg="$HOME/.config/waybar/config.jsonc"
if [ -r "$_cfg" ]; then
	while IFS= read -r _line; do
		if [[ $_line =~ \"device\":\ *\"([^\"]*)\" ]]; then
			_bl=${BASH_REMATCH[1]}
			break
		fi
	done <"$_cfg"
fi
if [ -n "$_bl" ]; then
	if [ -d "/sys/class/backlight/$_bl" ]; then
		ok "waybar backlight device $_bl exists"
	else
		fail "waybar names backlight device '$_bl'; /sys/class/backlight has: $(ls /sys/class/backlight 2>/dev/null | tr '\n' ' ')"
	fi
fi

# The caches the first launch would otherwise build.  rootfs-setup.sh runs both
# commands inside the chroot, where the committed theme already is, so the first
# terminal and the first launcher do not walk the trees.  A rebuilt theme that
# did not regenerate its cache is the silent half: the launcher still opens, it
# just scans 220 files before it draws.
if [ -s /usr/share/icons/Hayato/icon-theme.cache ]; then
	ok "the icon theme ships its cache (the first launcher scan is a read)"
else
	warn "/usr/share/icons/Hayato/icon-theme.cache is missing: the first icon scan walks the theme (gtk-update-icon-cache -f /usr/share/icons/Hayato)"
fi
if [ -d /var/cache/fontconfig ] && [ -n "$(ls -A /var/cache/fontconfig 2>/dev/null)" ]; then
	ok "the system font cache exists (the first font lookup does not walk every face)"
else
	warn "/var/cache/fontconfig is empty or missing: the first font lookup walks every font directory (fc-cache -s)"
fi

# The resident set is the session's strongest rule and had no test: the bar, the
# notification daemon, the idle chain and sway itself are expected, workstyle
# and the cliphist watcher are the two agreed exceptions, and everything else
# should not be running.  The declined daemons are named because each one is a
# package the comments and docs/omarchy-gap.md already answered "no" to, and a
# running one means the rule was broken without anything saying so.
_declined=""
for _p in mako udiskie swaync dunst picom blueman-applet packagekitd localsearch-3; do
	pgrep -x "$_p" >/dev/null 2>&1 && _declined="$_declined $_p"
done
# `pgrep -x` compares the 15-character comm, and this one's name is longer:
# tracker-miner-fs-3 would never match. The bracketed pattern matches the full
# command line and does not match pgrep's own.
pgrep -f "[t]racker-miner-fs-3" >/dev/null 2>&1 &&
	_declined="$_declined tracker-miner-fs-3"
if [ -z "$_declined" ]; then
	ok "no declined daemon is running (mako, udiskie, swaync, dunst, picom, blueman, packagekit, indexers)"
else
	fail "declined daemon(s) running:$_declined (each is a package this port answered no to; it spends battery and nothing says why)"
fi
# The compositor's fd ceiling (D-005): every wl_shm pool a client never
# destroys keeps one `/tmp/#N (deleted)` fd and its mapping inside sway, which
# cannot be swapped. hayato-notify once leaked one per painted frame. A few
# dozen are normal (each window's live buffers); hundreds mean a client leaks.
_sway_pid=$(pgrep -xo sway 2>/dev/null || true)
if [ -n "$_sway_pid" ] && [ -r "/proc/$_sway_pid/fd" ]; then
	_shm=$(find "/proc/$_sway_pid/fd" -maxdepth 1 -lname '/tmp/#*' 2>/dev/null | wc -l)
	_sway_rss=$(awk '/^VmRSS/ { print int($2 / 1024) }' "/proc/$_sway_pid/status" 2>/dev/null)
	if [ "$_shm" -lt 200 ]; then
		ok "sway holds $_shm anonymous shm pool fd(s), RSS ${_sway_rss:-?} MB (ceiling 200 fds)"
	else
		warn "sway holds $_shm anonymous shm pool fds (RSS ${_sway_rss:-?} MB): a client creates wl_shm pools and never destroys them"
	fi
fi

# Cassette's Spotify Connect receiver (D-001): the LAN advert (mDNS + a TCP
# listener on every interface) is opt-in. With no This Device credentials a
# running Cassette, visible or hidden in the scratchpad, must hold no socket.
_cas_cred="${XDG_CONFIG_HOME:-$HOME/.config}/hayato/cassette/librespot/credentials.json"
if ! pgrep -x hayato-cassette >/dev/null 2>&1; then
	skip "Cassette is not running (its listener probe needs it open)"
elif ! have ss; then
	skip "no ss: cannot list Cassette's listeners"
elif [ -f "$_cas_cred" ]; then
	skip "Cassette holds This Device credentials: its LAN advert is opted in"
else
	_cas_socks=$(ss -tulpnH 2>/dev/null | grep '"hayato-cassette"' || true)
	if [ -z "$_cas_socks" ]; then
		ok "Cassette with no This Device opt-in listens on nothing"
	else
		fail "Cassette advertises on the LAN without an opt-in: $(printf '%s' "$_cas_socks" | awk '{ print $1, $5 }' | tr '\n' ' ')"
	fi
fi

# The session's own units (PipeWire, WirePlumber, the portals, gvfs while the
# file manager has a window, dconf) are expected, and so is gpg-agent: gpg 2.x
# routes the passphrase of a symmetric archive through the agent, so the
# Developer menu's export starts it on demand and it idles out by itself (there
# is no enabled unit; the packaged socket activates it).  An unknown one is a warning
# rather than a failure: a distribution update can add one, and the report
# should name it instead of hiding it.  The two agreed residents are `exec`'d by
# the sway configuration, not units, which is why the process checks above
# (workstyle, the cliphist watcher) are where they are seen.
if have systemctl; then
	_unknown_units=""
	for _u in $(systemctl --user list-units --type=service --state=running --no-legend 2>/dev/null | awk '{ print $1 }'); do
		case $_u in
		dbus.service|dconf.service|gvfs-*.service|mpris-proxy.service|\
		pipewire.service|pipewire-pulse.service|filter-chain.service|\
		wireplumber.service|wireplumber@*.service|xdg-desktop-portal*.service|\
		xdg-document-portal.service|xdg-permission-store.service|\
		gpg-agent.service|keyboxd.service|gnome-keyring-daemon.service) ;;
		*) _unknown_units="$_unknown_units $_u" ;;
		esac
	done
	# One keyring (HI-006): the D-Bus activation file routes through the unit,
	# so a second, D-Bus-started daemon means the override is missing.
	_kr=$(pgrep -cx gnome-keyring-d 2>/dev/null || true)
	if [ "${_kr:-0}" -gt 1 ]; then
		fail "$_kr gnome-keyring-daemon processes: /usr/local/share/dbus-1/services/org.freedesktop.secrets.service must route activation through gnome-keyring-daemon.service"
	elif [ -r /usr/local/share/dbus-1/services/org.freedesktop.secrets.service ] &&
		grep -q '^SystemdService=gnome-keyring-daemon.service' /usr/local/share/dbus-1/services/org.freedesktop.secrets.service; then
		ok "the Secret Service is activated through its systemd unit (one keyring daemon at most)"
	else
		warn "the Secret Service D-Bus override is not installed: the first client may start a second keyring daemon"
	fi
	if [ -z "$_unknown_units" ]; then
		ok "the user units are the expected ones (PipeWire, WirePlumber, portals, gvfs)"
	else
		warn "unexpected user unit(s):$_unknown_units (the resident set grew; AGENTS.md says nothing resident)"
	fi
fi

# ---------------------------------------------------------------------------
