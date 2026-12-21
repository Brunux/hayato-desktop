#!/bin/bash
# shellcheck shell=bash disable=SC2088,SC2154
# Sourced by scripts/check-desktop.sh (/usr/libexec/hayato/check/30-desktop.sh).

section "Admin rights"
# Invariant 31: installed systems need a password for sudo. Power keys use
# logind and never sudo; every other root action asks once in the shared admin
# card and then runs `sudo -n`, so no helper may prompt where nothing can answer.
for _ar_name in sway-suspend sway-hibernate; do
	_ar_file=""
	for _ar_try in "$HOME/.config/bin/$_ar_name" "/usr/share/hayato/skel/.config/bin/$_ar_name" \
		"${DESKTOP_REPO:-/nonexistent}/uis/sway/files/home/.config/bin/$_ar_name"; do
		if [ -f "$_ar_try" ]; then _ar_file=$_ar_try; break; fi
	done
	if [ -z "$_ar_file" ]; then
		skip "$_ar_name not found"
	elif grep -v '^[[:space:]]*#' "$_ar_file" | grep -Eq '(^|[^[:alnum:]_-])sudo -n'; then
		fail "$_ar_name calls sudo: a sleep key cannot ask for the admin password (use logind)"
	else
		ok "$_ar_name uses logind, never sudo"
	fi
done
_ar_src="${DESKTOP_REPO:-/nonexistent}/rust/crates/hayato-cli/src"
if [ -d "$_ar_src" ]; then
	# A Task child has no terminal: a `"sudo"` argv word must be followed by "-n".
	_ar_bad=$(find "$_ar_src" -name '*.rs' ! -path '*/system/privileged.rs' -print0 |
		xargs -0 awk '
			/^[[:space:]]*\/\// { next }
			pending > 0 {
				if ($0 ~ /"-n"/) { pending = 0 }
				else if (--pending == 0) { print prev }
			}
			/(\[|\()[[:space:]]*"sudo"/ {
				if ($0 ~ /in \[/) next
				rest = $0
				sub(/.*(\[|\()[[:space:]]*"sudo"(\.(into|to_string)\(\))?/, "", rest)
				if (rest ~ /^[[:space:]]*,[[:space:]]*"/) {
					if (rest !~ /^[[:space:]]*,[[:space:]]*"-n"/) print FILENAME ":" FNR
				} else { pending = 2; prev = FILENAME ":" FNR }
			}
			/^[[:space:]]*"sudo"(\.(into|to_string)\(\))?,[[:space:]]*$/ && last ~ /\[[[:space:]]*$/ {
				pending = 2; prev = FILENAME ":" FNR
			}
			{ last = $0 }
		' 2>/dev/null || true)
	if [ -n "$_ar_bad" ]; then
		fail "sudo without -n in an argv (it would prompt over the frame): $(printf '%s' "$_ar_bad" | tr '\n' ' ')"
	else
		ok "every sudo argv in hayato-cli runs on the primed timestamp (sudo -n)"
	fi
else
	skip "the hayato-cli sources are not here: the sudo argv grep runs in the repo"
fi
if [ "$(id -u)" -eq 0 ]; then
	info "admin rights: running as root"
elif sudo -n true 2>/dev/null; then
	info "admin rights: sudo -n works now (cached timestamp or the live image's NOPASSWD)"
else
	info "admin rights: password required (Hayato asks once per window in the admin card)"
fi

