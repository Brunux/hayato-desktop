//! Persistent recents and last-used TV at `$XDG_STATE_HOME/hayato/streaming.json`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::media::ModeChoice;
use crate::subtitles::{FpsFix, SubProvider};

const MAX_TVS: usize = 8;
const MAX_RECENTS: usize = 10;
const MAX_SUBTITLE_HISTORY: usize = 120;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleTryStatus {
    #[default]
    Tried,
    Applied,
    OutOfSync,
}

impl SubtitleTryStatus {
    pub fn badge(self) -> &'static str {
        match self {
            SubtitleTryStatus::Applied => "USED",
            SubtitleTryStatus::Tried => "TRIED",
            SubtitleTryStatus::OutOfSync => "BAD",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SubtitleHistoryEntry {
    pub movie_key: String,
    pub result_id: String,
    pub release: String,
    pub status: SubtitleTryStatus,
    pub offset_ms: i64,
    pub updated_at: u64,
}

/// Subtitle provider configuration persisted with `0600` permissions.
/// Custom `Debug` masks `api_key` so secrets never leak into logs.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SubtitleConfig {
    pub provider: Option<SubProvider>,
    pub default_lang: String,
    pub api_key: Option<String>,
    pub os_username: Option<String>,
    pub auto_load_local: bool,
    pub last_offset_ms: i64,
    pub fps_fix: FpsFix,
}

impl Default for SubtitleConfig {
    fn default() -> Self {
        Self {
            provider: None,
            default_lang: "en".into(),
            api_key: None,
            os_username: None,
            auto_load_local: true,
            last_offset_ms: 0,
            fps_fix: FpsFix::None,
        }
    }
}

impl std::fmt::Debug for SubtitleConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SubtitleConfig")
            .field("provider", &self.provider)
            .field("default_lang", &self.default_lang)
            .field("api_key", &self.api_key.as_ref().map(|_| "***"))
            .field("os_username", &self.os_username)
            .field("auto_load_local", &self.auto_load_local)
            .field("last_offset_ms", &self.last_offset_ms)
            .field("fps_fix", &self.fps_fix)
            .finish()
    }
}

impl SubtitleConfig {
    pub fn is_configured(&self) -> bool {
        let Some(provider) = self.provider else {
            return false;
        };
        if provider.requires_key() {
            self.api_key
                .as_deref()
                .is_some_and(|k| !k.trim().is_empty())
        } else {
            true
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SavedTv {
    pub udn: String,
    pub name: String,
    pub ip: String,
    pub model: String,
    pub location: String,
    pub av_transport: String,
    pub rendering_control: String,
    pub last_seen: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct RecentFile {
    pub path: String,
    pub played_at: u64,
    /// Set by [`StoredState::mark_dead_recents`] at open: the row stays visible
    /// with a `(missing)` marker so the person sees why Enter refuses it.
    #[serde(skip)]
    pub missing: bool,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SavedSourceMode {
    #[default]
    File,
    Url,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct StoredState {
    pub tvs: Vec<SavedTv>,
    pub recents: Vec<RecentFile>,
    pub last_tv: Option<String>,
    pub source_mode: SavedSourceMode,
    pub proxy: bool,
    pub last_mode: String,
    pub subtitles: SubtitleConfig,
    pub subtitle_history: Vec<SubtitleHistoryEntry>,
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn state_dir() -> PathBuf {
    if let Some(base) = std::env::var_os("XDG_STATE_HOME").filter(|v| !v.is_empty()) {
        PathBuf::from(base).join("hayato")
    } else if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        PathBuf::from(home).join(".local/state/hayato")
    } else {
        PathBuf::from("/tmp/hayato-state")
    }
}

pub fn state_path() -> PathBuf {
    state_dir().join("streaming.json")
}

impl StoredState {
    pub fn load() -> Self {
        Self::load_from(&state_path())
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        match serde_json::from_str::<StoredState>(&text) {
            Ok(mut state) => {
                state.tvs.truncate(MAX_TVS);
                state.recents.truncate(MAX_RECENTS);
                state.subtitle_history.truncate(MAX_SUBTITLE_HISTORY);
                state
            }
            Err(_) => {
                let mut bad = path.to_path_buf();
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| format!("{e}.bad"))
                    .unwrap_or_else(|| "bad".into());
                bad.set_extension(ext);
                let _ = fs::rename(path, bad);
                Self::default()
            }
        }
    }

    pub fn save(&self) {
        let _ = self.save_to(&state_path());
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
        let body =
            serde_json::to_string_pretty(self).map_err(|e| format!("serialize state: {e}"))?;
        hayato_theme::store::write_atomic_mode(path, &format!("{body}\n"), 0o600)?;
        Ok(())
    }

    pub fn remember_tv(&mut self, tv: &SavedTv) {
        if let Some(pos) = self
            .tvs
            .iter()
            .position(|t| t.udn == tv.udn && !tv.udn.is_empty())
        {
            self.tvs.remove(pos);
        } else if let Some(pos) = self
            .tvs
            .iter()
            .position(|t| t.location == tv.location && !tv.location.is_empty())
        {
            self.tvs.remove(pos);
        }
        self.tvs.insert(0, tv.clone());
        self.tvs.truncate(MAX_TVS);
        if !tv.udn.is_empty() {
            self.last_tv = Some(tv.udn.clone());
        } else if !tv.name.is_empty() {
            self.last_tv = Some(tv.name.clone());
        }
    }

    pub fn remember_recent(&mut self, path: &Path) {
        let text = path.display().to_string();
        self.recents.retain(|r| r.path != text);
        self.recents.insert(
            0,
            RecentFile {
                path: text,
                played_at: now_unix(),
                missing: false,
            },
        );
        self.recents.truncate(MAX_RECENTS);
    }

    /// Remove a recent history entry by path (never touches the file on disk).
    /// Returns `(original_index, entry)` so the UI can offer single-step undo.
    pub fn remove_recent(&mut self, path: &str) -> Option<(usize, RecentFile)> {
        let pos = self.recents.iter().position(|r| r.path == path)?;
        Some((pos, self.recents.remove(pos)))
    }

    /// Restore a previously removed recent entry near its original index.
    pub fn restore_recent(&mut self, index: usize, entry: RecentFile) {
        self.recents.retain(|r| r.path != entry.path);
        let at = index.min(self.recents.len());
        self.recents.insert(at, entry);
        self.recents.truncate(MAX_RECENTS);
    }

    /// Mark recents whose file no longer exists; returns how many are missing.
    pub fn mark_dead_recents(&mut self) -> usize {
        let mut missing = 0;
        for recent in &mut self.recents {
            recent.missing = !Path::new(&recent.path).is_file();
            if recent.missing {
                missing += 1;
            }
        }
        missing
    }

    pub fn last_tv_matches(&self, udn: &str, name: &str) -> bool {
        self.last_tv
            .as_deref()
            .is_some_and(|last| last == udn || last == name)
    }

    pub fn tv_by_query(&self, query: &str) -> Option<&SavedTv> {
        let q = query.trim();
        if q.is_empty() {
            return self
                .last_tv
                .as_deref()
                .and_then(|last| self.tvs.iter().find(|t| t.udn == last || t.name == last))
                .or_else(|| self.tvs.first());
        }
        let lower = q.to_ascii_lowercase();
        self.tvs.iter().find(|t| {
            t.name.eq_ignore_ascii_case(q)
                || t.udn == q
                || t.udn.eq_ignore_ascii_case(&format!("uuid:{q}"))
                || t.ip == q
                || t.name.to_ascii_lowercase().contains(&lower)
        })
    }

    pub fn last_mode(&self) -> ModeChoice {
        ModeChoice::parse(&self.last_mode).unwrap_or(ModeChoice::Auto)
    }

    pub fn subtitle_entry(
        &self,
        movie_key: &str,
        result_id: &str,
    ) -> Option<&SubtitleHistoryEntry> {
        self.subtitle_history
            .iter()
            .find(|e| e.movie_key == movie_key && e.result_id == result_id)
    }

    pub fn subtitle_status(&self, movie_key: &str, result_id: &str) -> Option<SubtitleTryStatus> {
        self.subtitle_entry(movie_key, result_id).map(|e| e.status)
    }

    pub fn record_subtitle_status(
        &mut self,
        movie_key: &str,
        result_id: &str,
        release: &str,
        status: SubtitleTryStatus,
        offset_ms: i64,
    ) {
        if movie_key.is_empty() || result_id.is_empty() {
            return;
        }
        // When marking a new subtitle Applied for this movie, demote previous Applied to Tried.
        if status == SubtitleTryStatus::Applied {
            for e in &mut self.subtitle_history {
                if e.movie_key == movie_key
                    && e.result_id != result_id
                    && e.status == SubtitleTryStatus::Applied
                {
                    e.status = SubtitleTryStatus::Tried;
                }
            }
        }
        self.subtitle_history
            .retain(|e| !(e.movie_key == movie_key && e.result_id == result_id));
        self.subtitle_history.insert(
            0,
            SubtitleHistoryEntry {
                movie_key: movie_key.to_string(),
                result_id: result_id.to_string(),
                release: release.to_string(),
                status,
                offset_ms,
                updated_at: now_unix(),
            },
        );
        self.subtitle_history.truncate(MAX_SUBTITLE_HISTORY);
    }

    pub fn toggle_subtitle_out_of_sync(
        &mut self,
        movie_key: &str,
        result_id: &str,
        release: &str,
    ) -> SubtitleTryStatus {
        let prev_offset = self
            .subtitle_entry(movie_key, result_id)
            .map(|e| e.offset_ms)
            .unwrap_or(0);
        let next = match self.subtitle_status(movie_key, result_id) {
            Some(SubtitleTryStatus::OutOfSync) => SubtitleTryStatus::Tried,
            _ => SubtitleTryStatus::OutOfSync,
        };
        self.record_subtitle_status(movie_key, result_id, release, next, prev_offset);
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tv(name: &str, udn: &str) -> SavedTv {
        SavedTv {
            udn: udn.into(),
            name: name.into(),
            ip: "192.168.100.13".into(),
            model: "LG TV".into(),
            location: "http://192.168.100.13:1503/".into(),
            av_transport: "http://192.168.100.13:1503/AVTransport/x/control.xml".into(),
            rendering_control: "http://192.168.100.13:1503/RenderingControl/x/control.xml".into(),
            last_seen: 1,
        }
    }

    #[test]
    fn subtitle_config_masks_debug_and_writes_0600() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("streaming.json");
        let mut state = StoredState::default();
        state.subtitles.provider = Some(SubProvider::SubDl);
        state.subtitles.api_key = Some("secret-key-123".into());
        state.save_to(&path).unwrap();
        let debug = format!("{:?}", state.subtitles);
        assert!(
            !debug.contains("secret-key-123"),
            "API key leaked in Debug: {debug}"
        );
        assert!(debug.contains("***"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "streaming.json must be 0600, got {mode:o}");
        }
        let loaded = StoredState::load_from(&path);
        assert_eq!(loaded.subtitles.api_key.as_deref(), Some("secret-key-123"));
        assert_eq!(loaded.subtitles.provider, Some(SubProvider::SubDl));
    }

    #[test]
    fn round_trips_state_and_defaults_missing_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hayato/streaming.json");
        let mut state = StoredState::default();
        state.remember_tv(&tv("Living Room TV", "uuid:abc"));
        state.remember_recent(Path::new("/tmp/movie.mp4"));
        state.proxy = true;
        state.last_mode = "remux".into();
        state.save_to(&path).unwrap();
        let loaded = StoredState::load_from(&path);
        assert_eq!(loaded.tvs.len(), 1);
        assert_eq!(loaded.recents.len(), 1);
        assert_eq!(loaded.last_tv.as_deref(), Some("uuid:abc"));
        assert!(loaded.proxy);
        assert_eq!(loaded.last_mode(), ModeChoice::Remux);
        let sparse = "{\"proxy\":true}";
        let parsed: StoredState = serde_json::from_str(sparse).unwrap();
        assert!(parsed.tvs.is_empty());
        assert!(parsed.proxy);
    }

    #[test]
    fn caps_recents_at_ten_and_dedupes() {
        let mut state = StoredState::default();
        for i in 0..12 {
            state.remember_recent(Path::new(&format!("/tmp/m{i}.mp4")));
        }
        assert_eq!(state.recents.len(), MAX_RECENTS);
        assert!(state.recents[0].path.ends_with("m11.mp4"));
        state.remember_recent(Path::new("/tmp/m5.mp4"));
        assert_eq!(state.recents.len(), MAX_RECENTS);
        assert!(state.recents[0].path.ends_with("m5.mp4"));
        assert_eq!(
            state
                .recents
                .iter()
                .filter(|r| r.path.ends_with("m5.mp4"))
                .count(),
            1
        );
        let removed = state.remove_recent("/tmp/m5.mp4").unwrap();
        assert_eq!(removed.0, 0);
        assert_eq!(state.recents.len(), MAX_RECENTS - 1);
        assert!(state.remove_recent("/tmp/nonexistent.mp4").is_none());
        state.restore_recent(removed.0, removed.1);
        assert_eq!(state.recents.len(), MAX_RECENTS);
        assert!(state.recents[0].path.ends_with("m5.mp4"));
    }

    #[test]
    fn caps_tvs_eight_and_matches_last_tv_by_name_or_ip() {
        let mut state = StoredState::default();
        for i in 0..10 {
            let mut item = tv(&format!("TV {i}"), &format!("uuid:{i}"));
            item.location = format!("http://10.0.0.{i}:1503/");
            item.ip = format!("10.0.0.{i}");
            state.remember_tv(&item);
        }
        assert_eq!(state.tvs.len(), MAX_TVS);
        assert_eq!(state.last_tv.as_deref(), Some("uuid:9"));
        assert!(state.tv_by_query("10.0.0.8").is_some());
        assert!(state.tv_by_query("tv 8").is_some());
        assert!(state.last_tv_matches("uuid:9", "TV 9"));
    }

    #[test]
    fn marks_missing_recents_without_dropping_them() {
        let dir = tempfile::tempdir().unwrap();
        let present = dir.path().join("here.mp4");
        std::fs::write(&present, b"x").unwrap();
        let mut state = StoredState::default();
        state.remember_recent(&present);
        state.remember_recent(Path::new("/definitely/not/here.mkv"));
        assert_eq!(state.mark_dead_recents(), 1);
        assert_eq!(state.recents.len(), 2);
        let dead = state
            .recents
            .iter()
            .find(|r| r.path.ends_with("here.mkv"))
            .unwrap();
        assert!(dead.missing);
        let alive = state
            .recents
            .iter()
            .find(|r| r.path.ends_with("here.mp4"))
            .unwrap();
        assert!(!alive.missing);
    }

    #[test]
    fn tracks_subtitle_history_and_demotes_previous_applied() {
        let mut state = StoredState::default();
        state.record_subtitle_status("movie-a", "wyzie-1", "Rel.A", SubtitleTryStatus::Applied, 0);
        state.record_subtitle_status(
            "movie-a",
            "wyzie-2",
            "Rel.B",
            SubtitleTryStatus::Applied,
            500,
        );
        assert_eq!(
            state.subtitle_status("movie-a", "wyzie-1"),
            Some(SubtitleTryStatus::Tried)
        );
        assert_eq!(
            state.subtitle_status("movie-a", "wyzie-2"),
            Some(SubtitleTryStatus::Applied)
        );
        let toggled = state.toggle_subtitle_out_of_sync("movie-a", "wyzie-2", "Rel.B");
        assert_eq!(toggled, SubtitleTryStatus::OutOfSync);
        let toggled_back = state.toggle_subtitle_out_of_sync("movie-a", "wyzie-2", "Rel.B");
        assert_eq!(toggled_back, SubtitleTryStatus::Tried);
    }

    #[test]
    fn caps_subtitle_history_and_reads_sparse_legacy_json() {
        let legacy: StoredState = serde_json::from_str("{\"proxy\":false}").unwrap();
        assert!(legacy.subtitle_history.is_empty());

        let mut state = StoredState::default();
        for i in 0..(MAX_SUBTITLE_HISTORY + 15) {
            state.record_subtitle_status(
                "movie-a",
                &format!("id-{i}"),
                &format!("Rel.{i}"),
                SubtitleTryStatus::Tried,
                0,
            );
        }
        assert_eq!(state.subtitle_history.len(), MAX_SUBTITLE_HISTORY);
        assert_eq!(
            state.subtitle_history[0].result_id,
            format!("id-{}", MAX_SUBTITLE_HISTORY + 14)
        );

        // Overwriting an existing 0644 file must still yield 0600 on disk,
        // and corrupt JSON must be preserved as `.bad` and fall back to defaults.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("streaming.json");
        fs::write(&path, "{broken json").unwrap();
        assert!(StoredState::load_from(&path).tvs.is_empty());
        assert!(dir.path().join("streaming.json.bad").is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::write(&path, "{}").unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
            state.save_to(&path).unwrap();
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }
}
