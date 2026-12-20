//! Persistent recents and last-used TV at `$XDG_STATE_HOME/hayato/streaming.json`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::media::ModeChoice;

const MAX_TVS: usize = 8;
const MAX_RECENTS: usize = 10;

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
        fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<StoredState>(&text).ok())
            .map(|mut state| {
                state.tvs.truncate(MAX_TVS);
                state.recents.truncate(MAX_RECENTS);
                state
            })
            .unwrap_or_default()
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
        hayato_theme::store::write_atomic(path, &format!("{body}\n"))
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
}
