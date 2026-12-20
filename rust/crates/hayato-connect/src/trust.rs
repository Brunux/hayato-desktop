//! Persistent trusted-device store (`~/.config/hayato/connect/devices.json`)
//! with mode `0600` atomic writes. `DeviceCapabilities` is stored per device and
//! enforced across every Web App HTTP/WS and KDE Connect handler (G-003).
//!
//! `PairThrottle` is the per-address back-off for pairing prompts.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::crypto::{mint_device_secret, sha256_hex};
use hayato_share::server::{constant_time_eq, generate_token};

fn default_cap_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceCapabilities {
    #[serde(default = "default_cap_true")]
    pub files: bool,
    #[serde(default = "default_cap_true")]
    pub clipboard: bool,
    #[serde(default = "default_cap_true")]
    pub links: bool,
    #[serde(default = "default_cap_true")]
    pub media: bool,
    #[serde(default = "default_cap_true")]
    pub camera: bool,
    #[serde(default = "default_cap_true")]
    pub notifications: bool,
    #[serde(default = "default_cap_true")]
    pub folder_sync: bool,
    #[serde(default = "default_cap_true")]
    pub input: bool,
    #[serde(default = "default_cap_true")]
    pub run_command: bool,
}

impl Default for DeviceCapabilities {
    fn default() -> Self {
        Self {
            files: true,
            clipboard: true,
            links: true,
            media: true,
            camera: true,
            notifications: true,
            folder_sync: true,
            input: true,
            run_command: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustedDevice {
    pub id: String,
    pub name: String,
    pub user_agent: String,
    pub secret_hash: String,
    #[serde(default = "default_protocol")]
    pub protocol: String,
    #[serde(default)]
    pub cert_fp: String,
    pub paired_at: u64,
    pub last_seen: u64,
    #[serde(default)]
    pub capabilities: DeviceCapabilities,
}

fn default_protocol() -> String {
    "webapp".to_string()
}

#[derive(Default, Serialize, Deserialize)]
struct PersistedStore {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    devices: Vec<TrustedDevice>,
}

fn default_version() -> u32 {
    1
}

pub struct TrustStore {
    path: PathBuf,
    devices: Vec<TrustedDevice>,
}

impl TrustStore {
    pub fn default_path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| {
                let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
                PathBuf::from(home).join(".config")
            })
            .join("hayato/connect/devices.json")
    }

    pub fn load_default() -> Self {
        Self::load_from(Self::default_path())
    }

    pub fn load_from(path: PathBuf) -> Self {
        let devices = match fs::read_to_string(&path) {
            Ok(s) if s.trim().is_empty() => Vec::new(),
            Ok(s) => match serde_json::from_str::<PersistedStore>(&s) {
                Ok(p) => p.devices,
                Err(_) => {
                    let _ = hayato_theme::store::keep_unparseable(&path);
                    Vec::new()
                }
            },
            Err(_) => Vec::new(),
        };
        Self { path, devices }
    }

    pub fn devices(&self) -> &[TrustedDevice] {
        &self.devices
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn save(&self) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create trust dir: {e}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
            }
        }
        let payload = PersistedStore {
            version: 1,
            devices: self.devices.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&payload)
            .map_err(|e| format!("serialize trust store: {e}"))?;
        hayato_theme::store::write_atomic_bytes_mode(&self.path, &bytes, Some(0o600))
            .map_err(|e| format!("commit trust store: {e}"))?;
        Ok(())
    }

    /// Create and persist a newly paired trusted device, returning `(device, raw_secret)`.
    pub fn pair_device(
        &mut self,
        name: &str,
        user_agent: &str,
    ) -> Result<(TrustedDevice, String), String> {
        let now = now_epoch();
        let id = format!("dev-{}", &generate_token()[..16]);
        let secret = mint_device_secret();
        let dev = TrustedDevice {
            id,
            name: name.trim().to_string(),
            user_agent: user_agent.trim().to_string(),
            secret_hash: sha256_hex(secret.as_bytes()),
            protocol: "webapp".to_string(),
            cert_fp: String::new(),
            paired_at: now,
            last_seen: now,
            capabilities: DeviceCapabilities::default(),
        };
        self.devices.push(dev.clone());
        self.save()?;
        Ok((dev, secret))
    }

    /// Persist a KDE Connect peer keyed by `device_id` and its pinned TLS certificate SHA-256 hex.
    pub fn pair_kde_device(
        &mut self,
        device_id: &str,
        name: &str,
        device_type: &str,
        cert_fp: &str,
    ) -> Result<TrustedDevice, String> {
        let now = now_epoch();
        self.devices.retain(|d| d.id != device_id);
        let dev = TrustedDevice {
            id: device_id.to_string(),
            name: name.trim().to_string(),
            user_agent: format!("KDE Connect ({})", device_type.trim()),
            secret_hash: String::new(),
            protocol: "kdeconnect".to_string(),
            cert_fp: cert_fp.to_ascii_lowercase(),
            paired_at: now,
            last_seen: now,
            capabilities: DeviceCapabilities::default(),
        };
        self.devices.push(dev.clone());
        self.save()?;
        Ok(dev)
    }

    pub fn verify_kde(&self, id: &str, cert_fp: &str) -> Option<&TrustedDevice> {
        let low = cert_fp.to_ascii_lowercase();
        self.devices.iter().find(|d| {
            d.protocol == "kdeconnect"
                && d.id == id
                && !d.cert_fp.is_empty()
                && constant_time_eq(d.cert_fp.as_bytes(), low.as_bytes())
        })
    }

    pub fn verify(&self, id: &str, raw_secret: &str) -> Option<&TrustedDevice> {
        let got_hash = sha256_hex(raw_secret.as_bytes());
        self.devices
            .iter()
            .find(|d| d.id == id && constant_time_eq(d.secret_hash.as_bytes(), got_hash.as_bytes()))
    }

    pub fn capabilities_for(&self, id: &str) -> Option<DeviceCapabilities> {
        self.devices
            .iter()
            .find(|d| d.id == id)
            .map(|d| d.capabilities.clone())
    }

    #[cfg(test)]
    pub fn set_capabilities(&mut self, id: &str, caps: DeviceCapabilities) -> bool {
        if let Some(d) = self.devices.iter_mut().find(|d| d.id == id) {
            d.capabilities = caps;
            let _ = self.save();
            true
        } else {
            false
        }
    }

    pub fn touch(&mut self, id: &str) {
        if let Some(d) = self.devices.iter_mut().find(|d| d.id == id) {
            d.last_seen = now_epoch();
            let _ = self.save();
        }
    }

    pub fn unpair(&mut self, id: &str) -> Result<bool, String> {
        let before = self.devices.len();
        self.devices.retain(|d| d.id != id);
        if self.devices.len() != before {
            self.save()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }
}

/// First back-off after a denied or expired pairing prompt; doubles per repeat.
const PAIR_BACKOFF_BASE_SECS: u64 = 10;
const PAIR_BACKOFF_MAX_SECS: u64 = 300;

/// Per-address cool-down for pairing prompts, so one LAN host cannot keep the
/// desktop's single approval slot busy or train the person to click Approve.
#[derive(Default)]
pub struct PairThrottle {
    entries: HashMap<String, (u32, Instant)>,
}

impl PairThrottle {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `key` (the peer's IP) may raise a new prompt at `now`.
    pub fn allowed(&self, key: &str, now: Instant) -> bool {
        match self.entries.get(key) {
            Some((_, until)) => now >= *until,
            None => true,
        }
    }

    /// A prompt from `key` was denied or timed out: back off 10 s, 20 s, … 5 min.
    pub fn record_denied(&mut self, key: &str, now: Instant) {
        if self.entries.len() > 256 {
            self.entries.retain(|_, (_, until)| *until > now);
        }
        let entry = self.entries.entry(key.to_string()).or_insert((0, now));
        entry.0 = entry.0.saturating_add(1);
        let shift = (entry.0 - 1).min(5);
        let secs = (PAIR_BACKOFF_BASE_SECS << shift).min(PAIR_BACKOFF_MAX_SECS);
        entry.1 = now + Duration::from_secs(secs);
    }

    /// An approved pairing clears the address's history.
    pub fn record_approved(&mut self, key: &str) {
        self.entries.remove(key);
    }
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn trust_store_pairs_verifies_persists_0600_and_unpairs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("devices.json");
        let mut store = TrustStore::load_from(path.clone());
        let (dev, secret) = store.pair_device("Pixel 8", "Android 15 · Chrome").unwrap();
        assert_eq!(store.devices().len(), 1);
        assert!(store.verify(&dev.id, &secret).is_some());
        assert!(store.verify(&dev.id, "wrong-secret").is_none());

        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        let mut reloaded = TrustStore::load_from(path);
        assert!(reloaded.verify(&dev.id, &secret).is_some());
        assert!(reloaded.unpair(&dev.id).unwrap());
        assert!(reloaded.devices().is_empty());
    }

    #[test]
    fn kde_trust_rejects_a_peer_presenting_another_certificate() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = TrustStore::load_from(dir.path().join("devices.json"));
        store
            .pair_kde_device("phone-1", "Pixel", "phone", "AABBCC")
            .unwrap();
        assert!(store.verify_kde("phone-1", "aabbcc").is_some());
        assert!(store.verify_kde("phone-1", "ddeeff").is_none());
        assert!(store.verify_kde("phone-2", "aabbcc").is_none());
    }

    #[test]
    fn pair_throttle_backs_off_per_address_and_clears_on_approval() {
        let t0 = Instant::now();
        let mut th = PairThrottle::new();
        assert!(th.allowed("10.0.0.5", t0));
        th.record_denied("10.0.0.5", t0);
        assert!(!th.allowed("10.0.0.5", t0 + Duration::from_secs(9)));
        assert!(th.allowed("10.0.0.5", t0 + Duration::from_secs(10)));
        assert!(th.allowed("10.0.0.6", t0), "other hosts are not affected");
        th.record_denied("10.0.0.5", t0);
        assert!(!th.allowed("10.0.0.5", t0 + Duration::from_secs(19)));
        for _ in 0..10 {
            th.record_denied("10.0.0.5", t0);
        }
        assert!(!th.allowed("10.0.0.5", t0 + Duration::from_secs(299)));
        assert!(th.allowed("10.0.0.5", t0 + Duration::from_secs(300)));
        th.record_approved("10.0.0.5");
        assert!(th.allowed("10.0.0.5", t0));
    }

    #[test]
    fn old_capability_json_defaults_new_input_and_run_command_fields() {
        let caps: DeviceCapabilities = serde_json::from_str(
            r#"{"files":false,"clipboard":true,"links":true,"media":true,"camera":true,"notifications":true,"folder_sync":true}"#,
        )
        .unwrap();
        assert!(!caps.files);
        assert!(caps.input);
        assert!(caps.run_command);
    }

    #[test]
    fn corrupt_trust_store_is_preserved_as_bad_instead_of_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("devices.json");
        fs::write(&path, "{not-valid-json").unwrap();

        let mut store = TrustStore::load_from(path.clone());
        assert!(store.devices().is_empty());
        let bad = path.with_file_name("devices.json.bad");
        assert_eq!(fs::read_to_string(&bad).unwrap(), "{not-valid-json");

        store.pair_device("Phone", "UA").unwrap();
        let reloaded = TrustStore::load_from(path);
        assert_eq!(reloaded.devices().len(), 1);
        assert_eq!(fs::read_to_string(&bad).unwrap(), "{not-valid-json");
    }
}
