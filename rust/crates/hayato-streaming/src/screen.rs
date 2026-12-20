//! The Hayato Streaming Studio screen (spec 028).
//!
//! A single-window studio: a persistent TV rail on wide grids, one phase-driven
//! main card, and one legend. All network, probe and ffmpeg work happens on
//! worker threads; `draw` only reads cached state and static tables.

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use hayato_ui::widgets::{BRAILLE_SPINNER, Input, InputAction, put, put_trunc};
use hayato_ui::{
    BodyCtx, ColorRole, Design, Glyph, Header, KeyHint, ListState, Outcome, Row, Screen, TextStyle,
    draw_card, draw_card_with, draw_gauge_with, draw_progress,
};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use crate::cast::{CastCommand, CastEvent, CastWorker};
use crate::media::Probe;
use crate::session::{CastStep, TransportSnapshot, format_duration, format_position};
use crate::ssdp::{self, Device};
use crate::store::{SavedSourceMode, StoredState};

pub const DUAL_PANE_MIN_WIDTH: u16 = 84;
pub const STUDIO_SIZE: (u16, u16) = (1140, 740);
const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceMode {
    File,
    Url,
}

impl SourceMode {
    pub fn label(self) -> &'static str {
        match self {
            SourceMode::File => "File",
            SourceMode::Url => "URL",
        }
    }

    pub fn other(self) -> Self {
        match self {
            SourceMode::File => SourceMode::Url,
            SourceMode::Url => SourceMode::File,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterStop {
    Source,
    ChooseTv,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetryTarget {
    Cast,
    Source,
    ChooseTv,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Discovering,
    ChooseTv,
    NoDevices,
    Source { mode: SourceMode },
    Casting { step: CastStep },
    Playing,
    Stopping { then: AfterStop },
    Failed { retry: RetryTarget },
}

impl Phase {
    pub fn name(&self) -> &'static str {
        match self {
            Phase::Discovering => "discovering",
            Phase::ChooseTv => "choose-tv",
            Phase::NoDevices => "no-devices",
            Phase::Source {
                mode: SourceMode::File,
            } => "source-file",
            Phase::Source {
                mode: SourceMode::Url,
            } => "source-url",
            Phase::Casting {
                step: CastStep::Probing,
            } => "casting-probe",
            Phase::Casting {
                step: CastStep::Serving,
            } => "casting-serving",
            Phase::Casting {
                step: CastStep::Remuxing,
            } => "casting-remux",
            Phase::Casting {
                step: CastStep::Transcoding,
            } => "casting-transcode",
            Phase::Casting {
                step: CastStep::Connecting,
            } => "casting-connect",
            Phase::Playing => "playing",
            Phase::Stopping { .. } => "stopping",
            Phase::Failed { .. } => "failed",
        }
    }

    fn casts(&self) -> bool {
        matches!(
            self,
            Phase::Casting { .. } | Phase::Playing | Phase::Stopping { .. }
        )
    }
}

enum DiscoverMsg {
    Found(Device),
    Done(Result<(), String>),
}

#[derive(Clone, Debug, Default)]
struct CastInfo {
    title: String,
    source_text: String,
    reason: String,
    mode_label: &'static str,
    url: String,
    probe: Option<Probe>,
}

fn probe_summary(probe: &Probe) -> String {
    let mut out = String::new();
    if !probe.container.is_empty() {
        out.push_str(&probe.container);
        out.push_str(" · ");
    }
    match probe.video_codec.as_deref() {
        Some(codec) => out.push_str(codec),
        None => out.push_str("no video"),
    }
    if !probe.audio_codecs.is_empty() {
        out.push_str(" · ");
        out.push_str(&probe.audio_codecs.join("+"));
    }
    out
}

pub struct StreamingScreen {
    phase: Phase,
    devices: Vec<Device>,
    tv_list: ListState,
    selected_tv: Option<String>,
    source_mode: SourceMode,
    input: Input,
    proxy: bool,
    recents: StoredState,
    recents_list: ListState,
    header: Header,
    keybar: Vec<KeyHint>,
    discovery_rx: Option<Receiver<DiscoverMsg>>,
    discovery_error: Option<String>,
    cast: Option<CastWorker>,
    cast_info: CastInfo,
    transport: TransportSnapshot,
    inline_error: Option<String>,
    error_text: String,
    spinner: usize,
    pointer_mode: bool,
    hit_boxes: Vec<(Rect, usize)>,
    tv_area: Cell<Rect>,
    recents_area: Cell<Rect>,
    progress_label: String,
    volume_label: String,
    position_label: String,
    cast_progress: Option<f64>,
    progress_detail: String,
    persist: bool,
}

impl StreamingScreen {
    pub fn new() -> Self {
        let mut recents = StoredState::load();
        recents.mark_dead_recents();
        let source_mode = match recents.source_mode {
            SavedSourceMode::File => SourceMode::File,
            SavedSourceMode::Url => SourceMode::Url,
        };
        let proxy = recents.proxy;
        let mut screen = Self {
            phase: Phase::Discovering,
            devices: Vec::new(),
            tv_list: ListState::new().with_empty("Searching…"),
            selected_tv: None,
            source_mode,
            input: Input::new(),
            proxy,
            recents,
            recents_list: ListState::new().with_empty("No recent files yet"),
            header: Header::new("Hayato").subtitle("Streaming"),
            keybar: Vec::new(),
            discovery_rx: None,
            discovery_error: None,
            cast: None,
            cast_info: CastInfo::default(),
            transport: TransportSnapshot::default(),
            inline_error: None,
            error_text: String::new(),
            spinner: 0,
            pointer_mode: false,
            hit_boxes: Vec::with_capacity(24),
            tv_area: Cell::new(Rect::default()),
            recents_area: Cell::new(Rect::default()),
            progress_label: String::from("—"),
            volume_label: String::new(),
            position_label: String::new(),
            cast_progress: None,
            progress_detail: String::new(),
            persist: true,
        };
        screen.refresh_recents_rows();
        screen.start_discovery();
        screen
    }

    pub fn phase_name(&self) -> &'static str {
        self.phase.name()
    }

    fn save_state(&self) {
        if self.persist {
            self.recents.save();
        }
    }

    fn set_phase(&mut self, next: Phase) {
        if self.phase == next {
            self.refresh_chrome();
            return;
        }
        self.phase = next;
        self.update_cast_phase();
        self.refresh_chrome();
    }

    fn update_cast_phase(&mut self) {
        if let Phase::Casting { step } = &self.phase {
            self.cast_info.mode_label = match step {
                CastStep::Probing => "probing",
                CastStep::Serving => "direct",
                CastStep::Remuxing => "remux",
                CastStep::Transcoding => "transcode",
                CastStep::Connecting => "connecting",
            };
        }
    }

    fn start_discovery(&mut self) {
        self.discovery_rx = None;
        self.discovery_error = None;
        let (tx, rx) = mpsc::channel();
        let spawn = std::thread::Builder::new()
            .name("hayato-ssdp".into())
            .spawn(move || {
                let result = ssdp::discover_into(DISCOVERY_TIMEOUT, |device| {
                    let _ = tx.send(DiscoverMsg::Found(device));
                });
                let _ = tx.send(DiscoverMsg::Done(result));
            });
        if spawn.is_ok() {
            self.discovery_rx = Some(rx);
        } else {
            self.discovery_error = Some("could not start SSDP scan".into());
        }
        self.phase = Phase::Discovering;
        self.refresh_chrome();
    }

    fn refresh_recents_rows(&mut self) {
        let mut rows = Vec::with_capacity(self.recents.recents.len());
        for (index, recent) in self.recents.recents.iter().enumerate() {
            let name = std::path::Path::new(&recent.path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| recent.path.clone());
            let detail = if recent.missing {
                format!("{}  (missing)  {}", index + 1, recent.path)
            } else {
                format!("{}  {}", index + 1, recent.path)
            };
            rows.push(Row::new(name).glyph(Glyph::Video).detail(detail));
        }
        self.recents_list.set_rows(rows);
    }

    fn refresh_tv_rows(&mut self) {
        let mut rows = Vec::with_capacity(self.devices.len());
        for device in &self.devices {
            let model = if device.is_lg() {
                "webOS".to_string()
            } else if device.model.is_empty() {
                "UPnP".to_string()
            } else {
                device.model.clone()
            };
            rows.push(
                Row::new(device.short_name().to_string())
                    .glyph(Glyph::Display)
                    .detail(format!("{} · {model}", device.ip_string())),
            );
        }
        self.tv_list.set_rows(rows);
        if let Some(selected) = &self.selected_tv
            && let Some(pos) = self
                .devices
                .iter()
                .position(|d| &d.udn == selected || &d.location == selected)
        {
            self.tv_list.select_index(pos);
        }
    }

    fn add_device(&mut self, device: Device) {
        let key = if device.udn.is_empty() {
            device.location.clone()
        } else {
            device.udn.clone()
        };
        if let Some(index) = self.devices.iter().position(|d| {
            (!d.udn.is_empty() && d.udn == device.udn)
                || (!device.udn.is_empty() && d.location == device.location)
                || (!d.location.is_empty() && d.location == device.location)
        }) {
            self.devices[index] = device;
        } else {
            self.devices.push(device);
        }
        if self.selected_tv.is_none() {
            if let Some(matched) = self
                .devices
                .iter()
                .find(|d| self.recents.last_tv_matches(&d.udn, &d.name))
            {
                self.selected_tv = Some(if matched.udn.is_empty() {
                    matched.location.clone()
                } else {
                    matched.udn.clone()
                });
            } else if let Some(first) = self.devices.first() {
                self.selected_tv = Some(if first.udn.is_empty() {
                    first.location.clone()
                } else {
                    first.udn.clone()
                });
            }
        }
        self.refresh_tv_rows();
        let _ = key;
        self.refresh_chrome();
    }

    fn selected_device(&self) -> Option<&Device> {
        let selected = self.selected_tv.as_deref()?;
        self.devices
            .iter()
            .find(|d| d.udn == selected || d.location == selected || d.name == selected)
    }

    fn select_tv(&mut self) {
        if let Some(device) = self.selected_device().cloned() {
            let key = if device.udn.is_empty() {
                device.location.clone()
            } else {
                device.udn.clone()
            };
            self.selected_tv = Some(key);
            let saved = device.to_saved();
            self.recents.remember_tv(&saved);
            self.save_state();
            let mode = self.source_mode;
            self.set_phase(Phase::Source { mode });
        }
    }

    fn toggle_mode(&mut self) {
        self.source_mode = self.source_mode.other();
        self.inline_error = None;
        self.recents.source_mode = match self.source_mode {
            SourceMode::File => SavedSourceMode::File,
            SourceMode::Url => SavedSourceMode::Url,
        };
        self.save_state();
        self.set_phase(Phase::Source {
            mode: self.source_mode,
        });
    }

    fn toggle_proxy(&mut self) {
        self.proxy = !self.proxy;
        self.recents.proxy = self.proxy;
        self.save_state();
        self.refresh_chrome();
    }

    fn start_cast_from_input(&mut self) {
        let text = self.input.text().trim().to_string();
        if text.is_empty() {
            self.inline_error = Some(match self.source_mode {
                SourceMode::File => "path required".into(),
                SourceMode::Url => "URL required".into(),
            });
            return;
        }
        self.start_cast_text(text, self.source_mode);
    }

    fn start_cast_recent(&mut self, index: usize) {
        let Some(recent) = self.recents.recents.get(index).cloned() else {
            return;
        };
        if recent.missing || !std::path::Path::new(&recent.path).is_file() {
            self.inline_error = Some("file not found".into());
            self.recents.mark_dead_recents();
            self.refresh_recents_rows();
            return;
        }
        self.input.set(recent.path.clone());
        self.source_mode = SourceMode::File;
        self.start_cast_text(recent.path, SourceMode::File);
    }

    fn start_cast_text(&mut self, text: String, mode: SourceMode) {
        let Some(device) = self.selected_device().cloned() else {
            self.selected_tv = None;
            self.set_phase(Phase::ChooseTv);
            return;
        };
        self.inline_error = None;
        self.error_text.clear();
        self.cast_progress = None;
        self.progress_detail.clear();
        match mode {
            SourceMode::File => {
                let path = PathBuf::from(&text);
                let meta = match std::fs::metadata(&path) {
                    Ok(meta) => meta,
                    Err(_) => {
                        self.inline_error = Some("file not found".into());
                        return;
                    }
                };
                if !meta.is_file() {
                    self.inline_error = Some("not a regular file".into());
                    return;
                }
                if std::fs::File::open(&path).is_err() {
                    self.inline_error = Some("file is not readable".into());
                    return;
                }
                self.recents.remember_recent(&path);
                self.save_state();
                self.refresh_recents_rows();
                self.cast_info = CastInfo {
                    title: path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| text.clone()),
                    source_text: text.clone(),
                    mode_label: "probing",
                    ..CastInfo::default()
                };
                self.progress_label.clear();
                self.progress_label.push('—');
                let choice = self.recents.last_mode();
                self.cast = Some(CastWorker::start_local(device, path, choice));
            }
            SourceMode::Url => {
                let url = match crate::media::validate_url(&text) {
                    Ok(url) => url,
                    Err(_) => {
                        self.inline_error = Some("http(s) only".into());
                        return;
                    }
                };
                self.cast_info = CastInfo {
                    title: url
                        .rsplit('/')
                        .next()
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&url)
                        .to_string(),
                    source_text: url.clone(),
                    mode_label: if self.proxy { "remux" } else { "direct" },
                    reason: if self.proxy {
                        "proxy relay through this laptop (MPEG-TS)".into()
                    } else {
                        "direct URL · TV fetches the link".into()
                    },
                    ..CastInfo::default()
                };
                self.progress_label.clear();
                self.progress_label.push('—');
                self.cast = Some(CastWorker::start_url(device, url, self.proxy));
            }
        }
        let step = match mode {
            SourceMode::File => CastStep::Probing,
            SourceMode::Url if self.proxy => CastStep::Remuxing,
            SourceMode::Url => CastStep::Connecting,
        };
        self.set_phase(Phase::Casting { step });
    }

    fn retry_cast(&mut self) {
        if self.input.text().trim().is_empty() {
            // A recent cast may have filled the input; otherwise use the last
            // source text cached from the failed cast.
            self.input.set(self.cast_info.source_text.clone());
        }
        let mode = match &self.cast_info.source_text {
            text if text.starts_with("http://") || text.starts_with("https://") => SourceMode::Url,
            _ => SourceMode::File,
        };
        self.start_cast_text(self.input.text().trim().to_string(), mode);
    }

    fn request_stop(&mut self, then: AfterStop) {
        if let Some(cast) = &self.cast {
            cast.send(CastCommand::Shutdown);
            self.set_phase(Phase::Stopping { then });
        } else {
            self.finish_stop(then);
        }
    }

    fn finish_stop(&mut self, then: AfterStop) {
        self.cast = None;
        match then {
            AfterStop::Source => {
                let mode = self.source_mode;
                self.set_phase(Phase::Source { mode });
            }
            AfterStop::ChooseTv => {
                self.cast_info = CastInfo::default();
                self.set_phase(Phase::ChooseTv);
            }
        }
    }

    fn fail_cast(&mut self, err: String) {
        self.error_text.clear();
        self.error_text.push_str(&err);
        self.cast = None;
        self.set_phase(Phase::Failed {
            retry: RetryTarget::Cast,
        });
    }

    fn apply_event(&mut self, event: CastEvent) {
        match event {
            CastEvent::Step(step) => {
                if matches!(self.phase, Phase::Casting { .. }) {
                    self.progress_label.clear();
                    self.progress_label.push('—');
                    self.cast_progress = None;
                    self.progress_detail.clear();
                    self.set_phase(Phase::Casting { step });
                }
            }
            CastEvent::Started {
                title,
                source_text,
                mode_label,
                reason,
                probe,
                decision,
                url,
            } => {
                self.cast_info = CastInfo {
                    title,
                    source_text,
                    reason,
                    mode_label,
                    url,
                    probe,
                };
                let mode = decision.mode.label();
                self.recents.last_mode = mode.to_string();
                self.save_state();
                self.progress_label.clear();
                self.position_label.clear();
                self.position_label.push_str("0:00");
                self.cast_progress = None;
                self.progress_detail.clear();
                if decision.mode.is_stream() {
                    // ffmpeg starts lazily when the TV opens the URL. Stay on
                    // the Casting card (with real progress) until the TV
                    // reports PLAYING, so a remux/transcode is visible.
                    self.transport = TransportSnapshot::default();
                    let step = match decision.mode {
                        crate::media::PlayMode::Transcode => CastStep::Transcoding,
                        _ => CastStep::Remuxing,
                    };
                    self.set_phase(Phase::Casting { step });
                } else {
                    self.transport = TransportSnapshot {
                        state: "PLAYING".into(),
                        status: "OK".into(),
                        ..TransportSnapshot::default()
                    };
                    self.set_phase(Phase::Playing);
                    if let Some(cast) = &self.cast {
                        cast.send(CastCommand::Refresh);
                    }
                }
            }
            CastEvent::Snapshot(snapshot) => match &self.phase {
                Phase::Playing | Phase::Stopping { .. } => self.apply_snapshot(snapshot),
                Phase::Casting {
                    step: CastStep::Remuxing | CastStep::Transcoding,
                } if snapshot.is_playing() || snapshot.is_paused() => {
                    self.apply_snapshot(snapshot);
                    self.set_phase(Phase::Playing);
                }
                _ => {}
            },
            CastEvent::Progress {
                fraction,
                speed,
                eta_secs,
            } => {
                if matches!(
                    self.phase,
                    Phase::Casting {
                        step: CastStep::Remuxing
                    } | Phase::Casting {
                        step: CastStep::Transcoding
                    }
                ) {
                    self.cast_progress = fraction;
                    self.progress_detail.clear();
                    if let Some(speed) = speed {
                        self.progress_detail.push_str(&format!("{speed:.2}x"));
                    }
                    if let Some(eta) = eta_secs {
                        if !self.progress_detail.is_empty() {
                            self.progress_detail.push_str(" · ");
                        }
                        self.progress_detail
                            .push_str(&format!("ETA {}", format_duration(eta)));
                    }
                }
            }
            CastEvent::Failed(err) => {
                if matches!(self.phase, Phase::Stopping { .. }) {
                    return;
                }
                self.fail_cast(err);
            }
            CastEvent::Stopped => {
                if let Phase::Stopping { then } = self.phase {
                    self.finish_stop(then);
                }
            }
        }
        self.refresh_chrome();
    }

    fn apply_snapshot(&mut self, snapshot: TransportSnapshot) {
        self.transport = snapshot;
        let position = self.transport.position_secs.unwrap_or(0);
        self.position_label.clear();
        let text = format_position(position, self.transport.duration_secs);
        self.position_label.push_str(&text);
        if let Some(volume) = self.transport.volume {
            self.volume_label.clear();
            self.volume_label.push_str(&volume.to_string());
            self.volume_label.push('%');
        }
        if self.transport.muted.is_some() {
            self.volume_label
                .push_str(if self.transport.muted == Some(true) {
                    " · Muted"
                } else {
                    " · Mute off"
                });
        }
        self.refresh_chrome();
    }

    fn refresh_chrome(&mut self) {
        self.header.status = Some(self.status_summary());
        self.keybar = self.build_keybar();
    }

    fn status_summary(&self) -> String {
        let count = self.devices.len();
        match &self.phase {
            Phase::Discovering => format!("Discovering · {count} TVs"),
            Phase::ChooseTv => format!("Choose TV · {count} found"),
            Phase::NoDevices => "No TV found".into(),
            Phase::Source { mode } => format!("Source · {}", mode.label()),
            Phase::Casting { step } => format!("Casting · {}", step.label()),
            Phase::Playing => "Playing".into(),
            Phase::Stopping { .. } => "Stopping".into(),
            Phase::Failed { .. } => "Failed".into(),
        }
    }

    fn build_keybar(&self) -> Vec<KeyHint> {
        match &self.phase {
            Phase::Discovering | Phase::ChooseTv => vec![
                KeyHint::new("^R", "rescan"),
                KeyHint::new("↑↓", "select"),
                KeyHint::new("Enter", "choose"),
                KeyHint::new("Esc", "close"),
            ],
            Phase::NoDevices => vec![
                KeyHint::new("Enter", "rescan"),
                KeyHint::new("^R", "rescan"),
                KeyHint::new("Esc", "close"),
            ],
            Phase::Source { mode } => match mode {
                SourceMode::File => vec![
                    KeyHint::new("Enter", "cast"),
                    KeyHint::new("Tab", "URL"),
                    KeyHint::new("1-5", "recent"),
                    KeyHint::new("Esc", "clear/back"),
                ],
                SourceMode::Url => vec![
                    KeyHint::new("Enter", "cast"),
                    KeyHint::new("Tab", "file"),
                    KeyHint::new("p", "proxy"),
                    KeyHint::new("Esc", "clear/back"),
                ],
            },
            Phase::Casting { .. } => vec![
                KeyHint::new("x", "cancel"),
                KeyHint::new("Esc", "cancel & close"),
            ],
            Phase::Playing => vec![
                KeyHint::new("Space", "pause"),
                KeyHint::new("←→", "±10s"),
                KeyHint::new("+-", "vol"),
                KeyHint::new("m", "mute"),
                KeyHint::new("x", "stop"),
                KeyHint::new("t", "tv"),
                KeyHint::new("Esc", "close"),
            ],
            Phase::Stopping { .. } => vec![KeyHint::new("Esc", "close")],
            Phase::Failed { .. } => vec![
                KeyHint::new("Enter", "retry"),
                KeyHint::new("s", "source"),
                KeyHint::new("t", "tv"),
                KeyHint::new("Esc", "close"),
            ],
        }
    }

    fn spinner_frame(&self) -> &'static str {
        BRAILLE_SPINNER[self.spinner % BRAILLE_SPINNER.len()]
    }

    fn tv_context(&self) -> Option<&Device> {
        self.selected_device()
    }

    fn volume_percent(&self) -> Option<u32> {
        self.transport.volume
    }

    fn start_local_retry(&mut self) {
        self.retry_cast();
    }
}

/// Inputs for a headless screen with no discovery thread and no disk writes:
/// snapshot tests and the allocation witness build the same `StreamingScreen`
/// the window runs.
#[doc(hidden)]
pub struct Fixture {
    pub phase: Phase,
    pub devices: Vec<Device>,
    pub selected_tv: Option<String>,
    pub source_mode: SourceMode,
    pub recents: StoredState,
    pub title: String,
    pub source_text: String,
    pub reason: String,
    pub mode_label: &'static str,
    pub url: String,
    pub transport: TransportSnapshot,
    pub error_text: String,
    pub input_text: String,
    /// ffmpeg progress in `Casting` (`0.0..=1.0`); `None` is indeterminate.
    pub progress: Option<f64>,
    /// Show the pointer legend (ActionStrip) instead of the keyboard band.
    pub pointer_mode: bool,
}

#[doc(hidden)]
impl StreamingScreen {
    pub fn from_fixture(fixture: Fixture) -> Self {
        let mut recents = fixture.recents;
        recents.mark_dead_recents();
        let mut screen = Self {
            phase: fixture.phase,
            devices: fixture.devices,
            tv_list: ListState::new().with_empty("Searching…"),
            selected_tv: fixture.selected_tv,
            source_mode: fixture.source_mode,
            input: Input::new(),
            proxy: recents.proxy,
            recents,
            recents_list: ListState::new().with_empty("No recent files yet"),
            header: Header::new("Hayato").subtitle("Streaming"),
            keybar: Vec::new(),
            discovery_rx: None,
            discovery_error: None,
            cast: None,
            cast_info: CastInfo {
                title: fixture.title,
                source_text: fixture.source_text,
                reason: fixture.reason,
                mode_label: fixture.mode_label,
                url: fixture.url,
                probe: None,
            },
            transport: fixture.transport,
            inline_error: None,
            error_text: fixture.error_text,
            spinner: 0,
            pointer_mode: fixture.pointer_mode,
            hit_boxes: Vec::with_capacity(24),
            tv_area: Cell::new(Rect::default()),
            recents_area: Cell::new(Rect::default()),
            progress_label: String::from("—"),
            volume_label: String::new(),
            position_label: String::new(),
            cast_progress: fixture.progress,
            progress_detail: String::new(),
            persist: false,
        };
        if !fixture.input_text.is_empty() {
            screen.input.set(fixture.input_text);
        }
        screen.refresh_recents_rows();
        screen.refresh_tv_rows();
        if let Some(volume) = screen.transport.volume {
            screen.volume_label = format!("{volume}%");
            if screen.transport.muted == Some(true) {
                screen.volume_label.push_str(" · Muted");
            }
        }
        screen.position_label = format_position(
            screen.transport.position_secs.unwrap_or(0),
            screen.transport.duration_secs,
        );
        if screen.progress_label == "—" {
            screen.progress_label.clear();
        }
        screen.refresh_chrome();
        screen
    }
}

impl Default for StreamingScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for StreamingScreen {
    fn drop(&mut self) {
        self.discovery_rx = None;
        if let Some(mut cast) = self.cast.take() {
            cast.shutdown();
        }
        self.save_state();
    }
}

impl Screen for StreamingScreen {
    fn draw(&mut self, ctx: &mut BodyCtx) {
        self.hit_boxes.clear();
        self.tv_area.set(Rect::default());
        self.recents_area.set(Rect::default());
        let area = ctx.area;
        if area.width == 0 || area.height == 0 {
            return;
        }
        let wide = area.width >= DUAL_PANE_MIN_WIDTH;
        if wide {
            let left_width = (((area.width as u32 * 30) / 100)
                .max(32)
                .min(area.width.saturating_sub(24) as u32)) as u16;
            let gap = 1u16.min(area.width.saturating_sub(left_width + 20));
            let left = Rect {
                x: area.x,
                y: area.y,
                width: left_width,
                height: area.height,
            };
            let right = Rect {
                x: area.x + left_width + gap,
                y: area.y,
                width: area.width.saturating_sub(left_width + gap),
                height: area.height,
            };
            let tv_focused = matches!(self.phase, Phase::Discovering | Phase::ChooseTv);
            self.draw_tv_rail(ctx.buf, left, ctx.design, tv_focused);
            self.draw_main(ctx.buf, right, ctx.design, false);
        } else {
            match &self.phase {
                Phase::Discovering | Phase::ChooseTv | Phase::NoDevices => {
                    let focused = matches!(self.phase, Phase::Discovering | Phase::ChooseTv);
                    self.draw_tv_rail(ctx.buf, area, ctx.design, focused);
                }
                _ => {
                    self.draw_main(ctx.buf, area, ctx.design, true);
                }
            }
        }
    }

    fn key(&mut self, key: KeyEvent, design: &Design) -> Outcome {
        if key.kind != KeyEventKind::Press {
            return Outcome::Continue;
        }
        self.pointer_mode = false;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        if ctrl && key.code == KeyCode::Char('c') {
            return Outcome::Continue;
        }
        match &self.phase {
            Phase::Discovering | Phase::ChooseTv => {
                if ctrl && matches!(key.code, KeyCode::Char('r') | KeyCode::Char('R')) {
                    self.start_discovery();
                    return Outcome::Consumed;
                }
                match key.code {
                    KeyCode::Up | KeyCode::Char('k') if !ctrl && !alt => {
                        let h = self.tv_area.get().height.max(4);
                        let _ = self.tv_list.handle(key, h, design);
                        self.select_cursor_device();
                        Outcome::Consumed
                    }
                    KeyCode::Down | KeyCode::Char('j') if !ctrl && !alt => {
                        let h = self.tv_area.get().height.max(4);
                        let _ = self.tv_list.handle(key, h, design);
                        self.select_cursor_device();
                        Outcome::Consumed
                    }
                    KeyCode::Enter => {
                        if self.selected_device().is_some() {
                            self.select_tv();
                        } else if matches!(self.phase, Phase::Discovering)
                            && !self.devices.is_empty()
                        {
                            self.selected_tv = Some(if self.devices[0].udn.is_empty() {
                                self.devices[0].location.clone()
                            } else {
                                self.devices[0].udn.clone()
                            });
                            self.select_tv();
                        }
                        Outcome::Consumed
                    }
                    _ => Outcome::Continue,
                }
            }
            Phase::NoDevices => match key.code {
                KeyCode::Enter => {
                    self.start_discovery();
                    Outcome::Consumed
                }
                KeyCode::Char('r' | 'R') if ctrl => {
                    self.start_discovery();
                    Outcome::Consumed
                }
                _ => Outcome::Continue,
            },
            Phase::Source { .. } => {
                if key.code == KeyCode::Esc {
                    if self.input.text().is_empty() {
                        self.inline_error = None;
                        self.set_phase(Phase::ChooseTv);
                    } else {
                        self.input.clear();
                        self.inline_error = None;
                    }
                    return Outcome::Consumed;
                }
                if key.code == KeyCode::Tab {
                    self.toggle_mode();
                    return Outcome::Consumed;
                }
                if key.code == KeyCode::Enter {
                    self.start_cast_from_input();
                    return Outcome::Consumed;
                }
                let plain = !ctrl && !alt;
                if plain {
                    match key.code {
                        KeyCode::Char(ch @ '1'..='5')
                            if self.source_mode == SourceMode::File
                                && self.input.text().is_empty() =>
                        {
                            let index = (ch as u8 - b'1') as usize;
                            self.start_cast_recent(index);
                            return Outcome::Consumed;
                        }
                        KeyCode::Char('p')
                            if self.source_mode == SourceMode::Url
                                && self.input.text().is_empty() =>
                        {
                            self.toggle_proxy();
                            return Outcome::Consumed;
                        }
                        _ => {}
                    }
                }
                if Input::handles_edit_key(key) {
                    let action = self.input.handle(key);
                    if action == InputAction::Changed || action == InputAction::Submitted {
                        self.inline_error = None;
                    }
                    Outcome::Consumed
                } else {
                    Outcome::Consumed
                }
            }
            Phase::Casting { .. } => match key.code {
                KeyCode::Char('x') | KeyCode::Char('X') if !ctrl && !alt => {
                    self.request_stop(AfterStop::Source);
                    Outcome::Consumed
                }
                KeyCode::Esc => {
                    // The shell closes the window after this; Drop tears down
                    // the worker, killing ffmpeg and closing the listener.
                    Outcome::Continue
                }
                _ => Outcome::Consumed,
            },
            Phase::Playing => {
                if key.code == KeyCode::Esc {
                    return Outcome::Continue;
                }
                let Some(cast) = &self.cast else {
                    return Outcome::Consumed;
                };
                match key.code {
                    KeyCode::Char(' ') => {
                        if self.transport.is_paused() {
                            cast.send(CastCommand::Resume);
                        } else {
                            cast.send(CastCommand::Pause);
                        }
                        Outcome::Consumed
                    }
                    KeyCode::Left => {
                        cast.send(CastCommand::Seek {
                            seconds: -10,
                            relative: true,
                        });
                        Outcome::Consumed
                    }
                    KeyCode::Right => {
                        cast.send(CastCommand::Seek {
                            seconds: 10,
                            relative: true,
                        });
                        Outcome::Consumed
                    }
                    KeyCode::Char('+') | KeyCode::Char('=') => {
                        let volume = (self.volume_percent().unwrap_or(50) + 5).min(100);
                        cast.send(CastCommand::Volume(volume));
                        Outcome::Consumed
                    }
                    KeyCode::Char('-') | KeyCode::Char('_') => {
                        let volume = self.volume_percent().unwrap_or(50).saturating_sub(5);
                        cast.send(CastCommand::Volume(volume));
                        Outcome::Consumed
                    }
                    KeyCode::Char('m') if !ctrl && !alt => {
                        cast.send(CastCommand::Mute(self.transport.muted != Some(true)));
                        Outcome::Consumed
                    }
                    KeyCode::Char('x') if !ctrl && !alt => {
                        self.request_stop(AfterStop::Source);
                        Outcome::Consumed
                    }
                    KeyCode::Char('t') if !ctrl && !alt => {
                        self.request_stop(AfterStop::ChooseTv);
                        Outcome::Consumed
                    }
                    KeyCode::Char('r' | 'R') if ctrl => {
                        cast.send(CastCommand::Refresh);
                        Outcome::Consumed
                    }
                    _ => Outcome::Consumed,
                }
            }
            Phase::Stopping { .. } => Outcome::Consumed,
            Phase::Failed { .. } => match key.code {
                KeyCode::Enter => {
                    self.start_local_retry();
                    Outcome::Consumed
                }
                KeyCode::Char('s') if !ctrl && !alt => {
                    let mode = self.source_mode;
                    self.set_phase(Phase::Source { mode });
                    Outcome::Consumed
                }
                KeyCode::Char('t') if !ctrl && !alt => {
                    self.cast_info = CastInfo::default();
                    self.set_phase(Phase::ChooseTv);
                    Outcome::Consumed
                }
                KeyCode::Esc => Outcome::Continue,
                _ => Outcome::Consumed,
            },
        }
    }

    fn click(&mut self, row: Option<usize>) -> Outcome {
        let Some(id) = row else {
            return Outcome::Consumed;
        };
        self.pointer_mode = true;
        match id {
            100..=119 => {
                let index = id - 100;
                self.start_cast_recent(index);
                Outcome::Consumed
            }
            200 => {
                if self.source_mode != SourceMode::File {
                    self.toggle_mode();
                }
                Outcome::Consumed
            }
            201 => {
                if self.source_mode != SourceMode::Url {
                    self.toggle_mode();
                }
                Outcome::Consumed
            }
            3000 => {
                self.toggle_proxy();
                Outcome::Consumed
            }
            4000 => {
                match self.phase {
                    Phase::NoDevices => self.start_discovery(),
                    Phase::Failed { .. } => self.start_local_retry(),
                    _ => {}
                }
                Outcome::Consumed
            }
            4001 => {
                let mode = self.source_mode;
                self.set_phase(Phase::Source { mode });
                Outcome::Consumed
            }
            4002 => {
                self.cast_info = CastInfo::default();
                self.set_phase(Phase::ChooseTv);
                Outcome::Consumed
            }
            4003 => {
                self.request_stop(AfterStop::Source);
                Outcome::Consumed
            }
            5000 => {
                if let Some(cast) = &self.cast {
                    if self.transport.is_paused() {
                        cast.send(CastCommand::Resume);
                    } else {
                        cast.send(CastCommand::Pause);
                    }
                }
                Outcome::Consumed
            }
            5001 => {
                self.request_stop(AfterStop::Source);
                Outcome::Consumed
            }
            5002 => {
                if let Some(cast) = &self.cast {
                    cast.send(CastCommand::Seek {
                        seconds: -10,
                        relative: true,
                    });
                }
                Outcome::Consumed
            }
            5003 => {
                if let Some(cast) = &self.cast {
                    cast.send(CastCommand::Seek {
                        seconds: 10,
                        relative: true,
                    });
                }
                Outcome::Consumed
            }
            5004 => {
                if let Some(cast) = &self.cast {
                    let volume = self.volume_percent().unwrap_or(50).saturating_sub(5);
                    cast.send(CastCommand::Volume(volume));
                }
                Outcome::Consumed
            }
            5005 => {
                if let Some(cast) = &self.cast {
                    let volume = (self.volume_percent().unwrap_or(50) + 5).min(100);
                    cast.send(CastCommand::Volume(volume));
                }
                Outcome::Consumed
            }
            5006 => {
                if let Some(cast) = &self.cast {
                    cast.send(CastCommand::Mute(self.transport.muted != Some(true)));
                }
                Outcome::Consumed
            }
            5007 => {
                self.request_stop(AfterStop::Source);
                Outcome::Consumed
            }
            5008 => {
                self.request_stop(AfterStop::ChooseTv);
                Outcome::Consumed
            }
            other => {
                // TV rows arrive as their unfiltered index (0..devices.len()).
                if other < self.devices.len() {
                    self.pointer_mode = true;
                    let device = self.devices[other].clone();
                    let key = if device.udn.is_empty() {
                        device.location.clone()
                    } else {
                        device.udn.clone()
                    };
                    if self.phase.casts() {
                        self.request_stop(AfterStop::ChooseTv);
                    } else {
                        self.selected_tv = Some(key);
                        self.refresh_tv_rows();
                        self.select_tv();
                    }
                }
                Outcome::Consumed
            }
        }
    }

    fn hit(&self, _area: Rect, x: u16, y: u16, design: &Design) -> Option<usize> {
        for (rect, id) in self.hit_boxes.iter().rev() {
            if x >= rect.x && x < rect.right() && y >= rect.y && y < rect.bottom() {
                return Some(*id);
            }
        }
        let recents_area = self.recents_area.get();
        if recents_area.width > 0
            && matches!(
                self.phase,
                Phase::Source {
                    mode: SourceMode::File
                }
            )
            && let Some(position) = self.recents_list.hit_row(recents_area, x, y, design)
            && let Some(index) = self.recents_list.visible_index(position)
        {
            return Some(100 + index);
        }
        let tv_area = self.tv_area.get();
        if tv_area.width > 0
            && !matches!(self.phase, Phase::Failed { .. })
            && let Some(position) = self.tv_list.hit_row(tv_area, x, y, design)
            && let Some(index) = self.tv_list.visible_index(position)
        {
            return Some(index);
        }
        None
    }

    fn keybar(&self) -> Option<&[KeyHint]> {
        if self.pointer_mode {
            None
        } else {
            Some(&self.keybar)
        }
    }

    fn header(&self) -> Option<&Header> {
        Some(&self.header)
    }

    fn phase(&self) -> Option<&'static str> {
        Some(self.phase.name())
    }

    fn allows_help_key(&self) -> bool {
        !matches!(self.phase, Phase::Source { .. })
    }

    fn needs_tick(&self) -> Option<Duration> {
        if self.discovery_rx.is_some()
            || self.cast.is_some()
            || matches!(
                self.phase,
                Phase::Discovering | Phase::Casting { .. } | Phase::Stopping { .. }
            )
        {
            Some(Duration::from_millis(80))
        } else if matches!(self.phase, Phase::Playing) {
            Some(Duration::from_millis(250))
        } else {
            None
        }
    }

    fn event(&mut self, event: &Event, _design: &Design) -> Outcome {
        match event {
            Event::Paste(text) => {
                if let Phase::Source { .. } = self.phase {
                    let mut next = self.input.text().to_string();
                    next.push_str(text);
                    self.input.set(next.trim().to_string());
                    self.inline_error = None;
                    Outcome::Consumed
                } else {
                    Outcome::Continue
                }
            }
            Event::Mouse(_) => {
                self.pointer_mode = true;
                Outcome::Continue
            }
            _ => Outcome::Continue,
        }
    }

    fn tick(&mut self) -> Outcome {
        self.spinner = self.spinner.wrapping_add(1);
        // Discovery replies stream in as SSDP answers arrive.
        let mut discovery_done = None;
        let mut found = Vec::new();
        if let Some(rx) = &self.discovery_rx {
            loop {
                match rx.try_recv() {
                    Ok(DiscoverMsg::Found(device)) => found.push(device),
                    Ok(DiscoverMsg::Done(result)) => {
                        discovery_done = Some(result);
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        discovery_done = Some(Ok(()));
                        break;
                    }
                }
            }
        }
        for device in found {
            self.add_device(device);
        }
        if let Some(result) = discovery_done {
            self.discovery_rx = None;
            if let Err(err) = result {
                self.discovery_error = Some(err);
            }
            if self.devices.is_empty() {
                self.set_phase(Phase::NoDevices);
            } else if matches!(self.phase, Phase::Discovering) {
                self.set_phase(Phase::ChooseTv);
            }
        }
        // Cast worker events.
        let events: Vec<CastEvent> = match &self.cast {
            Some(cast) => {
                let mut collected = Vec::new();
                while let Some(event) = cast.try_event() {
                    let stopped = matches!(event, CastEvent::Stopped);
                    collected.push(event);
                    if stopped {
                        break;
                    }
                }
                collected
            }
            None => Vec::new(),
        };
        let mut saw_stopped = false;
        for event in events {
            if matches!(event, CastEvent::Stopped) {
                saw_stopped = true;
            }
            self.apply_event(event);
            if matches!(self.phase, Phase::Failed { .. }) && self.cast.is_some() {
                // The worker is finishing after a control failure.
            }
        }
        if saw_stopped && !matches!(self.phase, Phase::Stopping { .. }) {
            self.cast = None;
        }
        // Keep the header spinner modest and allocation-free once warm.
        Outcome::Continue
    }
}

impl StreamingScreen {
    fn select_cursor_device(&mut self) {
        if let Some(index) = self.tv_list.selected_index()
            && let Some(device) = self.devices.get(index)
        {
            self.selected_tv = Some(if device.udn.is_empty() {
                device.location.clone()
            } else {
                device.udn.clone()
            });
        }
    }

    fn draw_tv_rail(&mut self, buf: &mut Buffer, area: Rect, design: &Design, focused: bool) {
        let title = format!("TVs · {} found", self.devices.len());
        let inner = draw_card(buf, area, design, Some(&title), focused);
        if inner.height == 0 || inner.width == 0 {
            return;
        }
        let mut y = inner.y;
        if self.devices.is_empty() {
            match &self.phase {
                Phase::NoDevices => {
                    let l1 = format!(
                        "{} No TVs answered on the local network (SSDP, 3 s).",
                        Glyph::Warning.cell()
                    );
                    y = put_wrap(
                        buf,
                        inner.x,
                        y,
                        inner.width,
                        inner.bottom(),
                        &l1,
                        design.style(TextStyle::Danger),
                    );
                    y = y.saturating_add(1);
                    y = put_wrap(
                        buf,
                        inner.x,
                        y,
                        inner.width,
                        inner.bottom(),
                        "Check the TV is on the same Wi-Fi and allows mobile connections (LG webOS: TV On With Mobile).",
                        design.style(TextStyle::Dim),
                    );
                    y = y.saturating_add(1);
                    let row_y = y;
                    let label = "↻ Scan again        Enter";
                    let x = put(
                        buf,
                        inner.x,
                        row_y,
                        label,
                        inner.width,
                        design.style(TextStyle::Title),
                    );
                    let _ = x;
                    self.hit_boxes.push((
                        Rect {
                            x: inner.x,
                            y: row_y,
                            width: inner.width.min(40),
                            height: 1,
                        },
                        4000,
                    ));
                }
                Phase::Discovering => {
                    let line = format!(
                        "{} Searching on the local network…  SSDP · 3 s left",
                        self.spinner_frame()
                    );
                    put(
                        buf,
                        inner.x,
                        y,
                        &line,
                        inner.width,
                        design.style(TextStyle::Title),
                    );
                    if let Some(err) = &self.discovery_error {
                        let _ = put_trunc(
                            buf,
                            inner.x,
                            y + 1,
                            err,
                            inner.width,
                            design.style(TextStyle::Danger),
                        );
                    }
                }
                _ => {
                    put(
                        buf,
                        inner.x,
                        y,
                        "No TVs found yet.",
                        inner.width,
                        design.style(TextStyle::Dim),
                    );
                }
            }
            return;
        }
        self.tv_area.set(Rect {
            x: inner.x,
            y,
            width: inner.width.saturating_sub(1),
            height: inner.bottom().saturating_sub(y),
        });
        let tv_focused = focused && matches!(self.phase, Phase::Discovering | Phase::ChooseTv);
        self.tv_list.render(
            Rect {
                x: inner.x,
                y,
                width: inner.width,
                height: inner.bottom().saturating_sub(y),
            },
            buf,
            design,
            tv_focused,
        );
        let _ = &mut y;
    }

    fn draw_main(&mut self, buf: &mut Buffer, area: Rect, design: &Design, pinned_tv: bool) {
        let card_title: &str = match &self.phase {
            Phase::Discovering => "Discovering",
            Phase::ChooseTv => "Choose a TV",
            Phase::NoDevices => "No TV found",
            Phase::Source { .. } => "Source",
            Phase::Casting { .. } => "Casting",
            Phase::Playing => "Now playing",
            Phase::Stopping { .. } => "Stopping",
            Phase::Failed { .. } => "Failed",
        };
        let focused = !matches!(
            self.phase,
            Phase::Discovering | Phase::ChooseTv | Phase::NoDevices
        );
        let inner = draw_card_with(
            buf,
            area,
            design,
            Some(card_title),
            if focused {
                ColorRole::Accent
            } else {
                ColorRole::Border
            },
            if focused {
                design.style(TextStyle::Title)
            } else {
                design.style(TextStyle::Dim)
            },
        );
        if inner.height == 0 || inner.width == 0 {
            return;
        }
        let mut y = inner.y;
        if pinned_tv
            && !matches!(
                self.phase,
                Phase::Discovering | Phase::ChooseTv | Phase::NoDevices
            )
            && let Some(tv) = self.tv_context()
        {
            y = self.draw_tv_line(buf, inner, y, design, tv);
            y = y.saturating_add(1);
        }
        match self.phase.clone() {
            Phase::Discovering => {
                let line = format!(
                    "{} Asking MediaRenderers on the local network (SSDP, 3 s)…",
                    self.spinner_frame()
                );
                y = put_wrap(
                    buf,
                    inner.x,
                    y,
                    inner.width,
                    inner.bottom(),
                    &line,
                    design.style(TextStyle::Title),
                );
                y = y.saturating_add(2);
                let _ = put_wrap(
                    buf,
                    inner.x,
                    y,
                    inner.width,
                    inner.bottom(),
                    "TVs appear on the left as they answer; Enter on a row picks it immediately.",
                    design.style(TextStyle::Dim),
                );
            }
            Phase::ChooseTv => {
                let line = if self.devices.is_empty() {
                    "No TV selected.".to_string()
                } else {
                    format!("{} TVs found on the local network.", self.devices.len())
                };
                put(
                    buf,
                    inner.x,
                    y,
                    &line,
                    inner.width,
                    design.style(TextStyle::Body),
                );
                y = y.saturating_add(2);
                let _ = put_wrap(
                    buf,
                    inner.x,
                    y,
                    inner.width,
                    inner.bottom(),
                    "Pick a TV with ↑↓ and press Enter. Ctrl+R rescans the network.",
                    design.style(TextStyle::Dim),
                );
            }
            Phase::NoDevices => {
                let line = format!(
                    "{} No MediaRenderers answered on the local network (SSDP, 3 s).",
                    Glyph::Warning.cell()
                );
                y = put_wrap(
                    buf,
                    inner.x,
                    y,
                    inner.width,
                    inner.bottom(),
                    &line,
                    design.style(TextStyle::Danger),
                );
                y = y.saturating_add(2);
                y = put_wrap(
                    buf,
                    inner.x,
                    y,
                    inner.width,
                    inner.bottom(),
                    "Check that the TV is on the same Wi-Fi and allows mobile connections (LG webOS: Connection → TV On With Mobile / Mobile Connection Management).",
                    design.style(TextStyle::Dim),
                );
                y = y.saturating_add(2);
                let row = "▸ ↻ Scan again   (Enter or Ctrl+R)";
                put(
                    buf,
                    inner.x,
                    y,
                    row,
                    inner.width,
                    design.style(TextStyle::Title),
                );
                self.hit_boxes.push((
                    Rect {
                        x: inner.x,
                        y,
                        width: inner.width.min(44),
                        height: 1,
                    },
                    4000,
                ));
            }
            Phase::Source { mode } => {
                self.draw_source(buf, inner, y, design, mode);
            }
            Phase::Casting { step } => {
                self.draw_casting(buf, inner, y, design, step);
            }
            Phase::Playing => {
                self.draw_playing(buf, inner, y, design);
            }
            Phase::Stopping { .. } => {
                let line = format!(
                    "{} Stopping — TV stop · ffmpeg ended · server closed",
                    self.spinner_frame()
                );
                put(
                    buf,
                    inner.x,
                    y,
                    &line,
                    inner.width,
                    Style::default().fg(design.color(ColorRole::Warn)),
                );
            }
            Phase::Failed { .. } => {
                self.draw_failed(buf, inner, y, design);
            }
        }
    }

    fn draw_tv_line(
        &self,
        buf: &mut Buffer,
        inner: Rect,
        y: u16,
        design: &Design,
        tv: &Device,
    ) -> u16 {
        let mut x = put(
            buf,
            inner.x,
            y,
            "TV  ",
            inner.width,
            design.style(TextStyle::Dim),
        );
        let max = inner.right().saturating_sub(x);
        x = put(
            buf,
            x,
            y,
            Glyph::Display.cell(),
            max,
            design.style(TextStyle::Body),
        );
        x = put(
            buf,
            x,
            y,
            " ",
            inner.right().saturating_sub(x),
            design.style(TextStyle::Body),
        );
        x = put(
            buf,
            x,
            y,
            tv.short_name(),
            inner.right().saturating_sub(x),
            design.style(TextStyle::Title),
        );
        x = put(
            buf,
            x,
            y,
            " · ",
            inner.right().saturating_sub(x),
            design.style(TextStyle::Dim),
        );
        let ip = tv.ip_string();
        put_trunc(
            buf,
            x,
            y,
            &ip,
            inner.right().saturating_sub(x),
            design.style(TextStyle::Dim),
        );
        y.saturating_add(1)
    }

    fn draw_source(
        &mut self,
        buf: &mut Buffer,
        inner: Rect,
        mut y: u16,
        design: &Design,
        mode: SourceMode,
    ) {
        // Mode chips [ File ] URL.
        let mut x = put(
            buf,
            inner.x,
            y,
            "Mode   ",
            inner.width,
            design.style(TextStyle::Dim),
        );
        let file_style = if mode == SourceMode::File {
            Style::default()
                .fg(design.color(ColorRole::Bg))
                .bg(design.color(ColorRole::Accent))
                .add_modifier(Modifier::BOLD)
        } else {
            design.style(TextStyle::Body)
        };
        let url_style = if mode == SourceMode::Url {
            Style::default()
                .fg(design.color(ColorRole::Bg))
                .bg(design.color(ColorRole::Accent))
                .add_modifier(Modifier::BOLD)
        } else {
            design.style(TextStyle::Body)
        };
        let file_text = if mode == SourceMode::File {
            "[ File ]"
        } else {
            "  File  "
        };
        let x_after_file = put(
            buf,
            x,
            y,
            file_text,
            inner.right().saturating_sub(x),
            file_style,
        );
        self.hit_boxes.push((
            Rect {
                x,
                y,
                width: file_text.len() as u16,
                height: 1,
            },
            200,
        ));
        x = x_after_file;
        x = put(
            buf,
            x,
            y,
            " ",
            inner.right().saturating_sub(x),
            design.style(TextStyle::Body),
        );
        let x_before_url = x;
        let url_text = if mode == SourceMode::Url {
            "[ URL ]"
        } else {
            "  URL  "
        };
        let x_after_url = put(
            buf,
            x,
            y,
            url_text,
            inner.right().saturating_sub(x),
            url_style,
        );
        self.hit_boxes.push((
            Rect {
                x: x_before_url,
                y,
                width: url_text.len() as u16,
                height: 1,
            },
            201,
        ));
        let _ = x_after_url;
        let _ = put(
            buf,
            x_after_url.saturating_add(1),
            y,
            "Tab switches · click a chip",
            inner.right().saturating_sub(x_after_url.saturating_add(1)),
            design.style(TextStyle::Dim),
        );
        y = y.saturating_add(2);
        // Field.
        let label = match mode {
            SourceMode::File => "Path",
            SourceMode::Url => "URL ",
        };
        let mut x = put(
            buf,
            inner.x,
            y,
            label,
            inner.width,
            design.style(TextStyle::Dim),
        );
        x = put(
            buf,
            x,
            y,
            "  ",
            inner.right().saturating_sub(x),
            design.style(TextStyle::Body),
        );
        let field = Rect {
            x,
            y,
            width: inner.right().saturating_sub(x),
            height: 1,
        };
        let placeholder = match mode {
            SourceMode::File => "/home/brunux/Videos/demo.mkv",
            SourceMode::Url => "https://example.org/clip.mp4",
        };
        self.input.render_field(
            field,
            buf,
            design,
            placeholder,
            true,
            true,
            ColorRole::SurfaceAlt,
            TextStyle::Code,
        );
        y = y.saturating_add(1);
        let hint = match mode {
            SourceMode::File => "type or paste · Enter casts · Esc clears / backs out",
            SourceMode::Url => "http(s) only · handed straight to the TV",
        };
        put(
            buf,
            inner.x + 7,
            y,
            hint,
            inner.width.saturating_sub(7),
            design.style(TextStyle::Dim),
        );
        y = y.saturating_add(1);
        if let Some(err) = &self.inline_error {
            let text = format!("⚠ {err}");
            put(
                buf,
                inner.x,
                y,
                &text,
                inner.width,
                design.style(TextStyle::Danger),
            );
            y = y.saturating_add(1);
        }
        y = y.saturating_add(1);
        match mode {
            SourceMode::File => {
                put(
                    buf,
                    inner.x,
                    y,
                    "Recent files",
                    inner.width,
                    design.style(TextStyle::Title),
                );
                y = y.saturating_add(1);
                let area = Rect {
                    x: inner.x,
                    y,
                    width: inner.width,
                    height: inner.bottom().saturating_sub(y),
                };
                self.recents_area.set(area);
                self.recents_list.render(area, buf, design, false);
            }
            SourceMode::Url => {
                let checked = if self.proxy { "[x]" } else { "[ ]" };
                let mut x = put(
                    buf,
                    inner.x,
                    y,
                    "▸ ",
                    inner.width,
                    design.style(TextStyle::Dim),
                );
                x = put(
                    buf,
                    x,
                    y,
                    checked,
                    inner.right().saturating_sub(x),
                    design.style(TextStyle::Title),
                );
                x = put(
                    buf,
                    x,
                    y,
                    " Play through this laptop (proxy)   ",
                    inner.right().saturating_sub(x),
                    design.style(TextStyle::Body),
                );
                let _ = put(
                    buf,
                    x,
                    y,
                    "p",
                    inner.right().saturating_sub(x),
                    design.style(TextStyle::Key),
                );
                self.hit_boxes.push((
                    Rect {
                        x: inner.x,
                        y,
                        width: inner.width,
                        height: 1,
                    },
                    3000,
                ));
                y = y.saturating_add(1);
                put(
                    buf,
                    inner.x + 2,
                    y,
                    "relay the URL through the local server (ffmpeg MPEG-TS, Range pass-through)",
                    inner.width.saturating_sub(2),
                    design.style(TextStyle::Dim),
                );
            }
        }
    }

    fn draw_casting(
        &mut self,
        buf: &mut Buffer,
        inner: Rect,
        mut y: u16,
        design: &Design,
        step: CastStep,
    ) {
        let source = self.cast_info.source_text.clone();
        let mut x = put(
            buf,
            inner.x,
            y,
            "Source  ",
            inner.width,
            design.style(TextStyle::Dim),
        );
        x = put(
            buf,
            x,
            y,
            "▶ ",
            inner.right().saturating_sub(x),
            design.style(TextStyle::Body),
        );
        let max = inner.right().saturating_sub(x);
        put_trunc(buf, x, y, &source, max, design.style(TextStyle::Body));
        y = y.saturating_add(1);
        if let Some(probe) = &self.cast_info.probe {
            let summary = probe_summary(probe);
            let mut x = put(
                buf,
                inner.x,
                y,
                "Probe   ffprobe: ",
                inner.width,
                design.style(TextStyle::Dim),
            );
            x = put(
                buf,
                x,
                y,
                &summary,
                inner.right().saturating_sub(x),
                design.style(TextStyle::Body),
            );
            let _ = x;
            y = y.saturating_add(1);
        }
        let plan = match step {
            CastStep::Probing => "Probing with ffprobe…".to_string(),
            CastStep::Serving => "Direct play · serving the file as-is".to_string(),
            CastStep::Remuxing => "Remux to MPEG-TS · video copy".to_string(),
            CastStep::Transcoding => "Transcode to MPEG-TS · H.264 + AAC".to_string(),
            CastStep::Connecting => "Connecting to TV · SetAVTransportURI + Play".to_string(),
        };
        let mut x = put(
            buf,
            inner.x,
            y,
            "Plan    ",
            inner.width,
            design.style(TextStyle::Dim),
        );
        x = put(
            buf,
            x,
            y,
            &plan,
            inner.right().saturating_sub(x),
            design.style(TextStyle::Body),
        );
        let _ = x;
        y = y.saturating_add(2);
        match step {
            CastStep::Remuxing | CastStep::Transcoding if self.cast_progress.is_some() => {
                let progress = self.cast_progress.unwrap_or(0.0).clamp(0.0, 1.0);
                draw_gauge_with(
                    buf,
                    Rect {
                        x: inner.x,
                        y,
                        width: inner.width,
                        height: 1,
                    },
                    design,
                    progress,
                    "",
                    ColorRole::Accent,
                );
            }
            CastStep::Remuxing | CastStep::Transcoding => {
                let detail = if matches!(step, CastStep::Transcoding) {
                    "Transcoding (ffmpeg) · live MPEG-TS, indeterminate"
                } else {
                    "Remuxing (ffmpeg) · waiting for the TV to fetch the stream"
                };
                let line = format!("{} {detail}…", self.spinner_frame());
                put(
                    buf,
                    inner.x,
                    y,
                    &line,
                    inner.width,
                    design.style(TextStyle::Title),
                );
            }
            _ => {
                let line = format!("{} {}…", self.spinner_frame(), step.label());
                put(
                    buf,
                    inner.x,
                    y,
                    &line,
                    inner.width,
                    design.style(TextStyle::Title),
                );
            }
        }
        if !self.progress_detail.is_empty() {
            put(
                buf,
                inner.x,
                y.saturating_add(1),
                &self.progress_detail,
                inner.width,
                design.style(TextStyle::Dim),
            );
        }
        y = y.saturating_add(2);
        let step_line = match step {
            CastStep::Probing => "Step  Probing with ffprobe…",
            CastStep::Serving => "Step  Serving (direct) · TV fetches the file",
            CastStep::Remuxing => "Step  Remuxing (ffmpeg) · TV starts when the stream opens",
            CastStep::Transcoding => "Step  Transcoding (ffmpeg) · TV starts when the stream opens",
            CastStep::Connecting => "Step  Connecting · SetAVTransportURI + Play",
        };
        let _ = put_wrap(
            buf,
            inner.x,
            y,
            inner.width,
            inner.bottom(),
            step_line,
            Style::default().fg(design.color(ColorRole::Warn)),
        );
        y = y.saturating_add(2);
        let cancel = "x cancel   Esc cancel & close";
        put(
            buf,
            inner.x,
            y,
            cancel,
            inner.width,
            design.style(TextStyle::Dim),
        );
        self.hit_boxes.push((
            Rect {
                x: inner.x,
                y,
                width: inner.width.min(12),
                height: 1,
            },
            4003,
        ));
        let _ = &mut y;
    }

    fn draw_playing(&mut self, buf: &mut Buffer, inner: Rect, mut y: u16, design: &Design) {
        let title = self.cast_info.title.as_str();
        put(
            buf,
            inner.x,
            y,
            title,
            inner.width,
            design.style(TextStyle::Title),
        );
        y = y.saturating_add(1);
        let source = self.cast_info.source_text.as_str();
        let mode = self.cast_info.mode_label;
        let mut x = put(
            buf,
            inner.x,
            y,
            "Source  ",
            inner.width,
            design.style(TextStyle::Dim),
        );
        x = put(
            buf,
            x,
            y,
            "▶ ",
            inner.right().saturating_sub(x),
            design.style(TextStyle::Body),
        );
        x = put_trunc(
            buf,
            x,
            y,
            source,
            inner.right().saturating_sub(x),
            design.style(TextStyle::Body),
        );
        x = put(
            buf,
            x,
            y,
            " · ",
            inner.right().saturating_sub(x),
            design.style(TextStyle::Dim),
        );
        let _ = put(
            buf,
            x,
            y,
            mode,
            inner.right().saturating_sub(x),
            design.style(TextStyle::Dim),
        );
        y = y.saturating_add(1);
        let reason = self.cast_info.reason.as_str();
        if !reason.is_empty() {
            let _ = put_trunc(
                buf,
                inner.x + 8,
                y,
                reason,
                inner.width.saturating_sub(8),
                design.style(TextStyle::Dim),
            );
            y = y.saturating_add(1);
        }
        y = y.saturating_add(1);
        let (word, glyph, role) = if self.transport.is_paused() {
            ("Paused", Glyph::Pause.cell(), ColorRole::Warn)
        } else if self.transport.is_stopped() {
            ("Stopped", Glyph::Stop.cell(), ColorRole::Danger)
        } else {
            ("Playing", Glyph::Play.cell(), ColorRole::Ok)
        };
        let style = Style::default()
            .fg(design.color(role))
            .add_modifier(Modifier::BOLD);
        let x = put(buf, inner.x, y, glyph, inner.width, style);
        put(
            buf,
            x.saturating_add(1),
            y,
            word,
            inner.right().saturating_sub(x.saturating_add(1)),
            style,
        );
        y = y.saturating_add(1);
        let position = self.transport.position_secs.unwrap_or(0);
        let progress = match self.transport.duration_secs {
            Some(total) if total > 0 => (position as f64 / total as f64).clamp(0.0, 1.0),
            _ => 0.0,
        };
        let bar = Rect {
            x: inner.x,
            y,
            width: inner.width,
            height: 1,
        };
        if self.transport.duration_secs.unwrap_or(0) > 0 {
            draw_progress(
                buf,
                bar,
                design,
                progress,
                &self.position_label,
                ColorRole::Accent,
            );
        } else {
            let x = put(
                buf,
                inner.x,
                y,
                &self.position_label,
                inner.width,
                design.style(TextStyle::Body),
            );
            put(
                buf,
                x,
                y,
                "  live",
                inner.right().saturating_sub(x),
                design.style(TextStyle::Dim),
            );
        }
        y = y.saturating_add(2);
        let volume = if self.volume_label.is_empty() {
            "—"
        } else {
            self.volume_label.as_str()
        };
        let mut x = put(
            buf,
            inner.x,
            y,
            "Volume  ",
            inner.width,
            design.style(TextStyle::Dim),
        );
        x = put(
            buf,
            x,
            y,
            volume,
            inner.right().saturating_sub(x),
            design.style(TextStyle::Body),
        );
        let url = self.cast_info.url.as_str();
        if !url.is_empty() {
            x = put(
                buf,
                x,
                y,
                "       TV: ",
                inner.right().saturating_sub(x),
                design.style(TextStyle::Dim),
            );
            let _ = put_trunc(
                buf,
                x,
                y,
                url,
                inner.right().saturating_sub(x),
                design.style(TextStyle::Dim),
            );
        }
        if self.pointer_mode {
            y = y.saturating_add(2);
            let items: [(&str, usize); 9] = [
                ("Pause / Play", 5000),
                ("Stop", 5001),
                ("−10s", 5002),
                ("+10s", 5003),
                ("Vol −", 5004),
                ("Vol +", 5005),
                ("Mute", 5006),
                ("Source", 5007),
                ("TVs", 5008),
            ];
            let mut x = inner.x;
            for (label, id) in items {
                let text = format!("[ {label} ]");
                let width = text.chars().count() as u16;
                if x + width + 1 > inner.right() {
                    break;
                }
                let next = put(buf, x, y, &text, inner.width, design.style(TextStyle::Key));
                self.hit_boxes.push((
                    Rect {
                        x,
                        y,
                        width,
                        height: 1,
                    },
                    id,
                ));
                x = next.saturating_add(1);
            }
        }
    }

    fn draw_failed(&mut self, buf: &mut Buffer, inner: Rect, mut y: u16, design: &Design) {
        let line = format!("{} {}", Glyph::Warning.cell(), self.error_text);
        y = put_wrap(
            buf,
            inner.x,
            y,
            inner.width,
            inner.bottom(),
            &line,
            design.style(TextStyle::Danger),
        );
        y = y.saturating_add(1);
        let source = if self.cast_info.source_text.is_empty() {
            self.input.text().to_string()
        } else {
            self.cast_info.source_text.clone()
        };
        let mut x = put(
            buf,
            inner.x,
            y,
            "Source  ",
            inner.width,
            design.style(TextStyle::Dim),
        );
        x = put(
            buf,
            x,
            y,
            "▶ ",
            inner.right().saturating_sub(x),
            design.style(TextStyle::Body),
        );
        put_trunc(
            buf,
            x,
            y,
            &source,
            inner.right().saturating_sub(x),
            design.style(TextStyle::Body),
        );
        y = y.saturating_add(1);
        put(
            buf,
            inner.x,
            y,
            "Clean   TV stop sent · HTTP server closed · no ffmpeg running",
            inner.width,
            design.style(TextStyle::Dim),
        );
        y = y.saturating_add(2);
        let rows: [(&str, &str, usize); 3] = [
            ("▸ ↻ Retry", "Enter retries the same TV and source", 4000),
            ("  ↩ Change source", "s", 4001),
            ("  ⏺ Choose another TV", "t", 4002),
        ];
        for (label, hint, id) in rows {
            put(
                buf,
                inner.x,
                y,
                label,
                inner.width,
                design.style(if id == 4000 {
                    TextStyle::Title
                } else {
                    TextStyle::Body
                }),
            );
            put(
                buf,
                inner.x + 28,
                y,
                hint,
                inner.width.saturating_sub(28),
                design.style(TextStyle::Dim),
            );
            self.hit_boxes.push((
                Rect {
                    x: inner.x,
                    y,
                    width: inner.width,
                    height: 1,
                },
                id,
            ));
            y = y.saturating_add(1);
        }
    }
}

fn put_wrap(
    buf: &mut Buffer,
    x: u16,
    mut y: u16,
    width: u16,
    bottom: u16,
    text: &str,
    style: Style,
) -> u16 {
    if width == 0 || y >= bottom {
        return y;
    }
    let mut remaining = text;
    while !remaining.is_empty() && y < bottom {
        let max = width as usize;
        if remaining.chars().count() <= max {
            put(buf, x, y, remaining, width, style);
            return y.saturating_add(1);
        }
        let mut cut = 0usize;
        let mut width_used = 0usize;
        for ch in remaining.chars() {
            let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
            if width_used + w > max {
                break;
            }
            width_used += w;
            cut += ch.len_utf8();
        }
        if cut == 0 {
            return y.saturating_add(1);
        }
        put(buf, x, y, &remaining[..cut], width, style);
        remaining = remaining[cut..].trim_start();
        y = y.saturating_add(1);
    }
    y
}

// Local helper for role-based styles that are not a TextStyle variant.
impl StreamingScreen {
    #[allow(dead_code)]
    fn role_style(design: &Design, role: ColorRole) -> Style {
        Style::default().fg(design.color(role))
    }
}
