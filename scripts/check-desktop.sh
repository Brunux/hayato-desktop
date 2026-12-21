#!/bin/bash
# shellcheck disable=SC2088,SC2034
# Globals (PRIV, MENU_ROWS, SETTINGS_ROWS, RUNTIME, etc.) are read by sourced scripts/checks/*.sh modules.
# Diagnostic messages intentionally display literal '~/...' paths to the user.
# Hayato desktop & framework checks (/usr/libexec/hayato/check/30-desktop.sh).
# Can run standalone (./scripts/check-desktop.sh [DESKTOP_REPO]) or sourced by check-system.sh.

_STANDALONE_DESKTOP=0
if [ "${_CHECK_SYSTEM_SOURCED:-0}" != 1 ]; then
	_STANDALONE_DESKTOP=1
	set -u
	PASS=0 WARN=0 FAIL=0 SECTION="" SUMMARY_ONLY=0
	PRIV=no
	if [ "$(id -u)" -eq 0 ] || sudo -n true 2>/dev/null; then
		PRIV=yes
	fi
	if [ -t 1 ] && [ -z "${NO_COLOR:-}" ]; then
		C_OK='\033[1;32m' C_WARN='\033[1;33m' C_FAIL='\033[1;31m'
		C_INFO='\033[0;36m' C_DIM='\033[2m' C_HEAD='\033[1;37m' C_OFF='\033[0m'
	else
		C_OK="" C_WARN="" C_FAIL="" C_INFO="" C_DIM="" C_HEAD="" C_OFF=""
	fi
	ONLY_CHECKS=""
	while [ "$#" -gt 0 ]; do
		case "$1" in
			--summary) SUMMARY_ONLY=1; shift ;;
			--only) ONLY_CHECKS="${ONLY_CHECKS:+$ONLY_CHECKS }${2:-}"; shift 2 ;;
			--only=*) ONLY_CHECKS="${ONLY_CHECKS:+$ONLY_CHECKS }${1#--only=}"; shift ;;
			*) break ;;
		esac
	done
	section() { SECTION="$1"; [ "$SUMMARY_ONLY" = 1 ] || printf '\n%s==> %s%s\n' "$C_HEAD" "$1" "$C_OFF"; }
	ok()   { PASS=$((PASS + 1)); [ "$SUMMARY_ONLY" = 1 ] || printf "  ${C_OK}%-4s${C_OFF}  %s\n" OK "$*"; }
	warn() { WARN=$((WARN + 1)); printf "  ${C_WARN}%-4s${C_OFF}  [%s] %s\n" WARN "$SECTION" "$*"; }
	fail() { FAIL=$((FAIL + 1)); printf "  ${C_FAIL}%-4s${C_OFF}  [%s] %s\n" FAIL "$SECTION" "$*"; }
	skip() { [ "$SUMMARY_ONLY" = 1 ] || printf "  ${C_DIM}%-4s${C_OFF}  %s\n" SKIP "$*"; }
	info() { [ "$SUMMARY_ONLY" = 1 ] || printf "  ${C_INFO}%-4s${C_OFF}  %s\n" INFO "$*"; }
	have() { command -v "$1" >/dev/null 2>&1; }
	asroot() { if [ "$(id -u)" -eq 0 ]; then "$@"; else sudo -n "$@"; fi; }
	check_svc() {
		local u="$1" desc="${2:-$1 is active}"
		if ! have systemctl; then skip "no systemctl ($u)"; return 0; fi
		if systemctl is-active --quiet "$u" 2>/dev/null; then ok "$desc"
		else warn "$u is not active"; fi
	}
	_self_d="$(cd "$(dirname "$0")" && pwd)"
	DESKTOP_REPO="${1:-${HAYATO_DESKTOP_DIR:-$(cd "$_self_d/.." 2>/dev/null && pwd)}}"
	if [ -z "$DESKTOP_REPO" ] || [ ! -d "$DESKTOP_REPO/uis" ]; then
		DESKTOP_REPO=""
	fi
	if [ -n "$DESKTOP_REPO" ]; then
		if [ -x "$DESKTOP_REPO/rust/target/release/hayato" ]; then
			PATH="$DESKTOP_REPO/rust/target/release:$PATH"
		elif [ -x "$DESKTOP_REPO/rust/target/debug/hayato" ]; then
			PATH="$DESKTOP_REPO/rust/target/debug:$PATH"
		fi
	fi
	REPO="${REPO:-$DESKTOP_REPO}"
	SETTINGS_ROWS="$(hayato menu settings --rows 2>/dev/null || true)"
	settings_runs() { awk -F'\t' -v want="$1" '$3 == want { found = 1 } END { exit !found }' <<<"$SETTINGS_ROWS"; }
else
	if [ -z "${DESKTOP_REPO:-}" ]; then
		if [ -n "${HAYATO_DESKTOP_DIR:-}" ] && [ -d "$HAYATO_DESKTOP_DIR/uis" ]; then
			DESKTOP_REPO="$HAYATO_DESKTOP_DIR"
		elif [ -n "${REPO:-}" ] && [ -d "$REPO/desktop/uis" ]; then
			DESKTOP_REPO="$REPO/desktop"
		elif [ -n "${REPO:-}" ] && [ -d "$REPO/uis" ]; then
			DESKTOP_REPO="$REPO"
		else
			DESKTOP_REPO=""
		fi
	fi
fi

# Every probe's scratch directory lives under one private parent that is
# removed on exit, also when a probe fails or the run is interrupted (D-004).
# Before this, each `mktemp -d` was removed only on its straight-line path and a
# root run that stopped half-way left 0700 root dirs the user cannot delete.
# Sourced by check-system.sh, an EXIT trap the caller already set still runs.
_HC_TMP=$(mktemp -d "${TMPDIR:-/tmp}/hayato-check.XXXXXX" 2>/dev/null || true)
_hc_prev_tmpdir_set=${TMPDIR+x}
_hc_prev_tmpdir=${TMPDIR-}
_hc_prev_cmd=
_hc_prev_exit=$(trap -p EXIT)
if [ -n "$_hc_prev_exit" ]; then
	_hc_prev_exit=${_hc_prev_exit#trap -- }
	eval "_hc_prev_cmd=${_hc_prev_exit% EXIT}"
fi
_hc_cleanup() {
	if [ -n "${_HC_TMP:-}" ] && [ -d "$_HC_TMP" ]; then
		rm -rf "$_HC_TMP"
	fi
	_HC_TMP=
}
trap '_hc_cleanup; eval "$_hc_prev_cmd"' EXIT
if [ -n "$_HC_TMP" ]; then
	TMPDIR=$_HC_TMP
	export TMPDIR
fi

# `sway -C` and kitty's config test want the session's runtime directory. This
# hook runs standalone and sourced by check-system.sh, neither of which sets
# this variable; under `set -u` an unset one aborts the whole report before the
# capture witness is reached.
RUNTIME="${RUNTIME:-${XDG_RUNTIME_DIR:-/run/user/$(id -u)}}"

# The menu's tables, read once. Root search indexes every tool, hub tab,
# Settings row and built-in theme (`hayato menu --rows --all`); `hayato menu
# all` (`menu palette` alias) opens the full directory.
# `menu_runs` matches the command a row runs and `menu_label` the label it
# draws. `tests/menu.rs` pins the keys this script greps to the real tables.
MENU_ROWS="$(hayato menu --rows 2>/dev/null || true)"
ALL_TOOLS_ROWS="$(hayato menu --rows --all 2>/dev/null || hayato menu all --rows 2>/dev/null || hayato menu palette --rows 2>/dev/null || true)"
ALL_MENU_ROWS="$(printf '%s\n%s\n' "$MENU_ROWS" "$ALL_TOOLS_ROWS" | awk 'NF')"
menu_runs() { awk -F'\t' -v want="$1" '$4 == want { found = 1 } END { exit !found }' <<<"$ALL_MENU_ROWS"; }
menu_label() { awk -F'\t' -v want="$1" '$3 == want { found = 1 } END { exit !found }' <<<"$ALL_MENU_ROWS"; }

_DESKTOP_CHECKS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [ -d "$_DESKTOP_CHECKS_DIR/checks" ]; then
	_DESKTOP_CHECKS_DIR="$_DESKTOP_CHECKS_DIR/checks"
elif [ -d "$_DESKTOP_CHECKS_DIR/desktop.d" ]; then
	_DESKTOP_CHECKS_DIR="$_DESKTOP_CHECKS_DIR/desktop.d"
fi
_ALL_DESKTOP_CHECKS="session-core session-bar session-tools session-capture session-apps framework games theme mcp brand fonts display-audio admin audio"
_RUN_DESKTOP_CHECKS="${ONLY_CHECKS:-$_ALL_DESKTOP_CHECKS}"
for _chk_name in $_RUN_DESKTOP_CHECKS; do
	_chk_file="$_DESKTOP_CHECKS_DIR/${_chk_name}.sh"
	if [ ! -r "$_chk_file" ]; then
		fail "missing desktop check module: $_chk_name ($_chk_file)"
		continue
	fi
	# shellcheck source=/dev/null
	. "$_chk_file"
done

# The scratch parent goes now, and TMPDIR is the caller's again (sourced runs
# continue with the device and core hooks).
_hc_cleanup
if [ -n "$_hc_prev_tmpdir_set" ]; then
	TMPDIR=$_hc_prev_tmpdir
	export TMPDIR
else
	unset TMPDIR
fi

if [ "$_STANDALONE_DESKTOP" = 1 ]; then
	printf '\n%s==> Summary%s  %d OK, %d WARN, %d FAIL\n' "$C_HEAD" "$C_OFF" "$PASS" "$WARN" "$FAIL"
	[ "$FAIL" -eq 0 ] || exit 1
fi
