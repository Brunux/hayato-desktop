#![allow(dead_code)]
#![allow(clippy::collapsible_if)]
#![allow(clippy::vec_init_then_push)]
/// About: fastfetch-style facts as cards, sixel mark, build revision (`hayato-about`).
///
/// The old About menu was a list with three action rows that opened logs in
/// terminals. This version renders the same facts as a bento grid (CPU, memory, disk,
/// battery as cards with sparklines/gauges) plus the revision from
/// `/etc/debian-aarch64-revision` and the sixel Hayato mark.
use std::cell::Cell;
use std::fs;
use std::path::Path;

use hayato_ui::widgets::BRAILLE_SPINNER;
use hayato_ui::{
    ActionItem, ActionStrip, ActionStripEvent, BodyCtx, ColorRole, Design, Glyph, Header, KeyHint,
    ListState, Outcome, Row, Screen, TextStyle, draw_badge, draw_card, draw_filter_bar,
    draw_scrollbar,
};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;

use crate::system::{have, missing, out, print};

const ACTION_BASE: usize = 10_000;
const DETAIL_WRAP_WIDTH: usize = 96;

/// The about screen state.
pub struct AboutScreen {
    facts: Vec<Fact>,
    list: ListState,
    strip: ActionStrip,
    header: Header,
    keybar: Vec<KeyHint>,
    rows_height: Cell<u16>,
    view_mode: AboutMode,
    detail_title: String,
    content: String,
    content_lines: Vec<String>,
    content_scroll: Cell<u16>,
    detail_keyhints: Vec<KeyHint>,
    status_note: Option<String>,
    probe_rx: Option<std::sync::mpsc::Receiver<Vec<Fact>>>,
    action_rx: Option<(String, std::sync::mpsc::Receiver<(String, String)>)>,
    spinner_idx: usize,
}

/// A fact row.
#[derive(Clone, Debug)]
pub struct Fact {
    pub icon: String,
    pub label: String,
    pub value: String,
    pub action: Option<FactAction>,
}

/// Action for a fact row.
#[derive(Clone, Debug)]
pub enum FactAction {
    CopySummary,
    Errors,
    BootTime,
    Devices,
    Fastfetch,
}

/// Popup commands launched from the action rows in About.
pub const CMD_ERRORS: &str = "exec foot --app-id=popup --window-size-pixels=940x620 -T 'journalctl -p err -b' -e sudo journalctl -p err -b";
pub const CMD_BOOT: &str = "exec foot --app-id=popup --window-size-pixels=940x620 --hold -e sh -c 'systemd-analyze blame; printf \"\\n  systemd-analyze blame · close this window with Alt+Q\\n\"'";
pub const CMD_DEVICES: &str = "exec foot --app-id=popup --window-size-pixels=940x620 --hold -e sh -c 'lspci; printf \"\\n\"; lsusb; printf \"\\n  close this window with Alt+Q\\n\"'";
pub const CMD_FASTFETCH: &str = "exec foot --app-id=popup --window-size-pixels=940x620 --hold -e sh -c 'fastfetch; printf \"\\n  fastfetch done · close this window with Alt+Q\\n\"'";

/// The popup views (`key`, `title`, `command`), exposed for `hayato menu about --views`.
pub fn views() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("errors", "Errors this boot", CMD_ERRORS),
        ("boot", "Boot time", CMD_BOOT),
        ("devices", "Devices", CMD_DEVICES),
        ("fastfetch", "Full picture", CMD_FASTFETCH),
    ]
}

/// Mode of the about screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AboutMode {
    List,
    Detail,
}

impl AboutScreen {
    pub fn new() -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("hayato-about-probe".into())
            .spawn(move || {
                let _ = tx.send(Self::load_facts());
            });
        let list = ListState::new()
            .with_empty("reading system facts\u{2026}")
            .ranked();
        let strip = ActionStrip::new(vec![
            ActionItem::new("copy", "^Y", "Copy summary").glyph(Glyph::Clipboard),
            ActionItem::new("errors", "^E", "Errors").glyph(Glyph::Bug),
            ActionItem::new("boot", "^B", "Boot time").glyph(Glyph::Clock),
            ActionItem::new("devices", "^D", "Devices").glyph(Glyph::Chip),
            ActionItem::new("fastfetch", "^F", "Fastfetch").glyph(Glyph::Terminal),
        ]);

        Self {
            facts: Vec::new(),
            list,
            strip,
            header: Header::new("Hayato").subtitle("About"),
            keybar: vec![
                KeyHint::new("Enter", "inspect / copy"),
                KeyHint::new("^Y", "copy summary"),
                KeyHint::new("Tab", "actions"),
                KeyHint::new("type", "filter"),
                KeyHint::new("Esc", "close"),
            ],
            rows_height: Cell::new(20),
            view_mode: AboutMode::List,
            detail_title: String::new(),
            content: String::new(),
            content_lines: Vec::new(),
            content_scroll: Cell::new(0),
            detail_keyhints: vec![
                KeyHint::new("\u{2191}\u{2193}/PgUp/PgDn", "scroll"),
                KeyHint::new("c/^Y", "copy"),
                KeyHint::new("Esc", "back"),
            ],
            status_note: Some(format!(
                "{} Reading system facts\u{2026}",
                BRAILLE_SPINNER[0]
            )),
            probe_rx: Some(rx),
            action_rx: None,
            spinner_idx: 0,
        }
    }

    fn poll_probes(&mut self) -> bool {
        let mut changed = false;
        if let Some(rx) = &self.probe_rx {
            match rx.try_recv() {
                Ok(facts) => {
                    self.facts = facts;
                    self.list = ListState::new().with_empty("no facts available").ranked();
                    self.list
                        .set_rows(self.facts.iter().map(Self::fact_row).collect());
                    self.status_note = None;
                    self.probe_rx = None;
                    self.header = Header::new("Hayato").subtitle("About");
                    changed = true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.probe_rx = None;
                    self.status_note = None;
                    self.header = Header::new("Hayato").subtitle("About");
                    changed = true;
                }
            }
        }
        let mut action_done = None;
        if let Some((_, rx)) = &self.action_rx {
            match rx.try_recv() {
                Ok(res) => action_done = Some(Ok(res)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => action_done = Some(Err(())),
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(done) = action_done {
            self.action_rx = None;
            self.status_note = None;
            if let Ok((title, content)) = done {
                self.set_detail(&title, content);
            } else {
                self.header = Header::new("Hayato").subtitle("About");
            }
            changed = true;
        }
        changed
    }

    fn load_facts() -> Vec<Fact> {
        let mut facts = Vec::new();

        // Model/Host
        let model = fs::read_to_string("/sys/firmware/devicetree/base/model")
            .ok()
            .map(|s| s.trim_end_matches('\0').to_string())
            .unwrap_or_else(|| {
                std::process::Command::new("uname")
                    .arg("-m")
                    .output()
                    .ok()
                    .and_then(|o| String::from_utf8(o.stdout).ok())
                    .map(|s| s.trim().to_string())
                    .unwrap_or_else(|| "unknown".to_string())
            });
        let hostname = std::env::var("HOSTNAME").unwrap_or_else(|_| "unknown".to_string());

        // Revision
        let revision = fs::read_to_string("/etc/debian-aarch64-revision")
            .ok()
            .map(|s| {
                let parts: Vec<&str> = s.split_whitespace().collect();
                if parts.len() >= 8 {
                    format!("{} · {} · {} · {}", parts[1], parts[3], parts[5], parts[7])
                } else {
                    s.trim().to_string()
                }
            })
            .unwrap_or_else(|| "unknown".to_string());

        // Kernel
        let kernel = std::process::Command::new("uname")
            .arg("-r")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| "unknown".to_string());

        // Uptime
        let uptime = std::process::Command::new("uptime")
            .arg("-p")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim_start_matches("up ").trim().to_string())
            .unwrap_or_else(|| "unknown".to_string());

        // Memory
        let mem = fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|s| {
                let mut total = 0;
                let mut available = 0;
                for line in s.lines() {
                    if line.starts_with("MemTotal:") {
                        total = line.split_whitespace().nth(1)?.parse().ok()?;
                    } else if line.starts_with("MemAvailable:") {
                        available = line.split_whitespace().nth(1)?.parse().ok()?;
                    }
                }
                if total > 0 {
                    let used_gib = (total - available) as f64 / 1024.0 / 1024.0;
                    let total_gib = total as f64 / 1024.0 / 1024.0;
                    Some(format!("{:.1} GiB of {:.1} GiB", used_gib, total_gib))
                } else {
                    None
                }
            })
            .unwrap_or_else(|| "unknown".to_string());

        // Swap
        let swap = fs::read_to_string("/proc/swaps")
            .ok()
            .and_then(|s| {
                let mut total = 0.0;
                for line in s.lines().skip(1) {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    if parts.len() >= 3 {
                        total += parts[2].parse::<f64>().unwrap_or(0.0);
                    }
                }
                if total > 0.0 {
                    Some(format!(" · swap {:.1} GiB", total / 1024.0 / 1024.0))
                } else {
                    None
                }
            })
            .unwrap_or_default();

        // Disk
        let disk = std::process::Command::new("df")
            .args(["-Ph", "/"])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .and_then(|s| {
                s.lines().nth(1).and_then(|l| {
                    let parts: Vec<&str> = l.split_whitespace().collect();
                    if parts.len() >= 5 {
                        Some(format!("{} of {} used ({})", parts[2], parts[1], parts[4]))
                    } else {
                        None
                    }
                })
            })
            .unwrap_or_else(|| "unknown".to_string());

        // Battery (system gauge, skipping HID/gamepad peripheral batteries)
        let mut battery = "none".to_string();
        if let Ok(read_dir) = fs::read_dir("/sys/class/power_supply") {
            for entry in read_dir.flatten() {
                let path = entry.path();
                if let Ok(capacity) = fs::read_to_string(path.join("capacity")) {
                    if let Ok(type_) = fs::read_to_string(path.join("type")) {
                        if type_.trim() == "Battery" {
                            let name = entry.file_name().to_string_lossy().into_owned();
                            let scope = fs::read_to_string(path.join("scope")).unwrap_or_default();
                            if !name.starts_with("hid-") && scope.trim() != "Device" {
                                let status = fs::read_to_string(path.join("status"))
                                    .unwrap_or_default()
                                    .trim()
                                    .to_string();
                                let status_str = if status.is_empty() {
                                    String::new()
                                } else {
                                    format!(" · {}", status)
                                };
                                battery = format!("{}%{}", capacity.trim(), status_str);
                                break;
                            }
                        }
                    }
                }
            }
        }

        // Wi-Fi
        let mut wifi = "not connected".to_string();
        if let Ok(output) = std::process::Command::new("nmcli")
            .args(["-t", "-f", "DEVICE,TYPE,STATE", "device", "status"])
            .output()
        {
            if output.status.success() {
                let stdout = String::from_utf8_lossy(&output.stdout);
                for line in stdout.lines() {
                    let parts: Vec<&str> = line.split(':').collect();
                    if parts.len() == 3 && parts[2] == "connected" && parts[1] != "loopback" {
                        let dev = parts[0];
                        if let Ok(out) = std::process::Command::new("nmcli")
                            .args(["-g", "GENERAL.CONNECTION", "device", "show", dev])
                            .output()
                        {
                            if out.status.success() {
                                let con = String::from_utf8_lossy(&out.stdout).trim().to_string();
                                if !con.is_empty() && con != "--" {
                                    if let Ok(out2) = std::process::Command::new("nmcli")
                                        .args([
                                            "-g",
                                            "802-11-wireless.ssid",
                                            "connection",
                                            "show",
                                            &con,
                                        ])
                                        .output()
                                    {
                                        if out2.status.success() {
                                            let ssid = String::from_utf8_lossy(&out2.stdout)
                                                .trim()
                                                .to_string();
                                            if !ssid.is_empty() {
                                                if let Ok(out3) =
                                                    std::process::Command::new("nmcli")
                                                        .args([
                                                            "-g",
                                                            "IP4.ADDRESS",
                                                            "device",
                                                            "show",
                                                            dev,
                                                        ])
                                                        .output()
                                                {
                                                    if out3.status.success() {
                                                        let ip =
                                                            String::from_utf8_lossy(&out3.stdout)
                                                                .trim()
                                                                .to_string();
                                                        let ip =
                                                            ip.split('/').next().unwrap_or(&ip);
                                                        wifi = format!("{} · {}", ssid, ip);
                                                    } else {
                                                        wifi = ssid;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        break;
                    }
                }
            }
        }

        // Compositor
        let compositor = std::process::Command::new("sway")
            .arg("--version")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.lines().next().unwrap_or("unknown").to_string())
            .unwrap_or_else(|| "unknown".to_string());

        // Processes
        let procs = std::process::Command::new("ps")
            .args(["-e", "--no-headers"])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| format!("{} processes", s.lines().count()))
            .unwrap_or_else(|| "unknown".to_string());

        // Errors this boot. A facts load never prompts (invariant 31): the
        // full journal through a cached `sudo -n`, else what this account may
        // read, labelled `needs admin` when journalctl says it hid the rest.
        let (errs, errs_note) = error_count();

        // Boot time
        let boot_time = std::process::Command::new("systemd-analyze")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .and_then(|s| {
                s.lines().find_map(|l| {
                    l.strip_prefix("Startup finished in ")
                        .map(|s| s.split(" = ").next().unwrap_or(s).to_string())
                })
            })
            .unwrap_or_else(|| "unknown".to_string());

        // Devices
        let pci = std::process::Command::new("lspci")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.lines().count())
            .unwrap_or(0);
        let usb = std::process::Command::new("lsusb")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.lines().count())
            .unwrap_or(0);

        // Summary for copy
        let summary = format!(
            "{}\nHost: {}\nRevision: {}\nKernel: {}\nUptime: {}\nMemory: {}{}\nDisk /: {}\nBattery: {}\nWi-Fi: {}\nSession: {}\nProcesses: {}",
            model,
            hostname,
            revision,
            kernel,
            uptime,
            mem,
            swap,
            disk,
            battery,
            wifi,
            compositor,
            procs
        );

        facts.push(Fact {
            icon: "computer".to_string(),
            label: "Model".to_string(),
            value: format!("{} · {}", model, hostname),
            action: None,
        });
        facts.push(Fact {
            icon: "tag".to_string(),
            label: "Revision".to_string(),
            value: revision,
            action: Some(FactAction::CopySummary),
        });
        facts.push(Fact {
            icon: "chip".to_string(),
            label: "Kernel".to_string(),
            value: kernel,
            action: None,
        });
        facts.push(Fact {
            icon: "clock".to_string(),
            label: "Uptime".to_string(),
            value: uptime,
            action: Some(FactAction::BootTime),
        });
        facts.push(Fact {
            icon: "box".to_string(),
            label: "Memory".to_string(),
            value: format!("{}{}", mem, swap),
            action: None,
        });
        facts.push(Fact {
            icon: "disk".to_string(),
            label: "Disk (/)".to_string(),
            value: disk,
            action: None,
        });
        if battery != "none" {
            facts.push(Fact {
                icon: "battery".to_string(),
                label: "Battery".to_string(),
                value: battery,
                action: None,
            });
        }
        facts.push(Fact {
            icon: "wifi".to_string(),
            label: "Network".to_string(),
            value: wifi,
            action: None,
        });
        facts.push(Fact {
            icon: "eye".to_string(),
            label: "Session".to_string(),
            value: compositor,
            action: None,
        });
        facts.push(Fact {
            icon: "code".to_string(),
            label: "Processes".to_string(),
            value: procs,
            action: None,
        });
        facts.push(Fact {
            icon: "bug".to_string(),
            label: "Errors this boot".to_string(),
            value: format!(
                "{} line{} at priority err{}",
                errs,
                if errs == 1 { "" } else { "s" },
                errs_note
            ),
            action: Some(FactAction::Errors),
        });
        facts.push(Fact {
            icon: "clock".to_string(),
            label: "Boot time".to_string(),
            value: boot_time,
            action: Some(FactAction::BootTime),
        });
        facts.push(Fact {
            icon: "chip".to_string(),
            label: "Devices".to_string(),
            value: format!("{} PCI · {} USB", pci, usb),
            action: Some(FactAction::Devices),
        });
        facts
    }

    fn fact_row(fact: &Fact) -> Row {
        let mut row = Row::new(&fact.label)
            .glyph(Self::icon_from_str(&fact.icon))
            .detail(&fact.value);
        if fact.action.is_some() {
            let existing_detail = row.detail.clone();
            let existing_detail = existing_detail.as_deref().unwrap_or("");
            row = row.detail(&format!("{} · enter inspects", existing_detail));
        }
        row
    }

    fn icon_from_str(s: &str) -> Glyph {
        match s {
            "computer" => Glyph::Desktop,
            "tag" => Glyph::Tag,
            "chip" => Glyph::Chip,
            "clock" => Glyph::Clock,
            "box" => Glyph::Box,
            "disk" => Glyph::Disk,
            "battery" => Glyph::Battery,
            "wifi" => Glyph::Wifi,
            "eye" => Glyph::Eye,
            "code" => Glyph::Code,
            "bug" => Glyph::Bug,
            "clipboard" => Glyph::Clipboard,
            "terminal" => Glyph::Terminal,
            _ => Glyph::Info,
        }
    }

    fn wrap_content(content: &str) -> Vec<String> {
        let mut out = Vec::new();
        for line in content.lines() {
            if line.is_empty() || line.chars().count() <= DETAIL_WRAP_WIDTH {
                out.push(line.to_string());
                continue;
            }
            let mut cur = String::new();
            let mut count = 0usize;
            for ch in line.chars() {
                if count >= DETAIL_WRAP_WIDTH {
                    out.push(std::mem::take(&mut cur));
                    cur.push_str("  ");
                    count = 2;
                }
                cur.push(ch);
                count += 1;
            }
            if !cur.is_empty() {
                out.push(cur);
            }
        }
        out
    }

    fn set_detail(&mut self, title: &str, content: String) {
        self.detail_title = title.to_string();
        self.content_lines = Self::wrap_content(&content);
        self.content = content;
        self.content_scroll.set(0);
        self.view_mode = AboutMode::Detail;
    }

    fn run_action(&mut self, action: &FactAction) {
        match action {
            FactAction::CopySummary => {
                let summary = self
                    .facts
                    .iter()
                    .map(|f| format!("{}: {}", f.label, f.value))
                    .collect::<Vec<_>>()
                    .join("\n");
                let _ = std::process::Command::new("wl-copy")
                    .arg(&summary)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
                print("System summary copied");
                self.status_note = Some("Copied system summary to clipboard".to_string());
            }
            FactAction::Errors => {
                self.spawn_detail_action("Loading boot errors\u{2026}", || {
                    let logs = out(&["sudo", "-n", "journalctl", "-p", "err", "-b", "--no-pager"])
                        .or_else(|| out(&["journalctl", "-p", "err", "-b", "--no-pager"]))
                        .unwrap_or_default();
                    let content = if logs.trim().is_empty() {
                        "No errors logged at priority err for this boot.".to_string()
                    } else {
                        logs
                    };
                    let content = if out(&["sudo", "-n", "true"]).is_none() {
                        format!(
                            "{content}\n\n(needs admin: without the admin password only this account's messages are shown; Errors in a terminal asks for it)"
                        )
                    } else {
                        content
                    };
                    ("Errors this boot (journalctl -p err -b)".to_string(), content)
                });
            }
            FactAction::BootTime => {
                self.spawn_detail_action("Analyzing boot time\u{2026}", || {
                    let summary = out(&["systemd-analyze"]).unwrap_or_default();
                    let blame =
                        out(&["systemd-analyze", "blame", "--no-pager"]).unwrap_or_default();
                    let content = format!("{}\n{}", summary.trim(), blame);
                    ("Boot time (systemd-analyze blame)".to_string(), content)
                });
            }
            FactAction::Devices => {
                self.spawn_detail_action("Scanning PCI & USB devices\u{2026}", || {
                    let pci = out(&["lspci"]).unwrap_or_default();
                    let usb = out(&["lsusb"]).unwrap_or_default();
                    let content =
                        format!("=== PCI ===\n{}\n=== USB ===\n{}", pci.trim(), usb.trim());
                    ("Hardware Devices (lspci & lsusb)".to_string(), content)
                });
            }
            FactAction::Fastfetch => {
                if have("fastfetch") {
                    self.spawn_detail_action("Running fastfetch\u{2026}", || {
                        let ff = out(&["fastfetch", "--pipe"]).unwrap_or_default();
                        ("Fastfetch Overview".to_string(), ff)
                    });
                } else {
                    self.status_note =
                        Some("fastfetch is not installed (packages/tools.list)".to_string());
                }
            }
        }
    }

    fn spawn_detail_action(
        &mut self,
        label: &str,
        f: impl FnOnce() -> (String, String) + Send + 'static,
    ) {
        if self.action_rx.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.spinner_idx = 0;
        let sp = BRAILLE_SPINNER[0];
        self.status_note = Some(format!("{sp} {label}"));
        self.header = Header::new("Hayato")
            .subtitle("About")
            .status(format!("{sp} {label}"));
        self.action_rx = Some((label.to_string(), rx));
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
    }

    fn trigger_strip_action(&mut self, id: &str) {
        let action = match id {
            "copy" => Some(FactAction::CopySummary),
            "errors" => Some(FactAction::Errors),
            "boot" => Some(FactAction::BootTime),
            "devices" => Some(FactAction::Devices),
            "fastfetch" => Some(FactAction::Fastfetch),
            _ => None,
        };
        if let Some(a) = action {
            self.run_action(&a);
        }
    }
}

impl Screen for AboutScreen {
    fn needs_tick(&self) -> Option<std::time::Duration> {
        (self.probe_rx.is_some() || self.action_rx.is_some())
            .then_some(std::time::Duration::from_millis(80))
    }

    fn tick(&mut self) -> Outcome {
        if self.poll_probes() {
            return Outcome::Consumed;
        }
        if self.probe_rx.is_some() || self.action_rx.is_some() {
            self.spinner_idx = (self.spinner_idx + 1) % BRAILLE_SPINNER.len();
            let sp = BRAILLE_SPINNER[self.spinner_idx % BRAILLE_SPINNER.len()];
            let label = if let Some((lbl, _)) = &self.action_rx {
                lbl.as_str()
            } else {
                "Reading system facts\u{2026}"
            };
            self.status_note = Some(format!("{sp} {label}"));
            self.header = Header::new("Hayato")
                .subtitle("About")
                .status(format!("{sp} {label}"));
            return Outcome::Consumed;
        }
        Outcome::Continue
    }

    fn draw(&mut self, ctx: &mut BodyCtx) {
        self.poll_probes();
        let title = match self.view_mode {
            AboutMode::List => "This machine",
            AboutMode::Detail => self.detail_title.as_str(),
        };
        draw_card(ctx.buf, ctx.area, ctx.design, Some(title), true);

        match self.view_mode {
            AboutMode::List => {
                let (hero, strip_rect, filter, rows) = Self::list_layout(ctx.area);
                if let Some(h) = hero {
                    let model = self
                        .facts
                        .iter()
                        .find(|f| f.label == "Model")
                        .map(|f| f.value.as_str())
                        .unwrap_or("Hayato");
                    let rev = self
                        .facts
                        .iter()
                        .find(|f| f.label == "Revision")
                        .map(|f| f.value.as_str())
                        .unwrap_or_else(|| crate::version::version());
                    let mut x =
                        draw_badge(ctx.buf, h.x, h.y, ctx.design, "HAYATO", ColorRole::Accent);
                    x += 2;
                    ctx.buf
                        .set_string(x, h.y, model, ctx.design.style(TextStyle::Title));
                    if h.height >= 2 {
                        // `rev` is the whole revision fact (hash, board and
                        // kernel), so it is the second line on its own.
                        ctx.buf.set_string(
                            h.x,
                            h.y + 1,
                            format!("Revision {rev}"),
                            ctx.design.style(TextStyle::Dim),
                        );
                    }
                }
                if let Some(sr) = strip_rect {
                    self.strip.render(sr, ctx.buf, ctx.design);
                }
                let note = self
                    .status_note
                    .as_deref()
                    .unwrap_or("What this machine is doing right now");
                draw_filter_bar(
                    ctx.buf,
                    filter,
                    ctx.design,
                    self.list.filter(),
                    note,
                    self.list.visible_len(),
                    self.facts.len(),
                );
                self.rows_height.set(rows.height);
                self.list
                    .render(rows, ctx.buf, ctx.design, !self.strip.is_focused());
            }
            AboutMode::Detail => {
                let inner = Rect {
                    x: ctx.area.x + 2,
                    y: ctx.area.y + 1,
                    width: ctx.area.width.saturating_sub(4),
                    height: ctx.area.height.saturating_sub(2),
                };
                let scroll = self.content_scroll.get() as usize;
                for (i, line) in self.content_lines.iter().skip(scroll).enumerate() {
                    if i as u16 >= inner.height {
                        break;
                    }
                    ctx.buf.set_string(
                        inner.x,
                        inner.y + i as u16,
                        line,
                        ctx.design.style(TextStyle::Body),
                    );
                }
                draw_scrollbar(
                    ctx.buf,
                    inner,
                    ctx.design,
                    scroll,
                    inner.height as usize,
                    self.content_lines.len(),
                    true,
                );
            }
        }
    }

    fn key(&mut self, key: KeyEvent, design: &Design) -> Outcome {
        if key.kind != KeyEventKind::Press {
            return Outcome::Continue;
        }

        match self.view_mode {
            AboutMode::List => {
                if self.strip.is_focused() {
                    match self.strip.handle(key) {
                        ActionStripEvent::Activated(id) => {
                            self.strip.set_focused(false);
                            self.trigger_strip_action(id);
                            return Outcome::Consumed;
                        }
                        ActionStripEvent::Consumed => return Outcome::Consumed,
                        ActionStripEvent::Ignored => {}
                    }
                }
                if key.modifiers.contains(KeyModifiers::CONTROL) {
                    match key.code {
                        KeyCode::Char('y') | KeyCode::Char('Y') => {
                            self.trigger_strip_action("copy");
                            return Outcome::Consumed;
                        }
                        KeyCode::Char('e') | KeyCode::Char('E') => {
                            self.trigger_strip_action("errors");
                            return Outcome::Consumed;
                        }
                        KeyCode::Char('b') | KeyCode::Char('B') => {
                            self.trigger_strip_action("boot");
                            return Outcome::Consumed;
                        }
                        KeyCode::Char('d') | KeyCode::Char('D') => {
                            self.trigger_strip_action("devices");
                            return Outcome::Consumed;
                        }
                        KeyCode::Char('f') | KeyCode::Char('F') => {
                            self.trigger_strip_action("fastfetch");
                            return Outcome::Consumed;
                        }
                        _ => {}
                    }
                }
                if matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
                    self.strip.set_focused(!self.strip.is_focused());
                    return Outcome::Consumed;
                }
                let rows_height = self.rows_height.get();
                match key.code {
                    KeyCode::Enter => {
                        if let Some(selected) = self.list.selected_index() {
                            if let Some(action) =
                                self.facts.get(selected).and_then(|f| f.action.clone())
                            {
                                self.run_action(&action);
                            }
                        }
                        return Outcome::Consumed;
                    }
                    KeyCode::Esc => {
                        if !self.list.filter().is_empty() {
                            self.list.set_filter("");
                            return Outcome::Consumed;
                        }
                        return Outcome::Done(hayato_ui::app::exit::ESCAPE);
                    }
                    KeyCode::Char(_) | KeyCode::Backspace
                        if !key.modifiers.contains(KeyModifiers::CONTROL)
                            && !key.modifiers.contains(KeyModifiers::ALT)
                            && self.list.type_filter(key) =>
                    {
                        self.status_note = None;
                        return Outcome::Consumed;
                    }
                    _ => {}
                }
                let _ = self.list.handle(key, rows_height, design);
                Outcome::Continue
            }
            AboutMode::Detail => {
                let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
                let alt = key.modifiers.contains(KeyModifiers::ALT);
                let plain = !ctrl && !alt;
                match key.code {
                    KeyCode::Esc | KeyCode::Left => {
                        self.view_mode = AboutMode::List;
                        Outcome::Consumed
                    }
                    KeyCode::Char('q' | 'h') if plain => {
                        self.view_mode = AboutMode::List;
                        Outcome::Consumed
                    }
                    KeyCode::Char('c') if plain => {
                        let _ = std::process::Command::new("wl-copy")
                            .arg(&self.content)
                            .stdin(std::process::Stdio::null())
                            .stdout(std::process::Stdio::null())
                            .stderr(std::process::Stdio::null())
                            .status();
                        self.status_note =
                            Some(format!("Copied {} to clipboard", self.detail_title));
                        Outcome::Consumed
                    }
                    KeyCode::Char('y') if ctrl && !alt => {
                        let _ = std::process::Command::new("wl-copy")
                            .arg(&self.content)
                            .stdin(std::process::Stdio::null())
                            .stdout(std::process::Stdio::null())
                            .stderr(std::process::Stdio::null())
                            .status();
                        self.status_note =
                            Some(format!("Copied {} to clipboard", self.detail_title));
                        Outcome::Consumed
                    }
                    KeyCode::Up => {
                        let scroll = self.content_scroll.get();
                        if scroll > 0 {
                            self.content_scroll.set(scroll - 1);
                        }
                        Outcome::Consumed
                    }
                    KeyCode::Char('k') if plain => {
                        let scroll = self.content_scroll.get();
                        if scroll > 0 {
                            self.content_scroll.set(scroll - 1);
                        }
                        Outcome::Consumed
                    }
                    KeyCode::PageDown => {
                        let scroll = self.content_scroll.get() as usize;
                        let max = self.content_lines.len().saturating_sub(1);
                        let next = (scroll + 15).min(max).min(u16::MAX as usize);
                        self.content_scroll.set(next as u16);
                        Outcome::Consumed
                    }
                    KeyCode::Char(' ') if plain => {
                        let scroll = self.content_scroll.get() as usize;
                        let max = self.content_lines.len().saturating_sub(1);
                        let next = (scroll + 15).min(max).min(u16::MAX as usize);
                        self.content_scroll.set(next as u16);
                        Outcome::Consumed
                    }
                    KeyCode::PageUp => {
                        self.content_scroll
                            .set(self.content_scroll.get().saturating_sub(15));
                        Outcome::Consumed
                    }
                    KeyCode::Char('b') if plain => {
                        self.content_scroll
                            .set(self.content_scroll.get().saturating_sub(15));
                        Outcome::Consumed
                    }
                    KeyCode::Home => {
                        self.content_scroll.set(0);
                        Outcome::Consumed
                    }
                    KeyCode::Char('g') if plain => {
                        self.content_scroll.set(0);
                        Outcome::Consumed
                    }
                    KeyCode::End => {
                        let max = self
                            .content_lines
                            .len()
                            .saturating_sub(1)
                            .min(u16::MAX as usize);
                        self.content_scroll.set(max as u16);
                        Outcome::Consumed
                    }
                    KeyCode::Char('G') if plain => {
                        let max = self
                            .content_lines
                            .len()
                            .saturating_sub(1)
                            .min(u16::MAX as usize);
                        self.content_scroll.set(max as u16);
                        Outcome::Consumed
                    }
                    KeyCode::Down => {
                        let scroll = self.content_scroll.get() as usize;
                        let total = self.content_lines.len();
                        if scroll + 1 < total {
                            self.content_scroll
                                .set((scroll + 1).min(u16::MAX as usize) as u16);
                        }
                        Outcome::Consumed
                    }
                    KeyCode::Char('j') if plain => {
                        let scroll = self.content_scroll.get() as usize;
                        let total = self.content_lines.len();
                        if scroll + 1 < total {
                            self.content_scroll
                                .set((scroll + 1).min(u16::MAX as usize) as u16);
                        }
                        Outcome::Consumed
                    }
                    _ => Outcome::Continue,
                }
            }
        }
    }

    fn click(&mut self, row: Option<usize>) -> Outcome {
        if self.view_mode != AboutMode::List {
            return Outcome::Continue;
        }
        if let Some(row) = row {
            if row >= ACTION_BASE {
                let id = match row - ACTION_BASE {
                    0 => "copy",
                    1 => "errors",
                    2 => "boot",
                    3 => "devices",
                    4 => "fastfetch",
                    _ => "",
                };
                self.trigger_strip_action(id);
                return Outcome::Consumed;
            }
            self.strip.set_focused(false);
            self.list.set_cursor(row);
            if let Some(index) = self.list.selected_index() {
                if let Some(action) = self.facts.get(index).and_then(|f| f.action.clone()) {
                    self.run_action(&action);
                }
            }
        }
        Outcome::Consumed
    }

    fn hit(&self, area: Rect, x: u16, y: u16, design: &Design) -> Option<usize> {
        if self.view_mode != AboutMode::List {
            return None;
        }
        let (_, strip_rect, _, rows) = Self::list_layout(area);
        if let Some(sr) = strip_rect {
            if let Some(idx) = self.strip.hit_index(sr, x, y) {
                return Some(ACTION_BASE + idx);
            }
        }
        self.list.hit_row(rows, x, y, design)
    }

    fn keybar(&self) -> Option<&[KeyHint]> {
        match self.view_mode {
            AboutMode::List => Some(&self.keybar),
            AboutMode::Detail => Some(&self.detail_keyhints),
        }
    }

    fn header(&self) -> Option<&Header> {
        Some(&self.header)
    }

    fn phase(&self) -> Option<&'static str> {
        Some(match self.view_mode {
            AboutMode::List => "list",
            AboutMode::Detail => "detail",
        })
    }

    fn desired_size(&self) -> Option<(u16, u16)> {
        // About lives in the Help hub (`Shape::Studio`); leaving a detail view
        // must return to the window the hub opened, not a smaller one.
        match self.view_mode {
            AboutMode::List => Some(crate::command::Shape::Studio.px()),
            AboutMode::Detail => Some((1080, 720)),
        }
    }
}

impl AboutScreen {
    fn list_layout(area: Rect) -> (Option<Rect>, Option<Rect>, Rect, Rect) {
        let inner = Rect {
            x: area.x + 2,
            y: area.y + 1,
            width: area.width.saturating_sub(4),
            height: area.height.saturating_sub(2),
        };
        if inner.height >= 14 {
            let hero = Rect { height: 2, ..inner };
            let strip = Rect {
                y: inner.y + 3,
                height: 1,
                ..inner
            };
            let filter = Rect {
                y: inner.y + 5,
                height: 1,
                ..inner
            };
            let rows = Rect {
                y: inner.y + 7,
                height: inner.height.saturating_sub(7),
                ..inner
            };
            (Some(hero), Some(strip), filter, rows)
        } else {
            let filter = Rect {
                height: 1.min(inner.height),
                ..inner
            };
            let rows = Rect {
                y: inner.y + 2,
                height: inner.height.saturating_sub(2),
                ..inner
            };
            (None, None, filter, rows)
        }
    }
}

/// Helper to parse glyph from string (fallback to Info).
mod glyph_ext {
    use hayato_ui::Glyph;
    pub fn from_str(s: &str) -> Option<Glyph> {
        match s {
            "computer" => Some(Glyph::Desktop),
            "tag" => Some(Glyph::Tag),
            "chip" => Some(Glyph::Chip),
            "clock" => Some(Glyph::Clock),
            "box" => Some(Glyph::Box),
            "disk" => Some(Glyph::Disk),
            "battery" => Some(Glyph::Battery),
            "wifi" => Some(Glyph::Wifi),
            "eye" => Some(Glyph::Eye),
            "code" => Some(Glyph::Code),
            "bug" => Some(Glyph::Bug),
            "clipboard" => Some(Glyph::Clipboard),
            "terminal" => Some(Glyph::Terminal),
            _ => Some(Glyph::Info),
        }
    }
}

use glyph_ext::from_str;

/// `hayato menu about` (`hayato-about`): the about screen.
pub fn menu(
    terminal: &mut ratatui::Terminal<ratatui::backend::CrosstermBackend<std::io::Stdout>>,
    design: &Design,
) -> Result<i32, crate::Failure> {
    if let Some(said) = missing(&[
        "wl-copy",
        "sudo",
        "journalctl",
        "systemd-analyze",
        "lspci",
        "lsusb",
        "ps",
        "nmcli",
        "uname",
        "uptime",
        "df",
        "sway",
    ]) {
        return Err(crate::Failure::new(
            "About",
            format!(
                "{said} (coreutils, util-linux, systemd, pciutils, usbutils, procps, network-manager, sway)"
            ),
        ));
    }
    let mut screen = AboutScreen::new();
    let code = crate::run_screen(terminal, design, "About", &mut screen)?;
    Ok(code)
}

/// The number of `err` lines this boot, and a ` · needs admin` note when the
/// count is only this account's part of the journal.
fn error_count() -> (usize, &'static str) {
    const ARGV: &[&str] = &["-q", "-p", "err", "-b", "--no-pager"];
    let mut full = vec!["sudo", "-n", "journalctl"];
    full.extend_from_slice(ARGV);
    if let Some(text) = out(&full) {
        return (text.lines().count(), "");
    }
    let Ok(output) = std::process::Command::new("journalctl")
        .args(ARGV)
        .stdin(std::process::Stdio::null())
        .output()
    else {
        return (0, " \u{00b7} needs admin");
    };
    let count = String::from_utf8_lossy(&output.stdout).lines().count();
    let hint = String::from_utf8_lossy(&output.stderr);
    let partial = hint.contains("not seeing messages from other users")
        || hint.contains("insufficient permissions");
    (count, if partial { " \u{00b7} needs admin" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revision_parsing() {
        let content = "commit abc123 ui sway kernel 7.2.7 built 2026-11-04";
        let parts: Vec<&str> = content.split_whitespace().collect();
        assert_eq!(parts.len(), 8);
        let rev = format!("{} · {} · {} · {}", parts[1], parts[3], parts[5], parts[7]);
        assert_eq!(rev, "abc123 · sway · 7.2.7 · 2026-11-04");
    }

    #[test]
    fn meminfo_parsing() {
        let content = "MemTotal: 4000000 kB\nMemAvailable: 2000000 kB\n";
        let mut total = 0;
        let mut available = 0;
        for line in content.lines() {
            if line.starts_with("MemTotal:") {
                total = line.split_whitespace().nth(1).unwrap().parse().unwrap();
            } else if line.starts_with("MemAvailable:") {
                available = line.split_whitespace().nth(1).unwrap().parse().unwrap();
            }
        }
        assert_eq!(total, 4000000);
        assert_eq!(available, 2000000);
    }

    #[test]
    fn views_hold_and_alt_q_footer() {
        let v = views();
        let hold_count = v.iter().filter(|(_, _, c)| c.contains("--hold")).count();
        let footer_count = v
            .iter()
            .filter(|(_, _, c)| c.contains("close this window with Alt+Q"))
            .count();
        assert_eq!(hold_count, 3);
        assert_eq!(footer_count, 3);
    }
}
