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
    draw_card, draw_card_with, draw_gauge_with, put_wrap,
};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use crate::cast::{CastCommand, CastEvent, CastWorker};
use crate::media::Probe;
use crate::mpv;
use crate::pick::{self, PickAction, PickState};
use crate::session::{
    CastStep, LOCAL_TARGET_ID, OutputTarget, TransportSnapshot, format_duration, format_position,
};
use crate::ssdp::{self, Device};
use crate::store::{RecentFile, SavedSourceMode, StoredState};
use crate::sub_ui::{self, SubReturnTo, SubUiState, SubWizardStep, SubWorkerMsg, WIZARD_LANGS};
use crate::subtitles::{self, ParsedMedia, SubProvider};
use crate::torrent::{self, TorrentInput, TorrentMetadata};

pub const DUAL_PANE_MIN_WIDTH: u16 = 84;
pub const STUDIO_SIZE: (u16, u16) = (1140, 740);
const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(3);
const SEEK_BAR_HIT_BASE: usize = 10_000;

fn seek_target_for_col(bar_width: u16, rel_col: usize, duration_secs: u64) -> Option<u64> {
    if bar_width == 0 || duration_secs == 0 || rel_col >= usize::from(bar_width) {
        return None;
    }
    if bar_width == 1 {
        return Some(0);
    }
    let rel = u128::from(rel_col as u64);
    let span = u128::from(bar_width - 1);
    let target = (rel * u128::from(duration_secs) + span / 2) / span;
    Some((target as u64).min(duration_secs))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceMode {
    File,
    Url,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SourceFocus {
    #[default]
    Input,
    Recents,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayingFocus {
    #[default]
    Controls,
    Subtitles,
}

fn split_source_cards(area: Rect) -> (Rect, Option<Rect>) {
    if area.height < 16 {
        return (area, None);
    }
    let upper_h = if area.height >= 34 {
        13
    } else if area.height >= 24 {
        12
    } else {
        8
    }
    .min(area.height.saturating_sub(6));
    let upper = Rect {
        x: area.x,
        y: area.y,
        width: area.width,
        height: upper_h,
    };
    let lower = Rect {
        x: area.x,
        y: area.y + upper_h,
        width: area.width,
        height: area.height.saturating_sub(upper_h),
    };
    (upper, Some(lower))
}

fn split_playing_cards(area: Rect) -> (Rect, Option<Rect>) {
    if area.height < 14 {
        return (area, None);
    }
    let upper_h = if area.height >= 32 {
        if area.width.saturating_sub(4) >= 88 {
            12
        } else {
            11
        }
    } else {
        9
    }
    .min(area.height.saturating_sub(5));
    let upper = Rect {
        x: area.x,
        y: area.y,
        width: area.width,
        height: upper_h,
    };
    let lower = Rect {
        x: area.x,
        y: area.y + upper_h,
        width: area.width,
        height: area.height.saturating_sub(upper_h),
    };
    (upper, Some(lower))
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
    PickTorrent,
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
            Phase::PickTorrent => "pick-torrent",
            Phase::Casting {
                step: CastStep::FetchingMetadata,
            } => "casting-metadata",
            Phase::Casting {
                step: CastStep::Buffering,
            } => "casting-buffer",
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
    is_local: bool,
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
            is_local: mode_label == "mpv",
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
    ])
    .with_tab_hint(false);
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
        ActionItem::new("tv", "t", "tv"),
        ActionItem::new("stop", "x", "stop"),
    ])
    .with_tab_hint(false)
}

fn build_casting_strip() -> ActionStrip {
    ActionStrip::new(vec![ActionItem::new("cancel", "x", "cancel")]).with_tab_hint(false)
}

pub struct TorrentPickState {
    pub meta: Option<TorrentMetadata>,
    pub list: ListState,
    pub visible_indices: Vec<usize>,
    pub show_samples: bool,
    pub has_samples: bool,
    pub area: Cell<Rect>,
    pub status: String,
}

impl Default for TorrentPickState {
    fn default() -> Self {
        Self::new()
    }
}

impl TorrentPickState {
    pub fn new() -> Self {
        Self {
            meta: None,
            list: ListState::new().with_empty("No playable videos match"),
            visible_indices: Vec::new(),
            show_samples: true,
            has_samples: false,
            area: Cell::new(Rect::default()),
            status: String::new(),
        }
    }

    pub fn load(&mut self, meta: TorrentMetadata) {
        self.has_samples = meta.videos.iter().any(|v| v.is_sample);
        self.show_samples = true;
        self.meta = Some(meta);
        self.list.set_filter("");
        self.refresh_rows();
    }

    pub fn clear(&mut self) {
        self.meta = None;
        self.visible_indices.clear();
        self.has_samples = false;
        self.status.clear();
        self.list.set_filter("");
        self.list.set_rows(Vec::new());
    }

    pub fn refresh_rows(&mut self) {
        self.visible_indices.clear();
        let Some(meta) = &self.meta else {
            self.list.set_rows(Vec::new());
            return;
        };
        let mut rows = Vec::new();
        let mut sample_count = 0usize;
        let mut main_count = 0usize;
        for (i, v) in meta.videos.iter().enumerate() {
            if v.is_sample {
                sample_count += 1;
                if !self.show_samples {
                    continue;
                }
            } else {
                main_count += 1;
            }
            self.visible_indices.push(i);
            let sub_note = match v.sub_indices.len() {
                0 => String::new(),
                1 => " · 1 sub".into(),
                n => format!(" · {n} subs"),
            };
            let kind_note = if v.is_sample { " · sample" } else { "" };
            let detail = format!("{}{kind_note}{sub_note}", torrent::format_bytes(v.length));
            rows.push(
                Row::new(v.display_name.clone())
                    .glyph(Glyph::Video)
                    .detail(detail),
            );
        }
        self.status = if sample_count > 0 {
            format!("{main_count} videos · {sample_count} sample")
        } else {
            format!("{main_count} video(s)")
        };
        self.list.set_rows(rows);
    }

    pub fn selected_raw_index(&self) -> Option<usize> {
        let vis = self.list.selected_index()?;
        self.visible_indices.get(vis).copied()
    }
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
    source_focus: SourceFocus,
    playing_focus: PlayingFocus,
    input: Input,
    file_draft: String,
    url_draft: String,
    proxy: bool,
    recents: StoredState,
    recents_list: ListState,
    filtered_recents: Vec<usize>,
    recents_card_title: String,
    undo_recent: Option<(usize, RecentFile)>,
    source_notice: Option<String>,
    source_sidecar_cache: std::cell::RefCell<(String, usize)>,
    pick: PickState,
    torrent_pick: TorrentPickState,
    torrent_is_active: bool,
    torrent_missing_aria2: bool,
    missing_mpv: bool,
    mpv_available: bool,
    torrent_warning: String,
    torrent_infohash_short: String,
    torrent_peers_label: String,
    torrent_health_compact: String,
    torrent_health_wide: String,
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
    failed_cursor: usize,
    spinner: usize,
    pointer_mode: bool,
    hit_boxes: Vec<(Rect, usize)>,
    tv_area: Cell<Rect>,
    recents_area: Cell<Rect>,
    source_upper_area: Cell<Rect>,
    source_lower_area: Cell<Rect>,
    playing_upper_area: Cell<Rect>,
    playing_lower_area: Cell<Rect>,
    pick_area: Cell<Rect>,
    mode_strip: ActionStrip,
    mode_strip_area: Cell<Rect>,
    playing_strip: ActionStrip,
    casting_strip: ActionStrip,
    action_strip_area: Cell<Rect>,
    seek_bar_area: Cell<Rect>,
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
        let selected_tv = if recents.last_tv.as_deref() == Some(LOCAL_TARGET_ID) {
            Some(LOCAL_TARGET_ID.to_string())
        } else {
            None
        };
        let mpv_ok = mpv::mpv_available();
        let mut screen = Self {
            phase: Phase::Discovering,
            devices: Vec::new(),
            tv_list: ListState::new().with_empty("Searching…"),
            tv_ips: Vec::new(),
            tv_models: Vec::new(),
            tv_rail_title: String::from("Outputs · 0 TVs"),
            selected_tv,
            source_mode,
            source_focus: SourceFocus::Input,
            playing_focus: PlayingFocus::Controls,
            input: Input::new(),
            file_draft: String::new(),
            url_draft: String::new(),
            proxy,
            recents,
            recents_list: ListState::new()
                .with_empty("No recent videos yet — type a path, paste, or press ^O to browse"),
            filtered_recents: Vec::new(),
            recents_card_title: String::from("Recent videos"),
            undo_recent: None,
            source_notice: None,
            source_sidecar_cache: std::cell::RefCell::new((String::new(), 0)),
            pick: PickState::new(),
            torrent_pick: TorrentPickState::new(),
            torrent_is_active: false,
            torrent_missing_aria2: false,
            missing_mpv: false,
            mpv_available: mpv_ok,
            torrent_warning: String::new(),
            torrent_infohash_short: String::new(),
            torrent_peers_label: String::new(),
            torrent_health_compact: String::new(),
            torrent_health_wide: String::new(),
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
            failed_cursor: 0,
            spinner: 0,
            pointer_mode: false,
            hit_boxes: Vec::with_capacity(24),
            tv_area: Cell::new(Rect::default()),
            recents_area: Cell::new(Rect::default()),
            source_upper_area: Cell::new(Rect::default()),
            source_lower_area: Cell::new(Rect::default()),
            playing_upper_area: Cell::new(Rect::default()),
            playing_lower_area: Cell::new(Rect::default()),
            pick_area: Cell::new(Rect::default()),
            mode_strip: build_mode_strip(source_mode),
            mode_strip_area: Cell::new(Rect::default()),
            playing_strip: build_playing_strip(),
            casting_strip: build_casting_strip(),
            action_strip_area: Cell::new(Rect::default()),
            seek_bar_area: Cell::new(Rect::default()),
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
        if matches!(next, Phase::Failed { .. }) {
            self.failed_cursor = 0;
        }
        if matches!(next, Phase::Source { .. }) {
            self.source_focus = SourceFocus::Input;
        }
        if matches!(next, Phase::Playing) {
            self.playing_focus = PlayingFocus::Controls;
        }
        self.phase = next;
        self.update_cast_phase();
        self.refresh_chrome();
    }

    fn update_cast_phase(&mut self) {
        if let Phase::Casting { step } = &self.phase {
            self.cast_info.mode_label = match step {
                CastStep::FetchingMetadata => "metadata",
                CastStep::Buffering => "buffering",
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
        self.filtered_recents.clear();
        let mut num = 0usize;
        for (raw_idx, recent) in self.recents.recents.iter().enumerate() {
            let path = std::path::Path::new(&recent.path);
            let is_torrent = torrent::is_torrent_path(path);
            if !subtitles::is_video_path(path) && !is_torrent {
                continue;
            }
            self.filtered_recents.push(raw_idx);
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
            } else if is_torrent {
                format!("{parent} · torrent")
            } else if !parsed.badges.is_empty() {
                format!("{} · {parent}", parsed.badges.join(" "))
            } else {
                parent
            };
            let glyph = if is_torrent {
                Glyph::Download
            } else {
                Glyph::Video
            };
            rows.push(Row::new(label).glyph(glyph).detail(detail));
        }
        self.recents_card_title = if num > 0 {
            format!("Recent videos · {num}")
        } else {
            String::from("Recent videos")
        };
        self.recents_list.set_rows(rows);
        if self.filtered_recents.is_empty() {
            self.source_focus = SourceFocus::Input;
        } else if let Some(sel) = self.recents_list.selected_index()
            && sel >= self.filtered_recents.len()
        {
            self.recents_list
                .select_index(self.filtered_recents.len() - 1);
        }
    }

    fn remove_recent_at(&mut self, index: usize) {
        let Some(&raw_idx) = self.filtered_recents.get(index) else {
            return;
        };
        let Some(path) = self.recents.recents.get(raw_idx).map(|r| r.path.clone()) else {
            return;
        };
        if let Some((orig_idx, entry)) = self.recents.remove_recent(&path) {
            let label = subtitles::parse_media_info(&entry.path).display_title();
            self.undo_recent = Some((orig_idx, entry));
            self.source_notice = Some(format!(
                "Removed \"{label}\" from recents (file kept on disk) · ^Z undo"
            ));
            self.save_state();
            self.refresh_recents_rows();
            if self.filtered_recents.is_empty() {
                self.source_focus = SourceFocus::Input;
            }
            self.refresh_chrome();
        }
    }

    fn undo_remove_recent(&mut self) {
        let Some((orig_idx, entry)) = self.undo_recent.take() else {
            return;
        };
        let label = subtitles::parse_media_info(&entry.path).display_title();
        self.recents.restore_recent(orig_idx, entry);
        self.source_notice = Some(format!("Restored \"{label}\" to recents"));
        self.save_state();
        self.refresh_recents_rows();
        self.refresh_chrome();
    }

    fn refresh_tv_rows(&mut self) {
        let n = self.devices.len();
        self.tv_rail_title = if n == 1 {
            String::from("Outputs · 1 TV")
        } else {
            format!("Outputs · {n} TVs")
        };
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
        let mut rows = Vec::with_capacity(self.devices.len() + 1);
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
        let local_detail = if self.mpv_available {
            "mpv · local display"
        } else {
            "mpv missing · ^I install"
        };
        rows.push(
            Row::new("This device")
                .glyph(Glyph::Desktop)
                .detail(local_detail),
        );
        self.tv_list.set_rows(rows);
        if selected_id == Some(LOCAL_TARGET_ID) {
            self.tv_list.select_index(self.devices.len());
        } else if let Some(selected) = selected_id
            && let Some(pos) = self
                .devices
                .iter()
                .position(|d| d.udn == selected || d.location == selected)
        {
            self.tv_list.select_index(pos);
        }
    }

    fn selected_is_local(&self) -> bool {
        self.selected_tv.as_deref() == Some(LOCAL_TARGET_ID)
    }

    fn selected_target(&self) -> Option<OutputTarget> {
        if self.selected_is_local() {
            Some(OutputTarget::LocalMpv)
        } else {
            self.selected_device().cloned().map(OutputTarget::Dlna)
        }
    }

    fn active_is_local(&self) -> bool {
        self.cast_info.is_local || self.selected_is_local()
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
        // Always pick a discovered TV first on cold start; never steal focus
        // if the user explicitly persisted `This device` (LOCAL_TARGET_ID).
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
        if selected == LOCAL_TARGET_ID {
            return None;
        }
        self.devices
            .iter()
            .find(|d| d.udn == selected || d.location == selected || d.name == selected)
    }

    fn select_tv(&mut self) {
        if self.selected_is_local() {
            self.recents.last_tv = Some(LOCAL_TARGET_ID.to_string());
            self.save_state();
            let mode = self.source_mode;
            self.set_phase(Phase::Source { mode });
            return;
        }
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
        let outgoing = self.input.text().to_string();
        match self.source_mode {
            SourceMode::File => self.file_draft = outgoing,
            SourceMode::Url => self.url_draft = outgoing,
        }
        self.source_mode = self.source_mode.other();
        let incoming = match self.source_mode {
            SourceMode::File => self.file_draft.clone(),
            SourceMode::Url => self.url_draft.clone(),
        };
        self.input.set(incoming);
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
        let Some(&raw_idx) = self.filtered_recents.get(index) else {
            return;
        };
        let Some(recent) = self.recents.recents.get(raw_idx).cloned() else {
            return;
        };
        if recent.missing || !std::path::Path::new(&recent.path).is_file() {
            self.source_notice = Some("File not found — press Del to remove from history".into());
            self.recents.mark_dead_recents();
            self.refresh_recents_rows();
            return;
        }
        self.source_notice = None;
        self.undo_recent = None;
        self.input.set(recent.path.clone());
        self.source_mode = SourceMode::File;
        self.mode_strip.set_active(Some(0));
        self.start_cast_text(recent.path, SourceMode::File);
    }

    fn clear_torrent_status(&mut self) {
        self.torrent_is_active = false;
        self.torrent_missing_aria2 = false;
        self.missing_mpv = false;
        self.torrent_warning.clear();
        self.torrent_infohash_short.clear();
        self.torrent_peers_label.clear();
        self.torrent_health_compact.clear();
        self.torrent_health_wide.clear();
        self.torrent_pick.clear();
    }

    fn start_cast_text(&mut self, text: String, mode: SourceMode) {
        let Some(target) = self.selected_target() else {
            self.selected_tv = None;
            self.set_phase(Phase::ChooseTv);
            return;
        };
        let is_local = target.is_local();
        self.inline_error = None;
        self.error_text.clear();
        self.cast_progress = None;
        self.progress_detail.clear();
        self.clear_torrent_status();

        if is_local && !mpv::mpv_available() {
            self.missing_mpv = true;
            self.mpv_available = false;
            self.cast_info = CastInfo::from_parts(
                text.clone(),
                text,
                String::new(),
                "mpv",
                String::new(),
                None,
            );
            self.fail_cast("mpv not found — install mpv".into());
            return;
        }

        // Seamless auto-detect: `magnet:` URIs and `.torrent` paths always go
        // through the managed aria2c backend regardless of active tab.
        if torrent::is_magnet_uri(&text) {
            if !torrent::torrent_backend_available() {
                self.torrent_missing_aria2 = true;
                self.cast_info = CastInfo::from_parts(
                    torrent::sanitize_magnet_display(&text),
                    torrent::sanitize_magnet_display(&text),
                    String::new(),
                    "metadata",
                    String::new(),
                    None,
                );
                self.fail_cast("aria2c not found — install aria2".into());
                return;
            }
            let safe = torrent::sanitize_magnet_display(&text);
            let hash_short = torrent::parse_magnet(&text)
                .map(|m| torrent::short_infohash(&m.infohash))
                .unwrap_or_default();
            self.torrent_is_active = true;
            self.torrent_infohash_short = hash_short;
            self.cast_info = CastInfo::from_parts(
                safe.clone(),
                safe,
                if crate::rqbit_client::rqbit_available() {
                    "rqbit metadata fetch · seeding disabled".into()
                } else {
                    "aria2c metadata fetch · seeding disabled".into()
                },
                "metadata",
                String::new(),
                None,
            );
            self.progress_label.clear();
            self.progress_label.push('—');
            self.sub.reset_for_movie(None);
            self.cast = Some(CastWorker::start_torrent(
                target,
                TorrentInput::Magnet(text),
                crate::media::ModeChoice::Auto,
            ));
            self.set_phase(Phase::Casting {
                step: CastStep::FetchingMetadata,
            });
            return;
        }
        let path_candidate = PathBuf::from(&text);
        if torrent::is_torrent_path(&path_candidate) {
            let meta = match std::fs::metadata(&path_candidate) {
                Ok(m) => m,
                Err(_) => {
                    self.inline_error = Some("file not found".into());
                    return;
                }
            };
            if !meta.is_file() {
                self.inline_error = Some("not a regular file".into());
                return;
            }
            if !torrent::torrent_backend_available() {
                self.torrent_missing_aria2 = true;
                self.cast_info = CastInfo::from_parts(
                    path_candidate
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| text.clone()),
                    text.clone(),
                    String::new(),
                    "metadata",
                    String::new(),
                    None,
                );
                self.fail_cast("aria2c not found — install aria2".into());
                return;
            }
            self.recents.remember_recent(&path_candidate);
            self.save_state();
            self.refresh_recents_rows();
            self.torrent_is_active = true;
            self.cast_info = CastInfo::from_parts(
                path_candidate
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| text.clone()),
                text.clone(),
                if crate::rqbit_client::rqbit_available() {
                    "rqbit sequential stream · seeding disabled".into()
                } else {
                    "aria2c sequential buffer · seeding disabled".into()
                },
                "metadata",
                String::new(),
                None,
            );
            self.progress_label.clear();
            self.progress_label.push('—');
            self.sub.reset_for_movie(None);
            self.cast = Some(CastWorker::start_torrent(
                target,
                TorrentInput::File(path_candidate),
                crate::media::ModeChoice::Auto,
            ));
            self.set_phase(Phase::Casting {
                step: CastStep::FetchingMetadata,
            });
            return;
        }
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
                    if is_local { "mpv" } else { "probing" },
                    String::new(),
                    None,
                );
                self.progress_label.clear();
                self.progress_label.push('—');
                self.sub.reset_for_movie(Some(path.clone()));
                // Always probe each local file with Auto mode; never carry the
                // previous file's resolved mode over into the next cast.
                self.cast = Some(CastWorker::start_local(
                    target,
                    path,
                    crate::media::ModeChoice::Auto,
                ));
            }
            SourceMode::Url => {
                let url = match crate::media::validate_url(&text) {
                    Ok(url) => url,
                    Err(_) => {
                        self.inline_error = Some("http(s) only".into());
                        return;
                    }
                };
                let use_proxy = self.proxy && !is_local;
                self.cast_info = CastInfo::from_parts(
                    url.rsplit('/')
                        .next()
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&url)
                        .to_string(),
                    url.clone(),
                    if is_local {
                        "direct URL playback in mpv (no LAN proxy)".into()
                    } else if use_proxy {
                        "proxy relay through this laptop (MPEG-TS)".into()
                    } else {
                        "direct URL · TV fetches the link".into()
                    },
                    if is_local {
                        "mpv"
                    } else if use_proxy {
                        "remux"
                    } else {
                        "direct"
                    },
                    String::new(),
                    None,
                );
                self.progress_label.clear();
                self.progress_label.push('—');
                self.sub.reset_for_movie(None);
                self.cast = Some(CastWorker::start_url(target, url, use_proxy));
            }
        }
        let step = match mode {
            SourceMode::File if is_local => CastStep::Connecting,
            SourceMode::File => CastStep::Probing,
            SourceMode::Url if self.proxy && !is_local => CastStep::Remuxing,
            SourceMode::Url => CastStep::Connecting,
        };
        self.set_phase(Phase::Casting { step });
    }

    fn retry_cast(&mut self) {
        let input_text = self.input.text().trim().to_string();
        let source = if torrent::is_magnet_uri(&input_text) {
            // Never overwrite the live magnet URI in `input` with the redacted
            // display summary stored in `cast_info.source_text`.
            input_text
        } else if !self.cast_info.source_text.trim().is_empty() {
            let s = self.cast_info.source_text.trim().to_string();
            self.input.set(s.clone());
            s
        } else {
            input_text
        };
        let lower = source.to_ascii_lowercase();
        let mode = if lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("magnet:?")
        {
            SourceMode::Url
        } else {
            SourceMode::File
        };
        self.start_cast_text(source, mode);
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
        self.clear_torrent_status();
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
        self.torrent_pick.clear();
        self.torrent_warning.clear();
        // Keep last torrent_health_* / torrent_infohash_short / peers visible on Failed.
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
                    if !self.torrent_is_active {
                        self.cast_progress = None;
                        self.progress_detail.clear();
                    }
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
                is_local,
                sub_paths,
            } => {
                if self.torrent_is_active || !sub_paths.is_empty() {
                    self.sub.reset_for_stream(&title, &sub_paths);
                }
                self.cast_info = CastInfo::from_parts(
                    title,
                    source_text,
                    reason,
                    mode_label,
                    sub_ui::format_redacted_endpoint(&url),
                    probe,
                );
                self.cast_info.is_local = is_local;
                self.progress_label.clear();
                self.position_label.clear();
                self.position_label.push_str("0:00");
                self.cast_progress = None;
                if !self.torrent_is_active {
                    self.progress_detail.clear();
                }
                if !is_local && decision.mode.is_stream() {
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
                Phase::Playing
                | Phase::Stopping { .. }
                | Phase::Subtitles {
                    return_to: SubReturnTo::Playing,
                }
                | Phase::SubtitleSearch {
                    return_to: SubReturnTo::Playing,
                }
                | Phase::SubtitleWizard {
                    return_to: SubReturnTo::Playing,
                    ..
                } => self.apply_snapshot(snapshot),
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
            CastEvent::TorrentPick(meta) => {
                if !meta.infohash.is_empty() {
                    self.torrent_infohash_short = torrent::short_infohash(&meta.infohash);
                }
                self.torrent_pick.load(meta);
                self.set_phase(Phase::PickTorrent);
            }
            CastEvent::TorrentStats(stats) => {
                use std::fmt::Write;
                if let Some(pct) = stats.buffer_fraction {
                    self.cast_progress = Some((pct as f64 / 100.0).clamp(0.0, 1.0));
                }
                self.torrent_peers_label.clear();
                let _ = write!(
                    self.torrent_peers_label,
                    "{} ({} seeds)",
                    stats.peers, stats.seeders
                );
                let speed = torrent::format_speed(stats.download_speed);
                let done = torrent::format_bytes(stats.completed_length);
                let total = torrent::format_bytes(stats.total_length);
                let pct = (stats.completed_length.min(stats.total_length) * 100)
                    .checked_div(stats.total_length)
                    .map(|v| v as u32)
                    .unwrap_or_else(|| stats.buffer_fraction.unwrap_or(0));
                self.progress_detail.clear();
                let _ = write!(
                    self.progress_detail,
                    "↓ {speed} · {} peers ({} seeds) · {done} / {total}",
                    stats.peers, stats.seeders
                );
                if let Some(eta) = stats.eta_secs {
                    let _ = write!(self.progress_detail, " · ETA {}", format_duration(eta));
                }
                self.torrent_health_compact.clear();
                let _ = write!(
                    self.torrent_health_compact,
                    " · ↓ {speed} · {} peers · {pct}%",
                    stats.peers
                );
                self.torrent_health_wide.clear();
                let _ = write!(
                    self.torrent_health_wide,
                    "↓ {speed} · {} peers ({} seeds) · {pct}% · temp deleted on stop/close",
                    stats.peers, stats.seeders
                );
            }
            CastEvent::TorrentWarning(msg) => {
                self.torrent_warning = msg;
            }
            CastEvent::SubtitleApplied(res) => match res {
                Ok(()) => {
                    if let Some((result_id, release)) = self.sub.pending_applied.take() {
                        let mk = self.sub.movie_key();
                        self.recents.record_subtitle_status(
                            &mk,
                            &result_id,
                            &release,
                            crate::store::SubtitleTryStatus::Applied,
                            self.sub.offset_ms,
                        );
                        self.save_state();
                        self.sub.refresh_search_view(&self.recents);
                    }
                    self.sub.is_error = false;
                    self.sub.notice = if self.cast_info.is_local {
                        format!(
                            "Live in mpv ({} · {})",
                            self.sub.active_label,
                            subtitles::srt::format_offset(self.sub.offset_ms)
                        )
                    } else {
                        format!(
                            "Synced on TV ({} · {})",
                            self.sub.active_label,
                            subtitles::srt::format_offset(self.sub.offset_ms)
                        )
                    };
                }
                Err(err) => {
                    self.sub.pending_applied = None;
                    self.sub.is_error = true;
                    self.sub.notice = err;
                }
            },
            CastEvent::ControlError(err) => {
                self.inline_error = Some(err.clone());
                self.sub.is_error = true;
                self.sub.notice = err;
            }
            CastEvent::LocalClosed { torrent_cleaned } => {
                self.cast = None;
                self.clear_torrent_status();
                self.source_notice = Some(if torrent_cleaned {
                    "mpv closed · torrent temp deleted".into()
                } else {
                    "mpv closed".into()
                });
                let mode = self.source_mode;
                self.set_phase(Phase::Source { mode });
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
        let target_label = if self.selected_is_local() {
            "This device"
        } else {
            self.selected_device().map(Device::short_name).unwrap_or("")
        };
        match &self.phase {
            Phase::Discovering => format!("{count} {tv_word} · searching…"),
            Phase::ChooseTv | Phase::Source { .. } => {
                if target_label.is_empty() {
                    format!("{count} {tv_word}")
                } else {
                    format!("{count} {tv_word} · {target_label}")
                }
            }
            Phase::NoDevices => "0 TVs".into(),
            Phase::PickFile => self.pick.status.clone(),
            Phase::PickTorrent => self.torrent_pick.status.clone(),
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
            Phase::Source { mode } => {
                let is_local = self.selected_is_local();
                let verb = if is_local { "play" } else { "cast" };
                match (mode, self.source_focus) {
                    (SourceMode::File, SourceFocus::Input) => {
                        let mut hints =
                            vec![KeyHint::new("Enter", verb), KeyHint::new("^O", "browse")];
                        if !self.filtered_recents.is_empty() {
                            hints.push(KeyHint::new("↓", "recents"));
                        }
                        if self.undo_recent.is_some() {
                            hints.push(KeyHint::new("^Z", "undo"));
                        }
                        hints.push(KeyHint::new("Tab", "URL"));
                        hints.push(KeyHint::new("Esc", "back"));
                        hints
                    }
                    (mode, SourceFocus::Recents) => {
                        let mut hints =
                            vec![KeyHint::new("Enter", verb), KeyHint::new("Del", "remove")];
                        if self.undo_recent.is_some() {
                            hints.push(KeyHint::new("^Z", "undo"));
                        }
                        hints.push(KeyHint::new(
                            "Tab",
                            if *mode == SourceMode::File {
                                "URL"
                            } else {
                                "file"
                            },
                        ));
                        hints.push(KeyHint::new("Esc", "input"));
                        hints
                    }
                    (SourceMode::Url, SourceFocus::Input) => {
                        let is_mag = torrent::is_magnet_uri(self.input.text());
                        let mut hints =
                            vec![KeyHint::new("Enter", verb), KeyHint::new("Tab", "file")];
                        if !is_mag && !is_local {
                            hints.push(KeyHint::new("^P", "proxy"));
                        }
                        if !self.filtered_recents.is_empty() {
                            hints.push(KeyHint::new("↓", "recents"));
                        }
                        hints.push(KeyHint::new("Esc", "back"));
                        hints
                    }
                }
            }
            Phase::PickFile => vec![
                KeyHint::new("^H", "dotfiles"),
                KeyHint::new("↑↓", "select"),
                KeyHint::new(
                    "Enter",
                    if self.selected_is_local() {
                        "play"
                    } else {
                        "cast"
                    },
                ),
                KeyHint::new("Bksp", "up"),
                KeyHint::new("Esc", "back"),
            ],
            Phase::PickTorrent => {
                let verb = if self.selected_is_local() {
                    "play"
                } else {
                    "cast"
                };
                let mut hints = vec![KeyHint::new("↑↓", "select"), KeyHint::new("Enter", verb)];
                if self.torrent_pick.has_samples {
                    hints.push(KeyHint::new("s", "all/main"));
                }
                hints.push(KeyHint::new("Esc", "cancel"));
                hints
            }
            Phase::Casting { .. } => vec![
                KeyHint::new("x", "cancel"),
                KeyHint::new("?", "keys"),
                KeyHint::new("Esc", "cancel"),
            ],
            Phase::Playing => match self.playing_focus {
                PlayingFocus::Controls => {
                    let mut hints = vec![KeyHint::new("Space", "play"), KeyHint::new("←→", "±10s")];
                    if !self.active_is_local() {
                        hints.push(KeyHint::new("-+", "vol"));
                    }
                    hints.push(KeyHint::new("x", "stop"));
                    hints.push(KeyHint::new("Esc", "close"));
                    hints
                }
                PlayingFocus::Subtitles => vec![
                    KeyHint::new("Enter", "apply"),
                    KeyHint::new("[]", "±0.5s"),
                    KeyHint::new("o", "search"),
                    KeyHint::new("s", "full"),
                    KeyHint::new("Esc", "back"),
                ],
            },
            Phase::Subtitles { .. } => vec![
                KeyHint::new("Enter", "apply"),
                KeyHint::new("o", "search"),
                KeyHint::new("w", "setup"),
                KeyHint::new("d", "off"),
                KeyHint::new("Esc", "back"),
            ],
            Phase::SubtitleSearch { .. } => vec![
                KeyHint::new("Enter", "apply"),
                KeyHint::new("b", "bad"),
                KeyHint::new("f", "filter"),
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
                SubWizardStep::ApiKey => {
                    vec![KeyHint::new("Enter", "next"), KeyHint::new("Esc", "cancel")]
                }
                _ => vec![
                    KeyHint::new("Enter", "next"),
                    KeyHint::new("←", "back"),
                    KeyHint::new("Esc", "cancel"),
                ],
            },
            Phase::Stopping { .. } => vec![KeyHint::new("Esc", "close")],
            Phase::Failed { .. } if self.missing_mpv => vec![
                KeyHint::new("^I", "install mpv"),
                KeyHint::new("s", "source"),
                KeyHint::new("t", "output"),
                KeyHint::new("Esc", "back"),
            ],
            Phase::Failed { .. } if self.torrent_missing_aria2 => vec![
                KeyHint::new("^I", "install aria2"),
                KeyHint::new("s", "source"),
                KeyHint::new("t", "output"),
                KeyHint::new("Esc", "back"),
            ],
            Phase::Failed { .. } => vec![
                KeyHint::new("Enter", "retry"),
                KeyHint::new("s", "source"),
                KeyHint::new("t", "output"),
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
            tv_rail_title: String::from("Outputs · 0 TVs"),
            selected_tv: fixture.selected_tv,
            source_mode: fixture.source_mode,
            source_focus: SourceFocus::Input,
            playing_focus: PlayingFocus::Controls,
            input: Input::new(),
            file_draft: String::new(),
            url_draft: String::new(),
            proxy: recents.proxy,
            recents,
            recents_list: ListState::new()
                .with_empty("No recent videos yet — type a path, paste, or press ^O to browse"),
            filtered_recents: Vec::new(),
            recents_card_title: String::from("Recent videos"),
            undo_recent: None,
            source_notice: None,
            source_sidecar_cache: std::cell::RefCell::new((String::new(), 0)),
            pick: PickState::new(),
            torrent_pick: TorrentPickState::new(),
            torrent_is_active: false,
            torrent_missing_aria2: false,
            missing_mpv: false,
            mpv_available: true,
            torrent_warning: String::new(),
            torrent_infohash_short: String::new(),
            torrent_peers_label: String::new(),
            torrent_health_compact: String::new(),
            torrent_health_wide: String::new(),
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
            failed_cursor: 0,
            spinner: 0,
            pointer_mode: fixture.pointer_mode,
            hit_boxes: Vec::with_capacity(24),
            tv_area: Cell::new(Rect::default()),
            recents_area: Cell::new(Rect::default()),
            source_upper_area: Cell::new(Rect::default()),
            source_lower_area: Cell::new(Rect::default()),
            playing_upper_area: Cell::new(Rect::default()),
            playing_lower_area: Cell::new(Rect::default()),
            pick_area: Cell::new(Rect::default()),
            mode_strip: build_mode_strip(fixture.source_mode),
            mode_strip_area: Cell::new(Rect::default()),
            playing_strip: build_playing_strip(),
            casting_strip: build_casting_strip(),
            action_strip_area: Cell::new(Rect::default()),
            seek_bar_area: Cell::new(Rect::default()),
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
        self.source_upper_area.set(Rect::default());
        self.source_lower_area.set(Rect::default());
        self.playing_upper_area.set(Rect::default());
        self.playing_lower_area.set(Rect::default());
        self.sub.tracks_area.set(Rect::default());
        self.sub.sync_strip_area.set(Rect::default());
        self.sub.sub_action_strip_area.set(Rect::default());
        self.pick_area.set(Rect::default());
        self.mode_strip_area.set(Rect::default());
        self.action_strip_area.set(Rect::default());
        self.seek_bar_area.set(Rect::default());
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
                        if self.selected_target().is_some() {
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
                        } else if self.mpv_available {
                            self.selected_tv = Some(LOCAL_TARGET_ID.to_string());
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
                    if self.source_focus == SourceFocus::Recents {
                        self.source_focus = SourceFocus::Input;
                        self.refresh_chrome();
                    } else if self.input.text().is_empty() {
                        self.inline_error = None;
                        self.source_notice = None;
                        self.set_phase(Phase::ChooseTv);
                    } else {
                        self.input.clear();
                        self.inline_error = None;
                    }
                    return Outcome::Consumed;
                }
                if ctrl && matches!(key.code, KeyCode::Char('z') | KeyCode::Char('Z')) {
                    self.undo_remove_recent();
                    return Outcome::Consumed;
                }
                if ctrl
                    && matches!(key.code, KeyCode::Char('p') | KeyCode::Char('P'))
                    && self.source_mode == SourceMode::Url
                    && !self.selected_is_local()
                {
                    self.toggle_proxy();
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
                let plain = !ctrl && !alt;
                if self.source_focus == SourceFocus::Recents {
                    match key.code {
                        KeyCode::Up | KeyCode::Char('k') if plain => {
                            if self.recents_list.selected_index().unwrap_or(0) == 0 {
                                self.source_focus = SourceFocus::Input;
                                self.refresh_chrome();
                            } else {
                                let h = self.recents_area.get().height.max(4);
                                let _ = self.recents_list.handle(
                                    KeyEvent::new(KeyCode::Up, KeyModifiers::NONE),
                                    h,
                                    design,
                                );
                            }
                            return Outcome::Consumed;
                        }
                        KeyCode::Down | KeyCode::Char('j') if plain => {
                            let h = self.recents_area.get().height.max(4);
                            let _ = self.recents_list.handle(
                                KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
                                h,
                                design,
                            );
                            return Outcome::Consumed;
                        }
                        KeyCode::Enter => {
                            if let Some(idx) = self.recents_list.selected_index() {
                                self.start_cast_recent(idx);
                            }
                            return Outcome::Consumed;
                        }
                        KeyCode::Delete => {
                            if let Some(idx) = self.recents_list.selected_index() {
                                self.remove_recent_at(idx);
                            }
                            return Outcome::Consumed;
                        }
                        KeyCode::Char('u') if plain => {
                            self.undo_remove_recent();
                            return Outcome::Consumed;
                        }
                        KeyCode::Char(ch @ '1'..='5') if plain => {
                            let index = (ch as u8 - b'1') as usize;
                            self.start_cast_recent(index);
                            return Outcome::Consumed;
                        }
                        _ => return Outcome::Consumed,
                    }
                }
                if key.code == KeyCode::Down && plain && !self.filtered_recents.is_empty() {
                    self.source_focus = SourceFocus::Recents;
                    self.refresh_chrome();
                    return Outcome::Consumed;
                }
                if key.code == KeyCode::Enter {
                    self.start_cast_from_input();
                    return Outcome::Consumed;
                }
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
            Phase::PickTorrent => {
                if key.code == KeyCode::Esc {
                    if !self.torrent_pick.list.filter().is_empty() {
                        self.torrent_pick.list.set_filter("");
                    } else {
                        self.request_stop(AfterStop::Source);
                    }
                    return Outcome::Consumed;
                }
                if key.code == KeyCode::Char('s')
                    && !ctrl
                    && !alt
                    && self.torrent_pick.list.filter().is_empty()
                    && self.torrent_pick.has_samples
                {
                    self.torrent_pick.show_samples = !self.torrent_pick.show_samples;
                    self.torrent_pick.refresh_rows();
                    self.refresh_chrome();
                    return Outcome::Consumed;
                }
                if key.code == KeyCode::Enter {
                    if let Some(raw_idx) = self.torrent_pick.selected_raw_index()
                        && let Some(cast) = &self.cast
                    {
                        cast.send(CastCommand::SelectTorrentFile(raw_idx));
                        self.set_phase(Phase::Casting {
                            step: CastStep::Buffering,
                        });
                    }
                    return Outcome::Consumed;
                }
                let h = self.torrent_pick.area.get().height.max(4);
                if matches!(
                    key.code,
                    KeyCode::Up
                        | KeyCode::Down
                        | KeyCode::PageUp
                        | KeyCode::PageDown
                        | KeyCode::Home
                        | KeyCode::End
                ) {
                    let _ = self.torrent_pick.list.handle(key, h, design);
                    return Outcome::Consumed;
                }
                let _ = self.torrent_pick.list.type_filter(key);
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
                    if self.playing_focus == PlayingFocus::Subtitles {
                        self.playing_focus = PlayingFocus::Controls;
                        self.refresh_chrome();
                        return Outcome::Consumed;
                    }
                    return Outcome::Continue;
                }
                if key.code == KeyCode::Tab {
                    self.playing_focus = match self.playing_focus {
                        PlayingFocus::Controls => PlayingFocus::Subtitles,
                        PlayingFocus::Subtitles => PlayingFocus::Controls,
                    };
                    self.refresh_chrome();
                    return Outcome::Consumed;
                }
                if matches!(
                    key.code,
                    KeyCode::Up
                        | KeyCode::Down
                        | KeyCode::PageUp
                        | KeyCode::PageDown
                        | KeyCode::Home
                        | KeyCode::End
                ) {
                    if key.code == KeyCode::Up
                        && self.playing_focus == PlayingFocus::Subtitles
                        && self.sub.track_list.selected_index().unwrap_or(0) == 0
                    {
                        self.playing_focus = PlayingFocus::Controls;
                        self.refresh_chrome();
                        return Outcome::Consumed;
                    }
                    if self.playing_focus != PlayingFocus::Subtitles {
                        self.playing_focus = PlayingFocus::Subtitles;
                        self.refresh_chrome();
                    }
                    let h = self.sub.tracks_area.get().height.max(4);
                    let _ = self.sub.track_list.handle(key, h, design);
                    return Outcome::Consumed;
                }
                if key.code == KeyCode::Enter && self.playing_focus == PlayingFocus::Subtitles {
                    self.apply_selected_sub_track();
                    return Outcome::Consumed;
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
                            if self.sub.results.is_empty()
                                && !self.sub.search_query.text().trim().is_empty()
                            {
                                self.sub.spawn_search(&self.recents.subtitles);
                            }
                        } else {
                            self.open_subtitle_wizard(SubReturnTo::Playing);
                        }
                        return Outcome::Consumed;
                    }
                    KeyCode::Char('w') if !ctrl && !alt => {
                        self.open_subtitle_wizard(SubReturnTo::Playing);
                        return Outcome::Consumed;
                    }
                    KeyCode::Char('d') if !ctrl && !alt => {
                        self.disable_subtitles();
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
                    KeyCode::Char('+') | KeyCode::Char('=') if !self.active_is_local() => {
                        let volume = (self.volume_percent().unwrap_or(50) + 5).min(100);
                        cast.send(CastCommand::Volume(volume));
                        Outcome::Consumed
                    }
                    KeyCode::Char('-') | KeyCode::Char('_') if !self.active_is_local() => {
                        let volume = self.volume_percent().unwrap_or(50).saturating_sub(5);
                        cast.send(CastCommand::Volume(volume));
                        Outcome::Consumed
                    }
                    KeyCode::Char('m') if !ctrl && !alt && !self.active_is_local() => {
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
                    if self.sub.search_focus_input {
                        self.sub.search_focus_input = false;
                    } else {
                        self.set_phase(Phase::Subtitles { return_to: rt });
                    }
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
                KeyCode::Char('i' | 'I')
                    if ctrl && (self.torrent_missing_aria2 || self.missing_mpv) =>
                {
                    let pkg = if self.missing_mpv { "mpv" } else { "aria2" };
                    let _ = hayato_ui::launch::spawn_detached_argv(
                        "hayato",
                        &["menu", "pkg", "--search", pkg],
                    );
                    Outcome::Consumed
                }
                KeyCode::Up | KeyCode::Char('k') if !ctrl && !alt => {
                    self.failed_cursor = self.failed_cursor.saturating_sub(1);
                    Outcome::Consumed
                }
                KeyCode::Down | KeyCode::Char('j') if !ctrl && !alt => {
                    self.failed_cursor = (self.failed_cursor + 1).min(2);
                    Outcome::Consumed
                }
                KeyCode::Enter => match self.failed_cursor {
                    0 => {
                        self.start_local_retry();
                        Outcome::Consumed
                    }
                    1 => {
                        let mode = self.source_mode;
                        self.set_phase(Phase::Source { mode });
                        Outcome::Consumed
                    }
                    _ => {
                        self.cast_info = CastInfo::default();
                        self.set_phase(Phase::ChooseTv);
                        Outcome::Consumed
                    }
                },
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
            120..=139 => {
                let index = id - 120;
                self.source_focus = SourceFocus::Recents;
                self.remove_recent_at(index);
                Outcome::Consumed
            }
            140 => {
                self.undo_remove_recent();
                Outcome::Consumed
            }
            150 => {
                self.source_focus = SourceFocus::Input;
                self.refresh_chrome();
                Outcome::Consumed
            }
            151 => {
                if !self.filtered_recents.is_empty() {
                    self.source_focus = SourceFocus::Recents;
                    self.refresh_chrome();
                }
                Outcome::Consumed
            }
            5010 => {
                self.playing_focus = PlayingFocus::Controls;
                self.refresh_chrome();
                Outcome::Consumed
            }
            5011 => {
                self.playing_focus = PlayingFocus::Subtitles;
                self.refresh_chrome();
                Outcome::Consumed
            }
            6015 => {
                self.set_phase(Phase::Subtitles {
                    return_to: SubReturnTo::Playing,
                });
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
            3010 => {
                if self.torrent_pick.has_samples {
                    self.torrent_pick.show_samples = !self.torrent_pick.show_samples;
                    self.torrent_pick.refresh_rows();
                    self.refresh_chrome();
                }
                Outcome::Consumed
            }
            4004 => {
                if self.missing_mpv {
                    let _ = hayato_ui::launch::spawn_detached_argv(
                        "hayato",
                        &["menu", "pkg", "--search", "mpv"],
                    );
                } else if self.torrent_missing_aria2 {
                    let _ = hayato_ui::launch::spawn_detached_argv(
                        "hayato",
                        &["menu", "pkg", "--search", "aria2"],
                    );
                }
                Outcome::Consumed
            }
            4010 => {
                if self.phase.casts() {
                    self.request_stop(AfterStop::ChooseTv);
                } else {
                    self.selected_tv = Some(LOCAL_TARGET_ID.to_string());
                    self.refresh_tv_rows();
                    self.select_tv();
                }
                Outcome::Consumed
            }
            9000..=9998 => {
                let vis = id - 9000;
                self.torrent_pick.list.select_index(vis);
                if let Some(raw_idx) = self.torrent_pick.selected_raw_index()
                    && let Some(cast) = &self.cast
                {
                    cast.send(CastCommand::SelectTorrentFile(raw_idx));
                    self.set_phase(Phase::Casting {
                        step: CastStep::Buffering,
                    });
                }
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
            5004 if !self.active_is_local() => {
                if let Some(cast) = &self.cast {
                    let volume = self.volume_percent().unwrap_or(50).saturating_sub(5);
                    cast.send(CastCommand::Volume(volume));
                }
                Outcome::Consumed
            }
            5005 if !self.active_is_local() => {
                if let Some(cast) = &self.cast {
                    let volume = (self.volume_percent().unwrap_or(50) + 5).min(100);
                    cast.send(CastCommand::Volume(volume));
                }
                Outcome::Consumed
            }
            5006 if !self.active_is_local() => {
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
            SEEK_BAR_HIT_BASE.. => {
                if matches!(self.phase, Phase::Playing)
                    && let Some(duration) = self.transport.duration_secs.filter(|&d| d > 0)
                    && let Some(target) = seek_target_for_col(
                        self.seek_bar_area.get().width,
                        id - SEEK_BAR_HIT_BASE,
                        duration,
                    )
                {
                    self.transport.position_secs = Some(target);
                    self.update_cached_labels();
                    if let Some(cast) = &self.cast
                        && let Ok(seconds) = i64::try_from(target)
                    {
                        cast.send(CastCommand::Seek {
                            seconds,
                            relative: false,
                        });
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

    fn scroll(&mut self, up: bool, design: &Design) -> Outcome {
        if matches!(self.phase, Phase::Playing) && self.playing_focus == PlayingFocus::Controls {
            return Outcome::Continue;
        }
        let code = if up { KeyCode::Up } else { KeyCode::Down };
        self.key(KeyEvent::new(code, KeyModifiers::NONE), design)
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
        if matches!(self.phase, Phase::Playing | Phase::Subtitles { .. }) {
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
            let a_area = self.sub.sub_action_strip_area.get();
            if a_area.width > 0
                && let Some(id) = self.sub.sub_action_strip.hit(a_area, x, y)
            {
                return match id {
                    "search" => Some(6011),
                    "setup" => Some(6012),
                    "off" => Some(6013),
                    "full" => Some(6015),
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
                let page_items = (r_area.height / 2) as usize;
                let vis_idx = self.sub.search_scroll.saturating_add(slot);
                if slot < page_items && vis_idx < self.sub.visible_results.len() && vis_idx < 1000 {
                    return Some(8000 + vis_idx);
                }
            }
        }
        if matches!(self.phase, Phase::Playing)
            && self.transport.duration_secs.is_some_and(|d| d > 0)
        {
            let bar = self.seek_bar_area.get();
            if bar.width > 0 && y == bar.y && x >= bar.x && x < bar.right() {
                return Some(SEEK_BAR_HIT_BASE + usize::from(x - bar.x));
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
        let tp_area = self.torrent_pick.area.get();
        if tp_area.width > 0
            && matches!(self.phase, Phase::PickTorrent)
            && let Some(position) = self.torrent_pick.list.hit_row(tp_area, x, y, design)
            && let Some(index) = self.torrent_pick.list.visible_index(position)
            && index < 999
        {
            return Some(9000 + index);
        }
        let recents_area = self.recents_area.get();
        if recents_area.width > 0
            && matches!(self.phase, Phase::Source { .. })
            && let Some(position) = self.recents_list.hit_row(recents_area, x, y, design)
            && let Some(index) = self.recents_list.visible_index(position)
        {
            return Some(100 + index);
        }
        if matches!(self.phase, Phase::Source { .. }) {
            let ua = self.source_upper_area.get();
            if x >= ua.x && x < ua.right() && y >= ua.y && y < ua.bottom() {
                return Some(150);
            }
            let la = self.source_lower_area.get();
            if la.height > 0 && x >= la.x && x < la.right() && y >= la.y && y < la.bottom() {
                return Some(151);
            }
        }
        if matches!(self.phase, Phase::Playing) {
            let ua = self.playing_upper_area.get();
            if x >= ua.x && x < ua.right() && y >= ua.y && y < ua.bottom() {
                return Some(5010);
            }
            let la = self.playing_lower_area.get();
            if la.height > 0 && x >= la.x && x < la.right() && y >= la.y && y < la.bottom() {
                return Some(5011);
            }
        }
        let tv_area = self.tv_area.get();
        if tv_area.width > 0
            && !matches!(
                self.phase,
                Phase::Failed { .. }
                    | Phase::Subtitles { .. }
                    | Phase::SubtitleSearch { .. }
                    | Phase::SubtitleWizard { .. }
            )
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
                | Phase::PickTorrent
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
            || !self.sub.rxs.is_empty()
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
                    let trimmed = text.trim();
                    let mut next = self.input.text().to_string();
                    if torrent::is_magnet_uri(trimmed) {
                        if self.source_mode == SourceMode::File {
                            self.file_draft = self.input.text().to_string();
                        }
                        self.source_mode = SourceMode::Url;
                        self.url_draft = trimmed.to_string();
                        self.mode_strip.set_active(Some(1));
                        self.input.set(trimmed.to_string());
                        self.phase = Phase::Source {
                            mode: SourceMode::Url,
                        };
                        self.refresh_chrome();
                    } else if torrent::is_torrent_path(std::path::Path::new(trimmed)) {
                        if self.source_mode == SourceMode::Url {
                            self.url_draft = self.input.text().to_string();
                        }
                        self.source_mode = SourceMode::File;
                        self.file_draft = trimmed.to_string();
                        self.mode_strip.set_active(Some(0));
                        self.input.set(trimmed.to_string());
                        self.phase = Phase::Source {
                            mode: SourceMode::File,
                        };
                        self.refresh_chrome();
                    } else {
                        next.push_str(text);
                        self.input.set(next.trim().to_string());
                    }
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
        if let Some(sig) = hayato_ui::term::shutdown_signal() {
            return Outcome::Done(128 + sig);
        }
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
                if self.mpv_available {
                    if self.selected_tv.is_none() {
                        self.selected_tv = Some(LOCAL_TARGET_ID.to_string());
                        self.refresh_tv_rows();
                    }
                    if matches!(self.phase, Phase::Discovering) {
                        self.set_phase(Phase::ChooseTv);
                    }
                } else {
                    self.set_phase(Phase::NoDevices);
                }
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
        if let Some(index) = self.tv_list.selected_index() {
            if index == self.devices.len() {
                self.selected_tv = Some(LOCAL_TARGET_ID.to_string());
            } else if let Some(device) = self.devices.get(index) {
                self.selected_tv = Some(if device.udn.is_empty() {
                    device.location.clone()
                } else {
                    device.udn.clone()
                });
            }
        }
    }

    fn push_active_subtitle_if_playing(&mut self) {
        if let Some(cast) = &self.cast {
            let payload = if self.cast_info.is_local {
                self.sub.render_active_srt_with_offset(0)
            } else {
                self.sub.render_active_srt()
            };
            self.sub.is_error = false;
            self.sub.notice = if self.cast_info.is_local {
                "Syncing subtitles in mpv…".into()
            } else {
                "Syncing subtitles on TV…".into()
            };
            cast.send(CastCommand::SetSubtitle(payload));
            if self.cast_info.is_local {
                cast.send(CastCommand::SetSubDelay(self.sub.offset_ms));
            }
        }
    }

    fn apply_selected_sub_track(&mut self) {
        let Some(idx) = self.sub.track_list.selected_index() else {
            return;
        };
        match self.sub.load_local_track(idx) {
            Ok(srt_opt) => {
                if let Some(cast) = &self.cast {
                    let payload = if self.cast_info.is_local && srt_opt.is_some() {
                        self.sub.render_active_srt_with_offset(0)
                    } else {
                        srt_opt
                    };
                    cast.send(CastCommand::SetSubtitle(payload));
                    if self.cast_info.is_local {
                        cast.send(CastCommand::SetSubDelay(self.sub.offset_ms));
                    }
                }
            }
            Err(err) if err == "EXTRACT_ASYNC" => {
                if let (Some(mp), Some(track)) = (
                    self.sub.movie_path.clone(),
                    self.sub.tracks.get(idx).cloned(),
                ) {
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
            if self.cast_info.is_local {
                if let Some(cast) = &self.cast {
                    cast.send(CastCommand::SetSubDelay(offset_ms));
                }
                self.sub.is_error = false;
                self.sub.notice =
                    format!("Live in mpv ({})", subtitles::srt::format_offset(offset_ms));
            } else {
                self.push_active_subtitle_if_playing();
            }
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
        let provider = self
            .recents
            .subtitles
            .provider
            .unwrap_or(SubProvider::SubDl);
        self.sub.wizard_provider = provider;
        if let Some(pos) = SubProvider::ALL.iter().position(|p| *p == provider) {
            self.sub.wizard_provider_list.select_index(pos);
        }
        let lang = if self.recents.subtitles.default_lang.is_empty() {
            "en".into()
        } else {
            self.recents.subtitles.default_lang.clone()
        };
        if let Some(pos) = sub_ui::WIZARD_LANGS.iter().position(|(c, _)| *c == lang) {
            self.sub.wizard_lang_list.select_index(pos);
        }
        self.sub.wizard_lang = lang;
        if let Some(k) = &self.recents.subtitles.api_key {
            self.sub.wizard_key_input.set(k.clone());
        } else {
            self.sub.wizard_key_input.clear();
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
                    let downloaded: Vec<_> = self
                        .sub
                        .tracks
                        .iter()
                        .filter(|t| matches!(t.source, subtitles::TrackSource::Downloaded { .. }))
                        .cloned()
                        .collect();
                    let mut merged = tracks;
                    for d in downloaded {
                        if !merged.iter().any(|m| m.label == d.label) {
                            merged.push(d);
                        }
                    }
                    self.sub.tracks = merged;
                    if self.sub.active_index >= self.sub.tracks.len() {
                        self.sub.active_index = 0;
                    }
                    self.sub.refresh_track_rows();
                }
            }
            SubWorkerMsg::Extracted {
                label,
                language: _,
                is_vtt,
                bytes,
            } => {
                if let Some(pos) = self.sub.tracks.iter().position(|t| t.label == label) {
                    self.sub.active_index = pos;
                }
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
                    crate::store::SubtitleTryStatus::Tried,
                    self.sub.offset_ms,
                );
                self.save_state();
                let srt_opt = self.sub.add_downloaded_track(
                    result_id.clone(),
                    saved_path,
                    language,
                    release.clone(),
                    is_vtt,
                    bytes,
                );
                if let Some(cast) = &self.cast {
                    self.sub.pending_applied = Some((result_id, release));
                    let payload = if self.cast_info.is_local && srt_opt.is_some() {
                        self.sub.render_active_srt_with_offset(0)
                    } else {
                        srt_opt
                    };
                    cast.send(CastCommand::SetSubtitle(payload));
                    if self.cast_info.is_local {
                        cast.send(CastCommand::SetSubDelay(self.sub.offset_ms));
                    }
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
        let session_h = if show_session {
            if self.torrent_is_active { 8u16 } else { 7u16 }
        } else {
            0u16
        };
        let list_bottom = inner.bottom().saturating_sub(session_h);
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
                        list_bottom,
                        &l1,
                        design.style(TextStyle::Danger),
                    );
                    y = y.saturating_add(1);
                    y = put_wrap(
                        buf,
                        inner.x,
                        y,
                        inner.width,
                        list_bottom,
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
                    y = y.saturating_add(2);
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
                        y = y.saturating_add(1);
                    }
                    y = y.saturating_add(2);
                }
                _ => {
                    put(
                        buf,
                        inner.x,
                        y,
                        "No TVs found · ^R rescan",
                        inner.width,
                        design.style(TextStyle::Dim),
                    );
                    y = y.saturating_add(2);
                }
            }
        }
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
                "  ",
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

        // Pinned `This device` (mpv) row under a muted divider.
        if ry + 2 < list_bottom {
            let lx = put(
                buf,
                inner.x,
                ry,
                "─── Local ",
                inner.width,
                design.style(TextStyle::Dim),
            );
            let dash_style = Style::default().fg(design.color(ColorRole::Border));
            for dx in lx..inner.right() {
                if let Some(cell) = buf.cell_mut((dx, ry)) {
                    cell.set_symbol("─");
                    cell.set_style(dash_style);
                }
            }
            ry = ry.saturating_add(1);
            let local_active = selected_id == Some(LOCAL_TARGET_ID);
            if local_active && tv_focused {
                let hi = design.color(ColorRole::Surface);
                for dy in 0..2u16 {
                    for rx in inner.x..inner.right() {
                        if let Some(cell) = buf.cell_mut((rx, ry + dy)) {
                            cell.set_bg(hi);
                        }
                    }
                }
            }
            let bar = if local_active { "▍" } else { " " };
            let bar_col = if local_active && is_casting {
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
                Glyph::Desktop.cell(),
                inner.right().saturating_sub(rx),
                design.style(if local_active {
                    TextStyle::Title
                } else {
                    TextStyle::Dim
                }),
            );
            rx = put(
                buf,
                rx,
                ry,
                "  ",
                inner.right().saturating_sub(rx),
                design.style(TextStyle::Body),
            );
            let badge = if local_active && matches!(self.phase, Phase::Casting { .. }) {
                "● starting"
            } else if local_active && is_casting {
                "● playing"
            } else if local_active {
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
                "This device",
                inner.right().saturating_sub(rx).saturating_sub(bw),
                design.style(if local_active {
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
            let local_sub = if self.mpv_available {
                "mpv · local display"
            } else {
                "mpv missing · ^I install"
            };
            put_trunc(
                buf,
                inner.x + 5,
                ry + 1,
                local_sub,
                inner.width.saturating_sub(5),
                design.style(TextStyle::Dim),
            );
            self.hit_boxes.push((
                Rect {
                    x: inner.x,
                    y: ry,
                    width: inner.width,
                    height: 2,
                },
                4010,
            ));
        }

        if show_session {
            let box_h = if self.torrent_is_active { 7u16 } else { 6u16 };
            let s_area = Rect {
                x: inner.x,
                y: inner.bottom().saturating_sub(box_h),
                width: inner.width,
                height: box_h,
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
            let sec_label = if self.cast_info.is_local {
                if self.torrent_is_active {
                    "loopback · token"
                } else {
                    "no LAN listener"
                }
            } else {
                "token hidden"
            };
            let torrent_val = if self.torrent_health_compact.is_empty() {
                if !self.torrent_infohash_short.is_empty() {
                    self.torrent_infohash_short.as_str()
                } else {
                    "connecting…"
                }
            } else {
                self.torrent_health_compact
                    .strip_prefix(" · ")
                    .unwrap_or(self.torrent_health_compact.as_str())
            };
            let rows: [(&str, &str); 5] = [
                ("Mode     ", self.cast_info.mode_label),
                ("Endpoint ", endpoint_short),
                ("Security ", sec_label),
                ("Subs     ", self.sub.summary_line()),
                ("Torrent  ", torrent_val),
            ];
            let count = if self.torrent_is_active { 5 } else { 4 };
            for (i, (k, v)) in rows.iter().take(count).enumerate() {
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
        if matches!(self.phase, Phase::Source { .. }) {
            let mode = match self.phase {
                Phase::Source { mode } => mode,
                _ => self.source_mode,
            };
            let (upper, lower) = split_source_cards(area);
            self.source_upper_area.set(upper);
            self.source_lower_area.set(lower.unwrap_or_default());
            let upper_focused = self.source_focus == SourceFocus::Input;
            let ui = draw_card_with(
                buf,
                upper,
                design,
                Some("Source"),
                if upper_focused {
                    ColorRole::Accent
                } else {
                    ColorRole::Border
                },
                if upper_focused {
                    design.style(TextStyle::Title)
                } else {
                    design.style(TextStyle::Dim)
                },
            );
            if ui.height > 0 && ui.width > 0 {
                let mut uy = ui.y;
                if pinned_tv {
                    if self.selected_is_local() {
                        uy = self.draw_local_line(buf, ui, uy, design);
                    } else if let Some(tv) = self.tv_context() {
                        uy = self.draw_tv_line(buf, ui, uy, design, tv);
                    }
                }
                self.draw_source_upper(buf, ui, uy, design, mode, lower.is_none());
            }
            if let Some(lower_area) = lower {
                let lower_focused = self.source_focus == SourceFocus::Recents;
                let li = draw_card_with(
                    buf,
                    lower_area,
                    design,
                    Some(&self.recents_card_title),
                    if lower_focused {
                        ColorRole::Accent
                    } else {
                        ColorRole::Border
                    },
                    if lower_focused {
                        design.style(TextStyle::Title)
                    } else {
                        design.style(TextStyle::Dim)
                    },
                );
                if li.height > 0 && li.width > 0 {
                    self.draw_recents_card(buf, li, design, lower_focused);
                }
            }
            return;
        }
        if matches!(self.phase, Phase::Playing) {
            let (upper, lower) = split_playing_cards(area);
            self.playing_upper_area.set(upper);
            self.playing_lower_area.set(lower.unwrap_or_default());
            let upper_focused = self.playing_focus == PlayingFocus::Controls;
            let ui = draw_card_with(
                buf,
                upper,
                design,
                Some("Now playing"),
                if upper_focused {
                    ColorRole::Accent
                } else {
                    ColorRole::Border
                },
                if upper_focused {
                    design.style(TextStyle::Title)
                } else {
                    design.style(TextStyle::Dim)
                },
            );
            if ui.height > 0 && ui.width > 0 {
                let mut uy = ui.y;
                if pinned_tv {
                    if self.active_is_local() {
                        uy = self.draw_local_line(buf, ui, uy, design);
                    } else if let Some(tv) = self.tv_context() {
                        uy = self.draw_tv_line(buf, ui, uy, design, tv);
                    }
                }
                self.draw_playing(buf, ui, uy, design, lower.is_none());
            }
            if let Some(lower_area) = lower {
                let lower_focused = self.playing_focus == PlayingFocus::Subtitles;
                let title = self.sub.cached_card_title.as_str();
                let li = draw_card_with(
                    buf,
                    lower_area,
                    design,
                    Some(title),
                    if lower_focused {
                        ColorRole::Accent
                    } else {
                        ColorRole::Border
                    },
                    if lower_focused {
                        design.style(TextStyle::Title)
                    } else {
                        design.style(TextStyle::Dim)
                    },
                );
                if li.height > 0 && li.width > 0 {
                    self.draw_playing_subtitles(buf, li, design, lower_focused);
                }
            }
            return;
        }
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
            Phase::PickTorrent => "Select video",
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
        {
            if self.active_is_local() {
                y = self.draw_local_line(buf, inner, y, design);
                y = y.saturating_add(1);
            } else if let Some(tv) = self.tv_context() {
                y = self.draw_tv_line(buf, inner, y, design, tv);
                y = y.saturating_add(1);
            }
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
                if self.selected_is_local() {
                    put_trunc(
                        buf,
                        inner.x,
                        y,
                        "This device  (mpv)",
                        inner.width,
                        design.style(TextStyle::Title),
                    );
                    y = y.saturating_add(1);
                    put_trunc(
                        buf,
                        inner.x,
                        y,
                        "Local playback via mpv · native codecs, no transcoding",
                        inner.width,
                        design.style(TextStyle::Dim),
                    );
                    y = y.saturating_add(1);
                    put_trunc(
                        buf,
                        inner.x,
                        y,
                        "Subtitles: live hot-reload from Hayato (no restart). Volume: device controls.",
                        inner.width,
                        design.style(TextStyle::Dim),
                    );
                    y = y.saturating_add(2);
                } else if let Some(tv) = self.selected_device() {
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
            Phase::Source { .. } => {}
            Phase::PickFile => {
                self.draw_pick_file(buf, inner, y, design);
            }
            Phase::PickTorrent => {
                self.draw_pick_torrent(buf, inner, y, design);
            }
            Phase::Casting { step } => {
                self.draw_casting(buf, inner, y, design, step);
            }
            Phase::Playing => {}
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

    fn draw_local_line(&self, buf: &mut Buffer, inner: Rect, y: u16, design: &Design) -> u16 {
        let mut x = put(
            buf,
            inner.x,
            y,
            "Out   ",
            inner.width,
            design.style(TextStyle::Dim),
        );
        x = put(
            buf,
            x,
            y,
            Glyph::Desktop.cell(),
            inner.right().saturating_sub(x),
            design.style(TextStyle::Body),
        );
        x = put(
            buf,
            x,
            y,
            "  ",
            inner.right().saturating_sub(x),
            design.style(TextStyle::Body),
        );
        put_trunc(
            buf,
            x,
            y,
            "This device · mpv",
            inner.right().saturating_sub(x),
            design.style(TextStyle::Title),
        );
        y.saturating_add(1)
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
            "TV    ",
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
            "  ",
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

    fn draw_source_upper(
        &mut self,
        buf: &mut Buffer,
        inner: Rect,
        mut y: u16,
        design: &Design,
        mode: SourceMode,
        inline_recents: bool,
    ) {
        let input_focused = self.source_focus == SourceFocus::Input;
        let x = put(
            buf,
            inner.x,
            y,
            "Mode  ",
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
        y = y.saturating_add(if inner.height >= 9 { 2 } else { 1 });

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
            input_focused,
            input_focused,
            ColorRole::Bg,
            TextStyle::Code,
        );
        y = y.saturating_add(1);
        if y < inner.bottom() {
            let is_local = self.selected_is_local();
            let hint = match mode {
                SourceMode::File if is_local && !self.filtered_recents.is_empty() => {
                    "type, paste or ^O browse · Enter plays · ↓ recents"
                }
                SourceMode::File if is_local => "type, paste or ^O browse · Enter plays · Esc back",
                SourceMode::File if !self.filtered_recents.is_empty() => {
                    "type, paste or ^O browse · Enter casts · ↓ recents"
                }
                SourceMode::File => "type, paste or ^O browse · Enter casts · Esc back",
                SourceMode::Url if is_local => "http(s) only · played directly in mpv",
                SourceMode::Url => "http(s) only · handed straight to the TV",
            };
            put_trunc(
                buf,
                inner.x + 7,
                y,
                hint,
                inner.width.saturating_sub(6),
                design.style(TextStyle::Dim),
            );
            y = y.saturating_add(1);
        }
        if let Some(err) = &self.inline_error
            && y < inner.bottom()
        {
            let text = format!("⚠ {err}");
            put_trunc(
                buf,
                inner.x,
                y,
                &text,
                inner.width,
                design.style(TextStyle::Danger),
            );
            y = y.saturating_add(1);
        }
        if inner.height >= 10 && y < inner.bottom() {
            y = y.saturating_add(1);
        }
        match mode {
            SourceMode::File => {
                let raw_path = self.input.text().trim();
                let room = inner.bottom().saturating_sub(y);
                if !raw_path.is_empty() && inner.width >= 56 && room >= 5 {
                    let parsed = subtitles::parse_media_info(raw_path);
                    let box_h = 5u16.min(room);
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
                        let local_subs = {
                            let mut cache = self.source_sidecar_cache.borrow_mut();
                            if cache.0 != raw_path {
                                let count = if std::path::Path::new(raw_path).is_file() {
                                    subtitles::discover_local(std::path::Path::new(raw_path)).len()
                                } else {
                                    0
                                };
                                cache.0.clear();
                                cache.0.push_str(raw_path);
                                cache.1 = count;
                            }
                            cache.1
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
                } else if !raw_path.is_empty() && room >= 1 {
                    // Compact 1-line summary when split height is tight (80x24).
                    let parsed = subtitles::parse_media_info(raw_path);
                    let mono_st = Style::default()
                        .fg(design.color(ColorRole::Accent))
                        .add_modifier(Modifier::BOLD);
                    let mx = put(buf, inner.x, y, &parsed.monogram, inner.width, mono_st);
                    let mx = put(
                        buf,
                        mx,
                        y,
                        "  ",
                        inner.right().saturating_sub(mx),
                        design.style(TextStyle::Body),
                    );
                    let summary = if parsed.badges.is_empty() {
                        format!("{} · Auto probe on cast", parsed.display_title())
                    } else {
                        format!("{} · {}", parsed.display_title(), parsed.badges.join(" "))
                    };
                    put_trunc(
                        buf,
                        mx,
                        y,
                        &summary,
                        inner.right().saturating_sub(mx),
                        design.style(TextStyle::Dim),
                    );
                } else if inline_recents && room >= 2 {
                    y = y.saturating_add(1);
                    let area = Rect {
                        x: inner.x,
                        y,
                        width: inner.width,
                        height: inner.bottom().saturating_sub(y),
                    };
                    self.recents_area.set(area);
                    self.recents_list.render(
                        area,
                        buf,
                        design,
                        self.source_focus == SourceFocus::Recents,
                    );
                }
            }
            SourceMode::Url => {
                if y >= inner.bottom() {
                    return;
                }
                let raw_url = self.input.text().trim();
                if torrent::is_magnet_uri(raw_url) {
                    let safe = torrent::sanitize_magnet_display(raw_url);
                    let mut x = put(
                        buf,
                        inner.x,
                        y,
                        "● ",
                        inner.width,
                        Style::default().fg(design.color(ColorRole::Accent)),
                    );
                    x = put_trunc(
                        buf,
                        x,
                        y,
                        &safe,
                        inner.right().saturating_sub(x),
                        design.style(TextStyle::Title),
                    );
                    let _ = x;
                    y = y.saturating_add(1);
                    if y < inner.bottom() {
                        put_trunc(
                            buf,
                            inner.x + 2,
                            y,
                            "aria2c (no seeding) · temp data auto-deleted on stop/close",
                            inner.width.saturating_sub(2),
                            design.style(TextStyle::Dim),
                        );
                    }
                    return;
                }
                if self.selected_is_local() {
                    put_trunc(
                        buf,
                        inner.x,
                        y,
                        "● Direct playback in mpv (no LAN proxy needed)",
                        inner.width,
                        design.style(TextStyle::Body),
                    );
                    y = y.saturating_add(1);
                    if y < inner.bottom() {
                        put_trunc(
                            buf,
                            inner.x + 2,
                            y,
                            "streams natively in mpv with full seeking and live subtitles",
                            inner.width.saturating_sub(2),
                            design.style(TextStyle::Dim),
                        );
                    }
                    return;
                }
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
                if y < inner.bottom() {
                    put_trunc(
                        buf,
                        inner.x + 2,
                        y,
                        "relay the URL via local ffmpeg MPEG-TS (seek restarts)",
                        inner.width.saturating_sub(2),
                        design.style(TextStyle::Dim),
                    );
                }
            }
        }
    }

    fn draw_recents_card(&mut self, buf: &mut Buffer, inner: Rect, design: &Design, focused: bool) {
        let mut y = inner.y;
        put_trunc(
            buf,
            inner.x,
            y,
            "History only · Del removes entry (file kept on disk)",
            inner.width,
            design.style(TextStyle::Dim),
        );
        y = y.saturating_add(1);
        let footer_h = u16::from(self.source_notice.is_some() || self.undo_recent.is_some());
        let list_h = inner.bottom().saturating_sub(y).saturating_sub(footer_h);
        let del_col_w = if inner.width >= 32 { 4u16 } else { 0u16 };
        let list_area = Rect {
            x: inner.x,
            y,
            width: inner.width.saturating_sub(del_col_w),
            height: list_h,
        };
        self.recents_area.set(list_area);
        self.recents_list.render(list_area, buf, design, focused);

        // Render clickable inline `[×]` history-removal targets on visible rows.
        if del_col_w > 0 && !self.filtered_recents.is_empty() && list_area.height > 0 {
            let stride = design.row_stride().max(1);
            let selected = self.recents_list.selected_index();
            let mut row_y = list_area.y;
            while row_y + stride <= list_area.bottom() {
                if let Some(pos) = self
                    .recents_list
                    .hit_row(list_area, list_area.x, row_y, design)
                    && let Some(vis_idx) = self.recents_list.visible_index(pos)
                    && vis_idx < 20
                {
                    let is_sel = focused && selected == Some(vis_idx);
                    let del_style = if is_sel {
                        Style::default()
                            .fg(design.color(ColorRole::Danger))
                            .add_modifier(Modifier::BOLD)
                    } else {
                        design.style(TextStyle::Dim)
                    };
                    let del_x = inner.right().saturating_sub(del_col_w);
                    put(buf, del_x, row_y, " [×]", del_col_w, del_style);
                    self.hit_boxes.push((
                        Rect {
                            x: del_x,
                            y: row_y,
                            width: del_col_w,
                            height: stride,
                        },
                        120 + vis_idx,
                    ));
                }
                row_y = row_y.saturating_add(stride);
            }
        }

        if footer_h > 0 {
            let fy = inner.bottom().saturating_sub(1);
            if let Some(msg) = &self.source_notice {
                let st = if self.undo_recent.is_some() {
                    Style::default().fg(design.color(ColorRole::Warn))
                } else {
                    design.style(TextStyle::Dim)
                };
                put_trunc(buf, inner.x, fy, msg, inner.width, st);
                if self.undo_recent.is_some() {
                    self.hit_boxes.push((
                        Rect {
                            x: inner.x,
                            y: fy,
                            width: inner.width,
                            height: 1,
                        },
                        140,
                    ));
                }
            }
        }
    }

    fn draw_pick_torrent(&mut self, buf: &mut Buffer, inner: Rect, mut y: u16, design: &Design) {
        let pack_name = self
            .torrent_pick
            .meta
            .as_ref()
            .map(|m| m.name.as_str())
            .unwrap_or("Torrent");
        let x = put(
            buf,
            inner.x,
            y,
            "Pack   ",
            inner.width,
            design.style(TextStyle::Dim),
        );
        put_trunc(
            buf,
            x,
            y,
            pack_name,
            inner.right().saturating_sub(x),
            design.style(TextStyle::Title),
        );
        y = y.saturating_add(1);
        let filter = self.torrent_pick.list.filter();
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
        } else {
            let hint = if self.torrent_pick.has_samples {
                if self.torrent_pick.show_samples {
                    "type to filter · Enter casts · s hide samples · Esc cancel"
                } else {
                    "type to filter · Enter casts · s show samples · Esc cancel"
                }
            } else {
                "type to filter · Enter casts selected video + bundled subs · Esc cancel"
            };
            put_trunc(
                buf,
                inner.x,
                y,
                hint,
                inner.width,
                design.style(TextStyle::Dim),
            );
            if self.torrent_pick.has_samples {
                self.hit_boxes.push((
                    Rect {
                        x: inner.x,
                        y,
                        width: inner.width,
                        height: 1,
                    },
                    3010,
                ));
            }
        }
        y = y.saturating_add(1);
        put_trunc(
            buf,
            inner.x,
            y,
            "Temp data deleted on stop/close · aria2c stops seeding at 0",
            inner.width,
            design.style(TextStyle::Dim),
        );
        y = y.saturating_add(2);
        let list_area = Rect {
            x: inner.x,
            y,
            width: inner.width,
            height: inner.bottom().saturating_sub(y),
        };
        self.torrent_pick.area.set(list_area);
        self.torrent_pick.list.render(list_area, buf, design, true);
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
                "Probe    ffprobe: ",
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
            CastStep::FetchingMetadata => "aria2c metadata fetch · seeding disabled".to_string(),
            CastStep::Buffering => "aria2c sequential buffer · seeding disabled".to_string(),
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
            "Plan     ",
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
            if self.torrent_is_active {
                let stage = match step {
                    CastStep::FetchingMetadata => 0usize,
                    CastStep::Buffering => 1usize,
                    CastStep::Probing => 2usize,
                    CastStep::Serving | CastStep::Remuxing | CastStep::Transcoding => 3usize,
                    CastStep::Connecting => 4usize,
                };
                let stages: [(&str, &str); 5] = [
                    ("Fetch metadata", "magnet handshake & peer list"),
                    ("Buffer stream", "sequential download (head buffer)"),
                    ("Probe media", "ffprobe codecs & container"),
                    ("Prepare stream", "direct serve or ffmpeg MPEG-TS"),
                    ("Handshake TV", "accept connection prompt if shown (120s)"),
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
            } else {
                let stage = match step {
                    CastStep::Probing => 0usize,
                    CastStep::Serving | CastStep::Remuxing | CastStep::Transcoding => 1usize,
                    CastStep::Connecting => 2usize,
                    CastStep::FetchingMetadata | CastStep::Buffering => 0usize,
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
        }
        match step {
            CastStep::Buffering | CastStep::Remuxing | CastStep::Transcoding
                if self.cast_progress.is_some() =>
            {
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
        } else if self.torrent_is_active && !self.torrent_health_wide.is_empty() {
            put(
                buf,
                inner.x,
                y.saturating_add(1),
                &self.torrent_health_wide,
                inner.width,
                design.style(TextStyle::Dim),
            );
        }
        y = y.saturating_add(2);
        let step_line = match step {
            CastStep::FetchingMetadata if !self.torrent_warning.is_empty() => {
                self.torrent_warning.as_str()
            }
            CastStep::FetchingMetadata => "Temp data deleted on stop/close · seeding disabled",
            CastStep::Buffering => "Temp data deleted on stop/close · seeding disabled",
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

    fn draw_playing(
        &mut self,
        buf: &mut Buffer,
        inner: Rect,
        mut y: u16,
        design: &Design,
        inline_subs: bool,
    ) {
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

        if wide_inner && inner.height >= 10 {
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
            let hx = put(
                buf,
                sx,
                y,
                self.cast_info.mode_label,
                inner.right().saturating_sub(sx),
                design.style(TextStyle::Dim),
            );
            if !self.torrent_health_compact.is_empty() {
                put_trunc(
                    buf,
                    hx,
                    y,
                    self.torrent_health_compact.as_str(),
                    inner.right().saturating_sub(hx),
                    design.style(TextStyle::Dim),
                );
            }
            y = y.saturating_add(if inner.height >= 9 { 2 } else { 1 });
        }

        if wide_inner && !self.torrent_health_wide.is_empty() && y > inner.y {
            let hy = y.saturating_sub(1);
            let lx = put(
                buf,
                inner.x,
                hy,
                "Torrent  ",
                inner.width,
                design.style(TextStyle::Dim),
            );
            put_trunc(
                buf,
                lx,
                hy,
                self.torrent_health_wide.as_str(),
                inner.right().saturating_sub(lx),
                design.style(TextStyle::Dim),
            );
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
                self.seek_bar_area.set(Rect {
                    x: bar_x,
                    y,
                    width: bar_w,
                    height: 1,
                });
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
            let x = put(
                buf,
                x,
                y,
                "  ●",
                inner.right().saturating_sub(x),
                Style::default().fg(design.color(ColorRole::Warn)),
            );
            put(
                buf,
                x,
                y,
                " live",
                inner.right().saturating_sub(x),
                design.style(TextStyle::Dim),
            );
        }
        y = y.saturating_add(if inner.height >= 9 { 2 } else { 1 });

        // Interactive Volume row for DLNA TVs only. On local `mpv`, leave
        // volume to the user's device controls.
        let strip_reserve = u16::from(inner.height > 0);
        if !self.cast_info.is_local && y < inner.bottom().saturating_sub(strip_reserve) {
            let vol_pct = self.transport.volume.unwrap_or(0);
            let mut vx = put(
                buf,
                inner.x,
                y,
                "Volume   ",
                inner.width,
                design.style(TextStyle::Dim),
            );
            let key_st = Style::default()
                .fg(design.color(ColorRole::Accent))
                .add_modifier(Modifier::BOLD);
            let minus_x = vx;
            vx = put(buf, vx, y, "−", inner.right().saturating_sub(vx), key_st);
            self.hit_boxes.push((
                Rect {
                    x: minus_x,
                    y,
                    width: 2,
                    height: 1,
                },
                5004,
            ));
            vx = put(
                buf,
                vx,
                y,
                " ",
                inner.right().saturating_sub(vx),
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
            vx = put(
                buf,
                vx,
                y,
                "  ",
                inner.right().saturating_sub(vx),
                design.style(TextStyle::Dim),
            );
            let plus_x = vx;
            vx = put(buf, vx, y, "+", inner.right().saturating_sub(vx), key_st);
            self.hit_boxes.push((
                Rect {
                    x: plus_x,
                    y,
                    width: 2,
                    height: 1,
                },
                5005,
            ));
            let rem = inner.right().saturating_sub(vx);
            if rem >= 22 {
                vx = put(
                    buf,
                    vx,
                    y,
                    "   [-+] ±5%   ",
                    rem,
                    design.style(TextStyle::Dim),
                );
            } else if rem >= 12 {
                vx = put(buf, vx, y, "   ", rem, design.style(TextStyle::Dim));
            }
            let muted = self.transport.muted == Some(true);
            let mute_label = if muted { "[m] unmute" } else { "[m] mute" };
            let mute_style = if muted {
                Style::default()
                    .fg(design.color(ColorRole::Warn))
                    .add_modifier(Modifier::BOLD)
            } else {
                design.style(TextStyle::Dim)
            };
            let mute_x = vx;
            let mute_end = put_trunc(
                buf,
                vx,
                y,
                mute_label,
                inner.right().saturating_sub(vx),
                mute_style,
            );
            if mute_end > mute_x {
                self.hit_boxes.push((
                    Rect {
                        x: mute_x,
                        y,
                        width: mute_end - mute_x,
                        height: 1,
                    },
                    5006,
                ));
            }
            y = y.saturating_add(if inner.height >= 10 { 2 } else { 1 });
        }

        if inline_subs && y < inner.bottom().saturating_sub(1) {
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
    }

    fn draw_playing_subtitles(
        &mut self,
        buf: &mut Buffer,
        inner: Rect,
        design: &Design,
        focused: bool,
    ) {
        // Zero-allocation draw path: only reads cached strings, ListState, and ActionStrips.
        if inner.width >= 96 && inner.height >= 10 {
            let left_w = ((inner.width as u32 * 52) / 100) as u16;
            let div_x = inner.x + left_w;
            let right_x = div_x + 2;
            let right_w = inner.right().saturating_sub(right_x);
            let div_style = Style::default().fg(design.color(ColorRole::Border));
            for ry in inner.y..inner.bottom() {
                put(buf, div_x, ry, "│", 1, div_style);
            }

            // Left column: track list.
            put_trunc(
                buf,
                inner.x,
                inner.y,
                self.sub.tracks_title(),
                left_w.saturating_sub(1),
                design.style(TextStyle::Title),
            );
            if inner.height >= 2 {
                put_trunc(
                    buf,
                    inner.x,
                    inner.y + 1,
                    "Local sidecars first, then embedded.",
                    left_w.saturating_sub(1),
                    design.style(TextStyle::Dim),
                );
            }
            let list_y = inner.y + if inner.height >= 4 { 3 } else { 2 };
            let tracks_area = Rect {
                x: inner.x,
                y: list_y,
                width: left_w.saturating_sub(1),
                height: inner.bottom().saturating_sub(list_y),
            };
            self.sub.tracks_area.set(tracks_area);
            self.sub
                .track_list
                .render(tracks_area, buf, design, focused);

            // Right column: active cue, timing offset/FPS, online actions, notice.
            let mut ry = inner.y;
            put_trunc(
                buf,
                right_x,
                ry,
                "Active Track",
                right_w,
                design.style(TextStyle::Dim),
            );
            ry = ry.saturating_add(1);
            let (active_text, active_style) = if self.sub.active_index == 0 {
                (
                    "None — pick a track or search [o]",
                    design.style(TextStyle::Dim),
                )
            } else {
                (
                    self.sub.active_label.as_str(),
                    design.style(TextStyle::Title),
                )
            };
            put_trunc(
                buf,
                right_x + 2,
                ry,
                active_text,
                right_w.saturating_sub(2),
                active_style,
            );
            ry = ry.saturating_add(2);
            if ry + 3 <= inner.bottom() {
                let ci = draw_card_with(
                    buf,
                    Rect {
                        x: right_x,
                        y: ry,
                        width: right_w,
                        height: 3,
                    },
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
                        "No cue yet — pick a track or press [o]",
                        ci.width,
                        design.style(TextStyle::Dim),
                    );
                } else {
                    let qx = put(
                        buf,
                        ci.x,
                        ci.y,
                        "“",
                        ci.width,
                        design.style(TextStyle::Title),
                    );
                    let qx = put_trunc(
                        buf,
                        qx,
                        ci.y,
                        cue,
                        ci.right().saturating_sub(qx).saturating_sub(1),
                        design.style(TextStyle::Title),
                    );
                    put(
                        buf,
                        qx,
                        ci.y,
                        "”",
                        ci.right().saturating_sub(qx),
                        design.style(TextStyle::Title),
                    );
                }
                ry = ry.saturating_add(4);
            }
            if ry < inner.bottom() {
                put_trunc(
                    buf,
                    right_x,
                    ry,
                    "Timing Offset & Drift",
                    right_w,
                    design.style(TextStyle::Dim),
                );
                ry = ry.saturating_add(1);
            }
            if ry < inner.bottom() {
                put_trunc(
                    buf,
                    right_x + 2,
                    ry,
                    self.sub.offset_line(),
                    right_w.saturating_sub(2),
                    design.style(TextStyle::Body),
                );
                ry = ry.saturating_add(1);
            }
            if ry < inner.bottom() {
                let sync_area = Rect {
                    x: right_x,
                    y: ry,
                    width: right_w,
                    height: 1,
                };
                self.sub
                    .sync_strip
                    .render_on(sync_area, buf, design, ColorRole::Bg);
                self.sub.sync_strip_area.set(sync_area);
                ry = ry.saturating_add(1);
            }
            if ry < inner.bottom() {
                if self.cast_info.is_local {
                    put_trunc(
                        buf,
                        right_x + 2,
                        ry,
                        "live in mpv · no restart",
                        right_w.saturating_sub(2),
                        Style::default().fg(design.color(ColorRole::Ok)),
                    );
                } else {
                    let px = put(
                        buf,
                        right_x + 2,
                        ry,
                        "re-pushes at ",
                        right_w.saturating_sub(2),
                        design.style(TextStyle::Dim),
                    );
                    put_trunc(
                        buf,
                        px,
                        ry,
                        self.position_label.as_str(),
                        right_x + right_w - px.min(right_x + right_w),
                        design.style(TextStyle::Dim),
                    );
                }
                ry = ry.saturating_add(2);
            }
            if ry < inner.bottom() {
                put_trunc(
                    buf,
                    right_x,
                    ry,
                    "Online Search",
                    right_w,
                    design.style(TextStyle::Dim),
                );
                ry = ry.saturating_add(1);
            }
            if ry < inner.bottom() {
                let act_area = Rect {
                    x: right_x,
                    y: ry,
                    width: right_w,
                    height: 1,
                };
                self.sub
                    .sub_action_strip
                    .render_on(act_area, buf, design, ColorRole::Bg);
                self.sub.sub_action_strip_area.set(act_area);
                ry = ry.saturating_add(2);
            }
            if !self.sub.notice.is_empty() && ry < inner.bottom() {
                let st = if self.sub.is_error {
                    design.style(TextStyle::Danger)
                } else {
                    design.style(TextStyle::Dim)
                };
                put_trunc(buf, right_x, ry, self.sub.notice.as_str(), right_w, st);
            }
            return;
        }

        // Stacked compact layout (80x24, STUDIO_SIZE, or tight resize).
        let mut sy = inner.y;
        let mut ax = put(
            buf,
            inner.x,
            sy,
            "Active   ",
            inner.width,
            design.style(TextStyle::Dim),
        );
        let right_actions_w = if inner.width >= 60 { 38 } else { 0 };
        ax = put_trunc(
            buf,
            ax,
            sy,
            self.sub.active_label.as_str(),
            inner
                .right()
                .saturating_sub(ax)
                .saturating_sub(right_actions_w),
            design.style(TextStyle::Body),
        );
        let _ = ax;
        if right_actions_w > 0 {
            let act_area = Rect {
                x: inner.right().saturating_sub(right_actions_w),
                y: sy,
                width: right_actions_w,
                height: 1,
            };
            self.sub
                .sub_action_strip
                .render_on(act_area, buf, design, ColorRole::Bg);
            self.sub.sub_action_strip_area.set(act_area);
        }
        sy = sy.saturating_add(1);

        if sy < inner.bottom() {
            let cx = put(
                buf,
                inner.x,
                sy,
                "Cue      ",
                inner.width,
                design.style(TextStyle::Dim),
            );
            let cue = self.sub.cue_preview();
            if cue.is_empty() {
                put_trunc(
                    buf,
                    cx,
                    sy,
                    "No active cue text",
                    inner.right().saturating_sub(cx),
                    design.style(TextStyle::Dim),
                );
            } else {
                let qx = put(
                    buf,
                    cx,
                    sy,
                    "“",
                    inner.right().saturating_sub(cx),
                    design.style(TextStyle::Title),
                );
                let qx = put_trunc(
                    buf,
                    qx,
                    sy,
                    cue,
                    inner.right().saturating_sub(qx).saturating_sub(1),
                    design.style(TextStyle::Title),
                );
                put(
                    buf,
                    qx,
                    sy,
                    "”",
                    inner.right().saturating_sub(qx),
                    design.style(TextStyle::Title),
                );
            }
            sy = sy.saturating_add(1);
        }

        // Reserve bottom rows for timing line + sync strip (+ optional notice).
        let show_notice = !self.sub.notice.is_empty() && inner.height >= 9;
        let reserved = if inner.height >= 7 {
            2 + u16::from(show_notice)
        } else {
            u16::from(inner.height >= 4)
        };
        let list_h = inner.bottom().saturating_sub(sy).saturating_sub(reserved);
        if list_h >= 2 {
            let tracks_area = Rect {
                x: inner.x,
                y: sy,
                width: inner.width,
                height: list_h,
            };
            self.sub.tracks_area.set(tracks_area);
            self.sub
                .track_list
                .render(tracks_area, buf, design, focused);
            sy = sy.saturating_add(list_h);
        }

        if inner.height >= 7 && sy < inner.bottom() {
            let ox = put(
                buf,
                inner.x,
                sy,
                "Timing   ",
                inner.width,
                design.style(TextStyle::Dim),
            );
            put_trunc(
                buf,
                ox,
                sy,
                self.sub.offset_line(),
                inner.right().saturating_sub(ox),
                design.style(TextStyle::Body),
            );
            sy = sy.saturating_add(1);
        }
        if sy < inner.bottom() {
            let sync_area = Rect {
                x: inner.x,
                y: sy,
                width: inner.width,
                height: 1,
            };
            self.sub
                .sync_strip
                .render_on(sync_area, buf, design, ColorRole::Bg);
            self.sub.sync_strip_area.set(sync_area);
            sy = sy.saturating_add(1);
        }
        if show_notice && sy < inner.bottom() {
            let st = if self.sub.is_error {
                design.style(TextStyle::Danger)
            } else {
                design.style(TextStyle::Dim)
            };
            put_trunc(buf, inner.x, sy, self.sub.notice.as_str(), inner.width, st);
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
        let x = put(
            buf,
            inner.x,
            y,
            "Source     ",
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
            if self.missing_mpv {
                "Clean      no mpv process running"
            } else if self.torrent_is_active || self.torrent_missing_aria2 {
                if crate::rqbit_client::rqbit_available() && !self.torrent_missing_aria2 {
                    "Clean      hayato-torrent stopped · temp cache deleted"
                } else {
                    "Clean      aria2c stopped · temp cache deleted"
                }
            } else {
                "Clean      TV stop sent · HTTP server closed · no ffmpeg running"
            },
            inner.width,
            design.style(TextStyle::Dim),
        );
        y = y.saturating_add(1);
        if self.torrent_is_active && !self.torrent_health_wide.is_empty() && y < inner.bottom() {
            let tx = put(
                buf,
                inner.x,
                y,
                "Torrent    ",
                inner.width,
                design.style(TextStyle::Dim),
            );
            put_trunc(
                buf,
                tx,
                y,
                &self.torrent_health_wide,
                inner.right().saturating_sub(tx),
                design.style(TextStyle::Body),
            );
            y = y.saturating_add(1);
        }
        if !self.cast_info.reason.is_empty() && y < inner.bottom() {
            let px = put(
                buf,
                inner.x,
                y,
                "Plan       ",
                inner.width,
                design.style(TextStyle::Dim),
            );
            put_trunc(
                buf,
                px,
                y,
                &self.cast_info.reason,
                inner.right().saturating_sub(px),
                design.style(TextStyle::Dim),
            );
            y = y.saturating_add(1);
        }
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
            y = put_wrap(
                buf,
                inner.x,
                y,
                inner.width,
                inner.bottom(),
                suggestion,
                Style::default().fg(design.color(ColorRole::Warn)),
            );
        }
        y = y.saturating_add(1);
        if self.missing_mpv || self.torrent_missing_aria2 {
            let (cmd_lbl, desc) = if self.missing_mpv {
                ("  ^I Install mpv", "open Software hub to install mpv")
            } else {
                ("  ^I Install aria2", "open Software hub to install aria2")
            };
            put(
                buf,
                inner.x,
                y,
                cmd_lbl,
                inner.width,
                Style::default()
                    .fg(design.color(ColorRole::Accent))
                    .add_modifier(Modifier::BOLD),
            );
            put(
                buf,
                inner.x + 28,
                y,
                desc,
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
                4004,
            ));
            y = y.saturating_add(design.row_stride());
        }
        let rows: [(&str, &str, usize); 3] = [
            ("↻ Retry", "retry the same TV and source", 4000),
            ("↩ Change source", "pick another file or URL", 4001),
            ("⏺ Choose another TV", "return to the TV list", 4002),
        ];
        for (idx, (label, hint, id)) in rows.into_iter().enumerate() {
            let selected = idx == self.failed_cursor;
            let prefix = if selected { "▸ " } else { "  " };
            let text = format!("{prefix}{label}");
            put(
                buf,
                inner.x,
                y,
                &text,
                inner.width,
                design.style(if selected {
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

#[cfg(test)]
mod seek_tests {
    use super::*;

    #[test]
    fn seek_target_maps_edges_and_midpoint_accurately() {
        assert_eq!(seek_target_for_col(0, 0, 600), None);
        assert_eq!(seek_target_for_col(20, 0, 0), None);
        assert_eq!(seek_target_for_col(20, 20, 600), None);
        assert_eq!(seek_target_for_col(1, 0, 600), Some(0));
        assert_eq!(seek_target_for_col(21, 0, 600), Some(0));
        assert_eq!(seek_target_for_col(21, 10, 600), Some(300));
        assert_eq!(seek_target_for_col(21, 20, 600), Some(600));
    }

    #[test]
    fn clicking_scrubber_seeks_and_live_stream_ignores_click() {
        let design = Design::solarized();
        let mut s = StreamingScreen::from_fixture(Fixture {
            phase: Phase::Playing,
            devices: vec![],
            selected_tv: Some(LOCAL_TARGET_ID.into()),
            source_mode: SourceMode::File,
            recents: StoredState::default(),
            title: "Test Movie".into(),
            source_text: "/tmp/test.mkv".into(),
            reason: "Direct".into(),
            mode_label: "direct",
            url: "http://127.0.0.1:8000/v".into(),
            transport: TransportSnapshot {
                state: "PLAYING".into(),
                status: "OK".into(),
                position_secs: Some(60),
                duration_secs: Some(600),
                volume: None,
                muted: None,
            },
            error_text: String::new(),
            input_text: String::new(),
            progress: None,
            pointer_mode: false,
        });
        let area = Rect::new(0, 0, 152, 45);
        let mut buf = Buffer::empty(area);
        let mut ctx = BodyCtx {
            area,
            buf: &mut buf,
            design: &design,
        };
        s.draw(&mut ctx);
        let bar = s.seek_bar_area.get();
        assert!(bar.width >= 8, "scrubber bar should be recorded on draw");

        let start_id = s.hit(area, bar.x, bar.y, &design);
        assert_eq!(start_id, Some(SEEK_BAR_HIT_BASE));
        assert_eq!(s.click(start_id), Outcome::Consumed);
        assert_eq!(s.transport.position_secs, Some(0));

        let mid_x = bar.x + (bar.width - 1) / 2;
        let mid_id = s.hit(area, mid_x, bar.y, &design);
        assert_eq!(s.click(mid_id), Outcome::Consumed);
        let pos = s.transport.position_secs.unwrap();
        assert!((290..=310).contains(&pos), "unexpected midpoint pos={pos}");

        let end_id = s.hit(area, bar.right() - 1, bar.y, &design);
        assert_eq!(s.click(end_id), Outcome::Consumed);
        assert_eq!(s.transport.position_secs, Some(600));

        // Clicking above or below the bar does not hit it.
        assert_ne!(
            s.hit(area, mid_x, bar.y + 1, &design)
                .map(|id| id >= SEEK_BAR_HIT_BASE),
            Some(true)
        );

        // Live stream (no duration) clears the scrubber hit area.
        s.transport.duration_secs = None;
        let mut buf2 = Buffer::empty(area);
        let mut ctx2 = BodyCtx {
            area,
            buf: &mut buf2,
            design: &design,
        };
        s.draw(&mut ctx2);
        assert_eq!(s.seek_bar_area.get().width, 0);
        assert_ne!(
            s.hit(area, mid_x, bar.y, &design)
                .map(|id| id >= SEEK_BAR_HIT_BASE),
            Some(true)
        );
    }
}
