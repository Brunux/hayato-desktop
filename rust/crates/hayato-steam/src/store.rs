//! The Steam refresh token Hayato keeps after a QR sign-in.
//!
//! One file under Hayato's own state directory (`~/.local/state/hayato/steam.json`),
//! written atomically with mode `0600` via [`hayato_theme::store::write_atomic_mode`].
//! Passwords are never stored; only the account name and refresh token issued
//! to this device.

use std::fs;
use std::path::{Path, PathBuf};

use hayato_theme::xdg::Paths;
use serde::{Deserialize, Serialize};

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
    let json = serde_json::to_string_pretty(account)
        .map_err(|e| format!("Could not encode saved Steam sign-in: {e}"))?;
    hayato_theme::store::write_atomic_mode(path, &format!("{json}\n"), 0o600)
        .map_err(|e| format!("Could not save {}: {e}", path.display()))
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

    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn token_file_round_trips_and_is_private() {
        let temp = tempfile::tempdir().unwrap();
        let path = state_path(&temp.path().join("state"));
        assert_eq!(load_from(&path).unwrap(), None);

        let account = SteamAccount::new("brunux", "refresh-token-value");
        save_to(&path, &account).unwrap();
        assert_eq!(load_from(&path).unwrap(), Some(account.clone()));
        #[cfg(unix)]
        {
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "token file mode was {mode:o}");
        }

        // Overwriting an existing 0644 file stays private (0600).
        #[cfg(unix)]
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        save_to(&path, &SteamAccount::new("other", "token2")).unwrap();
        #[cfg(unix)]
        {
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "token file mode was {mode:o}");
        }
    }

    #[test]
    fn malformed_token_file_is_an_error_not_a_silent_anonymous_login() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("steam.json");
        fs::write(&path, "{not json").unwrap();
        assert!(load_from(&path).is_err());
        fs::write(&path, r#"{"account":"", "refresh_token":"x"}"#).unwrap();
        assert!(load_from(&path).is_err());
        fs::write(&path, r#"{"account":"user", "refresh_token":"   "}"#).unwrap();
        assert!(load_from(&path).is_err());
    }

    #[test]
    fn clear_at_ignores_missing_file_and_removes_existing() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("steam.json");
        assert!(clear_at(&path).is_ok());
        save_to(&path, &SteamAccount::new("u", "t")).unwrap();
        assert!(path.is_file());
        clear_at(&path).unwrap();
        assert!(!path.exists());
    }
}
