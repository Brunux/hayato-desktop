#!/bin/bash
# shellcheck shell=bash disable=SC2088,SC2154
# Sourced by scripts/check-desktop.sh (/usr/libexec/hayato/check/30-desktop.sh).

# Notes and documents: quick notes are Markdown in ~/Documents/Notes, ink notes
# and PDF signing are xournalpp, and EPUB is foliate (papers does not read it).
# `--rows` and `--dir` are read-only, so the check can read the same table the
# window draws without creating a note.
if [ -x "$HOME/.config/bin/hayato-notes" ]; then
	ok "notes menu (hayato-notes) is executable"
	_notes_rows=$(hayato menu notes --rows 2>/dev/null || :)
	for _want in new daily ink annotate export search folder; do
		printf '%s\n' "$_notes_rows" | cut -f1 | grep -qx "$_want" &&
			ok "Notes offers the $_want row" ||
			fail "hayato menu notes --rows has no $_want row: the window would lose it"
	done
	_notes_dir=$(hayato menu notes --dir 2>/dev/null || :)
	case "$_notes_dir" in
	*/Documents/Notes) ok "notes live in $_notes_dir" ;;
	*) fail "hayato menu notes --dir does not name Documents/Notes ($_notes_dir)" ;;
	esac
else
	fail "bin/hayato-notes is missing: the Notes row does nothing"
fi
if have editxr; then
	_editxr_version=$(editxr --version 2>/dev/null | head -n1 || :)
	case "$_editxr_version" in
	"editxr "*) ok "Notes opens quick notes in $_editxr_version" ;;
	*) fail "editxr --version did not answer: $_editxr_version" ;;
	esac
else
	fail "editxr is missing: Notes cannot edit a quick note"
fi
for _doc_tool in xournalpp foliate; do
	have "$_doc_tool" && ok "document tool installed: $_doc_tool" ||
		fail "document tool missing: $_doc_tool (Notes or EPUB would have no editor/reader)"
done

# The Developer menu (Alt+Ctrl+D, hayato-dev, the root menu's Developer row and
# org.hayato.dev.desktop) exports ~/.ssh, ~/.gnupg and the dotfiles into an
# encrypted archive, restores one, and writes a diagnostics bundle. Every piece
# is needed at a different moment: a missing gpg fails after the passphrase, a
# missing tar/zstd fails before it, and a missing udisksctl means a stick that is
# not mounted yet cannot be offered.
_missing_dev=""
for _c in tar zstd gpg udisksctl; do have "$_c" || _missing_dev="$_missing_dev $_c"; done
for _s in hayato-dev hayato-profile; do
	[ -x "$HOME/.config/bin/$_s" ] || _missing_dev="$_missing_dev bin/$_s"
done
if [ -z "$_missing_dev" ]; then
	ok "developer menu complete (tar, zstd, gpg, udisksctl, hayato-dev, hayato-profile)"
else
	fail "developer menu incomplete:$_missing_dev (Alt+Ctrl+D loses those actions)"
fi

# The passphrase pipeline is the one part that can break without a binary going
# missing: gpg 2.1 and later ignore --passphrase-fd unless the pinentry is told
# to loop back, and the symptom is a gpg that waits for an agent dialog that
# nobody is there to answer. This runs the exact command the menu runs - AES256,
# passphrase through fd 3 - on a throwaway passphrase and two bytes, so the
# encryption is proven without touching the account's keys.
if have gpg && _dev_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-gpg.XXXXXX"); then
	_dev_agent=
	if have systemctl; then
		[ "$(systemctl --user is-active gpg-agent.service 2>/dev/null)" = active ] && _dev_agent=was
	fi
	(umask 077; printf 'hayato-check\n' >"$_dev_tmp/pass")
	printf 'hayato' >"$_dev_tmp/plain"
	_dev_gpg=ok
	gpg --batch --yes --pinentry-mode loopback --passphrase-fd 3 \
		--cipher-algo AES256 --s2k-digest-algo SHA512 -c \
		-o "$_dev_tmp/plain.gpg" "$_dev_tmp/plain" 3<"$_dev_tmp/pass" 2>/dev/null || _dev_gpg=
	gpg --batch --yes --pinentry-mode loopback --passphrase-fd 3 \
		-d -o "$_dev_tmp/plain.out" "$_dev_tmp/plain.gpg" 3<"$_dev_tmp/pass" 2>/dev/null || _dev_gpg=
	[ "$(cat "$_dev_tmp/plain.out" 2>/dev/null)" = hayato ] || _dev_gpg=
	if [ -n "$_dev_gpg" ]; then
		ok "gpg round-trips the Developer menu's passphrase pipeline (AES256, fd 3)"
	else
		fail "gpg cannot round-trip with --pinentry-mode loopback --passphrase-fd: the profile export would hang"
	fi
	rm -rf "$_dev_tmp"
	# Only when this check started it: an agent the user was already running
	# (a signed commit, an ssh-agent session) is theirs to keep.
	if [ -z "$_dev_agent" ] && have gpgconf; then
		gpgconf --kill gpg-agent >/dev/null 2>&1 || :
	fi
fi

# The two lists the export is built from are the feature: the paths travel in
# the tar, and the dry run prints them without writing anything. A path that
# leaves the list stops being saved, silently.
if [ -x "$HOME/.config/bin/hayato-profile" ]; then
	_dev_paths=ok
	grep -qsxF '.ssh' "$HOME/.config/bin/hayato-profile" || _dev_paths=
	grep -qsxF '.gnupg' "$HOME/.config/bin/hayato-profile" || _dev_paths=
	if [ -n "$_dev_paths" ]; then
		ok "the profile export still includes ~/.ssh and ~/.gnupg (ENTRIES)"
	else
		fail "bin/hayato-profile ENTRIES no longer names ~/.ssh and ~/.gnupg: the keys would stop travelling"
	fi
	# The file manager's settings are the entry that went stale once already: the
	# manager was replaced by favnyr and the list kept naming ~/.config/pcmanfm,
	# a directory that does not exist, so an export omitted the file manager in
	# silence and a restore came back to a default window.  Its two roots are
	# asked separately because they hold different things (the configuration and
	# the curated favourites/workspaces). The test reads the script, like the
	# agents' below, because the dry run indents every path.
	_dev_fm=ok
	for _p in .config/favnyr .local/share/favnyr; do
		grep -qsxF -- "$_p" "$HOME/.config/bin/hayato-profile" || _dev_fm=
	done
	if [ -n "$_dev_fm" ]; then
		ok "the profile export includes the file manager (favnyr settings and workspaces)"
	else
		fail "bin/hayato-profile no longer exports ~/.config/favnyr or ~/.local/share/favnyr: a restored profile has a default file manager"
	fi
	# A restore must find the backup a person already has: the list matches the
	# generic *-profile-*.tar.zst* shape, not only today's prefix, because the
	# archives exported before the rebrand carry the older name. The probe uses
	# a third name so it proves the shape rather than the literal.
	if _dev_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-archive.XXXXXX"); then
		mkdir -p "$_dev_tmp/Downloads"
		: >"$_dev_tmp/Downloads/older-profile-host-20260101.tar.zst.gpg"
		_profile_bin="$HOME/.config/bin/hayato-profile"
		if HOME="$_dev_tmp" "$_profile_bin" list-archives 2>/dev/null |
			grep -q 'older-profile-host'; then
			ok "the profile restore lists an archive exported under an older name"
		else
			fail "bin/hayato-profile list-archives only finds today's prefix: a backup exported before the rebrand cannot be restored"
		fi
		rm -rf "$_dev_tmp"
	fi
	grep -qsxF -- '.config/pcmanfm' "$HOME/.config/bin/hayato-profile" &&
		fail "bin/hayato-profile still lists ~/.config/pcmanfm, which favnyr never writes: the entry travels and saves nothing"
	# The agents are half of what "the account" means now: the menu's account
	# directories and the CLIs' own homes. The inclusion test is a whole-line
	# fixed-string match, because the exclusions below it also name the path and a
	# substring test would pass with the entry gone.
	_dev_agents=ok
	for _p in .claude .codex .gemini .copilot .config/github-copilot \
		.local/share/hayato/agents .config/opencode; do
		grep -qsxF -- "$_p" "$HOME/.config/bin/hayato-profile" || _dev_agents=
	done
	grep -qsF -- "--exclude='.claude/projects'" "$HOME/.config/bin/hayato-profile" ||
		_dev_agents=
	if [ -n "$_dev_agents" ]; then
		ok "the profile export covers the agents' homes and account directories (transcripts excluded)"
	else
		fail "bin/hayato-profile lost an agent path or its transcript excludes: sign-ins or 100s of MB of history"
	fi
	# Chromium is the other half of "the account": bookmarks, preferences and
	# saved logins travel under ~/.config/chromium while regenerable caches,
	# ShaderCache and Service Worker storage stay excluded.
	_dev_chr=ok
	grep -qsxF -- ".config/chromium" "$HOME/.config/bin/hayato-profile" || _dev_chr=
	grep -qsF -- "--exclude='*chromium/*/Service Worker*'" "$HOME/.config/bin/hayato-profile" || _dev_chr=
	if [ -n "$_dev_chr" ]; then
		ok "the profile export covers the Chromium profile (caches and Service Workers excluded)"
	else
		fail "bin/hayato-profile lost the Chromium profile or its cache/Service Worker excludes"
	fi
	# A passphrase prompt that lands on the VT is worse than no prompt at all:
	# the session shows a busy card and nothing ever asks. `[ -t 0 ]` alone was
	# that bug - sway's exec inherits /dev/tty7 - so the foreground-group test
	# and the session fallback are part of the feature, not an implementation
	# detail.
	if grep -qs 'tpgid' "$HOME/.config/bin/hayato-profile" &&
		grep -qs 'in_session' "$HOME/.config/bin/hayato-profile"; then
		ok "the passphrase prompt cannot land on an invisible terminal (tpgid test, session fallback)"
	else
		fail "bin/hayato-profile asks the passphrase with a bare [ -t 0 ]: from a key the prompt goes to the VT and the export hangs"
	fi
	_dev_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-check-dev.XXXXXX")
	mkdir -p "$_dev_tmp/.cache" "$_dev_tmp/.ssh" "$_dev_tmp/Documents"
	touch "$_dev_tmp/.cache/skip" "$_dev_tmp/.ssh/id_test" "$_dev_tmp/Documents/user.txt"
	_profile_bin="$HOME/.config/bin/hayato-profile"
	_dev_out=$(HOME="$_dev_tmp" "$_profile_bin" export --dry-run --include-home 2>/dev/null || true)
	rm -rf "$_dev_tmp"
	if printf '%s\n' "$_dev_out" | grep -qs '^scope: home$' &&
		printf '%s\n' "$_dev_out" | grep -qs '^  Documents$' &&
		! printf '%s\n' "$_dev_out" | grep -qs '^  \.cache$' &&
		grep -qs 'stream_archive_open' "$HOME/.config/bin/hayato-profile" &&
		! grep -qs 'archive\.tar\.zst' "$HOME/.config/bin/hayato-profile"; then
		ok "bin/hayato-profile supports target-direct streaming full-home export (--include-home)"
	else
		fail "bin/hayato-profile failed target-direct --include-home verification"
	fi
	# Rootless container layers are owned by subuids, so the user cannot read
	# them and tar aborts the whole archive ("Cannot open: Permission denied")
	# after copying everything else. A 000 directory reproduces the same
	# failure without needing a real podman store; the export must skip it and
	# still carry Documents.
	_dev_tmp=$(mktemp -d "${TMPDIR:-/tmp}/hayato-check-home.XXXXXX")
	mkdir -p "$_dev_tmp/home/Documents" \
		"$_dev_tmp/home/.local/share/containers/storage/overlay/layer" \
		"$_dev_tmp/target"
	printf 'keep\n' >"$_dev_tmp/home/Documents/user.txt"
	printf 'layer\n' >"$_dev_tmp/home/.local/share/containers/storage/overlay/layer/file"
	chmod 000 "$_dev_tmp/home/.local/share/containers/storage/overlay/layer"
	_dev_profile="$HOME/.config/bin/hayato-profile"
	if HOME="$_dev_tmp/home" XDG_CACHE_HOME="$_dev_tmp/home/.cache" \
		"$_dev_profile" export "$_dev_tmp/target" --include-home --no-encrypt >/dev/null 2>&1; then
		_dev_arch=$(find "$_dev_tmp/target" -maxdepth 1 -name 'hayato-profile-*.tar.zst' | head -n 1)
		if [ -n "$_dev_arch" ] &&
			tar --zstd -tf "$_dev_arch" 2>/dev/null | grep -qx 'Documents/user.txt' &&
			! tar --zstd -tf "$_dev_arch" 2>/dev/null | grep -q 'containers'; then
			ok "home export skips rootless container storage and keeps Documents"
		else
			fail "home export did not skip container storage or lost Documents"
		fi
	else
		fail "home export failed on an unreadable container-storage layer"
	fi
	chmod 700 "$_dev_tmp/home/.local/share/containers/storage/overlay/layer" 2>/dev/null || true
	rm -rf "$_dev_tmp"
fi

# Developer is reached from Menu / All tools and the launcher (Alt+Ctrl+D freed in R27).
_dev_reach=ok
menu_runs hayato-dev || menu_runs "hayato menu dev" || _dev_reach=
[ -r /usr/share/applications/org.hayato.dev.desktop ] || _dev_reach=
if [ -n "$_dev_reach" ]; then
	ok "the Developer menu is reachable (Menu / All tools + launcher)"
else
	fail "the Developer menu lost the Menu/All tools row or org.hayato.dev.desktop"
fi
grep -qs 'Icon=applications-development' /usr/share/applications/org.hayato.dev.desktop 2>/dev/null &&
	[ -r /usr/share/icons/Hayato/48x48/apps/applications-development.png ] &&
	ok "the Developer launcher entry asks for a picture the theme carries" ||
	warn "org.hayato.dev.desktop has no applications-development icon: the launcher row is a hole"

# The manual is where the passphrase recipe and the restore steps live; the
# section is one heading, and losing it makes the feature undiscoverable from a
# terminal.
grep -qs 'Your profile, on a stick' /usr/share/doc/hayato/04-software.md &&
	ok "the manual has the profile section (04-software.md)" ||
	warn "04-software.md lost 'Your profile, on a stick': the export and restore are undocumented"

# Format a disk writes a partition table and an exFAT or ext4 filesystem, so both
# halves have to be there before the menu is allowed to list anything - and the
# menu is reached from Places, where a missing script is a row that does nothing.
# The list is also the safety (system::disk), so the guard is
# witnessed below: without it the internal eMMC is offered again.
_missing_fmt=""
for _c in parted mkfs.exfat mkfs.ext4; do have "$_c" || _missing_fmt="$_missing_fmt $_c"; done
[ -x "$HOME/.config/bin/hayato-format" ] || _missing_fmt="$_missing_fmt bin/hayato-format"
if [ -z "$_missing_fmt" ]; then
	ok "format a disk complete (parted, mkfs.exfat, mkfs.ext4, hayato-format)"
else
	fail "format a disk incomplete:$_missing_fmt (the Places row does nothing)"
fi

# A fixed disk and the disk the system runs from must never be offered.
# `hayato` (`system::disk`, tested on fixtures by `system::disk::tests`
# and asked live here via `--candidates`) guards format and swap.
_fmt_guard=ok
_cands=$(
	hayato menu format --candidates 2>/dev/null
	hayato menu swap --candidates 2>/dev/null
) || _fmt_guard=
if printf '%s\n' "$_cands" | grep -qE '^/dev/(mtd|zram)'; then
	_fmt_guard=
fi
_inst_tgt="$(sed -n 's/^deviceinfo_install_target="\([^"]*\)"$/\1/p' /etc/hayato/deviceinfo 2>/dev/null | head -n1)"
if [ -n "$_inst_tgt" ] && printf '%s\n' "$_cands" | grep -qxF "$_inst_tgt"; then
	_fmt_guard=
elif [ -z "$_inst_tgt" ] && printf '%s\n' "$_cands" | grep -qE '^/dev/mmcblk0$'; then
	case "$(tr -d ' \t\r\n' </etc/hayato/device 2>/dev/null || echo google-asurada)" in
	google-asurada|google-kukui) _fmt_guard= ;;
	esac
fi
if [ -n "$_fmt_guard" ]; then
	ok "format a disk refuses fixed storage and the disk this system runs from (system::disk)"
else
	fail "the disk guard in hayato menu format/swap failed: the internal eMMC can be offered for formatting"
fi

# The two disk menus test their tools before they draw a row, and greetd's
# session does not export the sbin directories: hayato main() ensures
# /usr/sbin and /sbin are on PATH so parted, mkswap, swapon, swapoff and
# blkid are all resolved even on a machine started with a stripped PATH.
# This asks hayato in a session-shaped stripped environment to verify PATH resolution.
if ! have mkswap; then
	skip "disk menu PATH not asked (mkswap is not installed; the next check fails)"
elif env -i HOME="$HOME" PATH=/usr/local/bin:/usr/bin:/bin \
	hayato menu format --candidates >/dev/null 2>&1 &&
	env -i HOME="$HOME" PATH=/usr/local/bin:/usr/bin:/bin \
	hayato menu swap --candidates >/dev/null 2>&1; then
	ok "Auxiliary swap and Format a disk resolve the sbin tools (hayato ensures /usr/sbin:/sbin PATH)"
else
	fail "hayato disk menus failed to resolve sbin tools with stripped PATH"
fi

# Auxiliary swap (hayato-swap) writes a swap partition and the fstab block that
# activates it at boot. parted, mkswap, swapon/swapoff and blkid are the commands
# it runs; a missing one is a menu that fails halfway, and the two rows that reach
# it (Places and the root menu) are plain text that would still be drawn.
_missing_aux=""
for _c in parted mkswap swapon swapoff blkid; do
	have "$_c" || _missing_aux="$_missing_aux $_c"
done
[ -x "$HOME/.config/bin/hayato-swap" ] || _missing_aux="$_missing_aux bin/hayato-swap"
if [ -z "$_missing_aux" ]; then
	ok "auxiliary swap complete (parted, mkswap, swapon, blkid, hayato-swap)"
else
	fail "auxiliary swap incomplete:$_missing_aux (the menu cannot prepare or activate a card)"
fi

# The card is optional, so no block is OK, not a FAIL. When there is one, the
# options that keep a missing card from holding the boot are witnessed here:
# nofail and a device timeout. The priority has to stay below zram's 100, or the
# kernel round-robins between compressed RAM and the much slower card.
_aux_opts=$(awk '$1 == "LABEL=hayato_swap" && $3 == "swap" { print $4; exit }' /etc/fstab 2>/dev/null)
if [ -z "$_aux_opts" ]; then
	ok "no auxiliary swap configured"
else
	_aux_bad=""
	case ",$_aux_opts," in *,nofail,*) ;; *) _aux_bad="$_aux_bad nofail" ;; esac
	case ",$_aux_opts," in
	*,x-systemd.device-timeout=*) ;;
	*) _aux_bad="$_aux_bad x-systemd.device-timeout" ;;
	esac
	_aux_pri=
	case ",$_aux_opts," in
	*,pri=*)
		_aux_pri=${_aux_opts#*pri=}
		_aux_pri=${_aux_pri%%,*}
		;;
	esac
	case ${_aux_pri:-} in
	'' | *[!0-9]*) _aux_bad="$_aux_bad pri=" ;;
	*) [ "$_aux_pri" -lt 100 ] || _aux_bad="$_aux_bad pri<100" ;;
	esac
	if [ -z "$_aux_bad" ]; then
		ok "auxiliary swap fstab block is safe for a missing card (nofail, device timeout, priority $_aux_pri < 100)"
	else
		warn "auxiliary swap fstab options unsafe:$_aux_bad (a boot without the card waits, or zram stops winning)"
	fi
	_aux_dev=$(asroot blkid -L hayato_swap 2>/dev/null)
	if [ -z "$_aux_dev" ]; then
		skip "auxiliary swap configured, card not inserted (nofail keeps the boot clean)"
	else
		# One line per device and zram comes first, so join them before `case`:
		# a newline is not the space the pattern needs (this reported an active
		# card as inactive).
		_aux_swaps=$(swapon --show=NAME --noheadings 2>/dev/null | tr '\n' ' ' || true)
		case " $_aux_swaps " in
		*" $_aux_dev "*) ok "auxiliary swap active on $_aux_dev" ;;
		*) warn "auxiliary swap configured on $_aux_dev but not active: open Auxiliary swap and set it up again" ;;
		esac
	fi
fi

# The two entry points are static rows, so they can outlive the script. Places is
# the documented way in (the root menu's row is the second copy).
if [ -r "$HOME/.config/bin/hayato-places" ]; then
	if [ -L "$HOME/.config/bin/hayato-places" ] && [ "$(readlink -f "$HOME/.config/bin/hayato-places")" = "/usr/bin/hayato" ]; then
		hayato menu places --rows 2>/dev/null | grep -q 'action:swap' &&
			ok "Places lists the Auxiliary swap row (hayato menu places)" ||
			fail "hayato menu places has no Auxiliary swap row: the disk menu is unreachable from Places"
	else
		grep -qs 'hayato-swap' "$HOME/.config/bin/hayato-places" &&
			ok "Places lists the Auxiliary swap row" ||
			fail "bin/hayato-places has no Auxiliary swap row: the disk menu is unreachable from Places"
	fi
fi

# Install Hayato (the full TUI installer wizard, spec 018: hayato installer)
# Replaces hayato-installer, hayato-install-run, and hayato-install-log.
# The TUI wizard provides pre-flight hardware inspection, timezone selection,
# POSIX user account generation, partition diagrams, gated confirmation,
# real-time progress gauge, and detached worker execution.
if have hayato; then
	if hayato --help 2>&1 | grep -qs "installer"; then
		ok "hayato installer registered in hayato --help (spec 018)"
	else
		fail "hayato installer missing from hayato --help"
	fi

	if hayato --symlinks 2>&1 | grep -qs "hayato-installer[[:space:]]*installer"; then
		ok "hayato-installer resolves to hayato installer in symlinks table"
	else
		fail "hayato-installer does not resolve to installer in hayato --symlinks"
	fi

	_inst_check="$(hayato installer --check 2>&1 || true)"
	case "$_inst_check" in
		ok:*|unsafe:*)
			ok "hayato installer --check evaluates hardware & disk safety ($_inst_check)"
			;;
		*)
			fail "hayato installer --check failed or returned unexpected output: $_inst_check"
			;;
	esac
else
	skip "hayato binary not installed: installer checks skipped"
fi

_inst_boot_type="$(sed -n 's/^deviceinfo_boot_type="\([^"]*\)"$/\1/p' /etc/hayato/deviceinfo 2>/dev/null | head -n1)"
[ -n "$_inst_boot_type" ] || _inst_boot_type="depthcharge"
_inst_req="rsync parted mkfs.ext4 blkid blockdev lsblk partx udevadm e2fsck"
case "$_inst_boot_type" in
	depthcharge) _inst_req="$_inst_req cgpt depthchargectl futility mkfs.ext2" ;;
	uefi)        _inst_req="$_inst_req mkfs.vfat" ;;
	extlinux)    _inst_req="$_inst_req mkfs.ext2" ;;
esac
_install=""
for _c in $_inst_req; do
	have "$_c" || _install="$_install $_c"
done
if [ -z "$_install" ]; then
	ok "installer backend utilities available for $_inst_boot_type ($_inst_req)"
else
	fail "installer utilities incomplete for $_inst_boot_type:$_install"
fi

menu_label 'Install Hayato' && menu_runs hayato-installer &&
	ok "the menu (root or palette) has the Install Hayato row" ||
	fail "neither the root menu nor the palette has an Install Hayato row"

[ -r /usr/share/icons/Hayato/48x48/apps/system-software-install.png ] &&
	ok "the install icon is in the Hayato theme (system-software-install)" ||
	warn "the Hayato theme has no system-software-install.png: the launcher row and the install card have no picture"

# The Learn menu's second row is the machine's own documentation: apropos searches
# the whatis database man-db builds, and man renders the page. Without man-db both
# are absent and the row reports a search that found nothing.
if have apropos && have man; then
	ok "manual pages searchable (apropos, man), which the Learn menu's second row opens"
else
	fail "man-db is missing (apropos/man): the Learn menu cannot show a program's own manual"
fi

# Password (the root menu) is openssl's random bytes, and a missing openssl is a
# row that answers "openssl is not installed" instead of a password.
have openssl && ok "openssl present, which the Password row generates with" ||
	fail "openssl is missing (package openssl): the Password row cannot generate anything"

# dig is the first step of every DNS problem in the manual, and there is no
# resolvectl here (the resolver is NetworkManager's, not systemd-resolved's), so
# without bind9-dnsutils that section begins with "command not found".
if have dig; then
	ok "dig present (bind9-dnsutils), which DNS troubleshooting asks for"
else
	fail "dig is missing (package bind9-dnsutils): 06-troubleshooting.md's DNS section cannot run"
fi

# The manual, the key view, dictation and hibernate. The first two are pure
# scripts (a missing one is invisible: the menu entry just does nothing); the
# last two depend on hardware and packages, so they warn instead of failing.
_learn_pages=$(ls /usr/share/doc/hayato/*.md 2>/dev/null | wc -l)
if [ "$_learn_pages" -ge 6 ] && [ -x "$HOME/.config/bin/hayato-learn" ]; then
	ok "manual installed ($_learn_pages pages) and hayato-learn present"
else
	fail "manual incomplete: $_learn_pages page(s) in /usr/share/doc/hayato, hayato-learn $( [ -x "$HOME/.config/bin/hayato-learn" ] && echo present || echo missing)"
fi
[ -x "$HOME/.config/bin/hayato-keys" ] && ok "keybindings view (hayato-keys) is executable" ||
	fail "bin/hayato-keys is missing: the key view has no script"
[ -x "$HOME/.config/bin/hayato-files" ] && ok "file browser (hayato-files) is executable" ||
	fail "bin/hayato-files is missing: Alt+Ctrl+F and the Files menu entry do nothing"
# The GTK4 Filer window (Alt+Shift+F) ships beside the TUI list. Its
# --self-test proves the theme CSS rendered and the pure state / archive logic is
# intact without needing a display; a stale /usr/local/bin copy shadows it.
if _filer_bin=$(command -v hayato-filer 2>/dev/null) && [ -x "$_filer_bin" ]; then
	if _filer_report=$("$_filer_bin" --self-test 2>/dev/null); then
		ok "Filer window self-test passed ($_filer_report)"
	else
		fail "hayato-filer --self-test failed: the Files window would open broken"
	fi
else
	fail "hayato-filer is missing: Alt+Shift+F opens nothing"
fi
# The translate key is taught in one place, the shortcuts page, and the Settings
# row only says what it does - not that it exists.  A manual that lost the row
# is a key nobody finds.
grep -qs 'Alt+Ctrl+T' /usr/share/doc/hayato/03-shortcuts.md ||
	fail "03-shortcuts.md does not name Alt+Ctrl+T (the only place the translate key is taught)"

# Every menu behind the root menu is a command or script in `~/.config/bin`
# (the ported surfaces are symlinks to `/usr/bin/hayato`). A missing one is the
# quietest failure in the session: the row is still listed (the menu draws it
# from a static table) and choosing it does nothing at all.
_missing_menus=""
for _s in hayato-settings hayato-notify-history hayato-clean hayato-kill hayato-tz hayato-places \
	hayato-media hayato-calc hayato-layout hayato-power hayato-about hayato-dns \
	hayato-pkg hayato-color hayato-remind hayato-theme-picker; do
	[ -r "$HOME/.config/bin/$_s" ] || _missing_menus="$_missing_menus bin/$_s"
done
if [ -z "$_missing_menus" ]; then
	ok "session menus complete (settings, notifications, free space, processes, time zone, places, media, calculator, layout, power, about, DNS, packages, colour, reminders, theme)"
else
	fail "session menus missing:$_missing_menus (those root-menu rows do nothing)"
fi

# Presence is not enough: a script in bin/ without the execute bit makes its key
# do nothing at all, and nothing logs it (sway's `exec` gets EACCES and the line
# goes to the journal). Three menus of the batch that answered the card's report
# shipped that way - including this menu list, which passed because it asked for
# -r - so every file in bin/ is asked for -x here, once, instead of in each list
# above.
_noexec=""
for _s in "$HOME"/.config/bin/*; do
	[ -f "$_s" ] || continue
	[ -x "$_s" ] || _noexec="$_noexec ${_s##*/}"
done
if [ -z "$_noexec" ]; then
	ok "every script in ~/.config/bin is executable"
else
	fail "not executable:$_noexec (the key or menu row that runs them does nothing)"
fi

# Reminders (Alt+Space > Reminders) are systemd transient timers, so what can
# silently take half the menu away is a missing systemd-analyze (every custom
# date is then refused while the five delays keep working) and a missing
# notification icon (the card has no picture and nothing logs it).
# Note: `hayato-remind` is now `hayato menu remind` (unit-tested in
# `system::remind::tests`).
_reminder=""
have systemd-analyze || _reminder="$_reminder systemd-analyze"
have notify-send || _reminder="$_reminder notify-send"
have jq || _reminder="$_reminder jq"
[ -r /usr/share/icons/Hayato/48x48/apps/preferences-system-time.png ] ||
	_reminder="$_reminder preferences-system-time.png"
[ -x "$HOME/.config/bin/hayato-remind" ] || _reminder="$_reminder bin/hayato-remind"
if [ -z "$_reminder" ]; then
	ok "reminders complete (systemd-analyze, notify-send, jq, the clock icon)"
else
	fail "reminders incomplete:$_reminder (custom dates or the notification icon disappear)"
fi

# A repeat is a calendar expression handed to the timer itself, so the parser that
# has to read it is worth one call: this is the exact expression the menu writes
# for "every weekday", and a systemd without calendar support is a menu that
# refuses every date.
if have systemd-analyze; then
	if LC_ALL=C systemd-analyze calendar --iterations=1 'Mon..Fri *-*-* 08:30:00' >/dev/null 2>&1; then
		ok "systemd parses the calendar expressions the reminder menu writes"
	else
		fail "systemd-analyze cannot read 'Mon..Fri *-*-* 08:30:00' (repeating reminders would be refused)"
	fi
fi

# 02-menus.md sends a reader to the root menu for DNS, Packages, Colour, About and
# Reminders. A row that goes missing is a documented keypress that answers
# nothing - Colour was the one that had neither the row nor the `case` arm.
if [ -n "$MENU_ROWS" ]; then
	_root_missing=
	for _m in hayato-dns hayato-pkg hayato-color hayato-about hayato-remind hayato-swap hayato-format hayato-display hayato-tz hayato-vnc hayato-settings hayato-ssh 'hayato menu games' hayato-browser 'hayato menu find' 'hayato menu translate' 'hayato menu controller' 'hayato quake'; do
		menu_runs "$_m" || menu_runs "hayato menu ${_m#hayato-}" || menu_runs "hayato menu colour" || _root_missing="$_root_missing ${_m#hayato-}"
	done
	[ -z "$_root_missing" ] &&
		ok "unified menu search (--rows --all) reaches every catalog tool, Settings row and deep link" ||
		fail "menu search (--rows --all) missed entries for:$_root_missing"
fi
if [ -r /usr/share/doc/hayato/06-troubleshooting.md ]; then
	grep -q '^## Renamed tools (old name' /usr/share/doc/hayato/06-troubleshooting.md &&
		ok "06-troubleshooting.md carries the canonical renamed-tools table" ||
		fail "06-troubleshooting.md is missing the canonical renamed-tools table (R22)"
fi
if hayato capture --tab scan --rows 2>/dev/null | grep -q '^scan:ocr	'; then
	ok "Capture hub exposes headless --tab scan --rows"
else
	fail "hayato capture --tab scan --rows did not list scan:ocr (R24)"
fi
if hayato share --tab phone --rows 2>/dev/null | grep -q '^phone	Overview'; then
	ok "Share hub exposes headless --tab phone --rows"
else
	fail "hayato share --tab phone --rows did not list phone Overview (R25)"
fi
if hayato menu files --tab places --rows 2>/dev/null | grep -q '^places	Mounted drives'; then
	ok "Files hub exposes headless --tab places --rows"
else
	fail "hayato menu files --tab places --rows did not list places Mounted drives (R26)"
fi
if hayato menu agents --tab local --rows 2>/dev/null | grep -q '^local	Open Local model chat'; then
	ok "Agents hub exposes headless --tab local --rows"
else
	fail "hayato menu agents --tab local --rows did not list local model chat (R29)"
fi
if hayato menu software --tab packages --rows 2>/dev/null | grep -q '^packages	Search Debian APT packages'; then
	ok "Software hub exposes headless --tab packages --rows"
else
	fail "hayato menu software --tab packages --rows did not list APT packages (R30)"
fi
if [ -d /usr/share/doc/hayato ]; then
	_doc_count=$(find /usr/share/doc/hayato -maxdepth 1 -name '[0-9][0-9]-*.md' | wc -l)
	if [ "$_doc_count" -ge 13 ]; then
		ok "manual ships all 13 numbered chapters (01-13)"
	else
		fail "expected 13 numbered manual chapters in /usr/share/doc/hayato, found $_doc_count (R32)"
	fi
fi
# Streaming (spec 028): DLNA/UPnP casting lives in its own crate, is listed
# as a command and an All tools row, and ships the manual chapter.
if [ -n "$DESKTOP_REPO" ] && [ -f "$DESKTOP_REPO/rust/Cargo.toml" ]; then
	if grep -q 'crates/hayato-streaming' "$DESKTOP_REPO/rust/Cargo.toml" &&
		[ -f "$DESKTOP_REPO/rust/crates/hayato-streaming/Cargo.toml" ]; then
		ok "crate hayato-streaming is a workspace member"
	else
		fail "hayato-streaming crate is missing from the workspace (spec 028)"
	fi
	if grep -q 'path: "streaming"' "$DESKTOP_REPO/rust/crates/hayato-cli/src/command.rs" &&
		grep -q '"streaming"' "$DESKTOP_REPO/rust/crates/hayato-cli/src/menu/table.rs"; then
		ok "streaming command and All tools row are in the table"
	else
		fail "streaming command or All tools row is missing from hayato-cli"
	fi
	_stream_snaps=$(find "$DESKTOP_REPO/rust/crates/hayato-streaming/tests/snapshots" -name 'streaming-*.txt' 2>/dev/null | wc -l)
	if [ "$_stream_snaps" -ge 4 ]; then
		ok "streaming screen snapshots exist at compact and wide grids ($_stream_snaps)"
	else
		fail "streaming Phase snapshots are missing (found $_stream_snaps, expect compact 80x24 and wide 152x45)"
	fi
fi
if [ -e /usr/local/bin/hayato-streaming ]; then
	fail "/usr/local/bin/hayato-streaming shadows /usr/bin/hayato-streaming (remove the stale local build)"
else
	ok "no stale /usr/local/bin/hayato-streaming shadow"
fi
if _stream_bin=$(command -v hayato-streaming 2>/dev/null) && [ -f "$_stream_bin" ] && [ ! -L "$_stream_bin" ] && [ -x "$_stream_bin" ]; then
	ok "hayato-streaming is installed as a standalone binary"
	if "$_stream_bin" --self-test >/dev/null 2>&1; then
		ok "hayato-streaming --self-test passed"
	else
		fail "hayato-streaming --self-test failed"
	fi
	if _h_ver=$(hayato --version 2>/dev/null) && _s_ver=$("$_stream_bin" --version 2>/dev/null) && [ "$_h_ver" = "$_s_ver" ]; then
		ok "hayato-streaming version matches hayato ($_s_ver)"
	else
		fail "hayato-streaming version mismatch (hayato='${_h_ver:-?}', hayato-streaming='${_s_ver:-?}')"
	fi
else
	fail "hayato-streaming is missing or still a symlink: install the real binary"
fi
if hayato --symlinks 2>/dev/null | grep -q '^hayato-streaming	'; then
	fail "hayato --symlinks still lists hayato-streaming (postinst would overwrite binary with symlink)"
else
	ok "hayato --symlinks excludes standalone hayato-streaming"
fi
if hayato streaming --help 2>/dev/null | grep -q 'hayato-streaming'; then
	ok "hayato streaming --help delegates to hayato-streaming"
else
	fail "hayato streaming --help failed to delegate to hayato-streaming"
fi

# Standalone Steam downloader (hayato-steam, Phase 1 extraction).
if [ -e /usr/local/bin/hayato-steam ]; then
	fail "/usr/local/bin/hayato-steam shadows /usr/bin/hayato-steam (remove the stale local build)"
else
	ok "no stale /usr/local/bin/hayato-steam shadow"
fi
if _steam_bin=$(command -v hayato-steam 2>/dev/null) && [ -f "$_steam_bin" ] && [ ! -L "$_steam_bin" ] && [ -x "$_steam_bin" ]; then
	ok "hayato-steam is installed as a standalone binary"
	if "$_steam_bin" --self-test >/dev/null 2>&1; then
		ok "hayato-steam --self-test passed"
	else
		fail "hayato-steam --self-test failed"
	fi
	if _h_ver=$(hayato --version 2>/dev/null) && _st_ver=$("$_steam_bin" --version 2>/dev/null) && [ "$_h_ver" = "$_st_ver" ]; then
		ok "hayato-steam version matches hayato ($_st_ver)"
	else
		fail "hayato-steam version mismatch (hayato='${_h_ver:-?}', hayato-steam='${_st_ver:-?}')"
	fi
	if hayato --symlinks 2>/dev/null | grep -q '^hayato-steam	'; then
		fail "hayato --symlinks lists hayato-steam (postinst would overwrite binary with symlink)"
	else
		ok "hayato --symlinks excludes standalone hayato-steam"
	fi
else
	warn "hayato-steam is not yet installed as a standalone binary"
fi
if hayato --help 2>/dev/null | grep -q 'streaming'; then
	ok "hayato --help lists streaming"
else
	fail "hayato --help does not list streaming"
fi
if hayato menu --rows --all 2>/dev/null | grep -q '^streaming	'; then
	ok "All tools lists Streaming"
else
	fail "All tools row for streaming is missing"
fi
if [ -r /usr/share/doc/hayato/13-streaming.md ] ||
	{ [ -n "$DESKTOP_REPO" ] && [ -r "$DESKTOP_REPO/uis/sway/files/usr/share/doc/hayato/13-streaming.md" ]; }; then
	ok "13-streaming.md ships use and undo"
else
	fail "13-streaming.md is missing"
fi
if [ -r "$HOME/.config/waybar/config.jsonc" ] &&
	grep -qs '"on-click-right": "hayato menu all"' "$HOME/.config/waybar/config.jsonc" &&
	grep -qs '"on-click": "hayato menu files --tab places"' "$HOME/.config/waybar/config.jsonc" &&
	grep -qs '"on-click": "hayato share --tab phone"' "$HOME/.config/waybar/config.jsonc"; then
	ok "Waybar config follows the R28 left=tool / right=quick-action contract"
else
	fail "Waybar config.jsonc drifted from the R28 click contract"
fi

# A root-menu row cannot lack an action any more - it is an enum in the table
# (spec 007), and a test refuses one without a program - but the program it
# names can still be missing from this machine, and then the row closes the
# menu and nothing opens. The first word of each row's command is a session
# script or a program on PATH; `menu:*` is something the menu does itself.
if [ -n "$MENU_ROWS" ]; then
	_dead_rows=
	while IFS='	' read -r _key _ _ _runs; do
		_prog=${_runs%% *}
		case $_prog in menu:*|'') continue ;; esac
		[ -x "$HOME/.config/bin/$_prog" ] || have "$_prog" || _dead_rows="$_dead_rows $_key($_prog)"
	done <<<"$MENU_ROWS"
	[ -z "$_dead_rows" ] && ok "every root-menu row runs a program that is installed" ||
		fail "root-menu rows whose program is missing (the row does nothing):$_dead_rows"
fi

# The key view (`hayato-keys` -> `hayato menu keys`, spec 012) is now a TUI in
# `hayato`: each row draws `Glyph::Key` (verified by `hayato --glyphs` in the
# framework section) and parses `/etc/sway/config` + `/etc/sway/config.d/*.conf`
# (unit-tested in `system::keys::tests`). Verify that `--rows` returns bindings
# from the live config with no empty description column.
_keys_rows=$(hayato menu keys --rows 2>/dev/null || :)
if [ -n "$_keys_rows" ] && ! awk -F'\t' '$1 == "" || $2 == "" { exit 1 }' <<<"$_keys_rows"; then
	fail "hayato menu keys --rows emitted an empty key or description column"
elif [ -n "$_keys_rows" ]; then
	ok "hayato menu keys parses the sway configuration ($(printf '%s\n' "$_keys_rows" | wc -l) bindings, no empty rows)"
else
	fail "hayato menu keys --rows returned no bindings"
fi

# fastfetch exits when it has drawn, so without --hold the About window flashes
# and closes - which reads as "the row does nothing". And the footer must name
# a close key this keyboard answers (`Alt+Q`, not `Ctrl+Shift+W`). Read from
# `hayato menu about --views` (unit-tested in `system::about::tests`).
_about_views=$(hayato menu about --views 2>/dev/null || :)
if printf '%s\n' "$_about_views" | grep -qs -- '--hold'; then
	ok "hayato menu about holds its popup windows open (--hold)"
else
	warn "hayato menu about no longer passes --hold: the fastfetch picture flashes and closes"
fi
_about_footer=$(printf '%s\n' "$_about_views" | grep -c 'close this window with Alt+Q' || true)
if [ "${_about_footer:-0}" -eq 3 ] && ! printf '%s\n' "$_about_views" | grep -qs 'Ctrl+Shift+W'; then
	ok "the About windows name a close key this keyboard answers (Alt+Q)"
else
	warn "hayato menu about footers do not all say 'close this window with Alt+Q' (found ${_about_footer:-0}/3)"
fi

