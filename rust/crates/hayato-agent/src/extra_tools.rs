//! Compact, intent-routed desktop, productivity, and connectivity tools for
//! Hayato's Local Agent Console (`hayato agent-console`).
//!
//! Each tool stays out of the base prompt (`0` idle tokens) and is attached by
//! `tools::openai_tools_for_prompt` only when the user's prompt mentions
//! matching keywords (~25–55 tokens per active tool).

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::AgentHost;
use hayato_ui::launch::out;

use crate::tools::{
    ParsedToolCall, ToolCatalogEntry, ToolExecResult, ToolOrigin, ToolTier, first_line,
    validate_public_http_url,
};

const MAX_CLIPBOARD_BYTES: usize = 64 * 1024;
const MAX_NOTE_READ_CHARS: usize = 4_000;
const REMINDER_PREFIX: &str = "hayato-reminder-";

/// Keyword routing table for the 10 compact extra tools.
pub const EXTRA_KEYWORD_GROUPS: &[(&[&str], &[&str])] = &[
    (
        &[
            "calc",
            "calculate",
            "math",
            "compute",
            "eval",
            "sum",
            "multiply",
            "divide",
            "percent",
            "%",
            "sqrt",
            "sin(",
            "cos(",
            "tan(",
            "log(",
            " + ",
            " - ",
            " * ",
            " / ",
            "^",
        ],
        &["calc_eval"],
    ),
    (
        &[
            "time",
            "date",
            "today",
            "tomorrow",
            "yesterday",
            "weekday",
            "clock",
            "timezone",
            "tz",
            "utc",
            "what day",
        ],
        &["now_time"],
    ),
    (
        &[
            "volume", "audio", "sound", "mute", "unmute", "speaker", "loud", "louder", "quiet",
            "quieter", "pipewire",
        ],
        &["audio_control"],
    ),
    (
        &[
            "music",
            "song",
            "track",
            "spotify",
            "cassette",
            "playing",
            "pause",
            "skip",
            "next track",
            "previous track",
            "prev track",
            "album",
            "artist",
            "media",
            "player",
        ],
        &["media_control"],
    ),
    (
        &[
            "bright",
            "brightness",
            "dim",
            "backlight",
            "display",
            "screen",
            "monitor",
            "night light",
            "night_light",
            "warmth",
            "sunset",
            "wlsunset",
            "blue light",
        ],
        &["display_control"],
    ),
    (
        &["note", "notes", "vault", "memo", "jot", "journal", "todo"],
        &["notes_tool"],
    ),
    (
        &[
            "remind",
            "reminder",
            "reminders",
            "timer",
            "alarm",
            "schedule",
        ],
        &["reminders_tool"],
    ),
    (
        &["copy", "clipboard", "paste", "clip", "wl-copy"],
        &["clipboard_write"],
    ),
    (
        &[
            "open", "browser", "link", "url", "http", "https", "website", "site", "page",
        ],
        &["open_url"],
    ),
    (
        &[
            "wifi",
            "wi-fi",
            "network",
            "internet",
            "ip",
            "ethernet",
            "bluetooth",
            "bt",
            "headphone",
            "earbud",
            "vpn",
            "wireguard",
            "signal",
        ],
        &["net_status"],
    ),
];

/// Catalog entries shown in the Tools drawer (`^T`).
pub fn extra_catalog_entries() -> Vec<ToolCatalogEntry> {
    vec![
        ToolCatalogEntry {
            name: "calc_eval".into(),
            tier: ToolTier::Read,
            origin: ToolOrigin::Local,
            description: "Evaluate a math expression exactly (+ - * / % ^, sqrt, sin, pi)".into(),
        },
        ToolCatalogEntry {
            name: "now_time".into(),
            tier: ToolTier::Read,
            origin: ToolOrigin::Local,
            description: "Return exact current local date, time, weekday, and timezone".into(),
        },
        ToolCatalogEntry {
            name: "audio_control".into(),
            tier: ToolTier::Act,
            origin: ToolOrigin::Local,
            description: "Get/set PipeWire speaker volume or mute state".into(),
        },
        ToolCatalogEntry {
            name: "media_control".into(),
            tier: ToolTier::Act,
            origin: ToolOrigin::Local,
            description: "Check now-playing track or control Cassette/MPRIS playback".into(),
        },
        ToolCatalogEntry {
            name: "display_control".into(),
            tier: ToolTier::Act,
            origin: ToolOrigin::Local,
            description: "Inspect/set screen brightness or night light mode".into(),
        },
        ToolCatalogEntry {
            name: "notes_tool".into(),
            tier: ToolTier::Act,
            origin: ToolOrigin::Local,
            description: "List, search, read, or create a new note in ~/Notes".into(),
        },
        ToolCatalogEntry {
            name: "reminders_tool".into(),
            tier: ToolTier::Act,
            origin: ToolOrigin::Local,
            description: "List active reminders or schedule a new timer notification".into(),
        },
        ToolCatalogEntry {
            name: "clipboard_write".into(),
            tier: ToolTier::Act,
            origin: ToolOrigin::Local,
            description: "Copy text directly to the Wayland clipboard (wl-copy)".into(),
        },
        ToolCatalogEntry {
            name: "open_url".into(),
            tier: ToolTier::Act,
            origin: ToolOrigin::Web,
            description: "Open a public http/https URL in the default browser".into(),
        },
        ToolCatalogEntry {
            name: "net_status".into(),
            tier: ToolTier::Read,
            origin: ToolOrigin::Local,
            description: "Read-only summary of Wi-Fi, Bluetooth, and VPN connections".into(),
        },
    ]
}

/// Lookup `(origin, tier)` for any extra tool.
pub fn classify_extra(name: &str) -> Option<(ToolOrigin, ToolTier)> {
    match name {
        "calc_eval" | "now_time" | "net_status" => Some((ToolOrigin::Local, ToolTier::Read)),
        "audio_control" | "media_control" | "display_control" | "notes_tool" | "reminders_tool"
        | "clipboard_write" => Some((ToolOrigin::Local, ToolTier::Act)),
        "open_url" => Some((ToolOrigin::Web, ToolTier::Act)),
        _ => None,
    }
}

/// Compact OpenAI tool schema for one named extra tool.
pub fn extra_tool_schema(name: &str) -> Option<Value> {
    Some(match name {
        "calc_eval" => json!({
            "type": "function",
            "function": {
                "name": "calc_eval",
                "description": "Evaluate a math expression exactly.",
                "parameters": {
                    "type": "object",
                    "properties": { "expr": { "type": "string" } },
                    "required": ["expr"],
                    "additionalProperties": false
                }
            }
        }),
        "now_time" => json!({
            "type": "function",
            "function": {
                "name": "now_time",
                "description": "Get exact current date, time, and timezone.",
                "parameters": {
                    "type": "object",
                    "properties": { "tz": { "type": "string", "description": "Optional IANA zone e.g. Asia/Tokyo" } },
                    "additionalProperties": false
                }
            }
        }),
        "audio_control" => json!({
            "type": "function",
            "function": {
                "name": "audio_control",
                "description": "Get/set default speaker volume (0-100) or mute.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["get", "set", "mute", "unmute", "toggle_mute"] },
                        "volume": { "type": "integer", "minimum": 0, "maximum": 100 }
                    },
                    "required": ["action"],
                    "additionalProperties": false
                }
            }
        }),
        "media_control" => json!({
            "type": "function",
            "function": {
                "name": "media_control",
                "description": "Check now-playing track or control media playback.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["status", "play_pause", "play", "pause", "next", "prev"] }
                    },
                    "required": ["action"],
                    "additionalProperties": false
                }
            }
        }),
        "display_control" => json!({
            "type": "function",
            "function": {
                "name": "display_control",
                "description": "Get status, set screen brightness (5-100), or set night_light (off|auto|warm).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["status", "brightness", "night_light"] },
                        "value": { "type": "string" }
                    },
                    "required": ["action"],
                    "additionalProperties": false
                }
            }
        }),
        "notes_tool" => json!({
            "type": "function",
            "function": {
                "name": "notes_tool",
                "description": "List, search, read, or create a new note in ~/Notes.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["list", "search", "read", "create"] },
                        "query": { "type": "string" },
                        "title": { "type": "string" },
                        "text": { "type": "string" }
                    },
                    "required": ["action"],
                    "additionalProperties": false
                }
            }
        }),
        "reminders_tool" => json!({
            "type": "function",
            "function": {
                "name": "reminders_tool",
                "description": "List reminders or schedule a timer (e.g. when=\"15m\").",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["list", "add"] },
                        "title": { "type": "string" },
                        "when": { "type": "string" }
                    },
                    "required": ["action"],
                    "additionalProperties": false
                }
            }
        }),
        "clipboard_write" => json!({
            "type": "function",
            "function": {
                "name": "clipboard_write",
                "description": "Copy text to the Wayland clipboard.",
                "parameters": {
                    "type": "object",
                    "properties": { "text": { "type": "string" } },
                    "required": ["text"],
                    "additionalProperties": false
                }
            }
        }),
        "open_url" => json!({
            "type": "function",
            "function": {
                "name": "open_url",
                "description": "Open a public http/https URL in the browser.",
                "parameters": {
                    "type": "object",
                    "properties": { "url": { "type": "string" } },
                    "required": ["url"],
                    "additionalProperties": false
                }
            }
        }),
        "net_status" => json!({
            "type": "function",
            "function": {
                "name": "net_status",
                "description": "Show active Wi-Fi, Bluetooth, and VPN status.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "scope": { "type": "string", "enum": ["all", "wifi", "bt", "vpn"] }
                    },
                    "additionalProperties": false
                }
            }
        }),
        _ => return None,
    })
}

/// All 10 extra schemas for `openai_tools_json()`.
pub fn all_extra_schemas() -> Vec<Value> {
    extra_catalog_entries()
        .iter()
        .filter_map(|e| extra_tool_schema(&e.name))
        .collect()
}

/// Human-friendly preview line for extra tools.
pub fn format_extra_preview(name: &str, args: &Value) -> Option<String> {
    Some(match name {
        "calc_eval" => format!(
            "expr=\"{}\"",
            args.get("expr").and_then(Value::as_str).unwrap_or("")
        ),
        "now_time" => args
            .get("tz")
            .and_then(Value::as_str)
            .map(|t| format!("tz=\"{t}\""))
            .unwrap_or_else(|| "local time".into()),
        "clipboard_write" => {
            let n = args
                .get("text")
                .and_then(Value::as_str)
                .map(str::len)
                .unwrap_or(0);
            format!("{n} bytes → clipboard")
        }
        "open_url" => format!(
            "url=\"{}\"",
            args.get("url").and_then(Value::as_str).unwrap_or("")
        ),
        _ => return None,
    })
}

/// Execute any of the 10 extra tools; returns `None` if `call.name` is not an extra tool.
pub fn try_execute_extra(
    call: &ParsedToolCall,
    start: Instant,
    host: &dyn AgentHost,
) -> Option<ToolExecResult> {
    let args = call.arguments.as_object();
    let res = match call.name.as_str() {
        "calc_eval" => exec_calc(args, start, host),
        "now_time" => exec_now_time(args, start, host),
        "audio_control" => exec_audio(args, start),
        "media_control" => exec_media(args, start),
        "display_control" => exec_display(args, start, host),
        "notes_tool" => exec_notes(args, start, host),
        "reminders_tool" => exec_reminders(args, start),
        "clipboard_write" => exec_clipboard_write(args, start),
        "open_url" => exec_open_url(args, start),
        "net_status" => exec_net_status(args, start),
        _ => return None,
    };
    Some(res)
}

fn ok_res(summary: String, output: String, start: Instant) -> ToolExecResult {
    ToolExecResult {
        ok: true,
        summary,
        output,
        elapsed_ms: start.elapsed().as_millis() as u64,
        retryable_schema_error: false,
    }
}

fn err_res(summary: String, output: String, start: Instant, retryable: bool) -> ToolExecResult {
    ToolExecResult {
        ok: false,
        summary,
        output,
        elapsed_ms: start.elapsed().as_millis() as u64,
        retryable_schema_error: retryable,
    }
}

fn exec_calc(
    args: Option<&serde_json::Map<String, Value>>,
    start: Instant,
    host: &dyn AgentHost,
) -> ToolExecResult {
    let Some(expr) = args
        .and_then(|m| m.get("expr"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return err_res(
            "missing required `expr`".into(),
            "calc_eval requires a non-empty `expr` string.".into(),
            start,
            true,
        );
    };
    match host.eval_calc(expr) {
        Ok(val) => ok_res(format!("{expr} = {val}"), format!("{expr} = {val}"), start),
        Err(e) => err_res(
            first_line(&e, 96),
            format!("Could not evaluate `{expr}`: {e}"),
            start,
            false,
        ),
    }
}

/// Validate an optional IANA timezone name (e.g. `Asia/Tokyo`, `UTC`, `America/Mexico_City`).
pub fn is_valid_tz_name(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 64
        && !raw.starts_with('/')
        && !raw.contains("..")
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'+'))
}

fn exec_now_time(
    args: Option<&serde_json::Map<String, Value>>,
    start: Instant,
    host: &dyn AgentHost,
) -> ToolExecResult {
    if let Some(zone) = args
        .and_then(|m| m.get("tz"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !is_valid_tz_name(zone) {
            return err_res(
                "invalid timezone".into(),
                format!(
                    "Invalid timezone `{zone}` (expected IANA name like `Asia/Tokyo` or `UTC`)."
                ),
                start,
                true,
            );
        }
        let output = Command::new("date")
            .env("TZ", zone)
            .arg("+%A, %Y-%m-%d %H:%M:%S %Z (%z)")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output();
        return match output {
            Ok(o) if o.status.success() => {
                let text = String::from_utf8_lossy(&o.stdout).trim().to_string();
                ok_res(text.clone(), format!("{zone}: {text}"), start)
            }
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                err_res("date failed".into(), err, start, false)
            }
            Err(e) => err_res(
                "date failed".into(),
                format!("failed to run date: {e}"),
                start,
                false,
            ),
        };
    }

    let now = chrono::Local::now();
    let tz_name = host.timezone_status();
    let line = format!("{} ({tz_name})", now.format("%A, %Y-%m-%d %H:%M:%S %Z %:z"));
    ok_res(line.clone(), line, start)
}

fn exec_audio(args: Option<&serde_json::Map<String, Value>>, start: Instant) -> ToolExecResult {
    let action = args
        .and_then(|m| m.get("action"))
        .and_then(Value::as_str)
        .unwrap_or("get");

    let run_wpctl = |wp_args: &[&str]| -> Result<String, String> {
        let out = Command::new("wpctl")
            .args(wp_args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("failed to run wpctl: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if err.is_empty() {
                "wpctl failed".into()
            } else {
                err
            });
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    };

    let result = match action {
        "get" => run_wpctl(&["get-volume", "@DEFAULT_AUDIO_SINK@"]),
        "set" => {
            let Some(vol) = args.and_then(|m| m.get("volume")).and_then(Value::as_u64) else {
                return err_res(
                    "missing `volume`".into(),
                    "audio_control action=\"set\" requires integer `volume` (0-100).".into(),
                    start,
                    true,
                );
            };
            let clamped = vol.min(100);
            let pct = format!("{clamped}%");
            run_wpctl(&["set-volume", "@DEFAULT_AUDIO_SINK@", &pct])
                .and_then(|_| run_wpctl(&["get-volume", "@DEFAULT_AUDIO_SINK@"]))
        }
        "mute" => run_wpctl(&["set-mute", "@DEFAULT_AUDIO_SINK@", "1"])
            .and_then(|_| run_wpctl(&["get-volume", "@DEFAULT_AUDIO_SINK@"])),
        "unmute" => run_wpctl(&["set-mute", "@DEFAULT_AUDIO_SINK@", "0"])
            .and_then(|_| run_wpctl(&["get-volume", "@DEFAULT_AUDIO_SINK@"])),
        "toggle_mute" => run_wpctl(&["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"])
            .and_then(|_| run_wpctl(&["get-volume", "@DEFAULT_AUDIO_SINK@"])),
        other => {
            return err_res(
                format!("invalid action `{other}`"),
                "action must be one of get, set, mute, unmute, toggle_mute".into(),
                start,
                true,
            );
        }
    };

    if action != "get" && result.is_ok() {
        let mut sig = Command::new("pkill");
        sig.args(["-RTMIN+8", "-x", "waybar"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let _ = hayato_ui::reap::spawn_reaped(&mut sig);
    }

    match result {
        Ok(text) => ok_res(first_line(&text, 80), text, start),
        Err(e) => err_res(first_line(&e, 96), e, start, false),
    }
}

fn exec_media(args: Option<&serde_json::Map<String, Value>>, start: Instant) -> ToolExecResult {
    let action = args
        .and_then(|m| m.get("action"))
        .and_then(Value::as_str)
        .unwrap_or("status");

    let verb = match action {
        "status" => None,
        "play_pause" => Some("play-pause"),
        "play" => Some("play"),
        "pause" => Some("pause"),
        "next" => Some("next"),
        "prev" => Some("previous"),
        other => {
            return err_res(
                format!("invalid action `{other}`"),
                "action must be one of status, play_pause, play, pause, next, prev".into(),
                start,
                true,
            );
        }
    };

    if let Some(v) = verb {
        let st = Command::new("playerctl")
            .arg(v)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output();
        match st {
            Ok(o) if !o.status.success() => {
                let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                return err_res(
                    first_line(&err, 96),
                    if err.is_empty() {
                        "No active MPRIS media player found.".into()
                    } else {
                        err
                    },
                    start,
                    false,
                );
            }
            Err(e) => {
                return err_res(
                    "playerctl unavailable".into(),
                    format!("Failed to run playerctl: {e}"),
                    start,
                    false,
                );
            }
            _ => {}
        }
    }

    let meta = out(&[
        "playerctl",
        "metadata",
        "--format",
        "{{status}} · {{artist}} - {{title}} ({{playerName}})",
    ]);
    match meta {
        Some(line) if !line.trim().is_empty() => ok_res(line.clone(), line, start),
        _ => {
            if let Some(v) = verb {
                ok_res(
                    format!("Sent {v}"),
                    format!("Sent media command `{v}`."),
                    start,
                )
            } else {
                ok_res(
                    "No active player".into(),
                    "No active media player.".into(),
                    start,
                )
            }
        }
    }
}

fn exec_display(
    args: Option<&serde_json::Map<String, Value>>,
    start: Instant,
    host: &dyn AgentHost,
) -> ToolExecResult {
    let action = args
        .and_then(|m| m.get("action"))
        .and_then(Value::as_str)
        .unwrap_or("status");

    match action {
        "status" => {
            let bright = brightness_summary().unwrap_or_else(|| "unavailable".into());
            let nl = host.night_light_status();
            let msg = format!("Brightness: {bright} · Night light: {nl}");
            ok_res(msg.clone(), msg, start)
        }
        "brightness" => {
            let Some(val) = args
                .and_then(|m| m.get("value"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return err_res(
                    "missing `value`".into(),
                    "display_control action=\"brightness\" requires `value` (5-100).".into(),
                    start,
                    true,
                );
            };
            let cleaned = val.trim_end_matches('%');
            let Ok(pct) = cleaned.parse::<u8>() else {
                return err_res(
                    "invalid brightness".into(),
                    format!("Brightness must be an integer 5-100 (got `{val}`)."),
                    start,
                    true,
                );
            };
            let clamped = pct.clamp(5, 100);
            let arg = format!("{clamped}%");
            let st = Command::new("brightnessctl")
                .args(["set", &arg])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .output();
            match st {
                Ok(o) if o.status.success() => ok_res(
                    format!("Brightness set to {clamped}%"),
                    format!("Brightness set to {clamped}%."),
                    start,
                ),
                Ok(o) => {
                    let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                    err_res("brightnessctl failed".into(), err, start, false)
                }
                Err(e) => err_res(
                    "brightnessctl unavailable".into(),
                    format!("Failed to run brightnessctl: {e}"),
                    start,
                    false,
                ),
            }
        }
        "night_light" => {
            let Some(val) = args
                .and_then(|m| m.get("value"))
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
            else {
                return err_res(
                    "missing `value`".into(),
                    "display_control action=\"night_light\" requires `value` (off|auto|warm)."
                        .into(),
                    start,
                    true,
                );
            };
            match host.set_night_light(val.as_str()) {
                Ok(st) => ok_res(
                    format!("Night light: {st}"),
                    format!("Night light set to {st}."),
                    start,
                ),
                Err(e) => err_res(first_line(&e, 96), e, start, true),
            }
        }
        other => err_res(
            format!("invalid action `{other}`"),
            "action must be status, brightness, or night_light".into(),
            start,
            true,
        ),
    }
}

fn brightness_summary() -> Option<String> {
    let cur = out(&["brightnessctl", "get"])?.trim().parse::<f64>().ok()?;
    let max = out(&["brightnessctl", "max"])?.trim().parse::<f64>().ok()?;
    if max <= 0.0 {
        return None;
    }
    let pct = ((cur / max) * 100.0).round() as u32;
    Some(format!("{pct}%"))
}

fn exec_notes(
    args: Option<&serde_json::Map<String, Value>>,
    start: Instant,
    host: &dyn AgentHost,
) -> ToolExecResult {
    let action = args
        .and_then(|m| m.get("action"))
        .and_then(Value::as_str)
        .unwrap_or("list");
    let dir = host.notes_dir();

    match action {
        "list" => {
            let Ok(rd) = fs::read_dir(&dir) else {
                return ok_res(
                    "0 notes".into(),
                    format!("No notes directory yet at {}.", dir.display()),
                    start,
                );
            };
            let mut files: Vec<(String, String)> = Vec::new();
            for entry in rd.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("md")
                    && let Some(fname) = p.file_name().and_then(|n| n.to_str())
                {
                    let body = fs::read_to_string(&p).unwrap_or_default();
                    let title = host.note_title(&body, fname);
                    files.push((fname.to_string(), title));
                }
            }
            files.sort_by(|a, b| b.0.cmp(&a.0));
            let total = files.len();
            files.truncate(20);
            let out_s = if files.is_empty() {
                format!("No markdown notes in {}.", dir.display())
            } else {
                files
                    .iter()
                    .map(|(f, t)| format!("- {f} — {t}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            ok_res(format!("{total} note(s)"), out_s, start)
        }
        "search" => {
            let Some(q) = args
                .and_then(|m| m.get("query"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return err_res(
                    "missing `query`".into(),
                    "notes_tool action=\"search\" requires `query`.".into(),
                    start,
                    true,
                );
            };
            let needle = q.to_ascii_lowercase();
            let Ok(rd) = fs::read_dir(&dir) else {
                return ok_res(
                    "0 matches".into(),
                    "No notes directory found.".into(),
                    start,
                );
            };
            let mut hits = Vec::new();
            for entry in rd.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) != Some("md") {
                    continue;
                }
                let fname = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string();
                let Ok(body) = fs::read_to_string(&p) else {
                    continue;
                };
                for (ln, line) in body.lines().enumerate() {
                    if line.to_ascii_lowercase().contains(&needle) {
                        hits.push(format!("{fname}:{}: {}", ln + 1, line.trim()));
                        if hits.len() >= 20 {
                            break;
                        }
                    }
                }
                if hits.len() >= 20 {
                    break;
                }
            }
            let summary = format!("{} match(es) for \"{q}\"", hits.len());
            let body = if hits.is_empty() {
                format!("No matches for \"{q}\" in {}.", dir.display())
            } else {
                hits.join("\n")
            };
            ok_res(summary, body, start)
        }
        "read" => {
            let Some(name) = args
                .and_then(|m| m.get("title").or_else(|| m.get("query")))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return err_res(
                    "missing `title`".into(),
                    "notes_tool action=\"read\" requires note filename or `title`.".into(),
                    start,
                    true,
                );
            };
            if name.contains('/') || name.contains("..") {
                return err_res(
                    "invalid note name".into(),
                    "Note name must not contain path separators.".into(),
                    start,
                    true,
                );
            }
            let canon_dir = fs::canonicalize(&dir).ok();
            let direct = dir.join(name);
            let target =
                if direct.extension().and_then(|e| e.to_str()) == Some("md") && direct.is_file() {
                    Some(direct)
                } else {
                    let needle = name.to_ascii_lowercase();
                    fs::read_dir(&dir).ok().and_then(|rd| {
                        rd.flatten().map(|e| e.path()).find(|p| {
                            p.extension().and_then(|e| e.to_str()) == Some("md")
                                && p.file_name()
                                    .and_then(|n| n.to_str())
                                    .is_some_and(|n| n.to_ascii_lowercase().contains(&needle))
                        })
                    })
                };
            let target = target.filter(|p| {
                matches!(
                    (canon_dir.as_ref(), fs::canonicalize(p).ok()),
                    (Some(base), Some(real)) if real.starts_with(base)
                )
            });
            let Some(path) = target else {
                return err_res(
                    "note not found".into(),
                    format!("No note matching `{name}` in {}.", dir.display()),
                    start,
                    false,
                );
            };
            match fs::read_to_string(&path) {
                Ok(body) => {
                    let trimmed = if body.chars().count() > MAX_NOTE_READ_CHARS {
                        let mut s: String = body.chars().take(MAX_NOTE_READ_CHARS).collect();
                        s.push_str("\n… (truncated)");
                        s
                    } else {
                        body
                    };
                    let fname = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(name)
                        .to_string();
                    ok_res(format!("Read {fname}"), trimmed, start)
                }
                Err(e) => err_res(
                    "read failed".into(),
                    format!("Failed to read note: {e}"),
                    start,
                    false,
                ),
            }
        }
        "create" => {
            let title = args
                .and_then(|m| m.get("title"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Quick note");
            let text = args
                .and_then(|m| m.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if text.is_empty() {
                return err_res(
                    "missing `text`".into(),
                    "notes_tool action=\"create\" requires non-empty `text`.".into(),
                    start,
                    true,
                );
            }
            if let Err(e) = fs::create_dir_all(&dir) {
                return err_res(
                    "mkdir failed".into(),
                    format!("Failed to create {}: {e}", dir.display()),
                    start,
                    false,
                );
            }
            let path = host.new_note_path(&dir, title, SystemTime::now());
            let content = format!("# {title}\n\n{text}\n");
            match fs::write(&path, content) {
                Ok(()) => {
                    let fname = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("note.md");
                    ok_res(
                        format!("Created {fname}"),
                        format!("Saved new note: {}", path.display()),
                        start,
                    )
                }
                Err(e) => err_res(
                    "write failed".into(),
                    format!("Failed to write note: {e}"),
                    start,
                    false,
                ),
            }
        }
        other => err_res(
            format!("invalid action `{other}`"),
            "action must be list, search, read, or create".into(),
            start,
            true,
        ),
    }
}

/// Validate a systemd `--on-active` duration string (e.g. `5m`, `1h30m`, `90s`).
pub fn is_valid_reminder_duration(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() || s.len() > 24 {
        return false;
    }
    let has_digit = s.bytes().any(|b| b.is_ascii_digit());
    let valid_chars = s
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b's' | b'm' | b'h' | b'd' | b' '));
    has_digit && valid_chars
}

fn exec_reminders(args: Option<&serde_json::Map<String, Value>>, start: Instant) -> ToolExecResult {
    let action = args
        .and_then(|m| m.get("action"))
        .and_then(Value::as_str)
        .unwrap_or("list");

    match action {
        "list" => {
            let raw = out(&[
                "systemctl",
                "--user",
                "list-timers",
                "--all",
                "--no-pager",
                "--no-legend",
                &format!("{REMINDER_PREFIX}*"),
            ])
            .unwrap_or_default();
            let lines: Vec<&str> = raw.lines().filter(|l| !l.trim().is_empty()).collect();
            if lines.is_empty() {
                ok_res("0 reminders".into(), "No active reminders.".into(), start)
            } else {
                ok_res(
                    format!("{} reminder(s)", lines.len()),
                    lines.join("\n"),
                    start,
                )
            }
        }
        "add" => {
            let Some(title) = args
                .and_then(|m| m.get("title"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return err_res(
                    "missing `title`".into(),
                    "reminders_tool action=\"add\" requires `title` and `when` (e.g. \"15m\")."
                        .into(),
                    start,
                    true,
                );
            };
            let when = args
                .and_then(|m| m.get("when"))
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("15m");
            if !is_valid_reminder_duration(when) {
                return err_res(
                    "invalid duration".into(),
                    format!(
                        "`when` must be a relative duration like `5m`, `15m`, `1h`, `2h30m` (got `{when}`)."
                    ),
                    start,
                    true,
                );
            }
            let clean_title: String = title
                .chars()
                .filter(|c| !c.is_control())
                .take(120)
                .collect::<String>()
                .trim()
                .to_string();
            let title = clean_title.as_str();
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let unit = format!("{REMINDER_PREFIX}{ts}");
            let st = Command::new("systemd-run")
                .args([
                    "--user",
                    "--collect",
                    &format!("--unit={unit}"),
                    &format!("--description={title}"),
                    &format!("--on-active={when}"),
                    "notify-send",
                    "-a",
                    "Hayato",
                    "-i",
                    "clock",
                    "--",
                    "Reminder",
                    title,
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .output();
            match st {
                Ok(o) if o.status.success() => ok_res(
                    format!("Scheduled in {when}"),
                    format!("Scheduled reminder \"{title}\" in {when} ({unit})."),
                    start,
                ),
                Ok(o) => {
                    let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                    err_res("schedule failed".into(), err, start, false)
                }
                Err(e) => err_res(
                    "systemd-run unavailable".into(),
                    format!("Failed to run systemd-run: {e}"),
                    start,
                    false,
                ),
            }
        }
        other => err_res(
            format!("invalid action `{other}`"),
            "action must be list or add".into(),
            start,
            true,
        ),
    }
}

fn exec_clipboard_write(
    args: Option<&serde_json::Map<String, Value>>,
    start: Instant,
) -> ToolExecResult {
    let Some(text) = args
        .and_then(|m| m.get("text"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    else {
        return err_res(
            "missing `text`".into(),
            "clipboard_write requires non-empty `text`.".into(),
            start,
            true,
        );
    };
    if text.len() > MAX_CLIPBOARD_BYTES {
        return err_res(
            "text too large".into(),
            format!("clipboard_write limit is {MAX_CLIPBOARD_BYTES} bytes."),
            start,
            false,
        );
    }
    let mut child = match Command::new("wl-copy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            return err_res(
                "wl-copy unavailable".into(),
                format!("Failed to run wl-copy: {e}"),
                start,
                false,
            );
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(text.as_bytes());
    }
    match child.wait_with_output() {
        Ok(o) if o.status.success() => ok_res(
            format!("Copied {} bytes", text.len()),
            format!("Copied {} bytes to clipboard.", text.len()),
            start,
        ),
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
            err_res("wl-copy failed".into(), err, start, false)
        }
        Err(e) => err_res(
            "wl-copy failed".into(),
            format!("wl-copy wait failed: {e}"),
            start,
            false,
        ),
    }
}

fn exec_open_url(args: Option<&serde_json::Map<String, Value>>, start: Instant) -> ToolExecResult {
    let Some(url) = args
        .and_then(|m| m.get("url"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return err_res(
            "missing `url`".into(),
            "open_url requires a public http:// or https:// `url`.".into(),
            start,
            true,
        );
    };
    if let Err(reason) = validate_public_http_url(url) {
        return err_res(
            first_line(&reason, 96),
            format!("open_url refused `{url}`: {reason}"),
            start,
            false,
        );
    }
    let mut cmd = Command::new("xdg-open");
    cmd.arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match hayato_ui::reap::spawn_reaped(&mut cmd) {
        Ok(_) => ok_res(
            format!("Opened {url}"),
            format!("Opened {url} in browser."),
            start,
        ),
        Err(e) => err_res(
            "xdg-open failed".into(),
            format!("Failed to open URL: {e}"),
            start,
            false,
        ),
    }
}

fn exec_net_status(
    args: Option<&serde_json::Map<String, Value>>,
    start: Instant,
) -> ToolExecResult {
    let scope = args
        .and_then(|m| m.get("scope"))
        .and_then(Value::as_str)
        .unwrap_or("all");

    let mut sections = Vec::new();
    if matches!(scope, "all" | "wifi") {
        let active = out(&[
            "nmcli",
            "-t",
            "-f",
            "NAME,TYPE,DEVICE",
            "connection",
            "show",
            "--active",
        ])
        .unwrap_or_default();
        let wifi_lines: Vec<&str> = active
            .lines()
            .filter(|l| l.contains(":802-11-wireless:") || l.contains(":802-3-ethernet:"))
            .collect();
        if wifi_lines.is_empty() {
            sections.push("Network: disconnected".to_string());
        } else {
            sections.push(format!("Network: {}", wifi_lines.join(", ")));
        }
    }
    if matches!(scope, "all" | "bt") {
        let bt = out(&["bluetoothctl", "devices", "Connected"]).unwrap_or_default();
        let devs: Vec<&str> = bt.lines().filter(|l| !l.trim().is_empty()).collect();
        if devs.is_empty() {
            sections.push("Bluetooth: no connected devices".to_string());
        } else {
            sections.push(format!("Bluetooth: {}", devs.join("; ")));
        }
    }
    if matches!(scope, "all" | "vpn") {
        let active = out(&[
            "nmcli",
            "-t",
            "-f",
            "NAME,TYPE",
            "connection",
            "show",
            "--active",
        ])
        .unwrap_or_default();
        let vpns: Vec<&str> = active
            .lines()
            .filter(|l| l.ends_with(":vpn") || l.ends_with(":wireguard"))
            .collect();
        if vpns.is_empty() {
            sections.push("VPN: off".to_string());
        } else {
            sections.push(format!("VPN: {}", vpns.join(", ")));
        }
    }

    let body = sections.join("\n");
    ok_res(first_line(&body, 96), body, start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calc_eval_delegates_to_agent_host_bridge() {
        struct StubHost;
        impl AgentHost for StubHost {
            fn eval_calc(&self, expr: &str) -> Result<String, String> {
                assert_eq!(expr, "18 / 100 * 349");
                Ok("62.82".to_string())
            }
        }
        let call = ParsedToolCall {
            id: "1".into(),
            name: "calc_eval".into(),
            arguments: json!({"expr": "18 / 100 * 349"}),
            raw_args: String::new(),
        };
        let res = try_execute_extra(&call, Instant::now(), &StubHost).unwrap();
        assert!(res.ok, "{}", res.output);
        assert!(res.output.contains("62.82"), "{}", res.output);
    }

    #[test]
    fn tz_and_reminder_duration_validators_reject_unsafe_inputs() {
        assert!(is_valid_tz_name("Asia/Tokyo"));
        assert!(is_valid_tz_name("UTC"));
        assert!(!is_valid_tz_name("../etc/passwd"));
        assert!(!is_valid_tz_name("UTC; rm -rf /"));

        assert!(is_valid_reminder_duration("15m"));
        assert!(is_valid_reminder_duration("1h 30m"));
        assert!(!is_valid_reminder_duration(""));
        assert!(!is_valid_reminder_duration("15m; reboot"));
    }

    #[test]
    fn every_extra_tool_has_schema_and_classification() {
        for entry in extra_catalog_entries() {
            assert!(
                classify_extra(&entry.name).is_some(),
                "missing classify_extra for {}",
                entry.name
            );
            assert!(
                extra_tool_schema(&entry.name).is_some(),
                "missing schema for {}",
                entry.name
            );
        }
    }
}
