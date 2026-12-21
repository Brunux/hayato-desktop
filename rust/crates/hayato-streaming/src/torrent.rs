//! Managed `aria2c` torrent & magnet streaming backend.
//!
//! Spawns a single ephemeral `aria2c` process bound to `127.0.0.1` with a
//! `0600` temp config containing a `/dev/urandom` `rpc-secret` (never in
//! `argv`), `--seed-time=0`, `--file-allocation=none`, and
//! `--bt-prioritize-piece=head=32M,tail=2M`. Session data lives in
//! `~/.cache/hayato/torrents/<session-id>/` (`0700`) and is deleted on stop,
//! cancel, timeout, failure, or `Drop`.

use std::fs::{self, OpenOptions};
use std::io::Read;
use std::net::TcpListener;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::http;
use crate::media;
use crate::subtitles;

pub const METADATA_TIMEOUT: Duration = Duration::from_secs(60);
pub const NO_PEERS_WARN_AFTER: Duration = Duration::from_secs(15);
pub const PIECE_WAIT_TIMEOUT: Duration = Duration::from_secs(30);
const MIN_HEAD_BUFFER_BYTES: u64 = 4 * 1024 * 1024;
const MAX_HEAD_BUFFER_BYTES: u64 = 8 * 1024 * 1024;
const MAX_TORRENT_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TorrentInput {
    File(PathBuf),
    Magnet(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MagnetInfo {
    pub infohash: String,
    pub display_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TorrentFileInfo {
    /// 1-based aria2c file index.
    pub index: usize,
    pub path: PathBuf,
    pub rel_path: String,
    pub length: u64,
    pub completed_length: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TorrentVideoEntry {
    pub file_index: usize,
    pub path: PathBuf,
    pub rel_path: String,
    pub display_name: String,
    pub length: u64,
    pub is_sample: bool,
    pub sub_indices: Vec<usize>,
    pub sub_paths: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TorrentMetadata {
    pub name: String,
    pub infohash: String,
    pub total_length: u64,
    pub videos: Vec<TorrentVideoEntry>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TorrentStats {
    pub download_speed: u64,
    pub peers: u32,
    pub seeders: u32,
    pub completed_length: u64,
    pub total_length: u64,
    pub buffer_fraction: Option<u32>,
    pub eta_secs: Option<u64>,
    pub status: String,
}

#[derive(Clone)]
pub struct ReadyTorrent {
    pub video_path: PathBuf,
    /// Present when backed by `hayato-torrent` (`librqbit`): loopback HTTP
    /// Range stream URL with native sequential piece prioritization & seeking.
    pub stream_url: Option<String>,
    pub title: String,
    pub infohash: String,
    pub skipped_sample: bool,
    pub sub_paths: Vec<PathBuf>,
    pub piece_waiter: PieceWaiter,
}

impl std::fmt::Debug for ReadyTorrent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReadyTorrent")
            .field("video_path", &self.video_path)
            .field("stream_url", &self.stream_url.as_ref().map(|_| "127.0.0.1"))
            .field("title", &self.title)
            .field("infohash", &self.infohash)
            .field("skipped_sample", &self.skipped_sample)
            .field("sub_paths", &self.sub_paths)
            .finish()
    }
}

/// Callback used by `MediaServer` to wait until the requested byte range of
/// a sparse growing torrent file has been downloaded by `aria2c`.
pub type PieceWaiter = Arc<dyn Fn(u64, u64, &AtomicBool) -> bool + Send + Sync>;

#[derive(Clone, Debug, Default)]
struct PieceState {
    piece_length: u64,
    num_pieces: usize,
    /// Raw decoded bitfield bytes (MSB first, matching BEP-3 / aria2c).
    bits: Vec<u8>,
    file_offset: u64,
    file_length: u64,
}

impl PieceState {
    fn from_hex(
        hex: &str,
        piece_length: u64,
        num_pieces: usize,
        file_offset: u64,
        file_length: u64,
    ) -> Self {
        Self {
            piece_length,
            num_pieces,
            bits: decode_hex(hex),
            file_offset,
            file_length,
        }
    }

    fn has_piece(&self, piece_idx: usize) -> bool {
        if piece_idx >= self.num_pieces {
            return false;
        }
        let byte_idx = piece_idx / 8;
        let bit_mask = 0x80u8 >> (piece_idx % 8);
        self.bits.get(byte_idx).is_some_and(|b| (b & bit_mask) != 0)
    }

    fn has_range(&self, rel_start: u64, len: u64) -> bool {
        if self.piece_length == 0 || self.bits.is_empty() || len == 0 {
            return false;
        }
        let abs_start = self.file_offset.saturating_add(rel_start);
        let max_end = self.file_offset.saturating_add(self.file_length);
        let abs_end = abs_start.saturating_add(len).min(max_end);
        if abs_end <= abs_start {
            return true;
        }
        let first = (abs_start / self.piece_length) as usize;
        let last = ((abs_end - 1) / self.piece_length) as usize;
        (first..=last).all(|p| self.has_piece(p))
    }

    fn contiguous_prefix_bytes(&self) -> u64 {
        if self.piece_length == 0 || self.file_length == 0 || self.bits.is_empty() {
            return 0;
        }
        let first = (self.file_offset / self.piece_length) as usize;
        let last = ((self.file_offset + self.file_length - 1) / self.piece_length) as usize;
        let mut have = 0u64;
        for p in first..=last {
            if !self.has_piece(p) {
                break;
            }
            let p_start = (p as u64) * self.piece_length;
            let p_end = p_start + self.piece_length;
            let overlap_start = p_start.max(self.file_offset);
            let overlap_end = p_end.min(self.file_offset + self.file_length);
            have = have.saturating_add(overlap_end.saturating_sub(overlap_start));
        }
        have
    }
}

pub fn is_torrent_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("torrent"))
}

pub fn is_magnet_uri(raw: &str) -> bool {
    raw.trim().to_ascii_lowercase().starts_with("magnet:?")
}

pub fn is_torrent_input(raw: &str) -> bool {
    let trimmed = raw.trim();
    is_magnet_uri(trimmed) || is_torrent_path(Path::new(trimmed))
}

pub fn parse_magnet(raw: &str) -> Option<MagnetInfo> {
    let trimmed = raw.trim();
    if !is_magnet_uri(trimmed) {
        return None;
    }
    let query = trimmed.split_once('?')?.1;
    let mut infohash = None;
    let mut display_name = None;
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        if k.eq_ignore_ascii_case("xt") {
            let low = v.to_ascii_lowercase();
            if let Some(hash) = low.strip_prefix("urn:btih:") {
                let clean: String = hash
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .collect();
                if !clean.is_empty() {
                    infohash = Some(clean);
                }
            }
        } else if k.eq_ignore_ascii_case("dn") && display_name.is_none() {
            let decoded = percent_decode_plus(v);
            let clean = decoded.trim();
            if !clean.is_empty() {
                display_name = Some(clean.to_string());
            }
        }
    }
    Some(MagnetInfo {
        infohash: infohash?,
        display_name,
    })
}

/// Redact all tracker/passkey/query parameters from a magnet URI for safe UI
/// and log display (`magnet · Sintel (2010) · btih:3a9f2c1b…`).
pub fn sanitize_magnet_display(raw: &str) -> String {
    match parse_magnet(raw) {
        Some(info) => {
            let short_hash = short_infohash(&info.infohash);
            match info.display_name {
                Some(name) => {
                    let parsed = subtitles::parse_media_info(&name);
                    format!("magnet · {} · btih:{short_hash}", parsed.display_title())
                }
                None => format!("magnet · btih:{short_hash}"),
            }
        }
        None => "magnet link".into(),
    }
}

pub fn short_infohash(hash: &str) -> String {
    if hash.chars().count() > 8 {
        let prefix: String = hash.chars().take(8).collect();
        format!("{prefix}…")
    } else {
        hash.to_string()
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.1} GB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_speed(bytes_per_sec: u64) -> String {
    format!("{}/s", format_bytes(bytes_per_sec))
}

pub fn is_sample_or_extra(rel_path: &str, size: u64, max_size: u64) -> bool {
    let low = rel_path.to_ascii_lowercase();
    let looks_like_extra = low.contains("/sample")
        || low.contains("/trailer")
        || low.contains("/extras/")
        || low.contains("/featurettes/")
        || Path::new(&low)
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|stem| {
                stem == "sample"
                    || stem.ends_with(".sample")
                    || stem.ends_with("-sample")
                    || stem == "trailer"
                    || stem.ends_with("-trailer")
            });
    looks_like_extra && (max_size == 0 || size.saturating_mul(10) < max_size)
}

pub fn match_bundled_subs(video_rel: &str, all_files: &[TorrentFileInfo]) -> Vec<(usize, PathBuf)> {
    let vpath = Path::new(video_rel);
    let stem = vpath
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if stem.is_empty() {
        return Vec::new();
    }
    let parent = vpath
        .parent()
        .map(|p| p.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let mut matches = Vec::new();
    for f in all_files {
        let low = f.rel_path.to_ascii_lowercase();
        if !low.ends_with(".srt") && !low.ends_with(".vtt") {
            continue;
        }
        let fp = Path::new(&low);
        let fstem = fp.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let fparent = fp
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let exact_or_prefix = fstem == stem || fstem.starts_with(&format!("{stem}."));
        let in_sibling_subs = fparent.ends_with("/subs")
            || fparent == "subs"
            || fparent.ends_with(&format!("/subs/{stem}"));
        if exact_or_prefix
            || (in_sibling_subs && (parent.is_empty() || fparent.starts_with(&parent)))
        {
            matches.push((f.index, f.path.clone()));
        }
    }
    matches
}

pub fn select_video_entries(files: &[TorrentFileInfo]) -> Vec<TorrentVideoEntry> {
    let videos_raw: Vec<&TorrentFileInfo> = files
        .iter()
        .filter(|f| subtitles::is_video_path(Path::new(&f.rel_path)))
        .collect();
    let max_size = videos_raw.iter().map(|f| f.length).max().unwrap_or(0);
    let mut out: Vec<TorrentVideoEntry> = videos_raw
        .into_iter()
        .map(|f| {
            let is_sample = is_sample_or_extra(&f.rel_path, f.length, max_size);
            let subs = match_bundled_subs(&f.rel_path, files);
            let sub_indices = subs.iter().map(|(i, _)| *i).collect();
            let sub_paths = subs.into_iter().map(|(_, p)| p).collect();
            let display_name = Path::new(&f.rel_path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| f.rel_path.clone());
            TorrentVideoEntry {
                file_index: f.index,
                path: f.path.clone(),
                rel_path: f.rel_path.clone(),
                display_name,
                length: f.length,
                is_sample,
                sub_indices,
                sub_paths,
            }
        })
        .collect();
    // Main videos ahead of samples/extras, naturally ordered by path.
    out.sort_by(|a, b| {
        a.is_sample.cmp(&b.is_sample).then_with(|| {
            a.rel_path
                .to_ascii_lowercase()
                .cmp(&b.rel_path.to_ascii_lowercase())
        })
    });
    out
}

pub fn head_buffer_target(file_len: u64) -> u64 {
    if file_len == 0 {
        return MIN_HEAD_BUFFER_BYTES;
    }
    (file_len / 50)
        .clamp(MIN_HEAD_BUFFER_BYTES, MAX_HEAD_BUFFER_BYTES)
        .min(file_len)
}

pub fn torrent_backend_available() -> bool {
    crate::rqbit_client::rqbit_available() || aria2c_available()
}

/// Active torrent streaming backend (`hayato-torrent` / `librqbit` preferred;
/// falls back to managed `aria2c` if the helper binary is not installed).
pub enum TorrentSession {
    Rqbit(crate::rqbit_client::RqbitSession),
    Aria2(Aria2Session),
}

impl TorrentSession {
    pub fn latest_stats(&self) -> TorrentStats {
        match self {
            TorrentSession::Rqbit(s) => s.latest_stats(),
            TorrentSession::Aria2(s) => s.latest_stats(),
        }
    }

    pub fn stop(&mut self) {
        match self {
            TorrentSession::Rqbit(s) => s.stop(),
            TorrentSession::Aria2(s) => s.stop(),
        }
    }
}

pub fn aria2c_available() -> bool {
    media::command_available("aria2c")
}

pub(crate) fn cache_root() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("hayato").join("torrents");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home)
            .join(".cache")
            .join("hayato")
            .join("torrents");
    }
    PathBuf::from("/tmp/hayato-torrents")
}

pub(crate) fn random_hex(bytes_len: usize) -> Result<String, String> {
    let mut buf = vec![0u8; bytes_len];
    fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut buf))
        .map_err(|e| format!("read /dev/urandom: {e}"))?;
    let mut out = String::with_capacity(bytes_len * 2);
    for b in buf {
        out.push_str(&format!("{b:02x}"));
    }
    Ok(out)
}

fn free_loopback_port() -> Result<u16, String> {
    let listener =
        TcpListener::bind("127.0.0.1:0").map_err(|e| format!("bind ephemeral RPC port: {e}"))?;
    listener
        .local_addr()
        .map(|a| a.port())
        .map_err(|e| format!("read ephemeral RPC port: {e}"))
}

pub(crate) fn create_private_dir(path: &Path) -> Result<(), String> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true).mode(0o700);
    builder
        .create(path)
        .map_err(|e| format!("create cache dir {}: {e}", path.display()))
}

pub struct Aria2Session {
    child: Option<Child>,
    conf_path: PathBuf,
    cache_dir: PathBuf,
    rpc_url: String,
    rpc_secret: String,
    piece_state: Arc<Mutex<PieceState>>,
    stop_flag: Arc<AtomicBool>,
    poll_join: Option<JoinHandle<()>>,
    gid: Arc<Mutex<String>>,
    stats: Arc<Mutex<TorrentStats>>,
}

impl Aria2Session {
    /// Start an ephemeral `aria2c` RPC subprocess inside a `0700` cache dir.
    pub fn start() -> Result<Self, String> {
        if !aria2c_available() {
            return Err("aria2c not found — install aria2".into());
        }
        let session_id = random_hex(8)?;
        let secret = random_hex(16)?;
        let port = free_loopback_port()?;
        let cache_dir = cache_root().join(format!("s-{session_id}"));
        create_private_dir(&cache_dir)?;

        let conf_path = cache_dir.join("aria2.conf");
        let conf_body = format!(
            "enable-rpc=true\n\
             rpc-listen-all=false\n\
             rpc-listen-port={port}\n\
             rpc-secret={secret}\n\
             dir={}\n\
             file-allocation=none\n\
             seed-time=0\n\
             bt-enable-lpd=false\n\
             enable-dht=true\n\
             follow-torrent=mem\n\
             bt-prioritize-piece=head=32M,tail=2M\n\
             bt-max-peers=80\n\
             bt-tracker-connect-timeout=10\n\
             allow-overwrite=true\n\
             auto-file-renaming=false\n\
             continue=true\n\
             quiet=true\n\
             max-connection-per-server=4\n\
             console-log-level=error\n",
            cache_dir.display()
        );
        {
            use std::io::Write;
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&conf_path)
                .map_err(|e| format!("create aria2 config: {e}"))?;
            file.write_all(conf_body.as_bytes())
                .map_err(|e| format!("write aria2 config: {e}"))?;
        }

        let child = match Command::new("aria2c")
            .arg(format!("--conf-path={}", conf_path.display()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(err) => {
                let _ = fs::remove_dir_all(&cache_dir);
                return Err(format!("could not start aria2c: {err}"));
            }
        };

        let session = Self {
            child: Some(child),
            conf_path,
            cache_dir,
            rpc_url: format!("http://127.0.0.1:{port}/jsonrpc"),
            rpc_secret: secret,
            piece_state: Arc::new(Mutex::new(PieceState::default())),
            stop_flag: Arc::new(AtomicBool::new(false)),
            poll_join: None,
            gid: Arc::new(Mutex::new(String::new())),
            stats: Arc::new(Mutex::new(TorrentStats::default())),
        };

        // Wait up to 3 s for RPC listener to come up.
        let started = Instant::now();
        let mut ready = false;
        while started.elapsed() < Duration::from_secs(3) {
            if session.rpc_call("aria2.getVersion", json!([])).is_ok() {
                ready = true;
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        if !ready {
            return Err("aria2c RPC did not respond in time".into());
        }
        Ok(session)
    }

    pub fn rpc_call(&self, method: &str, mut params: Value) -> Result<Value, String> {
        let token = format!("token:{}", self.rpc_secret);
        if let Some(arr) = params.as_array_mut() {
            arr.insert(0, Value::String(token));
        }
        let body = json!({
            "jsonrpc": "2.0",
            "id": "hayato",
            "method": method,
            "params": params,
        })
        .to_string();
        let resp = http::request(
            "POST",
            &self.rpc_url,
            &[("Content-Type", "application/json")],
            Some(body.as_bytes()),
            Duration::from_secs(3),
        )?;
        let parsed: Value =
            serde_json::from_slice(&resp.body).map_err(|e| format!("parse aria2 RPC: {e}"))?;
        if let Some(err) = parsed.get("error") {
            let msg = err
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("aria2 RPC error");
            return Err(msg.to_string());
        }
        Ok(parsed.get("result").cloned().unwrap_or(Value::Null))
    }

    pub fn add_input(&self, input: &TorrentInput) -> Result<String, String> {
        let gid = match input {
            TorrentInput::Magnet(uri) => {
                if !is_magnet_uri(uri) {
                    return Err("invalid magnet URI".into());
                }
                let res = self.rpc_call(
                    "aria2.addUri",
                    json!([[uri], { "bt-save-metadata": "true", "pause": "false" }]),
                )?;
                res.as_str()
                    .ok_or_else(|| "aria2 addUri returned no gid".to_string())?
                    .to_string()
            }
            TorrentInput::File(path) => {
                let meta =
                    fs::metadata(path).map_err(|e| format!("cannot read torrent file: {e}"))?;
                if meta.len() > MAX_TORRENT_BYTES {
                    return Err("torrent file exceeds 10 MiB limit".into());
                }
                let bytes = fs::read(path).map_err(|e| format!("cannot read torrent file: {e}"))?;
                let b64 = encode_base64(&bytes);
                let res =
                    self.rpc_call("aria2.addTorrent", json!([b64, [], { "pause": "true" }]))?;
                res.as_str()
                    .ok_or_else(|| "aria2 addTorrent returned no gid".to_string())?
                    .to_string()
            }
        };
        if let Ok(mut g) = self.gid.lock() {
            *g = gid.clone();
        }
        Ok(gid)
    }

    /// Wait until torrent/magnet metadata is resolved and return parsed video entries.
    pub fn wait_metadata(
        &self,
        input: &TorrentInput,
        initial_gid: &str,
        cancelled: &dyn Fn() -> bool,
        mut on_progress: impl FnMut(&TorrentStats, Option<&str>),
    ) -> Result<(String, TorrentMetadata), String> {
        let mut gid = initial_gid.to_string();
        let started = Instant::now();
        let mut warned_no_peers = false;
        loop {
            if cancelled() {
                return Err("cancelled while fetching torrent metadata".into());
            }
            let elapsed = started.elapsed();
            if elapsed >= METADATA_TIMEOUT {
                return Err("timed out waiting for torrent metadata (60 s)".into());
            }
            let status = self.rpc_call("aria2.tellStatus", json!([gid]))?;
            let state = status
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if state == "error" {
                let msg = status
                    .get("errorMessage")
                    .and_then(|v| v.as_str())
                    .unwrap_or("aria2c failed to fetch metadata");
                return Err(msg.to_string());
            }
            // Magnets follow metadata into a second gid once resolved.
            if let Some(followed) = status
                .get("followedBy")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.first())
                .and_then(|v| v.as_str())
            {
                gid = followed.to_string();
                if let Ok(mut g) = self.gid.lock() {
                    *g = gid.clone();
                }
                let _ = self.rpc_call("aria2.pause", json!([gid]));
                continue;
            }
            let files = parse_aria2_files(&status, &self.cache_dir);
            let infohash = status
                .get("infoHash")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let stats = parse_aria2_stats(&status, None);
            let is_real_torrent =
                !files.is_empty() && !files.iter().all(|f| f.rel_path.starts_with("[METADATA]"));
            if is_real_torrent && (matches!(input, TorrentInput::File(_)) || !infohash.is_empty()) {
                let videos = select_video_entries(&files);
                if videos.is_empty() {
                    return Err("No playable video files found in this torrent".into());
                }
                let total_length = files.iter().map(|f| f.length).sum();
                let name = status
                    .get("bittorrent")
                    .and_then(|bt| bt.get("info"))
                    .and_then(|info| info.get("name"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .or_else(|| {
                        if let TorrentInput::Magnet(m) = input {
                            parse_magnet(m).and_then(|mi| mi.display_name)
                        } else {
                            None
                        }
                    })
                    .unwrap_or_else(|| videos[0].display_name.clone());
                let _ = self.rpc_call("aria2.pause", json!([gid]));
                return Ok((
                    gid,
                    TorrentMetadata {
                        name,
                        infohash,
                        total_length,
                        videos,
                    },
                ));
            }
            let warn = if !warned_no_peers && stats.peers == 0 && elapsed >= NO_PEERS_WARN_AFTER {
                warned_no_peers = true;
                Some("No peers answered yet — DHT/tracker lookup active · x cancels")
            } else {
                None
            };
            on_progress(&stats, warn);
            thread::sleep(Duration::from_millis(250));
        }
    }

    /// Select the chosen video (+ bundled subtitle sidecars), unpause, wait
    /// for the sequential head buffer, and launch a background stats/bitfield
    /// updater that lives for the duration of playback.
    pub fn start_and_buffer(
        &mut self,
        gid: &str,
        entry: &TorrentVideoEntry,
        infohash: &str,
        skipped_sample: bool,
        cancelled: &dyn Fn() -> bool,
        mut on_stats: impl FnMut(&TorrentStats),
    ) -> Result<ReadyTorrent, String> {
        let mut selected_indices = vec![entry.file_index.to_string()];
        for si in &entry.sub_indices {
            selected_indices.push(si.to_string());
        }
        let select_str = selected_indices.join(",");
        let _ = self.rpc_call("aria2.pause", json!([gid]));
        self.rpc_call(
            "aria2.changeOption",
            json!([gid, {
                "select-file": select_str,
                "bt-prioritize-piece": "head=32M,tail=2M",
            }]),
        )?;
        self.rpc_call("aria2.unpause", json!([gid]))?;

        let target = head_buffer_target(entry.length);
        let file_offset = self.compute_file_offset(gid, entry.file_index).unwrap_or(0);
        let started = Instant::now();
        loop {
            if cancelled() {
                return Err("cancelled while buffering torrent".into());
            }
            let status = self.rpc_call("aria2.tellStatus", json!([gid]))?;
            let state = status.get("status").and_then(|v| v.as_str()).unwrap_or("");
            if state == "error" {
                let msg = status
                    .get("errorMessage")
                    .and_then(|v| v.as_str())
                    .unwrap_or("aria2c download error");
                return Err(msg.to_string());
            }
            let piece_len = parse_u64_field(&status, "pieceLength");
            let num_pieces = parse_u64_field(&status, "numPieces") as usize;
            let bitfield_hex = status
                .get("bitfield")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let ps = PieceState::from_hex(
                bitfield_hex,
                piece_len,
                num_pieces,
                file_offset,
                entry.length,
            );
            let prefix = ps.contiguous_prefix_bytes();
            let completed = parse_u64_field(&status, "completedLength");
            let prefix_pct = (prefix.min(target) * 100)
                .checked_div(target)
                .map(|v| v as u32)
                .unwrap_or(100);
            let completed_pct = (completed.min(target) * 100)
                .checked_div(target)
                .map(|v| v as u32)
                .unwrap_or(0);
            let buf_pct = prefix_pct.max(completed_pct.min(99));
            let stats = parse_aria2_stats(&status, Some(buf_pct));
            if let Ok(mut slot) = self.piece_state.lock() {
                *slot = ps;
            }
            if let Ok(mut slot) = self.stats.lock() {
                *slot = stats.clone();
            }
            on_stats(&stats);

            if (prefix >= target || state == "complete") && entry.path.is_file() {
                break;
            }
            if started.elapsed() >= Duration::from_secs(120) {
                return Err("timed out buffering start of video (120 s)".into());
            }
            thread::sleep(Duration::from_millis(250));
        }

        // Start lightweight background poller for live Playing stats + seek piece waiter.
        let rpc_url = self.rpc_url.clone();
        let rpc_secret = self.rpc_secret.clone();
        let gid_owned = gid.to_string();
        let piece_state = Arc::clone(&self.piece_state);
        let stats_slot = Arc::clone(&self.stats);
        let stop_flag = Arc::clone(&self.stop_flag);
        let file_len = entry.length;
        self.poll_join = Some(thread::spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                if let Ok(status) = rpc_call_raw(
                    &rpc_url,
                    &rpc_secret,
                    "aria2.tellStatus",
                    json!([gid_owned]),
                ) {
                    let piece_len = parse_u64_field(&status, "pieceLength");
                    let num_pieces = parse_u64_field(&status, "numPieces") as usize;
                    let bf = status
                        .get("bitfield")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let ps = PieceState::from_hex(bf, piece_len, num_pieces, file_offset, file_len);
                    let st = parse_aria2_stats(&status, None);
                    if let Ok(mut p) = piece_state.lock() {
                        *p = ps;
                    }
                    if let Ok(mut s) = stats_slot.lock() {
                        *s = st;
                    }
                }
                for _ in 0..10 {
                    if stop_flag.load(Ordering::Relaxed) {
                        return;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            }
        }));

        let waiter_state = Arc::clone(&self.piece_state);
        let piece_waiter: PieceWaiter = Arc::new(move |offset, len, stop| {
            let started = Instant::now();
            while !stop.load(Ordering::Relaxed) {
                let ready = waiter_state
                    .lock()
                    .ok()
                    .is_some_and(|ps| ps.has_range(offset, len));
                if ready {
                    return true;
                }
                if started.elapsed() >= PIECE_WAIT_TIMEOUT {
                    return false;
                }
                thread::sleep(Duration::from_millis(120));
            }
            false
        });

        Ok(ReadyTorrent {
            video_path: entry.path.clone(),
            stream_url: None,
            title: entry.display_name.clone(),
            infohash: infohash.to_string(),
            skipped_sample,
            sub_paths: entry.sub_paths.clone(),
            piece_waiter,
        })
    }

    pub fn latest_stats(&self) -> TorrentStats {
        self.stats
            .lock()
            .ok()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    fn compute_file_offset(&self, gid: &str, file_index: usize) -> Option<u64> {
        let status = self.rpc_call("aria2.tellStatus", json!([gid])).ok()?;
        let files = status.get("files")?.as_array()?;
        let mut offset = 0u64;
        for f in files {
            let idx = f
                .get("index")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0);
            let len = parse_u64_field(f, "length");
            if idx == file_index {
                return Some(offset);
            }
            offset = offset.saturating_add(len);
        }
        None
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(join) = self.poll_join.take() {
            let _ = join.join();
        }
        if self.child.is_some() {
            let _ = self.rpc_call("aria2.forceShutdown", json!([]));
        }
        if let Some(mut child) = self.child.take() {
            let started = Instant::now();
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if started.elapsed() < Duration::from_secs(2) => {
                        thread::sleep(Duration::from_millis(50));
                    }
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                }
            }
        }
        let _ = fs::remove_file(&self.conf_path);
        let _ = fs::remove_dir_all(&self.cache_dir);
    }
}

impl Drop for Aria2Session {
    fn drop(&mut self) {
        self.stop();
    }
}

fn rpc_call_raw(
    rpc_url: &str,
    rpc_secret: &str,
    method: &str,
    mut params: Value,
) -> Result<Value, String> {
    if let Some(arr) = params.as_array_mut() {
        arr.insert(0, Value::String(format!("token:{rpc_secret}")));
    }
    let body = json!({
        "jsonrpc": "2.0",
        "id": "hayato",
        "method": method,
        "params": params,
    })
    .to_string();
    let resp = http::request(
        "POST",
        rpc_url,
        &[("Content-Type", "application/json")],
        Some(body.as_bytes()),
        Duration::from_secs(2),
    )?;
    let parsed: Value =
        serde_json::from_slice(&resp.body).map_err(|e| format!("parse aria2 RPC: {e}"))?;
    Ok(parsed.get("result").cloned().unwrap_or(Value::Null))
}

fn parse_u64_field(v: &Value, key: &str) -> u64 {
    match v.get(key) {
        Some(Value::String(s)) => s.parse::<u64>().unwrap_or(0),
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        _ => 0,
    }
}

fn parse_aria2_files(status: &Value, cache_dir: &Path) -> Vec<TorrentFileInfo> {
    let Some(arr) = status.get("files").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        let index = item
            .get("index")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let raw_path = item
            .get("path")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        if raw_path.is_empty() {
            continue;
        }
        let path = PathBuf::from(raw_path);
        let rel_path = path
            .strip_prefix(cache_dir)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| raw_path.to_string());
        let length = parse_u64_field(item, "length");
        let completed_length = parse_u64_field(item, "completedLength");
        out.push(TorrentFileInfo {
            index,
            path,
            rel_path,
            length,
            completed_length,
        });
    }
    out
}

fn parse_aria2_stats(status: &Value, buffer_fraction: Option<u32>) -> TorrentStats {
    let download_speed = parse_u64_field(status, "downloadSpeed");
    let peers = parse_u64_field(status, "connections") as u32;
    let seeders = parse_u64_field(status, "numSeeders") as u32;
    let completed_length = parse_u64_field(status, "completedLength");
    let total_length = parse_u64_field(status, "totalLength");
    let eta_secs = if download_speed > 0 && total_length > completed_length {
        Some((total_length - completed_length) / download_speed)
    } else {
        None
    };
    let state = status
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    TorrentStats {
        download_speed,
        peers,
        seeders,
        completed_length,
        total_length,
        buffer_fraction,
        eta_secs,
        status: state,
    }
}

fn decode_hex(hex: &str) -> Vec<u8> {
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i + 1 < bytes.len() {
        if let Ok(text) = std::str::from_utf8(&bytes[i..i + 2])
            && let Ok(val) = u8::from_str_radix(text, 16)
        {
            out.push(val);
        }
        i += 2;
    }
    out
}

fn percent_decode_plus(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let Ok(h) = std::str::from_utf8(&bytes[i + 1..i + 3])
                    && let Ok(v) = u8::from_str_radix(h, 16)
                {
                    out.push(v);
                    i += 3;
                    continue;
                }
                out.push(bytes[i]);
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn encode_base64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_sanitizes_magnet_without_leaking_trackers_or_passkeys() {
        let uri = "magnet:?xt=urn:btih:3a9f2c1b445566778899aabbccddeeff00112233&dn=Sintel+2010+1080p&tr=https%3A%2F%2Fprivate.example%2Fannounce%3Fpasskey%3DSECRET123&uid=999";
        let info = parse_magnet(uri).unwrap();
        assert_eq!(info.infohash, "3a9f2c1b445566778899aabbccddeeff00112233");
        assert_eq!(info.display_name.as_deref(), Some("Sintel 2010 1080p"));
        let safe = sanitize_magnet_display(uri);
        assert!(safe.contains("Sintel (2010)"), "{safe}");
        assert!(safe.contains("btih:3a9f2c1b…"), "{safe}");
        assert!(!safe.contains("SECRET123"), "{safe}");
        assert!(!safe.contains("private.example"), "{safe}");
        assert!(!safe.contains("uid="), "{safe}");
    }

    #[test]
    fn selects_videos_detects_samples_and_matches_bundled_subs() {
        let files = vec![
            TorrentFileInfo {
                index: 1,
                path: "/c/Show/Show.S01E02.mkv".into(),
                rel_path: "Show/Show.S01E02.mkv".into(),
                length: 1_200_000_000,
                completed_length: 0,
            },
            TorrentFileInfo {
                index: 2,
                path: "/c/Show/Show.S01E01.mkv".into(),
                rel_path: "Show/Show.S01E01.mkv".into(),
                length: 1_300_000_000,
                completed_length: 0,
            },
            TorrentFileInfo {
                index: 3,
                path: "/c/Show/Show.S01E01.en.srt".into(),
                rel_path: "Show/Show.S01E01.en.srt".into(),
                length: 50_000,
                completed_length: 0,
            },
            TorrentFileInfo {
                index: 4,
                path: "/c/Show/Sample/sample.mkv".into(),
                rel_path: "Show/Sample/sample.mkv".into(),
                length: 20_000_000,
                completed_length: 0,
            },
        ];
        let videos = select_video_entries(&files);
        assert_eq!(videos.len(), 3);
        assert_eq!(videos[0].display_name, "Show.S01E01.mkv");
        assert!(!videos[0].is_sample);
        assert_eq!(videos[0].sub_indices, vec![3]);
        assert_eq!(videos[1].display_name, "Show.S01E02.mkv");
        assert!(!videos[1].is_sample);
        assert_eq!(videos[2].display_name, "sample.mkv");
        assert!(videos[2].is_sample);
    }

    #[test]
    fn bitfield_prefix_and_range_checks_work() {
        // 0b1110_0000 = pieces 0, 1, 2 present; piece 3 missing.
        let ps = PieceState::from_hex("e0", 1024, 8, 512, 4096);
        assert!(ps.has_piece(0));
        assert!(ps.has_piece(2));
        assert!(!ps.has_piece(3));
        assert!(ps.has_range(0, 2000));
        assert!(!ps.has_range(0, 3000));
        assert_eq!(ps.contiguous_prefix_bytes(), 512 + 1024 + 1024);
    }

    #[test]
    fn encodes_base64_and_formats_sizes() {
        assert_eq!(encode_base64(b"Man"), "TWFu");
        assert_eq!(encode_base64(b"Ma"), "TWE=");
        assert_eq!(encode_base64(b"M"), "TQ==");
        assert_eq!(format_bytes(1_610_612_736), "1.5 GB");
        assert_eq!(format_bytes(4_404_019), "4.2 MB");
    }
}
