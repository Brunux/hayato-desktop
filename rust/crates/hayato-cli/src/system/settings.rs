//! Quick settings: the switches and panels of the session in one list (`hayato-settings`).
//!
//! Every row states what is on and what pressing it does. It re-draws itself
//! after a switch, so the state in the list is never stale. It leaves for the
//! pickers and panels that already exist (bar-net, bar-bt, bar-audio, bar-power)
//! instead of duplicating them. The two radio switches (Wi-Fi, Bluetooth) live
//! here as well because that is the one thing the pickers do not answer at a
//! glance.
//!
//! Nothing here is a daemon: every draw reads the state from nmcli,
//! bluetoothctl, swaymsg, makoctl, the night-light helper and sysfs.

use std::cell::{Cell, RefCell};
use std::process::{Command, Stdio};

use hayato_ui::widgets::{BRAILLE_SPINNER, put, put_trunc};
use hayato_ui::{
    BodyCtx, ColorRole, Design, Glyph, Header, KeyHint, ListAction, ListState, Outcome, Screen,
    TextStyle, draw_card, draw_filter_bar,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use super::pick::{Picker, Question, row};

use super::privileged::{PrivRequest, gated, run_cached};
use super::{checked, out};
use crate::installer::config::validate_password;

/// What the menu needs before it offers anything.
pub const NEEDED: &[&str] = &["nmcli", "bluetoothctl", "swaymsg", "iw"];

fn bin_script(name: &str) -> String {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
    format!("{home}/.config/bin/{name}")
}

/// The canonical rows of the Settings menu (`key`, `label`, `runs`), exposed
/// for `hayato menu settings --rows` so `check-system.sh` never greps an ELF.
pub fn rows() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("wifi-radio", "Wi-Fi radio", "nmcli radio wifi"),
        ("wifi", "Wi-Fi networks", "bar-net"),
        ("portal", "Network sign-in", "hayato menu net --portal"),
        ("bt-radio", "Bluetooth radio", "bluetoothctl power"),
        ("bt", "Bluetooth devices", "bar-bt"),
        ("dns", "DNS", "hayato-dns"),
        ("vpn", "VPN", "hayato menu vpn"),
        ("firewall", "Firewall (UFW)", "ufw"),
        ("night", "Night light", "night-light apply"),
        ("notify", "Notifications", "notify.conf"),
        ("dnd", "Do not disturb", "hayato-notify-history"),
        ("vnc", "Remote Desktop (VNC)", "hayato-vnc"),
        ("ssh", "Remote login (SSH)", "hayato-ssh"),
        ("tz", "Date & time", "hayato-tz"),
        ("locale", "Language & region", "localectl"),
        ("hostname", "Hostname", "hostnamectl"),
        ("default-apps", "Default apps", "xdg-mime"),
        ("setup", "Setup Assistant", "hayato menu setup"),
        ("password", "Change password", "chpasswd"),
        ("clipboard", "Clipboard history", "clipboard.conf"),
        ("touchpad", "Touchpad", "touchpad.conf"),
        ("rotation", "Rotation", "swaymsg output transform"),
        ("display", "Display arrangement", "hayato-display"),
        ("workspaces", "Workspaces per monitor", "35-workspaces.conf"),
        ("theme", "Theme", "hayato-theme-picker"),
        ("wallpaper", "Wallpaper", "hayato menu files ~/Pictures"),
        (
            "wallpaper-next",
            "Next preset",
            "hayato theme wallpaper next",
        ),
        (
            "wallpaper-theme",
            "Use theme wallpaper",
            "36-custom-wallpaper.conf",
        ),
        (
            "bar-position",
            "Bar position",
            "~/.config/waybar/config.jsonc",
        ),
        (
            "bar-density",
            "Bar density",
            "~/.config/waybar/config.jsonc",
        ),
        (
            "bar-modules",
            "Bar modules",
            "modules-right in config.jsonc",
        ),
        ("corners", "Window corners", "swaymsg corner_radius"),
        ("shadows", "Window shadows", "swaymsg shadows"),
        ("blur", "Window blur", "swaymsg blur"),
        ("animations", "Animations", "swaymsg animation_duration_ms"),
        ("greeter", "Login screen (Greeter)", "hayato menu greeter"),
        ("automount", "Auto-mount USB drives", "automount.conf"),
        ("idle", "Idle & lock", "hayato-idle"),
        ("software", "Software catalog", "hayato menu software"),
        (
            "updates",
            "System updates",
            "hayato menu software --tab updates",
        ),
        ("clean", "Free space", "hayato menu software --tab cleanup"),
        ("tablet", "Tablet mode", "tablet-mode toggle"),
        (
            "tablet-calibrate",
            "Calibrate rotation",
            "tablet-mode calibrate",
        ),
        ("layout", "Keyboard layout", "hayato-layout"),
        ("controller", "Game controller", "hayato menu controller"),
        ("reduced-motion", "Reduced motion", "reduced-motion.conf"),
        ("onscreen-keyboard", "On-screen keyboard", "wvkbd"),
        ("translate", "Translate", "translate config"),
        ("audio", "Sound & mixer", "bar-audio"),
        ("media", "Media", "hayato-media"),
        ("power", "Battery", "bar-power"),
        ("power-profile", "Power profile", "powerprofilesctl"),
        (
            "battery-limit",
            "Battery care",
            "charge_control_end_threshold",
        ),
    ]
}

/// The top-level sections, for `hayato menu settings --sections` and for an
/// agent that needs to know where a setting lives.
pub fn sections() -> Vec<(&'static str, &'static str, &'static str)> {
    Section::ALL
        .iter()
        .map(|section| (section.key(), section.label(), section.detail()))
        .collect()
}

/// Every [`rows`] entry paired with its owning Settings section label and glyph,
/// for unified search (`menu::tools`) and `--row` deep-linking.
pub fn rows_with_section() -> Vec<(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Glyph,
)> {
    rows()
        .into_iter()
        .map(|(key, label, runs)| {
            let section = Section::ALL
                .iter()
                .find(|s| section_keys(**s).contains(&key))
                .copied()
                .unwrap_or(Section::System);
            (key, label, runs, section.label(), section.glyph())
        })
        .collect()
}

/// The `--status` output (not used as a separate subcommand, but the Settings
/// row in the menu shows the same probes).
pub fn status() -> String {
    let wifi = if wifi_on() { "on" } else { "off" };
    let bt = if bt_on() { "on" } else { "off" };
    let night = if night_on() { "on" } else { "off" };
    let dnd = if dnd_on() { "dnd" } else { "allowed" };
    let tp = if touchpad_on() { "enabled" } else { "disabled" };
    let am = if automount_on() { "on" } else { "off" };
    format!(
        "Wi-Fi: {} · BT: {} · Night: {} · DND: {} · TP: {} · AM: {} · Appearance: {}",
        wifi,
        bt,
        night,
        dnd,
        tp,
        am,
        super::appearance::status()
    )
}

fn wifi_on() -> bool {
    out(&["nmcli", "radio", "wifi"])
        .map(|s| s.trim() == "enabled")
        .unwrap_or(false)
}

fn wifi_if() -> Option<String> {
    out(&["nmcli", "-t", "-f", "DEVICE,TYPE", "device", "status"]).and_then(|s| {
        s.lines().find_map(|l| {
            let parts: Vec<&str> = l.split(':').collect();
            if parts.len() == 2 && parts[1] == "wifi" {
                Some(parts[0].to_string())
            } else {
                None
            }
        })
    })
}

fn ssid() -> Option<String> {
    wifi_if().and_then(|dev| {
        out(&["iw", "dev", &dev, "link"]).and_then(|s| {
            s.lines().find_map(|l| {
                l.trim_start()
                    .strip_prefix("SSID:")
                    .map(|s| s.trim().to_string())
            })
        })
    })
}

fn wifi_detail() -> String {
    if !wifi_on() {
        "off".to_string()
    } else if let Some(s) = ssid() {
        s
    } else {
        "not connected".to_string()
    }
}

fn bt_adapter_path() -> String {
    if let Ok(entries) = std::fs::read_dir("/sys/class/bluetooth") {
        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                name.starts_with("hci").then_some(name)
            })
            .collect();
        names.sort();
        if let Some(first) = names.first() {
            return format!("/org/bluez/{first}");
        }
    }
    "/org/bluez/hci0".to_string()
}

fn bt_on() -> bool {
    // busctl is one property read; bluetoothctl connects a whole D-Bus client
    // and asks bluez for everything, which is the slow half of this panel.
    let adapter = bt_adapter_path();
    let powered = out(&[
        "busctl",
        "--system",
        "get-property",
        "org.bluez",
        &adapter,
        "org.bluez.Adapter1",
        "Powered",
    ])
    .and_then(|s| {
        s.lines()
            .find_map(|l| l.strip_prefix('b').map(|s| s.trim().to_string()))
    })
    .map(|s| s == "true");
    if let Some(p) = powered {
        return p;
    }
    out(&["bluetoothctl", "show"])
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("Powered:").map(|s| s.trim().to_string()))
        })
        .map(|s| s == "yes")
        .unwrap_or(false)
}

fn bt_detail() -> String {
    if !bt_on() {
        "off".to_string()
    } else {
        let n = out(&["bluetoothctl", "devices", "Connected"])
            .map(|s| s.lines().count())
            .unwrap_or(0);
        match n {
            0 => "on, nothing connected".to_string(),
            1 => "1 device connected".to_string(),
            _ => format!("{} devices connected", n),
        }
    }
}

fn night_on() -> bool {
    out(&[&bin_script("night-light"), "status"])
        .map(|s| s.starts_with("on"))
        .unwrap_or(false)
}

fn dnd_path() -> std::path::PathBuf {
    hayato_ui::runtime::runtime_dir()
        .join("hayato")
        .join("notify")
        .join("dnd")
}

fn dnd_on() -> bool {
    dnd_path().exists()
}

fn touchpad_on() -> bool {
    out(&["swaymsg", "-t", "get_inputs", "-r"])
        .and_then(|s| {
            let v: Result<Vec<serde_json::Value>, _> = serde_json::from_str(&s);
            v.ok().and_then(|inputs| {
                inputs
                    .iter()
                    .filter(|i| i["type"].as_str() == Some("touchpad"))
                    .map(|i| i["libinput"]["send_events"].as_str().unwrap_or("enabled"))
                    .collect::<Vec<_>>()
                    .first()
                    .map(|s| *s != "disabled")
            })
        })
        .unwrap_or(true)
}

fn focused_output() -> String {
    out(&["swaymsg", "-t", "get_outputs", "-r"])
        .and_then(|s| {
            let v: Result<Vec<serde_json::Value>, _> = serde_json::from_str(&s);
            v.ok().and_then(|outputs| {
                outputs
                    .iter()
                    .find(|o| o["focused"].as_bool().unwrap_or(false))
                    .or_else(|| outputs.first())
                    .and_then(|o| o["name"].as_str())
                    .map(|s| s.to_string())
            })
        })
        .unwrap_or_else(|| "eDP-1".to_string())
}

fn rotation_name() -> String {
    out(&["swaymsg", "-t", "get_outputs", "-r"])
        .and_then(|s| {
            let v: Result<Vec<serde_json::Value>, _> = serde_json::from_str(&s);
            v.ok().and_then(|outputs| {
                outputs
                    .iter()
                    .find(|o| o["focused"].as_bool().unwrap_or(false))
                    .and_then(|o| o["transform"].as_str())
                    .map(|s| s.to_string())
            })
        })
        .unwrap_or_else(|| "normal".to_string())
}

fn onscreen_keyboard_running() -> bool {
    out(&["pgrep", "-x", "wvkbd-mobintl"]).is_some_and(|out| !out.trim().is_empty())
}

fn tablet_mode_detail() -> String {
    out(&[&bin_script("tablet-mode"), "status"]).unwrap_or_else(|| "off".to_string())
}

fn automount_conf() -> std::path::PathBuf {
    std::env::var("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            std::env::var("HOME")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|_| std::path::PathBuf::from("/"))
                .join(".config")
        })
        .join("hayato/automount.conf")
}

fn automount_on() -> bool {
    std::fs::read_to_string(automount_conf())
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("enabled=").map(|s| s.to_string()))
        })
        .map(|v| v != "no")
        .unwrap_or(true)
}

fn clipboard_conf_path() -> std::path::PathBuf {
    std::env::var("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            std::env::var("HOME")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|_| std::path::PathBuf::from("/"))
                .join(".config")
        })
        .join("hayato/clipboard.conf")
}

fn clipboard_enabled() -> bool {
    std::fs::read_to_string(clipboard_conf_path())
        .map(|text| {
            text.lines()
                .find_map(|line| line.trim().strip_prefix("enabled="))
                .map(|value| value != "no")
                .unwrap_or(true)
        })
        .unwrap_or(true)
}

fn set_clipboard_enabled(enabled: bool) -> std::io::Result<()> {
    let path = clipboard_conf_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("part");
    std::fs::write(
        &tmp,
        format!("enabled={}\n", if enabled { "yes" } else { "no" }),
    )?;
    std::fs::rename(tmp, path)
}

fn clipboard_status() -> String {
    let status = out(&[&bin_script("hayato-clipboard"), "status"]).unwrap_or_default();
    let enabled = status.contains("enabled=yes");
    let running = status.contains("running=yes");
    match (enabled, running) {
        (true, true) => "on · running".to_string(),
        (true, false) => "on · not running".to_string(),
        _ => "off".to_string(),
    }
}

fn reduced_motion_path() -> std::path::PathBuf {
    std::env::var("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            std::env::var("HOME")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|_| std::path::PathBuf::from("/"))
                .join(".config")
        })
        .join("hayato/reduced-motion")
}

fn reduced_motion_on() -> bool {
    std::fs::read_to_string(reduced_motion_path())
        .map(|text| matches!(text.trim(), "1" | "yes" | "true"))
        .unwrap_or(false)
}

fn set_reduced_motion(on: bool) -> std::io::Result<()> {
    let path = reduced_motion_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, if on { "1\n" } else { "0\n" })
}

fn audio_detail() -> String {
    out(&["wpctl", "get-volume", "@DEFAULT_AUDIO_SINK@"])
        .map(|v| {
            if v.contains("MUTED") {
                "muted".to_string()
            } else {
                v.strip_prefix("Volume: ")
                    .and_then(|s| s.split_whitespace().next())
                    .and_then(|s| s.parse::<f32>().ok())
                    .map(|f| format!("{}%", (f * 100.0 + 0.5) as u32))
                    .unwrap_or("unknown".to_string())
            }
        })
        .unwrap_or("unknown".to_string())
}

fn media_detail() -> String {
    out(&[
        "playerctl",
        "metadata",
        "--format",
        "{{artist}} — {{title}}",
    ])
    .filter(|s| !s.is_empty())
    .unwrap_or_else(|| "nothing playing".to_string())
}

fn battery_limit_path() -> Option<std::path::PathBuf> {
    let entries = std::fs::read_dir("/sys/class/power_supply").ok()?;
    for entry in entries.flatten() {
        let p = entry.path().join("charge_control_end_threshold");
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn battery_limit_detail() -> String {
    let Some(path) = battery_limit_path() else {
        return "not supported by hardware".to_string();
    };
    match std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| s.trim().parse::<u8>().ok())
    {
        Some(v) if v <= 85 => format!("{v}% (conservation)"),
        Some(v) => format!("{v}% (full)"),
        None => "unknown".to_string(),
    }
}

fn power_profile_detail() -> String {
    if !have("powerprofilesctl") {
        return "not installed".to_string();
    }
    out(&["powerprofilesctl", "get"])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unavailable".to_string())
}

fn vpn_connections() -> Vec<(String, bool)> {
    let Some(raw) = out(&["nmcli", "-t", "-f", "NAME,TYPE,STATE", "connection", "show"]) else {
        return Vec::new();
    };
    raw.lines()
        .filter_map(|line| {
            let mut parts = line.rsplitn(3, ':');
            let state = parts.next()?;
            let kind = parts.next()?;
            let name = parts.next()?;
            if matches!(kind, "wireguard" | "vpn") {
                Some((name.to_string(), state == "activated"))
            } else {
                None
            }
        })
        .collect()
}

fn vpn_detail() -> String {
    let conns = vpn_connections();
    if conns.is_empty() {
        return "none configured · Enter opens VPN".to_string();
    }
    if let Some((active, _)) = conns.iter().find(|(_, on)| *on) {
        format!("connected: {active}")
    } else if conns.len() == 1 {
        format!("off ({})", conns[0].0)
    } else {
        format!("off ({} configured)", conns.len())
    }
}

/// `/etc/ufw/ufw.conf` first (world-readable), then a `sudo -n ufw status`
/// that never prompts. `None` = not installed or not readable without admin.
pub(crate) fn firewall_enabled() -> Option<bool> {
    if !have("ufw") {
        return None;
    }
    if let Ok(conf) = std::fs::read_to_string("/etc/ufw/ufw.conf") {
        for line in conf.lines() {
            if let Some(val) = line.trim().strip_prefix("ENABLED=") {
                return Some(val.trim().eq_ignore_ascii_case("yes"));
            }
        }
    }
    out(&["sudo", "-n", "ufw", "status"]).map(|s| s.contains("Status: active"))
}

fn firewall_detail() -> String {
    match firewall_enabled() {
        Some(true) => "active".to_string(),
        Some(false) => "inactive".to_string(),
        None if have("ufw") => format!("unknown \u{00b7} {}", super::privileged::NEEDS_ADMIN),
        None => "not installed".to_string(),
    }
}

fn battery_detail() -> String {
    let entries = match std::fs::read_dir("/sys/class/power_supply") {
        Ok(e) => e,
        Err(_) => return String::new(),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("hid-") {
            continue;
        }
        let kind = std::fs::read_to_string(path.join("type")).unwrap_or_default();
        if kind.trim() != "Battery" {
            continue;
        }
        let scope = std::fs::read_to_string(path.join("scope")).unwrap_or_default();
        if scope.trim() == "Device" {
            continue;
        }
        let c = std::fs::read_to_string(path.join("capacity")).ok();
        let s = std::fs::read_to_string(path.join("status")).ok();
        if let (Some(cap), Some(sta)) = (c, s) {
            return format!("{}% · {}", cap.trim(), sta.trim().to_lowercase());
        }
    }
    String::new()
}

/// Build the rows for the settings menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Network,
    DisplaySound,
    Appearance,
    Input,
    PowerIdle,
    System,
    Accessibility,
}

impl Section {
    const ALL: [Self; 7] = [
        Self::Network,
        Self::DisplaySound,
        Self::Appearance,
        Self::Input,
        Self::PowerIdle,
        Self::System,
        Self::Accessibility,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::Network => "network",
            Self::DisplaySound => "display-sound",
            Self::Appearance => "appearance",
            Self::Input => "input",
            Self::PowerIdle => "power-idle",
            Self::System => "system",
            Self::Accessibility => "accessibility",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|section| section.key() == key)
    }

    fn label(self) -> &'static str {
        match self {
            Self::Network => "Network",
            Self::DisplaySound => "Display & Sound",
            Self::Appearance => "Appearance",
            Self::Input => "Input",
            Self::PowerIdle => "Power & Idle",
            Self::System => "System",
            Self::Accessibility => "Accessibility",
        }
    }

    fn detail(self) -> &'static str {
        match self {
            Self::Network => "Wi-Fi, Bluetooth, DNS, SSH, screen sharing",
            Self::DisplaySound => "Night light, display, rotation, audio, media",
            Self::Appearance => "Theme, wallpaper, bar, windows, animations",
            Self::Input => "Touchpad, keyboard, tablet mode",
            Self::PowerIdle => "Battery, idle & lock, power menu",
            Self::System => "Date & time, updates, storage, notifications, login",
            Self::Accessibility => "Reduced motion, on-screen keyboard",
        }
    }

    fn short_label(self) -> &'static str {
        match self {
            Self::Network => "Net",
            Self::DisplaySound => "Disp",
            Self::Appearance => "Look",
            Self::Input => "Input",
            Self::PowerIdle => "Power",
            Self::System => "Sys",
            Self::Accessibility => "A11y",
        }
    }

    fn glyph(self) -> Glyph {
        match self {
            Self::Network => Glyph::Wifi,
            Self::DisplaySound => Glyph::Display,
            Self::Appearance => Glyph::Image,
            Self::Input => Glyph::Keyboard,
            Self::PowerIdle => Glyph::Battery,
            Self::System => Glyph::Gear,
            Self::Accessibility => Glyph::Eye,
        }
    }
}

fn section_keys(section: Section) -> &'static [&'static str] {
    match section {
        Section::Network => &[
            "wifi-radio",
            "wifi",
            "portal",
            "bt-radio",
            "bt",
            "dns",
            "vpn",
            "firewall",
            "vnc",
            "ssh",
        ],
        Section::DisplaySound => &[
            "night",
            "rotation",
            "display",
            "workspaces",
            "audio",
            "media",
        ],
        Section::Appearance => &[
            "theme",
            "wallpaper",
            "wallpaper-next",
            "wallpaper-theme",
            "bar-position",
            "bar-density",
            "bar-modules",
            "corners",
            "shadows",
            "blur",
            "animations",
        ],
        Section::Input => &[
            "touchpad",
            "layout",
            "controller",
            "tablet",
            "tablet-calibrate",
        ],
        Section::PowerIdle => &["power", "power-profile", "battery-limit", "idle"],
        Section::System => &[
            "setup",
            "tz",
            "locale",
            "hostname",
            "default-apps",
            "password",
            "clipboard",
            "notify",
            "dnd",
            "software",
            "updates",
            "clean",
            "automount",
            "greeter",
            "translate",
        ],
        Section::Accessibility => &["reduced-motion", "onscreen-keyboard"],
    }
}

fn section_rows() -> (Vec<hayato_ui::Row>, Vec<String>) {
    let mut rows = Vec::new();
    let mut keys = Vec::new();
    for section in Section::ALL {
        rows.push(row(section.label(), section.detail(), section.glyph()));
        keys.push(format!("section:{}", section.key()));
    }
    (rows, keys)
}

fn back_row(rows: &mut Vec<hayato_ui::Row>, keys: &mut Vec<String>) {
    rows.push(row("Back", "Settings sections", Glyph::ArrowLeft));
    keys.push("back".to_string());
}

fn build_rows(section: Section) -> (Vec<hayato_ui::Row>, Vec<String>) {
    let mut rows = Vec::new();
    let mut keys = Vec::new();

    match section {
        Section::Network => {
            // Wi-Fi
            rows.push(row(
                "Wi-Fi radio",
                if wifi_on() { "on" } else { "off" },
                Glyph::Wifi,
            ));
            rows.push(row("Wi-Fi networks", wifi_detail(), Glyph::Globe));
            keys.push("wifi-radio".to_string());
            keys.push("wifi".to_string());
            if super::portal::needs_signin() {
                rows.push(row(
                    "Network sign-in",
                    "the network asks for a page",
                    Glyph::Globe,
                ));
                keys.push("portal".to_string());
            }

            // Bluetooth
            rows.push(row(
                "Bluetooth radio",
                if bt_on() { "on" } else { "off" },
                Glyph::Bluetooth,
            ));
            rows.push(row("Bluetooth devices", bt_detail(), Glyph::Link));
            keys.push("bt-radio".to_string());
            keys.push("bt".to_string());

            rows.push(row(
                "DNS",
                "the resolver this connection uses",
                Glyph::Cloud,
            ));
            keys.push("dns".to_string());

            rows.push(row("VPN", vpn_detail(), Glyph::Shield));
            keys.push("vpn".to_string());

            rows.push(row("Firewall (UFW)", firewall_detail(), Glyph::Lock));
            keys.push("firewall".to_string());

            rows.push(row(
                "Remote Desktop (VNC)",
                super::vnc::status(),
                Glyph::Eye,
            ));
            keys.push("vnc".to_string());

            rows.push(row(
                "Remote login (SSH)",
                "remote login status",
                Glyph::Server,
            ));
            keys.push("ssh".to_string());
        }
        Section::DisplaySound => {
            rows.push(row(
                "Night light",
                super::night_light::status(),
                Glyph::Moon,
            ));
            keys.push("night".to_string());

            rows.push(row("Rotation", rotation_name(), Glyph::Rotate));
            keys.push("rotation".to_string());

            rows.push(row(
                "Display arrangement",
                super::display::status(),
                Glyph::Display,
            ));
            keys.push("display".to_string());

            rows.push(row(
                "Workspaces per monitor",
                super::workspaces::status(),
                Glyph::Window,
            ));
            keys.push("workspaces".to_string());

            rows.push(row(
                "Sound & mixer",
                format!("{} \u{00b7} output, mute & per-app", audio_detail()),
                Glyph::Volume,
            ));
            keys.push("audio".to_string());

            rows.push(row("Media", media_detail(), Glyph::Music));
            keys.push("media".to_string());
        }
        Section::Appearance => {
            rows.push(row("Theme", super::appearance::theme_name(), Glyph::Theme));
            keys.push("theme".to_string());

            rows.push(row(
                "Wallpaper",
                super::appearance::wallpaper_name(),
                Glyph::Image,
            ));
            keys.push("wallpaper".to_string());

            rows.push(row(
                "Next preset",
                "cycle the theme's wallpapers",
                Glyph::Next,
            ));
            keys.push("wallpaper-next".to_string());

            if super::appearance::has_custom_wallpaper() {
                rows.push(row(
                    "Use theme wallpaper",
                    "back to the theme preset",
                    Glyph::Undo,
                ));
                keys.push("wallpaper-theme".to_string());
            }

            rows.push(row(
                "Bar position",
                super::appearance::bar_position_label(),
                Glyph::Display,
            ));
            keys.push("bar-position".to_string());

            rows.push(row(
                "Bar density",
                super::appearance::bar_density_label(),
                Glyph::Display,
            ));
            keys.push("bar-density".to_string());

            rows.push(row(
                "Bar modules",
                super::appearance::bar_modules_label(),
                Glyph::Display,
            ));
            keys.push("bar-modules".to_string());

            rows.push(row(
                "Window corners",
                super::appearance::corners_label(),
                Glyph::Window,
            ));
            keys.push("corners".to_string());

            rows.push(row(
                "Window shadows",
                super::appearance::shadows_label(),
                Glyph::Window,
            ));
            keys.push("shadows".to_string());

            rows.push(row(
                "Window blur",
                super::appearance::blur_label(),
                Glyph::Window,
            ));
            keys.push("blur".to_string());

            rows.push(row(
                "Animations",
                super::appearance::animation_label(),
                Glyph::Sync,
            ));
            keys.push("animations".to_string());
        }
        Section::Input => {
            rows.push(row("Touchpad", super::touchpad::status(), Glyph::Mouse));
            keys.push("touchpad".to_string());

            let layout = out(&["swaymsg", "-t", "get_inputs", "-r"])
                .and_then(|s| {
                    let v: Result<Vec<serde_json::Value>, _> = serde_json::from_str(&s);
                    v.ok().and_then(|inputs| {
                        inputs
                            .iter()
                            .find(|i| i["type"].as_str() == Some("keyboard"))
                            .and_then(|i| i["xkb_active_layout_name"].as_str())
                            .map(|s| s.to_string())
                    })
                })
                .unwrap_or_else(|| "unknown".to_string());
            rows.push(row("Keyboard layout", layout, Glyph::Keyboard));
            keys.push("layout".to_string());

            rows.push(row("Controller", crate::padmap::status(), Glyph::Sliders));
            keys.push("controller".to_string());

            let tm = tablet_mode_detail();
            rows.push(row("Tablet mode", tm.clone(), Glyph::Keyboard));
            keys.push("tablet".to_string());
            if tm != "off" {
                let calib = out(&[&bin_script("tablet-mode"), "calibration"])
                    .unwrap_or_else(|| "unknown".to_string());
                rows.push(row("Calibrate rotation", calib, Glyph::Rotate));
                keys.push("tablet-calibrate".to_string());
            }
        }
        Section::PowerIdle => {
            rows.push(row("Battery", battery_detail(), Glyph::Battery));
            keys.push("power".to_string());
            rows.push(row("Power profile", power_profile_detail(), Glyph::Power));
            keys.push("power-profile".to_string());
            rows.push(row("Battery care", battery_limit_detail(), Glyph::Battery));
            keys.push("battery-limit".to_string());
            rows.push(row("Idle & lock", super::idle::status(), Glyph::Clock));
            keys.push("idle".to_string());
        }
        Section::System => {
            rows.push(row(
                "Setup Assistant",
                super::setup::status_summary(),
                Glyph::Sparkle,
            ));
            keys.push("setup".to_string());

            rows.push(row("Date & time", super::tz::status(), Glyph::Clock));
            keys.push("tz".to_string());

            rows.push(row(
                "Language & region",
                super::locale::current(),
                Glyph::Globe,
            ));
            keys.push("locale".to_string());

            rows.push(row("Hostname", super::hostname::current(), Glyph::Server));
            keys.push("hostname".to_string());

            rows.push(row(
                "Default apps",
                super::default_apps::summary(),
                Glyph::Globe,
            ));
            keys.push("default-apps".to_string());

            rows.push(row("Change password", "this account", Glyph::Key));
            keys.push("password".to_string());

            rows.push(row(
                "Clipboard history",
                clipboard_status(),
                Glyph::Clipboard,
            ));
            keys.push("clipboard".to_string());

            if dnd_on() {
                rows.push(row("Notifications", "do not disturb", Glyph::BellOff));
                rows.push(row("Do not disturb", "on", Glyph::BellOff));
            } else {
                rows.push(row(
                    "Notifications",
                    super::notify_settings::status(),
                    Glyph::Bell,
                ));
                rows.push(row("Do not disturb", "off", Glyph::Bell));
            }
            keys.push("notify".to_string());
            keys.push("dnd".to_string());

            rows.push(row(
                "Software catalog",
                "discover apps, updates & cleanup",
                Glyph::Box,
            ));
            keys.push("software".to_string());

            rows.push(row(
                "System updates",
                "apt: search, install, upgrade",
                Glyph::Sync,
            ));
            keys.push("updates".to_string());

            rows.push(row("Free space", "caches, journal and trash", Glyph::Trash));
            keys.push("clean".to_string());

            if automount_on() {
                rows.push(row(
                    "Auto-mount USB drives",
                    "a plugged stick mounts itself",
                    Glyph::Disk,
                ));
            } else {
                rows.push(row(
                    "Auto-mount USB drives",
                    "off · Places mounts a stick when you pick it",
                    Glyph::Disk,
                ));
            }
            keys.push("automount".to_string());

            rows.push(row(
                "Login screen (Greeter)",
                crate::greeter::settings::status_summary(),
                Glyph::Gear,
            ));
            keys.push("greeter".to_string());

            let translate_target = out(&[&bin_script("translate"), "--target-name"])
                .unwrap_or_else(|| "English".to_string());
            rows.push(row(
                "Translate",
                format!("into {}", translate_target),
                Glyph::Globe,
            ));
            keys.push("translate".to_string());
        }
        Section::Accessibility => {
            rows.push(row(
                "Reduced motion",
                if reduced_motion_on() {
                    "on · new windows"
                } else {
                    "off"
                },
                Glyph::Eye,
            ));
            keys.push("reduced-motion".to_string());

            if super::have("wvkbd-mobintl") {
                rows.push(row(
                    "On-screen keyboard",
                    if onscreen_keyboard_running() {
                        "running \u{00b7} the bar at the bottom of the screen"
                    } else {
                        "show it for typing without the keyboard"
                    },
                    Glyph::Keyboard,
                ));
                keys.push("onscreen-keyboard".to_string());
            }
        }
    }

    (rows, keys)
}

const HIT_SECTION_BASE: usize = 20_000;

type SectionProbe = (usize, Vec<hayato_ui::Row>, Vec<String>);
type InlineAction = (String, std::sync::mpsc::Receiver<(Option<String>, usize)>);

/// Master-Detail Settings Control Center.
///
/// Wide terminals (`>= 84` cols) render a persistent left section rail paired
/// with the active section's live settings list on the right. Compact terminals
/// (`< 84` cols) render a clickable horizontal section tab strip above the list.
pub struct SettingsScreen {
    active_section: usize,
    focus_rail: bool,
    global_search: bool,
    dual_pane: Cell<bool>,
    cache: Vec<Option<(Vec<hayato_ui::Row>, Vec<String>)>>,
    keys: Vec<String>,
    list: ListState,
    banner: Option<String>,
    pub selected_key: Option<String>,
    header: Header,
    keybar: Vec<KeyHint>,
    rows_height: Cell<u16>,
    section_hits: RefCell<Vec<(usize, Rect)>>,
    static_mode: bool,
    probe_rx: Option<std::sync::mpsc::Receiver<SectionProbe>>,
    pending_probes: usize,
    action_rx: Option<InlineAction>,
    spinner_idx: usize,
}

#[derive(Clone, Debug, Default)]
struct SettingsResume {
    section_idx: usize,
    selected_key: Option<String>,
    filter: String,
    focus_rail: bool,
}

impl Default for SettingsScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl SettingsScreen {
    /// Open the Control Center on the first section (`Network`).
    pub fn new() -> Self {
        Self::with_state(0, None)
    }

    /// Open on a specific section with an optional post-action status banner.
    pub fn with_state(section_idx: usize, banner: Option<String>) -> Self {
        Self::with_resume(
            SettingsResume {
                section_idx,
                ..SettingsResume::default()
            },
            banner,
        )
    }

    fn with_resume(resume: SettingsResume, banner: Option<String>) -> Self {
        let idx = resume.section_idx.min(Section::ALL.len().saturating_sub(1));
        let (tx, rx) = std::sync::mpsc::channel();
        let total_sections = Section::ALL.len();
        let _ = std::thread::Builder::new()
            .name("hayato-settings-probe".into())
            .spawn(move || {
                std::thread::scope(|scope| {
                    for (i, &section) in Section::ALL.iter().enumerate() {
                        let tx_i = tx.clone();
                        scope.spawn(move || {
                            let (rows, keys) = build_rows(section);
                            let _ = tx_i.send((i, rows, keys));
                        });
                    }
                });
            });
        let mut screen = Self {
            active_section: idx,
            focus_rail: resume.focus_rail,
            global_search: false,
            dual_pane: Cell::new(true),
            cache: vec![None; total_sections],
            keys: Vec::new(),
            list: ListState::new().with_empty("no matching settings"),
            banner,
            selected_key: None,
            header: Header::new("Hayato").subtitle("Settings"),
            keybar: Vec::new(),
            rows_height: Cell::new(18),
            section_hits: RefCell::new(Vec::new()),
            static_mode: false,
            probe_rx: Some(rx),
            pending_probes: total_sections,
            action_rx: None,
            spinner_idx: 0,
        };
        if resume.filter.is_empty() {
            screen.load_section(idx);
        } else {
            screen.enter_global_search(&resume.filter);
        }
        if let Some(key) = &resume.selected_key {
            screen.restore_selection(key);
        }
        screen.sync_keybar();
        screen
    }

    /// Deterministic constructor for golden snapshot tests (never shells out).
    pub fn new_for_test() -> Self {
        let mut cache = vec![None; Section::ALL.len()];
        cache[0] = Some((
            vec![
                row("Wi-Fi radio", "on", Glyph::Wifi),
                row("Wi-Fi networks", "Hayato-5G", Glyph::Globe),
                row("Bluetooth radio", "on", Glyph::Bluetooth),
                row("Bluetooth devices", "1 device connected", Glyph::Link),
                row("DNS", "the resolver this connection uses", Glyph::Cloud),
                row("Remote Desktop (VNC)", "off", Glyph::Eye),
                row("Remote login (SSH)", "remote login status", Glyph::Server),
            ],
            vec![
                "wifi-radio".into(),
                "wifi".into(),
                "bt-radio".into(),
                "bt".into(),
                "dns".into(),
                "vnc".into(),
                "ssh".into(),
            ],
        ));
        let mut screen = Self {
            active_section: 0,
            focus_rail: false,
            global_search: false,
            dual_pane: Cell::new(true),
            cache,
            keys: Vec::new(),
            list: ListState::new().with_empty("no matching settings"),
            banner: None,
            selected_key: None,
            header: Header::new("Hayato").subtitle("Settings"),
            keybar: Vec::new(),
            rows_height: Cell::new(18),
            section_hits: RefCell::new(Vec::new()),
            static_mode: true,
            probe_rx: None,
            pending_probes: 0,
            action_rx: None,
            spinner_idx: 0,
        };
        screen.load_section(0);
        screen.sync_keybar();
        screen
    }

    pub fn active_section_index(&self) -> usize {
        self.active_section
    }

    fn current_selected_key(&self) -> Option<String> {
        self.list
            .selected_index()
            .and_then(|idx| self.keys.get(idx))
            .filter(|k| !k.is_empty())
            .cloned()
    }

    fn restore_selection(&mut self, key: &str) {
        if let Some(idx) = self.keys.iter().position(|k| k == key) {
            self.list.select_index(idx);
        }
    }

    fn placeholder_rows(section: Section, spin: &str) -> (Vec<hayato_ui::Row>, Vec<String>) {
        let mut rows = Vec::new();
        let mut keys = Vec::new();
        let label = format!("{spin} loading\u{2026}");
        for &k in section_keys(section) {
            rows.push(row(k, &label, section.glyph()));
            keys.push(k.to_string());
        }
        (rows, keys)
    }

    fn section_rows(&mut self, idx: usize) -> (Vec<hayato_ui::Row>, Vec<String>) {
        let idx = idx.min(Section::ALL.len().saturating_sub(1));
        if let Some(cached) = &self.cache[idx] {
            return cached.clone();
        }
        let section = Section::ALL[idx];
        if self.static_mode {
            let mut rows = Vec::new();
            let mut keys = Vec::new();
            for &k in section_keys(section) {
                rows.push(row(k, "", section.glyph()));
                keys.push(k.to_string());
            }
            self.cache[idx] = Some((rows.clone(), keys.clone()));
            return (rows, keys);
        }
        if self.probe_rx.is_some() {
            let sp = BRAILLE_SPINNER[self.spinner_idx % BRAILLE_SPINNER.len()];
            return Self::placeholder_rows(section, sp);
        }
        let built = build_rows(section);
        self.cache[idx] = Some(built.clone());
        built
    }

    fn poll_probes(&mut self) -> bool {
        let mut changed = false;
        let mut done = false;
        let mut active_updated = false;
        if let Some(rx) = &self.probe_rx {
            loop {
                match rx.try_recv() {
                    Ok((idx, rows, keys)) => {
                        if idx < self.cache.len() {
                            self.cache[idx] = Some((rows, keys));
                            changed = true;
                            if idx == self.active_section {
                                active_updated = true;
                            }
                        }
                        self.pending_probes = self.pending_probes.saturating_sub(1);
                        if self.pending_probes == 0 {
                            done = true;
                            break;
                        }
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        done = true;
                        break;
                    }
                }
            }
        }
        if done {
            self.probe_rx = None;
            self.pending_probes = 0;
            if self.action_rx.is_none() {
                self.header = Header::new("Hayato").subtitle("Settings");
            }
        }
        if changed {
            let prev_key = self.current_selected_key();
            if self.global_search {
                let filter = self.list.filter().to_string();
                self.rebuild_global_search(&filter);
                if let Some(k) = prev_key.as_deref() {
                    self.restore_selection(k);
                }
            } else if active_updated
                && let Some((rows, keys)) = self.cache[self.active_section].clone()
            {
                self.keys = keys;
                self.list.set_rows(rows);
                if let Some(k) = prev_key.as_deref() {
                    self.restore_selection(k);
                }
            }
        }
        changed
    }

    fn spawn_section_refresh(&mut self, idx: usize) {
        if idx >= Section::ALL.len() {
            return;
        }
        let section = Section::ALL[idx];
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("hayato-settings-refresh".into())
            .spawn(move || {
                let (rows, keys) = build_rows(section);
                let _ = tx.send((idx, rows, keys));
            });
        self.probe_rx = Some(rx);
        self.pending_probes = 1;
    }

    fn poll_action(&mut self) -> bool {
        let Some((_, rx)) = &self.action_rx else {
            return false;
        };
        match rx.try_recv() {
            Ok((banner, refresh_idx)) => {
                self.action_rx = None;
                self.banner = banner;
                if self.probe_rx.is_none() {
                    self.header = Header::new("Hayato").subtitle("Settings");
                }
                self.spawn_section_refresh(refresh_idx);
                true
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => false,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.action_rx = None;
                if self.probe_rx.is_none() {
                    self.header = Header::new("Hayato").subtitle("Settings");
                }
                true
            }
        }
    }

    fn start_inline_action<F>(&mut self, label: &str, refresh_idx: usize, work: F)
    where
        F: FnOnce() -> Option<String> + Send + 'static,
    {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("hayato-settings-action".into())
            .spawn(move || {
                let msg = work();
                let _ = tx.send((msg, refresh_idx));
            });
        self.spinner_idx = 0;
        let sp = BRAILLE_SPINNER[0];
        let status = format!("{sp} {label}");
        self.banner = Some(status.clone());
        self.header = Header::new("Hayato").subtitle("Settings").status(status);
        self.action_rx = Some((label.to_string(), rx));
    }

    fn load_section(&mut self, idx: usize) {
        let idx = idx.min(Section::ALL.len().saturating_sub(1));
        self.active_section = idx;
        self.global_search = false;
        let (rows, keys) = self.section_rows(idx);
        self.keys = keys;
        self.list.set_filter("");
        self.list.set_rows(rows);
        self.list.set_cursor(0);
        let sec = Section::ALL[idx];
        self.header = Header::new("Hayato").subtitle("Settings").status(format!(
            "{} · {}",
            sec.label(),
            sec.detail()
        ));
        self.sync_keybar();
    }

    fn rebuild_global_search(&mut self, filter: &str) {
        let mut all_rows = Vec::new();
        let mut all_keys = Vec::new();
        for idx in 0..Section::ALL.len() {
            let (rows, keys) = self.section_rows(idx);
            all_rows.push(hayato_ui::Row::heading(Section::ALL[idx].label()));
            all_keys.push(String::new());
            all_rows.extend(rows);
            all_keys.extend(keys);
        }
        self.keys = all_keys;
        self.list.set_rows(all_rows);
        self.global_search = true;
        self.header = Header::new("Hayato")
            .subtitle("Settings")
            .status("All sections");
        self.list.set_filter(filter);
    }

    fn enter_global_search(&mut self, filter: &str) {
        if !self.global_search {
            self.rebuild_global_search(filter);
        } else {
            self.list.set_filter(filter);
        }
        self.sync_keybar();
    }

    fn sync_keybar(&mut self) {
        self.keybar = if !self.dual_pane.get() {
            vec![
                KeyHint::new("←→/[]", "sections"),
                KeyHint::new("Enter", "act"),
                KeyHint::new("type", "search all"),
                KeyHint::new("Esc", if self.global_search { "clear" } else { "close" }),
            ]
        } else if self.focus_rail {
            vec![
                KeyHint::new("↑↓", "section"),
                KeyHint::new("→/Enter", "items"),
                KeyHint::new("type", "search all"),
                KeyHint::new("Esc", "close"),
            ]
        } else {
            vec![
                KeyHint::new("←/Tab", "rail"),
                KeyHint::new("[]", "section"),
                KeyHint::new("Enter/Space", "act"),
                KeyHint::new("type", "search all"),
                KeyHint::new("Esc", if self.global_search { "clear" } else { "close" }),
            ]
        };
    }

    fn split_panes(area: Rect) -> (Rect, Option<Rect>) {
        if area.width >= super::DUAL_PANE_MIN_WIDTH {
            let gap = 1u16;
            let left_w = ((u32::from(area.width) * 28) / 100).clamp(28, 36) as u16;
            let right_w = area.width.saturating_sub(left_w + gap);
            (
                Rect::new(area.x, area.y, left_w, area.height),
                Some(Rect::new(
                    area.x + left_w + gap,
                    area.y,
                    right_w,
                    area.height,
                )),
            )
        } else {
            (area, None)
        }
    }

    fn right_layout(area: Rect, compact: bool) -> (Option<Rect>, Rect, Rect) {
        let inner = Rect::new(
            area.x + 2,
            area.y + 1,
            area.width.saturating_sub(4),
            area.height.saturating_sub(2),
        );
        if compact {
            let tabs = Rect::new(inner.x, inner.y, inner.width, 1.min(inner.height));
            let filter_y = inner.y.saturating_add(2).min(inner.bottom());
            let filter = Rect::new(
                inner.x,
                filter_y,
                inner.width,
                1.min(inner.bottom().saturating_sub(filter_y)),
            );
            let rows_y = inner.y.saturating_add(4).min(inner.bottom());
            let rows = Rect::new(
                inner.x,
                rows_y,
                inner.width,
                inner.bottom().saturating_sub(rows_y),
            );
            (Some(tabs), filter, rows)
        } else {
            let filter = Rect::new(inner.x, inner.y, inner.width, 1.min(inner.height));
            let rows_y = inner.y.saturating_add(2).min(inner.bottom());
            let rows = Rect::new(
                inner.x,
                rows_y,
                inner.width,
                inner.bottom().saturating_sub(rows_y),
            );
            (None, filter, rows)
        }
    }

    fn activate_selected(&mut self) -> Outcome {
        if self.action_rx.is_some() {
            return Outcome::Consumed;
        }
        if let Some(index) = self.list.selected_index()
            && let Some(key) = self.keys.get(index).cloned()
        {
            if !self.static_mode {
                match key.as_str() {
                    "wifi-radio" => {
                        self.start_inline_action("Toggling Wi-Fi radio\u{2026}", 0, || {
                            let on = wifi_on();
                            let action = if on { "off" } else { "on" };
                            if checked(&["nmcli", "radio", "wifi", action]).is_err() {
                                Some(format!("Could not turn Wi-Fi radio {action}"))
                            } else {
                                Some(format!("Wi-Fi radio turned {action}"))
                            }
                        });
                        return Outcome::Consumed;
                    }
                    "bt-radio" => {
                        self.start_inline_action("Toggling Bluetooth radio\u{2026}", 0, || {
                            let on = bt_on();
                            let action = if on { "off" } else { "on" };
                            if checked(&["bluetoothctl", "power", action]).is_err() {
                                Some(format!("Could not power Bluetooth controller {action}"))
                            } else {
                                super::bluetooth::signal_bar();
                                Some(format!("Bluetooth controller powered {action}"))
                            }
                        });
                        return Outcome::Consumed;
                    }
                    "portal" => {
                        self.start_inline_action("Opening network sign-in\u{2026}", 0, || {
                            match super::portal::open() {
                                Ok(url) => Some(format!("Opened the sign-in page: {url}")),
                                Err(reason) => Some(reason),
                            }
                        });
                        return Outcome::Consumed;
                    }
                    _ => {}
                }
            }
            self.selected_key = Some(key);
            return Outcome::Done(hayato_ui::app::exit::OK);
        }
        Outcome::Continue
    }
}

impl Screen for SettingsScreen {
    fn needs_tick(&self) -> Option<std::time::Duration> {
        (self.probe_rx.is_some() || self.action_rx.is_some())
            .then_some(std::time::Duration::from_millis(80))
    }

    fn tick(&mut self) -> Outcome {
        let mut changed = self.poll_action();
        if self.poll_probes() {
            changed = true;
        }
        if let Some((label, _)) = &self.action_rx {
            self.spinner_idx = (self.spinner_idx + 1) % BRAILLE_SPINNER.len();
            let sp = BRAILLE_SPINNER[self.spinner_idx % BRAILLE_SPINNER.len()];
            let status = format!("{sp} {label}");
            self.banner = Some(status.clone());
            self.header = Header::new("Hayato").subtitle("Settings").status(status);
            return Outcome::Consumed;
        }
        if self.probe_rx.is_some() {
            self.spinner_idx = (self.spinner_idx + 1) % BRAILLE_SPINNER.len();
            let sp = BRAILLE_SPINNER[self.spinner_idx % BRAILLE_SPINNER.len()];
            self.header = Header::new("Hayato")
                .subtitle("Settings")
                .status(format!("{sp} Loading sections\u{2026}"));
            if !self.global_search && self.cache[self.active_section].is_none() {
                let section = Section::ALL[self.active_section];
                let (rows, keys) = Self::placeholder_rows(section, sp);
                self.keys = keys;
                self.list.set_rows(rows);
            }
            return Outcome::Consumed;
        }
        if changed {
            Outcome::Consumed
        } else {
            Outcome::Continue
        }
    }

    fn draw(&mut self, ctx: &mut BodyCtx) {
        self.poll_action();
        self.poll_probes();
        let (left, right) = Self::split_panes(ctx.area);
        let was_dual = self.dual_pane.replace(right.is_some());
        if right.is_none() {
            self.focus_rail = false;
        }
        if was_dual != right.is_some() {
            self.sync_keybar();
        }
        let mut hits = self.section_hits.borrow_mut();
        hits.clear();
        let total_items = self.keys.iter().filter(|k| !k.is_empty()).count();

        if let Some(right_area) = right {
            // Wide Master-Detail: persistent left section rail + right live settings pane.
            draw_card(ctx.buf, left, ctx.design, Some("Sections"), self.focus_rail);
            let inner = Rect::new(
                left.x + 2,
                left.y + 1,
                left.width.saturating_sub(4),
                left.height.saturating_sub(2),
            );
            let show_details = inner.height >= (Section::ALL.len() as u16) * 3;
            let stride = if show_details { 3 } else { 2 };
            let mut y = inner.y;
            for (idx, sec) in Section::ALL.iter().enumerate() {
                if y >= inner.bottom() {
                    break;
                }
                let active = idx == self.active_section && !self.global_search;
                let marker = if active { "▍" } else { " " };
                let marker_style = if active {
                    Style::default()
                        .fg(ctx.design.color(ColorRole::Accent))
                        .add_modifier(Modifier::BOLD)
                } else {
                    ctx.design.style(TextStyle::Dim)
                };
                put(ctx.buf, inner.x, y, marker, 1, marker_style);
                let label_style = if active {
                    Style::default()
                        .fg(ctx.design.color(ColorRole::Accent))
                        .add_modifier(Modifier::BOLD)
                } else {
                    ctx.design.style(TextStyle::Body)
                };
                let label = format!("{}  {}", sec.glyph().cell(), sec.label());
                put_trunc(
                    ctx.buf,
                    inner.x + 2,
                    y,
                    &label,
                    inner.width.saturating_sub(2),
                    label_style,
                );
                let hit_h = stride.min(inner.bottom().saturating_sub(y));
                hits.push((idx, Rect::new(inner.x, y, inner.width, hit_h)));
                if y + 1 < inner.bottom() && show_details {
                    put_trunc(
                        ctx.buf,
                        inner.x + 5,
                        y + 1,
                        sec.detail(),
                        inner.width.saturating_sub(5),
                        ctx.design.style(TextStyle::Dim),
                    );
                }
                y += stride;
            }

            let right_title = if self.global_search {
                "All Settings"
            } else {
                Section::ALL[self.active_section].label()
            };
            draw_card(
                ctx.buf,
                right_area,
                ctx.design,
                Some(right_title),
                !self.focus_rail,
            );
            let (_, filter, rows) = Self::right_layout(right_area, false);
            let msg = self
                .banner
                .as_deref()
                .unwrap_or("Type to search all · Enter/Space acts · ← rail · [] section");
            draw_filter_bar(
                ctx.buf,
                filter,
                ctx.design,
                self.list.filter(),
                msg,
                self.list.visible_len(),
                total_items,
            );
            self.rows_height.set(rows.height);
            self.list
                .render(rows, ctx.buf, ctx.design, !self.focus_rail);
        } else {
            // Compact (< 84 cols): horizontal scrolling section tab bar + live settings list.
            let card_title = if self.global_search {
                "All Settings"
            } else {
                Section::ALL[self.active_section].label()
            };
            draw_card(ctx.buf, left, ctx.design, Some(card_title), true);
            let (tabs, filter, rows) = Self::right_layout(left, true);
            if let Some(tab_area) = tabs {
                // Keep active tab in view when horizontal width is very tight.
                let mut tab_start = 0usize;
                loop {
                    let mut x = tab_area.x;
                    let mut active_fits = false;
                    for (idx, s) in Section::ALL.iter().enumerate().skip(tab_start) {
                        let w = s.short_label().chars().count() as u16 + 2;
                        if x + w > tab_area.right() {
                            break;
                        }
                        if idx == self.active_section {
                            active_fits = true;
                        }
                        x += w + 1;
                    }
                    if active_fits || tab_start >= self.active_section {
                        break;
                    }
                    tab_start += 1;
                }

                let mut x = tab_area.x;
                for (idx, s) in Section::ALL.iter().enumerate().skip(tab_start) {
                    let active = idx == self.active_section && !self.global_search;
                    let text = if active {
                        format!("[{}]", s.short_label())
                    } else {
                        format!(" {} ", s.short_label())
                    };
                    let w = text.chars().count() as u16;
                    if x + w > tab_area.right() {
                        break;
                    }
                    let st = if active {
                        Style::default()
                            .fg(ctx.design.color(ColorRole::Accent))
                            .add_modifier(Modifier::BOLD)
                    } else {
                        ctx.design.style(TextStyle::Dim)
                    };
                    put_trunc(ctx.buf, x, tab_area.y, &text, w, st);
                    hits.push((idx, Rect::new(x, tab_area.y, w, 1)));
                    x += w + 1;
                }
            }
            let msg = self
                .banner
                .as_deref()
                .unwrap_or("←→/[] section · type to search all · Enter acts");
            draw_filter_bar(
                ctx.buf,
                filter,
                ctx.design,
                self.list.filter(),
                msg,
                self.list.visible_len(),
                total_items,
            );
            self.rows_height.set(rows.height);
            self.list.render(rows, ctx.buf, ctx.design, true);
        }
    }

    fn key(&mut self, key: KeyEvent, design: &Design) -> Outcome {
        if key.kind != KeyEventKind::Press {
            return Outcome::Continue;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let dual = self.dual_pane.get();
        let n = Section::ALL.len();

        // Direct section switching (`Ctrl+1..7`, `Ctrl+Tab`/`Ctrl+BackTab`, `[` / `]` when not filtering)
        if ctrl
            && let KeyCode::Char(c) = key.code
            && let Some(num) = c.to_digit(10)
            && (1..=n as u32).contains(&num)
        {
            self.load_section(num as usize - 1);
            return Outcome::Consumed;
        }
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        if ctrl && key.code == KeyCode::Tab {
            let target = if shift {
                (self.active_section + n - 1) % n
            } else {
                (self.active_section + 1) % n
            };
            self.load_section(target);
            return Outcome::Consumed;
        }
        if ctrl && key.code == KeyCode::BackTab {
            let prev = (self.active_section + n - 1) % n;
            self.load_section(prev);
            return Outcome::Consumed;
        }

        match key.code {
            KeyCode::Tab if !shift => {
                if dual {
                    self.focus_rail = !self.focus_rail;
                    self.sync_keybar();
                } else {
                    self.load_section((self.active_section + 1) % n);
                }
                return Outcome::Consumed;
            }
            KeyCode::BackTab | KeyCode::Tab => {
                if dual {
                    if !self.focus_rail {
                        self.focus_rail = true;
                        self.sync_keybar();
                    } else {
                        self.load_section((self.active_section + n - 1) % n);
                    }
                } else {
                    self.load_section((self.active_section + n - 1) % n);
                }
                return Outcome::Consumed;
            }
            KeyCode::Char('[')
                if !ctrl && !alt && (self.focus_rail || self.list.filter().is_empty()) =>
            {
                self.load_section((self.active_section + n - 1) % n);
                return Outcome::Consumed;
            }
            KeyCode::Char(']')
                if !ctrl && !alt && (self.focus_rail || self.list.filter().is_empty()) =>
            {
                self.load_section((self.active_section + 1) % n);
                return Outcome::Consumed;
            }
            KeyCode::Left if !self.focus_rail && self.list.filter().is_empty() => {
                if dual {
                    self.focus_rail = true;
                    self.sync_keybar();
                } else {
                    self.load_section((self.active_section + n - 1) % n);
                }
                return Outcome::Consumed;
            }
            KeyCode::Right if self.focus_rail => {
                self.focus_rail = false;
                self.sync_keybar();
                return Outcome::Consumed;
            }
            KeyCode::Right if !self.focus_rail && self.list.filter().is_empty() => {
                if !dual {
                    self.load_section((self.active_section + 1) % n);
                }
                return Outcome::Consumed;
            }
            KeyCode::Esc => {
                if !self.list.filter().is_empty() || self.global_search {
                    self.load_section(self.active_section);
                    return Outcome::Consumed;
                }
                return Outcome::Done(hayato_ui::app::exit::ESCAPE);
            }
            _ => {}
        }

        // Typing any filter character (even from the left rail) enters global search across all 54 settings.
        if !ctrl && !alt {
            match key.code {
                KeyCode::Char(' ') if self.list.filter().is_empty() && !self.focus_rail => {
                    return self.activate_selected();
                }
                KeyCode::Char(c) if !(self.focus_rail && matches!(c, 'j' | 'k')) => {
                    let mut next = self.list.filter().to_string();
                    next.push(c);
                    self.focus_rail = false;
                    self.banner = None;
                    self.enter_global_search(&next);
                    return Outcome::Consumed;
                }
                KeyCode::Backspace if !self.list.filter().is_empty() => {
                    let mut next = self.list.filter().to_string();
                    next.pop();
                    self.focus_rail = false;
                    self.banner = None;
                    if next.is_empty() {
                        self.load_section(self.active_section);
                    } else {
                        self.enter_global_search(&next);
                    }
                    return Outcome::Consumed;
                }
                _ => {}
            }
        }

        if self.focus_rail {
            match key.code {
                KeyCode::Up => {
                    self.load_section(self.active_section.saturating_sub(1));
                    return Outcome::Consumed;
                }
                KeyCode::Char('k') if !ctrl && !alt => {
                    self.load_section(self.active_section.saturating_sub(1));
                    return Outcome::Consumed;
                }
                KeyCode::Char('p' | 'P') if ctrl && !alt => {
                    self.load_section(self.active_section.saturating_sub(1));
                    return Outcome::Consumed;
                }
                KeyCode::Down => {
                    self.load_section((self.active_section + 1).min(n - 1));
                    return Outcome::Consumed;
                }
                KeyCode::Char('j') if !ctrl && !alt => {
                    self.load_section((self.active_section + 1).min(n - 1));
                    return Outcome::Consumed;
                }
                KeyCode::Char('n' | 'N') if ctrl && !alt => {
                    self.load_section((self.active_section + 1).min(n - 1));
                    return Outcome::Consumed;
                }
                KeyCode::Home => {
                    self.load_section(0);
                    return Outcome::Consumed;
                }
                KeyCode::End => {
                    self.load_section(n - 1);
                    return Outcome::Consumed;
                }
                KeyCode::Enter => {
                    self.focus_rail = false;
                    self.sync_keybar();
                    return Outcome::Consumed;
                }
                _ => return Outcome::Continue,
            }
        }

        if key.code == KeyCode::Enter {
            return self.activate_selected();
        }

        let rows_height = self.rows_height.get();
        match self.list.handle(key, rows_height, design) {
            ListAction::Activated(_) => self.activate_selected(),
            ListAction::Moved | ListAction::Ignored => Outcome::Continue,
        }
    }

    fn hit(&self, area: Rect, x: u16, y: u16, design: &Design) -> Option<usize> {
        let hits = self.section_hits.borrow();
        for (idx, r) in hits.iter() {
            if x >= r.x && x < r.right() && y >= r.y && y < r.bottom() {
                return Some(HIT_SECTION_BASE + *idx);
            }
        }
        let (left, right) = Self::split_panes(area);
        let (_, _, rows) = match right {
            Some(r) => Self::right_layout(r, false),
            None => Self::right_layout(left, true),
        };
        self.list.hit_row(rows, x, y, design)
    }

    fn click(&mut self, row: Option<usize>) -> Outcome {
        let Some(r) = row else {
            return Outcome::Continue;
        };
        if r >= HIT_SECTION_BASE {
            let idx = r - HIT_SECTION_BASE;
            if idx < Section::ALL.len() {
                self.load_section(idx);
                self.focus_rail = false;
                self.sync_keybar();
            }
            return Outcome::Consumed;
        }
        self.focus_rail = false;
        self.sync_keybar();
        self.list.set_cursor(r);
        self.activate_selected()
    }

    fn keybar(&self) -> Option<&[KeyHint]> {
        Some(&self.keybar)
    }

    fn header(&self) -> Option<&Header> {
        Some(&self.header)
    }

    fn phase(&self) -> Option<&'static str> {
        if self.global_search {
            Some("search")
        } else {
            Some(Section::ALL[self.active_section].key())
        }
    }
}

/// `hayato menu settings` (`hayato-settings`): Master-Detail Settings Control Center.
pub fn menu(
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    design: &Design,
) -> Result<i32, crate::Failure> {
    menu_with_args(&[], terminal, design)
}

pub fn menu_with_args(
    args: &[String],
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    design: &Design,
) -> Result<i32, crate::Failure> {
    if args.iter().any(|a| a == "--idle") {
        let _ = run_idle_picker(terminal, design, "Enter applies \u{00b7} Escape closes")?;
        return Ok(0);
    }
    if let Some(said) = missing(NEEDED) {
        return Err(crate::Failure::new(
            "Settings",
            format!("{said} (network, bluetooth, sway, iw)"),
        ));
    }

    let mut banner: Option<String> = None;
    let mut resume = SettingsResume::default();
    if let Some(raw_key) = args
        .windows(2)
        .find(|w| w[0] == "--row")
        .map(|w| w[1].as_str())
    {
        let row_key = match raw_key {
            "mixer" => "audio",
            "input-layout" => "layout",
            other => other,
        };
        if let Some(idx) = Section::ALL
            .iter()
            .position(|section| section_keys(*section).contains(&row_key))
        {
            resume.section_idx = idx;
        }
        resume.selected_key = Some(row_key.to_string());
    } else if let Some(sec_key) = args
        .windows(2)
        .find(|w| w[0] == "--section")
        .map(|w| w[1].as_str())
        && let Some(idx) = Section::ALL.iter().position(|s| s.key() == sec_key)
    {
        resume.section_idx = idx;
    }

    loop {
        let mut screen = SettingsScreen::with_resume(resume.clone(), banner.take());
        let code = crate::run_screen(terminal, design, "Settings", &mut screen)?;
        resume = SettingsResume {
            section_idx: screen.active_section_index(),
            selected_key: screen.current_selected_key(),
            filter: screen.list.filter().to_string(),
            focus_rail: screen.focus_rail,
        };
        if code != 0 {
            return Ok(code);
        }

        let Some(key) = screen.selected_key.take() else {
            return Ok(1);
        };
        resume.selected_key = Some(key.clone());

        match dispatch_key(&key, terminal, design)? {
            KeyOutcome::Continue(msg) => banner = msg,
            KeyOutcome::Exit(code) => return Ok(code),
        }
    }
}

enum KeyOutcome {
    Continue(Option<String>),
    Exit(i32),
}

/// Run a single Settings sub-dialog (e.g. `"password"`, `"locale"`, `"touchpad"`,
/// `"default-apps"`, `"notify"`, `"idle"`) in the current terminal and return
/// its status banner if any. Used by the Personal Setup Assistant so it never
/// duplicates Settings dialogs.
pub(crate) fn run_key(
    key: &str,
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    design: &Design,
) -> Result<Option<String>, crate::Failure> {
    match dispatch_key(key, terminal, design)? {
        KeyOutcome::Continue(msg) => Ok(msg),
        KeyOutcome::Exit(_) => Ok(None),
    }
}

fn dispatch_key(
    key: &str,
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    design: &Design,
) -> Result<KeyOutcome, crate::Failure> {
    let mut banner: Option<String> = None;
    match key {
        "setup" => {
            let _ = super::setup::menu(&[], terminal, design)?;
        }
        "wifi-radio" => {
            let on = wifi_on();
            let action = if on { "off" } else { "on" };
            // NetworkManager's polkit policy allows the active session.
            if checked(&["nmcli", "radio", "wifi", action]).is_err() {
                banner = Some(format!("Could not turn Wi-Fi radio {action}"));
            } else {
                banner = Some(format!("Wi-Fi radio turned {action}"));
            }
        }
        "bt-radio" => {
            let on = bt_on();
            let action = if on { "off" } else { "on" };
            if checked(&["bluetoothctl", "power", action]).is_err() {
                banner = Some(format!("Could not power Bluetooth controller {action}"));
            } else {
                super::bluetooth::signal_bar();
                banner = Some(format!("Bluetooth controller powered {action}"));
            }
        }
        "wifi" => {
            let _ = super::net::menu(terminal, design)?;
        }
        "portal" => match super::portal::open() {
            Ok(url) => banner = Some(format!("Opened the sign-in page: {url}")),
            Err(reason) => banner = Some(reason),
        },
        "bt" => {
            let _ = super::bluetooth::menu(terminal, design)?;
        }
        "dns" => {
            let _ = super::dns::menu(terminal, design)?;
        }
        "night" => {
            use super::night_light::Mode;
            let current = super::night_light::read();
            let choices = [
                (Mode::Off, 4000, "Off", "no warm tint"),
                (Mode::Auto, 3500, "Sunset · 3500 K", "warmer after dark"),
                (Mode::Auto, 4000, "Sunset · 4000 K", "default warmth"),
                (Mode::Auto, 4500, "Sunset · 4500 K", "milder after dark"),
                (Mode::Warm, 3500, "Warm now · 3500 K", "always warm"),
                (Mode::Warm, 4000, "Warm now · 4000 K", "always warm"),
                (Mode::Warm, 4500, "Warm now · 4500 K", "always mild"),
            ];
            let rows: Vec<hayato_ui::Row> = choices
                .iter()
                .map(|(mode, warmth, label, detail)| {
                    let state = if current == (*mode, *warmth) {
                        "current"
                    } else {
                        detail
                    };
                    row((*label).to_string(), state.to_string(), Glyph::Moon)
                })
                .collect();
            let keys: Vec<String> = choices
                .iter()
                .map(|(mode, warmth, _, _)| format!("{}:{warmth}", mode.as_str()))
                .collect();
            let mut night_picker = Picker::new(
                "Night light",
                vec![Question::choose(
                    "Night light",
                    "Enter applies · Escape returns to Settings",
                    rows,
                    keys,
                )],
            );
            let code = crate::run_screen(terminal, design, "Night light", &mut night_picker)?;
            if code == 0
                && let Some(answer) = night_picker.answers().first()
                && let Some((mode, warmth)) = answer.split_once(':')
                && let Some(mode) = Mode::parse(mode)
                && let Ok(warmth) = warmth.parse::<u16>()
            {
                if let Err(error) = super::night_light::write(mode, warmth) {
                    banner = Some(format!("Could not write night-light.conf: {error}"));
                } else if let Err(error) = super::night_light::apply() {
                    banner = Some(format!("Saved, but {error}"));
                } else {
                    banner = Some(format!("Night light: {}", super::night_light::status()));
                }
            }
        }
        "dnd" => {
            let path = dnd_path();
            if path.exists() {
                let _ = std::fs::remove_file(&path);
                banner = Some("Do not disturb: off (notifications allowed)".to_string());
            } else {
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(&path, "1\n");
                banner = Some("Do not disturb: on".to_string());
            }
        }
        "notify" => {
            let mut note = "Enter opens · Escape returns to Settings".to_string();
            loop {
                let config = super::notify_settings::read();
                let timeout = if config.default_timeout == 0 {
                    "never".to_string()
                } else {
                    format!("{}s", config.default_timeout / 1000)
                };
                let rows = vec![
                    row(
                        "Notification history",
                        "copy or clear past cards",
                        Glyph::Bell,
                    ),
                    row("Default timeout", timeout, Glyph::Clock),
                    row(
                        "Max visible",
                        format!("{} cards", config.max_visible),
                        Glyph::Bell,
                    ),
                    row(
                        "Card width",
                        format!("{} px", config.card_width as u32),
                        Glyph::Display,
                    ),
                    row(
                        "History limit",
                        format!("{} entries", config.history_limit),
                        Glyph::Trash,
                    ),
                    row("Clear notification history", "asks first", Glyph::Trash),
                    row("Back", "Settings sections", Glyph::ArrowLeft),
                ];
                let keys = [
                    "history",
                    "timeout",
                    "visible",
                    "width",
                    "history-limit",
                    "clear",
                    "back",
                ];
                let mut picker = Picker::new(
                    "Notifications",
                    vec![Question::choose(
                        "Notifications",
                        note.clone(),
                        rows,
                        keys.iter().map(|key| (*key).to_string()).collect(),
                    )],
                );
                let code = crate::run_screen(terminal, design, "Notifications", &mut picker)?;
                if code != 0 {
                    break;
                }
                let Some(key) = picker.answers().first().cloned() else {
                    break;
                };
                if key == "back" {
                    break;
                }
                match key.as_str() {
                    "history" => {
                        let _ = super::notify::menu(terminal, design)?;
                    }
                    "timeout" => {
                        let choices = [
                            (3000u64, "3 seconds"),
                            (5000, "5 seconds"),
                            (10000, "10 seconds"),
                            (0, "Never"),
                        ];
                        let rows: Vec<hayato_ui::Row> = choices
                            .iter()
                            .map(|(value, label)| {
                                row(
                                    (*label).to_string(),
                                    if config.default_timeout == *value {
                                        "current"
                                    } else {
                                        ""
                                    },
                                    Glyph::Clock,
                                )
                            })
                            .collect();
                        let keys: Vec<String> =
                            choices.iter().map(|(value, _)| value.to_string()).collect();
                        let mut picker = Picker::new(
                            "Default timeout",
                            vec![Question::choose(
                                "Default timeout",
                                "Enter applies · Escape returns",
                                rows,
                                keys,
                            )],
                        );
                        let code =
                            crate::run_screen(terminal, design, "Default timeout", &mut picker)?;
                        if code == 0
                            && let Some(value) = picker.answers().first()
                            && let Ok(value) = value.parse::<u64>()
                        {
                            let mut next = config;
                            next.default_timeout = value;
                            match save_notify(next) {
                                Ok(message) => note = message,
                                Err(error) => note = error,
                            }
                        }
                    }
                    "visible" => {
                        let choices = [1usize, 3, 5];
                        let rows: Vec<hayato_ui::Row> = choices
                            .iter()
                            .map(|value| {
                                row(
                                    format!("{value} card{}", if *value == 1 { "" } else { "s" }),
                                    if config.max_visible == *value {
                                        "current"
                                    } else {
                                        ""
                                    },
                                    Glyph::Bell,
                                )
                            })
                            .collect();
                        let keys: Vec<String> =
                            choices.iter().map(|value| value.to_string()).collect();
                        let mut picker = Picker::new(
                            "Max visible",
                            vec![Question::choose(
                                "Max visible",
                                "Enter applies · Escape returns",
                                rows,
                                keys,
                            )],
                        );
                        let code = crate::run_screen(terminal, design, "Max visible", &mut picker)?;
                        if code == 0
                            && let Some(value) = picker.answers().first()
                            && let Ok(value) = value.parse::<usize>()
                        {
                            let mut next = config;
                            next.max_visible = value;
                            match save_notify(next) {
                                Ok(message) => note = message,
                                Err(error) => note = error,
                            }
                        }
                    }
                    "width" => {
                        let choices = [300u32, 340, 400];
                        let rows: Vec<hayato_ui::Row> = choices
                            .iter()
                            .map(|value| {
                                row(
                                    format!("{value} px"),
                                    if config.card_width as u32 == *value {
                                        "current"
                                    } else {
                                        ""
                                    },
                                    Glyph::Display,
                                )
                            })
                            .collect();
                        let keys: Vec<String> =
                            choices.iter().map(|value| value.to_string()).collect();
                        let mut picker = Picker::new(
                            "Card width",
                            vec![Question::choose(
                                "Card width",
                                "Enter applies · Escape returns",
                                rows,
                                keys,
                            )],
                        );
                        let code = crate::run_screen(terminal, design, "Card width", &mut picker)?;
                        if code == 0
                            && let Some(value) = picker.answers().first()
                            && let Ok(value) = value.parse::<u32>()
                        {
                            let mut next = config;
                            next.card_width = value as f32;
                            match save_notify(next) {
                                Ok(message) => note = message,
                                Err(error) => note = error,
                            }
                        }
                    }
                    "history-limit" => {
                        let choices = [100usize, 200, 500];
                        let rows: Vec<hayato_ui::Row> = choices
                            .iter()
                            .map(|value| {
                                row(
                                    format!("{value} entries"),
                                    if config.history_limit == *value {
                                        "current"
                                    } else {
                                        ""
                                    },
                                    Glyph::Trash,
                                )
                            })
                            .collect();
                        let keys: Vec<String> =
                            choices.iter().map(|value| value.to_string()).collect();
                        let mut picker = Picker::new(
                            "History limit",
                            vec![Question::choose(
                                "History limit",
                                "Enter applies · Escape returns",
                                rows,
                                keys,
                            )],
                        );
                        let code =
                            crate::run_screen(terminal, design, "History limit", &mut picker)?;
                        if code == 0
                            && let Some(value) = picker.answers().first()
                            && let Ok(value) = value.parse::<usize>()
                        {
                            let mut next = config;
                            next.history_limit = value;
                            match save_notify(next) {
                                Ok(message) => note = message,
                                Err(error) => note = error,
                            }
                        }
                    }
                    "clear" => {
                        let mut picker = Picker::new(
                            "Clear notification history",
                            vec![Question::ask(
                                "Clear notification history?",
                                "This removes the stored cards; current cards stay on screen",
                                "clear the history",
                                "Clear",
                                "yes",
                            )],
                        );
                        let code = crate::run_screen(
                            terminal,
                            design,
                            "Clear notification history",
                            &mut picker,
                        )?;
                        if code == 0 && picker.answers().first().map(String::as_str) == Some("yes")
                        {
                            match super::notify::clear_history() {
                                Ok(()) => note = "Notification history cleared".to_string(),
                                Err(error) => note = format!("Could not clear history: {error}"),
                            }
                        }
                    }
                    _ => {}
                }
            }
            banner = Some(note);
        }
        "vnc" => {
            let _ = super::vnc::menu(terminal, design)?;
        }
        "ssh" => {
            let _ = super::ssh::menu(terminal, design)?;
        }
        "tz" => {
            let _ = super::tz::menu(terminal, design)?;
        }
        "locale" => {
            let current = super::locale::current();
            let locales = super::locale::list();
            if locales.is_empty() {
                banner = Some("No locales are available (localectl list-locales is empty)".into());
            } else {
                let rows: Vec<hayato_ui::Row> = locales
                    .iter()
                    .map(|locale| {
                        row(
                            locale.clone(),
                            if *locale == current { "current" } else { "" },
                            Glyph::Globe,
                        )
                    })
                    .collect();
                let mut picker = Picker::new(
                    "Language & region",
                    vec![Question::choose(
                        "Language & region",
                        format!("Current: {current} · Enter sets · Escape returns"),
                        rows,
                        locales.clone(),
                    )],
                );
                let code = crate::run_screen(terminal, design, "Language & region", &mut picker)?;
                if code == 0
                    && let Some(locale) = picker.answers().first()
                {
                    match super::locale::set_task(locale) {
                        Ok(mut view) => {
                            let _ = crate::run_screen(
                                terminal,
                                design,
                                "Language & region",
                                &mut view,
                            )?;
                            if view.task().state == hayato_ui::TaskState::Done {
                                banner = Some(format!(
                                    "Language & region: {locale} (log out and back in)"
                                ));
                            } else if let Some(msg) = view.task().result.clone() {
                                banner = Some(msg);
                            }
                        }
                        Err(error) => banner = Some(format!("Could not set locale: {error}")),
                    }
                }
            }
        }
        "hostname" => {
            let current = super::hostname::current();
            let mut picker = Picker::new(
                "Hostname",
                vec![Question::input(
                    "Hostname",
                    format!("Current: {current} · letters, numbers and hyphens"),
                    "my-chromebook",
                    false,
                )],
            );
            let code = crate::run_screen(terminal, design, "Hostname", &mut picker)?;
            if code == 0
                && let Some(name) = picker.answers().first()
            {
                match super::hostname::set(name) {
                    Ok(()) => banner = Some(format!("Hostname: {name}")),
                    Err(error) => banner = Some(format!("Could not set hostname: {error}")),
                }
            }
        }
        "default-apps" => {
            let rows: Vec<hayato_ui::Row> = super::default_apps::CATEGORIES
                .iter()
                .map(|category| {
                    let current = super::default_apps::current(category)
                        .map(|id| super::default_apps::desktop_name(&id))
                        .unwrap_or_else(|| "not set".to_string());
                    row(category.label, current, Glyph::Desktop)
                })
                .collect();
            let keys: Vec<String> = super::default_apps::CATEGORIES
                .iter()
                .map(|category| category.key.to_string())
                .collect();
            let mut picker = Picker::new(
                "Default apps",
                vec![Question::choose(
                    "Default apps",
                    "Enter opens a category · Escape returns to Settings",
                    rows,
                    keys,
                )],
            );
            let code = crate::run_screen(terminal, design, "Default apps", &mut picker)?;
            if code == 0
                && let Some(key) = picker.answers().first()
                && let Some(category) = super::default_apps::category(key)
            {
                let ids = super::default_apps::candidates(category);
                if ids.is_empty() {
                    banner = Some(format!(
                        "No applications are registered for {}",
                        category.label
                    ));
                } else {
                    let current = super::default_apps::current(category);
                    let rows: Vec<hayato_ui::Row> = ids
                        .iter()
                        .map(|id| {
                            row(
                                super::default_apps::desktop_name(id),
                                if current.as_deref() == Some(id.as_str()) {
                                    "current"
                                } else {
                                    ""
                                },
                                Glyph::Desktop,
                            )
                        })
                        .collect();
                    let mut picker = Picker::new(
                        category.label,
                        vec![Question::choose(
                            category.label,
                            "Enter sets the default · Escape returns",
                            rows,
                            ids.clone(),
                        )],
                    );
                    let code = crate::run_screen(terminal, design, category.label, &mut picker)?;
                    if code == 0
                        && let Some(id) = picker.answers().first()
                    {
                        match super::default_apps::set(category, id) {
                            Ok(()) => {
                                banner = Some(format!(
                                    "{}: {}",
                                    category.label,
                                    super::default_apps::desktop_name(id)
                                ));
                            }
                            Err(error) => {
                                banner = Some(format!("Could not set default: {error}"));
                            }
                        }
                    }
                }
            }
        }
        "password" => {
            let mut picker = Picker::new(
                "Change password",
                vec![
                    Question::input(
                        "New password",
                        "at least one character · Escape returns",
                        "new password",
                        true,
                    ),
                    Question::input(
                        "Confirm password",
                        "type it again",
                        "confirm password",
                        true,
                    ),
                ],
            );
            let code = crate::run_screen(terminal, design, "Change password", &mut picker)?;
            if code == 0
                && let [password, confirm] = picker.answers().as_slice()
            {
                match validate_password(password, confirm) {
                    Err(error) => banner = Some(error.to_string()),
                    Ok(()) => match change_password(password) {
                        Ok(()) => banner = Some("Password changed".to_string()),
                        Err(error) => banner = Some(format!("Could not change password: {error}")),
                    },
                }
            }
        }
        "clipboard" => {
            let mut note = "Enter acts · Escape returns to Settings".to_string();
            loop {
                let enabled = clipboard_enabled();
                let rows = vec![
                    row(
                        "Keep clipboard history",
                        if enabled { "on" } else { "off" },
                        Glyph::Clipboard,
                    ),
                    row(
                        "Open clipboard history",
                        clipboard_status(),
                        Glyph::Clipboard,
                    ),
                    row("Clear clipboard history", "asks first", Glyph::Trash),
                    row("Back", "Settings sections", Glyph::ArrowLeft),
                ];
                let keys = ["toggle", "history", "clear", "back"];
                let mut picker = Picker::new(
                    "Clipboard history",
                    vec![Question::choose(
                        "Clipboard history",
                        note.clone(),
                        rows,
                        keys.iter().map(|key| (*key).to_string()).collect(),
                    )],
                );
                let code = crate::run_screen(terminal, design, "Clipboard history", &mut picker)?;
                if code != 0 {
                    break;
                }
                let Some(key) = picker.answers().first().cloned() else {
                    break;
                };
                match key.as_str() {
                    "back" => break,
                    "toggle" => {
                        let next = !enabled;
                        if let Err(error) = set_clipboard_enabled(next) {
                            note = format!("Could not save clipboard.conf: {error}");
                        } else {
                            let _ = out(&[&bin_script("hayato-clipboard"), "restart"]);
                            note =
                                format!("Clipboard history: {}", if next { "on" } else { "off" });
                        }
                    }
                    "history" => {
                        let _ = super::clip::menu(terminal, design)?;
                    }
                    "clear" => {
                        let mut picker = Picker::new(
                            "Clear clipboard history",
                            vec![Question::ask(
                                "Clear clipboard history?",
                                "This removes the stored entries; the current selection stays",
                                "wipe the history",
                                "Clear",
                                "yes",
                            )],
                        );
                        let code = crate::run_screen(
                            terminal,
                            design,
                            "Clear clipboard history",
                            &mut picker,
                        )?;
                        if code == 0 && picker.answers().first().map(String::as_str) == Some("yes")
                        {
                            match checked(&["cliphist", "wipe"]) {
                                Ok(_) => note = "Clipboard history cleared".to_string(),
                                Err(error) => {
                                    note = format!("Could not clear clipboard history: {error}");
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            banner = Some(note);
        }
        "touchpad" => {
            let mut note = "Enter toggles or opens speed · Escape returns to Settings".to_string();
            loop {
                let settings = super::touchpad::read();
                let rows = vec![
                    row(
                        "Tap to click",
                        if settings.tap { "on" } else { "off" },
                        Glyph::Mouse,
                    ),
                    row(
                        "Natural scrolling",
                        if settings.natural_scroll { "on" } else { "off" },
                        Glyph::Mouse,
                    ),
                    row(
                        "Disable while typing",
                        if settings.dwt { "on" } else { "off" },
                        Glyph::Mouse,
                    ),
                    row("Pointer speed", settings.speed_label(), Glyph::Mouse),
                    row("Back", "Settings sections", Glyph::ArrowLeft),
                ];
                let keys = ["tap", "natural", "dwt", "speed", "back"];
                let mut pad_picker = Picker::new(
                    "Touchpad",
                    vec![Question::choose(
                        "Touchpad",
                        note.clone(),
                        rows,
                        keys.iter().map(|key| (*key).to_string()).collect(),
                    )],
                );
                let code = crate::run_screen(terminal, design, "Touchpad", &mut pad_picker)?;
                if code != 0 {
                    break;
                }
                let Some(key) = pad_picker.answers().first().cloned() else {
                    break;
                };
                if key == "back" {
                    break;
                }
                let mut next = settings;
                match key.as_str() {
                    "tap" => next.tap = !next.tap,
                    "natural" => next.natural_scroll = !next.natural_scroll,
                    "dwt" => next.dwt = !next.dwt,
                    "speed" => {
                        let speeds = [
                            (-0.3f32, "Slow", "less pointer movement"),
                            (0.0, "Normal", "libinput default"),
                            (0.3, "Fast", "more pointer movement"),
                        ];
                        let s_rows: Vec<hayato_ui::Row> = speeds
                            .iter()
                            .map(|(_, label, detail)| {
                                row((*label).to_string(), (*detail).to_string(), Glyph::Mouse)
                            })
                            .collect();
                        let s_keys: Vec<String> = speeds
                            .iter()
                            .map(|(value, _, _)| format!("{value}"))
                            .collect();
                        let mut speed_picker = Picker::new(
                            "Pointer speed",
                            vec![Question::choose(
                                "Pointer speed",
                                "Enter applies · Escape returns to Touchpad",
                                s_rows,
                                s_keys,
                            )],
                        );
                        let s_code = crate::run_screen(
                            terminal,
                            design,
                            "Pointer speed",
                            &mut speed_picker,
                        )?;
                        if s_code == 0
                            && let Some(value) = speed_picker.answers().first()
                            && let Ok(value) = value.parse::<f32>()
                        {
                            next.accel = value;
                        } else {
                            continue;
                        }
                    }
                    _ => continue,
                }
                if let Err(error) = super::touchpad::write(next) {
                    note = format!("Could not write touchpad.conf: {error}");
                } else if let Err(error) = super::touchpad::apply(next) {
                    note = format!("Saved, but {error}");
                } else {
                    note = format!("Touchpad: {}", super::touchpad::status());
                }
            }
            banner = Some(note);
        }
        "rotation" => {
            let cur = rotation_name();
            let choices = [
                ("normal", "Normal", "landscape (default)"),
                ("90", "90° clockwise", "portrait"),
                ("180", "180°", "inverted landscape"),
                ("270", "270° clockwise", "portrait"),
            ];
            let r_rows: Vec<hayato_ui::Row> = choices
                .iter()
                .map(|(k, l, d)| {
                    let detail = if *k == cur { "current" } else { *d };
                    row((*l).to_string(), detail.to_string(), Glyph::Rotate)
                })
                .collect();
            let r_keys: Vec<String> = choices.iter().map(|(k, _, _)| (*k).to_string()).collect();
            let mut r_picker = Picker::new(
                "Rotation",
                vec![Question::choose(
                    "Rotation",
                    "Enter applies \u{00b7} Escape returns to Settings",
                    r_rows,
                    r_keys,
                )],
            );
            let r_code = crate::run_screen(terminal, design, "Rotation", &mut r_picker)?;
            if r_code == 0
                && let Some(rot) = r_picker.answers().first()
            {
                let out_name = focused_output();
                let _ = out(&["swaymsg", "output", &out_name, "transform", rot]);
                banner = Some(format!("Rotation: {out_name} \u{2192} {rot}"));
            }
        }
        "display" => {
            let _ = super::display::menu(terminal, design)?;
        }
        "workspaces" => {
            if let Some(message) = super::workspaces::choose(terminal, design)? {
                banner = Some(message);
            }
        }
        "theme" => {
            let _ = super::theme_picker::menu(terminal, design)?;
        }
        "wallpaper" => {
            if let Some(message) = super::appearance::pick_wallpaper(terminal, design)? {
                banner = Some(message);
            }
        }
        "wallpaper-next" => match super::appearance::cycle_wallpaper() {
            Ok(message) => banner = Some(message),
            Err(reason) => banner = Some(reason),
        },
        "wallpaper-theme" => match super::appearance::clear_custom_wallpaper() {
            Ok(message) => banner = Some(message),
            Err(reason) => banner = Some(reason),
        },
        "bar-position" => match super::appearance::toggle_bar_position() {
            Ok(message) => banner = Some(message),
            Err(reason) => banner = Some(reason),
        },
        "bar-density" => match super::appearance::toggle_bar_density() {
            Ok(message) => banner = Some(message),
            Err(reason) => banner = Some(reason),
        },
        "bar-modules" => match super::appearance::toggle_bar_modules() {
            Ok(message) => banner = Some(message),
            Err(reason) => banner = Some(reason),
        },
        "corners" => match super::appearance::cycle_corners() {
            Ok(message) => banner = Some(message),
            Err(reason) => banner = Some(reason),
        },
        "shadows" => match super::appearance::toggle_shadows() {
            Ok(message) => banner = Some(message),
            Err(reason) => banner = Some(reason),
        },
        "blur" => match super::appearance::cycle_blur() {
            Ok(message) => banner = Some(message),
            Err(reason) => banner = Some(reason),
        },
        "animations" => match super::appearance::cycle_animations() {
            Ok(message) => banner = Some(message),
            Err(reason) => banner = Some(reason),
        },
        "greeter" => {
            let _ = crate::greeter::settings::menu(terminal, design)?;
        }
        "automount" => {
            let conf = automount_conf();
            let (value, word) = if automount_on() {
                ("no", "off \u{00b7} Places mounts a stick when you pick it")
            } else {
                ("yes", "on \u{00b7} a plugged USB drive mounts itself")
            };
            let part = conf.with_extension("part");
            let conf_display = conf.display().to_string();
            if std::fs::create_dir_all(conf.parent().unwrap()).is_ok()
                && std::fs::write(&part, format!("enabled={value}\n")).is_ok()
                && std::fs::rename(&part, &conf).is_ok()
            {
                banner = Some(format!("Auto-mount USB drives: {word}"));
            } else {
                let _ = std::fs::remove_file(&part);
                banner = Some(format!("Could not write {conf_display}"));
            }
        }
        "software" => {
            let _ = super::software::menu_with_args(&[], terminal, design)?;
        }
        "updates" => {
            let _ = super::software::menu_with_args(
                &["--tab".to_string(), "updates".to_string()],
                terminal,
                design,
            )?;
        }
        "clean" => {
            let _ = super::software::menu_with_args(
                &["--tab".to_string(), "cleanup".to_string()],
                terminal,
                design,
            )?;
        }
        "tablet" => {
            let _ = out(&[&bin_script("tablet-mode"), "toggle"]);
            banner = Some(format!("Tablet mode: {}", tablet_mode_detail()));
        }
        "onscreen-keyboard" => {
            if onscreen_keyboard_running() {
                banner = Some("The on-screen keyboard is already up".to_string());
            } else {
                super::spawn_detached_argv("wvkbd-mobintl", &[]);
                banner = Some("On-screen keyboard: shown at the bottom".to_string());
            }
        }
        "tablet-calibrate" => {
            let _ = out(&[&bin_script("tablet-mode"), "calibrate"]);
            banner = Some("Calibrated rotation sensor".to_string());
        }
        "layout" => {
            let _ = super::layout::menu(terminal, design)?;
        }
        "controller" => {
            let _ = super::pad::menu(terminal, design)?;
        }
        "translate" => {
            let _ = super::translate::menu(&["config".to_string()], terminal, design)?;
        }
        "reduced-motion" => {
            let on = !reduced_motion_on();
            if let Err(error) = set_reduced_motion(on) {
                banner = Some(format!("Could not save reduced motion: {error}"));
            } else {
                banner = Some(format!(
                    "Reduced motion: {} (new windows)",
                    if on { "on" } else { "off" }
                ));
            }
        }
        "audio" => {
            let _ = super::audio::menu(terminal, design)?;
        }
        "mixer" => {
            let _ = super::audio::menu(terminal, design)?;
        }
        "media" => {
            let _ = super::media::menu(terminal, design)?;
        }
        "idle" => {
            banner = run_idle_picker(
                terminal,
                design,
                "Enter applies \u{00b7} Escape returns to Settings",
            )?;
        }
        "power" => {
            super::spawn_detached_argv("hayato", &["menu", "power"]);
            return Ok(KeyOutcome::Exit(0));
        }
        "power-profile" => {
            if !have("powerprofilesctl") {
                banner = Some("Install power-profiles-daemon to switch power profiles".to_string());
            } else {
                let cur = power_profile_detail();
                let next = match cur.as_str() {
                    "power-saver" => "balanced",
                    "balanced" => "performance",
                    _ => "power-saver",
                };
                match checked(&["powerprofilesctl", "set", next]) {
                    Ok(_) => banner = Some(format!("Power profile: {next}")),
                    Err(e) => banner = Some(format!("Could not set power profile: {e}")),
                }
            }
        }
        "battery-limit" => {
            if let Some(path) = battery_limit_path() {
                let cur = std::fs::read_to_string(&path)
                    .ok()
                    .and_then(|s| s.trim().parse::<u8>().ok())
                    .unwrap_or(100);
                let next = if cur <= 85 { "100" } else { "80" };
                let p = path.to_string_lossy().to_string();
                let req = PrivRequest::new(
                    "Settings",
                    format!("Set the battery charge limit to {next}%"),
                    "The charge limit is a firmware setting, shared by every user.",
                )
                .run(format!("write {next} to {p}"));
                let argv: [&str; 6] =
                    ["sh", "-c", "printf '%s\\n' \"$1\" > \"$2\"", "sh", next, &p];
                match gated(&req, &argv) {
                    Ok(_) => banner = Some(format!("Battery charge limit set to {next}%")),
                    Err(e) => banner = Some(format!("Could not set charge limit: {e}")),
                }
            } else {
                banner =
                    Some("Battery charge threshold is not exposed by this hardware".to_string());
            }
        }
        "vpn" => {
            let _ = super::vpn::menu(terminal, design)?;
        }
        "firewall" => match firewall_enabled() {
            Some(enabled) => {
                let (req, title, step, cmd, ok_msg) = if enabled {
                    (
                        firewall_request("Turn off the firewall", "ufw disable"),
                        "Disable firewall",
                        "Disable UFW firewall",
                        vec!["sudo".into(), "-n".into(), "ufw".into(), "disable".into()],
                        "Firewall (UFW) disabled",
                    )
                } else {
                    (
                        firewall_request("Turn on the firewall", "ufw --force enable"),
                        "Enable firewall",
                        "Enable UFW firewall",
                        vec![
                            "sudo".into(),
                            "-n".into(),
                            "ufw".into(),
                            "--force".into(),
                            "enable".into(),
                        ],
                        "Firewall (UFW) enabled",
                    )
                };
                match super::privileged::start_task(
                    &req,
                    "firewall",
                    title,
                    vec![step.to_string()],
                    false,
                    vec![cmd],
                ) {
                    Ok(mut view) => {
                        let _ = crate::run_screen(terminal, design, "Firewall", &mut view)?;
                        if view.task().state == hayato_ui::TaskState::Done {
                            banner = Some(ok_msg.to_string());
                        } else if let Some(msg) = view.task().result.clone() {
                            banner = Some(msg);
                        }
                    }
                    Err(e) => banner = Some(format!("Could not update firewall: {e}")),
                }
            }
            None => {
                banner = Some("Install ufw to manage the firewall".to_string());
            }
        },
        _ => {}
    }
    Ok(KeyOutcome::Continue(banner))
}

fn run_idle_picker(
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    design: &Design,
    hint: &str,
) -> Result<Option<String>, crate::Failure> {
    let current = super::idle::read();
    let presets = super::idle::presets();
    let rows: Vec<hayato_ui::Row> = presets
        .iter()
        .map(|(screen_off, lock, dpms, label, detail)| {
            let state = if current == (*screen_off, *lock, *dpms) {
                "current"
            } else {
                detail
            };
            row((*label).to_string(), state.to_string(), Glyph::Clock)
        })
        .collect();
    let keys: Vec<String> = presets
        .iter()
        .map(|(screen_off, lock, dpms, _, _)| format!("{screen_off}:{lock}:{dpms}"))
        .collect();
    let mut idle_picker = Picker::new(
        "Idle & lock",
        vec![Question::choose("Idle & lock", hint, rows, keys)],
    );
    let code = crate::run_screen(terminal, design, "Idle & lock", &mut idle_picker)?;
    let mut banner = None;
    if code == 0
        && let Some(answer) = idle_picker.answers().first()
    {
        let parts: Vec<u64> = answer
            .split(':')
            .filter_map(|part| part.parse::<u64>().ok())
            .collect();
        if let [screen_off, lock, dpms] = parts.as_slice() {
            if let Err(error) = super::idle::write(*screen_off, *lock, *dpms) {
                banner = Some(format!("Could not write idle.conf: {error}"));
            } else if let Err(error) = super::idle::restart() {
                banner = Some(format!("Saved, but {error}"));
            } else {
                super::appearance::sync_idle_tooltip(*screen_off, *lock, *dpms);
                banner = Some(format!("Idle & lock: {}", super::idle::status()));
            }
        }
    }
    Ok(banner)
}

fn save_notify(config: super::notify_settings::Config) -> Result<String, String> {
    super::notify_settings::write(config)
        .map_err(|error| format!("could not write notify.conf: {error}"))?;
    super::notify_settings::restart()?;
    Ok(format!(
        "Notifications restarted (cards cleared): {}",
        super::notify_settings::status()
    ))
}

/// The shared admin card's request for a firewall switch.
fn firewall_request(action: &str, runs: &str) -> PrivRequest {
    PrivRequest::new(
        "Settings",
        action,
        "The firewall protects the whole computer, for every user.",
    )
    .run(runs)
}

fn change_password(password: &str) -> Result<(), String> {
    use std::io::Write as _;
    if password.is_empty() || password.chars().any(|c| matches!(c, '\n' | '\r' | '\0')) {
        return Err("password cannot be empty or contain newline characters".to_string());
    }
    let user = out(&["id", "-un"]).unwrap_or_else(|| "hayato".to_string());
    // Q4: `chpasswd` stays behind the shared gate, which asks for the current
    // password; the new one travels only on chpasswd's stdin.
    let req = PrivRequest::new(
        "Settings",
        "Change password",
        "Changing the account password needs administrator rights.",
    )
    .run("chpasswd");
    super::privileged::ensure(&req)?;
    let mut child = std::process::Command::new("sudo")
        .args(["-n", "/usr/sbin/chpasswd"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot run chpasswd: {error}"))?;
    let Some(mut stdin) = child.stdin.take() else {
        return Err("chpasswd has no stdin".to_string());
    };
    if let Err(error) = writeln!(stdin, "{user}:{password}") {
        return Err(format!("cannot send the password: {error}"));
    }
    drop(stdin);
    let output = child
        .wait_with_output()
        .map_err(|error| format!("chpasswd did not finish: {error}"))?;
    if output.status.success() {
        // G-018: the account no longer has the live default password, so the
        // SSH screen stops warning. Best effort: a marker left behind only
        // keeps a harmless warning.
        if super::ssh::default_password_set() {
            let _ = run_cached(&["rm", "-f", super::ssh::DEFAULT_PASSWORD_MARKER]);
        }
        Ok(())
    } else {
        let reason = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if reason.is_empty() {
            "chpasswd refused the change".to_string()
        } else {
            reason
        })
    }
}

fn missing(names: &[&str]) -> Option<String> {
    let gone: Vec<&str> = names.iter().copied().filter(|n| !have(n)).collect();
    if gone.is_empty() {
        None
    } else {
        Some(format!("Missing: {}", gone.join(" ")))
    }
}

fn have(program: &str) -> bool {
    crate::files::open::on_path(&std::env::var("PATH").unwrap_or_default(), program)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_settings_row_belongs_to_one_section() {
        use std::collections::HashSet;
        let mut seen = HashSet::new();
        for section in Section::ALL {
            for key in section_keys(section) {
                assert!(seen.insert(*key), "{key} is in two sections");
            }
        }
        for (key, _, _) in rows() {
            assert!(seen.contains(key), "{key} is in no section");
        }
    }

    #[test]
    fn rows_table_wires_real_session_commands() {
        let table = rows();
        assert!(
            table
                .iter()
                .any(|(k, _, r)| *k == "display" && *r == "hayato-display")
        );
        assert!(
            table
                .iter()
                .any(|(k, _, r)| *k == "vnc" && *r == "hayato-vnc")
        );
        assert!(
            table
                .iter()
                .any(|(k, _, r)| *k == "night" && *r == "night-light apply")
        );
        assert!(
            table
                .iter()
                .any(|(k, _, r)| *k == "translate" && *r == "translate config")
        );
        assert!(
            table
                .iter()
                .any(|(k, l, _)| *k == "automount" && *l == "Auto-mount USB drives")
        );
        for (key, runs) in [
            ("dns", "hayato-dns"),
            ("ssh", "hayato-ssh"),
            ("tz", "hayato-tz"),
            ("updates", "hayato menu software --tab updates"),
            ("clean", "hayato menu software --tab cleanup"),
            ("idle", "hayato-idle"),
            ("touchpad", "touchpad.conf"),
            ("reduced-motion", "reduced-motion.conf"),
            ("night", "night-light apply"),
        ] {
            assert!(
                table.iter().any(|(k, _, r)| *k == key && *r == runs),
                "Settings lost the {key} row"
            );
        }
    }

    #[test]
    fn settings_control_center_switches_sections_and_activates() {
        let design = Design::solarized();
        let mut screen = SettingsScreen::new_for_test();
        assert_eq!(screen.phase(), Some("network"));
        assert_eq!(screen.active_section_index(), 0);
        assert!(!screen.focus_rail);

        // `]` cycles to Display & Sound in wide mode; `[` returns to Network.
        let _ = screen.key(
            KeyEvent::new(KeyCode::Char(']'), KeyModifiers::NONE),
            &design,
        );
        assert_eq!(screen.active_section_index(), 1);
        assert_eq!(screen.phase(), Some("display-sound"));

        let _ = screen.key(
            KeyEvent::new(KeyCode::Char('['), KeyModifiers::NONE),
            &design,
        );
        assert_eq!(screen.active_section_index(), 0);

        // Left moves focus spatially to the left section rail; Right moves back to the list.
        let _ = screen.key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE), &design);
        assert!(screen.focus_rail);
        let _ = screen.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), &design);
        assert_eq!(screen.active_section_index(), 1);
        let _ = screen.key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE), &design);
        assert!(!screen.focus_rail);

        // Global search finds settings across all sections regardless of active section.
        for ch in "touchpad".chars() {
            let _ = screen.key(
                KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE),
                &design,
            );
        }
        assert_eq!(screen.phase(), Some("search"));
        assert!(screen.list.visible_len() >= 1);

        // Esc clears filter and restores active section view cleanly.
        let esc_clear = screen.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &design);
        assert!(matches!(esc_clear, Outcome::Consumed));
        assert_eq!(screen.phase(), Some("display-sound"));

        // Jump back to section 1 (Network) with Ctrl+1 and activate first row.
        let _ = screen.key(
            KeyEvent::new(KeyCode::Char('1'), KeyModifiers::CONTROL),
            &design,
        );
        assert_eq!(screen.active_section_index(), 0);
        let outcome = screen.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &design);
        assert!(matches!(outcome, Outcome::Done(0)));
        assert_eq!(screen.selected_key.as_deref(), Some("wifi-radio"));
    }
}
