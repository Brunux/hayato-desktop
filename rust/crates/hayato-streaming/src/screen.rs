//! The Hayato Streaming Studio screen (spec 028).
//!
//! A single-window studio: a persistent TV rail on wide grids, one phase-driven
//! main card, and one legend. All network, probe and ffmpeg work happens on
//! worker threads; `draw` only reads cached state and static tables.

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use hayato_ui::widgets::{
    ActionItem, ActionStrip, BRAILLE_SPINNER, Input, InputAction, put, put_trunc,
};
use hayato_ui::{
    BodyCtx, ColorRole, Design, Glyph, Header, KeyHint, ListState, Outcome, Row, Screen, TextStyle,
    draw_card, draw_card_with, draw_gauge_with, draw_progress, put_wrap,
};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use crate::cast::{CastCommand, CastEvent, CastWorker};
use crate::media::Probe;
use crate::pick::{self, PickAction, PickState};
use crate::session::{CastStep, TransportSnapshot, format_duration, format_position};
use crate::ssdp::{self, Device};
use crate::store::{SavedSourceMode, StoredState};
use crate::sub_ui::{self, SubReturnTo, SubUiState, SubWizardStep, SubWorkerMsg, WIZARD_LANGS};
use crate::subtitles::{self, ParsedMedia, SubProvider};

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
    Source {
        mode: SourceMode,
    },
    PickFile,
    Casting {
        step: CastStep,
    },
    Playing,
    Subtitles {
        return_to: SubReturnTo,
    },
    SubtitleSearch {
        return_to: SubReturnTo,
    },
    SubtitleWizard {
        step: SubWizardStep,
        return_to: SubReturnTo,
    },
    Stopping {
        then: AfterStop,
    },
    Failed {
        retry: RetryTarget,
    },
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
            Phase::PickFile => "pick-file",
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
            Phase::Subtitles { .. } => "subtitles",
            Phase::SubtitleSearch { .. } => "subtitle-search",
            Phase::SubtitleWizard { .. } => "subtitle-wizard",
            Phase::Stopping { .. } => "stopping",
            Phase::Failed { .. } => "failed",
        }
    }

    fn casts(&self) -> bool {
        matches!(
            self,
            Phase::Casting { .. }
                | Phase::Playing
                | Phase::Stopping { .. }
                | Phase::Subtitles {
                    return_to: SubReturnTo::Playing
                }
                | Phase::SubtitleSearch {
                    return_to: SubReturnTo::Playing
                }
                | Phase::SubtitleWizard {
                    return_to: SubReturnTo::Playing,
                    ..
                }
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
    redacted_endpoint: String,
    probe: Option<Probe>,
    media: ParsedMedia,
    display_title: String,
    badges_line: String,
}

impl CastInfo {
    fn from_parts(
        title: String,
        source_text: String,
        reason: String,
        mode_label: &'static str,
        redacted_endpoint: String,
        probe: Option<Probe>,
    ) -> Self {
        let parse_src = if !title.is_empty() {
            title.as_str()
        } else {
            source_text.as_str()
        };
        let media = subtitles::parse_media_info(parse_src);
        let display_title = media.display_title();
        let badges_line = if media.badges.is_empty() {
            String::new()
        } else {
            media.badges.join(" · ")
        };
        Self {
            title,
            source_text,
            reason,
            mode_label,
            redacted_endpoint,
            probe,
            media,
            display_title,
            badges_line,
        }
    }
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

fn build_mode_strip(mode: SourceMode) -> ActionStrip {
    let mut strip = ActionStrip::new(vec![
        ActionItem::new("file", "File", ""),
        ActionItem::new("url", "URL", ""),
    ]);
    strip.set_active(Some(match mode {
        SourceMode::File => 0,
        SourceMode::Url => 1,
    }));
    strip
}

fn build_playing_strip() -> ActionStrip {
    ActionStrip::new(vec![
        ActionItem::new("play-pause", "Space", "play/pause"),
        ActionItem::new("seek-back", "←", "−10s"),
        ActionItem::new("seek-fwd", "→", "+10s"),
        ActionItem::new("subs", "s", "subs"),
        ActionItem::new("mute", "m", "mute"),
        ActionItem::new("tv", "t", "tv"),
        ActionItem::new("stop", "x", "stop"),
    ])
}

fn build_casting_strip() -> ActionStrip {
    ActionStrip::new(vec![ActionItem::new("cancel", "x", "cancel")])
}

pub struct StreamingScreen {
    phase: Phase,
    devices: Vec<Device>,
    tv_list: ListState,
    tv_ips: Vec<String>,
    tv_models: Vec<String>,
    tv_rail_title: String,
    selected_tv: Option<String>,
    source_mode: SourceMode,
    input: Input,
    proxy: bool,
    recents: StoredState,
    recents_list: ListState,
    pick: PickState,
    sub: SubUiState,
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
    pick_area: Cell<Rect>,
    mode_strip: ActionStrip,
    mode_strip_area: Cell<Rect>,
    playing_strip: ActionStrip,
    casting_strip: ActionStrip,
    action_strip_area: Cell<Rect>,
    progress_label: String,
    volume_label: String,
    volume_pct_label: String,
    position_label: String,
    elapsed_label: String,
    duration_label: String,
    remaining_label: String,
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
        let sub_ui = SubUiState::new(&recents.subtitles);
        let mut screen = Self {
            phase: Phase::Discovering,
            devices: Vec::new(),
            tv_list: ListState::new().with_empty("Searching…"),
            tv_ips: Vec::new(),
            tv_models: Vec::new(),
            tv_rail_title: String::from("TVs · 0 found"),
            selected_tv: None,
            source_mode,
            input: Input::new(),
            proxy,
            recents,
            recents_list: ListState::new().with_empty("No recent files yet"),
            pick: PickState::new(),
            sub: sub_ui,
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
            pick_area: Cell::new(Rect::default()),
            mode_strip: build_mode_strip(source_mode),
            mode_strip_area: Cell::new(Rect::default()),
            playing_strip: build_playing_strip(),
            casting_strip: build_casting_strip(),
            action_strip_area: Cell::new(Rect::default()),
            progress_label: String::from("—"),
            volume_label: String::new(),
            volume_pct_label: String::from(" —  "),
            position_label: String::new(),
            elapsed_label: String::from("0:00"),
            duration_label: String::new(),
            remaining_label: String::new(),
            cast_progress: None,
            progress_detail: String::new(),
            persist: true,
        };
        screen.refresh_recents_rows();
        screen.start_discovery();
        screen
    }

    /// Open Streaming with `path` prefilled in `Source { mode: File }` and
    /// `selected_tv` seeded from `last_tv` (never auto-casting before Enter).
    pub fn new_with_file(path: String) -> Self {
        let mut screen = Self::new();
        screen.source_mode = SourceMode::File;
        screen.mode_strip.set_active(Some(0));
        if !std::path::Path::new(&path).is_file() {
            screen.inline_error = Some("file not found".into());
        }
        screen.input.set(path);
        // Seed known TVs from state so Source is ready immediately while SSDP
        // refreshes in the background.
        let saved_tvs: Vec<Device> = screen
            .recents
            .tvs
            .iter()
            .filter(|t| !t.location.is_empty())
            .map(Device::from_saved)
            .collect();
        if !saved_tvs.is_empty() {
            for dev in saved_tvs {
                screen.add_device(dev);
            }
            screen.set_phase(Phase::Source {
                mode: SourceMode::File,
            });
        }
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
        let mut num = 0usize;
        for recent in &self.recents.recents {
            let path = std::path::Path::new(&recent.path);
            if !subtitles::is_video_path(path) {
                continue;
            }
            num += 1;
            let parsed = subtitles::parse_media_info(&recent.path);
            let label = format!("{num}  {}", parsed.display_title());
            let parent = path
                .parent()
                .map(|p| p.display().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| ".".into());
            let detail = if recent.missing {
                format!("{parent} · missing")
            } else if !parsed.badges.is_empty() {
                format!("{} · {parent}", parsed.badges.join(" "))
            } else {
                parent
            };
            rows.push(Row::new(label).glyph(Glyph::Video).detail(detail));
        }
        self.recents_list.set_rows(rows);
    }

    fn refresh_tv_rows(&mut self) {
        self.tv_rail_title = format!("TVs · {} found", self.devices.len());
        self.tv_ips = self.devices.iter().map(Device::ip_string).collect();
        self.tv_models = self
            .devices
            .iter()
            .map(|d| {
                if d.is_lg() {
                    "webOS".to_string()
                } else if d.model.is_empty() {
                    "UPnP".to_string()
                } else {
                    d.model.clone()
                }
            })
            .collect();
        let mut rows = Vec::with_capacity(self.devices.len());
        let selected_id = self.selected_tv.as_deref();
        let is_casting = self.phase.casts();
        for device in &self.devices {
            let model = if device.is_lg() {
                "webOS".to_string()
            } else if device.model.is_empty() {
                "UPnP".to_string()
            } else {
                device.model.clone()
            };
            let is_active = selected_id
                .is_some_and(|s| s == device.udn || s == device.location || s == device.name);
            let badge = if is_active && is_casting {
                " · playing"
            } else if is_active {
                " · selected"
            } else {
                ""
            };
            rows.push(
                Row::new(device.short_name().to_string())
                    .glyph(Glyph::Display)
                    .detail(format!("{} · {model}{badge}", device.ip_string())),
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
        self.mode_strip.set_active(Some(match self.source_mode {
            SourceMode::File => 0,
            SourceMode::Url => 1,
        }));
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

    fn open_pick_file(&mut self) {
        let dir = pick::initial_dir(self.input.text(), &self.recents.recents);
        self.pick.open(dir);
        self.set_phase(Phase::PickFile);
    }

    fn handle_pick_action(&mut self, action: PickAction) {
        match action {
            PickAction::EnteredDir => {
                self.refresh_chrome();
            }
            PickAction::CastFile(path) => {
                let text = path.display().to_string();
                self.input.set(text.clone());
                self.source_mode = SourceMode::File;
                self.mode_strip.set_active(Some(0));
                if !path.is_file() {
                    self.inline_error = Some("file not found".into());
                    self.set_phase(Phase::Source {
                        mode: SourceMode::File,
                    });
                    return;
                }
                self.start_cast_text(text, SourceMode::File);
            }
            PickAction::None => {}
        }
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
                self.cast_info = CastInfo::from_parts(
                    path.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| text.clone()),
                    text.clone(),
                    String::new(),
                    "probing",
                    String::new(),
                    None,
                );
                self.progress_label.clear();
                self.progress_label.push('—');
                self.sub.reset_for_movie(Some(path.clone()));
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
                self.cast_info = CastInfo::from_parts(
                    url.rsplit('/')
                        .next()
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&url)
                        .to_string(),
                    url.clone(),
                    if self.proxy {
                        "proxy relay through this laptop (MPEG-TS)".into()
                    } else {
                        "direct URL · TV fetches the link".into()
                    },
                    if self.proxy { "remux" } else { "direct" },
                    String::new(),
                    None,
                );
                self.progress_label.clear();
                self.progress_label.push('—');
                self.sub.reset_for_movie(None);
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
            // Release a pending TV connection prompt immediately (the worker's
            // HTTP wait polls the cancel flag) instead of waiting it out.
            cast.cancel();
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
                self.cast_info = CastInfo::from_parts(
                    title,
                    source_text,
                    reason,
                    mode_label,
                    sub_ui::format_redacted_endpoint(&url),
                    probe,
                );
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
            CastEvent::SubtitleApplied(res) => match res {
                Ok(()) => {
                    self.sub.is_error = false;
                    self.sub.notice = format!(
                        "Synced on TV ({} · {})",
                        self.sub.active_label,
                        subtitles::srt::format_offset(self.sub.offset_ms)
                    );
                }
                Err(err) => {
                    self.sub.is_error = true;
                    self.sub.notice = err;
                }
            },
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

    fn update_cached_labels(&mut self) {
        let position = self.transport.position_secs.unwrap_or(0);
        self.position_label = format_position(position, self.transport.duration_secs);
        self.elapsed_label = format_duration(position);
        if let Some(total) = self.transport.duration_secs.filter(|&d| d > 0) {
            self.duration_label = format_duration(total);
            self.remaining_label = format!("-{}", format_duration(total.saturating_sub(position)));
        } else {
            self.duration_label.clear();
            self.remaining_label.clear();
        }
        if let Some(volume) = self.transport.volume {
            self.volume_label = format!("{volume}%");
            self.volume_pct_label = format!("{volume:>3}%");
            if self.transport.muted == Some(true) {
                self.volume_label.push_str(" · Muted");
            }
        } else {
            self.volume_pct_label.clear();
            self.volume_pct_label.push_str(" —  ");
        }
        self.sub.refresh_cue_cache(position);
    }

    fn apply_snapshot(&mut self, snapshot: TransportSnapshot) {
        self.transport = snapshot;
        self.update_cached_labels();
        self.refresh_chrome();
    }

    fn refresh_chrome(&mut self) {
        self.header.status = Some(self.status_summary());
        self.keybar = self.build_keybar();
    }

    fn status_summary(&self) -> String {
        let count = self.devices.len();
        let tv_word = if count == 1 { "TV" } else { "TVs" };
        match &self.phase {
            Phase::Discovering => format!("{count} {tv_word} · searching…"),
            Phase::ChooseTv => match self.selected_device() {
                Some(tv) => format!("{count} {tv_word} · {}", tv.short_name()),
                None => format!("{count} {tv_word}"),
            },
            Phase::NoDevices => "0 TVs".into(),
            Phase::Source { .. } => match self.selected_device() {
                Some(tv) => format!("{count} {tv_word} · {}", tv.short_name()),
                None => format!("{count} {tv_word}"),
            },
            Phase::PickFile => self.pick.status.clone(),
            Phase::Casting { step } => match self.cast_progress {
                Some(p) => format!(
                    "{}% · {}",
                    (p.clamp(0.0, 1.0) * 100.0).round() as u32,
                    step.label().to_lowercase()
                ),
                None => step.label().to_string(),
            },
            Phase::Playing => {
                let state_word = if self.transport.is_paused() {
                    "Paused"
                } else if self.transport.is_stopped() {
                    "Stopped"
                } else {
                    "Playing"
                };
                if self.position_label.is_empty() {
                    state_word.into()
                } else {
                    format!("{state_word} · {}", self.position_label)
                }
            }
            Phase::Subtitles { .. } => {
                format!("Subs · {}", self.sub.summary_line())
            }
            Phase::SubtitleSearch { .. } => {
                let name = self
                    .recents
                    .subtitles
                    .provider
                    .map(SubProvider::label)
                    .unwrap_or("Online");
                format!("Online Subs · {name}")
            }
            Phase::SubtitleWizard { step, .. } => {
                format!("Setup · Step {} of 4", step.index())
            }
            Phase::Stopping { .. } => "Stopping…".into(),
            Phase::Failed { .. } => "Cast failed".into(),
        }
    }

    fn build_keybar(&self) -> Vec<KeyHint> {
        match &self.phase {
            Phase::Discovering | Phase::ChooseTv => vec![
                KeyHint::new("^R", "rescan"),
                KeyHint::new("↑↓", "select"),
                KeyHint::new("Enter", "choose"),
                KeyHint::new("?", "keys"),
                KeyHint::new("Esc", "close"),
            ],
            Phase::NoDevices => vec![
                KeyHint::new("Enter", "rescan"),
                KeyHint::new("^R", "rescan"),
                KeyHint::new("?", "keys"),
                KeyHint::new("Esc", "close"),
            ],
            Phase::Source { mode } => match mode {
                SourceMode::File => vec![
                    KeyHint::new("Enter", "cast"),
                    KeyHint::new("^O", "browse"),
                    KeyHint::new("Tab", "URL"),
                    KeyHint::new("1-5", "recent"),
                    KeyHint::new("Esc", "back"),
                ],
                SourceMode::Url => vec![
                    KeyHint::new("Enter", "cast"),
                    KeyHint::new("Tab", "file"),
                    KeyHint::new("p", "proxy"),
                    KeyHint::new("Esc", "back"),
                ],
            },
            Phase::PickFile => vec![
                KeyHint::new("^H", "dotfiles"),
                KeyHint::new("↑↓", "select"),
                KeyHint::new("Enter", "cast"),
                KeyHint::new("Bksp", "up"),
                KeyHint::new("Esc", "back"),
            ],
            Phase::Casting { .. } => vec![
                KeyHint::new("x", "cancel"),
                KeyHint::new("?", "keys"),
                KeyHint::new("Esc", "cancel"),
            ],
            Phase::Playing => vec![
                KeyHint::new("Space", "play/pause"),
                KeyHint::new("←→", "±10s"),
                KeyHint::new("s", "subs"),
                KeyHint::new("x", "stop"),
                KeyHint::new("?", "keys"),
                KeyHint::new("Esc", "close"),
            ],
            Phase::Subtitles { .. } => vec![
                KeyHint::new("Enter", "apply"),
                KeyHint::new("[]", "±0.5s"),
                KeyHint::new("o", "search"),
                KeyHint::new("w", "setup"),
                KeyHint::new("d", "off"),
                KeyHint::new("Esc", "back"),
            ],
            Phase::SubtitleSearch { .. } => vec![
                KeyHint::new("Enter", "apply"),
                KeyHint::new("b", "bad sync"),
                KeyHint::new("f", "filter"),
                KeyHint::new("s", "sort"),
                KeyHint::new("Tab", "query"),
                KeyHint::new("Esc", "back"),
            ],
            Phase::SubtitleWizard { step, .. } => match step {
                SubWizardStep::Test => vec![
                    KeyHint::new("Enter", "save"),
                    KeyHint::new("t", "test"),
                    KeyHint::new("←", "back"),
                    KeyHint::new("Esc", "cancel"),
                ],
                _ => vec![
                    KeyHint::new("Enter", "next"),
                    KeyHint::new("←", "back"),
                    KeyHint::new("Esc", "cancel"),
                ],
            },
            Phase::Stopping { .. } => vec![KeyHint::new("Esc", "close")],
            Phase::Failed { .. } => vec![
                KeyHint::new("Enter", "retry"),
                KeyHint::new("s", "source"),
                KeyHint::new("t", "tv"),
                KeyHint::new("?", "keys"),
                KeyHint::new("Esc", "back"),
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
        let sub_ui = SubUiState::new(&recents.subtitles);
        let mut screen = Self {
            phase: fixture.phase,
            devices: fixture.devices,
            tv_list: ListState::new().with_empty("Searching…"),
            tv_ips: Vec::new(),
            tv_models: Vec::new(),
            tv_rail_title: String::from("TVs · 0 found"),
            selected_tv: fixture.selected_tv,
            source_mode: fixture.source_mode,
            input: Input::new(),
            proxy: recents.proxy,
            recents,
            recents_list: ListState::new().with_empty("No recent files yet"),
            pick: PickState::new(),
            sub: sub_ui,
            header: Header::new("Hayato").subtitle("Streaming"),
            keybar: Vec::new(),
            discovery_rx: None,
            discovery_error: None,
            cast: None,
            cast_info: CastInfo::from_parts(
                fixture.title,
                fixture.source_text,
                fixture.reason,
                fixture.mode_label,
                sub_ui::format_redacted_endpoint(&fixture.url),
                None,
            ),
            transport: fixture.transport,
            inline_error: None,
            error_text: fixture.error_text,
            spinner: 0,
            pointer_mode: fixture.pointer_mode,
            hit_boxes: Vec::with_capacity(24),
            tv_area: Cell::new(Rect::default()),
            recents_area: Cell::new(Rect::default()),
            pick_area: Cell::new(Rect::default()),
            mode_strip: build_mode_strip(fixture.source_mode),
            mode_strip_area: Cell::new(Rect::default()),
            playing_strip: build_playing_strip(),
            casting_strip: build_casting_strip(),
            action_strip_area: Cell::new(Rect::default()),
            progress_label: String::from("—"),
            volume_label: String::new(),
            volume_pct_label: String::from(" —  "),
            position_label: String::new(),
            elapsed_label: String::from("0:00"),
            duration_label: String::new(),
            remaining_label: String::new(),
            cast_progress: fixture.progress,
            progress_detail: String::new(),
            persist: false,
        };
        if !fixture.input_text.is_empty() {
            screen.input.set(fixture.input_text);
        }
        screen.refresh_recents_rows();
        screen.refresh_tv_rows();
        screen.update_cached_labels();
        if screen.progress_label == "—" {
            screen.progress_label.clear();
        }
        screen.refresh_chrome();
        screen
    }

    pub fn with_pick_state(mut self, pick: PickState) -> Self {
        self.pick = pick;
        self.refresh_chrome();
        self
    }

    /// Seed subtitle UI state for golden snapshots and tests.
    pub fn with_sub_state(mut self, mut sub: SubUiState) -> Self {
        sub.refresh_search_view(&self.recents);
        sub.refresh_track_rows();
        let pos = self.transport.position_secs.unwrap_or(0);
        sub.refresh_cue_cache(pos);
        self.sub = sub;
        self.refresh_chrome();
        self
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
        self.pick_area.set(Rect::default());
        self.mode_strip_area.set(Rect::default());
        self.action_strip_area.set(Rect::default());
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
                if ctrl
                    && matches!(key.code, KeyCode::Char('o') | KeyCode::Char('O'))
                    && self.source_mode == SourceMode::File
                {
                    self.open_pick_file();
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
            Phase::PickFile => {
                if key.code == KeyCode::Esc {
                    if !self.pick.list.filter().is_empty() {
                        self.pick.list.set_filter("");
                    } else {
                        self.set_phase(Phase::Source {
                            mode: SourceMode::File,
                        });
                    }
                    return Outcome::Consumed;
                }
                if ctrl && matches!(key.code, KeyCode::Char('h') | KeyCode::Char('H')) {
                    self.pick.toggle_hidden();
                    self.refresh_chrome();
                    return Outcome::Consumed;
                }
                if key.code == KeyCode::Enter {
                    let action = self.pick.activate_selected();
                    self.handle_pick_action(action);
                    return Outcome::Consumed;
                }
                if key.code == KeyCode::Backspace && self.pick.list.filter().is_empty() {
                    if self.pick.go_up() {
                        self.refresh_chrome();
                    }
                    return Outcome::Consumed;
                }
                let h = self.pick_area.get().height.max(4);
                if matches!(
                    key.code,
                    KeyCode::Up
                        | KeyCode::Down
                        | KeyCode::PageUp
                        | KeyCode::PageDown
                        | KeyCode::Home
                        | KeyCode::End
                ) {
                    let _ = self.pick.list.handle(key, h, design);
                    return Outcome::Consumed;
                }
                let _ = self.pick.list.type_filter(key);
                Outcome::Consumed
            }
            Phase::Casting { .. } => match key.code {
                KeyCode::Char('x') | KeyCode::Char('X') if !ctrl && !alt => {
                    self.request_stop(AfterStop::Source);
                    Outcome::Consumed
                }
                KeyCode::Esc => {
                    self.request_stop(AfterStop::Source);
                    Outcome::Consumed
                }
                _ => Outcome::Consumed,
            },
            Phase::Playing => {
                if key.code == KeyCode::Esc {
                    return Outcome::Continue;
                }
                match key.code {
                    KeyCode::Char('s') if !ctrl && !alt => {
                        self.set_phase(Phase::Subtitles {
                            return_to: SubReturnTo::Playing,
                        });
                        return Outcome::Consumed;
                    }
                    KeyCode::Char('o') if !ctrl && !alt => {
                        if self.recents.subtitles.is_configured() {
                            self.sub.search_focus_input = false;
                            self.set_phase(Phase::SubtitleSearch {
                                return_to: SubReturnTo::Playing,
                            });
                        } else {
                            self.open_subtitle_wizard(SubReturnTo::Playing);
                        }
                        return Outcome::Consumed;
                    }
                    KeyCode::Char('[') if !ctrl && !alt => {
                        self.adjust_sub_offset(-500);
                        return Outcome::Consumed;
                    }
                    KeyCode::Char(']') if !ctrl && !alt => {
                        self.adjust_sub_offset(500);
                        return Outcome::Consumed;
                    }
                    KeyCode::Char('{') if !ctrl && !alt => {
                        self.adjust_sub_offset(-2000);
                        return Outcome::Consumed;
                    }
                    KeyCode::Char('}') if !ctrl && !alt => {
                        self.adjust_sub_offset(2000);
                        return Outcome::Consumed;
                    }
                    KeyCode::Char('0') if !ctrl && !alt => {
                        self.set_sub_offset(0);
                        return Outcome::Consumed;
                    }
                    KeyCode::Char('f') if !ctrl && !alt => {
                        self.cycle_sub_fps();
                        return Outcome::Consumed;
                    }
                    _ => {}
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
            Phase::Subtitles { return_to } => {
                let rt = *return_to;
                match key.code {
                    KeyCode::Esc => {
                        self.return_from_subtitles(rt);
                        Outcome::Consumed
                    }
                    KeyCode::Up
                    | KeyCode::Down
                    | KeyCode::PageUp
                    | KeyCode::PageDown
                    | KeyCode::Home
                    | KeyCode::End => {
                        let h = self.sub.tracks_area.get().height.max(4);
                        let _ = self.sub.track_list.handle(key, h, design);
                        Outcome::Consumed
                    }
                    KeyCode::Enter => {
                        self.apply_selected_sub_track();
                        Outcome::Consumed
                    }
                    KeyCode::Char('d') if !ctrl && !alt => {
                        self.disable_subtitles();
                        Outcome::Consumed
                    }
                    KeyCode::Char('[') if !ctrl && !alt => {
                        self.adjust_sub_offset(-500);
                        Outcome::Consumed
                    }
                    KeyCode::Char(']') if !ctrl && !alt => {
                        self.adjust_sub_offset(500);
                        Outcome::Consumed
                    }
                    KeyCode::Char('{') if !ctrl && !alt => {
                        self.adjust_sub_offset(-2000);
                        Outcome::Consumed
                    }
                    KeyCode::Char('}') if !ctrl && !alt => {
                        self.adjust_sub_offset(2000);
                        Outcome::Consumed
                    }
                    KeyCode::Char('0') if !ctrl && !alt => {
                        self.set_sub_offset(0);
                        Outcome::Consumed
                    }
                    KeyCode::Char('f') if !ctrl && !alt => {
                        self.cycle_sub_fps();
                        Outcome::Consumed
                    }
                    KeyCode::Char('o') if !ctrl && !alt => {
                        if self.recents.subtitles.is_configured() {
                            self.sub.search_focus_input = false;
                            self.set_phase(Phase::SubtitleSearch { return_to: rt });
                            if self.sub.results.is_empty()
                                && !self.sub.search_query.text().trim().is_empty()
                            {
                                self.sub.spawn_search(&self.recents.subtitles);
                            }
                        } else {
                            self.open_subtitle_wizard(rt);
                        }
                        Outcome::Consumed
                    }
                    KeyCode::Char('w') if !ctrl && !alt => {
                        self.open_subtitle_wizard(rt);
                        Outcome::Consumed
                    }
                    _ => Outcome::Consumed,
                }
            }
            Phase::SubtitleSearch { return_to } => {
                let rt = *return_to;
                if key.code == KeyCode::Esc {
                    self.set_phase(Phase::Subtitles { return_to: rt });
                    return Outcome::Consumed;
                }
                if key.code == KeyCode::Tab {
                    self.sub.search_focus_input = !self.sub.search_focus_input;
                    return Outcome::Consumed;
                }
                if self.sub.search_focus_input {
                    if key.code == KeyCode::Enter {
                        self.sub.search_focus_input = false;
                        self.sub.spawn_search(&self.recents.subtitles);
                        return Outcome::Consumed;
                    }
                    if Input::handles_edit_key(key) {
                        let _ = self.sub.search_query.handle(key);
                    }
                    return Outcome::Consumed;
                }
                match key.code {
                    KeyCode::Up => {
                        let h = self.sub.results_area.get().height.max(4) as usize;
                        self.sub.move_search_cursor(-1, (h / 2).max(1));
                        Outcome::Consumed
                    }
                    KeyCode::Down => {
                        let h = self.sub.results_area.get().height.max(4) as usize;
                        self.sub.move_search_cursor(1, (h / 2).max(1));
                        Outcome::Consumed
                    }
                    KeyCode::PageUp => {
                        let h = self.sub.results_area.get().height.max(4) as usize;
                        let page = (h / 2).max(1);
                        self.sub.move_search_cursor(-(page as isize), page);
                        Outcome::Consumed
                    }
                    KeyCode::PageDown => {
                        let h = self.sub.results_area.get().height.max(4) as usize;
                        let page = (h / 2).max(1);
                        self.sub.move_search_cursor(page as isize, page);
                        Outcome::Consumed
                    }
                    KeyCode::Home => {
                        self.sub.move_search_cursor(isize::MIN / 2, 1);
                        Outcome::Consumed
                    }
                    KeyCode::End => {
                        self.sub.move_search_cursor(isize::MAX / 2, 1);
                        Outcome::Consumed
                    }
                    KeyCode::Enter => {
                        if let Some(res) = self.sub.selected_search_result().cloned() {
                            self.sub.spawn_download(res, &self.recents.subtitles);
                        } else {
                            self.sub.spawn_search(&self.recents.subtitles);
                        }
                        Outcome::Consumed
                    }
                    KeyCode::Char('b') if !ctrl && !alt => {
                        if let Some(res) = self.sub.selected_search_result().cloned() {
                            let mk = self.sub.movie_key();
                            let next = self.recents.toggle_subtitle_out_of_sync(
                                &mk,
                                &res.id,
                                &res.release,
                            );
                            self.save_state();
                            self.sub.refresh_search_view(&self.recents);
                            self.sub.is_error = false;
                            self.sub.notice = format!("Marked {} as {}", res.release, next.badge());
                        }
                        Outcome::Consumed
                    }
                    KeyCode::Char('f') if !ctrl && !alt => {
                        self.sub.search_filter = self.sub.search_filter.next();
                        self.sub.refresh_search_view(&self.recents);
                        self.sub.is_error = false;
                        self.sub.notice = format!(
                            "Filter: {} ({} shown)",
                            self.sub.search_filter.label(),
                            self.sub.visible_results.len()
                        );
                        Outcome::Consumed
                    }
                    KeyCode::Char('s') if !ctrl && !alt => {
                        self.sub.search_sort = self.sub.search_sort.next();
                        self.sub.refresh_search_view(&self.recents);
                        self.sub.is_error = false;
                        self.sub.notice = format!("Sort: {}", self.sub.search_sort.label());
                        Outcome::Consumed
                    }
                    KeyCode::Char('w') if !ctrl && !alt => {
                        self.open_subtitle_wizard(rt);
                        Outcome::Consumed
                    }
                    _ => Outcome::Consumed,
                }
            }
            Phase::SubtitleWizard { step, return_to } => {
                let st = *step;
                let rt = *return_to;
                if key.code == KeyCode::Esc {
                    self.set_phase(Phase::Subtitles { return_to: rt });
                    return Outcome::Consumed;
                }
                if key.code == KeyCode::Left && st != SubWizardStep::ApiKey {
                    if let Some(prev) = st.prev() {
                        self.set_phase(Phase::SubtitleWizard {
                            step: prev,
                            return_to: rt,
                        });
                    }
                    return Outcome::Consumed;
                }
                match st {
                    SubWizardStep::Provider => match key.code {
                        KeyCode::Up | KeyCode::Down => {
                            let _ = self.sub.wizard_provider_list.handle(key, 6, design);
                            if let Some(i) = self.sub.wizard_provider_list.selected_index()
                                && let Some(p) = SubProvider::ALL.get(i).copied()
                            {
                                self.sub.wizard_provider = p;
                            }
                            Outcome::Consumed
                        }
                        KeyCode::Enter => {
                            if let Some(i) = self.sub.wizard_provider_list.selected_index()
                                && let Some(p) = SubProvider::ALL.get(i).copied()
                            {
                                self.sub.wizard_provider = p;
                            }
                            self.set_phase(Phase::SubtitleWizard {
                                step: SubWizardStep::Language,
                                return_to: rt,
                            });
                            Outcome::Consumed
                        }
                        _ => Outcome::Consumed,
                    },
                    SubWizardStep::Language => match key.code {
                        KeyCode::Up | KeyCode::Down => {
                            let _ = self.sub.wizard_lang_list.handle(key, 8, design);
                            if let Some(i) = self.sub.wizard_lang_list.selected_index()
                                && let Some((code, _)) = WIZARD_LANGS.get(i)
                            {
                                self.sub.wizard_lang = (*code).to_string();
                            }
                            Outcome::Consumed
                        }
                        KeyCode::Enter => {
                            if let Some(i) = self.sub.wizard_lang_list.selected_index()
                                && let Some((code, _)) = WIZARD_LANGS.get(i)
                            {
                                self.sub.wizard_lang = (*code).to_string();
                            }
                            self.set_phase(Phase::SubtitleWizard {
                                step: SubWizardStep::ApiKey,
                                return_to: rt,
                            });
                            Outcome::Consumed
                        }
                        _ => Outcome::Consumed,
                    },
                    SubWizardStep::ApiKey => {
                        if key.code == KeyCode::Enter {
                            self.set_phase(Phase::SubtitleWizard {
                                step: SubWizardStep::Test,
                                return_to: rt,
                            });
                            self.sub.spawn_wizard_test();
                            return Outcome::Consumed;
                        }
                        if Input::handles_edit_key(key) {
                            let _ = self.sub.wizard_key_input.handle(key);
                        }
                        Outcome::Consumed
                    }
                    SubWizardStep::Test => match key.code {
                        KeyCode::Char('t') if !ctrl && !alt => {
                            self.sub.spawn_wizard_test();
                            Outcome::Consumed
                        }
                        KeyCode::Enter => {
                            self.save_subtitle_wizard();
                            self.set_phase(Phase::Subtitles { return_to: rt });
                            Outcome::Consumed
                        }
                        _ => Outcome::Consumed,
                    },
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
                KeyCode::Esc => {
                    let mode = self.source_mode;
                    self.set_phase(Phase::Source { mode });
                    Outcome::Consumed
                }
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
            1000..=2999 => {
                let index = id - 1000;
                self.pick.list.select_index(index);
                let action = self.pick.activate_selected();
                self.handle_pick_action(action);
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
            5009 => {
                self.set_phase(Phase::Subtitles {
                    return_to: SubReturnTo::Playing,
                });
                Outcome::Consumed
            }
            6000 => {
                self.adjust_sub_offset(-2000);
                Outcome::Consumed
            }
            6001 => {
                self.adjust_sub_offset(-500);
                Outcome::Consumed
            }
            6002 => {
                self.set_sub_offset(0);
                Outcome::Consumed
            }
            6003 => {
                self.adjust_sub_offset(500);
                Outcome::Consumed
            }
            6004 => {
                self.adjust_sub_offset(2000);
                Outcome::Consumed
            }
            6005 => {
                self.cycle_sub_fps();
                Outcome::Consumed
            }
            6010 => {
                self.apply_selected_sub_track();
                Outcome::Consumed
            }
            6011 => {
                let rt = match self.phase {
                    Phase::Subtitles { return_to } => return_to,
                    _ => SubReturnTo::Playing,
                };
                if self.recents.subtitles.is_configured() {
                    self.sub.search_focus_input = false;
                    self.set_phase(Phase::SubtitleSearch { return_to: rt });
                    if self.sub.results.is_empty()
                        && !self.sub.search_query.text().trim().is_empty()
                    {
                        self.sub.spawn_search(&self.recents.subtitles);
                    }
                } else {
                    self.open_subtitle_wizard(rt);
                }
                Outcome::Consumed
            }
            6012 => {
                let rt = match self.phase {
                    Phase::Subtitles { return_to } => return_to,
                    _ => SubReturnTo::Playing,
                };
                self.open_subtitle_wizard(rt);
                Outcome::Consumed
            }
            6013 => {
                self.disable_subtitles();
                Outcome::Consumed
            }
            6014 => {
                if let Phase::Subtitles { return_to } = self.phase {
                    self.return_from_subtitles(return_to);
                }
                Outcome::Consumed
            }
            7000..=7999 => {
                self.sub.track_list.select_index(id - 7000);
                self.apply_selected_sub_track();
                Outcome::Consumed
            }
            8000..=8999 => {
                let vis_idx = id - 8000;
                if vis_idx < self.sub.visible_results.len() {
                    self.sub.search_cursor = vis_idx;
                    if let Some(res) = self.sub.selected_search_result().cloned() {
                        self.sub.spawn_download(res, &self.recents.subtitles);
                    }
                }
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
        let mode_area = self.mode_strip_area.get();
        if mode_area.width > 0
            && matches!(self.phase, Phase::Source { .. })
            && let Some(id) = self.mode_strip.hit(mode_area, x, y)
        {
            return match id {
                "file" => Some(200),
                "url" => Some(201),
                _ => None,
            };
        }
        let strip_area = self.action_strip_area.get();
        if strip_area.width > 0 {
            match self.phase {
                Phase::Playing => {
                    if let Some(id) = self.playing_strip.hit(strip_area, x, y) {
                        return match id {
                            "play-pause" => Some(5000),
                            "stop" => Some(5001),
                            "tv" => Some(5008),
                            "subs" => Some(5009),
                            "seek-back" => Some(5002),
                            "seek-fwd" => Some(5003),
                            "vol-down" => Some(5004),
                            "vol-up" => Some(5005),
                            "mute" => Some(5006),
                            _ => None,
                        };
                    }
                }
                Phase::Casting { .. } => {
                    if self.pointer_mode
                        && let Some("cancel") = self.casting_strip.hit(strip_area, x, y)
                    {
                        return Some(4003);
                    }
                }
                _ => {}
            }
        }
        if matches!(self.phase, Phase::Subtitles { .. }) {
            let s_area = self.sub.sync_strip_area.get();
            if s_area.width > 0
                && let Some(id) = self.sub.sync_strip.hit(s_area, x, y)
            {
                return match id {
                    "off-m2" => Some(6000),
                    "off-m05" => Some(6001),
                    "off-0" => Some(6002),
                    "off-p05" => Some(6003),
                    "off-p2" => Some(6004),
                    "fps" => Some(6005),
                    _ => None,
                };
            }
            let f_area = self.sub.footer_strip_area.get();
            if f_area.width > 0
                && let Some(id) = self.sub.footer_strip.hit(f_area, x, y)
            {
                return match id {
                    "apply" => Some(6010),
                    "search" => Some(6011),
                    "setup" => Some(6012),
                    "off" => Some(6013),
                    "back" => Some(6014),
                    _ => None,
                };
            }
            let t_area = self.sub.tracks_area.get();
            if t_area.width > 0
                && let Some(pos) = self.sub.track_list.hit_row(t_area, x, y, design)
                && let Some(idx) = self.sub.track_list.visible_index(pos)
                && idx < 1000
            {
                return Some(7000 + idx);
            }
        }
        if matches!(self.phase, Phase::SubtitleSearch { .. }) {
            let r_area = self.sub.results_area.get();
            if r_area.width > 0
                && x >= r_area.x
                && x < r_area.right()
                && y >= r_area.y
                && y < r_area.bottom()
            {
                let slot = ((y - r_area.y) / 2) as usize;
                let vis_idx = self.sub.search_scroll.saturating_add(slot);
                if vis_idx < self.sub.visible_results.len() && vis_idx < 1000 {
                    return Some(8000 + vis_idx);
                }
            }
        }
        for (rect, id) in self.hit_boxes.iter().rev() {
            if x >= rect.x && x < rect.right() && y >= rect.y && y < rect.bottom() {
                return Some(*id);
            }
        }
        let pick_area = self.pick_area.get();
        if pick_area.width > 0
            && matches!(self.phase, Phase::PickFile)
            && let Some(position) = self.pick.list.hit_row(pick_area, x, y, design)
            && let Some(index) = self.pick.list.visible_index(position)
            && index < 2000
        {
            return Some(1000 + index);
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
            && x >= tv_area.x
            && x < tv_area.right()
            && y >= tv_area.y
            && y < tv_area.bottom()
        {
            let index = ((y - tv_area.y) / 2) as usize;
            if index < self.devices.len() {
                return Some(index);
            }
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
        !matches!(
            self.phase,
            Phase::Source { .. }
                | Phase::PickFile
                | Phase::SubtitleSearch { .. }
                | Phase::SubtitleWizard {
                    step: SubWizardStep::ApiKey,
                    ..
                }
        )
    }

    fn needs_tick(&self) -> Option<Duration> {
        if self.discovery_rx.is_some()
            || self.cast.is_some()
            || self.sub.rx.is_some()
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
        // Poll subtitle background workers (embedded probe, extract, search, download, test).
        let sub_msgs = self.sub.poll_worker();
        if !sub_msgs.is_empty() {
            for msg in sub_msgs {
                self.handle_sub_msg(msg);
            }
            self.refresh_chrome();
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

    fn push_active_subtitle_if_playing(&mut self) {
        if let Some(cast) = &self.cast {
            let payload = self.sub.render_active_srt();
            self.sub.is_error = false;
            self.sub.notice = "Syncing subtitles on TV…".into();
            cast.send(CastCommand::SetSubtitle(payload));
        }
    }

    fn apply_selected_sub_track(&mut self) {
        let Some(idx) = self.sub.track_list.selected_index() else {
            return;
        };
        match self.sub.load_local_track(idx) {
            Ok(srt_opt) => {
                if let Some(cast) = &self.cast {
                    cast.send(CastCommand::SetSubtitle(srt_opt));
                }
            }
            Err(err) if err == "EXTRACT_ASYNC" => {
                if let (Some(mp), Some(track)) = (
                    self.sub.movie_path.clone(),
                    self.sub.tracks.get(idx).cloned(),
                ) {
                    self.sub.active_index = idx;
                    self.sub.refresh_track_rows();
                    self.sub.spawn_extract_embedded(mp, track);
                }
            }
            Err(err) => {
                self.sub.is_error = true;
                self.sub.notice = err;
            }
        }
        self.refresh_chrome();
    }

    fn disable_subtitles(&mut self) {
        let _ = self.sub.load_local_track(0);
        if let Some(cast) = &self.cast {
            cast.send(CastCommand::SetSubtitle(None));
        }
        self.refresh_chrome();
    }

    fn adjust_sub_offset(&mut self, delta_ms: i64) {
        self.set_sub_offset(self.sub.offset_ms + delta_ms);
    }

    fn set_sub_offset(&mut self, offset_ms: i64) {
        self.sub.offset_ms = offset_ms;
        self.sub.update_summary();
        self.recents.subtitles.last_offset_ms = offset_ms;
        self.save_state();
        if self.sub.active_raw.is_some() {
            self.sub.rebuild_cues();
            self.sub
                .refresh_cue_cache(self.transport.position_secs.unwrap_or(0));
            self.push_active_subtitle_if_playing();
        } else {
            self.sub.is_error = false;
            self.sub.notice = format!("Offset set to {}", subtitles::srt::format_offset(offset_ms));
        }
        self.refresh_chrome();
    }

    fn cycle_sub_fps(&mut self) {
        self.sub.fps_fix = self.sub.fps_fix.next();
        self.sub.update_summary();
        self.recents.subtitles.fps_fix = self.sub.fps_fix;
        self.save_state();
        if self.sub.active_raw.is_some() {
            self.sub.rebuild_cues();
            self.sub
                .refresh_cue_cache(self.transport.position_secs.unwrap_or(0));
            self.push_active_subtitle_if_playing();
        } else {
            self.sub.is_error = false;
            self.sub.notice = format!("FPS fix set to {}", self.sub.fps_fix.label());
        }
        self.refresh_chrome();
    }

    fn open_subtitle_wizard(&mut self, return_to: SubReturnTo) {
        self.sub.wizard_provider = self
            .recents
            .subtitles
            .provider
            .unwrap_or(SubProvider::SubDl);
        self.sub.wizard_lang = if self.recents.subtitles.default_lang.is_empty() {
            "en".into()
        } else {
            self.recents.subtitles.default_lang.clone()
        };
        if let Some(k) = &self.recents.subtitles.api_key {
            self.sub.wizard_key_input.set(k.clone());
        }
        self.sub.wizard_test_result = None;
        self.set_phase(Phase::SubtitleWizard {
            step: SubWizardStep::Provider,
            return_to,
        });
    }

    fn save_subtitle_wizard(&mut self) {
        self.recents.subtitles.provider = Some(self.sub.wizard_provider);
        self.recents.subtitles.default_lang = self.sub.wizard_lang.clone();
        let trimmed = self.sub.wizard_key_input.text().trim();
        self.recents.subtitles.api_key = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
        self.save_state();
        self.sub.is_error = false;
        self.sub.notice = format!(
            "Saved {} ({})",
            self.sub.wizard_provider.label(),
            self.sub.wizard_lang
        );
    }

    fn return_from_subtitles(&mut self, rt: SubReturnTo) {
        match rt {
            SubReturnTo::Playing if self.cast.is_some() => self.set_phase(Phase::Playing),
            _ => {
                let mode = self.source_mode;
                self.set_phase(Phase::Source { mode });
            }
        }
    }

    fn handle_sub_msg(&mut self, msg: SubWorkerMsg) {
        match msg {
            SubWorkerMsg::TracksLoaded { movie_path, tracks } => {
                if self.sub.movie_path.as_ref() == Some(&movie_path) {
                    self.sub.tracks = tracks;
                    self.sub.refresh_track_rows();
                }
            }
            SubWorkerMsg::Extracted {
                label,
                language: _,
                is_vtt,
                bytes,
            } => {
                self.sub.active_label = label;
                self.sub.active_result_id = None;
                self.sub.active_raw = Some((is_vtt, bytes));
                self.sub.rebuild_cues();
                self.sub
                    .refresh_cue_cache(self.transport.position_secs.unwrap_or(0));
                self.sub.refresh_track_rows();
                self.push_active_subtitle_if_playing();
            }
            SubWorkerMsg::SearchDone(Ok(results)) => {
                let count = results.len();
                self.sub.results = results;
                self.sub.search_cursor = 0;
                self.sub.search_scroll = 0;
                self.sub.refresh_search_view(&self.recents);
                self.sub.is_error = false;
                self.sub.notice = format!("{count} result(s) · Enter applies · [b] flags bad sync");
            }
            SubWorkerMsg::SearchDone(Err(err)) => {
                self.sub.is_error = true;
                self.sub.notice = err;
            }
            SubWorkerMsg::DownloadDone {
                result_id,
                saved_path,
                language,
                release,
                is_vtt,
                bytes,
            } => {
                let mk = self.sub.movie_key();
                self.recents.record_subtitle_status(
                    &mk,
                    &result_id,
                    &release,
                    crate::store::SubtitleTryStatus::Applied,
                    self.sub.offset_ms,
                );
                self.save_state();
                let srt_opt = self
                    .sub
                    .add_downloaded_track(result_id, saved_path, language, release, is_vtt, bytes);
                if let Some(cast) = &self.cast {
                    cast.send(CastCommand::SetSubtitle(srt_opt));
                }
                if let Phase::SubtitleSearch { return_to } = self.phase {
                    self.set_phase(Phase::Subtitles { return_to });
                }
            }
            SubWorkerMsg::TestDone(res) => {
                self.sub.wizard_test_result = Some(res);
            }
            SubWorkerMsg::Error(err) => {
                self.sub.is_error = true;
                self.sub.notice = err;
            }
        }
    }

    fn draw_tv_rail(&mut self, buf: &mut Buffer, area: Rect, design: &Design, focused: bool) {
        let inner = draw_card(buf, area, design, Some(&self.tv_rail_title), focused);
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
                    let label = "▸ ↻ Scan again";
                    put(
                        buf,
                        inner.x,
                        row_y,
                        label,
                        inner.width,
                        design.style(TextStyle::Title),
                    );
                    self.hit_boxes.push((
                        Rect {
                            x: inner.x,
                            y: row_y,
                            width: inner.width.min(40),
                            height: design.row_stride(),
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
        let show_session = area.height >= 18
            && matches!(
                self.phase,
                Phase::Casting { .. }
                    | Phase::Playing
                    | Phase::Subtitles { .. }
                    | Phase::SubtitleSearch { .. }
                    | Phase::SubtitleWizard { .. }
                    | Phase::Failed { .. }
            );
        let session_h = if show_session { 7u16 } else { 0u16 };
        let list_bottom = inner.bottom().saturating_sub(session_h);
        let list_h = list_bottom.saturating_sub(y);
        self.tv_area.set(Rect {
            x: inner.x,
            y,
            width: inner.width.saturating_sub(1),
            height: list_h,
        });
        let tv_focused = focused && matches!(self.phase, Phase::Discovering | Phase::ChooseTv);
        let selected_id = self.selected_tv.as_deref();
        let is_casting = self.phase.casts();
        let mut ry = y;
        for (idx, device) in self.devices.iter().enumerate() {
            if ry + 1 >= list_bottom {
                break;
            }
            let is_active = selected_id
                .is_some_and(|s| s == device.udn || s == device.location || s == device.name);
            if is_active && tv_focused {
                let hi = design.color(ColorRole::Surface);
                for dy in 0..2u16 {
                    for rx in inner.x..inner.right() {
                        if let Some(cell) = buf.cell_mut((rx, ry + dy)) {
                            cell.set_bg(hi);
                        }
                    }
                }
            }
            let bar = if is_active { "▍" } else { " " };
            let bar_col = if is_active && is_casting {
                ColorRole::Ok
            } else {
                ColorRole::Accent
            };
            let mut rx = put(
                buf,
                inner.x,
                ry,
                bar,
                inner.width,
                Style::default().fg(design.color(bar_col)),
            );
            rx = put(
                buf,
                rx,
                ry,
                " ",
                inner.right().saturating_sub(rx),
                design.style(TextStyle::Body),
            );
            rx = put(
                buf,
                rx,
                ry,
                Glyph::Display.cell(),
                inner.right().saturating_sub(rx),
                design.style(if is_active {
                    TextStyle::Title
                } else {
                    TextStyle::Dim
                }),
            );
            rx = put(
                buf,
                rx,
                ry,
                " ",
                inner.right().saturating_sub(rx),
                design.style(TextStyle::Body),
            );
            let badge = if is_active && matches!(self.phase, Phase::Casting { .. }) {
                "● casting"
            } else if is_active && is_casting {
                "● playing"
            } else if is_active {
                "● target"
            } else {
                ""
            };
            let bw = if badge.is_empty() {
                0
            } else {
                badge.chars().count() as u16 + 1
            };
            put_trunc(
                buf,
                rx,
                ry,
                device.short_name(),
                inner.right().saturating_sub(rx).saturating_sub(bw),
                design.style(if is_active {
                    TextStyle::Title
                } else {
                    TextStyle::Body
                }),
            );
            if !badge.is_empty() && inner.width > bw + 12 {
                put(
                    buf,
                    inner.right().saturating_sub(bw - 1),
                    ry,
                    badge,
                    bw - 1,
                    Style::default().fg(design.color(bar_col)),
                );
            }
            let ip = self.tv_ips.get(idx).map(String::as_str).unwrap_or("");
            let model = self
                .tv_models
                .get(idx)
                .map(String::as_str)
                .unwrap_or("UPnP");
            let mx = put(
                buf,
                inner.x + 5,
                ry + 1,
                ip,
                inner.width.saturating_sub(5),
                design.style(TextStyle::Dim),
            );
            let mx = put(
                buf,
                mx,
                ry + 1,
                " · ",
                inner.right().saturating_sub(mx),
                design.style(TextStyle::Dim),
            );
            put_trunc(
                buf,
                mx,
                ry + 1,
                model,
                inner.right().saturating_sub(mx),
                design.style(TextStyle::Dim),
            );
            ry = ry.saturating_add(2);
        }

        if show_session {
            let s_area = Rect {
                x: inner.x,
                y: inner.bottom().saturating_sub(6),
                width: inner.width,
                height: 6,
            };
            let si = draw_card_with(
                buf,
                s_area,
                design,
                Some("Session"),
                ColorRole::Border,
                design.style(TextStyle::Dim),
            );
            let endpoint_short = self
                .cast_info
                .redacted_endpoint
                .strip_suffix(" · token hidden")
                .unwrap_or(self.cast_info.redacted_endpoint.as_str());
            let rows: [(&str, &str); 4] = [
                ("Mode     ", self.cast_info.mode_label),
                ("Endpoint ", endpoint_short),
                ("Security ", "token hidden"),
                ("Subs     ", self.sub.summary_line()),
            ];
            for (i, (k, v)) in rows.iter().enumerate() {
                let row_y = si.y + i as u16;
                if row_y >= si.bottom() {
                    break;
                }
                let kx = put(buf, si.x, row_y, k, si.width, design.style(TextStyle::Dim));
                put_trunc(
                    buf,
                    kx,
                    row_y,
                    if v.is_empty() { "—" } else { v },
                    si.right().saturating_sub(kx),
                    design.style(TextStyle::Body),
                );
            }
        }
        let _ = &mut y;
    }

    fn draw_main(&mut self, buf: &mut Buffer, area: Rect, design: &Design, pinned_tv: bool) {
        if matches!(
            self.phase,
            Phase::Subtitles { .. } | Phase::SubtitleSearch { .. } | Phase::SubtitleWizard { .. }
        ) {
            let title =
                sub_ui::movie_display_name(self.sub.movie_path.as_deref(), &self.cast_info.title);
            let pos = self.position_label.clone();
            match self.phase.clone() {
                Phase::Subtitles { .. } => sub_ui::draw_subtitles_panel(
                    &mut self.sub,
                    &self.recents.subtitles,
                    &title,
                    &pos,
                    self.spinner,
                    buf,
                    area,
                    design,
                ),
                Phase::SubtitleSearch { .. } => sub_ui::draw_subtitle_search(
                    &mut self.sub,
                    &self.recents,
                    self.spinner,
                    buf,
                    area,
                    design,
                ),
                Phase::SubtitleWizard { step, .. } => sub_ui::draw_subtitle_wizard(
                    &mut self.sub,
                    step,
                    self.spinner,
                    buf,
                    area,
                    design,
                ),
                _ => {}
            }
            return;
        }
        let card_title: &str = match &self.phase {
            Phase::Discovering => "Discovering",
            Phase::ChooseTv => "Choose a TV",
            Phase::NoDevices => "No TV found",
            Phase::Source { .. } | Phase::PickFile => "Source",
            Phase::Casting { .. } => "Casting",
            Phase::Playing => "Now playing",
            Phase::Stopping { .. } => "Stopping",
            Phase::Failed { .. } => "Failed",
            Phase::Subtitles { .. }
            | Phase::SubtitleSearch { .. }
            | Phase::SubtitleWizard { .. } => "Subtitles",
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
                if let Some(tv) = self.selected_device() {
                    let ip = tv.ip_string();
                    let line = format!("{}  ({})", tv.name, ip);
                    put_trunc(
                        buf,
                        inner.x,
                        y,
                        &line,
                        inner.width,
                        design.style(TextStyle::Title),
                    );
                    y = y.saturating_add(1);
                    let kind = if tv.is_lg() {
                        "LG webOS · DLNA AVTransport · RenderingControl"
                    } else {
                        "DLNA MediaRenderer · AVTransport"
                    };
                    put_trunc(
                        buf,
                        inner.x,
                        y,
                        kind,
                        inner.width,
                        design.style(TextStyle::Dim),
                    );
                    y = y.saturating_add(1);
                    put_trunc(
                        buf,
                        inner.x,
                        y,
                        "Subtitles: local sidecars first, plus CaptionInfoEx header.",
                        inner.width,
                        design.style(TextStyle::Dim),
                    );
                    y = y.saturating_add(2);
                }
                if let Some(last) =
                    self.recents.recents.iter().find(|r| {
                        !r.missing && subtitles::is_video_path(std::path::Path::new(&r.path))
                    })
                {
                    let parsed = subtitles::parse_media_info(&last.path);
                    let box_h = 5.min(inner.bottom().saturating_sub(y));
                    if box_h >= 4 {
                        let ri = draw_card_with(
                            buf,
                            Rect {
                                x: inner.x,
                                y,
                                width: inner.width,
                                height: box_h,
                            },
                            design,
                            Some("Recent video"),
                            ColorRole::Border,
                            design.style(TextStyle::Dim),
                        );
                        put_trunc(
                            buf,
                            ri.x,
                            ri.y,
                            &parsed.display_title(),
                            ri.width,
                            design.style(TextStyle::Title),
                        );
                        if ri.height >= 2 {
                            put_trunc(
                                buf,
                                ri.x,
                                ri.y + 1,
                                &last.path,
                                ri.width,
                                design.style(TextStyle::Dim),
                            );
                        }
                        if ri.height >= 3 {
                            put_trunc(
                                buf,
                                ri.x,
                                ri.y + 2,
                                "Press Enter to open Source · Ctrl+R rescans TVs",
                                ri.width,
                                design.style(TextStyle::Dim),
                            );
                        }
                    }
                } else {
                    let line = format!("{} TV(s) found on the local network.", self.devices.len());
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
                let row = "▸ ↻ Scan again";
                let x = put(
                    buf,
                    inner.x,
                    y,
                    row,
                    inner.width,
                    design.style(TextStyle::Title),
                );
                let _ = put(
                    buf,
                    x.saturating_add(2),
                    y,
                    "rescan the local network",
                    inner.right().saturating_sub(x.saturating_add(2)),
                    design.style(TextStyle::Dim),
                );
                self.hit_boxes.push((
                    Rect {
                        x: inner.x,
                        y,
                        width: inner.width.min(44),
                        height: design.row_stride(),
                    },
                    4000,
                ));
            }
            Phase::Source { mode } => {
                self.draw_source(buf, inner, y, design, mode);
            }
            Phase::PickFile => {
                self.draw_pick_file(buf, inner, y, design);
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
            Phase::Subtitles { .. }
            | Phase::SubtitleSearch { .. }
            | Phase::SubtitleWizard { .. } => {}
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
        // Mode chips via ActionStrip (row_stride target, zero alloc).
        let x = put(
            buf,
            inner.x,
            y,
            "Mode   ",
            inner.width,
            design.style(TextStyle::Dim),
        );
        let strip_area = Rect {
            x,
            y,
            width: inner.right().saturating_sub(x),
            height: design.row_stride(),
        };
        self.mode_strip.set_active(Some(match mode {
            SourceMode::File => 0,
            SourceMode::Url => 1,
        }));
        self.mode_strip
            .render_on(strip_area, buf, design, ColorRole::Bg);
        self.mode_strip_area.set(strip_area);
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
            SourceMode::File => "~/Videos/demo.mkv",
            SourceMode::Url => "https://example.org/clip.mp4",
        };
        self.input.render_field(
            field,
            buf,
            design,
            placeholder,
            true,
            true,
            ColorRole::Bg,
            TextStyle::Code,
        );
        y = y.saturating_add(1);
        let hint = match mode {
            SourceMode::File => "type, paste or ^O browse · Enter casts · Esc back",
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
                let raw_path = self.input.text().trim();
                if !raw_path.is_empty()
                    && inner.width >= 56
                    && inner.bottom().saturating_sub(y) >= 8
                {
                    let parsed = subtitles::parse_media_info(raw_path);
                    let box_h = 5u16;
                    let mi = draw_card_with(
                        buf,
                        Rect {
                            x: inner.x,
                            y,
                            width: inner.width,
                            height: box_h,
                        },
                        design,
                        Some("Detected media"),
                        ColorRole::Border,
                        design.style(TextStyle::Dim),
                    );
                    let mono_st = Style::default()
                        .fg(design.color(ColorRole::Accent))
                        .add_modifier(Modifier::BOLD);
                    let mx = put(buf, mi.x, mi.y, &parsed.monogram, mi.width, mono_st);
                    let mx = put(
                        buf,
                        mx,
                        mi.y,
                        "  ",
                        mi.right().saturating_sub(mx),
                        design.style(TextStyle::Body),
                    );
                    put_trunc(
                        buf,
                        mx,
                        mi.y,
                        &parsed.display_title(),
                        mi.right().saturating_sub(mx),
                        design.style(TextStyle::Title),
                    );
                    let badges = if parsed.badges.is_empty() {
                        "Auto probe on cast (direct / remux / transcode)".to_string()
                    } else {
                        parsed.badges.join(" · ")
                    };
                    if mi.height >= 2 {
                        put_trunc(
                            buf,
                            mi.x + 4,
                            mi.y + 1,
                            &badges,
                            mi.width.saturating_sub(4),
                            design.style(TextStyle::Dim),
                        );
                    }
                    if mi.height >= 3 {
                        let local_subs = if std::path::Path::new(raw_path).is_file() {
                            subtitles::discover_local(std::path::Path::new(raw_path)).len()
                        } else {
                            0
                        };
                        let sub_line = if local_subs > 0 {
                            format!(
                                "Subtitles: {local_subs} local sidecar(s) ready · press s while playing to manage"
                            )
                        } else {
                            "Subtitles: scanned on cast (local first, online search with o)".into()
                        };
                        put_trunc(
                            buf,
                            mi.x + 4,
                            mi.y + 2,
                            &sub_line,
                            mi.width.saturating_sub(4),
                            design.style(TextStyle::Dim),
                        );
                    }
                    y = y.saturating_add(box_h + 1);
                }
                put(
                    buf,
                    inner.x,
                    y,
                    "Recent videos",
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
                let _ = put(
                    buf,
                    x,
                    y,
                    " Play through this laptop (proxy)",
                    inner.right().saturating_sub(x),
                    design.style(TextStyle::Body),
                );
                self.hit_boxes.push((
                    Rect {
                        x: inner.x,
                        y,
                        width: inner.width,
                        height: design.row_stride(),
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

    fn draw_pick_file(&mut self, buf: &mut Buffer, inner: Rect, mut y: u16, design: &Design) {
        let x = put(
            buf,
            inner.x,
            y,
            "Path   ",
            inner.width,
            design.style(TextStyle::Dim),
        );
        put_trunc(
            buf,
            x,
            y,
            &self.pick.dir_display,
            inner.right().saturating_sub(x),
            design.style(TextStyle::Title),
        );
        y = y.saturating_add(1);
        let filter = self.pick.list.filter();
        if !filter.is_empty() {
            let fx = put(
                buf,
                inner.x,
                y,
                "Filter ",
                inner.width,
                design.style(TextStyle::Dim),
            );
            put_trunc(
                buf,
                fx,
                y,
                filter,
                inner.right().saturating_sub(fx),
                design.style(TextStyle::Code),
            );
        } else if let Some(err) = &self.pick.error {
            put_trunc(
                buf,
                inner.x,
                y,
                err,
                inner.width,
                design.style(TextStyle::Danger),
            );
        } else {
            put_trunc(
                buf,
                inner.x,
                y,
                "type to filter · Enter casts · Bksp up · Esc back",
                inner.width,
                design.style(TextStyle::Dim),
            );
        }
        y = y.saturating_add(2);
        let list_area = Rect {
            x: inner.x,
            y,
            width: inner.width,
            height: inner.bottom().saturating_sub(y),
        };
        self.pick_area.set(list_area);
        self.pick.list.render(list_area, buf, design, true);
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
        let x = put(
            buf,
            inner.x,
            y,
            "Source   ",
            inner.width,
            design.style(TextStyle::Dim),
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
            CastStep::Connecting => {
                "Connecting to TV · accept the connection on the TV if prompted".to_string()
            }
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
        if inner.height >= 13 {
            let stage = match step {
                CastStep::Probing => 0usize,
                CastStep::Serving | CastStep::Remuxing | CastStep::Transcoding => 1usize,
                CastStep::Connecting => 2usize,
            };
            let stages: [(&str, &str); 4] = [
                ("Probe media", "ffprobe codecs & container"),
                ("Prepare stream", "direct serve or ffmpeg MPEG-TS"),
                ("Handshake TV", "accept connection prompt if shown (120s)"),
                ("Start playback", "syncs subtitles at 0:00"),
            ];
            put(
                buf,
                inner.x,
                y,
                "Pipeline",
                inner.width,
                design.style(TextStyle::Title),
            );
            y = y.saturating_add(1);
            for (i, (label, note)) in stages.iter().enumerate() {
                if y >= inner.bottom().saturating_sub(4) {
                    break;
                }
                let (dot, role) = if i < stage {
                    ("✓", ColorRole::Ok)
                } else if i == stage {
                    ("●", ColorRole::Accent)
                } else {
                    ("○", ColorRole::Muted)
                };
                let mut sx = put(
                    buf,
                    inner.x + 1,
                    y,
                    dot,
                    inner.width.saturating_sub(1),
                    Style::default().fg(design.color(role)),
                );
                sx = put(
                    buf,
                    sx,
                    y,
                    "  ",
                    inner.right().saturating_sub(sx),
                    design.style(TextStyle::Body),
                );
                sx = put(
                    buf,
                    sx,
                    y,
                    label,
                    inner.right().saturating_sub(sx),
                    design.style(if i == stage {
                        TextStyle::Title
                    } else if i < stage {
                        TextStyle::Body
                    } else {
                        TextStyle::Dim
                    }),
                );
                let _ = put_trunc(
                    buf,
                    sx.max(inner.x + 22),
                    y,
                    note,
                    inner.right().saturating_sub(sx.max(inner.x + 22)),
                    design.style(TextStyle::Dim),
                );
                y = y.saturating_add(1);
            }
            y = y.saturating_add(1);
        }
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
            CastStep::Probing => "Probing container and streams with ffprobe…",
            CastStep::Serving => "Serving file directly · waiting for TV playback",
            CastStep::Remuxing => "Remuxing with ffmpeg · press OK if the TV asks to allow",
            CastStep::Transcoding => "Transcoding with ffmpeg · press OK if the TV asks to allow",
            CastStep::Connecting => "Connecting · press OK on the TV remote if prompted",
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
        if self.pointer_mode && inner.height > 0 {
            let strip_y = inner.bottom().saturating_sub(1);
            let strip_area = Rect {
                x: inner.x,
                y: strip_y,
                width: inner.width,
                height: 1,
            };
            self.casting_strip
                .render_on(strip_area, buf, design, ColorRole::Bg);
            self.action_strip_area.set(strip_area);
        }
        let _ = &mut y;
    }

    fn draw_playing(&mut self, buf: &mut Buffer, inner: Rect, mut y: u16, design: &Design) {
        let wide_inner = inner.width >= 88;
        let (word, glyph, role) = if self.transport.is_paused() {
            ("Paused", Glyph::Pause.cell(), ColorRole::Warn)
        } else if self.transport.is_stopped() {
            ("Stopped", Glyph::Stop.cell(), ColorRole::Danger)
        } else {
            ("Playing", Glyph::Play.cell(), ColorRole::Ok)
        };
        let status_style = Style::default()
            .fg(design.color(role))
            .add_modifier(Modifier::BOLD);

        if wide_inner && inner.height >= 16 {
            // Cinema poster monogram (cached strings — zero frame allocations).
            let poster = Rect {
                x: inner.x,
                y,
                width: 10,
                height: 5,
            };
            let pi = draw_card_with(
                buf,
                poster,
                design,
                None,
                ColorRole::Accent,
                design.style(TextStyle::Title),
            );
            let mono = self.cast_info.media.monogram.as_str();
            let mono_x = pi.x + pi.width.saturating_sub(mono.len() as u16) / 2;
            let mono_y = if self.cast_info.media.year.is_empty() && pi.height >= 3 {
                pi.y + 1
            } else {
                pi.y
            };
            put(
                buf,
                mono_x,
                mono_y,
                mono,
                pi.width,
                Style::default()
                    .fg(design.color(ColorRole::Accent))
                    .add_modifier(Modifier::BOLD),
            );
            if !self.cast_info.media.year.is_empty() && pi.height >= 2 {
                let yr = self.cast_info.media.year.as_str();
                let yx = pi.x + pi.width.saturating_sub(yr.len() as u16) / 2;
                put(
                    buf,
                    yx,
                    pi.y + 1,
                    yr,
                    pi.width,
                    design.style(TextStyle::Dim),
                );
            }

            let hx = inner.x + 12;
            let hw = inner.width.saturating_sub(12);
            let state_w = word.len() as u16 + 2;
            put_trunc(
                buf,
                hx,
                y,
                &self.cast_info.display_title,
                hw.saturating_sub(state_w + 2),
                design.style(TextStyle::Title),
            );
            let sx = put(
                buf,
                inner.right().saturating_sub(state_w),
                y,
                glyph,
                state_w,
                status_style,
            );
            put(buf, sx + 1, y, word, state_w, status_style);

            let mut bx = hx;
            if !self.cast_info.badges_line.is_empty() {
                bx = put_trunc(
                    buf,
                    bx,
                    y + 1,
                    &self.cast_info.badges_line,
                    hw,
                    design.style(TextStyle::Body),
                );
                bx = put(
                    buf,
                    bx,
                    y + 1,
                    " · ",
                    inner.right().saturating_sub(bx),
                    design.style(TextStyle::Dim),
                );
            }
            if !self.cast_info.mode_label.is_empty() {
                put_trunc(
                    buf,
                    bx,
                    y + 1,
                    self.cast_info.mode_label,
                    inner.right().saturating_sub(bx),
                    design.style(TextStyle::Dim),
                );
            }
            put_trunc(
                buf,
                hx,
                y + 2,
                self.cast_info.source_text.as_str(),
                hw,
                design.style(TextStyle::Dim),
            );
            if !self.cast_info.reason.is_empty() {
                put_trunc(
                    buf,
                    hx,
                    y + 3,
                    self.cast_info.reason.as_str(),
                    hw,
                    design.style(TextStyle::Dim),
                );
            }
            y = y.saturating_add(6);
        } else {
            let state_w = word.len() as u16 + 2;
            let mono = self.cast_info.media.monogram.as_str();
            let mut tx = put(
                buf,
                inner.x,
                y,
                mono,
                inner.width,
                Style::default()
                    .fg(design.color(ColorRole::Accent))
                    .add_modifier(Modifier::BOLD),
            );
            tx = put(
                buf,
                tx,
                y,
                "  ",
                inner.right().saturating_sub(tx),
                design.style(TextStyle::Body),
            );
            put_trunc(
                buf,
                tx,
                y,
                &self.cast_info.display_title,
                inner.right().saturating_sub(tx).saturating_sub(state_w + 1),
                design.style(TextStyle::Title),
            );
            let sx = put(
                buf,
                inner.right().saturating_sub(state_w),
                y,
                glyph,
                state_w,
                status_style,
            );
            put(buf, sx + 1, y, word, state_w, status_style);
            y = y.saturating_add(1);
            let mut sx = inner.x + 4;
            if !self.cast_info.badges_line.is_empty() {
                sx = put_trunc(
                    buf,
                    sx,
                    y,
                    &self.cast_info.badges_line,
                    inner.right().saturating_sub(sx),
                    design.style(TextStyle::Dim),
                );
                sx = put(
                    buf,
                    sx,
                    y,
                    " · ",
                    inner.right().saturating_sub(sx),
                    design.style(TextStyle::Dim),
                );
            }
            put_trunc(
                buf,
                sx,
                y,
                self.cast_info.mode_label,
                inner.right().saturating_sub(sx),
                design.style(TextStyle::Dim),
            );
            y = y.saturating_add(2);
        }

        // Headed scrubber bar (zero allocations).
        let position = self.transport.position_secs.unwrap_or(0);
        if let Some(total) = self.transport.duration_secs.filter(|&d| d > 0) {
            let progress = (position as f64 / total as f64).clamp(0.0, 1.0);
            let lx = put(
                buf,
                inner.x,
                y,
                &self.elapsed_label,
                inner.width,
                design.style(TextStyle::Body),
            );
            let gap = 2u16;
            let bar_x = lx.saturating_add(gap);
            let rem_w = if self.remaining_label.is_empty() {
                0
            } else {
                self.remaining_label.len() as u16 + 3
            };
            let right_w = self.duration_label.len() as u16 + rem_w;
            let bar_w = inner
                .right()
                .saturating_sub(bar_x)
                .saturating_sub(right_w + gap);
            if bar_w >= 8 {
                let knob = ((progress * (bar_w.saturating_sub(1)) as f64).round() as u16)
                    .min(bar_w.saturating_sub(1));
                let fill_st = Style::default().fg(design.color(ColorRole::Accent));
                let empty_st = Style::default().fg(design.color(ColorRole::Muted));
                for i in 0..bar_w {
                    let (sym, st) = if i < knob {
                        ("━", fill_st)
                    } else if i == knob {
                        ("●", fill_st.add_modifier(Modifier::BOLD))
                    } else {
                        ("─", empty_st)
                    };
                    put(buf, bar_x + i, y, sym, 1, st);
                }
            }
            let mut rx = put(
                buf,
                inner.right().saturating_sub(right_w),
                y,
                &self.duration_label,
                right_w,
                design.style(TextStyle::Body),
            );
            if !self.remaining_label.is_empty() {
                rx = put(
                    buf,
                    rx,
                    y,
                    " (",
                    inner.right().saturating_sub(rx),
                    design.style(TextStyle::Dim),
                );
                rx = put(
                    buf,
                    rx,
                    y,
                    &self.remaining_label,
                    inner.right().saturating_sub(rx),
                    design.style(TextStyle::Dim),
                );
                put(
                    buf,
                    rx,
                    y,
                    ")",
                    inner.right().saturating_sub(rx),
                    design.style(TextStyle::Dim),
                );
            }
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

        // Volume row with meter bar (zero frame allocs).
        let vol_pct = self.transport.volume.unwrap_or(0);
        let mut vx = put(
            buf,
            inner.x,
            y,
            "Volume   ",
            inner.width,
            design.style(TextStyle::Dim),
        );
        vx = put(
            buf,
            vx,
            y,
            &self.volume_pct_label,
            inner.right().saturating_sub(vx),
            design.style(TextStyle::Body),
        );
        if self.transport.volume.is_some() {
            let bar_cells: usize = if wide_inner { 18 } else { 10 };
            let filled = ((vol_pct.min(100) as usize * bar_cells) + 50) / 100;
            vx = put(
                buf,
                vx,
                y,
                "  ",
                inner.right().saturating_sub(vx),
                design.style(TextStyle::Dim),
            );
            let acc_style = Style::default().fg(design.color(ColorRole::Accent));
            for i in 0..bar_cells {
                let sym = if i < filled { "█" } else { "░" };
                vx = put(buf, vx, y, sym, inner.right().saturating_sub(vx), acc_style);
            }
        }
        if self.transport.muted == Some(true) {
            put(
                buf,
                vx,
                y,
                "   Muted",
                inner.right().saturating_sub(vx),
                Style::default().fg(design.color(ColorRole::Warn)),
            );
        }
        y = y.saturating_add(2);

        // Vertical Subtitles & Live Sync card on wide Playing (zero allocations).
        if wide_inner && inner.bottom().saturating_sub(y) >= 10 {
            let sub_h = 8u16.min(inner.bottom().saturating_sub(y + 2));
            let si = draw_card_with(
                buf,
                Rect {
                    x: inner.x,
                    y,
                    width: inner.width,
                    height: sub_h,
                },
                design,
                Some("Subtitles & Live Sync"),
                ColorRole::Border,
                design.style(TextStyle::Title),
            );
            let mut sx = put(
                buf,
                si.x,
                si.y,
                "Active   ",
                si.width,
                design.style(TextStyle::Dim),
            );
            sx = put_trunc(
                buf,
                sx,
                si.y,
                self.sub.summary_line(),
                si.right().saturating_sub(sx).saturating_sub(24),
                design.style(TextStyle::Body),
            );
            let _ = sx;
            put(
                buf,
                si.right().saturating_sub(22),
                si.y,
                "[s] tracks  [o] search",
                22,
                design.style(TextStyle::Dim),
            );
            if si.height >= 2 {
                let ox = put(
                    buf,
                    si.x,
                    si.y + 1,
                    "Timing   ",
                    si.width,
                    design.style(TextStyle::Dim),
                );
                put_trunc(
                    buf,
                    ox,
                    si.y + 1,
                    self.sub.offset_line(),
                    si.right().saturating_sub(ox).saturating_sub(26),
                    design.style(TextStyle::Body),
                );
                put(
                    buf,
                    si.right().saturating_sub(24),
                    si.y + 1,
                    "re-pushes at current pos",
                    24,
                    design.style(TextStyle::Dim),
                );
            }
            if si.height >= 4 {
                let cue_area = Rect {
                    x: si.x,
                    y: si.y + 2,
                    width: si.width,
                    height: 3,
                };
                let ci = draw_card_with(
                    buf,
                    cue_area,
                    design,
                    Some("Cue preview"),
                    ColorRole::Border,
                    design.style(TextStyle::Dim),
                );
                let cue = self.sub.cue_preview();
                if cue.is_empty() {
                    put_trunc(
                        buf,
                        ci.x,
                        ci.y,
                        "No active cue text — pick a track [s] or search online [o]",
                        ci.width,
                        design.style(TextStyle::Dim),
                    );
                } else {
                    put_trunc(
                        buf,
                        ci.x,
                        ci.y,
                        cue,
                        ci.width,
                        design.style(TextStyle::Title),
                    );
                }
            }
            if si.height >= 6 {
                put_trunc(
                    buf,
                    si.x,
                    si.bottom().saturating_sub(1),
                    "[ { ] -2s   [ [ ] -0.5s   [ 0 ] reset   [ ] ] +0.5s   [ } ] +2s   [f] fps",
                    si.width,
                    design.style(TextStyle::Dim),
                );
            }
        } else {
            let mut bx = put(
                buf,
                inner.x,
                y,
                "Subs     ",
                inner.width,
                design.style(TextStyle::Dim),
            );
            bx = put_trunc(
                buf,
                bx,
                y,
                self.sub.summary_line(),
                inner.right().saturating_sub(bx).saturating_sub(12),
                design.style(TextStyle::Body),
            );
            let _ = bx;
            if inner.width >= 52 {
                put(
                    buf,
                    inner.right().saturating_sub(10),
                    y,
                    "[s] change",
                    10,
                    design.style(TextStyle::Dim),
                );
            }
            let cue = self.sub.cue_preview();
            if !cue.is_empty() && y + 1 < inner.bottom().saturating_sub(1) {
                put_trunc(
                    buf,
                    inner.x + 9,
                    y + 1,
                    cue,
                    inner.width.saturating_sub(9),
                    design.style(TextStyle::Dim),
                );
            }
        }

        if inner.height > 0 {
            let strip_y = inner.bottom().saturating_sub(1);
            let strip_area = Rect {
                x: inner.x,
                y: strip_y,
                width: inner.width,
                height: 1,
            };
            self.playing_strip
                .render_on(strip_area, buf, design, ColorRole::Bg);
            self.action_strip_area.set(strip_area);
        }
        let _ = draw_progress;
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
        let x = put(
            buf,
            inner.x,
            y,
            "Source   ",
            inner.width,
            design.style(TextStyle::Dim),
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
        y = y.saturating_add(1);
        let suggestion = if self.error_text.contains("714") {
            "Suggested  TV rejected the container/MIME type — try remux or transcode to MPEG-TS."
        } else if self.error_text.contains("timeout")
            || self.error_text.contains("refused")
            || self.error_text.contains("unavailable")
        {
            "Suggested  Confirm the TV is awake, on the same Wi-Fi, and press OK on its prompt."
        } else {
            ""
        };
        if !suggestion.is_empty() {
            put_trunc(
                buf,
                inner.x,
                y,
                suggestion,
                inner.width,
                Style::default().fg(design.color(ColorRole::Warn)),
            );
            y = y.saturating_add(1);
        }
        y = y.saturating_add(1);
        let rows: [(&str, &str, usize); 3] = [
            ("▸ ↻ Retry", "retry the same TV and source", 4000),
            ("  ↩ Change source", "pick another file or URL", 4001),
            ("  ⏺ Choose another TV", "return to the TV list", 4002),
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
                    height: design.row_stride(),
                },
                id,
            ));
            y = y.saturating_add(design.row_stride());
        }
    }
}
