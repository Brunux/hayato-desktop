//! Client wrapper for the standalone `hayato-torrent` helper (`librqbit` v9).
//!
//! Spawns `hayato-torrent` (sibling of the current executable or on `PATH`),
//! exchanges JSON lines over stdin/stdout so raw magnet URIs never appear in
//! `argv`, persists DHT state under `~/.cache/hayato/rqbit-dht` (`0700`), and
//! exposes the helper's token-gated `127.0.0.1:0` sequential HTTP Range URL.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::torrent::{
    self, METADATA_TIMEOUT, NO_PEERS_WARN_AFTER, PieceWaiter, ReadyTorrent, TorrentFileInfo,
    TorrentInput, TorrentMetadata, TorrentStats, TorrentVideoEntry,
};

pub fn helper_bin() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("hayato-torrent");
        if sibling.is_file() {
            return Some(sibling);
        }
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join("hayato-torrent");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn rqbit_available() -> bool {
    helper_bin().is_some()
}

pub fn dht_cache_dir() -> PathBuf {
    torrent::cache_root()
        .parent()
        .map(|p| p.join("rqbit-dht"))
        .unwrap_or_else(|| torrent::cache_root().join("dht"))
}

pub struct RqbitSession {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    cache_dir: PathBuf,
    stats: Arc<Mutex<TorrentStats>>,
    events_rx: std::sync::mpsc::Receiver<HelperEvent>,
    reader_join: Option<JoinHandle<()>>,
    stopped: Arc<AtomicBool>,
}

enum HelperEvent {
    Metadata(TorrentMetadata),
    Ready {
        url: String,
        video_path: PathBuf,
        title: String,
        sub_paths: Vec<PathBuf>,
    },
    Stats(TorrentStats),
    Error(String),
    Eof,
}

fn cleanup_stale_cache_dirs() {
    let root = torrent::cache_root();
    let Ok(entries) = fs::read_dir(&root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let pid_file = path.join(".owner-pid");
        let alive = fs::read_to_string(&pid_file)
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .is_some_and(|pid| Path::new(&format!("/proc/{pid}")).exists());
        if !alive {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

impl RqbitSession {
    pub fn start(input: &TorrentInput) -> Result<Self, String> {
        cleanup_stale_cache_dirs();
        let bin = helper_bin().ok_or_else(|| "hayato-torrent not found".to_string())?;
        let session_id = torrent::random_hex(8)?;
        let cache_dir = torrent::cache_root().join(format!("rq-{session_id}"));
        torrent::create_private_dir(&cache_dir)?;
        let _ = fs::write(cache_dir.join(".owner-pid"), std::process::id().to_string());
        let dht_dir = dht_cache_dir();
        let _ = torrent::create_private_dir(&dht_dir);

        let mut child = Command::new(bin)
            .arg("--cache-dir")
            .arg(&cache_dir)
            .arg("--dht-dir")
            .arg(&dht_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                let _ = fs::remove_dir_all(&cache_dir);
                format!("could not start hayato-torrent: {e}")
            })?;

        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| "hayato-torrent stdin unavailable".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "hayato-torrent stdout unavailable".to_string())?;

        let stats = Arc::new(Mutex::new(TorrentStats::default()));
        let stats_bg = Arc::clone(&stats);
        let (tx, rx) = std::sync::mpsc::channel();
        let reader_cache = cache_dir.clone();
        let reader_join = thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(text) = line else {
                    break;
                };
                let Ok(val) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                match val.get("event").and_then(|v| v.as_str()).unwrap_or("") {
                    "metadata" => {
                        if let Some(meta) = parse_metadata(&val, &reader_cache) {
                            let _ = tx.send(HelperEvent::Metadata(meta));
                        }
                    }
                    "ready" => {
                        let url = val
                            .get("url")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let video_path = PathBuf::from(
                            val.get("video_path").and_then(|v| v.as_str()).unwrap_or(""),
                        );
                        let title = val
                            .get("title")
                            .and_then(|v| v.as_str())
                            .unwrap_or("video")
                            .to_string();
                        let sub_paths = val
                            .get("sub_paths")
                            .and_then(|v| v.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|s| s.as_str().map(PathBuf::from))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = tx.send(HelperEvent::Ready {
                            url,
                            video_path,
                            title,
                            sub_paths,
                        });
                    }
                    "stats" => {
                        let st = parse_stats(&val);
                        if let Ok(mut slot) = stats_bg.lock() {
                            *slot = st.clone();
                        }
                        let _ = tx.send(HelperEvent::Stats(st));
                    }
                    "error" => {
                        let msg = val
                            .get("message")
                            .and_then(|v| v.as_str())
                            .unwrap_or("hayato-torrent error")
                            .to_string();
                        let _ = tx.send(HelperEvent::Error(msg));
                    }
                    _ => {}
                }
            }
            let _ = tx.send(HelperEvent::Eof);
        });

        let raw_input = match input {
            TorrentInput::Magnet(uri) => uri.clone(),
            TorrentInput::File(path) => path.display().to_string(),
        };
        let cmd = json!({ "cmd": "start", "input": raw_input }).to_string();
        if let Err(err) = writeln!(stdin, "{cmd}").and_then(|_| stdin.flush()) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_dir_all(&cache_dir);
            return Err(format!("send start to hayato-torrent: {err}"));
        }

        Ok(Self {
            child: Some(child),
            stdin: Some(stdin),
            cache_dir,
            stats,
            events_rx: rx,
            reader_join: Some(reader_join),
            stopped: Arc::new(AtomicBool::new(false)),
        })
    }

    pub fn wait_metadata(
        &self,
        cancelled: &dyn Fn() -> bool,
        mut on_progress: impl FnMut(&TorrentStats, Option<&str>),
    ) -> Result<TorrentMetadata, String> {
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
            match self.events_rx.recv_timeout(Duration::from_millis(200)) {
                Ok(HelperEvent::Metadata(meta)) => return Ok(meta),
                Ok(HelperEvent::Stats(st)) => {
                    let warn =
                        if !warned_no_peers && st.peers == 0 && elapsed >= NO_PEERS_WARN_AFTER {
                            warned_no_peers = true;
                            Some("No peers answered yet — DHT/tracker lookup active · x cancels")
                        } else {
                            None
                        };
                    on_progress(&st, warn);
                }
                Ok(HelperEvent::Error(msg)) => return Err(msg),
                Ok(HelperEvent::Eof) => {
                    return Err("hayato-torrent exited before metadata resolved".into());
                }
                Ok(HelperEvent::Ready { .. }) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if !warned_no_peers && elapsed >= NO_PEERS_WARN_AFTER {
                        warned_no_peers = true;
                        let st = self.latest_stats();
                        on_progress(
                            &st,
                            Some("No peers answered yet — DHT/tracker lookup active · x cancels"),
                        );
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("hayato-torrent closed unexpectedly".into());
                }
            }
        }
    }

    pub fn select_and_ready(
        &mut self,
        entry: &TorrentVideoEntry,
        infohash: &str,
        skipped_sample: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<ReadyTorrent, String> {
        let cmd = json!({
            "cmd": "select",
            "file_id": entry.file_index,
            "sub_ids": entry.sub_indices,
        })
        .to_string();
        let Some(stdin) = self.stdin.as_mut() else {
            return Err("hayato-torrent stdin closed".into());
        };
        writeln!(stdin, "{cmd}")
            .and_then(|_| stdin.flush())
            .map_err(|e| format!("send select to hayato-torrent: {e}"))?;

        let started = Instant::now();
        loop {
            if cancelled() {
                return Err("cancelled while starting torrent stream".into());
            }
            if started.elapsed() >= Duration::from_secs(30) {
                return Err("timed out waiting for torrent stream URL".into());
            }
            match self.events_rx.recv_timeout(Duration::from_millis(150)) {
                Ok(HelperEvent::Ready {
                    url,
                    video_path,
                    title,
                    sub_paths,
                }) => {
                    // `librqbit`'s HTTP Range server blocks on unbuffered pieces natively.
                    let noop_waiter: PieceWaiter = Arc::new(|_, _, _| true);
                    return Ok(ReadyTorrent {
                        video_path,
                        stream_url: Some(url),
                        title,
                        infohash: infohash.to_string(),
                        skipped_sample,
                        sub_paths,
                        piece_waiter: noop_waiter,
                    });
                }
                Ok(HelperEvent::Error(msg)) => return Err(msg),
                Ok(HelperEvent::Eof) => {
                    return Err("hayato-torrent exited before stream was ready".into());
                }
                Ok(HelperEvent::Stats(_)) | Ok(HelperEvent::Metadata(_)) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("hayato-torrent closed unexpectedly".into());
                }
            }
        }
    }

    pub fn latest_stats(&self) -> TorrentStats {
        while let Ok(ev) = self.events_rx.try_recv() {
            if let HelperEvent::Stats(st) = ev
                && let Ok(mut slot) = self.stats.lock()
            {
                *slot = st;
            }
        }
        self.stats
            .lock()
            .ok()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    pub fn stop(&mut self) {
        if self.stopped.swap(true, Ordering::Relaxed) {
            return;
        }
        if let Some(mut stdin) = self.stdin.take() {
            let _ = writeln!(stdin, "{{\"cmd\":\"stop\"}}");
            let _ = stdin.flush();
            drop(stdin);
        }
        if let Some(mut child) = self.child.take() {
            let started = Instant::now();
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if started.elapsed() < Duration::from_secs(2) => {
                        thread::sleep(Duration::from_millis(40));
                    }
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                }
            }
        }
        if let Some(join) = self.reader_join.take() {
            let _ = join.join();
        }
        let _ = fs::remove_dir_all(&self.cache_dir);
    }
}

impl Drop for RqbitSession {
    fn drop(&mut self) {
        self.stop();
    }
}

fn parse_metadata(val: &Value, cache_dir: &Path) -> Option<TorrentMetadata> {
    let name = val
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("torrent")
        .to_string();
    let infohash = val
        .get("infohash")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let total_length = val
        .get("total_length")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let raw_files = val.get("files")?.as_array()?;
    let mut files = Vec::with_capacity(raw_files.len());
    for f in raw_files {
        let index = f.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        let rel_path = f
            .get("rel_path")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let length = f.get("length").and_then(|v| v.as_u64()).unwrap_or(0);
        files.push(TorrentFileInfo {
            index,
            path: cache_dir.join(&rel_path),
            rel_path,
            length,
            completed_length: 0,
        });
    }
    let videos = torrent::select_video_entries(&files);
    if videos.is_empty() {
        return None;
    }
    Some(TorrentMetadata {
        name,
        infohash,
        total_length,
        videos,
    })
}

fn parse_stats(val: &Value) -> TorrentStats {
    TorrentStats {
        download_speed: val
            .get("download_speed")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        peers: val.get("peers").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        seeders: val.get("seeders").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        completed_length: val
            .get("completed_length")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        total_length: val
            .get("total_length")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        buffer_fraction: val
            .get("buffer_fraction")
            .and_then(|v| v.as_u64())
            .map(|n| n as u32),
        eta_secs: None,
        status: val
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_helper_metadata_and_stats_json() {
        let meta_val = json!({
            "event": "metadata",
            "name": "Demo Pack",
            "infohash": "0123456789abcdef0123456789abcdef01234567",
            "total_length": 1_000_000_000u64,
            "files": [
                {"index": 0, "rel_path": "Demo.2024.1080p.mkv", "length": 950_000_000u64},
                {"index": 1, "rel_path": "Demo.2024.1080p.srt", "length": 50_000u64},
                {"index": 2, "rel_path": "Sample/sample.mkv", "length": 5_000_000u64}
            ]
        });
        let meta = parse_metadata(&meta_val, Path::new("/tmp/rq-test")).unwrap();
        assert_eq!(meta.name, "Demo Pack");
        assert_eq!(meta.videos.len(), 2);
        assert_eq!(meta.videos[0].file_index, 0);
        assert_eq!(meta.videos[0].sub_indices, vec![1]);
        assert!(meta.videos[1].is_sample);

        let st = parse_stats(&json!({
            "download_speed": 2_500_000,
            "peers": 12,
            "seeders": 4,
            "completed_length": 50_000_000,
            "total_length": 100_000_000,
            "buffer_fraction": 50,
            "status": "streaming"
        }));
        assert_eq!(st.download_speed, 2_500_000);
        assert_eq!(st.peers, 12);
        assert_eq!(st.seeders, 4);
        assert_eq!(st.buffer_fraction, Some(50));
    }
}
