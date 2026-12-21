//! Subtitle UI state and dual-density drawing helpers for `StreamingScreen`.
//!
//! Keeps subtitle track selection, live timing sync, online search/download,
//! and the 4-step provider Setup Wizard modular outside `screen.rs`.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use hayato_ui::widgets::{ActionItem, ActionStrip, BRAILLE_SPINNER, Input, put, put_trunc};
use hayato_ui::{ColorRole, Design, Glyph, ListState, Row, TextStyle, draw_card_with};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use crate::store::{StoredState, SubtitleConfig, SubtitleTryStatus};
use crate::subtitles::providers::{self, ProviderQuery};
use crate::subtitles::srt::{self, FpsFix, SubtitleCue};
use crate::subtitles::{self, SubProvider, SubtitleResult, SubtitleTrack, TrackSource};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchFilter {
    #[default]
    All,
    NoHi,
    HideBad,
}

impl SearchFilter {
    pub fn next(self) -> Self {
        match self {
            SearchFilter::All => SearchFilter::NoHi,
            SearchFilter::NoHi => SearchFilter::HideBad,
            SearchFilter::HideBad => SearchFilter::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SearchFilter::All => "All",
            SearchFilter::NoHi => "No HI",
            SearchFilter::HideBad => "Hide bad",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchSort {
    #[default]
    Match,
    Popular,
    Name,
}

impl SearchSort {
    pub fn next(self) -> Self {
        match self {
            SearchSort::Match => SearchSort::Popular,
            SearchSort::Popular => SearchSort::Name,
            SearchSort::Name => SearchSort::Match,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SearchSort::Match => "Match",
            SearchSort::Popular => "Popular",
            SearchSort::Name => "Name",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubReturnTo {
    Playing,
    Source,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubWizardStep {
    Provider,
    Language,
    ApiKey,
    Test,
}

impl SubWizardStep {
    pub fn index(self) -> usize {
        match self {
            SubWizardStep::Provider => 1,
            SubWizardStep::Language => 2,
            SubWizardStep::ApiKey => 3,
            SubWizardStep::Test => 4,
        }
    }

    pub fn next(self) -> Option<Self> {
        match self {
            SubWizardStep::Provider => Some(SubWizardStep::Language),
            SubWizardStep::Language => Some(SubWizardStep::ApiKey),
            SubWizardStep::ApiKey => Some(SubWizardStep::Test),
            SubWizardStep::Test => None,
        }
    }

    pub fn prev(self) -> Option<Self> {
        match self {
            SubWizardStep::Provider => None,
            SubWizardStep::Language => Some(SubWizardStep::Provider),
            SubWizardStep::ApiKey => Some(SubWizardStep::Language),
            SubWizardStep::Test => Some(SubWizardStep::ApiKey),
        }
    }
}

pub enum SubWorkerMsg {
    TracksLoaded {
        movie_path: PathBuf,
        tracks: Vec<SubtitleTrack>,
    },
    Extracted {
        label: String,
        language: String,
        is_vtt: bool,
        bytes: Vec<u8>,
    },
    SearchDone(Result<Vec<SubtitleResult>, String>),
    DownloadDone {
        result_id: String,
        saved_path: PathBuf,
        language: String,
        release: String,
        is_vtt: bool,
        bytes: Vec<u8>,
    },
    TestDone(Result<String, String>),
    Error(String),
}

pub const WIZARD_LANGS: [(&str, &str); 10] = [
    ("en", "English"),
    ("es", "Spanish"),
    ("pt-BR", "Portuguese (BR)"),
    ("pt", "Portuguese"),
    ("fr", "French"),
    ("de", "German"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("zh", "Chinese"),
];

pub struct SubUiState {
    pub movie_path: Option<PathBuf>,
    pub stream_title: Option<String>,
    pub tracks: Vec<SubtitleTrack>,
    pub track_list: ListState,
    pub active_index: usize,
    pub active_label: String,
    pub active_result_id: Option<String>,
    pub active_raw: Option<(bool, Vec<u8>)>,
    pub active_cues: Vec<SubtitleCue>,
    pub cached_cue_text: String,
    pub cached_cue_pos_secs: Option<u64>,
    pub cached_cue_offset_ms: i64,
    pub offset_ms: i64,
    pub fps_fix: FpsFix,
    pub cached_summary: String,
    pub cached_offset_line: String,
    pub cached_card_title: String,
    pub cached_tracks_title: String,
    pub notice: String,
    pub is_error: bool,
    pub busy: bool,
    pub downloading: bool,
    pub pending_applied: Option<(String, String)>,
    pub rxs: Vec<Receiver<SubWorkerMsg>>,

    // Online search state
    pub search_query: Input,
    pub search_focus_input: bool,
    pub results: Vec<SubtitleResult>,
    pub visible_results: Vec<usize>,
    pub search_cursor: usize,
    pub search_scroll: usize,
    pub search_filter: SearchFilter,
    pub search_sort: SearchSort,
    pub result_list: ListState,

    // Setup wizard state
    pub wizard_provider_list: ListState,
    pub wizard_lang_list: ListState,
    pub wizard_provider: SubProvider,
    pub wizard_lang: String,
    pub wizard_key_input: Input,
    pub wizard_test_result: Option<Result<String, String>>,

    // Interactive layout rects
    pub tracks_area: Cell<Rect>,
    pub results_area: Cell<Rect>,
    pub wizard_list_area: Cell<Rect>,
    pub sync_strip: ActionStrip,
    pub sync_strip_area: Cell<Rect>,
    pub sub_action_strip: ActionStrip,
    pub sub_action_strip_area: Cell<Rect>,
    pub footer_strip: ActionStrip,
    pub footer_strip_area: Cell<Rect>,
}

impl Default for SubUiState {
    fn default() -> Self {
        Self::new(&SubtitleConfig::default())
    }
}

impl SubUiState {
    pub fn new(cfg: &SubtitleConfig) -> Self {
        let mut provider_list = ListState::new();
        provider_list.set_rows(
            SubProvider::ALL
                .iter()
                .map(|p| Row::new(p.label()).glyph(Glyph::Globe).detail(p.summary()))
                .collect(),
        );
        let initial_provider = cfg.provider.unwrap_or(SubProvider::SubDl);
        if let Some(pos) = SubProvider::ALL.iter().position(|p| *p == initial_provider) {
            provider_list.select_index(pos);
        }

        let mut lang_list = ListState::new();
        lang_list.set_rows(
            WIZARD_LANGS
                .iter()
                .map(|(code, name)| Row::new(*name).glyph(Glyph::Info).detail(*code))
                .collect(),
        );
        if let Some(pos) = WIZARD_LANGS
            .iter()
            .position(|(c, _)| *c == cfg.default_lang)
        {
            lang_list.select_index(pos);
        }

        let mut key_input = Input::new();
        if let Some(k) = &cfg.api_key {
            key_input.set(k.clone());
        }

        let sync_strip = ActionStrip::new(vec![
            ActionItem::new("off-m2", "{", "-2s"),
            ActionItem::new("off-m05", "[", "-0.5s"),
            ActionItem::new("off-0", "0", "reset"),
            ActionItem::new("off-p05", "]", "+0.5s"),
            ActionItem::new("off-p2", "}", "+2s"),
            ActionItem::new("fps", "f", "fps"),
        ])
        .with_tab_hint(false);
        let sub_action_strip = ActionStrip::new(vec![
            ActionItem::new("search", "o", "search"),
            ActionItem::new("setup", "w", "setup"),
            ActionItem::new("off", "d", "off"),
            ActionItem::new("full", "s", "full"),
        ])
        .with_tab_hint(false);
        let footer_strip = ActionStrip::new(vec![
            ActionItem::new("apply", "Enter", "apply"),
            ActionItem::new("search", "o", "search"),
            ActionItem::new("setup", "w", "setup"),
            ActionItem::new("off", "d", "off"),
            ActionItem::new("back", "Esc", "back"),
        ])
        .with_tab_hint(false);

        let mut state = Self {
            movie_path: None,
            stream_title: None,
            tracks: vec![SubtitleTrack::off()],
            track_list: ListState::new().with_empty("No subtitle tracks found"),
            active_index: 0,
            active_label: "Off".into(),
            active_result_id: None,
            active_raw: None,
            active_cues: Vec::new(),
            cached_cue_text: String::new(),
            cached_cue_pos_secs: None,
            cached_cue_offset_ms: cfg.last_offset_ms,
            offset_ms: cfg.last_offset_ms,
            fps_fix: cfg.fps_fix,
            cached_summary: String::from("Off"),
            cached_offset_line: String::from("Offset +0.0s · FPS: Normal"),
            cached_card_title: String::from("Subtitles · Off"),
            cached_tracks_title: String::from("Tracks · 1"),
            notice: String::new(),
            is_error: false,
            busy: false,
            downloading: false,
            pending_applied: None,
            rxs: Vec::new(),
            search_query: Input::new(),
            search_focus_input: false,
            results: Vec::new(),
            visible_results: Vec::new(),
            search_cursor: 0,
            search_scroll: 0,
            search_filter: SearchFilter::All,
            search_sort: SearchSort::Match,
            result_list: ListState::new().with_empty("Press Enter to search online"),
            wizard_provider_list: provider_list,
            wizard_lang_list: lang_list,
            wizard_provider: initial_provider,
            wizard_lang: if cfg.default_lang.is_empty() {
                "en".into()
            } else {
                cfg.default_lang.clone()
            },
            wizard_key_input: key_input,
            wizard_test_result: None,
            tracks_area: Cell::new(Rect::default()),
            results_area: Cell::new(Rect::default()),
            wizard_list_area: Cell::new(Rect::default()),
            sync_strip,
            sync_strip_area: Cell::new(Rect::default()),
            sub_action_strip,
            sub_action_strip_area: Cell::new(Rect::default()),
            footer_strip,
            footer_strip_area: Cell::new(Rect::default()),
        };
        state.refresh_track_rows();
        state.update_summary();
        state
    }

    pub fn summary_line(&self) -> &str {
        &self.cached_summary
    }

    pub fn card_title(&self) -> &str {
        &self.cached_card_title
    }

    pub fn tracks_title(&self) -> &str {
        &self.cached_tracks_title
    }

    pub fn offset_line(&self) -> &str {
        &self.cached_offset_line
    }

    pub fn cue_preview(&self) -> &str {
        &self.cached_cue_text
    }

    pub fn local_count(&self) -> usize {
        self.tracks.len().saturating_sub(1)
    }

    pub fn movie_key(&self) -> String {
        self.movie_path
            .as_deref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .or_else(|| self.stream_title.clone())
            .unwrap_or_default()
    }

    pub fn rebuild_cues(&mut self) {
        self.active_cues = self
            .render_active_srt()
            .map(|s| srt::parse_cues(&s))
            .unwrap_or_default();
        self.cached_cue_pos_secs = None;
        self.refresh_cue_cache(0);
    }

    /// Update the cached live cue line only when playback second or offset changes
    /// so steady-state `Playing` draws do zero allocations.
    pub fn refresh_cue_cache(&mut self, pos_secs: u64) {
        if self.cached_cue_pos_secs == Some(pos_secs) && self.cached_cue_offset_ms == self.offset_ms
        {
            return;
        }
        self.cached_cue_pos_secs = Some(pos_secs);
        self.cached_cue_offset_ms = self.offset_ms;
        if self.active_cues.is_empty() {
            self.cached_cue_text.clear();
            return;
        }
        let target_ms = (pos_secs as i64) * 1000;
        let next = srt::cue_at_ms(&self.active_cues, target_ms)
            .or_else(|| {
                self.active_cues
                    .iter()
                    .find(|c| c.start_ms >= target_ms)
                    .map(|c| c.text.as_str())
            })
            .unwrap_or("");
        self.cached_cue_text.clear();
        self.cached_cue_text.push_str(next);
    }

    pub fn update_summary(&mut self) {
        let off = srt::format_offset(self.offset_ms);
        self.cached_offset_line = format!("Offset {off} · FPS: {}", self.fps_fix.label());
        self.cached_summary = if self.active_raw.is_none() || self.active_index == 0 {
            if self.tracks.len() > 1 {
                format!("Off ({} local/embedded ready)", self.tracks.len() - 1)
            } else {
                "Off".into()
            }
        } else if self.fps_fix == FpsFix::None {
            format!("{} · sync {off}", self.active_label)
        } else {
            format!(
                "{} · sync {off} · {}",
                self.active_label,
                self.fps_fix.label()
            )
        };
        self.cached_card_title = format!("Subtitles · {}", self.cached_summary);
        self.cached_tracks_title = format!("Tracks · {}", self.tracks.len());
    }

    pub fn reset_for_movie(&mut self, movie_path: Option<PathBuf>) {
        self.movie_path = movie_path.clone();
        self.stream_title = None;
        self.active_index = 0;
        self.active_label = "Off".into();
        self.active_result_id = None;
        self.active_raw = None;
        self.active_cues.clear();
        self.cached_cue_text.clear();
        self.cached_cue_pos_secs = None;
        self.notice.clear();
        self.is_error = false;
        self.results.clear();
        self.visible_results.clear();
        self.search_cursor = 0;
        self.search_scroll = 0;
        self.result_list.set_rows(Vec::new());
        if let Some(p) = &movie_path {
            self.search_query.set(subtitles::query_from_movie(p));
            // Immediate synchronous local sidecar scan (zero network, < 1 ms).
            let mut list = vec![SubtitleTrack::off()];
            list.extend(subtitles::discover_local(p));
            self.tracks = list;
            self.refresh_track_rows();
            self.spawn_embedded_probe(p.clone());
        } else {
            self.tracks = vec![SubtitleTrack::off()];
            self.refresh_track_rows();
        }
    }

    /// Seed subtitle discovery, release-scoring query, and history key for a
    /// magnet/torrent stream without pointing `movie_path` at the ephemeral
    /// cache dir (downloaded subtitles go to `~/.cache/hayato/subtitles/`).
    pub fn reset_for_stream(&mut self, title: &str, bundled_subs: &[PathBuf]) {
        self.movie_path = None;
        self.stream_title = Some(title.to_string());
        self.active_index = 0;
        self.active_label = "Off".into();
        self.active_result_id = None;
        self.active_raw = None;
        self.active_cues.clear();
        self.cached_cue_text.clear();
        self.cached_cue_pos_secs = None;
        self.notice.clear();
        self.is_error = false;
        self.results.clear();
        self.visible_results.clear();
        self.search_cursor = 0;
        self.search_scroll = 0;
        self.result_list.set_rows(Vec::new());
        let query = subtitles::query_from_movie(std::path::Path::new(title));
        self.search_query.set(query);
        let mut list = vec![SubtitleTrack::off()];
        list.extend(subtitles::discover_cached_stream_subs(title));
        list.extend(subtitles::tracks_from_bundled(bundled_subs));
        self.tracks = list;
        self.refresh_track_rows();
        self.update_summary();
    }

    pub fn spawn_embedded_probe(&mut self, movie_path: PathBuf) {
        let (tx, rx) = mpsc::channel();
        self.rxs.push(rx);
        self.busy = true;
        let _ = thread::Builder::new()
            .name("hayato-sub-probe".into())
            .spawn(move || {
                let mut tracks = vec![SubtitleTrack::off()];
                tracks.extend(subtitles::discover_local(&movie_path));
                tracks.extend(subtitles::discover_embedded(&movie_path));
                let _ = tx.send(SubWorkerMsg::TracksLoaded { movie_path, tracks });
            });
    }

    pub fn spawn_extract_embedded(&mut self, movie_path: PathBuf, track: SubtitleTrack) {
        let TrackSource::Embedded { stream_index, .. } = track.source else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.rxs.push(rx);
        self.busy = true;
        self.is_error = false;
        self.notice = format!("Extracting {}…", track.label);
        let label = track.label;
        let language = track.language;
        let _ = thread::Builder::new()
            .name("hayato-sub-extract".into())
            .spawn(
                move || match subtitles::extract_embedded_srt(&movie_path, stream_index) {
                    Ok(bytes) => {
                        let _ = tx.send(SubWorkerMsg::Extracted {
                            label,
                            language,
                            is_vtt: false,
                            bytes,
                        });
                    }
                    Err(err) => {
                        let _ = tx.send(SubWorkerMsg::Error(err));
                    }
                },
            );
    }

    pub fn spawn_search(&mut self, cfg: &SubtitleConfig) {
        let Some(provider) = cfg.provider else {
            self.is_error = true;
            self.notice = "No service configured — press w to run Setup".into();
            return;
        };
        let query = self.search_query.text().trim().to_string();
        if query.is_empty() {
            self.is_error = true;
            self.notice = "Enter a movie title to search".into();
            return;
        }
        let release_ref = self
            .movie_path
            .as_deref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .or(self.stream_title.as_deref())
            .unwrap_or("")
            .to_string();
        let hash = if provider == SubProvider::OpenSubtitles {
            self.movie_path.as_deref().and_then(subtitles::movie_hash)
        } else {
            None
        };
        let q = ProviderQuery {
            provider,
            api_key: cfg.api_key.clone().unwrap_or_default(),
            language: if cfg.default_lang.is_empty() {
                "en".into()
            } else {
                cfg.default_lang.clone()
            },
            query,
            movie_hash: hash,
            release_ref,
        };
        let (tx, rx) = mpsc::channel();
        self.rxs.push(rx);
        self.busy = true;
        self.is_error = false;
        self.notice = format!("Searching {}…", provider.label());
        let _ = thread::Builder::new()
            .name("hayato-sub-search".into())
            .spawn(move || {
                let _ = tx.send(SubWorkerMsg::SearchDone(providers::search(&q)));
            });
    }

    pub fn spawn_download(&mut self, result: SubtitleResult, cfg: &SubtitleConfig) {
        if self.downloading {
            self.is_error = false;
            self.notice = "Download already in progress…".into();
            return;
        }
        let movie_path = self.movie_path.clone();
        let stream_title = self.stream_title.clone();
        let api_key = cfg.api_key.clone().unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        self.rxs.push(rx);
        self.busy = true;
        self.downloading = true;
        self.is_error = false;
        self.notice = format!("Downloading {}…", result.release);
        let _ = thread::Builder::new()
            .name("hayato-sub-dl".into())
            .spawn(
                move || match providers::download(&result, result.provider, &api_key) {
                    Ok((is_vtt, bytes)) => {
                        let saved = if let Some(ref mp) = movie_path {
                            let normalized =
                                srt::normalize_and_shift(&bytes, is_vtt, 0, FpsFix::None);
                            match subtitles::save_sidecar(mp, &result.language, &normalized) {
                                Ok(path) => path,
                                Err(err) => {
                                    let _ = tx.send(SubWorkerMsg::Error(format!(
                                        "Could not save subtitle sidecar: {err}"
                                    )));
                                    return;
                                }
                            }
                        } else if let Some(ref title) = stream_title {
                            let normalized =
                                srt::normalize_and_shift(&bytes, is_vtt, 0, FpsFix::None);
                            match subtitles::save_stream_sidecar(
                                title,
                                &result.language,
                                &normalized,
                            ) {
                                Ok(path) => path,
                                Err(err) => {
                                    let _ = tx.send(SubWorkerMsg::Error(format!(
                                        "Could not save subtitle: {err}"
                                    )));
                                    return;
                                }
                            }
                        } else {
                            PathBuf::from(format!("{}.srt", result.language))
                        };
                        let _ = tx.send(SubWorkerMsg::DownloadDone {
                            result_id: result.id,
                            saved_path: saved,
                            language: result.language,
                            release: result.release,
                            is_vtt,
                            bytes,
                        });
                    }
                    Err(err) => {
                        let _ = tx.send(SubWorkerMsg::Error(err));
                    }
                },
            );
    }

    pub fn spawn_wizard_test(&mut self) {
        let provider = self.wizard_provider;
        let api_key = self.wizard_key_input.text().trim().to_string();
        let lang = self.wizard_lang.clone();
        let (tx, rx) = mpsc::channel();
        self.rxs.push(rx);
        self.busy = true;
        self.wizard_test_result = None;
        let _ = thread::Builder::new()
            .name("hayato-sub-test".into())
            .spawn(move || {
                let res = providers::test_connection(provider, &api_key, &lang);
                let _ = tx.send(SubWorkerMsg::TestDone(res));
            });
    }

    pub fn poll_worker(&mut self) -> Vec<SubWorkerMsg> {
        let mut msgs = Vec::new();
        let mut keep = Vec::with_capacity(self.rxs.len());
        for rx in self.rxs.drain(..) {
            let mut finished = false;
            loop {
                match rx.try_recv() {
                    Ok(msg) => {
                        if matches!(
                            msg,
                            SubWorkerMsg::DownloadDone { .. } | SubWorkerMsg::Error(_)
                        ) {
                            self.downloading = false;
                        }
                        msgs.push(msg);
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        finished = true;
                        break;
                    }
                }
            }
            if !finished {
                keep.push(rx);
            }
        }
        self.rxs = keep;
        self.busy = !self.rxs.is_empty();
        if !self.busy {
            self.downloading = false;
        }
        msgs
    }

    pub fn refresh_track_rows(&mut self) {
        let rows: Vec<Row> = self
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let glyph = match &t.source {
                    TrackSource::Off => Glyph::Stop,
                    TrackSource::Local { .. } | TrackSource::Downloaded { .. } => Glyph::File,
                    TrackSource::Embedded {
                        image_only: true, ..
                    } => Glyph::Warning,
                    TrackSource::Embedded { .. } => Glyph::Info,
                };
                let detail = if i == self.active_index && i > 0 {
                    format!("{} · active", t.detail)
                } else {
                    t.detail.clone()
                };
                Row::new(t.label.clone()).glyph(glyph).detail(detail)
            })
            .collect();
        self.track_list.set_rows(rows);
        self.update_summary();
    }

    pub fn selected_search_result(&self) -> Option<&SubtitleResult> {
        let idx = *self.visible_results.get(self.search_cursor)?;
        self.results.get(idx)
    }

    pub fn move_search_cursor(&mut self, delta: isize, page_items: usize) {
        if self.visible_results.is_empty() {
            self.search_cursor = 0;
            self.search_scroll = 0;
            return;
        }
        let max_idx = self.visible_results.len() - 1;
        let next = (self.search_cursor as isize + delta).clamp(0, max_idx as isize) as usize;
        self.search_cursor = next;
        let vis = page_items.max(1);
        if self.search_cursor < self.search_scroll {
            self.search_scroll = self.search_cursor;
        } else if self.search_cursor >= self.search_scroll + vis {
            self.search_scroll = self.search_cursor + 1 - vis;
        }
    }

    pub fn refresh_search_view(&mut self, store: &StoredState) {
        let movie_key = self.movie_key();
        let mut indices: Vec<usize> = self
            .results
            .iter()
            .enumerate()
            .filter(|(_, r)| match self.search_filter {
                SearchFilter::All => true,
                SearchFilter::NoHi => !r.hearing_impaired,
                SearchFilter::HideBad => {
                    store.subtitle_status(&movie_key, &r.id) != Some(SubtitleTryStatus::OutOfSync)
                }
            })
            .map(|(i, _)| i)
            .collect();

        let status_rank = |status: Option<SubtitleTryStatus>| match status {
            Some(SubtitleTryStatus::Applied) => 0,
            None => 1,
            Some(SubtitleTryStatus::Tried) => 2,
            Some(SubtitleTryStatus::OutOfSync) => 3,
        };
        indices.sort_by(|&a, &b| {
            let ra = &self.results[a];
            let rb = &self.results[b];
            let sa = status_rank(store.subtitle_status(&movie_key, &ra.id));
            let sb = status_rank(store.subtitle_status(&movie_key, &rb.id));
            sa.cmp(&sb).then_with(|| match self.search_sort {
                SearchSort::Match => providers::match_rank(ra.match_label)
                    .cmp(&providers::match_rank(rb.match_label))
                    .then_with(|| rb.downloads.unwrap_or(0).cmp(&ra.downloads.unwrap_or(0))),
                SearchSort::Popular => rb
                    .downloads
                    .unwrap_or(0)
                    .cmp(&ra.downloads.unwrap_or(0))
                    .then_with(|| {
                        providers::match_rank(ra.match_label)
                            .cmp(&providers::match_rank(rb.match_label))
                    }),
                SearchSort::Name => ra.release.cmp(&rb.release),
            })
        });

        self.visible_results = indices;
        if self.visible_results.is_empty() {
            self.search_cursor = 0;
            self.search_scroll = 0;
        } else if self.search_cursor >= self.visible_results.len() {
            self.search_cursor = self.visible_results.len() - 1;
        }
        self.refresh_result_rows();
    }

    pub fn refresh_result_rows(&mut self) {
        let rows: Vec<Row> = self
            .visible_results
            .iter()
            .filter_map(|&i| self.results.get(i))
            .map(|r| {
                Row::new(r.release.clone())
                    .glyph(Glyph::Download)
                    .detail(r.meta_line())
            })
            .collect();
        self.result_list.set_rows(rows);
    }

    /// Build the shifted UTF-8 SRT string for the currently active subtitle.
    pub fn render_active_srt(&self) -> Option<String> {
        self.render_active_srt_with_offset(self.offset_ms)
    }

    pub fn render_active_srt_with_offset(&self, offset_ms: i64) -> Option<String> {
        let (is_vtt, bytes) = self.active_raw.as_ref()?;
        Some(srt::normalize_and_shift(
            bytes,
            *is_vtt,
            offset_ms,
            self.fps_fix,
        ))
    }

    /// Load a local/downloaded subtitle file into `active_raw` and return its shifted SRT.
    pub fn load_local_track(&mut self, index: usize) -> Result<Option<String>, String> {
        let Some(track) = self.tracks.get(index).cloned() else {
            return Ok(None);
        };
        match track.source {
            TrackSource::Off => {
                self.active_index = 0;
                self.active_label = "Off".into();
                self.active_result_id = None;
                self.active_raw = None;
                self.rebuild_cues();
                self.refresh_track_rows();
                self.notice = "Subtitles disabled".into();
                self.is_error = false;
                Ok(None)
            }
            TrackSource::Local { path, is_vtt } => {
                let bytes =
                    std::fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
                self.active_index = index;
                self.active_label = track.label;
                self.active_result_id = None;
                self.active_raw = Some((is_vtt, bytes));
                self.rebuild_cues();
                self.refresh_track_rows();
                self.notice = format!(
                    "Loaded {}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                );
                self.is_error = false;
                Ok(self.render_active_srt())
            }
            TrackSource::Downloaded { path } => {
                let bytes =
                    std::fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
                self.active_index = index;
                self.active_label = track.label;
                self.active_raw = Some((false, bytes));
                self.rebuild_cues();
                self.refresh_track_rows();
                self.notice = "Applied downloaded subtitle".into();
                self.is_error = false;
                Ok(self.render_active_srt())
            }
            TrackSource::Embedded {
                image_only: true, ..
            } => {
                Err("Image-based track (PGS/VOBSUB) requires burn-in transcode (heavy CPU)".into())
            }
            TrackSource::Embedded { .. } => Err("EXTRACT_ASYNC".into()),
        }
    }

    pub fn add_downloaded_track(
        &mut self,
        result_id: String,
        saved_path: PathBuf,
        language: String,
        release: String,
        is_vtt: bool,
        bytes: Vec<u8>,
    ) -> Option<String> {
        let label = format!("{} · {}", subtitles::lang_display(&language), release);
        let idx = self.tracks.len();
        self.tracks.push(SubtitleTrack {
            label: label.clone(),
            language,
            detail: "downloaded".into(),
            source: TrackSource::Downloaded {
                path: saved_path.clone(),
            },
        });
        self.active_index = idx;
        self.active_label = label;
        self.active_result_id = Some(result_id);
        self.active_raw = Some((is_vtt, bytes));
        self.rebuild_cues();
        self.refresh_track_rows();
        self.notice = format!(
            "Saved & applied {}",
            saved_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "subtitle.srt".into())
        );
        self.is_error = false;
        self.render_active_srt()
    }
}

pub fn movie_display_name(path: Option<&Path>, fallback: &str) -> String {
    path.and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| {
            if fallback.is_empty() {
                "stream".into()
            } else {
                fallback.to_string()
            }
        })
}

pub fn format_volume_bar(percent: u32, width: usize) -> String {
    let filled = ((percent.min(100) as usize * width) + 50) / 100;
    let mut s = String::with_capacity(width * 3);
    for i in 0..width {
        s.push(if i < filled { '█' } else { '░' });
    }
    s
}

pub fn format_redacted_endpoint(url: &str) -> String {
    let stripped = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .unwrap_or(url);
    let host_port = stripped.split('/').next().unwrap_or(stripped);
    format!("{host_port} · token hidden")
}

#[allow(clippy::too_many_arguments)]
pub fn draw_subtitles_panel(
    sub: &mut SubUiState,
    cfg: &SubtitleConfig,
    movie_title: &str,
    pos_label: &str,
    spinner: usize,
    buf: &mut Buffer,
    area: Rect,
    design: &Design,
) {
    sub.tracks_area.set(Rect::default());
    sub.sync_strip_area.set(Rect::default());
    sub.footer_strip_area.set(Rect::default());

    let wide = area.width >= 96;
    if wide {
        let left_w = ((area.width as u32 * 52) / 100) as u16;
        let gap = 1u16;
        let left = Rect {
            x: area.x,
            y: area.y,
            width: left_w,
            height: area.height,
        };
        let right = Rect {
            x: area.x + left_w + gap,
            y: area.y,
            width: area.width.saturating_sub(left_w + gap),
            height: area.height,
        };
        let lt = format!("Tracks · {movie_title}");
        let li = draw_card_with(
            buf,
            left,
            design,
            Some(&lt),
            ColorRole::Accent,
            design.style(TextStyle::Title),
        );
        put_trunc(
            buf,
            li.x,
            li.y,
            "Local sidecars first, then embedded tracks.",
            li.width,
            design.style(TextStyle::Dim),
        );
        let list_area = Rect {
            x: li.x,
            y: li.y.saturating_add(2),
            width: li.width,
            height: li.bottom().saturating_sub(li.y.saturating_add(2)),
        };
        sub.tracks_area.set(list_area);
        sub.track_list.render(list_area, buf, design, true);

        let ri = draw_card_with(
            buf,
            right,
            design,
            Some("Sync & Online"),
            ColorRole::Border,
            design.style(TextStyle::Dim),
        );
        draw_sync_and_online(sub, cfg, pos_label, spinner, buf, ri, design);
    } else {
        let title = format!("Subtitles · {movie_title}");
        let inner = draw_card_with(
            buf,
            area,
            design,
            Some(&title),
            ColorRole::Accent,
            design.style(TextStyle::Title),
        );
        let mut y = inner.y;
        let service_line = match cfg.provider {
            Some(p) if cfg.is_configured() => {
                format!("{} ({}) · ready", p.label(), cfg.default_lang)
            }
            Some(p) => format!("{} · needs API key", p.label()),
            None => "Not configured · press w".into(),
        };
        let x = put(
            buf,
            inner.x,
            y,
            "Active   ",
            inner.width,
            design.style(TextStyle::Dim),
        );
        put_trunc(
            buf,
            x,
            y,
            sub.summary_line(),
            inner.right().saturating_sub(x),
            design.style(TextStyle::Title),
        );
        y = y.saturating_add(1);
        let x = put(
            buf,
            inner.x,
            y,
            "Service  ",
            inner.width,
            design.style(TextStyle::Dim),
        );
        put_trunc(
            buf,
            x,
            y,
            &service_line,
            inner.right().saturating_sub(x),
            design.style(TextStyle::Body),
        );
        y = y.saturating_add(2);

        let list_h = inner.bottom().saturating_sub(y).saturating_sub(6).max(3);
        let list_area = Rect {
            x: inner.x,
            y,
            width: inner.width,
            height: list_h,
        };
        sub.tracks_area.set(list_area);
        sub.track_list.render(list_area, buf, design, true);
        y = y.saturating_add(list_h).saturating_add(1);

        if y < inner.bottom() {
            let sync_line = format!(
                "Sync  {}   FPS: {}",
                srt::format_offset(sub.offset_ms),
                sub.fps_fix.label(),
            );
            let _ = pos_label;
            put_trunc(
                buf,
                inner.x,
                y,
                &sync_line,
                inner.width,
                design.style(TextStyle::Body),
            );
            y = y.saturating_add(1);
        }
        if y < inner.bottom() {
            let sync_area = Rect {
                x: inner.x,
                y,
                width: inner.width,
                height: 1,
            };
            sub.sync_strip
                .render_on(sync_area, buf, design, ColorRole::Bg);
            sub.sync_strip_area.set(sync_area);
            y = y.saturating_add(1);
        }
        if !sub.notice.is_empty() && y < inner.bottom() {
            let st = if sub.is_error {
                TextStyle::Danger
            } else {
                TextStyle::Dim
            };
            let msg = if sub.busy {
                format!(
                    "{} {}",
                    BRAILLE_SPINNER[spinner % BRAILLE_SPINNER.len()],
                    sub.notice
                )
            } else {
                sub.notice.clone()
            };
            put_trunc(buf, inner.x, y, &msg, inner.width, design.style(st));
        }
        if inner.height > 0 && inner.width >= 54 {
            let f_area = Rect {
                x: inner.x,
                y: inner.bottom().saturating_sub(1),
                width: inner.width,
                height: 1,
            };
            sub.footer_strip
                .render_on(f_area, buf, design, ColorRole::Bg);
            sub.footer_strip_area.set(f_area);
        }
    }
}

fn draw_sync_and_online(
    sub: &mut SubUiState,
    cfg: &SubtitleConfig,
    pos_label: &str,
    spinner: usize,
    buf: &mut Buffer,
    inner: Rect,
    design: &Design,
) {
    let mut y = inner.y;
    put(
        buf,
        inner.x,
        y,
        "Active Track",
        inner.width,
        design.style(TextStyle::Title),
    );
    y = y.saturating_add(1);
    put_trunc(
        buf,
        inner.x + 2,
        y,
        &sub.active_label,
        inner.width.saturating_sub(2),
        design.style(TextStyle::Body),
    );
    y = y.saturating_add(1);
    let cue_hint = if !sub.cached_cue_text.is_empty() {
        format!("“{}”", sub.cached_cue_text)
    } else if sub.active_index > 0 {
        "Cue preview updates as playback advances".into()
    } else {
        "Select a local, embedded, or online track".into()
    };
    put_trunc(
        buf,
        inner.x + 2,
        y,
        &cue_hint,
        inner.width.saturating_sub(2),
        design.style(TextStyle::Dim),
    );
    y = y.saturating_add(2);

    put(
        buf,
        inner.x,
        y,
        "Timing Offset & Drift",
        inner.width,
        design.style(TextStyle::Title),
    );
    y = y.saturating_add(1);
    let info = format!(
        "Offset: {}    FPS: {}",
        srt::format_offset(sub.offset_ms),
        sub.fps_fix.label()
    );
    put_trunc(
        buf,
        inner.x + 2,
        y,
        &info,
        inner.width.saturating_sub(2),
        design.style(TextStyle::Body),
    );
    y = y.saturating_add(1);
    let sync_area = Rect {
        x: inner.x,
        y,
        width: inner.width,
        height: 1,
    };
    sub.sync_strip
        .render_on(sync_area, buf, design, ColorRole::Bg);
    sub.sync_strip_area.set(sync_area);
    y = y.saturating_add(2);

    let note = format!(
        "Changes re-push live at {}.",
        if pos_label.is_empty() {
            "current time"
        } else {
            pos_label
        }
    );
    put_trunc(
        buf,
        inner.x,
        y,
        &note,
        inner.width,
        design.style(TextStyle::Dim),
    );
    y = y.saturating_add(2);

    put(
        buf,
        inner.x,
        y,
        "Online Search",
        inner.width,
        design.style(TextStyle::Title),
    );
    y = y.saturating_add(1);
    let svc = match cfg.provider {
        Some(p) if cfg.is_configured() => format!(
            "Service: {} · lang: {} · ready",
            p.label(),
            cfg.default_lang
        ),
        Some(p) => format!("Service: {} · missing API key (press w)", p.label()),
        None => "No online service configured yet (press w)".into(),
    };
    put_trunc(
        buf,
        inner.x + 2,
        y,
        &svc,
        inner.width.saturating_sub(2),
        design.style(TextStyle::Body),
    );
    y = y.saturating_add(2);

    if !sub.notice.is_empty() {
        let st = if sub.is_error {
            TextStyle::Danger
        } else {
            TextStyle::Body
        };
        let msg = if sub.busy {
            format!(
                "{} {}",
                BRAILLE_SPINNER[spinner % BRAILLE_SPINNER.len()],
                sub.notice
            )
        } else {
            sub.notice.clone()
        };
        put_trunc(buf, inner.x, y, &msg, inner.width, design.style(st));
    }

    if inner.height > 0 {
        let f_area = Rect {
            x: inner.x,
            y: inner.bottom().saturating_sub(1),
            width: inner.width,
            height: 1,
        };
        sub.footer_strip
            .render_on(f_area, buf, design, ColorRole::Bg);
        sub.footer_strip_area.set(f_area);
    }
}

pub fn draw_subtitle_search(
    sub: &mut SubUiState,
    store: &StoredState,
    spinner: usize,
    buf: &mut Buffer,
    area: Rect,
    design: &Design,
) {
    let cfg = &store.subtitles;
    let provider_name = cfg
        .provider
        .map(SubProvider::label)
        .unwrap_or("Unconfigured");
    let wide = area.width >= 94;
    let (list_card, detail_card) = if wide {
        let lw = ((area.width as u32 * 62) / 100) as u16;
        let left = Rect {
            x: area.x,
            y: area.y,
            width: lw,
            height: area.height,
        };
        let right = Rect {
            x: area.x + lw + 1,
            y: area.y,
            width: area.width.saturating_sub(lw + 1),
            height: area.height,
        };
        (left, Some(right))
    } else {
        (area, None)
    };

    let title = format!("Search Online · {provider_name} ({})", cfg.default_lang);
    let inner = draw_card_with(
        buf,
        list_card,
        design,
        Some(&title),
        ColorRole::Accent,
        design.style(TextStyle::Title),
    );
    let mut y = inner.y;
    let x = put(
        buf,
        inner.x,
        y,
        "Query  ",
        inner.width,
        design.style(TextStyle::Dim),
    );
    let field = Rect {
        x,
        y,
        width: inner.right().saturating_sub(x),
        height: 1,
    };
    sub.search_query.render_field(
        field,
        buf,
        design,
        "Movie title and year…",
        sub.search_focus_input,
        true,
        ColorRole::Bg,
        TextStyle::Code,
    );
    y = y.saturating_add(1);
    let filter_bar = format!(
        "Filter: [f] {}   ·   Sort: [s] {}   ·   {} shown / {} total",
        sub.search_filter.label(),
        sub.search_sort.label(),
        sub.visible_results.len(),
        sub.results.len()
    );
    put_trunc(
        buf,
        inner.x,
        y,
        &filter_bar,
        inner.width,
        design.style(TextStyle::Dim),
    );
    y = y.saturating_add(2);

    let list_h = inner.bottom().saturating_sub(y).saturating_sub(2).max(2);
    let list_area = Rect {
        x: inner.x,
        y,
        width: inner.width,
        height: list_h,
    };
    sub.results_area.set(list_area);

    let movie_key = sub.movie_key();
    let stride = 2usize;
    let page_items = (list_h as usize / stride).max(1);
    if sub.search_cursor < sub.search_scroll {
        sub.search_scroll = sub.search_cursor;
    } else if sub.search_cursor >= sub.search_scroll + page_items {
        sub.search_scroll = sub.search_cursor + 1 - page_items;
    }

    if sub.visible_results.is_empty() {
        let empty_msg = if sub.busy {
            format!(
                "{} {}",
                BRAILLE_SPINNER[spinner % BRAILLE_SPINNER.len()],
                sub.notice
            )
        } else if sub.results.is_empty() {
            "Press Enter to search online (Tab edits query).".into()
        } else {
            "No results match the current filter (press f to show all).".into()
        };
        put_trunc(
            buf,
            list_area.x,
            list_area.y,
            &empty_msg,
            list_area.width,
            design.style(TextStyle::Dim),
        );
    } else {
        for slot in 0..page_items {
            let vis_idx = sub.search_scroll + slot;
            let Some(&res_idx) = sub.visible_results.get(vis_idx) else {
                break;
            };
            let Some(res) = sub.results.get(res_idx) else {
                continue;
            };
            let row_y = list_area.y + (slot * stride) as u16;
            if row_y + 1 >= list_area.bottom() {
                break;
            }
            let selected = vis_idx == sub.search_cursor && !sub.search_focus_input;
            let status = store.subtitle_status(&movie_key, &res.id);
            let is_bad = status == Some(SubtitleTryStatus::OutOfSync);

            if selected {
                let hi_bg = design.color(ColorRole::Surface);
                for dy in 0..2u16 {
                    for rx in list_area.x..list_area.right() {
                        if let Some(cell) = buf.cell_mut((rx, row_y + dy)) {
                            cell.set_bg(hi_bg);
                        }
                    }
                }
            }

            let (prefix, badge, badge_role) = match status {
                Some(SubtitleTryStatus::Applied) => ("✓", "USED", ColorRole::Ok),
                Some(SubtitleTryStatus::Tried) => ("◔", "TRIED", ColorRole::Warn),
                Some(SubtitleTryStatus::OutOfSync) => ("✕", "BAD", ColorRole::Danger),
                None => match res.match_label {
                    "hash match" => ("★", "HASH", ColorRole::Ok),
                    "exact match" => ("●", "EXACT", ColorRole::Accent),
                    "high match" => ("◆", "HIGH", ColorRole::Accent),
                    _ => ("↓", "", ColorRole::Muted),
                },
            };

            let marker_col = if selected {
                Style::default()
                    .fg(design.color(ColorRole::Accent))
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(design.color(badge_role))
            };
            let bar = if selected { "▍" } else { " " };
            let mut rx = put(buf, list_area.x, row_y, bar, list_area.width, marker_col);
            rx = put(
                buf,
                rx,
                row_y,
                " ",
                list_area.right().saturating_sub(rx),
                design.style(TextStyle::Body),
            );
            rx = put(
                buf,
                rx,
                row_y,
                prefix,
                list_area.right().saturating_sub(rx),
                Style::default().fg(design.color(badge_role)),
            );
            rx = put(
                buf,
                rx,
                row_y,
                " ",
                list_area.right().saturating_sub(rx),
                design.style(TextStyle::Body),
            );

            let badge_w = if badge.is_empty() {
                0
            } else {
                badge.len() as u16 + 2
            };
            let rel_style = if is_bad {
                design.style(TextStyle::Dim)
            } else if selected {
                design.style(TextStyle::Title).add_modifier(Modifier::BOLD)
            } else {
                design.style(TextStyle::Body)
            };
            put_trunc(
                buf,
                rx,
                row_y,
                &res.release,
                list_area
                    .right()
                    .saturating_sub(rx)
                    .saturating_sub(if badge_w > 0 { badge_w + 1 } else { 0 }),
                rel_style,
            );
            if !badge.is_empty() && list_area.width > badge_w + 10 {
                let bx = list_area.right().saturating_sub(badge_w);
                put(
                    buf,
                    bx,
                    row_y,
                    &format!("[{badge}]"),
                    badge_w,
                    Style::default()
                        .fg(design.color(badge_role))
                        .add_modifier(if is_bad {
                            Modifier::empty()
                        } else {
                            Modifier::BOLD
                        }),
                );
            }

            let meta = res.meta_line();
            put_trunc(
                buf,
                list_area.x + 4,
                row_y + 1,
                &meta,
                list_area.width.saturating_sub(4),
                design.style(TextStyle::Dim),
            );
        }
    }

    let status_y = inner.bottom().saturating_sub(1);
    let status = if sub.busy {
        format!(
            "{} {}",
            BRAILLE_SPINNER[spinner % BRAILLE_SPINNER.len()],
            sub.notice
        )
    } else if !sub.notice.is_empty() {
        sub.notice.clone()
    } else {
        "Saves as <title>.<lang>.srt · [b] flags bad sync".into()
    };
    if status_y >= y {
        let st = if sub.is_error {
            TextStyle::Danger
        } else {
            TextStyle::Dim
        };
        put_trunc(
            buf,
            inner.x,
            status_y,
            &status,
            inner.width,
            design.style(st),
        );
    }

    if let Some(d_area) = detail_card {
        draw_search_detail_card(sub, store, &movie_key, buf, d_area, design);
    }
}

fn draw_search_detail_card(
    sub: &SubUiState,
    store: &StoredState,
    movie_key: &str,
    buf: &mut Buffer,
    area: Rect,
    design: &Design,
) {
    let di = draw_card_with(
        buf,
        area,
        design,
        Some("Release details"),
        ColorRole::Border,
        design.style(TextStyle::Dim),
    );
    let Some(res) = sub.selected_search_result() else {
        put_trunc(
            buf,
            di.x,
            di.y,
            "Select a subtitle result to inspect release details.",
            di.width,
            design.style(TextStyle::Dim),
        );
        return;
    };
    let mut y = di.y;
    for chunk in hayato_ui::wrap_lines(&res.release, (di.width as usize).max(12), 3) {
        if y >= di.bottom() {
            break;
        }
        put_trunc(
            buf,
            di.x,
            y,
            &chunk,
            di.width,
            design.style(TextStyle::Title),
        );
        y = y.saturating_add(1);
    }
    y = y.saturating_add(1);

    if !movie_key.is_empty() && y < di.bottom() {
        put_trunc(
            buf,
            di.x,
            y,
            &format!("Movie    {movie_key}"),
            di.width,
            design.style(TextStyle::Dim),
        );
        y = y.saturating_add(1);
    }
    if !res.matched_tags.is_empty() && y < di.bottom() {
        let tags = res
            .matched_tags
            .iter()
            .map(|t| format!("[{t} ✓]"))
            .collect::<Vec<_>>()
            .join(" ");
        put_trunc(
            buf,
            di.x,
            y,
            &format!("Tags     {tags}"),
            di.width,
            Style::default().fg(design.color(ColorRole::Ok)),
        );
        y = y.saturating_add(2);
    } else if y < di.bottom() {
        y = y.saturating_add(1);
    }

    let origin = if !res.source_site.is_empty() {
        format!("{} ({})", res.provider.label(), res.source_site)
    } else if !res.uploader.is_empty() {
        format!("{} · {}", res.provider.label(), res.uploader)
    } else {
        res.provider.label().to_string()
    };
    let hi = if res.hearing_impaired {
        "Yes (HI / SDH)"
    } else {
        "No (dialogue)"
    };
    let dl = res
        .downloads
        .map(subtitles::format_downloads)
        .unwrap_or_else(|| "—".into());
    let rows: [(&str, String); 6] = [
        ("Match", res.match_label.to_string()),
        (
            "Format",
            format!(
                "{} · {}",
                res.format.to_ascii_uppercase(),
                if res.encoding.is_empty() {
                    "UTF-8/auto"
                } else {
                    &res.encoding
                }
            ),
        ),
        ("HI / SDH", hi.to_string()),
        (
            "FPS",
            if res.fps.is_empty() {
                "unspecified".into()
            } else {
                res.fps.clone()
            },
        ),
        ("Popular", dl),
        ("Source", origin),
    ];
    for (k, v) in rows {
        if y >= di.bottom().saturating_sub(4) {
            break;
        }
        let kx = put(
            buf,
            di.x,
            y,
            &format!("{k:<9}"),
            di.width,
            design.style(TextStyle::Dim),
        );
        put_trunc(
            buf,
            kx,
            y,
            &v,
            di.right().saturating_sub(kx),
            design.style(TextStyle::Body),
        );
        y = y.saturating_add(1);
    }

    if y + 1 < di.bottom() {
        y = y.saturating_add(1);
        let (st_text, st_role) = match store.subtitle_entry(movie_key, &res.id) {
            Some(e) if e.status == SubtitleTryStatus::Applied => (
                format!(
                    "Status   ✓ Currently used (offset {})",
                    srt::format_offset(e.offset_ms)
                ),
                ColorRole::Ok,
            ),
            Some(e) if e.status == SubtitleTryStatus::OutOfSync => (
                "Status   ✕ Marked out-of-sync ([b] clears)".into(),
                ColorRole::Danger,
            ),
            Some(_) => (
                "Status   ◔ Tried before on this movie".into(),
                ColorRole::Warn,
            ),
            None => ("Status   Not tried yet".into(), ColorRole::Muted),
        };
        put_trunc(
            buf,
            di.x,
            y,
            &st_text,
            di.width,
            Style::default().fg(design.color(st_role)),
        );
    }

    if di.height >= 4 {
        let foot_y = di.bottom().saturating_sub(2);
        put_trunc(
            buf,
            di.x,
            foot_y,
            "[Enter] apply   [b] toggle bad",
            di.width,
            design.style(TextStyle::Dim),
        );
        put_trunc(
            buf,
            di.x,
            foot_y + 1,
            "[f] filter  [s] sort  [Tab] query",
            di.width,
            design.style(TextStyle::Dim),
        );
    }
}

pub fn draw_subtitle_wizard(
    sub: &mut SubUiState,
    step: SubWizardStep,
    spinner: usize,
    buf: &mut Buffer,
    area: Rect,
    design: &Design,
) {
    sub.wizard_list_area.set(Rect::default());
    let inner = draw_card_with(
        buf,
        area,
        design,
        Some("Subtitle Service Setup"),
        ColorRole::Accent,
        design.style(TextStyle::Title),
    );
    let mut y = inner.y;
    let labels = ["Service", "Language", "API Key", "Test"];
    let mut x = inner.x;
    for (i, label) in labels.iter().enumerate() {
        let active = i + 1 == step.index();
        let done = i + 1 < step.index();
        let dot = if active {
            "●"
        } else if done {
            "✓"
        } else {
            "○"
        };
        let st = if active {
            Style::default()
                .fg(design.color(ColorRole::Accent))
                .add_modifier(Modifier::BOLD)
        } else if done {
            Style::default().fg(design.color(ColorRole::Ok))
        } else {
            design.style(TextStyle::Dim)
        };
        x = put(
            buf,
            x,
            y,
            &format!("{dot} {label}"),
            inner.right().saturating_sub(x),
            st,
        );
        if i + 1 < labels.len() {
            x = put(
                buf,
                x,
                y,
                " ── ",
                inner.right().saturating_sub(x),
                design.style(TextStyle::Dim),
            );
        }
    }
    y = y.saturating_add(2);

    match step {
        SubWizardStep::Provider => {
            put_trunc(
                buf,
                inner.x,
                y,
                "Choose an online provider (local files always work without setup):",
                inner.width,
                design.style(TextStyle::Body),
            );
            y = y.saturating_add(2);
            let list_area = Rect {
                x: inner.x,
                y,
                width: inner.width,
                height: 8.min(inner.bottom().saturating_sub(y).saturating_sub(2)),
            };
            sub.wizard_list_area.set(list_area);
            sub.wizard_provider_list
                .render(list_area, buf, design, true);
            y = y.saturating_add(list_area.height).saturating_add(1);
            put_trunc(
                buf,
                inner.x,
                y,
                "Keys saved in ~/.local/state/hayato/streaming.json (0600, never logged).",
                inner.width,
                design.style(TextStyle::Dim),
            );
        }
        SubWizardStep::Language => {
            put_trunc(
                buf,
                inner.x,
                y,
                "Default subtitle language:",
                inner.width,
                design.style(TextStyle::Body),
            );
            y = y.saturating_add(2);
            let list_area = Rect {
                x: inner.x,
                y,
                width: inner.width,
                height: inner.bottom().saturating_sub(y).saturating_sub(1),
            };
            sub.wizard_list_area.set(list_area);
            sub.wizard_lang_list.render(list_area, buf, design, true);
        }
        SubWizardStep::ApiKey => {
            let need = if sub.wizard_provider.requires_key() {
                "required"
            } else {
                "optional — press Enter to skip"
            };
            put_trunc(
                buf,
                inner.x,
                y,
                &format!("{} API key ({need}):", sub.wizard_provider.label()),
                inner.width,
                design.style(TextStyle::Body),
            );
            y = y.saturating_add(2);
            let field = Rect {
                x: inner.x,
                y,
                width: inner.width.min(64),
                height: 1,
            };
            // Render masked bullets so keys aren't shoulder-surfed.
            let raw_len = sub.wizard_key_input.text().chars().count();
            let mut masked = Input::new();
            if raw_len > 0 {
                masked.set("•".repeat(raw_len));
            }
            masked.render_field(
                field,
                buf,
                design,
                "Paste API key (masked)…",
                true,
                true,
                ColorRole::Bg,
                TextStyle::Code,
            );
            y = y.saturating_add(2);
            put_trunc(
                buf,
                inner.x,
                y,
                "Stored with 0600 permissions; sent via curl stdin, never argv or TV URLs.",
                inner.width,
                design.style(TextStyle::Dim),
            );
        }
        SubWizardStep::Test => {
            let summary = format!(
                "Provider: {}   ·   Language: {}   ·   Key: {}",
                sub.wizard_provider.label(),
                sub.wizard_lang,
                if sub.wizard_key_input.text().trim().is_empty() {
                    "none"
                } else {
                    "entered"
                }
            );
            put_trunc(
                buf,
                inner.x,
                y,
                &summary,
                inner.width,
                design.style(TextStyle::Body),
            );
            y = y.saturating_add(2);
            if sub.busy {
                let line = format!(
                    "{} Testing connection to {}…",
                    BRAILLE_SPINNER[spinner % BRAILLE_SPINNER.len()],
                    sub.wizard_provider.label()
                );
                put_trunc(
                    buf,
                    inner.x,
                    y,
                    &line,
                    inner.width,
                    design.style(TextStyle::Title),
                );
            } else {
                match &sub.wizard_test_result {
                    Some(Ok(msg)) => {
                        put_trunc(
                            buf,
                            inner.x,
                            y,
                            &format!("✓ {msg}"),
                            inner.width,
                            Style::default()
                                .fg(design.color(ColorRole::Ok))
                                .add_modifier(Modifier::BOLD),
                        );
                        put_trunc(
                            buf,
                            inner.x,
                            y.saturating_add(2),
                            "Press Enter to save and return.",
                            inner.width,
                            design.style(TextStyle::Dim),
                        );
                    }
                    Some(Err(err)) => {
                        put_trunc(
                            buf,
                            inner.x,
                            y,
                            &format!("⚠ {err}"),
                            inner.width,
                            design.style(TextStyle::Danger),
                        );
                        put_trunc(
                            buf,
                            inner.x,
                            y.saturating_add(2),
                            "Enter saves anyway · t retries test · Left edits key.",
                            inner.width,
                            design.style(TextStyle::Dim),
                        );
                    }
                    None => {
                        put_trunc(
                            buf,
                            inner.x,
                            y,
                            "Press t to test now, or Enter to save.",
                            inner.width,
                            design.style(TextStyle::Dim),
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_result(
        id: &str,
        release: &str,
        hi: bool,
        downloads: Option<u64>,
        match_label: &'static str,
    ) -> SubtitleResult {
        SubtitleResult {
            id: id.into(),
            release: release.into(),
            language: "es".into(),
            provider: SubProvider::Wyzie,
            source_site: "charlie".into(),
            format: "srt".into(),
            encoding: "UTF-8".into(),
            hearing_impaired: hi,
            forced: false,
            fps: "23.976".into(),
            downloads,
            uploader: String::new(),
            match_label,
            matched_tags: vec![],
            download_url: format!("https://sub.wyzie.io/c/{id}"),
            file_id: None,
        }
    }

    #[test]
    fn filter_sort_and_cursor_clamp_handle_empty_and_bad_results() {
        let mut store = StoredState::default();
        let mut sub = SubUiState::new(&store.subtitles);
        sub.movie_path = Some(PathBuf::from("/tmp/movie.mkv"));
        // Cursor clamping on empty list must never panic.
        sub.move_search_cursor(5, 4);
        sub.move_search_cursor(-5, 4);
        assert_eq!(sub.search_cursor, 0);
        assert_eq!(sub.selected_search_result(), None);

        sub.results = vec![
            mk_result("a", "Zed.1080p", false, Some(100), "partial"),
            mk_result("b", "Alpha.HI", true, Some(5000), "partial"),
            mk_result("c", "Mid.Bad", false, Some(9000), "exact match"),
        ];
        store.record_subtitle_status("movie.mkv", "a", "Zed.1080p", SubtitleTryStatus::Applied, 0);
        store.record_subtitle_status("movie.mkv", "c", "Mid.Bad", SubtitleTryStatus::OutOfSync, 0);

        sub.search_sort = SearchSort::Popular;
        sub.refresh_search_view(&store);
        // Applied stays first, OutOfSync stays last regardless of downloads.
        assert_eq!(sub.results[sub.visible_results[0]].id, "a");
        assert_eq!(sub.results[sub.visible_results[1]].id, "b");
        assert_eq!(sub.results[sub.visible_results[2]].id, "c");

        // NoHi + HideBad edge case: leaves only Applied non-HI ("a").
        sub.search_cursor = 2;
        sub.search_filter = SearchFilter::NoHi;
        sub.refresh_search_view(&store);
        assert_eq!(sub.visible_results.len(), 2);
        assert_eq!(sub.search_cursor, 1);

        // If every item is hidden (all bad), cursor resets safely to 0.
        store.record_subtitle_status(
            "movie.mkv",
            "a",
            "Zed.1080p",
            SubtitleTryStatus::OutOfSync,
            0,
        );
        store.record_subtitle_status(
            "movie.mkv",
            "b",
            "Alpha.HI",
            SubtitleTryStatus::OutOfSync,
            0,
        );
        sub.search_filter = SearchFilter::HideBad;
        sub.refresh_search_view(&store);
        assert!(sub.visible_results.is_empty());
        assert_eq!(sub.search_cursor, 0);
        assert_eq!(sub.search_scroll, 0);
        assert_eq!(sub.selected_search_result(), None);
    }
}
