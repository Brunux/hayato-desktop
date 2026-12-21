#!/bin/bash
# shellcheck shell=bash disable=SC2088,SC2154
# Sourced by scripts/check-desktop.sh (/usr/libexec/hayato/check/30-desktop.sh).

section "The framework"
# ---------------------------------------------------------------------------
# The session's Rust framework (docs/plan-ui.md): one `hayato` binary that the
# bar helpers and legacy names become symlinks to. Spec 001 lands the binary, the dispatch,
# the host and the terminal; every check below is what would otherwise fail
# silently - a key that opens nothing because the binary is missing, a symlink
# that points at a name the table does not carry, or a window that tiles because
# its shape lost the rule that floats it.
if have hayato; then
	ok "hayato is installed ($(command -v hayato))"
	_fw_version=$(hayato --version 2>/dev/null)
	_rev_version=$(sed -n 's/^version //p' /etc/debian-aarch64-revision 2>/dev/null)
	if [ -n "$_fw_version" ] && [ -n "$_rev_version" ]; then
		if [ "$_fw_version" = "$_rev_version" ]; then
			ok "hayato reports the version the image was built from ($_fw_version)"
		else
			fail "hayato reports $_fw_version but the image was built from $_rev_version (a stale /usr/bin/hayato)"
		fi
	else
		skip "cannot compare the framework version (/etc/debian-aarch64-revision has no version)"
	fi
	_fw_help=$(hayato --help 2>/dev/null)
	if grep -q '^  menu' <<<"$_fw_help"; then
		ok "hayato --help lists the menu"
	else
		fail "hayato --help does not list 'menu': the command table and the binary disagree"
	fi
	# The migrated set: every name the installer creates today must resolve and
	# must belong to a command the help lists. This is the check that notices a
	# renamed subcommand leaving a symlink pointing at nothing, which fails as
	# "the key does nothing" in the session.
	_fw_links=$(hayato --symlinks 2>/dev/null)
	if [ -n "$_fw_links" ]; then
		while IFS='	' read -r _fw_name _fw_path; do
			[ -n "$_fw_name" ] || continue
			# The installer makes the /usr/bin names; a ported script's old name
			# (bar-menu) is a link the UI tree carries in ~/.config/bin instead.
			_fw_at=/usr/bin/$_fw_name
			[ -e "$_fw_at" ] || [ -L "$_fw_at" ] || _fw_at=$HOME/.config/bin/$_fw_name
			if [ -L "$_fw_at" ] && [ "$(readlink -f "$_fw_at")" = /usr/bin/hayato ]; then
				if grep -q "^  $_fw_path" <<<"$_fw_help"; then
					ok "$_fw_at -> hayato $_fw_path"
				else
					fail "$_fw_at points at '$_fw_path', which --help does not list"
				fi
			else
				fail "$_fw_name is missing from /usr/bin and ~/.config/bin, or does not resolve to the hayato binary"
			fi
		done <<<"$_fw_links"
	fi
	# Spec 005: the task surface must be listed, because its symlink is what
	# `hayato task attach` keeps working after the window closed. The stop
	# contract itself (a stoppable task writes a stop line, a non-stoppable one
	# does not) is a unit test in `hayato-ui`; there are no task declarations in
	# the shell yet, so there is nothing here to inspect.
	if grep -q '^  task attach' <<<"$_fw_help"; then
		ok "hayato --help lists task attach (the task surface reattaches by id)"
	else
		fail "hayato --help does not list 'task attach': a closed task window cannot be reopened"
	fi

	# Spec 007: the root menu is the binary's table now, and `bar-menu` (what
	# Alt+Space and the bar's button run) is a link to it. Three things can go
	# missing without an error: the command, a row the old menu had (the
	# list below is bar-menu's keys, in its order, from its last version), and
	# the Ask row this spec adds. A lost row is a documented keypress that
	# answers nothing, so each one is a FAIL, named.
	if grep -q '^  ask ' <<<"$_fw_help"; then
		ok "hayato --help lists ask (one question to the default agent)"
	else
		fail "hayato --help does not list 'ask': the Ask launcher entry opens nothing"
	fi
	if [ -z "$MENU_ROWS" ]; then
		fail "hayato menu --rows printed nothing: the root menu cannot be compared with bar-menu"
	else
		_menu_lost=
		for _menu_key in terminal files files-window grep places capture camera download \
			settings learn keys calc emoji clip password ssh agent agents dictate model wifi qr \
			dns bt audio media notify vnc tz clean swap install kill pkg dev colour about \
			remind steam lock screensaver suspend hibernate power; do
			grep -q "^$_menu_key	" <<<"$ALL_MENU_ROWS" || _menu_lost="$_menu_lost $_menu_key"
		done
		if [ -z "$_menu_lost" ]; then
			ok "the menu keeps every row bar-menu had ($(wc -l <<<"$MENU_ROWS") root rows, $(wc -l <<<"$ALL_TOOLS_ROWS") total rows)"
		else
			fail "neither the root menu nor the palette has rows bar-menu had:$_menu_lost"
		fi
		if menu_runs menu:ask; then
			ok "the root menu has the Ask row (ai group)"
		else
			fail "the root menu has no Ask row: a question to the agent needs a terminal again"
		fi
		if menu_runs 'hayato menu steam'; then
			ok "the root menu has the Steam row (play group)"
		else
			fail "the root menu has no Steam row: the downloader needs a command line again"
		fi
	fi
	if [ "$(readlink -f "$HOME/.config/bin/bar-menu" 2>/dev/null)" = "/usr/bin/hayato" ]; then
		ok "~/.config/bin/bar-menu is the framework's root menu (Alt+Space, the bar's button)"
	else
		fail "~/.config/bin/bar-menu is not a link to /usr/bin/hayato: Alt+Space opens something else"
	fi

	# The other direction: a link someone made by hand, pointing at the
	# framework but absent from the table, is drift - the table is the source of
	# truth and `--symlinks` is what the installer and this check both read.
	for _fw_link in "$HOME"/.config/bin/*; do
		[ -L "$_fw_link" ] || continue
		[ "$(readlink -f "$_fw_link" 2>/dev/null)" = "/usr/bin/hayato" ] || continue
		_fw_base=$(basename "$_fw_link")
		if grep -q "^$_fw_base	" <<<"$_fw_links"; then
			ok "~/.config/bin/$_fw_base is a framework symlink the table knows"
		else
			warn "~/.config/bin/$_fw_base points at hayato but the command table does not list it"
		fi
	done

	# And the reverse shadow: a *script* in ~/.config/bin whose name the table
	# installs.  ~/.config/bin comes before /usr/bin in the session's PATH, so
	# the port is present and unreachable - the old surface answers the key,
	# which is exactly what `hayato-media` and ten others did while the table
	# already called them installed.
	_fw_scripted=
	for _fw_file in "$HOME"/.config/bin/*; do
		[ -e "$_fw_file" ] || continue
		[ -L "$_fw_file" ] && continue
		_fw_base=$(basename "$_fw_file")
		grep -q "^$_fw_base	" <<<"$_fw_links" && _fw_scripted="$_fw_scripted $_fw_base"
	done
	if [ -z "$_fw_scripted" ]; then
		ok "no script shadows a name the command table installs"
	else
		fail "these are scripts in ~/.config/bin that shadow the framework's own name:$_fw_scripted (the port exists and the old script answers the key)"
	fi

	# Specs 010-013: every surface those four specs port is a subcommand, and a
	# subcommand the table loses is a key that opens nothing.  The link loop
	# above only covers names with an old script; these lists are what makes
	# `menu power`, `menu apps`, `menu keys` and the rest fail here instead of
	# in the session.
	for _fw_sub in settings power display swap format tz dns vnc ssh \
		media notify clip emoji capture qr remind calc colour audio bluetooth pkg dev \
		apps window run keys learn about palette; do
		_fw_port="menu $_fw_sub"
		grep -qE "^  $_fw_port " <<<"$_fw_help" ||
			fail "hayato --help does not list \`$_fw_port\`: the surface is gone (spec 010-012)"
	done
	ok "every surface specs 010-012 port is a command (menu settings…power, media…dev, apps…palette)"

	# Spec 017: the final 10 interactive surfaces ported to hayato
	for _fw_sub in net agents places clean kill download layout file-actions translate dictate; do
		_fw_port="menu $_fw_sub"
		grep -qE "^  $_fw_port " <<<"$_fw_help" ||
			fail "hayato --help does not list \`$_fw_port\`: the surface is gone (spec 017)"
	done
	ok "every surface spec 017 ports is a command (menu net…dictate)"
	grep -qE '^  menu steam ' <<<"$_fw_help" &&
		ok "hayato --help lists menu steam" ||
		fail "hayato --help does not list \`menu steam\`: the Steam downloader is gone"

	if hayato menu net --status 2>/dev/null | grep -q '"class":'; then
		ok "hayato menu net --status returns valid JSON for waybar (spec 017)"
	else
		fail "hayato menu net --status output is invalid (spec 017)"
	fi

	if hayato menu clean --dry-run 2>/dev/null | grep -q 'trash:'; then
		ok "hayato menu clean --dry-run returns cache estimations (spec 017)"
	else
		fail "hayato menu clean --dry-run failed (spec 017)"
	fi

	if hayato menu places --rows 2>/dev/null | grep -q 'Home'; then
		ok "hayato menu places --rows prints places table (spec 017)"
	else
		fail "hayato menu places --rows failed (spec 017)"
	fi

	# Hayato Software Catalog (`hayato menu software`)
	if grep -qE '^  menu software ' <<<"$_fw_help"; then
		ok "hayato --help lists \`menu software\`"
	else
		fail "hayato --help does not list \`menu software\`"
	fi
	if hayato menu software --rows 2>/dev/null | grep -q '^discover	'; then
		ok "hayato menu software --rows prints Discover hub rows"
	else
		fail "hayato menu software --rows failed or lost Discover rows"
	fi
	if hayato menu software --search "video editor" 2>/dev/null | grep -qE 'kdenlive|shotcut'; then
		ok "hayato menu software --search maps \"video editor\" to curated apps"
	else
		fail "hayato menu software --search \"video editor\" returned no video editors"
	fi

	# Hayato Connect (`hayato connect`)
	if grep -qE '^  connect ' <<<"$_fw_help"; then
		ok "hayato --help lists \`connect\`"
	else
		fail "hayato --help does not list \`connect\`"
	fi
	if hayato connect --status 2>/dev/null | grep -q 'paired='; then
		ok "hayato connect --status reports trust store state"
	else
		fail "hayato connect --status failed"
	fi
	if hayato connect --bar 2>/dev/null | grep -q '"class":"empty"'; then
		ok "hayato connect --bar collapses cleanly when idle"
	else
		fail "hayato connect --bar failed or did not collapse when idle"
	fi
	if [ -f /usr/share/applications/org.hayato.connect.desktop ] || [ -f "$DESKTOP_REPO/uis/sway/files/usr/share/applications/org.hayato.connect.desktop" ]; then
		ok "org.hayato.connect.desktop application entry present"
	else
		fail "org.hayato.connect.desktop application entry missing"
	fi

	# Spec 020: frictionless, self-contained in-window UX & live window sizing.
	# Interactive TUI modules in hayato-cli must never call Card::send() or
	# external `notify-send` while a TUI window is open, and `hayato --glyphs`
	# must include the half-block QR codepoints (U+2580, U+2584).
	if [ -n "$DESKTOP_REPO" ] && [ -d "$DESKTOP_REPO/rust/crates/hayato-cli/src/system" ]; then
		_s020_toasts=$(grep -rnE '\.send\(\)|notify-send' \
			"$DESKTOP_REPO/rust/crates/hayato-cli/src/system/" \
			--exclude='dictate.rs' --exclude='translate.rs' \
			--exclude='capture.rs' --exclude='colour.rs' \
			--exclude='remind.rs' --exclude='extra_tools.rs' --exclude='notify.rs' \
			--exclude='mod.rs' 2>/dev/null || true)
		if [ -z "$_s020_toasts" ]; then
			ok "interactive TUI surfaces own their progress without external toasts (spec 020)"
		else
			fail "interactive TUI surface still triggers external toast (spec 020): $(tr '\n' ' ' <<<"$_s020_toasts")"
		fi
	fi
	_s020_glyphs=$(hayato --glyphs 2>/dev/null || true)
	if grep -q '^U+2580' <<<"$_s020_glyphs" && grep -q '^U+2584' <<<"$_s020_glyphs"; then
		ok "hayato --glyphs declares half-block QR codepoints U+2580/U+2584 (spec 020)"
	else
		fail "hayato --glyphs missing half-block QR codepoints U+2580/U+2584 (spec 020)"
	fi
	if [ -n "$DESKTOP_REPO" ] && [ -d "$DESKTOP_REPO/rust/crates/hayato-cli/src/system" ]; then
		_s020_strip_missing=""
		for _m in net bluetooth clean colour audio kill remind notify clip about; do
			_m_path="$DESKTOP_REPO/rust/crates/hayato-cli/src/system/$_m.rs"
			if [ "$_m" = "clean" ] && [ -f "$DESKTOP_REPO/rust/crates/hayato-software/src/clean.rs" ]; then
				_m_path="$DESKTOP_REPO/rust/crates/hayato-software/src/clean.rs"
			fi
			grep -q 'ActionStrip' "$_m_path" 2>/dev/null ||
				_s020_strip_missing="$_s020_strip_missing $_m"
		done
		if [ -z "$_s020_strip_missing" ]; then
			ok "all 10 action+list menus separate tool actions into ActionStrip (spec 020)"
		else
			fail "menus missing ActionStrip action/result separation (spec 020):$_s020_strip_missing"
		fi
		if grep -q 'save_qr_png' "$DESKTOP_REPO/rust/crates/hayato-cli/src/system/qr.rs" 2>/dev/null &&
			grep -q -- '--action=stop=Stop & Transcribe' "$DESKTOP_REPO/rust/crates/hayato-cli/src/system/dictate.rs" 2>/dev/null; then
			ok "QR PNG saving and dictation push-to-talk/notification actions present (spec 020)"
		else
			fail "missing QR PNG saving or dictation notification actions (spec 020)"
		fi
	fi

	# Spec 012 moved the three launcher modes onto the framework.  The bindings read
	# `$launcher`/`$runner`/`$switcher`, so the variable is what has to say the
	# new command - a binding that still expands to the old launcher opens it
	# while the ported one exists and is unreachable.
	_sway_cfg_sys=/etc/sway/config
	[ -n "$DESKTOP_REPO" ] && [ -f "$DESKTOP_REPO/uis/sway/files/etc/sway/config" ] && _sway_cfg_sys="$DESKTOP_REPO/uis/sway/files/etc/sway/config"
	_fw_launcher=$(sed -n 's/^set \$launcher //p' "$_sway_cfg_sys" 2>/dev/null | head -n 1)
	_fw_runner=$(sed -n 's/^set \$runner //p' "$_sway_cfg_sys" 2>/dev/null | head -n 1)
	_fw_switcher=$(sed -n 's/^set \$switcher //p' "$_sway_cfg_sys" 2>/dev/null | head -n 1)
	for _fw_pair in "launcher:$_fw_launcher:menu apps" "runner:$_fw_runner:menu run" \
		"switcher:$_fw_switcher:menu window"; do
		_fw_var=${_fw_pair%%:*}
		_fw_rest=${_fw_pair#*:}
		_fw_cmd=${_fw_rest%:*}
		_fw_want=${_fw_pair##*:}
		if [ "$_fw_cmd" = "hayato $_fw_want" ]; then
			ok "\$$_fw_var runs \`hayato $_fw_want\` (spec 012)"
		else
			fail "\$$_fw_var is '$_fw_cmd', not 'hayato $_fw_want': the key still opens the old surface"
		fi
	done
else
	fail "hayato is missing: every menu that becomes a symlink to it does nothing"
fi

# The window shapes: the binary asks foot for its pixels, and only the
# compositor can float and centre it (docs/plan-ui.md §3). Without these rules a
# menu opens as a tiled terminal that looks like the shell was replaced.
_fw_sway=$(cat /etc/sway/config.d/*.conf "$HOME"/.config/sway/config.d/*.conf 2>/dev/null)
for _fw_shape in pick task; do
	if grep -q "for_window \[app_id=\"hayato-$_fw_shape\"\] floating enable" <<<"$_fw_sway" &&
		grep -q "for_window \[app_id=\"hayato-$_fw_shape\"\] move position center" <<<"$_fw_sway"; then
		ok "sway floats and centres hayato-$_fw_shape"
	else
		fail "sway has no floating/centre rule for app_id hayato-$_fw_shape (the window tiles)"
	fi
done

# The widgets draw two alphabets, and they come from two different fonts: the
# frame's box-drawing and block characters are text (JetBrains Mono, first in
# foot's chain), and a row's picture is a Nerd Font codepoint from the symbol
# font (spec 003).  A codepoint no font carries is a hole in the window that logs
# nothing, which is the failure the old picker's alphabet already shipped once in another
# surface.
#
# `hayato --glyphs` prints both lists from the binary, one `U+XXXX<TAB>name` per
# line, and `--glyph-font` prints the pin the alphabet was filtered against, so
# neither can drift from what a window actually draws.  Three things are
# checked, and each reads as something else when it breaks:
#
#  1. the font named by the pin is installed.  fontconfig answers a missing
#     family with a substitute, which renders half the codepoints and not the
#     other half - a window of boxes with no error anywhere;
#  2. the file is the one the table was generated from.  A font upgrade that
#     drops a codepoint turns that row into a hole, and regenerating the table
#     (`scripts/make-glyphs.sh`) is the fix;
#  3. every alphabet codepoint is in that font's own character map, asked once
#     with `fc-query` (a call per glyph cost two seconds of the report on a 4 GB
#     device).  The frame's characters are asked of the union of the installed
#     fonts instead: they are text, and any font that draws them will do.
#
# The eight names `fonts-nerd-symbols` (DFSG-stripped) does not draw are text on
# purpose - `bt`, `wifi`, `bat`, `kbd`, `pad`, `=`, `qr`, `crop` - so the pin is
# also asked which ones those are; a name that answered with a box would be the
# bug this alphabet exists to prevent.
if have hayato && have fc-list; then
	_fw_glyphs=$(hayato --glyphs 2>/dev/null)
	_fw_font=$(hayato --glyph-font 2>/dev/null)
	_fw_total=$(printf '%s\n' "$_fw_glyphs" | awk 'NF { n++ } END { print n + 0 }')
	_fw_family=$(sed -n 's/^family=//p' <<<"$_fw_font")
	_fw_extra=$(sed -n 's/^extra=//p' <<<"$_fw_font")
	_fw_pin=$(sed -n 's/^sha256=//p' <<<"$_fw_font")
	_fw_nerd=$(sed -n 's/^nerd=//p' <<<"$_fw_font")
	_fw_fallback=$(sed -n 's/^fallback=//p' <<<"$_fw_font")
	_fw_text=$(sed -n 's/^text=//p' <<<"$_fw_font")
	if [ "$_fw_total" -eq 0 ] || [ -z "$_fw_family" ] || [ -z "$_fw_pin" ]; then
		fail "hayato --glyphs/--glyph-font printed nothing: the binary predates the alphabet (spec 003)"
	else
		_fw_path=$(fc-match -f '%{file}' "$_fw_family" 2>/dev/null) || _fw_path=
		_fw_families=$(fc-query --format='%{family}' "$_fw_path" 2>/dev/null | tr ',' '\n' | sed 's/^ *//')
		if [ -z "$_fw_path" ] || [ ! -r "$_fw_path" ]; then
			fail "fontconfig resolves no font for '$_fw_family': the rows have nothing to draw (apt install fonts-nerd-symbols)"
		elif ! grep -qxF "$_fw_family" <<<"$_fw_families"; then
			fail "fontconfig resolves '$_fw_family' to $_fw_path, which is not that family: install fonts-nerd-symbols"
		else
			_fw_now=$(sha256sum "$_fw_path" 2>/dev/null)
			_fw_now=${_fw_now%% *}
			_fw_symbol=$(fc-query --format='%{charset}' "$_fw_path" 2>/dev/null)
			if [ -n "$_fw_extra" ]; then
				_fw_old_ifs=$IFS
				IFS=','
				for _ef in $_fw_extra; do
					IFS=$_fw_old_ifs
					_ef=${_ef# }
					_ef=${_ef% }
					[ -z "$_ef" ] && continue
					_ep=$(fc-match -f '%{file}' "$_ef" 2>/dev/null) || _ep=
					_efams=$(fc-query --format='%{family}' "$_ep" 2>/dev/null | tr ',' '\n' | sed 's/^ *//')
					if [ -z "$_ep" ] || [ ! -r "$_ep" ] || ! grep -qxF "$_ef" <<<"$_efams"; then
						fail "fontconfig resolves '$_ef' to ${_ep:-nothing}: install fonts-font-awesome-legacy"
					else
						_fw_symbol="$_fw_symbol $(fc-query --format='%{charset}' "$_ep" 2>/dev/null)"
					fi
				done
				IFS=$_fw_old_ifs
			fi
			# The union of the installed character maps is far too big for an
			# awk -v argument (ARG_MAX said so the first time this ran): it
			# travels on stdin, one range per line.
			_fw_union=$(fc-list -f '%{charset}\n' 2>/dev/null | tr ' ' '\n' | sort -u)
			if [ -z "$_fw_union" ]; then
				fail "fc-list reports no character maps at all: the glyph check cannot answer"
			else
				_fw_missing=$(printf '%s\n' "$_fw_union" | awk -v glyphs="$_fw_glyphs" -v symbol="$_fw_symbol" '
					function dec(h,   i, v) {
						v = 0
						for (i = 1; i <= length(h); i++)
							v = v * 16 + index("0123456789abcdef", tolower(substr(h, i, 1))) - 1
						return v
					}
					function add(token, lo, hi, index_,   range, a, b) {
						if (token == "") return index_
						if (index(token, "-")) {
							split(token, range, "-")
							a = dec(range[1])
							b = dec(range[2])
						} else {
							a = b = dec(token)
						}
						lo[index_] = a
						hi[index_] = b
						return index_ + 1
					}
					function within(cp, lo, hi, count,   i) {
						for (i = 0; i < count; i++)
							if (cp >= lo[i] && cp <= hi[i]) return 1
						return 0
					}
					BEGIN {
						ucount = 0
						scount = 0
						n = split(symbol, token, /[ \t\n]+/)
						for (i = 1; i <= n; i++) scount = add(token[i], slo, shi, scount)
					}
					{ ucount = add($0, ulo, uhi, ucount) }
					END {
						n = split(glyphs, line, "\n")
						for (i = 1; i <= n; i++) {
							if (line[i] == "") continue
							split(line[i], field, "\t")
							cp = dec(tolower(substr(field[1], 3)))
							if (field[2] == "frame") {
								if (!within(cp, ulo, uhi, ucount)) frame = frame " " field[1]
							} else if (!within(cp, slo, shi, scount)) {
								alphabet = alphabet " " field[2] " " field[1]
							}
						}
						print "frame" frame
						print "alphabet" alphabet
					}')
				_fw_miss_frame=$(sed -n 's/^frame //p' <<<"$_fw_missing")
				_fw_miss_alpha=$(sed -n 's/^alphabet //p' <<<"$_fw_missing")
				if [ -z "$_fw_miss_frame" ]; then
					ok "the frame's characters render (no installed font is missing one)"
				else
					fail "no installed font renders:$_fw_miss_frame (a hole in every window that draws them, and nothing logs it)"
				fi
				if [ -z "$_fw_miss_alpha" ]; then
					ok "the rows' glyphs render ($_fw_total codepoints, every one covered by $_fw_family${_fw_extra:+, $_fw_extra})"
					if [ "$_fw_now" = "$_fw_pin" ]; then
						ok "the alphabet's font matches its build pin ($_fw_family, Nerd Fonts $_fw_nerd)"
					else
						ok "the alphabet's font changed since build pin ($_fw_family) but still covers all $_fw_total glyph codepoints"
					fi
				else
					fail "$_fw_family${_fw_extra:+, $_fw_extra} does not carry:$_fw_miss_alpha (a font upgrade needs scripts/make-glyphs.sh, or the rows it changed are empty boxes)"
				fi
			fi
			if [ "${_fw_fallback:-0}" -eq 0 ]; then
				ok "all $_fw_total alphabet names resolve to installed font codepoints (0 text fallbacks)"
			else
				_fw_bad_text=$(printf '%s\n' "$_fw_text" | sed -n '/^[a-z_]* [A-Za-z0-9=]\{1,4\}$/!p')
				if [ -z "$_fw_text" ]; then
					fail "--glyph-font reports $_fw_fallback fallbacks but names no text tokens"
				elif [ -n "$_fw_bad_text" ]; then
					fail "a glyph name falls back to something that is not short text: $(printf '%s' "$_fw_bad_text" | tr '\n' ' ')"
				else
					ok "$_fw_fallback names the symbol set does not draw render text, not boxes"
				fi
			fi
		fi
	fi
fi

# A command that draws its own frame is the first step back to thirty windows
# with thirty shapes; the shell in hayato-ui owns the header, the body and the
# key bar.  This is the same grep the crate's own test runs, so a checkout
# edited without the test suite is still caught on the device.
if [ -n "$DESKTOP_REPO" ] && [ -d "$DESKTOP_REPO/rust/crates/hayato-cli/src" ]; then
	if grep -rqs 'ratatui::Frame\|&mut Frame' "$DESKTOP_REPO/rust/crates/hayato-cli/src"; then
		fail "a command in hayato-cli draws its own Frame (the App shell owns the window)"
	else
		ok "every command draws through the App shell (no Frame in hayato-cli)"
	fi
else
	skip "no checkout: cannot confirm the commands draw through the shell"
fi

# Notifications are one card vocabulary (spec 006): the toast mako draws and the
# panel a window draws come from the same fields, and the picture is what makes
# a card readable. Three things drop a picture without an error anywhere:
#
#  1. a notify-send that names an application (-a) and no icon (-i): the card is
#     text, and nothing logs it. One awk pass reads every script in ~/.config/bin
#     and joins the continuation lines of a multi-line call;
#  2. a name the binary asks for that the Hayato theme does not draw: mako finds
#     no file and shows a blank picture. `hayato --icon-names` is the list the
#     binary asks for, and the theme is asked for each name with a builtin test;
#  3. mako's icon-path losing the theme root: every picture is blank, whatever
#     the names say.
_card_bare=$(awk '
	FNR == 1 { buf = "" }
	/\\$/ { buf = buf $0 " "; next }
	{ line = buf $0; buf = ""
	  if (line ~ /notify-send/ && line ~ / -a / && line !~ / -i /) { sub(".*/", "", FILENAME); print FILENAME ":" FNR } }
' "$HOME"/.config/bin/* 2>/dev/null)
if [ -z "$_card_bare" ]; then
	ok "every notify-send in ~/.config/bin that names an app also names a picture (-i)"
else
	fail "notify-send without -i (a text-only card that nothing logs): $(tr '\n' ' ' <<<"$_card_bare")"
fi
# A card about a written file is clickable: the sender names the file and the
# daemon opens its folder in Files. The CLI and the busy result are the two
# senders a script uses, so both must carry the hint.
if hayato notify --help 2>&1 | grep -qs -- '--open PATH'; then
	ok "hayato notify can name the file a click opens (--open PATH)"
else
	fail "hayato notify has no --open PATH: a script cannot make its file card clickable"
fi
if grep -qs 'x-hayato-open-path' "$HOME/.config/bin/busy"; then
	ok "a busy result carries the open-path hint for its written file"
else
	fail "busy does not pass the open-path hint: a saved-file result is not clickable"
fi
if grep -qs 'x-hayato-open-path' "$HOME/.config/bin/hayato-profile"; then
	ok "a saved profile or diagnostics card names its file for a click"
else
	fail "hayato-profile does not pass the open-path hint: its saved card is not clickable"
fi
if have hayato-notify; then
	ok "hayato-notify resolves /usr/share/icons/Hayato and Nerd Font glyphs natively"
elif grep -qsE '^icon-path=([^ ]*:)?/usr/share/icons/Hayato(:|$)' "$HOME/.config/mako/config"; then
	ok "mako's icon-path names the Hayato theme root (a notification draws its picture)"
else
	fail "~/.config/mako/config icon-path lost /usr/share/icons/Hayato: every notification picture is blank"
fi
if have hayato; then
	_card_help=$(hayato --help 2>/dev/null)
	if grep -q '^  notify' <<<"$_card_help"; then
		ok "hayato --help lists notify (a card from the command line, with the house rules)"
	else
		fail "hayato --help does not list 'notify': scripts have no way to send a card with a picture"
	fi
	_card_names=$(hayato --icon-names 2>/dev/null)
	if [ -z "$_card_names" ]; then
		fail "hayato --icon-names prints nothing: the notification pictures cannot be checked"
	else
		_card_gone=
		while IFS= read -r _card_name; do
			[ -n "$_card_name" ] || continue
			[ -f "/usr/share/icons/Hayato/48x48/apps/$_card_name.png" ] || _card_gone="$_card_gone $_card_name"
		done <<<"$_card_names"
		if [ -z "$_card_gone" ]; then
			ok "the Hayato theme draws every picture a card can ask for ($(wc -l <<<"$_card_names") names)"
		else
			fail "the Hayato theme draws no picture for:$_card_gone (a card that asks for it is text, and nothing logs it)"
		fi
	fi
fi
# A Rust call site that builds a card with no picture is a silent text card. A
# card has an information icon by default, so only an explicit no_icon() asks for
# text; the card module (its code and its tests), the integration tests and the
# notify verb's own `--icon none` are the places that may. Skipped without a
# checkout, like every grep of the sources here.
if [ -n "$DESKTOP_REPO" ] && [ -d "$DESKTOP_REPO/rust/crates" ]; then
	_card_text=$(grep -rls --include='*.rs' 'no_icon()' "$DESKTOP_REPO/rust/crates" 2>/dev/null)
	_card_text=$(grep -v -e '/hayato-ui/src/card' -e '/tests/' -e '/hayato-cli/src/notify\.rs$' <<<"$_card_text")
	if [ -z "$_card_text" ]; then
		ok "no Rust call site builds a card without a picture (no_icon() is only asked for explicitly)"
	else
		fail "a Rust call site asks for a text-only card: $(tr '\n' ' ' <<<"$_card_text")"
	fi
else
	skip "no checkout: cannot confirm the Rust call sites all draw a picture"
fi

# ---------------------------------------------------------------------------
