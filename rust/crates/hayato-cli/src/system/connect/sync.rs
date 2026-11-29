//! On-demand local folder diff & sync for Hayato Connect (`[2] Transfer`).
//!
//! Zero `inotify` daemons: manifests are scanned explicitly only when opened
//! or requested, constrained strictly within the chosen folder via path
//! canonicalization and traversal checks.

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

const MAX_MANIFEST_FILES: usize = 2000;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileEntry {
    pub rel_path: String,
    pub size: u64,
    pub mtime_s: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SyncDiffPlan {
    pub push_to_phone: Vec<FileEntry>,
    pub pull_from_phone: Vec<String>,
    pub up_to_date: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SyncConfig {
    folder: String,
}

pub fn default_sync_config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("hayato/connect/sync.json")
}

pub fn default_sync_folder() -> PathBuf {
    dirs::document_dir()
        .unwrap_or_else(|| {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
            PathBuf::from(home).join("Documents")
        })
        .join("Notes")
}

pub fn load_sync_folder(config_path: &Path) -> PathBuf {
    if let Ok(raw) = fs::read_to_string(config_path)
        && let Ok(cfg) = serde_json::from_str::<SyncConfig>(&raw)
        && !cfg.folder.trim().is_empty()
    {
        return PathBuf::from(cfg.folder);
    }
    default_sync_folder()
}

pub fn save_sync_folder(config_path: &Path, folder: &Path) -> Result<(), String> {
    if let Some(parent) = config_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create config dir: {e}"))?;
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }
    let body = serde_json::to_string_pretty(&SyncConfig {
        folder: folder.display().to_string(),
    })
    .map_err(|e| format!("encode sync config: {e}"))?;
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(config_path)
        .map_err(|e| format!("write sync config: {e}"))?;
    use std::io::Write;
    f.write_all(body.as_bytes())
        .map_err(|e| format!("write sync config: {e}"))
}

/// Resolve `rel` strictly inside `root`, rejecting absolute components, `..`,
/// dot-files, NUL bytes, and **any symlink** on the way (directory or final
/// component), whether it points inside or outside `root`.
///
/// `must_exist = true` (download): every component exists, none is a link, and
/// the last one is a regular file. `must_exist = false` (upload): existing
/// components must be real directories, the final one may be missing or a
/// regular file (never a link or a directory), and missing parents are created
/// by the caller afterwards — nothing below a missing directory can be a link.
pub fn safe_rel_path(root: &Path, rel: &str, must_exist: bool) -> Option<PathBuf> {
    if rel.is_empty() || rel.contains('\0') {
        return None;
    }
    let clean = rel.replace('\\', "/");
    let rel_p = Path::new(&clean);
    let mut parts: Vec<&std::ffi::OsStr> = Vec::new();
    for comp in rel_p.components() {
        match comp {
            Component::Normal(c) => {
                if c.to_string_lossy().starts_with('.') {
                    return None;
                }
                parts.push(c);
            }
            _ => return None,
        }
    }
    let last_idx = parts.len().checked_sub(1)?;
    let canon_root = fs::canonicalize(root).ok()?;
    let mut cur = canon_root.clone();
    let mut missing = false;
    for (i, part) in parts.iter().enumerate() {
        cur.push(part);
        if missing {
            continue;
        }
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                let ft = meta.file_type();
                if ft.is_symlink() {
                    return None;
                }
                if i < last_idx {
                    if !ft.is_dir() {
                        return None;
                    }
                } else if !ft.is_file() {
                    return None;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !must_exist => {
                missing = true;
            }
            Err(_) => return None,
        }
    }
    Some(cur)
}

/// Receive exactly `len` bytes from `src` into `target` without ever touching
/// the existing file until the body is complete: the bytes go to a fresh
/// `.<name>.part-<rand>` beside it (`O_EXCL`, `0600`), are `fsync`ed, and are
/// renamed over `target` only on success. On any error the temp file is removed
/// and the previous `target` stays exactly as it was.
pub fn receive_into<R: std::io::Read>(target: &Path, src: &mut R, len: u64) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| "upload target has no parent".to_string())?;
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "upload target has no name".to_string())?;
    let tmp = parent.join(format!(
        ".{name}.part-{}",
        &crate::system::share::server::generate_token()[..12]
    ));
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| format!("open temp upload: {e}"))?;
    let result = copy_exact(src, &mut out, len)
        .and_then(|()| out.sync_all().map_err(|e| format!("fsync upload: {e}")))
        .and_then(|()| fs::rename(&tmp, target).map_err(|e| format!("commit upload: {e}")));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn copy_exact<R: std::io::Read>(src: &mut R, out: &mut fs::File, len: u64) -> Result<(), String> {
    use std::io::Write;
    let mut buf = [0u8; 32_768];
    let mut rem = len;
    while rem > 0 {
        let want = (rem as usize).min(buf.len());
        match src.read(&mut buf[..want]) {
            Ok(0) => return Err("connection closed before the body ended".to_string()),
            Ok(n) => {
                out.write_all(&buf[..n])
                    .map_err(|e| format!("write temp upload: {e}"))?;
                rem -= n as u64;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(format!("read upload body: {e}")),
        }
    }
    Ok(())
}

/// Walk `root` on demand and return a deterministic file manifest.
pub fn build_manifest(root: &Path) -> Result<Vec<FileEntry>, String> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    let canon_root = fs::canonicalize(root).map_err(|e| format!("open sync root: {e}"))?;
    let mut out = Vec::new();
    collect_dir(&canon_root, &canon_root, &mut out);
    out.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    Ok(out)
}

fn collect_dir(root: &Path, dir: &Path, out: &mut Vec<FileEntry>) {
    if out.len() >= MAX_MANIFEST_FILES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_MANIFEST_FILES {
            break;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_dir(root, &entry.path(), out);
        } else if meta.is_file()
            && let Ok(rel) = entry.path().strip_prefix(root)
        {
            let mtime_s = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            out.push(FileEntry {
                rel_path: rel.to_string_lossy().replace('\\', "/"),
                size: meta.len(),
                mtime_s,
            });
        }
    }
}

/// Compute a conservative two-way diff plan (2-second mtime tolerance).
pub fn compute_diff_plan(local: &[FileEntry], phone: &[FileEntry]) -> SyncDiffPlan {
    let mut phone_map: HashMap<&str, &FileEntry> = HashMap::with_capacity(phone.len());
    for p in phone {
        phone_map.insert(p.rel_path.as_str(), p);
    }
    let mut local_map: HashMap<&str, &FileEntry> = HashMap::with_capacity(local.len());
    let mut plan = SyncDiffPlan::default();

    for l in local {
        local_map.insert(l.rel_path.as_str(), l);
        match phone_map.get(l.rel_path.as_str()) {
            None => plan.push_to_phone.push(l.clone()),
            Some(p) => {
                if l.size == p.size && (l.mtime_s - p.mtime_s).abs() <= 2 {
                    plan.up_to_date += 1;
                } else if l.mtime_s > p.mtime_s + 2 {
                    plan.push_to_phone.push(l.clone());
                } else if p.mtime_s > l.mtime_s + 2 {
                    plan.pull_from_phone.push(p.rel_path.clone());
                } else if l.size != p.size {
                    plan.push_to_phone.push(l.clone());
                } else {
                    plan.up_to_date += 1;
                }
            }
        }
    }

    for p in phone {
        if !local_map.contains_key(p.rel_path.as_str()) {
            plan.pull_from_phone.push(p.rel_path.clone());
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn traversal_guards_and_diff_plan() {
        let dir = tempfile::tempdir().unwrap();
        let notes = dir.path().join("hello.md");
        fs::write(&notes, "hi").unwrap();

        assert!(safe_rel_path(dir.path(), "../etc/passwd", false).is_none());
        assert!(safe_rel_path(dir.path(), "/etc/passwd", false).is_none());
        assert!(safe_rel_path(dir.path(), ".secret/key", false).is_none());
        assert!(safe_rel_path(dir.path(), "hello.md", true).is_some());
        assert!(safe_rel_path(dir.path(), "sub/new.md", false).is_some());

        let local = build_manifest(dir.path()).unwrap();
        assert_eq!(local.len(), 1);
        let phone = vec![FileEntry {
            rel_path: "from_phone.txt".into(),
            size: 10,
            mtime_s: local[0].mtime_s,
        }];
        let plan = compute_diff_plan(&local, &phone);
        assert_eq!(plan.push_to_phone.len(), 1);
        assert_eq!(plan.pull_from_phone, vec!["from_phone.txt"]);
    }

    #[test]
    fn safe_rel_path_refuses_symlinks_in_any_position() {
        let outside = tempfile::tempdir().unwrap();
        let secret = outside.path().join("secret.txt");
        fs::write(&secret, "s").unwrap();
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("Notes")).unwrap();
        fs::write(root.path().join("Notes/ok.md"), "ok").unwrap();
        // final component is a link to a file outside the root
        symlink(&secret, root.path().join("Notes/link.md")).unwrap();
        // directory link pointing outside the root
        symlink(outside.path(), root.path().join("Notes/out")).unwrap();
        // directory link pointing inside the root is refused too
        symlink(root.path().join("Notes"), root.path().join("alias")).unwrap();

        assert!(safe_rel_path(root.path(), "Notes/link.md", false).is_none());
        assert!(safe_rel_path(root.path(), "Notes/link.md", true).is_none());
        assert!(safe_rel_path(root.path(), "Notes/out/secret.txt", true).is_none());
        assert!(safe_rel_path(root.path(), "Notes/out/new.txt", false).is_none());
        assert!(safe_rel_path(root.path(), "Notes/out/deep/new.txt", false).is_none());
        assert!(safe_rel_path(root.path(), "alias/ok.md", true).is_none());
        // a directory is not a file target, and a file is not a directory
        assert!(safe_rel_path(root.path(), "Notes", false).is_none());
        assert!(safe_rel_path(root.path(), "Notes/ok.md/x", false).is_none());
        // regular cases still resolve
        let ok = safe_rel_path(root.path(), "Notes/ok.md", true).unwrap();
        assert!(ok.ends_with("Notes/ok.md"));
        assert!(safe_rel_path(root.path(), "Notes/ok.md", false).is_some());
        assert!(safe_rel_path(root.path(), "Notes/new/deeper/file.md", false).is_some());
        assert!(safe_rel_path(root.path(), "Notes/missing.md", true).is_none());
    }

    #[test]
    fn receive_into_keeps_the_original_when_the_body_is_cut() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("todo.md");
        fs::write(&target, "previous version").unwrap();

        // Body shorter than Content-Length: the original survives untouched.
        let mut short = std::io::Cursor::new(b"new".to_vec());
        assert!(receive_into(&target, &mut short, 10).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "previous version");
        let leftovers: Vec<_> = fs::read_dir(root.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".part-"))
            .collect();
        assert!(leftovers.is_empty(), "temp file must be removed on failure");

        // A complete body replaces the file in one rename.
        let mut full = std::io::Cursor::new(b"new version".to_vec());
        receive_into(&target, &mut full, 11).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "new version");

        // A zero-length body is a legitimate empty file.
        let mut empty = std::io::Cursor::new(Vec::new());
        receive_into(&target, &mut empty, 0).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "");
    }
}
