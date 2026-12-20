//! Shared LAN HTTP server, LocalSend v2 discovery/push, and payload types
//! backing both **Hayato Share** and **Hayato Connect** (single source of
//! truth; `openssl` is used solely for LocalSend HTTPS cert-fingerprint pinning).

pub mod localsend;
pub mod payload;
pub mod server;

pub use payload::{SharePayload, SharePreset, ShareSource, directory_size_bytes};
