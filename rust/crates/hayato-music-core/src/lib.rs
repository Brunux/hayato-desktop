//! Core domain model, queue, audio engine, DSP spectrum/beat analyzer, library
//! indexer, MPRIS2 server, and Spotify integration for **Hayato Cassette**.
//!
//! Zero UI toolkit dependencies so every subsystem is pure, fast to compile,
//! and independently testable.

#[cfg(feature = "spotify")]
pub mod connect;
pub mod dsp;
pub mod engine;
pub mod library;
pub mod lyrics;
pub mod mpris;
pub mod providers;
pub mod setup;
#[cfg(feature = "spotify")]
pub mod spotify;

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Stable unique track identifier across local files and Spotify URIs.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrackId {
    Local(u64),
    Spotify(String),
}

/// Codec & stream telemetry shown in the Cyber-HUD deck and Waybar tooltip.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodecInfo {
    pub format: String,
    pub sample_rate_hz: u32,
    pub bit_depth: Option<u16>,
    pub bitrate_kbps: Option<u32>,
}

impl CodecInfo {
    pub fn short_label(&self) -> String {
        let mut out = if self.format.is_empty() {
            "AUDIO".to_string()
        } else {
            self.format.to_uppercase()
        };
        if self.sample_rate_hz > 0 {
            let khz = self.sample_rate_hz as f32 / 1000.0;
            if (khz - khz.round()).abs() < 0.05 {
                out.push_str(&format!(" · {}kHz", khz.round() as u32));
            } else {
                out.push_str(&format!(" · {khz:.1}kHz"));
            }
        }
        if let Some(bits) = self.bit_depth {
            out.push_str(&format!(" · {bits}-bit"));
        } else if let Some(kbps) = self.bitrate_kbps {
            out.push_str(&format!(" · {kbps}k"));
        }
        out
    }
}

/// Where a track's audio bytes come from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceKind {
    Local { path: PathBuf, codec: CodecInfo },
    Spotify { uri: String, url: String },
}

/// Unified metadata for one playable track.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    pub id: TrackId,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track_number: Option<u32>,
    pub year: Option<u32>,
    pub duration_secs: u64,
    pub source: SourceKind,
    /// Optional cached album art path on disk (PNG/JPEG).
    pub art_path: Option<PathBuf>,
}

impl Track {
    pub fn is_spotify(&self) -> bool {
        matches!(self.source, SourceKind::Spotify { .. })
    }

    pub fn source_badge(&self) -> &'static str {
        if self.is_spotify() {
            "SPOTIFY"
        } else {
            "LOCAL"
        }
    }

    pub fn share_target(&self) -> (bool, String) {
        match &self.source {
            SourceKind::Local { path, .. } => (true, path.to_string_lossy().into_owned()),
            SourceKind::Spotify { url, uri } => {
                let target = if url.is_empty() {
                    uri.clone()
                } else {
                    url.clone()
                };
                (false, target)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub is_spotify: bool,
    pub path: Option<PathBuf>,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn cycle(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Off => "REP:-",
            Self::All => "REP:A",
            Self::One => "REP:1",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayState {
    #[default]
    Stopped,
    Playing,
    Paused,
}

/// Default on-disk Spotify audio cache cap (1 GiB ≈ 90–110 songs at 320 kbps).
pub const DEFAULT_AUDIO_CACHE_MB: u32 = 1024;

/// Supported presets cycled in Cassette Options (`0` = disabled).
pub const AUDIO_CACHE_PRESETS_MB: &[u32] = &[0, 256, 512, 1024, 2048];

fn default_audio_cache_mb() -> u32 {
    DEFAULT_AUDIO_CACHE_MB
}

/// Persistent user preferences for Hayato Cassette (`~/.config/hayato/cassette/config.json`).
///
/// Every field has a default (`#[serde(default)]` on the struct), and an
/// unknown visualizer (a config written by a newer release) reads as the
/// default one, so an old, partial or newer file loads instead of resetting.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CassetteConfig {
    pub music_dirs: Vec<PathBuf>,
    #[serde(deserialize_with = "lenient_visualizer")]
    pub visualizer: VisualizerMode,
    pub volume_pct: u8,
    pub show_lyrics: bool,
    #[serde(default)]
    pub notify_when_unfocused: bool,
    #[serde(default)]
    pub mini_mode: bool,
    pub spotify_client_id: String,
    /// Max disk budget (MiB) for cached Spotify audio (`0` disables audio caching).
    #[serde(default = "default_audio_cache_mb")]
    pub audio_cache_mb: u32,
}

/// A visualizer name this release does not know is the default, not an error
/// that would discard the whole config.
fn lenient_visualizer<'de, D>(deserializer: D) -> Result<VisualizerMode, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VisualizerMode {
    #[default]
    Spectrum,
    Mirror,
    Oscilloscope,
    VuDeck,
    Plasma,
    Off,
}

impl VisualizerMode {
    pub fn cycle(self) -> Self {
        match self {
            Self::Spectrum => Self::Mirror,
            Self::Mirror => Self::Oscilloscope,
            Self::Oscilloscope => Self::VuDeck,
            Self::VuDeck => Self::Plasma,
            Self::Plasma => Self::Off,
            Self::Off => Self::Spectrum,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Spectrum => "Spectrum",
            Self::Mirror => "Mirror EQ",
            Self::Oscilloscope => "Oscilloscope",
            Self::VuDeck => "VU Deck",
            Self::Plasma => "Cyber Plasma",
            Self::Off => "Off",
        }
    }
}

impl Default for CassetteConfig {
    fn default() -> Self {
        let default_dir =
            dirs::audio_dir().unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join("Music"));
        Self {
            music_dirs: vec![default_dir],
            visualizer: VisualizerMode::Spectrum,
            volume_pct: 80,
            show_lyrics: false,
            notify_when_unfocused: false,
            mini_mode: false,
            spotify_client_id: String::new(),
            audio_cache_mb: DEFAULT_AUDIO_CACHE_MB,
        }
    }
}

/// `cmd.spawn()` whose child is waited for on its own thread. Cassette lives
/// for the session, and Rust never reaps a dropped `Child`: every track card
/// (`notify-send`) or browser hand-off would stay `<defunct>` until it quits.
pub fn spawn_reaped(cmd: &mut std::process::Command) -> std::io::Result<()> {
    let mut child = cmd.spawn()?;
    let _ = std::thread::Builder::new()
        .name("cassette-reap".into())
        .spawn(move || {
            let _ = child.wait();
        });
    Ok(())
}

pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".config"))
        .join("hayato")
        .join("cassette")
}

pub fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".cache"))
        .join("hayato")
        .join("cassette")
}

/// Directory where embedded `librespot` caches encrypted Spotify audio files.
pub fn audio_cache_dir() -> PathBuf {
    cache_dir().join("librespot-audio")
}

/// File where Spotify playlists and collection track lists are cached on disk.
pub fn spotify_cache_path() -> PathBuf {
    cache_dir().join("spotify-cache.json")
}

/// Disk footprint of cached streamed songs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioCacheStats {
    pub tracks: usize,
    pub bytes: u64,
}

/// Cycle the audio cache size cap through `AUDIO_CACHE_PRESETS_MB`.
pub fn next_audio_cache_mb(current: u32) -> u32 {
    AUDIO_CACHE_PRESETS_MB
        .iter()
        .copied()
        .find(|&preset| preset > current)
        .unwrap_or(0)
}

/// Human-readable label for a cache cap in MiB (`0` -> `"Off"`, `1024` -> `"1 GB"`).
pub fn format_cache_limit(mb: u32) -> String {
    if mb == 0 {
        "Off".to_string()
    } else if mb >= 1024 && mb.is_multiple_of(1024) {
        format!("{} GB", mb / 1024)
    } else {
        format!("{mb} MB")
    }
}

/// Human-readable byte count for cache telemetry (`"0 B"`, `"119 MB"`, `"1.2 GB"`).
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.1} GB", b / GIB)
    } else if b >= MIB {
        format!("{:.0} MB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

/// Count cached audio files and bytes under `dir` without following symlinks.
pub fn scan_audio_cache(dir: &Path) -> AudioCacheStats {
    fn walk(dir: &Path, stats: &mut AudioCacheStats, depth: usize) {
        if depth > 4 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                walk(&entry.path(), stats, depth + 1);
            } else if ft.is_file()
                && let Ok(meta) = entry.metadata()
            {
                stats.tracks += 1;
                stats.bytes = stats.bytes.saturating_add(meta.len());
            }
        }
    }
    let mut stats = AudioCacheStats::default();
    walk(dir, &mut stats, 0);
    stats
}

/// Remove cached audio files under `dir` (never following symlinks) and return
/// the number of tracks and bytes freed.
pub fn clear_audio_cache_dir(dir: &Path) -> AudioCacheStats {
    fn remove_tree(dir: &Path, freed: &mut AudioCacheStats, depth: usize) {
        if depth > 4 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            if ft.is_dir() {
                remove_tree(&path, freed, depth + 1);
                let _ = std::fs::remove_dir(&path);
            } else if ft.is_file() {
                let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
                if std::fs::remove_file(&path).is_ok() {
                    freed.tracks += 1;
                    freed.bytes = freed.bytes.saturating_add(len);
                }
            }
        }
    }
    let mut freed = AudioCacheStats::default();
    remove_tree(dir, &mut freed, 0);
    freed
}

pub fn runtime_dir() -> PathBuf {
    // An empty XDG_RUNTIME_DIR is unset. Without one (an ssh or tty session)
    // the fallback is private to the user, never the shared /tmp (C-015).
    match std::env::var_os("XDG_RUNTIME_DIR").filter(|value| !value.is_empty()) {
        Some(dir) => PathBuf::from(dir).join("hayato-cassette"),
        None => private_fallback_dir().join("hayato-cassette"),
    }
}

/// `~/.cache/hayato/run`, created 0700.
fn private_fallback_dir() -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let dir = dirs::cache_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".cache"))
        .join("hayato")
        .join("run");
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    dir
}

pub fn load_config() -> CassetteConfig {
    load_config_from(&config_dir().join("config.json"))
}

/// Reads the config. A file that does not parse at all is moved to
/// `config.json.bad` first, so the next save (any volume change) cannot erase
/// the person's music folders and Spotify client id.
pub fn load_config_from(path: &Path) -> CassetteConfig {
    let Ok(text) = std::fs::read_to_string(path) else {
        return CassetteConfig::default();
    };
    match serde_json::from_str(&text) {
        Ok(cfg) => cfg,
        Err(_) => {
            if !text.trim().is_empty() {
                let mut bad = path.as_os_str().to_os_string();
                bad.push(".bad");
                let _ = std::fs::rename(path, PathBuf::from(bad));
            }
            CassetteConfig::default()
        }
    }
}

pub fn save_config(cfg: &CassetteConfig) -> Result<(), String> {
    save_config_to(&config_dir().join("config.json"), cfg)
}

/// Temp + fsync + rename: the same contract as `hayato_theme::store::write_atomic`,
/// written out here because this crate has no dependency on the theme crate.
pub fn save_config_to(path: &Path, cfg: &CassetteConfig) -> Result<(), String> {
    use std::io::Write;
    let dir = path
        .parent()
        .ok_or_else(|| format!("{} has no directory", path.display()))?;
    std::fs::create_dir_all(dir).map_err(|e| format!("create config dir: {e}"))?;
    let tmp = dir.join("config.json.tmp");
    let json = serde_json::to_string_pretty(cfg).map_err(|e| format!("serialize config: {e}"))?;
    std::fs::File::create(&tmp)
        .and_then(|mut file| {
            file.write_all(json.as_bytes())?;
            file.sync_all()
        })
        .map_err(|e| format!("write config: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("commit config: {e}")
    })?;
    if let Ok(handle) = std::fs::File::open(dir) {
        let _ = handle.sync_all();
    }
    Ok(())
}

/// Up-Next playback queue with shuffle, repeat, and reordering.
#[derive(Clone, Debug, Default)]
pub struct Queue {
    items: Vec<Track>,
    current: Option<usize>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    shuffle_seed: u64,
}

impl Queue {
    pub fn new() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self {
            shuffle_seed: seed | 1,
            ..Self::default()
        }
    }

    pub fn items(&self) -> &[Track] {
        &self.items
    }

    pub fn current_index(&self) -> Option<usize> {
        self.current
    }

    pub fn current_track(&self) -> Option<&Track> {
        self.current.and_then(|i| self.items.get(i))
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn set_and_play(&mut self, tracks: Vec<Track>, start_idx: usize) -> Option<&Track> {
        self.items = tracks;
        if self.items.is_empty() {
            self.current = None;
            return None;
        }
        self.current = Some(start_idx.min(self.items.len() - 1));
        self.current_track()
    }

    pub fn push_back(&mut self, track: Track) {
        self.items.push(track);
    }

    pub fn push_next(&mut self, track: Track) {
        match self.current {
            Some(i) if i < self.items.len() => self.items.insert(i + 1, track),
            _ => self.items.push(track),
        }
    }

    pub fn remove(&mut self, idx: usize) {
        if idx >= self.items.len() {
            return;
        }
        self.items.remove(idx);
        if self.items.is_empty() {
            self.current = None;
        } else if let Some(cur) = self.current {
            if idx < cur {
                self.current = Some(cur - 1);
            } else if idx == cur && cur >= self.items.len() {
                self.current = Some(self.items.len() - 1);
            }
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.current = None;
    }

    pub fn move_up(&mut self, idx: usize) -> Option<usize> {
        if idx == 0 || idx >= self.items.len() {
            return None;
        }
        self.items.swap(idx, idx - 1);
        if let Some(cur) = self.current {
            if cur == idx {
                self.current = Some(idx - 1);
            } else if cur == idx - 1 {
                self.current = Some(idx);
            }
        }
        Some(idx - 1)
    }

    pub fn move_down(&mut self, idx: usize) -> Option<usize> {
        if idx + 1 >= self.items.len() {
            return None;
        }
        self.items.swap(idx, idx + 1);
        if let Some(cur) = self.current {
            if cur == idx {
                self.current = Some(idx + 1);
            } else if cur == idx + 1 {
                self.current = Some(idx);
            }
        }
        Some(idx + 1)
    }

    pub fn jump(&mut self, idx: usize) -> Option<&Track> {
        if idx < self.items.len() {
            self.current = Some(idx);
            self.current_track()
        } else {
            None
        }
    }

    pub fn advance_next(&mut self, auto_end: bool) -> Option<&Track> {
        if self.items.is_empty() {
            self.current = None;
            return None;
        }
        let cur = self.current.unwrap_or(0);
        if auto_end && self.repeat == RepeatMode::One {
            self.current = Some(cur);
            return self.current_track();
        }
        if self.shuffle && self.items.len() > 1 {
            // xorshift64*
            let mut x = self.shuffle_seed;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.shuffle_seed = x;
            let mut next = (x.wrapping_mul(0x2545_F491_4F6C_DD1D) as usize) % self.items.len();
            if next == cur {
                next = (next + 1) % self.items.len();
            }
            self.current = Some(next);
            return self.current_track();
        }
        if cur + 1 < self.items.len() {
            self.current = Some(cur + 1);
            self.current_track()
        } else if self.repeat == RepeatMode::All {
            self.current = Some(0);
            self.current_track()
        } else {
            None
        }
    }

    pub fn advance_prev(&mut self) -> Option<&Track> {
        if self.items.is_empty() {
            self.current = None;
            return None;
        }
        let cur = self.current.unwrap_or(0);
        if cur > 0 {
            self.current = Some(cur - 1);
        } else if self.repeat == RepeatMode::All {
            self.current = Some(self.items.len() - 1);
        } else {
            self.current = Some(0);
        }
        self.current_track()
    }

    pub fn remaining_duration_secs(&self) -> u64 {
        match self.current {
            Some(i) => self.items[i..].iter().map(|t| t.duration_secs).sum(),
            None => self.items.iter().map(|t| t.duration_secs).sum(),
        }
    }
}

/// Lightweight atomic state written to `$XDG_RUNTIME_DIR/hayato-cassette/now.json`
/// so `hayato-cassette --bar` responds in `<1 ms` with zero D-Bus overhead.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct NowPlayingFile {
    pub pid: u32,
    pub state: PlayState,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source_label: String,
    pub codec_label: String,
    pub position_secs: u64,
    pub duration_secs: u64,
    pub volume_pct: u8,
}

impl NowPlayingFile {
    pub fn path() -> PathBuf {
        runtime_dir().join("now.json")
    }

    pub fn write_atomic(&self) {
        let dir = runtime_dir();
        let _ = std::fs::create_dir_all(&dir);
        let tmp = dir.join("now.json.tmp");
        let dst = dir.join("now.json");
        if let Ok(json) = serde_json::to_string(self)
            && std::fs::write(&tmp, json).is_ok()
        {
            let _ = std::fs::rename(&tmp, &dst);
        }
    }

    pub fn clear() {
        let _ = std::fs::remove_file(Self::path());
    }

    pub fn read_live() -> Option<Self> {
        let text = std::fs::read_to_string(Self::path()).ok()?;
        let data: Self = serde_json::from_str(&text).ok()?;
        if data.pid == 0 || !Path::new(&format!("/proc/{}", data.pid)).exists() {
            return None;
        }
        Some(data)
    }
}

/// Format seconds into `MM:SS` (or `H:MM:SS` if >= 1 hour).
pub fn format_time(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// Stable 64-bit FNV-1a hash for local file paths.
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_or_newer_config_loads_and_a_broken_one_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        // An old file (no lyrics/mini fields) with a visualizer from a newer release.
        std::fs::write(
            &path,
            r#"{"music_dirs":["/m"],"visualizer":"Hologram","volume_pct":40,"spotify_client_id":"abc"}"#,
        )
        .unwrap();
        let cfg = load_config_from(&path);
        assert_eq!(cfg.music_dirs, vec![PathBuf::from("/m")]);
        assert_eq!(cfg.visualizer, VisualizerMode::Spectrum);
        assert_eq!(cfg.volume_pct, 40);
        assert_eq!(cfg.spotify_client_id, "abc");
        assert_eq!(cfg.audio_cache_mb, DEFAULT_AUDIO_CACHE_MB);

        std::fs::write(&path, "{ \"music_dirs\": [").unwrap();
        assert_eq!(load_config_from(&path), CassetteConfig::default());
        assert!(dir.path().join("config.json.bad").is_file());
        save_config_to(&path, &cfg).unwrap();
        assert_eq!(load_config_from(&path), cfg);
        assert!(!dir.path().join("config.json.tmp").exists());
    }

    fn dummy_track(n: u64) -> Track {
        Track {
            id: TrackId::Local(n),
            title: format!("Track {n}"),
            artist: "Artist".into(),
            album: "Album".into(),
            track_number: Some(n as u32),
            year: Some(2025),
            duration_secs: 180,
            source: SourceKind::Local {
                path: PathBuf::from(format!("/music/t{n}.flac")),
                codec: CodecInfo {
                    format: "FLAC".into(),
                    sample_rate_hz: 48000,
                    bit_depth: Some(24),
                    bitrate_kbps: None,
                },
            },
            art_path: None,
        }
    }

    #[test]
    fn queue_reorder_repeat_and_advance() {
        let mut q = Queue::new();
        q.set_and_play(vec![dummy_track(1), dummy_track(2), dummy_track(3)], 0);
        assert_eq!(q.current_track().unwrap().title, "Track 1");
        assert_eq!(q.move_down(0), Some(1));
        assert_eq!(q.current_index(), Some(1));
        assert_eq!(q.advance_next(false).unwrap().title, "Track 3");
        assert!(q.advance_next(true).is_none());
        q.repeat = RepeatMode::All;
        assert_eq!(q.advance_next(true).unwrap().title, "Track 2");
    }

    #[test]
    fn codec_and_time_formatting() {
        let c = CodecInfo {
            format: "flac".into(),
            sample_rate_hz: 48000,
            bit_depth: Some(24),
            bitrate_kbps: None,
        };
        assert_eq!(c.short_label(), "FLAC · 48kHz · 24-bit");
        assert_eq!(format_time(134), "02:14");
        assert_eq!(format_time(3665), "1:01:05");
    }

    #[test]
    fn audio_cache_presets_scan_and_clear() {
        assert_eq!(next_audio_cache_mb(0), 256);
        assert_eq!(next_audio_cache_mb(256), 512);
        assert_eq!(next_audio_cache_mb(512), 1024);
        assert_eq!(next_audio_cache_mb(1024), 2048);
        assert_eq!(next_audio_cache_mb(2048), 0);
        assert_eq!(next_audio_cache_mb(128), 256);

        assert_eq!(format_cache_limit(0), "Off");
        assert_eq!(format_cache_limit(512), "512 MB");
        assert_eq!(format_cache_limit(1024), "1 GB");
        assert_eq!(format_cache_limit(2048), "2 GB");
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5 MB");

        let dir = tempfile::tempdir().unwrap();
        let bucket = dir.path().join("ab");
        std::fs::create_dir_all(&bucket).unwrap();
        std::fs::write(bucket.join("deadbeef"), vec![0u8; 4096]).unwrap();
        std::fs::write(bucket.join("cafebabe"), vec![0u8; 2048]).unwrap();

        let stats = scan_audio_cache(dir.path());
        assert_eq!(stats.tracks, 2);
        assert_eq!(stats.bytes, 6144);

        let freed = clear_audio_cache_dir(dir.path());
        assert_eq!(freed, stats);
        assert_eq!(scan_audio_cache(dir.path()), AudioCacheStats::default());
        assert!(!bucket.exists());
    }
}
