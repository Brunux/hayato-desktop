//! **Hayato Connect** (`hayato connect` / `hayato-connect`): opt-in,
//! zero-daemon encrypted phone-to-computer workspace extending Hayato Share.
//!
//! Runs strictly while the Connect window is open (`Drop` tears down the
//! TLS/WSS server, discovery scanner, and clipboard watcher cleanly).

pub mod alerts;
pub mod camera;
pub mod crypto;
pub mod kdeconnect;
pub mod media;
pub mod screen;
pub mod server;
pub mod sync;
pub mod trust;

pub use screen::{ConnectRequest, ConnectScreen};

/// Tell Waybar to refresh its Hayato Connect indicator (`RTMIN+8`).
pub fn signal_bar() {
    let _ = std::process::Command::new("pkill")
        .args(["-RTMIN+8", "waybar"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}
