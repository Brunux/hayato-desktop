//! Pure rules for the Steam downloader: app ID links, depot selection, the
//! download folder layout, and the marker that describes a partial install.
//!
//! Everything here is data-in, data-out so the tests can drive it with a
//! fixture from PICS and a temporary home instead of the network.

use std::fs;
use std::path::{Path, PathBuf};

use hayato_ui::ColorRole;
use serde::{Deserialize, Serialize};
use steamroom::types::key_value::{KeyValue, KvValue};

/// Where every game goes, under the person's home: `~/Downloads/steam/<id>`.
pub const LIBRARY_DIR: &str = "steam";
/// Marker beside the game's files, so the library can name and describe it.
pub const MARKER_FILE: &str = ".hayato-steam.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Linux,
    Windows,
    MacOs,
}

impl Platform {
    pub const ALL: [Platform; 3] = [Platform::Linux, Platform::Windows, Platform::MacOs];

    pub fn label(self) -> &'static str {
        match self {
            Platform::Linux => "Linux",
            Platform::Windows => "Windows",
            Platform::MacOs => "macOS",
        }
    }

    /// The name PICS puts in a depot's `config.oslist`.
    pub fn os_name(self) -> &'static str {
        match self {
            Platform::Linux => "linux",
            Platform::Windows => "windows",
            Platform::MacOs => "macos",
        }
    }

    pub fn slug(self) -> &'static str {
        self.os_name()
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug.trim().to_ascii_lowercase().as_str() {
            "linux" => Some(Platform::Linux),
            "windows" => Some(Platform::Windows),
            "macos" | "mac" | "osx" => Some(Platform::MacOs),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Platform::Linux => Platform::Windows,
            Platform::Windows => Platform::MacOs,
            Platform::MacOs => Platform::Linux,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Platform::Linux => Platform::MacOs,
            Platform::Windows => Platform::Linux,
            Platform::MacOs => Platform::Windows,
        }
    }
}

/// Read a Steam app ID out of a bare number, a store link, a SteamDB link or a
/// `steam://` URL. Anything else is an error that says what is accepted.
pub fn parse_app_id(input: &str) -> Result<u32, String> {
    let text = input.trim();
    if text.is_empty() {
        return Err("Enter a Steam app ID (for example 480) or a Steam store link".into());
    }
    if text.chars().all(|c| c.is_ascii_digit()) {
        return valid_id(text, text);
    }
    let lower = text.to_ascii_lowercase();
    for marker in ["/app/", "/appid/", "/rungameid/", "/install/", "appid="] {
        if let Some(pos) = lower.find(marker) {
            let digits: String = lower[pos + marker.len()..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if !digits.is_empty() {
                return valid_id(&digits, text);
            }
        }
    }
    Err("That is not a Steam app ID or store link — paste a link like https://store.steampowered.com/app/480/".into())
}

fn valid_id(digits: &str, original: &str) -> Result<u32, String> {
    let id: u32 = digits
        .parse()
        .map_err(|_| format!("“{original}” is not a valid Steam app ID"))?;
    if id == 0 {
        return Err("Steam app IDs start at 1".into());
    }
    Ok(id)
}

/// One depot chosen for a download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedDepot {
    pub depot_id: u32,
    pub manifest_id: u64,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub download_size: Option<u64>,
}

/// The app's metadata as the confirmation card shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppMeta {
    pub app_id: u32,
    pub name: String,
    pub app_type: Option<String>,
    pub depots: Vec<SelectedDepot>,
    pub total_size: u64,
    pub total_download: u64,
    /// The platform's depots existed, but only for other operating systems.
    pub other_platform_only: bool,
}

/// Parse PICS product-info text KV and pick the depots that belong to `platform`.
///
/// A depot is included when it is a real depot of this app (not shared from
/// another app), has a `public` manifest, its `oslist` is empty or matches the
/// platform, and its language is absent or English.
pub fn select_depots(
    app_id: u32,
    key_values_text: &str,
    platform: Platform,
) -> Result<AppMeta, String> {
    let kv = KeyValue::from_text(key_values_text)
        .map_err(|error| format!("Steam returned unreadable app metadata: {error}"))?;
    let root = app_kv_root(&kv, app_id);
    let Some(depots_kv) = root.get("depots") else {
        return Err(format!("Steam has no metadata for app {app_id}"));
    };
    let name = root
        .get("common")
        .and_then(|common| common.get("name"))
        .and_then(kv_str)
        .unwrap_or_else(|| format!("Steam app {app_id}"));
    let app_type = root
        .get("common")
        .and_then(|common| common.get("type"))
        .and_then(kv_str);

    let mut depots = Vec::new();
    let mut other_platform_only = false;
    if let KvValue::Children(map) = &depots_kv.value {
        for (key, depot) in map {
            let Ok(depot_id) = key.parse::<u32>() else {
                continue;
            };
            if depot_id == 0 {
                continue;
            }
            if depot.get("sharedinstall").is_some() || depot.get("depotfromapp").is_some() {
                continue;
            }
            let Some((manifest_id, size, download_size)) = public_manifest(depot) else {
                continue;
            };
            let config = depot.get("config");
            let os_list: Vec<String> = config
                .and_then(|cfg| cfg.get("oslist"))
                .and_then(kv_str)
                .map(|value| {
                    value
                        .split(',')
                        .map(|os| os.trim().to_string())
                        .filter(|os| !os.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            if !os_list.is_empty()
                && !os_list
                    .iter()
                    .any(|os| os.eq_ignore_ascii_case(platform.os_name()))
            {
                other_platform_only = true;
                continue;
            }
            if let Some(language) = config.and_then(|cfg| cfg.get("language")).and_then(kv_str) {
                if !language.eq_ignore_ascii_case("english") {
                    continue;
                }
            }
            depots.push(SelectedDepot {
                depot_id,
                manifest_id,
                name: depot.get("name").and_then(kv_str),
                size,
                download_size,
            });
        }
    }
    depots.sort_by_key(|d| d.depot_id);
    if depots.is_empty() {
        let why = if other_platform_only {
            format!(
                "{name} has no {} depots — choose another platform",
                platform.label()
            )
        } else {
            format!(
                "{name} published no downloadable public depots for {}",
                platform.label()
            )
        };
        return Err(why);
    }
    let total_size = depots.iter().filter_map(|d| d.size).sum();
    let total_download = depots.iter().filter_map(|d| d.download_size).sum();
    Ok(AppMeta {
        app_id,
        name,
        app_type,
        depots,
        total_size,
        total_download,
        other_platform_only,
    })
}

fn kv_str(value: &KeyValue) -> Option<String> {
    value
        .as_str()
        .map(str::to_owned)
        .or_else(|| value.as_i32().map(|n| n.to_string()))
        .or_else(|| value.as_u64().map(|n| n.to_string()))
}

fn kv_u64(value: &KeyValue) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_i32().and_then(|n| u64::try_from(n).ok()))
        .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
}

/// `manifests/public` is either a branch map (`gid`, `size`, `download`) or a
/// bare manifest id string.
fn public_manifest(depot: &KeyValue) -> Option<(u64, Option<u64>, Option<u64>)> {
    let public = depot.get("manifests")?.get("public")?;
    if let Some(id) = public.as_str().and_then(|text| text.trim().parse().ok()) {
        return Some((id, None, None));
    }
    let manifest_id = public.get("gid").and_then(kv_u64)?;
    let size = public.get("size").and_then(kv_u64);
    let download_size = public.get("download").and_then(kv_u64);
    Some((manifest_id, size, download_size))
}

/// Product-info trees arrive either already unwrapped (`"common"`, `"depots"`)
/// or wrapped in `"appinfo" { "<id>" { ... } }`. Find the app's node in either.
fn app_kv_root(kv: &KeyValue, app_id: u32) -> &KeyValue {
    let id = app_id.to_string();
    if let Some(app) = kv.get(&id) {
        if app.get("common").is_some() || app.get("depots").is_some() {
            return app;
        }
    }
    if let Some(appinfo) = kv.get("appinfo") {
        if let Some(entry) = appinfo.get(&id) {
            return entry;
        }
        if appinfo.get("common").is_some() || appinfo.get("depots").is_some() {
            return appinfo;
        }
    }
    kv
}

/// Format bytes the way a person reads them (`1.8 MB`, `23.4 GB`).
pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 100.0 || value.fract() < 0.05 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// The person's home directory from the environment (`HOME`).
pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// `~/Downloads/steam`.
pub fn library_dir(home: &Path) -> PathBuf {
    home.join("Downloads").join(LIBRARY_DIR)
}

/// `~/Downloads/steam/<app-id>`.
pub fn app_dir(home: &Path, app_id: u32) -> PathBuf {
    library_dir(home).join(app_id.to_string())
}

/// The small JSON file written next to the downloaded files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallMarker {
    pub app_id: u32,
    pub name: String,
    pub platform: String,
    /// `downloading`, `complete`, or `partial`.
    pub status: String,
    #[serde(default)]
    pub depots: Vec<MarkerDepot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkerDepot {
    pub depot_id: u32,
    pub manifest_id: u64,
}

impl InstallMarker {
    pub fn new(app_id: u32, name: impl Into<String>, platform: Platform, status: &str) -> Self {
        Self {
            app_id,
            name: name.into(),
            platform: platform.slug().to_string(),
            status: status.to_string(),
            depots: Vec::new(),
        }
    }

    pub fn with_depots(mut self, depots: Vec<SelectedDepot>) -> Self {
        self.depots = depots
            .into_iter()
            .map(|d| MarkerDepot {
                depot_id: d.depot_id,
                manifest_id: d.manifest_id,
            })
            .collect();
        self
    }
}

/// Write the marker atomically, replacing any old one.
pub fn write_marker(dir: &Path, marker: &InstallMarker) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let json = serde_json::to_string_pretty(marker)
        .map_err(|e| format!("Could not encode install marker: {e}"))?;
    let final_path = dir.join(MARKER_FILE);
    let temp_path = dir.join(format!("{MARKER_FILE}.tmp-{}", std::process::id()));
    fs::write(&temp_path, json)
        .map_err(|e| format!("Could not write {}: {e}", temp_path.display()))?;
    fs::rename(&temp_path, &final_path).map_err(|e| {
        let _ = fs::remove_file(&temp_path);
        format!("Could not save {}: {e}", final_path.display())
    })
}

/// Read a marker, or `None` when it is absent or not ours.
pub fn read_marker(dir: &Path) -> Option<InstallMarker> {
    let text = fs::read_to_string(dir.join(MARKER_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Change the status of an existing marker, or write a minimal one.
pub fn set_marker_status(
    dir: &Path,
    app_id: u32,
    name: &str,
    platform: Platform,
    status: &str,
    depots: Option<Vec<SelectedDepot>>,
) {
    let mut marker =
        read_marker(dir).unwrap_or_else(|| InstallMarker::new(app_id, name, platform, status));
    marker.status = status.to_string();
    if marker.name.trim().is_empty() {
        marker.name = name.to_string();
    }
    marker.platform = platform.slug().to_string();
    if let Some(depots) = depots {
        marker = marker.with_depots(depots);
    }
    let _ = write_marker(dir, &marker);
}

/// One folder under `~/Downloads/steam`, ready to draw in the library pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryEntry {
    pub app_id: u32,
    pub name: String,
    pub platform: String,
    pub status: String,
    pub dir: PathBuf,
}

impl LibraryEntry {
    /// A word for the status, never colour alone.
    pub fn status_label(&self) -> &'static str {
        match self.status.as_str() {
            "complete" => "ready",
            "downloading" => "downloading",
            "partial" => "partial",
            _ => "files on disk",
        }
    }

    pub fn status_role(&self) -> ColorRole {
        match self.status.as_str() {
            "complete" => ColorRole::Ok,
            "downloading" => ColorRole::Accent,
            "partial" => ColorRole::Warn,
            _ => ColorRole::Muted,
        }
    }
}

/// Scan `~/Downloads/steam` for app folders. Sorting is by name, then ID, so
/// the list is stable between frames and runs.
pub fn scan_library(root: &Path) -> Vec<LibraryEntry> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut library: Vec<LibraryEntry> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_dir() {
                return None;
            }
            let app_id: u32 = entry.file_name().to_string_lossy().parse().ok()?;
            if app_id == 0 {
                return None;
            }
            let marker = read_marker(&path);
            let (name, platform, status) = match marker {
                Some(m) => {
                    let platform = Platform::from_slug(&m.platform)
                        .map(Platform::label)
                        .unwrap_or("Unknown");
                    let name = if m.name.trim().is_empty() {
                        format!("Steam app {app_id}")
                    } else {
                        m.name
                    };
                    (name, platform.to_string(), m.status)
                }
                None => (
                    format!("Steam app {app_id}"),
                    "Unknown".to_string(),
                    "files".to_string(),
                ),
            };
            Some(LibraryEntry {
                app_id,
                name,
                platform,
                status,
                dir: path,
            })
        })
        .collect();
    library.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then(a.app_id.cmp(&b.app_id))
    });
    library
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPACEWAR_KV: &str = r#"
"480"
{
    "common" { "name" "Spacewar" "type" "game" }
    "depots"
    {
        "branches" { "public" { "buildid" "1" } }
        "481"
        {
            "name" "Spacewar Content"
            "config" { "oslist" "linux" "osarch" "64" }
            "manifests" { "public" { "gid" "1234" "size" "2048" "download" "1024" } }
        }
        "482"
        {
            "name" "Spacewar Windows"
            "config" { "oslist" "windows" }
            "manifests" { "public" { "gid" "2345" "size" "4096" "download" "2048" } }
        }
        "483"
        {
            "name" "Spacewar French"
            "config" { "oslist" "linux" "language" "french" }
            "manifests" { "public" { "gid" "3456" } }
        }
        "484"
        {
            "depotfromapp" "440"
            "manifests" { "public" { "gid" "4567" } }
        }
        "485"
        {
            "name" "Spacewar English"
            "config" { "oslist" "linux" "language" "english" }
            "manifests" { "public" "5678" }
        }
    }
}
"#;

    #[test]
    fn app_ids_come_from_numbers_and_links() {
        assert_eq!(parse_app_id("480").unwrap(), 480);
        assert_eq!(
            parse_app_id("  https://store.steampowered.com/app/480/Spacewar/ ").unwrap(),
            480
        );
        assert_eq!(parse_app_id("https://steamdb.info/app/440/").unwrap(), 440);
        assert_eq!(
            parse_app_id("steam://rungameid/1245620").unwrap(),
            1_245_620
        );
        assert_eq!(
            parse_app_id("https://store.steampowered.com/app/480?appid=99").unwrap(),
            480
        );
        assert!(parse_app_id("").is_err());
        assert!(parse_app_id("spacewar").is_err());
        assert!(parse_app_id("0").is_err());
        assert!(parse_app_id("https://example.com/").is_err());
    }

    #[test]
    fn depots_are_filtered_by_platform_language_and_public_manifest() {
        let linux = select_depots(480, SPACEWAR_KV, Platform::Linux).unwrap();
        assert_eq!(linux.name, "Spacewar");
        assert_eq!(
            linux.depots.iter().map(|d| d.depot_id).collect::<Vec<_>>(),
            vec![481, 485]
        );
        assert_eq!(linux.total_size, 2048);
        assert_eq!(linux.total_download, 1024);

        let windows = select_depots(480, SPACEWAR_KV, Platform::Windows).unwrap();
        assert_eq!(
            windows
                .depots
                .iter()
                .map(|d| d.depot_id)
                .collect::<Vec<_>>(),
            vec![482]
        );

        let macos = select_depots(480, SPACEWAR_KV, Platform::MacOs).unwrap_err();
        assert!(macos.contains("macOS"), "{macos}");
    }

    #[test]
    fn wrapped_appinfo_tree_is_accepted_too() {
        let wrapped = format!("\"appinfo\"\n{{\n{SPACEWAR_KV}\n}}");
        let linux = select_depots(480, &wrapped, Platform::Linux).unwrap();
        assert_eq!(linux.depots.len(), 2);
    }

    #[test]
    fn library_layout_and_marker_round_trip() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let dir = app_dir(home, 480);
        assert_eq!(dir, home.join("Downloads/steam/480"));
        let marker =
            InstallMarker::new(480, "Spacewar", Platform::Linux, "complete").with_depots(vec![
                SelectedDepot {
                    depot_id: 481,
                    manifest_id: 1234,
                    name: Some("Spacewar Content".into()),
                    size: Some(2048),
                    download_size: Some(1024),
                },
            ]);
        write_marker(&dir, &marker).unwrap();
        let library = scan_library(&library_dir(home));
        assert_eq!(library.len(), 1);
        assert_eq!(library[0].app_id, 480);
        assert_eq!(library[0].name, "Spacewar");
        assert_eq!(library[0].platform, "Linux");
        assert_eq!(library[0].status_label(), "ready");
        assert_eq!(library[0].status_role(), ColorRole::Ok);

        set_marker_status(&dir, 480, "Spacewar", Platform::Linux, "partial", None);
        let library = scan_library(&library_dir(home));
        assert_eq!(library[0].status_label(), "partial");
    }

    #[test]
    fn human_bytes_reads_in_binary_units() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(1536), "1.5 KB");
        assert_eq!(human_bytes(1_905_855), "1.8 MB");
        assert_eq!(human_bytes(23 * 1024 * 1024 * 1024), "23 GB");
    }
}
