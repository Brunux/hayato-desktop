//! Personal Setup Assistant (`hayato menu setup`, aliased by `hayato menu welcome`).
//!
//! An intelligent, resumable, 8-step first-run experience that discovers what
//! the machine and user need, delegates inline to Hayato's native TUI tools
//! inside a single `foot` window, and persists per-step progress atomically in
//! `$XDG_STATE_HOME/hayato/setup.json`.

pub mod backup;
pub mod bundles;
pub mod hardware;
pub mod probes;
pub mod state;

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::io;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use hayato_ui::app::{BodyCtx, Outcome, Screen};
use hayato_ui::design::{Border, ColorRole, Design, TextStyle};
use hayato_ui::widgets::{
    BRAILLE_SPINNER, KeyHint, ListAction, ListState, Row, draw_card_with, put, put_trunc,
};
use hayato_ui::{Glyph, Header};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEventKind,
};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use crate::Failure;
use crate::system::setup::bundles::BUNDLES;
use crate::system::setup::probes::{SetupSnapshot, StepHealth, step_health};
use crate::system::setup::state::{SetupState, StepId, StepSource, StepStatus};
use crate::system::{DUAL_PANE_MIN_WIDTH, split_panes};

/// An inline action that needs the outer `Terminal` (to delegate to another
/// Hayato `Screen` in the same window or run an interactive command).
#[derive(Clone, Debug)]
pub enum DelegateAction {
    OpenLearn,
    OpenThemePicker,
    OpenNet,
    OpenBluetooth,
    OpenDns,
    OpenSsh,
    OpenVnc,
    OpenIdle,
    OpenTz,
    OpenLayout,
    OpenLocale,
    OpenTouchpad,
    OpenDisplay,
    OpenAudio,
    OpenPkg,
    OpenDefaultApps,
    OpenNotifySettings,
    OpenSwap,
    OpenClean,
    ChangePassword,
    OpenVpn,
    OpenAiConsole,
    InstallBundles(Vec<&'static str>),
    SystemBackup(PathBuf),
}

#[derive(Clone, Debug)]
enum RowAction {
    Delegate(DelegateAction),
    NextStep,
    ToggleUfw,
    PlaySpeakerChime,
    RecordMic,
    PlaybackMic,
    PreviewCamera(String),
    TouchConfirm,
    ToggleBundle(&'static str),
    InstallSelectedBundles,
    SetAiPosture(&'static str),
    ToggleClipboard,
    ToggleMicMute,
    ToggleAutomount,
    ProfileBackup(PathBuf),
    FinishSetup,
}

enum SetupPhase {
    Probing,
    Interactive,
    ConfirmFinish(hayato_ui::widgets::Confirm),
}

enum SetupJobMsg {
    MicRecorded(Result<(PathBuf, f32), String>),
    ProfileBackedUp(Result<String, String>),
    UfwToggled(Result<String, String>),
}

struct SetupLayout {
    wide: bool,
    left: Rect,
    right: Rect,
    rail_inner: Rect,
    card_inner: Rect,
    tab_y: u16,
    subtitle_y: u16,
    summary_y: u16,
    rows_area: Rect,
    toast_y: Option<u16>,
    px: u16,
    pw: u16,
    rail_hits: Vec<(usize, Rect)>,
    tab_hits: Vec<(usize, Rect)>,
}

const COMPACT_STEP_LABELS: [&str; 8] = ["Wel", "Sec", "Net", "Thm", "HW", "App", "Prv", "Saf"];

pub struct SetupScreen {
    pub state: SetupState,
    pub snap: SetupSnapshot,
    pub step: StepId,
    pub list: ListState,
    actions: Vec<RowAction>,
    selected_bundles: BTreeSet<&'static str>,
    pub pending_delegate: Option<DelegateAction>,
    pub status_msg: Option<String>,
    status_tone: ColorRole,
    mic_sample_path: Option<PathBuf>,
    mic_peak: Option<f32>,
    touch_verified: bool,
    probe_rx: Option<mpsc::Receiver<SetupSnapshot>>,
    job_rx: Option<mpsc::Receiver<SetupJobMsg>>,
    job_label: Option<String>,
    spinner_idx: usize,
    phase: SetupPhase,
    header: Header,
    keybar: Vec<KeyHint>,
    rows_height: Cell<u16>,
    rows_area: Cell<Rect>,
    step_hits: RefCell<Vec<(usize, Rect)>>,
    /// Whether the left step rail currently holds keyboard focus in wide (dual-pane) layout.
    focus_rail: bool,
    /// Updated on each draw from `layout.wide` so `←`/`→` switch panes on wide screens
    /// and switch top step chips on compact screens.
    dual_pane: Cell<bool>,
    /// True when running in deterministic test mode (skips disk writes / probes).
    silent_test: bool,
}

impl SetupScreen {
    fn default_keybar() -> Vec<KeyHint> {
        vec![
            KeyHint::new("Enter", "run"),
            KeyHint::new("Tab", "step"),
            KeyHint::new("d", "done"),
            KeyHint::new("s", "skip"),
            KeyHint::new("f", "finish"),
            KeyHint::new("Esc", "pause"),
        ]
    }

    /// Interactive screen backed by live background probes and `setup.json`.
    pub fn new(initial_step: Option<StepId>) -> Self {
        let state = SetupState::load();
        let step = initial_step.unwrap_or_else(|| state.resume_step());
        let (tx, rx) = mpsc::channel();
        let state_clone = state.clone();
        let _ = std::thread::Builder::new()
            .name("hayato-setup-probe".into())
            .spawn(move || {
                let _ = tx.send(SetupSnapshot::collect(&state_clone));
            });

        let mut screen = Self {
            state,
            snap: SetupSnapshot::default(),
            step,
            list: ListState::new(),
            actions: Vec::new(),
            selected_bundles: BTreeSet::new(),
            pending_delegate: None,
            status_msg: None,
            status_tone: ColorRole::Ok,
            mic_sample_path: None,
            mic_peak: None,
            touch_verified: false,
            probe_rx: Some(rx),
            job_rx: None,
            job_label: None,
            spinner_idx: 0,
            phase: SetupPhase::Probing,
            header: Header::new("Hayato").subtitle(crate::tools::name(crate::tools::ToolId::Setup)),
            keybar: Self::default_keybar(),
            rows_height: Cell::new(12),
            rows_area: Cell::new(Rect::default()),
            step_hits: RefCell::new(Vec::new()),
            focus_rail: false,
            dual_pane: Cell::new(false),
            silent_test: false,
        };
        screen.rebuild_rows();
        screen
    }

    /// Deterministic fixture screen for `tests/screens.rs` snapshots.
    pub fn for_snapshot() -> Self {
        Self::for_snapshot_with_version(crate::version::version())
    }

    pub fn for_snapshot_with_version(version: &str) -> Self {
        let state = SetupState::for_machine("snapshot-machine".into(), 0);
        let mut snap = SetupSnapshot::sample();
        snap.version = version.to_string();
        let mut screen = Self {
            state,
            snap,
            step: StepId::Welcome,
            list: ListState::new(),
            actions: Vec::new(),
            selected_bundles: BTreeSet::new(),
            pending_delegate: None,
            status_msg: None,
            status_tone: ColorRole::Ok,
            mic_sample_path: None,
            mic_peak: None,
            touch_verified: false,
            probe_rx: None,
            job_rx: None,
            job_label: None,
            spinner_idx: 0,
            phase: SetupPhase::Interactive,
            header: Header::new("Hayato").subtitle(crate::tools::name(crate::tools::ToolId::Setup)),
            keybar: Self::default_keybar(),
            rows_height: Cell::new(12),
            rows_area: Cell::new(Rect::default()),
            step_hits: RefCell::new(Vec::new()),
            focus_rail: false,
            dual_pane: Cell::new(false),
            silent_test: true,
        };
        screen.rebuild_rows();
        screen
    }

    fn set_status(&mut self, tone: ColorRole, msg: impl Into<String>) {
        self.status_tone = tone;
        self.status_msg = Some(msg.into());
    }

    fn clear_status(&mut self) {
        self.status_msg = None;
    }

    pub fn refresh_probes_sync(&mut self) {
        if self.silent_test {
            return;
        }
        self.snap = SetupSnapshot::collect(&self.state);
        self.probe_rx = None;
        self.phase = SetupPhase::Interactive;
        self.rebuild_rows();
    }

    pub fn start_async_probe(&mut self) {
        if self.silent_test {
            return;
        }
        let state_copy = self.state.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(SetupSnapshot::collect(&state_copy));
        });
        self.probe_rx = Some(rx);
        self.phase = SetupPhase::Probing;
    }

    fn request_finish(&mut self) -> Outcome {
        if self.snap.default_password_risk {
            let confirm = hayato_ui::widgets::Confirm::new(
                "Finish without a password?",
                "This account still uses the live passwordless login. You can set a password now in Step 2 (Security) or finish anyway.",
            )
            .with_options(&["Go back", "Finish anyway"])
            .destructive(true);
            self.phase = SetupPhase::ConfirmFinish(confirm);
            return Outcome::Consumed;
        }
        self.state.dismissed_first_run = true;
        self.save_state();
        Outcome::Done(hayato_ui::app::exit::OK)
    }

    fn poll_probes(&mut self) -> bool {
        let mut changed = false;
        if let Some(rx) = &self.probe_rx {
            match rx.try_recv() {
                Ok(snap) => {
                    self.snap = snap;
                    self.probe_rx = None;
                    self.phase = SetupPhase::Interactive;
                    self.rebuild_rows();
                    changed = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.probe_rx = None;
                    self.phase = SetupPhase::Interactive;
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.job_rx {
            match rx.try_recv() {
                Ok(msg) => {
                    self.job_rx = None;
                    self.job_label = None;
                    match msg {
                        SetupJobMsg::MicRecorded(Ok((path, peak))) => {
                            self.mic_sample_path = Some(path);
                            self.mic_peak = Some(peak);
                            self.set_status(
                                ColorRole::Ok,
                                format!(
                                    "Recorded 3s mic test · peak {:.0}% (select Play Back to listen)",
                                    peak * 100.0
                                ),
                            );
                            self.rebuild_rows();
                        }
                        SetupJobMsg::MicRecorded(Err(e)) => {
                            self.set_status(ColorRole::Danger, e);
                        }
                        SetupJobMsg::ProfileBackedUp(Ok(msg)) => {
                            self.snap.existing_backup_found = true;
                            self.state
                                .mark(StepId::Protection, StepStatus::Done, StepSource::User);
                            self.save_state();
                            self.set_status(ColorRole::Ok, msg);
                            self.rebuild_rows();
                        }
                        SetupJobMsg::ProfileBackedUp(Err(e)) => {
                            self.set_status(ColorRole::Danger, e);
                        }
                        SetupJobMsg::UfwToggled(Ok(msg)) => {
                            self.snap.ufw_active = !self.snap.ufw_active;
                            self.state
                                .mark(StepId::Security, StepStatus::Done, StepSource::User);
                            self.save_state();
                            self.set_status(ColorRole::Ok, msg);
                            self.rebuild_rows();
                        }
                        SetupJobMsg::UfwToggled(Err(e)) => {
                            self.set_status(ColorRole::Danger, format!("Firewall error: {e}"));
                        }
                    }
                    changed = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.job_rx = None;
                    self.job_label = None;
                    self.set_status(ColorRole::Danger, "Background task terminated unexpectedly");
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        changed
    }

    fn save_state(&mut self) {
        if !self.silent_test {
            let _ = self.state.save();
        }
    }

    fn go_step(&mut self, next: StepId) {
        self.step = next;
        self.state.last_step = next;
        self.list.set_cursor(0);
        self.clear_status();
        self.rebuild_rows();
    }

    fn rebuild_rows(&mut self) {
        let mut rows = Vec::new();
        let mut actions = Vec::new();

        let mut push = |label: String, detail: String, glyph: Glyph, act: RowAction| {
            rows.push(Row::new(label).detail(detail).glyph(glyph));
            actions.push(act);
        };

        match self.step {
            StepId::Welcome => {
                push(
                    "Continue to Security (Step 2)".to_string(),
                    if self.snap.default_password_risk {
                        "attention: change default password & enable firewall".to_string()
                    } else if !self.snap.ufw_active {
                        "recommended: review firewall & SSH".to_string()
                    } else {
                        "recommended first step".to_string()
                    },
                    Glyph::Next,
                    RowAction::NextStep,
                );
                push(
                    "Pick Theme & Wallpaper".to_string(),
                    format!("active: {} (17 built-in themes)", self.snap.theme_name),
                    Glyph::Palette,
                    RowAction::Delegate(DelegateAction::OpenThemePicker),
                );
                push(
                    "Try Local AI Console (Alt+`)".to_string(),
                    if self.snap.local_llm_present {
                        "Qwen3.5-0.8B ready · offline chat, MCP & voice".to_string()
                    } else {
                        "drop-down local AI console (0.8B downloadable)".to_string()
                    },
                    Glyph::Terminal,
                    RowAction::Delegate(DelegateAction::OpenAiConsole),
                );
                push(
                    "Open Help & Manual".to_string(),
                    "shortcuts, studios & 12-chapter guide".to_string(),
                    Glyph::Book,
                    RowAction::Delegate(DelegateAction::OpenLearn),
                );
                push(
                    "Finish & Enter Desktop".to_string(),
                    "dismiss first-run (reopen anytime in Settings)".to_string(),
                    Glyph::Check,
                    RowAction::FinishSetup,
                );
            }
            StepId::Security => {
                let pw_detail = if self.snap.default_password_risk {
                    "WARNING: default password may still be active".to_string()
                } else {
                    format!("account: {}", self.snap.username)
                };
                push(
                    "Change Account Password".to_string(),
                    pw_detail,
                    Glyph::Key,
                    RowAction::Delegate(DelegateAction::ChangePassword),
                );
                push(
                    if self.snap.ufw_active {
                        "Disable Firewall (UFW)".to_string()
                    } else {
                        "Enable Firewall (UFW)".to_string()
                    },
                    if self.snap.ufw_active {
                        "active · blocks unsolicited incoming traffic".to_string()
                    } else {
                        "inactive · recommended (note: LAN Share uses local ports)".to_string()
                    },
                    Glyph::Shield,
                    RowAction::ToggleUfw,
                );
                push(
                    "SSH Remote Login".to_string(),
                    format!(
                        "{} · {} authorized key(s)",
                        if self.snap.ssh_enabled {
                            "enabled"
                        } else {
                            "disabled"
                        },
                        self.snap.ssh_keys_count
                    ),
                    Glyph::Terminal,
                    RowAction::Delegate(DelegateAction::OpenSsh),
                );
                push(
                    "Remote Desktop (VNC)".to_string(),
                    if self.snap.vnc_running {
                        "running on localhost:5900".to_string()
                    } else {
                        "off (on-demand only)".to_string()
                    },
                    Glyph::Display,
                    RowAction::Delegate(DelegateAction::OpenVnc),
                );
                push(
                    "Screen Lock & Idle Timeouts".to_string(),
                    "configure swayidle & swaylock".to_string(),
                    Glyph::Lock,
                    RowAction::Delegate(DelegateAction::OpenIdle),
                );
            }
            StepId::Connectivity => {
                push(
                    "Configure Wi-Fi Networks".to_string(),
                    self.snap.connection_summary.clone(),
                    Glyph::Wifi,
                    RowAction::Delegate(DelegateAction::OpenNet),
                );
                if self.snap.bt_present {
                    push(
                        "Pair Bluetooth Devices".to_string(),
                        if self.snap.bt_powered {
                            "radio on".to_string()
                        } else {
                            "radio off".to_string()
                        },
                        Glyph::Bluetooth,
                        RowAction::Delegate(DelegateAction::OpenBluetooth),
                    );
                }
                push(
                    "Configure Private DNS".to_string(),
                    "Cloudflare, Quad9, AdGuard or custom".to_string(),
                    Glyph::Globe,
                    RowAction::Delegate(DelegateAction::OpenDns),
                );
                push(
                    "Configure VPN (WireGuard / OpenVPN)".to_string(),
                    format!("{} profile(s) configured", self.snap.vpn_count),
                    Glyph::Shield,
                    RowAction::Delegate(DelegateAction::OpenVpn),
                );
            }
            StepId::Personalization => {
                push(
                    "Choose Theme & Wallpaper".to_string(),
                    format!("active: {}", self.snap.theme_name),
                    Glyph::Theme,
                    RowAction::Delegate(DelegateAction::OpenThemePicker),
                );
                push(
                    "Timezone & Network Clock".to_string(),
                    format!(
                        "{} · NTP {}",
                        self.snap.timezone,
                        if self.snap.ntp_synced {
                            "synced"
                        } else {
                            "pending"
                        }
                    ),
                    Glyph::Clock,
                    RowAction::Delegate(DelegateAction::OpenTz),
                );
                push(
                    "Language & Region (Locale)".to_string(),
                    format!("{} (applies next login)", self.snap.locale),
                    Glyph::Globe,
                    RowAction::Delegate(DelegateAction::OpenLocale),
                );
                push(
                    "Keyboard Layout".to_string(),
                    format!("active: {}", self.snap.keymap),
                    Glyph::Keyboard,
                    RowAction::Delegate(DelegateAction::OpenLayout),
                );
                if self.snap.touchpad_present {
                    push(
                        "Touchpad & Natural Scrolling".to_string(),
                        "tap-to-click, scroll direction, speed".to_string(),
                        Glyph::Sliders,
                        RowAction::Delegate(DelegateAction::OpenTouchpad),
                    );
                }
            }
            StepId::Hardware => {
                push(
                    "Test Speakers (Stereo Chime)".to_string(),
                    self.snap.audio_sink.clone(),
                    Glyph::Volume,
                    RowAction::PlaySpeakerChime,
                );
                let mic_detail = match self.mic_peak {
                    Some(pk) => format!(
                        "last peak {:.0}% · {}",
                        pk * 100.0,
                        if pk > 0.03 {
                            "signal detected"
                        } else {
                            "very quiet — check mute"
                        }
                    ),
                    None => format!(
                        "record 3s sample · mic {}",
                        if self.snap.mic_muted {
                            "MUTED"
                        } else {
                            "active"
                        }
                    ),
                };
                push(
                    "Test Microphone (3s Record)".to_string(),
                    mic_detail,
                    Glyph::Mic,
                    RowAction::RecordMic,
                );
                if self.mic_sample_path.is_some() {
                    push(
                        "Play Back Mic Recording".to_string(),
                        "hear what your microphone captured".to_string(),
                        Glyph::Play,
                        RowAction::PlaybackMic,
                    );
                }
                if let Some(dev) = &self.snap.webcam_device {
                    push(
                        "Test Camera Live Preview".to_string(),
                        format!("detected {dev} (q closes preview)"),
                        Glyph::Camera,
                        RowAction::PreviewCamera(dev.clone()),
                    );
                }
                if self.snap.touch_present {
                    push(
                        "Verify Touchscreen Tap".to_string(),
                        if self.touch_verified {
                            "touch verified".to_string()
                        } else {
                            "tap or click this row to confirm touch input".to_string()
                        },
                        Glyph::Sparkle,
                        RowAction::TouchConfirm,
                    );
                }
                push(
                    "External Display & Scale".to_string(),
                    format!(
                        "{} ({} active)",
                        self.snap.display_summary, self.snap.display_count
                    ),
                    Glyph::Display,
                    RowAction::Delegate(DelegateAction::OpenDisplay),
                );
                push(
                    "Audio Output & Input Mixer".to_string(),
                    "switch speakers, headphones or BT sink".to_string(),
                    Glyph::Sliders,
                    RowAction::Delegate(DelegateAction::OpenAudio),
                );
            }
            StepId::Software => {
                for bundle in BUNDLES {
                    let selected = self.selected_bundles.contains(bundle.id);
                    let status = self
                        .snap
                        .bundles
                        .iter()
                        .find(|b| b.id == bundle.id)
                        .map(|b| b.label())
                        .unwrap_or_else(|| "Available".to_string());
                    let mark = if selected { "[x]" } else { "[ ]" };
                    push(
                        format!("{mark} {} (~{} MB)", bundle.name, bundle.est_mb),
                        format!("{status} · {}", bundle.summary),
                        Glyph::Box,
                        RowAction::ToggleBundle(bundle.id),
                    );
                }
                push(
                    format!(
                        "Install Selected Bundles ({} chosen)",
                        self.selected_bundles.len()
                    ),
                    if self.snap.online {
                        format!("{:.1} GiB free on /", self.snap.root_free_gb)
                    } else {
                        "connect to Wi-Fi in Step 3 first".to_string()
                    },
                    Glyph::Download,
                    RowAction::InstallSelectedBundles,
                );
                push(
                    "Open Software Catalog & Updates".to_string(),
                    "curated apps, installed packages & APT updates".to_string(),
                    Glyph::Search,
                    RowAction::Delegate(DelegateAction::OpenPkg),
                );
                push(
                    "Default Applications".to_string(),
                    format!("browser: {}", self.snap.default_browser),
                    Glyph::Desktop,
                    RowAction::Delegate(DelegateAction::OpenDefaultApps),
                );
            }
            StepId::Privacy => {
                push(
                    "AI Posture: Local-Only Offline".to_string(),
                    if self.snap.local_llm_present {
                        "Qwen3.5-0.8B ready · zero cloud traffic".to_string()
                    } else {
                        "prefer offline model (fetch in Software step)".to_string()
                    },
                    Glyph::Sparkle,
                    RowAction::SetAiPosture("local"),
                );
                push(
                    "AI Posture: Cloud Coding Agents".to_string(),
                    format!("current default: {}", self.snap.default_agent),
                    Glyph::Globe,
                    RowAction::SetAiPosture("opencode"),
                );
                push(
                    if self.snap.clipboard_enabled {
                        "Disable & Wipe Clipboard History".to_string()
                    } else {
                        "Enable Clipboard History".to_string()
                    },
                    if self.snap.clipboard_enabled {
                        "currently saving history (Alt+Ctrl+V)".to_string()
                    } else {
                        "currently disabled (no history stored)".to_string()
                    },
                    Glyph::Clipboard,
                    RowAction::ToggleClipboard,
                );
                push(
                    "Toggle Default Microphone Mute".to_string(),
                    if self.snap.mic_muted {
                        "currently muted (Alt+Shift+M)".to_string()
                    } else {
                        "currently unmuted (Alt+Shift+M)".to_string()
                    },
                    Glyph::Mic,
                    RowAction::ToggleMicMute,
                );
                push(
                    if self.snap.automount_enabled {
                        "Disable USB Auto-Mount".to_string()
                    } else {
                        "Enable USB Auto-Mount".to_string()
                    },
                    if self.snap.automount_enabled {
                        "USB drives mount automatically".to_string()
                    } else {
                        "manual mount only in Files".to_string()
                    },
                    Glyph::Disk,
                    RowAction::ToggleAutomount,
                );
                push(
                    "Notifications & Do Not Disturb".to_string(),
                    "configure timeout & DND".to_string(),
                    Glyph::Bell,
                    RowAction::Delegate(DelegateAction::OpenNotifySettings),
                );
            }
            StepId::Protection => {
                let profile_dest = self
                    .snap
                    .backup_drives
                    .first()
                    .map(|(_, p, _)| p.clone())
                    .unwrap_or_else(|| {
                        let home = std::env::var("HOME")
                            .map(PathBuf::from)
                            .unwrap_or_else(|_| PathBuf::from("/tmp"));
                        home.join("Backups")
                    });
                push(
                    "Create Encrypted Profile Backup".to_string(),
                    format!("saves .tar.zst.gpg to {}", profile_dest.display()),
                    Glyph::Shield,
                    RowAction::ProfileBackup(profile_dest),
                );
                for (label, mp, avail) in &self.snap.backup_drives {
                    push(
                        format!("Full System Backup to {label}"),
                        format!("{avail:.1} GiB free at {}", mp.display()),
                        Glyph::Disk,
                        RowAction::Delegate(DelegateAction::SystemBackup(mp.clone())),
                    );
                }
                push(
                    "Configure Auxiliary Swap".to_string(),
                    format!(
                        "{:.1} GiB RAM + zram · aux swap {}",
                        self.snap.memory_gib,
                        if self.snap.aux_swap_configured {
                            "configured"
                        } else {
                            "not set"
                        }
                    ),
                    Glyph::Chip,
                    RowAction::Delegate(DelegateAction::OpenSwap),
                );
                push(
                    "Free Disk Space & Caches".to_string(),
                    format!("{:.1} GiB free on /", self.snap.root_free_gb),
                    Glyph::Trash,
                    RowAction::Delegate(DelegateAction::OpenClean),
                );
                push(
                    "Finish Setup Assistant".to_string(),
                    "mark first-run complete & enter desktop".to_string(),
                    Glyph::Check,
                    RowAction::FinishSetup,
                );
            }
        }

        self.actions = actions;
        self.list.set_rows(rows);
    }

    fn execute_selected(&mut self) -> Outcome {
        let Some(idx) = self.list.selected_index() else {
            return Outcome::Continue;
        };
        let Some(act) = self.actions.get(idx).cloned() else {
            return Outcome::Continue;
        };

        match act {
            RowAction::Delegate(d) => {
                self.pending_delegate = Some(d);
                return Outcome::Done(hayato_ui::app::exit::OK);
            }
            RowAction::NextStep => {
                self.state
                    .mark(self.step, StepStatus::Done, StepSource::User);
                self.save_state();
                if let Some(next) = self.step.next() {
                    self.go_step(next);
                }
            }
            RowAction::ToggleUfw => {
                if self.job_rx.is_some() {
                    self.set_status(ColorRole::Warn, "Another operation is already running…");
                    return Outcome::Consumed;
                }
                let currently_active = self.snap.ufw_active;
                let (tx, rx) = mpsc::channel();
                self.job_rx = Some(rx);
                self.spinner_idx = 0;
                let label = if currently_active {
                    "Disabling firewall (UFW)…".to_string()
                } else {
                    "Enabling firewall (UFW)…".to_string()
                };
                self.set_status(ColorRole::Accent, format!("{} {label}", BRAILLE_SPINNER[0]));
                self.job_label = Some(label);
                let _ = std::thread::Builder::new()
                    .name("hayato-setup-ufw".into())
                    .spawn(move || {
                        let _ = tx.send(SetupJobMsg::UfwToggled(backup::toggle_ufw(
                            currently_active,
                        )));
                    });
            }
            RowAction::PlaySpeakerChime => match hardware::play_speaker_chime() {
                Ok(msg) => self.set_status(ColorRole::Ok, msg),
                Err(e) => self.set_status(ColorRole::Danger, e),
            },
            RowAction::RecordMic => {
                if self.job_rx.is_some() {
                    self.set_status(ColorRole::Warn, "Another operation is already running…");
                    return Outcome::Consumed;
                }
                let (tx, rx) = mpsc::channel();
                self.job_rx = Some(rx);
                self.spinner_idx = 0;
                let label = "Recording 3s microphone sample…".to_string();
                self.set_status(ColorRole::Accent, format!("{} {label}", BRAILLE_SPINNER[0]));
                self.job_label = Some(label);
                let _ = std::thread::Builder::new()
                    .name("hayato-setup-mic".into())
                    .spawn(move || {
                        let _ = tx.send(SetupJobMsg::MicRecorded(hardware::record_mic_sample()));
                    });
            }
            RowAction::PlaybackMic => {
                if let Some(path) = &self.mic_sample_path {
                    match hardware::playback_mic_sample(path) {
                        Ok(msg) => self.set_status(ColorRole::Ok, msg),
                        Err(e) => self.set_status(ColorRole::Danger, e),
                    }
                }
            }
            RowAction::PreviewCamera(dev) => match hardware::preview_camera(&dev) {
                Ok(msg) => self.set_status(ColorRole::Ok, msg),
                Err(e) => self.set_status(ColorRole::Danger, e),
            },
            RowAction::TouchConfirm => {
                self.touch_verified = true;
                self.state
                    .mark(StepId::Hardware, StepStatus::Done, StepSource::User);
                self.save_state();
                self.set_status(ColorRole::Ok, "Touchscreen input confirmed!");
                self.rebuild_rows();
            }
            RowAction::ToggleBundle(id) => {
                if !self.selected_bundles.remove(id) {
                    self.selected_bundles.insert(id);
                }
                self.rebuild_rows();
            }
            RowAction::InstallSelectedBundles => {
                if self.selected_bundles.is_empty() {
                    self.set_status(
                        ColorRole::Warn,
                        "Select at least one bundle first (Enter toggles)",
                    );
                } else if !self.snap.online {
                    self.set_status(
                        ColorRole::Warn,
                        "Offline — connect to Wi-Fi in Step 3 before installing",
                    );
                } else {
                    let ids: Vec<&'static str> = self.selected_bundles.iter().copied().collect();
                    self.pending_delegate = Some(DelegateAction::InstallBundles(ids));
                    return Outcome::Done(hayato_ui::app::exit::OK);
                }
            }
            RowAction::SetAiPosture(posture) => match backup::set_default_ai_posture(posture) {
                Ok(msg) => {
                    self.snap.default_agent = posture.to_string();
                    self.state
                        .mark(StepId::Privacy, StepStatus::Done, StepSource::User);
                    self.save_state();
                    self.set_status(ColorRole::Ok, msg);
                    self.rebuild_rows();
                }
                Err(e) => self.set_status(ColorRole::Danger, e),
            },
            RowAction::ToggleClipboard => {
                match backup::set_clipboard_enabled(!self.snap.clipboard_enabled) {
                    Ok(msg) => {
                        self.snap.clipboard_enabled = !self.snap.clipboard_enabled;
                        self.state
                            .mark(StepId::Privacy, StepStatus::Done, StepSource::User);
                        self.save_state();
                        self.set_status(ColorRole::Ok, msg);
                        self.rebuild_rows();
                    }
                    Err(e) => self.set_status(ColorRole::Danger, e),
                }
            }
            RowAction::ToggleMicMute => match backup::toggle_mic_mute() {
                Ok(msg) => {
                    self.snap.mic_muted = !self.snap.mic_muted;
                    self.set_status(ColorRole::Ok, msg);
                    self.rebuild_rows();
                }
                Err(e) => self.set_status(ColorRole::Danger, e),
            },
            RowAction::ToggleAutomount => {
                match backup::set_automount_enabled(!self.snap.automount_enabled) {
                    Ok(msg) => {
                        self.snap.automount_enabled = !self.snap.automount_enabled;
                        self.set_status(ColorRole::Ok, msg);
                        self.rebuild_rows();
                    }
                    Err(e) => self.set_status(ColorRole::Danger, e),
                }
            }
            RowAction::ProfileBackup(dest) => {
                if self.job_rx.is_some() {
                    self.set_status(ColorRole::Warn, "Another operation is already running…");
                    return Outcome::Consumed;
                }
                let (tx, rx) = mpsc::channel();
                self.job_rx = Some(rx);
                self.spinner_idx = 0;
                let label = "Creating encrypted profile backup…".to_string();
                self.set_status(ColorRole::Accent, format!("{} {label}", BRAILLE_SPINNER[0]));
                self.job_label = Some(label);
                let _ = std::thread::Builder::new()
                    .name("hayato-setup-backup".into())
                    .spawn(move || {
                        let _ = tx.send(SetupJobMsg::ProfileBackedUp(backup::run_profile_backup(
                            &dest,
                        )));
                    });
            }
            RowAction::FinishSetup => {
                if !self.snap.default_password_risk {
                    self.state
                        .mark(self.step, StepStatus::Done, StepSource::User);
                }
                return self.request_finish();
            }
        }
        Outcome::Consumed
    }

    fn summary_lines(&self) -> Vec<String> {
        let s = &self.snap;
        if !s.loaded {
            let sp = BRAILLE_SPINNER[self.spinner_idx % BRAILLE_SPINNER.len()];
            return vec![format!(
                "{sp} Discovering hardware and current system settings…"
            )];
        }
        match self.step {
            StepId::Welcome => vec![
                format!(
                    "{} ({}) · Linux {} · {:.1} GiB RAM",
                    s.board, s.hostname, s.kernel, s.memory_gib
                ),
                format!(
                    "Provisioning: {} · Boot: {} · Hayato {}",
                    s.provisioning, s.boot_type, s.version
                ),
                "Every step is optional & resumable. Press Tab for next, or Enter to run an action."
                    .to_string(),
            ],
            StepId::Security => vec![
                format!(
                    "Root disk: {} ({}) · Firewall: {} · SSH: {}",
                    s.root_fstype,
                    if s.root_encrypted {
                        "LUKS encrypted"
                    } else {
                        "unencrypted ext4"
                    },
                    if s.ufw_active { "active" } else { "inactive" },
                    if s.ssh_enabled { "on" } else { "off" }
                ),
                if s.default_password_risk {
                    "Alert: pre-built image default password detected — change it below."
                        .to_string()
                } else {
                    "Account password configured · admin tasks ask for it once per window."
                        .to_string()
                },
            ],
            StepId::Connectivity => vec![
                format!(
                    "Network: {} · Bluetooth: {} · VPNs: {}",
                    s.connection_summary,
                    if !s.bt_present {
                        "no adapter"
                    } else if s.bt_powered {
                        "on"
                    } else {
                        "off"
                    },
                    s.vpn_count
                ),
                "Tip: connect Wi-Fi here if you want to install Software bundles in Step 6."
                    .to_string(),
            ],
            StepId::Personalization => vec![
                format!(
                    "Theme: {} · Locale: {} · TZ: {} · Keys: {}",
                    s.theme_name, s.locale, s.timezone, s.keymap
                ),
                if s.installed_fresh {
                    "Fresh installer already configured locale, timezone & keyboard — tweak anytime."
                        .to_string()
                } else {
                    "Pre-built image defaults active — confirm your timezone, language & theme."
                        .to_string()
                },
            ],
            StepId::Hardware => vec![
                format!(
                    "Audio: {} · Camera: {} · Touch: {}",
                    s.audio_sink,
                    s.webcam_device.as_deref().unwrap_or("none"),
                    if s.touch_present { "yes" } else { "no" }
                ),
                format!(
                    "Displays: {} ({} active) — run quick self-tests below.",
                    s.display_summary, s.display_count
                ),
            ],
            StepId::Software => vec![
                format!(
                    "Disk free: {:.1} GiB · Network: {} · Browser: {}",
                    s.root_free_gb,
                    if s.online { "online" } else { "offline" },
                    s.default_browser
                ),
                "Press Enter on bundles to toggle [x], then select Install Selected Bundles."
                    .to_string(),
            ],
            StepId::Privacy => {
                vec![
                format!(
                    "AI: {} (local LLM: {}, Whisper: {}) · Clipboard: {}",
                    s.default_agent,
                    if s.local_llm_present { "ready" } else { "not fetched" },
                    if s.whisper_present { "ready" } else { "not fetched" },
                    if s.clipboard_enabled { "on" } else { "off" }
                ),
                "Local AI & Share run on-device with zero cloud daemon; Translate uses web APIs."
                    .to_string(),
            ]
            }
            StepId::Protection => vec![
                format!(
                    "Backup drives: {} mounted · Existing backup: {} · Aux swap: {}",
                    s.backup_drives.len(),
                    if s.existing_backup_found {
                        "found"
                    } else {
                        "none"
                    },
                    if s.aux_swap_configured { "on" } else { "off" }
                ),
                backup::recovery_guidance(&s.boot_type).to_string(),
            ],
        }
    }

    fn compute_layout(
        &self,
        area: Rect,
        design: &Design,
        summary_len: usize,
        has_toast: bool,
    ) -> Option<SetupLayout> {
        if area.width < 52 || area.height < 14 {
            return None;
        }
        let wide = area.width >= DUAL_PANE_MIN_WIDTH;
        // The card's inner rect is the block's inner rect: the border plus the
        // design's horizontal padding. Deriving it here from the same block the
        // draw uses keeps hit-testing and the drawn card from drifting apart.
        let inner = |rect: Rect| design.block(Border::Rounded).inner(rect);
        let (left, right, rail_inner, card_inner) = if wide {
            let (left_r, right_opt) = split_panes(area, 22, 26);
            let right_r = right_opt.unwrap_or(area);
            (left_r, right_r, inner(left_r), inner(right_r))
        } else {
            (Rect::default(), area, Rect::default(), inner(area))
        };

        let px = card_inner.x + 1;
        let pw = card_inner.width.saturating_sub(2);
        let mut rail_hits = Vec::new();
        let mut tab_hits = Vec::new();
        let tab_y = card_inner.y;

        let subtitle_y = if wide {
            for (i, ry) in (rail_inner.y..rail_inner.bottom())
                .take(StepId::ALL.len())
                .enumerate()
            {
                rail_hits.push((i, Rect::new(rail_inner.x, ry, rail_inner.width, 1)));
            }
            card_inner.y
        } else {
            let mut tx = px;
            for (i, label) in COMPACT_STEP_LABELS.iter().enumerate() {
                let chip_w = (4 + label.chars().count()) as u16;
                if tx.saturating_add(chip_w) > px + pw {
                    break;
                }
                tab_hits.push((i, Rect::new(tx, tab_y, chip_w, 1)));
                tx = tx.saturating_add(chip_w + 1);
            }
            card_inner.y + 1
        };

        let summary_y = subtitle_y + 1;
        let max_summary_end = card_inner.bottom().saturating_sub(2);
        let drawn_summary =
            summary_len.min(max_summary_end.saturating_sub(summary_y) as usize) as u16;
        let mut py = summary_y + drawn_summary;
        if py < card_inner.bottom() {
            py += 1;
        }
        let reserve_toast = if has_toast { 2 } else { 0 };
        let list_h = card_inner.bottom().saturating_sub(py + reserve_toast);
        let rows_area = Rect::new(px, py, pw, list_h);
        let toast_y = has_toast
            .then(|| card_inner.bottom().saturating_sub(1))
            .filter(|&y| y >= py);

        Some(SetupLayout {
            wide,
            left,
            right,
            rail_inner,
            card_inner,
            tab_y,
            subtitle_y,
            summary_y,
            rows_area,
            toast_y,
            px,
            pw,
            rail_hits,
            tab_hits,
        })
    }

    fn step_mark(&self, step: StepId) -> (&'static str, ColorRole) {
        let health = step_health(step, &self.snap, &self.state);
        match (self.state.status(step), health) {
            (StepStatus::Done, StepHealth::Attention) => ("!", ColorRole::Warn),
            (StepStatus::Done, _) => ("\u{25cf}", ColorRole::Ok),
            (StepStatus::Skipped, _) => ("\u{2013}", ColorRole::Muted),
            (StepStatus::Pending, StepHealth::Attention) => ("!", ColorRole::Warn),
            (StepStatus::Pending, StepHealth::Ready) => ("\u{25cf}", ColorRole::Ok),
            (StepStatus::Pending, StepHealth::Pending) => ("\u{25cb}", ColorRole::Muted),
        }
    }
}

impl Screen for SetupScreen {
    fn header(&self) -> Option<&Header> {
        Some(&self.header)
    }

    fn keybar(&self) -> Option<&[KeyHint]> {
        Some(&self.keybar)
    }

    fn needs_tick(&self) -> Option<Duration> {
        if self.probe_rx.is_some() || self.job_rx.is_some() {
            Some(Duration::from_millis(80))
        } else {
            None
        }
    }

    fn phase(&self) -> Option<&'static str> {
        Some(match self.phase {
            SetupPhase::Probing => "probing",
            SetupPhase::Interactive => "interactive",
            SetupPhase::ConfirmFinish(_) => "confirm-finish",
        })
    }

    fn tick(&mut self) -> Outcome {
        if self.poll_probes() {
            return Outcome::Consumed;
        }
        if self.probe_rx.is_some() || self.job_rx.is_some() {
            self.spinner_idx = (self.spinner_idx + 1) % BRAILLE_SPINNER.len();
            if let Some(label) = self.job_label.clone() {
                let sp = BRAILLE_SPINNER[self.spinner_idx % BRAILLE_SPINNER.len()];
                self.set_status(ColorRole::Accent, format!("{sp} {label}"));
            }
            return Outcome::Consumed;
        }
        Outcome::Continue
    }

    fn draw(&mut self, ctx: &mut BodyCtx) {
        self.poll_probes();
        if let SetupPhase::ConfirmFinish(confirm) = &mut self.phase {
            confirm.render(ctx.area, ctx.buf, ctx.design);
            return;
        }
        let summary = self.summary_lines();
        let Some(layout) = self.compute_layout(
            ctx.area,
            ctx.design,
            summary.len(),
            self.status_msg.is_some(),
        ) else {
            self.rows_area.set(Rect::default());
            self.step_hits.borrow_mut().clear();
            return;
        };

        self.dual_pane.set(layout.wide);
        if !layout.wide {
            self.focus_rail = false;
        }

        if layout.wide {
            let progress = self.state.summary_badge();
            let rail_title = format!("Steps · {progress}");
            let rail_border = if self.focus_rail {
                ColorRole::Accent
            } else {
                ColorRole::SurfaceAlt
            };
            let rail = draw_card_with(
                ctx.buf,
                layout.left,
                ctx.design,
                Some(&rail_title),
                rail_border,
                ctx.design.style(TextStyle::Title),
            );
            debug_assert_eq!(rail, layout.rail_inner);

            for (i, rect) in &layout.rail_hits {
                let step = StepId::ALL[*i];
                let active = step == self.step;
                let (mark, mark_role) = self.step_mark(step);
                let prefix = if active { "\u{258e} " } else { "  " };
                let text_style = if active {
                    Style::default()
                        .fg(ctx.design.color(ColorRole::Accent))
                        .add_modifier(Modifier::BOLD)
                } else {
                    ctx.design.style(TextStyle::Body)
                };
                put(ctx.buf, rect.x, rect.y, prefix, 2, text_style);
                put(
                    ctx.buf,
                    rect.x + 2,
                    rect.y,
                    mark,
                    1,
                    Style::default().fg(ctx.design.color(mark_role)),
                );
                put_trunc(
                    ctx.buf,
                    rect.x + 4,
                    rect.y,
                    &format!("{} {}", i + 1, step.title()),
                    rect.width.saturating_sub(4),
                    text_style,
                );
            }
            if rail.height >= 16 {
                let mut ready_n = 0usize;
                let mut attn_n = 0usize;
                let mut skip_n = 0usize;
                for step in StepId::ALL {
                    match self.state.status(step) {
                        StepStatus::Done => ready_n += 1,
                        StepStatus::Skipped => skip_n += 1,
                        StepStatus::Pending => match step_health(step, &self.snap, &self.state) {
                            StepHealth::Ready => ready_n += 1,
                            StepHealth::Attention => attn_n += 1,
                            StepHealth::Pending => {}
                        },
                    }
                }
                let ly = rail.y + rail.height.saturating_sub(4);
                let dim = ctx.design.style(TextStyle::Dim);
                put_trunc(
                    ctx.buf,
                    rail.x + 1,
                    ly,
                    &format!("● {ready_n} ready  ! {attn_n} warn"),
                    rail.width.saturating_sub(2),
                    dim,
                );
                put_trunc(
                    ctx.buf,
                    rail.x + 1,
                    ly + 1,
                    &format!("– {skip_n} skipped"),
                    rail.width.saturating_sub(2),
                    dim,
                );
                put_trunc(
                    ctx.buf,
                    rail.x + 1,
                    ly + 2,
                    "Esc pause · f finish",
                    rail.width.saturating_sub(2),
                    dim,
                );
            }
            *self.step_hits.borrow_mut() = layout.rail_hits.clone();
        } else {
            *self.step_hits.borrow_mut() = layout.tab_hits.clone();
        }

        let pane_title = if layout.wide {
            format!("Step {}/8: {}", self.step.index() + 1, self.step.title())
        } else {
            format!(
                "Step {}/8: {} · {}",
                self.step.index() + 1,
                self.step.title(),
                self.state.summary_badge()
            )
        };
        let card_border = if layout.wide && self.focus_rail {
            ColorRole::SurfaceAlt
        } else {
            ColorRole::Accent
        };
        let card = draw_card_with(
            ctx.buf,
            layout.right,
            ctx.design,
            Some(&pane_title),
            card_border,
            ctx.design.style(TextStyle::Title),
        );
        debug_assert_eq!(card, layout.card_inner);

        if !layout.wide {
            for (i, rect) in &layout.tab_hits {
                let step = StepId::ALL[*i];
                let active = step == self.step;
                let (mark, mark_role) = self.step_mark(step);
                // Rule 9: the derived roles, never the raw `Dim`. `Muted` is
                // cleared against `Bg` and `SelectionText` against `Selection`,
                // so the chip sits on the background it is measured against.
                let bg = if active {
                    ctx.design.color(ColorRole::Selection)
                } else {
                    ctx.design.color(ColorRole::Bg)
                };
                let fg = if active {
                    ctx.design.color(ColorRole::SelectionText)
                } else {
                    ctx.design.color(ColorRole::Muted)
                };
                let mark_role = if active && mark_role == ColorRole::Muted {
                    ColorRole::SelectionDim
                } else {
                    mark_role
                };
                let chip_style = if active {
                    Style::default().fg(fg).bg(bg).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(fg).bg(bg)
                };
                let label = format!(" {}{}", i + 1, mark);
                let name = format!("{} ", COMPACT_STEP_LABELS[*i]);
                put(ctx.buf, rect.x, rect.y, " ", 1, chip_style);
                put(
                    ctx.buf,
                    rect.x + 1,
                    rect.y,
                    &format!("{}", i + 1),
                    1,
                    chip_style,
                );
                let _ = label;
                put(
                    ctx.buf,
                    rect.x + 2,
                    rect.y,
                    mark,
                    1,
                    Style::default().fg(ctx.design.color(mark_role)).bg(bg),
                );
                put(
                    ctx.buf,
                    rect.x + 3,
                    rect.y,
                    &name,
                    rect.width.saturating_sub(3),
                    chip_style,
                );
            }
        }

        put_trunc(
            ctx.buf,
            layout.px,
            layout.subtitle_y,
            self.step.subtitle(),
            layout.pw,
            Style::default()
                .fg(ctx.design.color(ColorRole::Accent))
                .add_modifier(Modifier::BOLD),
        );

        let max_summary_end = card.bottom().saturating_sub(2);
        for (py, line) in (layout.summary_y..max_summary_end).zip(summary) {
            put_trunc(
                ctx.buf,
                layout.px,
                py,
                &line,
                layout.pw,
                ctx.design.style(TextStyle::Dim),
            );
        }

        self.rows_area.set(layout.rows_area);
        self.rows_height.set(layout.rows_area.height);
        if layout.rows_area.height > 0 {
            self.list.render(
                layout.rows_area,
                ctx.buf,
                ctx.design,
                !(layout.wide && self.focus_rail),
            );
        }

        if let (Some(msg), Some(ty)) = (&self.status_msg, layout.toast_y) {
            put_trunc(
                ctx.buf,
                layout.px,
                ty,
                &format!("\u{2139} {msg}"),
                layout.pw,
                Style::default().fg(ctx.design.color(self.status_tone)),
            );
        }
    }

    fn hit(&self, area: Rect, x: u16, y: u16, design: &Design) -> Option<usize> {
        if x < area.x || x >= area.right() || y < area.y || y >= area.bottom() {
            return None;
        }
        let layout = self.compute_layout(
            area,
            design,
            self.summary_lines().len(),
            self.status_msg.is_some(),
        )?;
        for (i, rect) in layout.rail_hits.iter().chain(layout.tab_hits.iter()) {
            if x >= rect.x && x < rect.right() && y >= rect.y && y < rect.bottom() {
                return Some(1000 + *i);
            }
        }
        self.list.hit_row(layout.rows_area, x, y, design)
    }

    fn click(&mut self, row: Option<usize>) -> Outcome {
        let Some(r) = row else {
            return Outcome::Continue;
        };
        if r >= 1000 {
            if let Some(&step) = StepId::ALL.get(r - 1000) {
                self.go_step(step);
                self.focus_rail = false;
            }
            return Outcome::Consumed;
        }
        self.focus_rail = false;
        self.list.set_cursor(r);
        self.execute_selected()
    }

    fn event(&mut self, event: &Event, design: &Design) -> Outcome {
        if let Event::Mouse(mouse) = event {
            let synth = match mouse.kind {
                MouseEventKind::ScrollUp => KeyEvent::new(KeyCode::Up, KeyModifiers::NONE),
                MouseEventKind::ScrollDown => KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
                _ => return Outcome::Continue,
            };
            if self
                .list
                .handle(synth, self.rows_height.get().max(1), design)
                == ListAction::Moved
            {
                return Outcome::Consumed;
            }
        }
        Outcome::Continue
    }

    fn key(&mut self, key: KeyEvent, design: &Design) -> Outcome {
        if key.kind != KeyEventKind::Press {
            return Outcome::Continue;
        }
        if let SetupPhase::ConfirmFinish(confirm) = &mut self.phase {
            match confirm.handle(key) {
                hayato_ui::widgets::ConfirmAction::Chosen(1) => {
                    self.phase = SetupPhase::Interactive;
                    self.state.dismissed_first_run = true;
                    self.save_state();
                    return Outcome::Done(hayato_ui::app::exit::OK);
                }
                hayato_ui::widgets::ConfirmAction::Chosen(_)
                | hayato_ui::widgets::ConfirmAction::Cancelled => {
                    self.phase = SetupPhase::Interactive;
                    self.go_step(StepId::Security);
                    return Outcome::Consumed;
                }
                hayato_ui::widgets::ConfirmAction::None => return Outcome::Consumed,
            }
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let dual = self.dual_pane.get();
        let on_rail = dual && self.focus_rail;
        match key.code {
            KeyCode::Esc => {
                // Pause for later without setting dismissed_first_run.
                self.save_state();
                Outcome::Done(hayato_ui::app::exit::ESCAPE)
            }
            KeyCode::BackTab => {
                self.go_step(self.step.prev_wrap());
                Outcome::Consumed
            }
            KeyCode::Tab if !ctrl && !alt && shift => {
                self.go_step(self.step.prev_wrap());
                Outcome::Consumed
            }
            KeyCode::PageDown if ctrl && !alt => {
                self.go_step(self.step.next_wrap());
                Outcome::Consumed
            }
            KeyCode::PageUp if ctrl && !alt => {
                self.go_step(self.step.prev_wrap());
                Outcome::Consumed
            }
            KeyCode::Tab | KeyCode::Char(']') if !ctrl && !alt => {
                self.go_step(self.step.next_wrap());
                Outcome::Consumed
            }
            KeyCode::Char('[') if !ctrl && !alt => {
                self.go_step(self.step.prev_wrap());
                Outcome::Consumed
            }
            KeyCode::Left | KeyCode::Char('h') if !ctrl && !alt => {
                if dual {
                    self.focus_rail = true;
                } else {
                    self.go_step(self.step.prev_wrap());
                }
                Outcome::Consumed
            }
            KeyCode::Right | KeyCode::Char('l') if !ctrl && !alt => {
                if dual {
                    self.focus_rail = false;
                } else {
                    self.go_step(self.step.next_wrap());
                }
                Outcome::Consumed
            }
            KeyCode::Char(c @ '1'..='8') if !alt => {
                let idx = (c as usize) - ('1' as usize);
                if let Some(&step) = StepId::ALL.get(idx) {
                    self.go_step(step);
                    self.focus_rail = false;
                }
                Outcome::Consumed
            }
            KeyCode::Char('d' | 'D') if !ctrl && !alt => {
                self.state
                    .mark(self.step, StepStatus::Done, StepSource::User);
                self.save_state();
                if let Some(next) = self.step.next() {
                    self.go_step(next);
                } else {
                    self.set_status(ColorRole::Ok, "All steps reviewed! Press f to finish.");
                }
                Outcome::Consumed
            }
            KeyCode::Char('s' | 'S') if !ctrl && !alt => {
                self.state
                    .mark(self.step, StepStatus::Skipped, StepSource::User);
                self.save_state();
                if let Some(next) = self.step.next() {
                    self.go_step(next);
                } else {
                    self.set_status(
                        ColorRole::Warn,
                        "Skipped final step — press f to finish or ← to review.",
                    );
                }
                Outcome::Consumed
            }
            KeyCode::Char('f' | 'F') if !ctrl && !alt => self.request_finish(),
            KeyCode::Enter => {
                if on_rail {
                    self.focus_rail = false;
                    Outcome::Consumed
                } else {
                    self.execute_selected()
                }
            }
            KeyCode::Char(' ') if !ctrl && !alt => {
                if on_rail {
                    self.focus_rail = false;
                    Outcome::Consumed
                } else {
                    self.execute_selected()
                }
            }
            KeyCode::Up => {
                if on_rail {
                    self.go_step(self.step.prev_wrap());
                } else {
                    let _ = self.list.handle(key, self.rows_height.get().max(1), design);
                }
                Outcome::Consumed
            }
            KeyCode::Down => {
                if on_rail {
                    self.go_step(self.step.next_wrap());
                } else {
                    let _ = self.list.handle(key, self.rows_height.get().max(1), design);
                }
                Outcome::Consumed
            }
            KeyCode::Home if on_rail => {
                self.go_step(StepId::Welcome);
                Outcome::Consumed
            }
            KeyCode::End if on_rail => {
                self.go_step(StepId::Protection);
                Outcome::Consumed
            }
            KeyCode::PageUp | KeyCode::PageDown | KeyCode::Home | KeyCode::End => {
                let _ = self.list.handle(key, self.rows_height.get().max(1), design);
                Outcome::Consumed
            }
            KeyCode::Char('k') if !ctrl && !alt => {
                if on_rail {
                    self.go_step(self.step.prev_wrap());
                } else {
                    let _ = self.list.handle(key, self.rows_height.get().max(1), design);
                }
                Outcome::Consumed
            }
            KeyCode::Char('j') if !ctrl && !alt => {
                if on_rail {
                    self.go_step(self.step.next_wrap());
                } else {
                    let _ = self.list.handle(key, self.rows_height.get().max(1), design);
                }
                Outcome::Consumed
            }
            KeyCode::Char('p') if ctrl && !alt => {
                if on_rail {
                    self.go_step(self.step.prev_wrap());
                } else {
                    let _ = self.list.handle(key, self.rows_height.get().max(1), design);
                }
                Outcome::Consumed
            }
            KeyCode::Char('n') if ctrl && !alt => {
                if on_rail {
                    self.go_step(self.step.next_wrap());
                } else {
                    let _ = self.list.handle(key, self.rows_height.get().max(1), design);
                }
                Outcome::Consumed
            }
            _ => Outcome::Continue,
        }
    }
}

/// Headless status string for Settings & `hayato menu setup --status`.
pub fn status_summary() -> String {
    let st = SetupState::load();
    st.summary_badge()
}

/// Run the interactive Personal Setup Assistant with single-window inline
/// delegation to existing Hayato screens.
pub fn menu(
    args: &[String],
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    design: &Design,
) -> Result<i32, Failure> {
    let initial_step = args
        .iter()
        .position(|a| a == "--step")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| StepId::from_slug(s));

    let mut current_design = design.clone();
    let mut screen = SetupScreen::new(initial_step);

    loop {
        let rc = {
            let mut app = hayato_ui::App::new(
                Header::new("Hayato").subtitle(crate::tools::name(crate::tools::ToolId::Setup)),
            )
            .design(current_design.clone())
            .screen(&mut screen);
            app.run(terminal)
                .map_err(|e| Failure::new("setup assistant error", e.to_string()))?
        };

        let Some(delegate) = screen.pending_delegate.take() else {
            if rc == hayato_ui::app::exit::OK && screen.state.dismissed_first_run {
                let _ = Command::new("notify-send")
                    .args([
                        "-a",
                        "Hayato",
                        "Hayato ready",
                        "Press Alt+Space for menu or Alt+` for the local AI console.",
                    ])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
            }
            return Ok(rc);
        };

        run_delegate(delegate, terminal, &mut current_design, &mut screen)?;
        screen.start_async_probe();
    }
}

fn run_delegate(
    action: DelegateAction,
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    design: &mut Design,
    screen: &mut SetupScreen,
) -> Result<(), Failure> {
    match action {
        DelegateAction::OpenLearn => {
            let _ = crate::system::help::menu_tab(
                crate::system::help::HelpTab::Manual,
                terminal,
                design,
            );
        }
        DelegateAction::OpenAiConsole => {
            let _ = crate::system::agent_console::menu(&[], terminal, design);
        }
        DelegateAction::OpenThemePicker => {
            let rc = crate::system::theme_picker::menu(terminal, design);
            // Reload live design so the Setup Assistant immediately adopts the new theme!
            *design = Design::for_session(None);
            if matches!(rc, Ok(0)) {
                screen
                    .state
                    .mark(StepId::Personalization, StepStatus::Done, StepSource::User);
                screen.save_state();
            }
        }
        DelegateAction::OpenNet => {
            if matches!(crate::system::net::menu(terminal, design), Ok(0)) {
                screen
                    .state
                    .mark(StepId::Connectivity, StepStatus::Done, StepSource::User);
                screen.save_state();
            }
        }
        DelegateAction::OpenBluetooth => {
            let _ = crate::system::bluetooth::menu(terminal, design);
        }
        DelegateAction::OpenDns => {
            let _ = crate::system::dns::menu(terminal, design);
        }
        DelegateAction::OpenSsh => {
            let _ = crate::system::ssh::menu(terminal, design);
        }
        DelegateAction::OpenVnc => {
            let _ = crate::system::vnc::menu(terminal, design);
        }
        DelegateAction::OpenIdle => {
            if let Ok(Some(msg)) = crate::system::settings::run_key("idle", terminal, design) {
                screen.set_status(ColorRole::Ok, msg);
            }
        }
        DelegateAction::OpenTz => {
            if matches!(crate::system::tz::menu(terminal, design), Ok(0)) {
                screen
                    .state
                    .mark(StepId::Personalization, StepStatus::Done, StepSource::User);
                screen.save_state();
            }
        }
        DelegateAction::OpenLayout => {
            let _ = crate::system::layout::menu(terminal, design);
        }
        DelegateAction::OpenLocale => {
            if let Ok(Some(msg)) = crate::system::settings::run_key("locale", terminal, design) {
                screen.set_status(ColorRole::Ok, msg);
            }
        }
        DelegateAction::OpenTouchpad => {
            if let Ok(Some(msg)) = crate::system::settings::run_key("touchpad", terminal, design) {
                screen.set_status(ColorRole::Ok, msg);
            }
        }
        DelegateAction::OpenDisplay => {
            let _ = crate::system::display::menu(terminal, design);
        }
        DelegateAction::OpenAudio => {
            let _ = crate::system::audio::menu(terminal, design);
        }
        DelegateAction::OpenPkg => {
            let _ = crate::system::software::menu_with_args(&[], terminal, design);
        }
        DelegateAction::OpenDefaultApps => {
            if let Ok(Some(msg)) =
                crate::system::settings::run_key("default-apps", terminal, design)
            {
                screen.set_status(ColorRole::Ok, msg);
            }
        }
        DelegateAction::OpenNotifySettings => {
            if let Ok(Some(msg)) = crate::system::settings::run_key("notify", terminal, design) {
                screen.set_status(ColorRole::Ok, msg);
            }
        }
        DelegateAction::OpenSwap => {
            let _ = crate::system::swap::menu(terminal, design);
        }
        DelegateAction::OpenClean => {
            let _ = crate::system::clean::menu(terminal, design);
        }
        DelegateAction::ChangePassword => {
            if let Ok(Some(msg)) = crate::system::settings::run_key("password", terminal, design) {
                if msg == "Password changed" {
                    screen.state.password_verified = true;
                    screen
                        .state
                        .mark(StepId::Security, StepStatus::Done, StepSource::User);
                    screen.save_state();
                    screen.set_status(ColorRole::Ok, msg);
                } else {
                    screen.set_status(ColorRole::Warn, msg);
                }
            }
        }
        DelegateAction::OpenVpn => {
            let _ = crate::system::vpn::menu(terminal, design);
        }
        DelegateAction::InstallBundles(ids) => {
            let apt_pkgs = bundles::apt_packages(&ids);
            if !apt_pkgs.is_empty()
                && let Ok(crate::system::pkg_guard::Verdict::Block(lines)) =
                    crate::system::pkg_guard::check_install(&apt_pkgs)
            {
                screen.set_status(
                    ColorRole::Danger,
                    format!(
                        "Blocked for safety: {}",
                        crate::system::pkg_guard::summary(&lines)
                    ),
                );
                return Ok(());
            }
            if let Some(script) = bundles::build_install_script(&ids) {
                // The script's `sudo -n` runs on the primed timestamp.
                if script.contains("sudo -n") {
                    let req = crate::system::privileged::PrivRequest::new(
                        "Setup",
                        "Install the selected bundles",
                        "Installing software changes the system for every user.",
                    )
                    .run("apt-get update")
                    .run("apt-get install --no-install-recommends …");
                    if let Err(refusal) = crate::system::privileged::ensure(&req) {
                        screen.set_status(ColorRole::Warn, refusal.message());
                        return Ok(());
                    }
                }
                if run_interactive_cmd(terminal, "sh", &["-c", &script]) {
                    screen.selected_bundles.clear();
                    screen
                        .state
                        .mark(StepId::Software, StepStatus::Done, StepSource::User);
                    screen.save_state();
                    screen.set_status(ColorRole::Ok, "Finished installing selected bundles");
                } else {
                    screen.set_status(
                        ColorRole::Danger,
                        "Bundle install failed — selection preserved for retry",
                    );
                }
            }
        }
        DelegateAction::SystemBackup(mp) => match backup::validate_system_backup_target(&mp) {
            Ok(target) => {
                let req = crate::system::privileged::PrivRequest::new(
                    "Setup",
                    format!("Back up the system to {}", target.display()),
                    "A system backup reads every file, so it needs administrator rights.",
                )
                .run("backup-system.sh");
                if let Err(refusal) = crate::system::privileged::ensure(&req) {
                    screen.set_status(ColorRole::Warn, refusal.message());
                    return Ok(());
                }
                let cmd = format!(
                    "sudo -n /usr/libexec/hayato/backup-system.sh \"{}\"; rc=$?; echo; read -r -p 'Press Enter to return...' _; exit $rc",
                    target.display()
                );
                if run_interactive_cmd(terminal, "sh", &["-c", &cmd]) {
                    screen
                        .state
                        .mark(StepId::Protection, StepStatus::Done, StepSource::User);
                    screen.save_state();
                    screen.set_status(
                        ColorRole::Ok,
                        format!("System backup finished: {}", target.display()),
                    );
                } else {
                    screen.set_status(
                        ColorRole::Danger,
                        format!("System backup failed for {}", target.display()),
                    );
                }
            }
            Err(e) => screen.set_status(ColorRole::Danger, e),
        },
    }
    Ok(())
}

/// Temporarily hand the terminal to a full-screen CLI tool (`nmtui`, `apt-get`,
/// `backup-system.sh`), then restore Ratatui cleanly.
fn run_interactive_cmd(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    program: &str,
    args: &[&str],
) -> bool {
    let _ = ratatui::crossterm::terminal::disable_raw_mode();
    let _ = ratatui::crossterm::execute!(
        terminal.backend_mut(),
        ratatui::crossterm::event::PopKeyboardEnhancementFlags,
        ratatui::crossterm::event::DisableMouseCapture,
        ratatui::crossterm::cursor::Show,
        ratatui::crossterm::terminal::LeaveAlternateScreen
    );
    let ok = Command::new(program)
        .args(args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .is_ok_and(|s| s.success());
    let _ = ratatui::crossterm::execute!(
        terminal.backend_mut(),
        ratatui::crossterm::terminal::EnterAlternateScreen,
        ratatui::crossterm::event::EnableMouseCapture,
        ratatui::crossterm::event::PushKeyboardEnhancementFlags(
            ratatui::crossterm::event::KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
        ),
        ratatui::crossterm::cursor::Hide
    );
    let _ = ratatui::crossterm::terminal::enable_raw_mode();
    let _ = terminal.clear();
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::buffer::Buffer;

    fn k(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn setup_step_navigation_wraps_and_resets_cursor() {
        let design = Design::solarized();
        let mut s = SetupScreen::for_snapshot();
        s.step = StepId::Personalization;
        s.rebuild_rows();
        let _ = s.key(k(KeyCode::Down), &design);
        assert_eq!(s.list.selected_index(), Some(1));

        let _ = s.key(k(KeyCode::Tab), &design);
        assert_eq!(s.step, StepId::Hardware);
        assert_eq!(s.list.selected_index(), Some(0));

        // Wrap backwards from step 1 -> step 8 and forward from step 8 -> step 1.
        s.go_step(StepId::Welcome);
        let _ = s.key(k(KeyCode::Left), &design);
        assert_eq!(s.step, StepId::Protection);
        let _ = s.key(k(KeyCode::Right), &design);
        assert_eq!(s.step, StepId::Welcome);

        // Ctrl+Left / Alt+h must not trigger navigation; Ctrl+P/Ctrl+N navigate rows.
        let _ = s.key(
            KeyEvent::new(KeyCode::Right, KeyModifiers::CONTROL),
            &design,
        );
        assert_eq!(s.step, StepId::Welcome);
        let _ = s.key(
            KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL),
            &design,
        );
        assert_eq!(s.list.selected_index(), Some(1));
        let _ = s.key(
            KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL),
            &design,
        );
        assert_eq!(s.list.selected_index(), Some(0));

        // Pressing 'q' must not exit Setup (camera mpv preview uses 'q').
        assert_eq!(s.key(k(KeyCode::Char('q')), &design), Outcome::Continue);
    }

    #[test]
    fn setup_compact_tabs_and_toast_hit_test_stay_aligned() {
        let design = Design::solarized();
        let mut s = SetupScreen::for_snapshot();
        s.set_status(ColorRole::Warn, "Offline — connect Wi-Fi first");
        let area = Rect::new(0, 0, 80, 21);
        let mut buf = Buffer::empty(area);
        let mut ctx = BodyCtx {
            area,
            buf: &mut buf,
            design: &design,
        };
        s.draw(&mut ctx);

        // Compact step tabs appear inside top inner row of card.
        assert_eq!(s.hit(area, 3, 1, &design), Some(1000));
        // Clicking the status toast row on the bottom inner line must NOT hit a row.
        assert_eq!(s.hit(area, 5, area.bottom() - 2, &design), None);
    }

    #[test]
    fn setup_dual_pane_rail_focus_uses_up_down_and_left_right() {
        let design = Design::solarized();
        let mut s = SetupScreen::for_snapshot();
        let area = Rect::new(0, 0, 120, 30);
        let mut buf = Buffer::empty(area);
        let mut ctx = BodyCtx {
            area,
            buf: &mut buf,
            design: &design,
        };
        s.draw(&mut ctx);
        assert!(s.dual_pane.get());
        assert!(!s.focus_rail);

        // Left focuses the vertical step rail without changing steps.
        assert_eq!(s.key(k(KeyCode::Left), &design), Outcome::Consumed);
        assert!(s.focus_rail);
        assert_eq!(s.step, StepId::Welcome);

        // Up/Down on the rail walk the vertical step list (with wrap).
        assert_eq!(s.key(k(KeyCode::Down), &design), Outcome::Consumed);
        assert_eq!(s.step, StepId::Security);
        assert_eq!(s.key(k(KeyCode::Up), &design), Outcome::Consumed);
        assert_eq!(s.step, StepId::Welcome);
        assert_eq!(s.key(k(KeyCode::Up), &design), Outcome::Consumed);
        assert_eq!(s.step, StepId::Protection);

        // Right or Enter moves focus back to the right-hand action list.
        assert_eq!(s.key(k(KeyCode::Right), &design), Outcome::Consumed);
        assert!(!s.focus_rail);
        assert_eq!(s.key(k(KeyCode::Down), &design), Outcome::Consumed);
        assert_eq!(s.list.selected_index(), Some(1));

        // Ctrl+3 jumps straight to Step 3 (Connectivity) and focuses actions.
        assert_eq!(s.key(k(KeyCode::Left), &design), Outcome::Consumed);
        assert!(s.focus_rail);
        assert_eq!(
            s.key(
                KeyEvent::new(KeyCode::Char('3'), KeyModifiers::CONTROL),
                &design
            ),
            Outcome::Consumed
        );
        assert_eq!(s.step, StepId::Connectivity);
        assert!(!s.focus_rail);
    }
}
