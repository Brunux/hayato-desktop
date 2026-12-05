//! Witnesses for R27: Global key cleanup and collision invariants.
//!
//! 1. All 9 freed bindings remain unbound across every Sway config file in
//!    `desktop/uis/sway/files/`.
//! 2. `Super_L` tap opens `bar-menu` (hardware alias of `Alt+Space`).
//! 3. `Alt+Ctrl+G`, `Alt+I`, and `Alt+Ctrl+R` point directly to their hub tabs
//!    (`Files · Find`, `Capture · Scan`, `Capture · Record`).
//! 4. No duplicate top-level `bindsym` key combo exists (ignoring hold/release
//!    pairs where one uses `--release` and the other does not).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

fn sway_config_files() -> Vec<PathBuf> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let sway_root = manifest_dir
        .join("../../../uis/sway/files")
        .canonicalize()
        .expect("uis/sway/files exists");

    let mut files = Vec::new();
    let etc_sway = sway_root.join("etc/sway");
    for entry in fs::read_dir(&etc_sway).expect("read etc/sway") {
        let p = entry.unwrap().path();
        if p.is_file() {
            files.push(p);
        }
    }
    let config_d = etc_sway.join("config.d");
    for entry in fs::read_dir(&config_d).expect("read etc/sway/config.d") {
        let p = entry.unwrap().path();
        if p.is_file() && p.extension().is_some_and(|e| e == "conf") {
            files.push(p);
        }
    }
    let user_cfg = sway_root.join("home/.config/sway/config");
    if user_cfg.is_file() {
        files.push(user_cfg);
    }
    files.sort();
    files
}

#[derive(Debug)]
struct Binding {
    file: String,
    line: usize,
    combo: String,
    is_release: bool,
    command: String,
}

fn parse_top_level_bindings(files: &[PathBuf]) -> Vec<Binding> {
    let mut out = Vec::new();
    for path in files {
        let text = fs::read_to_string(path).unwrap_or_default();
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("?")
            .to_string();
        let mut brace_depth = 0usize;
        for (idx, raw) in text.lines().enumerate() {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if trimmed.ends_with('{') {
                brace_depth += 1;
                continue;
            }
            if trimmed == "}" {
                brace_depth = brace_depth.saturating_sub(1);
                continue;
            }
            if brace_depth > 0 {
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("bindsym ") {
                let mut tokens = rest.split_whitespace().peekable();
                let mut is_release = false;
                while let Some(&tok) = tokens.peek() {
                    if tok.starts_with("--") {
                        if tok == "--release" {
                            is_release = true;
                        }
                        tokens.next();
                    } else {
                        break;
                    }
                }
                if let Some(combo) = tokens.next() {
                    let command: Vec<&str> = tokens.collect();
                    out.push(Binding {
                        file: name.clone(),
                        line: idx + 1,
                        combo: combo.to_string(),
                        is_release,
                        command: command.join(" "),
                    });
                }
            }
        }
    }
    out
}

fn normalize_combo(combo: &str) -> String {
    let mut parts: Vec<String> = combo
        .split('+')
        .map(|p| {
            let low = p.to_ascii_lowercase();
            match low.as_str() {
                "$mod" | "mod1" | "alt" => "alt".to_string(),
                "control" | "ctrl" => "ctrl".to_string(),
                "esc" | "escape" => "escape".to_string(),
                other => other.to_string(),
            }
        })
        .collect();
    if parts.len() > 1 {
        let last = parts.pop().unwrap();
        parts.sort();
        parts.push(last);
    }
    parts.join("+")
}

#[test]
fn freed_bindings_stay_unbound_and_hub_bindings_point_to_tabs() {
    let files = sway_config_files();
    assert!(!files.is_empty(), "expected sway config files");
    let bindings = parse_top_level_bindings(&files);

    // 1. All 9 freed bindings must remain unbound for one release (R27).
    let freed = [
        "$mod+Ctrl+m",
        "$mod+Ctrl+d",
        "$mod+Shift+p",
        "$mod+Ctrl+s",
        "$mod+Ctrl+Shift+s",
        "$mod+Ctrl+Escape",
        "F20",
        "Super_L+Mod1",
        "Super_L+Shift",
    ];
    for combo in freed {
        let norm = normalize_combo(combo);
        let hit = bindings.iter().find(|b| normalize_combo(&b.combo) == norm);
        assert!(
            hit.is_none(),
            "freed binding `{combo}` must stay unbound (R27), found: {hit:?}"
        );
    }

    // 2. Super_L tap opens Menu (`bar-menu`).
    let super_tap = bindings
        .iter()
        .find(|b| normalize_combo(&b.combo) == "super_l" && b.is_release)
        .expect("Super_L release binding must exist");
    assert!(
        super_tap.command.contains("bar-menu"),
        "Super_L must open Menu (bar-menu), got: {}",
        super_tap.command
    );

    // 3. Hub tab direct bindings.
    let expected_targets = [
        ("$mod+Ctrl+g", "hayato menu files --tab find"),
        ("$mod+i", "hayato capture --tab scan"),
        ("$mod+Ctrl+r", "hayato capture --tab record"),
    ];
    for (combo, needle) in expected_targets {
        let norm = normalize_combo(combo);
        let b = bindings
            .iter()
            .find(|b| normalize_combo(&b.combo) == norm)
            .unwrap_or_else(|| panic!("expected binding for `{combo}`"));
        assert!(
            b.command.contains(needle),
            "binding `{combo}` should run `{needle}`, got: {}",
            b.command
        );
    }

    // 4. Zero duplicate top-level (combo, is_release) bindings across all files.
    let mut seen: HashMap<(String, bool), &Binding> = HashMap::new();
    for b in &bindings {
        let key = (normalize_combo(&b.combo), b.is_release);
        if let Some(prev) = seen.insert(key, b) {
            panic!(
                "duplicate bindsym `{}` (release={}): {}:{} ({}) vs {}:{} ({})",
                b.combo,
                b.is_release,
                prev.file,
                prev.line,
                prev.command,
                b.file,
                b.line,
                b.command
            );
        }
    }
}

fn strip_jsonc_comments(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for line in raw.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[test]
fn waybar_click_contract_maps_left_to_tool_and_right_to_quick_action() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let cfg_path = manifest_dir
        .join("../../../uis/sway/files/home/.config/waybar/config.jsonc")
        .canonicalize()
        .expect("waybar config.jsonc exists");
    let raw = fs::read_to_string(&cfg_path).expect("read waybar config.jsonc");
    let json: serde_json::Value =
        serde_json::from_str(&strip_jsonc_comments(&raw)).expect("valid JSONC");

    let expected = [
        ("custom/brand", "bar-menu", "hayato menu all"),
        ("custom/brand-dot", "bar-menu", "hayato menu all"),
        ("custom/sysmon", "hayato menu kill", "ncdu ~"),
        (
            "custom/rec",
            "hayato menu studio --hud",
            "hayato menu studio --stop",
        ),
        (
            "custom/cassette",
            "hayato-cassette --toggle",
            "playerctl -p hayato_cassette play-pause",
        ),
        (
            "custom/updates",
            "hayato menu software --updates",
            "bar-updates --count",
        ),
        ("custom/vnc", "hayato-vnc", "hayato-vnc stop"),
        (
            "custom/drives",
            "hayato menu files --tab places",
            "hayato-places --eject",
        ),
        (
            "custom/keyboard-layout",
            "bar-key next",
            "hayato menu settings --row input-layout",
        ),
        ("custom/bluetooth", "bar-bt", "rfkill toggle bluetooth"),
        (
            "custom/vpn",
            "hayato menu vpn",
            "hayato menu vpn --disconnect",
        ),
        (
            "custom/connect",
            "hayato share --tab phone",
            "hayato connect --stop",
        ),
        ("network", "bar-net", "nmcli radio wifi"),
        ("pulseaudio", "bar-audio", "wpctl set-mute"),
        ("backlight", "hayato-display", "night-light"),
        ("battery", "bar-power", "hayato menu settings --row idle"),
    ];

    for (module, left_needle, right_needle) in expected {
        let obj = json
            .get(module)
            .unwrap_or_else(|| panic!("missing waybar module `{module}`"));
        let left = obj
            .get("on-click")
            .and_then(|v| v.as_str())
            .unwrap_or_else(|| panic!("module `{module}` missing on-click"));
        let right = obj
            .get("on-click-right")
            .and_then(|v| v.as_str())
            .unwrap_or_else(|| panic!("module `{module}` missing on-click-right"));
        assert!(
            left.contains(left_needle),
            "module `{module}` on-click should contain `{left_needle}`, got `{left}`"
        );
        assert!(
            right.contains(right_needle),
            "module `{module}` on-click-right should contain `{right_needle}`, got `{right}`"
        );
    }

    assert_eq!(
        json.get("battery")
            .and_then(|b| b.get("design-capacity"))
            .and_then(|v| v.as_bool()),
        Some(true),
        "Waybar battery module must set design-capacity: true to avoid uint32 underflow when sbs-battery returns ENODATA for energy_full"
    );
}
