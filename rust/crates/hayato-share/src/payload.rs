//! Share payload types shared across Hayato Share, Drop, Files, Lens, Notes,
//! Clipboard, Capture, and Connect.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShareSource {
    Files,
    Lens,
    Clipboard,
    Notes,
    Capture,
    Qr,
    Cli,
    Stdin,
}

impl ShareSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Files => "Files",
            Self::Lens => "Lens",
            Self::Clipboard => "Clipboard",
            Self::Notes => "Notes",
            Self::Capture => "Capture",
            Self::Qr => "QR",
            Self::Cli => "CLI",
            Self::Stdin => "Stdin",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SharePayload {
    File(PathBuf),
    Files(Vec<PathBuf>),
    Text {
        content: String,
        label: Option<String>,
        source: ShareSource,
    },
    Url {
        url: String,
        title: Option<String>,
        source: ShareSource,
    },
    Image {
        path: PathBuf,
        ephemeral: bool,
        source: ShareSource,
    },
    Receive {
        dest_dir: PathBuf,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharePreset {
    Sheet,
    LanQr,
    DirectQr,
    Receive,
}

impl SharePayload {
    pub fn from_path(path: PathBuf) -> Self {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if path.is_file() && matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif") {
            Self::Image {
                path,
                ephemeral: false,
                source: ShareSource::Files,
            }
        } else {
            Self::File(path)
        }
    }

    pub fn from_text_or_url(raw: String, label: Option<String>, source: ShareSource) -> Self {
        let trimmed = raw.trim();
        if !trimmed.contains(char::is_whitespace)
            && (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
        {
            Self::Url {
                url: trimmed.to_string(),
                title: label,
                source,
            }
        } else {
            Self::Text {
                content: raw,
                label,
                source,
            }
        }
    }
}

/// Recursively sum regular-file sizes under `path` without following symlinks
/// (prevents stack overflow on symlink cycles and matches `zip -y` semantics).
pub fn directory_size_bytes(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    let mut total = 0u64;
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            total = total.saturating_add(directory_size_bytes(&entry.path()));
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_text_or_url_classifies_http_urls() {
        let p = SharePayload::from_text_or_url(
            "https://hayato.dev/docs".into(),
            None,
            ShareSource::Lens,
        );
        assert!(matches!(p, SharePayload::Url { .. }));

        let t = SharePayload::from_text_or_url(
            "hello world https://example.com".into(),
            None,
            ShareSource::Clipboard,
        );
        assert!(matches!(t, SharePayload::Text { .. }));
    }

    #[test]
    fn directory_size_handles_missing_path_and_nested_files() {
        assert_eq!(
            directory_size_bytes(Path::new("/definitely/missing/hayato-dir")),
            0
        );
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(dir.path().join("a.bin"), vec![0u8; 10]).unwrap();
        std::fs::write(sub.join("b.bin"), vec![0u8; 25]).unwrap();
        assert_eq!(directory_size_bytes(dir.path()), 35);

        // Symlink cycle must terminate cleanly without overflowing the stack.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path(), dir.path().join("loop")).unwrap();
            assert_eq!(directory_size_bytes(dir.path()), 35);
        }
    }
}
