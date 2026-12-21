//! In-window file picker for Hayato Streaming (`^O` from `Source { mode: File }`).
//!
//! Uses `std::fs::read_dir` with the same ordering as `files::browse` (`..`,
//! directories first, case-folded, hidden files off until `^H`), keeping
//! Streaming single-window with the TV rail visible on wide grids.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use hayato_ui::{Glyph, ListState, Row};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickEntry {
    Parent(PathBuf),
    Dir(PathBuf),
    File(PathBuf),
    Info,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickAction {
    EnteredDir,
    CastFile(PathBuf),
    None,
}

pub struct PickState {
    pub dir: PathBuf,
    pub hidden: bool,
    pub entries: Vec<PickEntry>,
    pub list: ListState,
    pub status: String,
    pub dir_display: String,
    pub error: Option<String>,
}

impl Default for PickState {
    fn default() -> Self {
        Self::new()
    }
}

impl PickState {
    pub fn new() -> Self {
        Self {
            dir: default_home_dir(),
            hidden: false,
            entries: Vec::new(),
            list: ListState::new().with_empty("nothing matches · Esc back to the path"),
            status: String::new(),
            dir_display: String::new(),
            error: None,
        }
    }

    pub fn open(&mut self, dir: PathBuf) {
        self.dir = dir;
        self.list.set_filter("");
        self.reload();
    }

    pub fn toggle_hidden(&mut self) {
        self.hidden = !self.hidden;
        self.reload();
    }

    pub fn go_up(&mut self) -> bool {
        let Some(parent) = self.dir.parent().map(Path::to_path_buf) else {
            return false;
        };
        if parent == self.dir {
            return false;
        }
        self.dir = parent;
        self.list.set_filter("");
        self.reload();
        true
    }

    pub fn activate_selected(&mut self) -> PickAction {
        let Some(index) = self.list.selected_index() else {
            return PickAction::None;
        };
        let Some(entry) = self.entries.get(index).cloned() else {
            return PickAction::None;
        };
        match entry {
            PickEntry::Parent(path) | PickEntry::Dir(path) => {
                self.dir = path;
                self.list.set_filter("");
                self.reload();
                PickAction::EnteredDir
            }
            PickEntry::File(path) => PickAction::CastFile(path),
            PickEntry::Info => PickAction::None,
        }
    }

    pub fn reload(&mut self) {
        self.entries.clear();
        self.error = None;
        self.dir_display = format_dir(&self.dir);
        let mut rows: Vec<Row> = Vec::new();

        if let Some(parent) = self.dir.parent().map(Path::to_path_buf)
            && parent != self.dir
        {
            self.entries.push(PickEntry::Parent(parent));
            rows.push(Row::new("..").glyph(Glyph::ArrowUp).detail("parent folder"));
        }

        let read = match fs::read_dir(&self.dir) {
            Ok(rd) => rd,
            Err(err) => {
                let msg = format!("cannot be read: {err}");
                self.error = Some(msg.clone());
                self.status = msg;
                self.list.set_rows(rows);
                return;
            }
        };

        struct FileItem {
            key: String,
            name: String,
            path: PathBuf,
            size: Option<u64>,
            modified: Option<SystemTime>,
        }

        let mut dirs: Vec<(String, String, PathBuf)> = Vec::new();
        let mut files: Vec<FileItem> = Vec::new();

        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !self.hidden && name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            let meta = fs::metadata(&path).ok();
            let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
            let key = name.to_lowercase();
            if is_dir {
                dirs.push((key, name, path));
            } else {
                let size = meta.as_ref().map(|m| m.len());
                let modified = meta.as_ref().and_then(|m| m.modified().ok());
                files.push(FileItem {
                    key,
                    name,
                    path,
                    size,
                    modified,
                });
            }
        }

        dirs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        files.sort_by(|a, b| a.key.cmp(&b.key).then_with(|| a.name.cmp(&b.name)));

        let dir_count = dirs.len();
        let file_count = files.len();

        for (_, name, path) in dirs {
            self.entries.push(PickEntry::Dir(path));
            rows.push(Row::new(format!("{name}/")).glyph(Glyph::Folder));
        }

        let now = SystemTime::now();
        for item in files {
            let glyph = file_glyph(&item.name);
            let detail = format_file_detail(item.size, item.modified, now);
            self.entries.push(PickEntry::File(item.path));
            rows.push(Row::new(item.name).glyph(glyph).detail(detail));
        }

        if dir_count == 0 && file_count == 0 {
            self.entries.push(PickEntry::Info);
            rows.push(
                Row::new("This folder is empty")
                    .glyph(Glyph::Info)
                    .detail("Ctrl+H shows hidden files"),
            );
        }

        self.status = format!(
            "{dir_count} {} · {file_count} {}",
            if dir_count == 1 { "dir" } else { "dirs" },
            if file_count == 1 { "file" } else { "files" },
        );
        self.list.set_rows(rows);
    }

    /// Seed synthetic entries for headless snapshot tests without touching disk.
    #[doc(hidden)]
    pub fn from_fixture(
        dir_display: impl Into<String>,
        rows: Vec<Row>,
        entries: Vec<PickEntry>,
        status: impl Into<String>,
        error: Option<String>,
    ) -> Self {
        let mut state = Self::new();
        state.dir_display = dir_display.into();
        state.entries = entries;
        state.status = status.into();
        state.error = error;
        state.list.set_rows(rows);
        state
    }
}

/// Resolve the initial directory when opening `PickFile` via `^O`:
/// draft's parent if the draft contains `/`, else first recent's parent, else `$HOME`.
pub fn initial_dir(draft: &str, recents: &[crate::store::RecentFile]) -> PathBuf {
    let trimmed = draft.trim();
    if trimmed.contains('/') {
        let expanded = expand_tilde(trimmed);
        if expanded.is_dir() {
            return expanded;
        }
        if let Some(parent) = expanded.parent()
            && parent.is_dir()
        {
            return parent.to_path_buf();
        }
    }
    if let Some(first) = recents.first()
        && let Some(parent) = Path::new(&first.path).parent()
        && parent.is_dir()
    {
        return parent.to_path_buf();
    }
    default_home_dir()
}

pub fn default_home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn expand_tilde(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/") {
        return default_home_dir().join(rest);
    }
    if raw == "~" {
        return default_home_dir();
    }
    PathBuf::from(raw)
}

fn format_dir(dir: &Path) -> String {
    let text = dir.display().to_string();
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        if text == home {
            return "~/".into();
        }
        if let Some(rest) = text.strip_prefix(&home)
            && rest.starts_with('/')
        {
            let mut out = format!("~{rest}");
            if !out.ends_with('/') {
                out.push('/');
            }
            return out;
        }
    }
    if text.ends_with('/') {
        text
    } else {
        format!("{text}/")
    }
}

fn file_glyph(name: &str) -> Glyph {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".torrent") {
        Glyph::Download
    } else if [
        ".mp4", ".mkv", ".webm", ".mov", ".avi", ".m4v", ".ts", ".m2ts", ".mts",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
    {
        Glyph::Video
    } else if [".mp3", ".flac", ".ogg", ".wav", ".m4a", ".aac", ".opus"]
        .iter()
        .any(|ext| lower.ends_with(ext))
    {
        Glyph::Music
    } else {
        Glyph::File
    }
}

fn format_file_detail(size: Option<u64>, modified: Option<SystemTime>, now: SystemTime) -> String {
    let size_text = size.map(format_bytes).unwrap_or_default();
    let age_text = modified
        .and_then(|t| now.duration_since(t).ok())
        .map(|d| {
            let secs = d.as_secs();
            if secs < 86_400 {
                "today".to_string()
            } else if secs < 2 * 86_400 {
                "yesterday".to_string()
            } else {
                let days = secs / 86_400;
                if days < 14 {
                    format!("{days}d ago")
                } else {
                    format!("{}w ago", days / 7)
                }
            }
        })
        .unwrap_or_default();
    match (size_text.is_empty(), age_text.is_empty()) {
        (false, false) => format!("{size_text} · {age_text}"),
        (false, true) => size_text,
        (true, false) => age_text,
        (true, true) => String::new(),
    }
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_dirs_before_files_case_folded_and_toggles_dotfiles() {
        let dir = std::env::temp_dir().join(format!("hayato-stream-pick-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("zeta")).unwrap();
        fs::create_dir_all(dir.join("Alpha")).unwrap();
        fs::write(dir.join("demo.mkv"), b"video").unwrap();
        fs::write(dir.join(".hidden.mkv"), b"secret").unwrap();

        let mut pick = PickState::new();
        pick.open(dir.clone());
        assert_eq!(pick.status, "2 dirs · 1 file");
        assert!(matches!(pick.entries.first(), Some(PickEntry::Parent(_))));
        assert!(matches!(
            pick.entries.get(1),
            Some(PickEntry::Dir(p)) if p.ends_with("Alpha")
        ));
        assert!(matches!(
            pick.entries.get(2),
            Some(PickEntry::Dir(p)) if p.ends_with("zeta")
        ));
        assert!(matches!(
            pick.entries.get(3),
            Some(PickEntry::File(p)) if p.ends_with("demo.mkv")
        ));

        pick.toggle_hidden();
        assert_eq!(pick.status, "2 dirs · 2 files");
        assert!(
            pick.entries
                .iter()
                .any(|e| matches!(e, PickEntry::File(p) if p.ends_with(".hidden.mkv")))
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_dir_shows_empty_info_row() {
        let dir =
            std::env::temp_dir().join(format!("hayato-stream-pick-empty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let mut pick = PickState::new();
        pick.open(dir.clone());
        assert_eq!(pick.status, "0 dirs · 0 files");
        assert!(pick.entries.iter().any(|e| matches!(e, PickEntry::Info)));

        let _ = fs::remove_dir_all(&dir);
    }
}
