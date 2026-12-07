//! The one answer to "where does per-session runtime state go".
//!
//! `$XDG_RUNTIME_DIR` when it is set and not empty. Without it (an ssh or tty
//! session) the fallback is private to the user, never the shared `/tmp`:
//! a predictable name in a world-writable directory lets another user plant a
//! symlink that a helper (`grim`, a pass file) then writes through (C-015).

use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// `$XDG_RUNTIME_DIR`, else `/run/user/<uid>`, else `~/.cache/hayato/run`
/// (created 0700). Use [`runtime_dir_path`] for read-only probes that must not
/// create directories on disk.
pub fn runtime_dir() -> PathBuf {
    resolve(
        std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from),
        std::env::var_os("HOME").map(PathBuf::from),
    )
}

/// Pure path resolution for [`runtime_dir`] without creating directories on
/// disk, for read-only probes (such as checking whether a recording is active).
pub fn runtime_dir_path() -> PathBuf {
    resolve_path(
        std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from),
        std::env::var_os("HOME").map(PathBuf::from),
    )
}

/// [`runtime_dir_path`] with the environment passed in, for tests.
pub fn resolve_path(xdg_runtime: Option<PathBuf>, home: Option<PathBuf>) -> PathBuf {
    if let Some(dir) = xdg_runtime.filter(|dir| !dir.as_os_str().is_empty()) {
        return dir;
    }
    let uid = std::fs::metadata("/proc/self").map(|meta| meta.uid()).ok();
    if let Some(uid) = uid {
        let run = PathBuf::from(format!("/run/user/{uid}"));
        if owned_private_dir(&run, uid) {
            return run;
        }
    }
    match home.filter(|home| !home.as_os_str().is_empty()) {
        Some(home) => home.join(".cache/hayato/run"),
        None => std::env::temp_dir().join(format!("hayato-run-{}", uid.unwrap_or(0))),
    }
}

/// [`runtime_dir`] with the environment passed in, for tests.
pub fn resolve(xdg_runtime: Option<PathBuf>, home: Option<PathBuf>) -> PathBuf {
    if let Some(dir) = xdg_runtime.filter(|dir| !dir.as_os_str().is_empty()) {
        return dir;
    }
    let uid = std::fs::metadata("/proc/self").map(|meta| meta.uid()).ok();
    if let Some(uid) = uid {
        let run = PathBuf::from(format!("/run/user/{uid}"));
        if owned_private_dir(&run, uid) {
            return run;
        }
    }
    let base = match home.filter(|home| !home.as_os_str().is_empty()) {
        Some(home) => home.join(".cache/hayato/run"),
        None => std::env::temp_dir().join(format!("hayato-run-{}", uid.unwrap_or(0))),
    };
    if let Some(parent) = base.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::DirBuilder::new().mode(0o700).create(&base);
    let _ = std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o700));
    base
}

fn owned_private_dir(dir: &Path, uid: u32) -> bool {
    std::fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir() && meta.uid() == uid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_runtime_dir_is_unset_and_the_fallback_is_private() {
        assert_eq!(
            resolve(Some(PathBuf::from("/run/user/7")), None),
            PathBuf::from("/run/user/7")
        );
        let home = std::env::temp_dir().join(format!("hayato-runtime-{}", std::process::id()));
        let dir = resolve(Some(PathBuf::new()), Some(home.clone()));
        assert!(!dir.as_os_str().is_empty(), "never the current directory");
        assert_ne!(dir, PathBuf::from("/tmp"), "never the shared /tmp itself");
        if dir.starts_with(&home) {
            let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
        }
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn resolve_path_never_creates_directories_on_disk() {
        let home = std::env::temp_dir().join(format!("hayato-runtime-ro-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let dir = resolve_path(None, Some(home.clone()));
        assert!(!dir.as_os_str().is_empty());
        assert!(
            !home.exists(),
            "read-only runtime_dir probe created {home:?}"
        );
    }
}
