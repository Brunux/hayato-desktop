//! The Steam refresh token Hayato keeps after a QR sign-in.
//!
//! One file under Hayato's own state directory (`~/.local/state/hayato/steam.json`),
//! written atomically with mode `0600`. Passwords are never stored; only the
//! account name and the refresh token Steam issued to this device.

use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::paths::Paths;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamAccount {
    pub account: String,
    pub refresh_token: String,
}

impl SteamAccount {
    pub fn new(account: impl Into<String>, refresh_token: impl Into<String>) -> Self {
        Self {
            account: account.into(),
            refresh_token: refresh_token.into(),
        }
    }
}

/// `~/.local/state/hayato/steam.json` (or the `XDG_STATE_HOME` equivalent).
pub fn default_path() -> Option<PathBuf> {
    Paths::from_process()
        .ok()
        .map(|paths| paths.state.join("steam.json"))
}

/// A path in a directory, for tests that should not touch the real state.
pub fn state_path(state_dir: &Path) -> PathBuf {
    state_dir.join("steam.json")
}

pub fn load_from(path: &Path) -> Result<Option<SteamAccount>, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "Could not read saved Steam sign-in {}: {error}",
                path.display()
            ));
        }
    };
    let account: SteamAccount = serde_json::from_str(&text).map_err(|error| {
        format!(
            "Saved Steam sign-in {} is not readable: {error}",
            path.display()
        )
    })?;
    if account.account.trim().is_empty() || account.refresh_token.trim().is_empty() {
        return Err(format!(
            "Saved Steam sign-in {} is incomplete",
            path.display()
        ));
    }
    Ok(Some(account))
}

/// Write the token file atomically and keep it readable only by this user.
pub fn save_to(path: &Path, account: &SteamAccount) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(account)
        .map_err(|e| format!("Could not encode saved Steam sign-in: {e}"))?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("steam.json");
    let temp = path.with_file_name(format!(".{file_name}.tmp-{}", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&temp)
        .map_err(|e| format!("Could not write {}: {e}", temp.display()))?;
    if let Err(error) = file
        .write_all(json.as_bytes())
        .and_then(|()| file.sync_all())
    {
        let _ = fs::remove_file(&temp);
        return Err(format!("Could not write {}: {error}", temp.display()));
    }
    drop(file);
    // `mode` applies only when the file is created; make the permission explicit
    // on every write so a pre-existing temp file cannot weaken it.
    let _ = fs::set_permissions(&temp, fs::Permissions::from_mode(0o600));
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(format!("Could not save {}: {error}", path.display()));
    }
    Ok(())
}

/// Remove the saved token (used by tests and a future sign-out row).
pub fn clear_at(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_file_round_trips_and_is_private() {
        let temp = tempfile::tempdir().unwrap();
        let path = state_path(&temp.path().join("state"));
        assert_eq!(load_from(&path).unwrap(), None);

        let account = SteamAccount::new("brunux", "refresh-token-value");
        save_to(&path, &account).unwrap();
        assert_eq!(load_from(&path).unwrap(), Some(account.clone()));
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "token file mode was {mode:o}");

        // Overwriting stays private.
        save_to(&path, &SteamAccount::new("other", "token2")).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "token file mode was {mode:o}");
    }

    #[test]
    fn malformed_token_file_is_an_error_not_a_silent_anonymous_login() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("steam.json");
        fs::write(&path, "{not json").unwrap();
        assert!(load_from(&path).is_err());
        fs::write(&path, r#"{"account":"", "refresh_token":"x"}"#).unwrap();
        assert!(load_from(&path).is_err());
    }
}
