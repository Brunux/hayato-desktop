//! Ephemeral LAN HTTP server for the selected movie.
//!
//! Local files are served with byte-range support so the TV can seek. Remuxed
//! and transcoded fallbacks are streamed as chunked MPEG-TS from an ffmpeg
//! child process. The URL carries a random path token; only the selected file
//! is reachable, and the listener lives only while a session/cast is open.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::media::{self, PlayMode};

pub type Result<T> = std::result::Result<T, String>;

pub const HEADER_DEADLINE: Duration = Duration::from_secs(5);
pub const MAX_CONCURRENT_CONNS: usize = 8;
const MAX_HEAD: usize = 16 * 1024;
const STREAM_WRITE_TIMEOUT: Duration = Duration::from_secs(2);
const STREAM_BACKPRESSURE_LIMIT: Duration = Duration::from_secs(300);

#[derive(Clone)]
pub struct ServeTarget {
    pub path: PathBuf,
    pub name: String,
    pub mime: String,
    pub mode: PlayMode,
    /// Probed duration in seconds; `None` keeps stream progress indeterminate.
    pub duration_secs: Option<f64>,
    /// When set, ffmpeg reads this URL instead of a local path (URL proxy).
    pub url: Option<String>,
    /// Optional piece readiness waiter for growing sparse torrent files.
    pub piece_waiter: Option<crate::torrent::PieceWaiter>,
}

impl std::fmt::Debug for ServeTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServeTarget")
            .field("path", &self.path)
            .field("name", &self.name)
            .field("mime", &self.mime)
            .field("mode", &self.mode)
            .field("duration_secs", &self.duration_secs)
            .field("url", &self.url)
            .field("has_piece_waiter", &self.piece_waiter.is_some())
            .finish()
    }
}

impl ServeTarget {
    pub fn local(path: &Path, mime: &str, mode: PlayMode) -> Self {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "movie".to_string());
        Self {
            path: path.to_path_buf(),
            name,
            mime: mime.to_string(),
            mode,
            duration_secs: None,
            url: None,
            piece_waiter: None,
        }
    }

    pub fn url_direct(url: &str, name: &str, mime: &str) -> Self {
        Self {
            path: PathBuf::new(),
            name: name.to_string(),
            mime: mime.to_string(),
            mode: PlayMode::Direct,
            duration_secs: None,
            url: Some(url.to_string()),
            piece_waiter: None,
        }
    }

    pub fn url_proxy_with_mode(url: &str, name: &str, mode: PlayMode) -> Self {
        Self {
            path: PathBuf::new(),
            name: name.to_string(),
            mime: "video/mp2t".to_string(),
            mode,
            duration_secs: None,
            url: Some(url.to_string()),
            piece_waiter: None,
        }
    }

    pub fn url_proxy(url: &str, name: &str) -> Self {
        Self::url_proxy_with_mode(url, name, PlayMode::Remux)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServedInfo {
    pub url: String,
    pub host: String,
    pub port: u16,
    pub mode: PlayMode,
}

type SubtitleSlot = Arc<Mutex<Option<(u64, Vec<u8>)>>>;

#[derive(Clone)]
struct Shared {
    stop: Arc<AtomicBool>,
    children: Arc<Mutex<Vec<(u64, Child)>>>,
    next_child: Arc<AtomicU64>,
    conns: Arc<AtomicUsize>,
    progress: Arc<Mutex<Option<media::FfmpegProgress>>>,
    fetched: Arc<AtomicBool>,
    subtitle: SubtitleSlot,
    next_sub: Arc<AtomicU64>,
    sub_base_url: String,
    start_secs: Arc<AtomicU64>,
}

pub struct MediaServer {
    info: ServedInfo,
    shared: Shared,
    accept: Option<JoinHandle<()>>,
    threads: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

impl MediaServer {
    /// Start serving `target` on the interface that reaches `peer_ip`.
    pub fn start(peer_ip: IpAddr, target: ServeTarget) -> Result<Self> {
        let bind_ip = local_ip_for(peer_ip)?;
        let token = random_token()?;
        Self::start_on(bind_ip, bind_ip, target, token)
    }

    /// Start serving `target` strictly on loopback (`127.0.0.1:0`) with no LAN
    /// listener — used when local `mpv` streams a `.torrent` or magnet video.
    pub fn start_loopback(target: ServeTarget) -> Result<Self> {
        let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let token = random_token()?;
        Self::start_on(loopback, loopback, target, token)
    }

    fn start_on(
        bind_ip: IpAddr,
        advertised_ip: IpAddr,
        target: ServeTarget,
        token: String,
    ) -> Result<Self> {
        let listener = TcpListener::bind(SocketAddr::new(bind_ip, 0))
            .map_err(|e| format!("bind media server on {bind_ip}: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("media server local address: {e}"))?
            .port();
        let _ = listener.set_nonblocking(true);
        let host = match advertised_ip {
            IpAddr::V4(v4) => v4.to_string(),
            IpAddr::V6(v6) => format!("[{v6}]"),
        };
        let encoded_name = percent_encode(&served_url_name(&target.name, &target.mode));
        let sub_base_url = format!("http://{host}:{port}/s/{token}");
        let url = format!("{sub_base_url}/{encoded_name}");
        let info = ServedInfo {
            url,
            host,
            port,
            mode: target.mode.clone(),
        };
        let shared = Shared {
            stop: Arc::new(AtomicBool::new(false)),
            children: Arc::new(Mutex::new(Vec::new())),
            next_child: Arc::new(AtomicU64::new(1)),
            conns: Arc::new(AtomicUsize::new(0)),
            progress: Arc::new(Mutex::new(None)),
            fetched: Arc::new(AtomicBool::new(false)),
            subtitle: Arc::new(Mutex::new(None)),
            next_sub: Arc::new(AtomicU64::new(1)),
            sub_base_url,
            start_secs: Arc::new(AtomicU64::new(0)),
        };
        let threads: Arc<Mutex<Vec<JoinHandle<()>>>> = Arc::new(Mutex::new(Vec::new()));
        let accept_shared = shared.clone();
        let accept_threads = threads.clone();
        let token = Arc::new(token);
        let target = Arc::new(target);
        let accept = thread::spawn(move || {
            while !accept_shared.stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _peer)) => {
                        let Some(slot) =
                            ConnSlot::try_acquire(&accept_shared.conns, MAX_CONCURRENT_CONNS)
                        else {
                            drop(stream);
                            continue;
                        };
                        let target = target.clone();
                        let token = token.clone();
                        let shared = accept_shared.clone();
                        let handle = thread::spawn(move || {
                            let _slot = slot;
                            let _ = handle_connection(stream, &target, &token, &shared);
                        });
                        if let Ok(mut handles) = accept_threads.lock() {
                            handles.retain(|h| !h.is_finished());
                            handles.push(handle);
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(20));
                    }
                    Err(_) => thread::sleep(Duration::from_millis(50)),
                }
            }
        });
        Ok(Self {
            info,
            shared,
            accept: Some(accept),
            threads,
        })
    }

    pub fn info(&self) -> &ServedInfo {
        &self.info
    }

    /// Latest fields from ffmpeg's `-progress` output, or `None` before the
    /// TV has opened the stream.
    pub fn progress(&self) -> Option<media::FfmpegProgress> {
        self.shared
            .progress
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
    }

    /// True once the TV (or any client with the session token) has fetched
    /// the media URL.
    pub fn has_fetched(&self) -> bool {
        self.shared.fetched.load(Ordering::Relaxed)
    }

    /// Register UTF-8 SRT bytes under the active session token and return the
    /// ephemeral subtitle URL (`http://<host>:<port>/s/<token>/sub-<gen>.srt`).
    pub fn set_subtitle(&self, srt_utf8: String) -> String {
        let sub_id = self.shared.next_sub.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut slot) = self.shared.subtitle.lock() {
            *slot = Some((sub_id, srt_utf8.into_bytes()));
        }
        format!("{}/sub-{sub_id}.srt", self.shared.sub_base_url)
    }

    pub fn clear_subtitle(&self) {
        if let Ok(mut slot) = self.shared.subtitle.lock() {
            *slot = None;
        }
    }

    pub fn subtitle_url(&self) -> Option<String> {
        let slot = self.shared.subtitle.lock().ok()?;
        let (sub_id, _) = slot.as_ref()?;
        Some(format!("{}/sub-{sub_id}.srt", self.shared.sub_base_url))
    }

    pub fn subtitle_slot(&self) -> Option<(u64, Vec<u8>)> {
        self.shared.subtitle.lock().ok().and_then(|s| s.clone())
    }

    pub fn restore_subtitle(&self, prev: Option<(u64, Vec<u8>)>) {
        if let Ok(mut slot) = self.shared.subtitle.lock() {
            *slot = prev;
        }
    }

    /// Set the `-ss` start offset (seconds) used when respawning `ffmpeg` for
    /// remux/transcode streams during a subtitle re-push.
    pub fn set_start_secs(&self, secs: u64) {
        self.shared.start_secs.store(secs, Ordering::Relaxed);
    }

    pub fn start_secs(&self) -> u64 {
        self.shared.start_secs.load(Ordering::Relaxed)
    }

    /// Stop accepting, kill any ffmpeg child, and wait for connection threads.
    pub fn stop(&mut self) {
        if self.accept.is_none() {
            return;
        }
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
        kill_children(&self.shared.children);
        if let Ok(mut threads) = self.threads.lock() {
            for handle in threads.drain(..) {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for MediaServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn kill_children(slot: &Mutex<Vec<(u64, Child)>>) {
    let taken = match slot.lock() {
        Ok(mut guard) => std::mem::take(&mut *guard),
        Err(_) => return,
    };
    for (_, mut child) in taken {
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn local_ip_for(peer: IpAddr) -> Result<IpAddr> {
    if peer.is_loopback() {
        return Ok(IpAddr::V4(Ipv4Addr::LOCALHOST));
    }
    let bind: SocketAddr = if peer.is_ipv6() {
        SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0)
    } else {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)
    };
    let socket = UdpSocket::bind(bind).map_err(|e| format!("open route probe socket: {e}"))?;
    let target = SocketAddr::new(peer, 9);
    socket
        .connect(target)
        .map_err(|e| format!("route probe to {peer}: {e}"))?;
    let local = socket
        .local_addr()
        .map_err(|e| format!("route probe local address: {e}"))?;
    if local.ip().is_unspecified() {
        return Err("could not determine the LAN address that reaches the TV".into());
    }
    Ok(local.ip())
}

fn random_token() -> Result<String> {
    let mut bytes = [0u8; 16];
    File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .map_err(|e| format!("read /dev/urandom for session token: {e}"))?;
    let mut out = String::with_capacity(32);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    Ok(out)
}

fn served_url_name(name: &str, mode: &PlayMode) -> String {
    if !mode.is_stream() {
        return name.to_string();
    }
    let stem = Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("stream");
    format!("{stem}.ts")
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    diff == 0
}

pub(crate) struct ConnSlot(Arc<AtomicUsize>);

impl ConnSlot {
    pub(crate) fn try_acquire(counter: &Arc<AtomicUsize>, limit: usize) -> Option<Self> {
        let mut current = counter.load(Ordering::Relaxed);
        loop {
            if current >= limit {
                return None;
            }
            match counter.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return Some(Self(counter.clone())),
                Err(next) => current = next,
            }
        }
    }
}

impl Drop for ConnSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ByteRange {
    Full,
    Partial { start: u64, end: u64 },
}

fn parse_range(header: &str, total: u64) -> std::result::Result<ByteRange, ()> {
    let value = header.trim();
    let (unit, spec) = value.split_once('=').ok_or(())?;
    if !unit.trim().eq_ignore_ascii_case("bytes") {
        return Err(());
    }
    if spec.contains(',') {
        return Err(());
    }
    let (left, right) = spec.trim().split_once('-').ok_or(())?;
    if total == 0 {
        return Err(());
    }
    if left.is_empty() {
        let suffix = right.parse::<u64>().map_err(|_| ())?;
        if suffix == 0 {
            return Err(());
        }
        let start = total.saturating_sub(suffix);
        return Ok(ByteRange::Partial {
            start,
            end: total - 1,
        });
    }
    let start = left.parse::<u64>().map_err(|_| ())?;
    if start >= total {
        return Err(());
    }
    let end = if right.is_empty() {
        total - 1
    } else {
        right.parse::<u64>().map_err(|_| ())?.min(total - 1)
    };
    if end < start {
        return Err(());
    }
    Ok(ByteRange::Partial { start, end })
}

fn read_head(stream: &mut TcpStream) -> Result<(String, Vec<(String, String)>)> {
    let started = Instant::now();
    let mut raw = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        let remaining = HEADER_DEADLINE.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return Err("request head deadline exceeded".into());
        }
        let _ = stream.set_read_timeout(Some(remaining));
        let read = match stream.read(&mut chunk) {
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("read request: {e}")),
        };
        if read == 0 {
            return Err("connection closed before request head".into());
        }
        raw.extend_from_slice(&chunk[..read]);
        if raw.len() > MAX_HEAD {
            return Err("request head too large".into());
        }
        if raw.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let text = String::from_utf8_lossy(&raw);
    let head = text
        .split("\r\n\r\n")
        .next()
        .ok_or_else(|| "malformed request head".to_string())?;
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut headers = Vec::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }
    Ok((request_line.to_string(), headers))
}

fn write_head(
    stream: &mut TcpStream,
    status: &str,
    headers: &[(&str, String)],
) -> std::io::Result<()> {
    let mut text = format!("HTTP/1.1 {status}\r\n");
    for (name, value) in headers {
        text.push_str(name);
        text.push_str(": ");
        text.push_str(value);
        text.push_str("\r\n");
    }
    text.push_str("Connection: close\r\nServer: Linux/1.0 UPnP/1.0 Hayato-Streaming/0.1\r\n\r\n");
    stream.write_all(text.as_bytes())
}

fn send_error(stream: &mut TcpStream, status: &str, message: &str) {
    let _ = write_head(
        stream,
        status,
        &[
            ("Content-Type", "text/plain; charset=utf-8".into()),
            ("Content-Length", message.len().to_string()),
        ],
    );
    let _ = stream.write_all(message.as_bytes());
    let _ = stream.flush();
}

fn write_all_checked(
    stream: &mut TcpStream,
    mut data: &[u8],
    stop: &AtomicBool,
) -> std::io::Result<()> {
    let mut stalled_since: Option<Instant> = None;
    while !data.is_empty() {
        if stop.load(Ordering::Relaxed) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "server stopping",
            ));
        }
        match stream.write(data) {
            Ok(0) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::WriteZero,
                    "peer closed stream",
                ));
            }
            Ok(n) => {
                data = &data[n..];
                stalled_since = None;
            }
            Err(err)
                if err.kind() == std::io::ErrorKind::WouldBlock
                    || err.kind() == std::io::ErrorKind::TimedOut
                    || err.kind() == std::io::ErrorKind::Interrupted =>
            {
                let start = *stalled_since.get_or_insert_with(Instant::now);
                if start.elapsed() >= STREAM_BACKPRESSURE_LIMIT {
                    return Err(err);
                }
            }
            Err(err) => return Err(err),
        }
    }
    Ok(())
}

fn handle_connection(
    mut stream: TcpStream,
    target: &ServeTarget,
    token: &str,
    shared: &Shared,
) -> Result<()> {
    let _ = stream.set_write_timeout(Some(STREAM_WRITE_TIMEOUT));
    let (request_line, headers) = match read_head(&mut stream) {
        Ok(parts) => parts,
        Err(err) => {
            send_error(&mut stream, "400 Bad Request", &err);
            return Err(err);
        }
    };
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_path = parts.next().unwrap_or("");
    if !matches!(method, "GET" | "HEAD") {
        send_error(&mut stream, "405 Method Not Allowed", "only GET and HEAD");
        return Ok(());
    }
    let path = raw_path.split(['?', '#']).next().unwrap_or(raw_path);
    let Some(rest) = path.strip_prefix("/s/") else {
        send_error(&mut stream, "404 Not Found", "not found");
        return Ok(());
    };
    let mut segs = rest.split('/');
    let supplied = segs.next().unwrap_or("");
    if !constant_time_eq(supplied.as_bytes(), token.as_bytes()) {
        send_error(&mut stream, "403 Forbidden", "bad token");
        return Ok(());
    }
    let tail = segs.next().unwrap_or("");
    if tail.starts_with("sub-") && tail.ends_with(".srt") {
        let sub_gen = tail
            .strip_prefix("sub-")
            .and_then(|s| s.strip_suffix(".srt"))
            .and_then(|s| s.parse::<u64>().ok());
        let data = sub_gen.and_then(|want| {
            shared.subtitle.lock().ok().and_then(|slot| {
                slot.as_ref()
                    .filter(|(have, _)| *have == want)
                    .map(|(_, bytes)| bytes.clone())
            })
        });
        let Some(bytes) = data else {
            send_error(&mut stream, "404 Not Found", "subtitle not found");
            return Ok(());
        };
        let out_headers = [
            ("Content-Type", "text/srt; charset=utf-8".into()),
            ("Content-Length", bytes.len().to_string()),
            ("Accept-Ranges", "none".into()),
            ("transferMode.dlna.org", "Interactive".into()),
        ];
        let _ = write_head(&mut stream, "200 OK", &out_headers);
        if method != "HEAD" {
            let _ = stream.write_all(&bytes);
            let _ = stream.flush();
        }
        return Ok(());
    }
    let sub_url = shared.subtitle.lock().ok().and_then(|slot| {
        slot.as_ref()
            .map(|(sub_id, _)| format!("{}/sub-{sub_id}.srt", shared.sub_base_url))
    });
    let range_header = headers
        .iter()
        .find(|(name, _)| name == "range")
        .map(|(_, value)| value.as_str());

    if target.mode.is_stream() {
        if method == "HEAD" {
            let out_headers = stream_headers(target, sub_url.as_deref());
            let _ = write_head(&mut stream, "200 OK", &out_headers);
            return Ok(());
        }
        return stream_ffmpeg(&mut stream, target, shared);
    }
    if let Some(upstream_url) = target.url.as_deref() {
        return proxy_url_direct(
            &mut stream,
            upstream_url,
            target,
            range_header,
            method == "HEAD",
            &shared.stop,
            &shared.fetched,
            sub_url.as_deref(),
        );
    }
    serve_file(
        &mut stream,
        target,
        range_header,
        method == "HEAD",
        &shared.stop,
        &shared.fetched,
        sub_url.as_deref(),
    )
}

fn stream_headers(target: &ServeTarget, sub_url: Option<&str>) -> Vec<(&'static str, String)> {
    let mut headers = vec![
        ("Content-Type", target.mode.mime(&target.mime)),
        ("Accept-Ranges", "none".into()),
        ("transferMode.dlna.org", "Streaming".into()),
        (
            "contentFeatures.dlna.org",
            target.mode.dlna_features().to_string(),
        ),
    ];
    if let Some(sub) = sub_url {
        headers.push(("CaptionInfo.sec.samsung.com", sub.to_string()));
    }
    headers
}

#[allow(clippy::too_many_arguments)]
fn proxy_url_direct(
    stream: &mut TcpStream,
    upstream_url: &str,
    target: &ServeTarget,
    range_header: Option<&str>,
    head_only: bool,
    stop: &Arc<AtomicBool>,
    fetched: &Arc<AtomicBool>,
    sub_url: Option<&str>,
) -> Result<()> {
    let parsed = crate::http::parse_url(upstream_url)?;
    let addr = format!("{}:{}", parsed.host, parsed.port);
    let mut upstream = TcpStream::connect(&addr)
        .map_err(|e| format!("connect upstream torrent stream {addr}: {e}"))?;
    let _ = upstream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = upstream.set_write_timeout(Some(Duration::from_secs(5)));
    let req_method = if head_only { "HEAD" } else { "GET" };
    let mut req = format!(
        "{req_method} {} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n",
        parsed.path
    );
    if let Some(range) = range_header {
        req.push_str(&format!("Range: {range}\r\n"));
    }
    req.push_str("\r\n");
    upstream
        .write_all(req.as_bytes())
        .map_err(|e| format!("write upstream request: {e}"))?;
    upstream
        .flush()
        .map_err(|e| format!("flush upstream request: {e}"))?;

    let mut reader = BufReader::new(upstream);
    let mut status_line = String::new();
    reader
        .read_line(&mut status_line)
        .map_err(|e| format!("read upstream status: {e}"))?;
    let status = status_line
        .trim_end()
        .split_once(' ')
        .map(|(_, rest)| rest)
        .unwrap_or("200 OK")
        .to_string();

    let mut out_headers = vec![
        ("Content-Type", target.mime.clone()),
        ("Accept-Ranges", "bytes".into()),
        ("transferMode.dlna.org", "Streaming".into()),
        ("contentFeatures.dlna.org", "DLNA.ORG_OP=01".into()),
    ];
    if let Some(sub) = sub_url {
        out_headers.push(("CaptionInfo.sec.samsung.com", sub.to_string()));
    }
    loop {
        let mut line = String::new();
        let n = reader
            .read_line(&mut line)
            .map_err(|e| format!("read upstream header: {e}"))?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            match key.as_str() {
                "content-length" => out_headers.push(("Content-Length", val)),
                "content-range" => out_headers.push(("Content-Range", val)),
                _ => {}
            }
        }
    }
    write_head(stream, &status, &out_headers).map_err(|e| format!("write response: {e}"))?;
    if head_only {
        let _ = stream.flush();
        return Ok(());
    }
    fetched.store(true, Ordering::Relaxed);
    let mut buffer = [0u8; 64 * 1024];
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                if let Err(err) = write_all_checked(stream, &buffer[..n], stop) {
                    return Err(format!("write stream: {err}"));
                }
            }
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(err) => return Err(format!("read upstream body: {err}")),
        }
    }
    let _ = stream.flush();
    Ok(())
}

fn serve_file(
    stream: &mut TcpStream,
    target: &ServeTarget,
    range_header: Option<&str>,
    head_only: bool,
    stop: &Arc<AtomicBool>,
    fetched: &Arc<AtomicBool>,
    sub_url: Option<&str>,
) -> Result<()> {
    let mut file = File::open(&target.path).map_err(|e| format!("open media: {e}"))?;
    let total = file
        .metadata()
        .map_err(|e| format!("media metadata: {e}"))?
        .len();
    let selection = match range_header {
        Some(header) => match parse_range(header, total) {
            Ok(range) => range,
            Err(()) => {
                let _ = write_head(
                    stream,
                    "416 Range Not Satisfiable",
                    &[
                        ("Content-Range", format!("bytes */{total}")),
                        ("Content-Length", "0".into()),
                    ],
                );
                return Ok(());
            }
        },
        None => ByteRange::Full,
    };
    let (start, length, status) = match selection {
        ByteRange::Full => (0, total, "200 OK"),
        ByteRange::Partial { start, end } => (start, end - start + 1, "206 Partial Content"),
    };
    let mut headers = vec![
        ("Content-Type", target.mime.clone()),
        ("Accept-Ranges", "bytes".into()),
        ("Content-Length", length.to_string()),
        (
            "contentFeatures.dlna.org",
            target.mode.dlna_features().to_string(),
        ),
        ("transferMode.dlna.org", "Streaming".into()),
    ];
    if matches!(selection, ByteRange::Partial { .. }) {
        let end = start + length.saturating_sub(1);
        headers.push(("Content-Range", format!("bytes {start}-{end}/{total}")));
    }
    if let Some(sub) = sub_url {
        headers.push(("CaptionInfo.sec.samsung.com", sub.to_string()));
    }
    write_head(stream, status, &headers).map_err(|e| format!("write response: {e}"))?;
    if head_only || length == 0 {
        let _ = stream.flush();
        return Ok(());
    }
    fetched.store(true, Ordering::Relaxed);
    file.seek(SeekFrom::Start(start))
        .map_err(|e| format!("seek media: {e}"))?;
    let mut remaining = length;
    let mut current_pos = start;
    let mut buffer = [0u8; 64 * 1024];
    while remaining > 0 {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let want = remaining.min(buffer.len() as u64);
        if let Some(waiter) = &target.piece_waiter
            && !waiter(current_pos, want, stop)
        {
            return Err("timed out waiting for torrent piece".into());
        }
        let read = file
            .read(&mut buffer[..want as usize])
            .map_err(|e| format!("read media: {e}"))?;
        if read == 0 {
            break;
        }
        if let Err(err) = write_all_checked(stream, &buffer[..read], stop) {
            return Err(format!("write stream: {err}"));
        }
        current_pos = current_pos.saturating_add(read as u64);
        remaining -= read as u64;
    }
    let _ = stream.flush();
    Ok(())
}

fn stream_ffmpeg(stream: &mut TcpStream, target: &ServeTarget, shared: &Shared) -> Result<()> {
    if shared.stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    if !media::command_available("ffmpeg") {
        send_error(
            stream,
            "503 Service Unavailable",
            "ffmpeg is not installed for the playback fallback",
        );
        return Ok(());
    }
    kill_children(&shared.children);
    if let Ok(mut slot) = shared.progress.lock() {
        *slot = None;
    }
    let mut args = match &target.url {
        Some(url) => media::ffmpeg_args_for_url(url, &target.mode),
        None => media::ffmpeg_args(&target.path, &target.mode),
    };
    let start_secs = shared.start_secs.load(Ordering::Relaxed);
    if start_secs > 0 {
        // Place `-ss <secs>` right before `-i` for fast input seek on respawn.
        if let Some(idx) = args.iter().position(|a| a == "-i") {
            args.insert(idx, start_secs.to_string());
            args.insert(idx, "-ss".to_string());
        }
    }
    if shared.stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    let mut child = match Command::new("ffmpeg")
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            send_error(
                stream,
                "503 Service Unavailable",
                &format!("could not start ffmpeg: {err}"),
            );
            return Ok(());
        }
    };
    let id = shared.next_child.fetch_add(1, Ordering::Relaxed);
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        send_error(stream, "500 Internal Server Error", "ffmpeg has no stdout");
        return Ok(());
    };
    let progress_reader = child.stderr.take().map(|stderr| {
        let progress_slot = Arc::clone(&shared.progress);
        thread::spawn(move || {
            let reader = BufReader::new(stderr);
            let mut state = media::FfmpegProgress::default();
            for line in reader.lines() {
                let Ok(line) = line else { break };
                if media::parse_progress_line(&line, &mut state)
                    && let Ok(mut slot) = progress_slot.lock()
                {
                    *slot = Some(state.clone());
                }
            }
        })
    });
    let mut stopped_early = false;
    if let Ok(mut guard) = shared.children.lock() {
        if shared.stop.load(Ordering::Relaxed) {
            stopped_early = true;
        } else {
            guard.push((id, child));
        }
    } else {
        let _ = child.kill();
        let _ = child.wait();
        if let Some(reader) = progress_reader {
            let _ = reader.join();
        }
        return Ok(());
    }
    if stopped_early {
        // Reap any child spawned concurrently with `stop()`.
        kill_children(&shared.children);
        if let Some(reader) = progress_reader {
            let _ = reader.join();
        }
        return Ok(());
    }

    // Read the first chunk before writing `200 OK` so immediate ffmpeg
    // startup failures return `502 Bad Gateway` instead of an empty stream.
    let mut buffer = [0u8; 32 * 1024];
    let first_read = match stdout.read(&mut buffer) {
        Ok(0) => {
            kill_one(&shared.children, id);
            if let Some(reader) = progress_reader {
                let _ = reader.join();
            }
            if !shared.stop.load(Ordering::Relaxed) {
                send_error(
                    stream,
                    "502 Bad Gateway",
                    "ffmpeg exited without producing media bytes",
                );
            }
            return Ok(());
        }
        Ok(n) => n,
        Err(err) => {
            kill_one(&shared.children, id);
            if let Some(reader) = progress_reader {
                let _ = reader.join();
            }
            if !shared.stop.load(Ordering::Relaxed) {
                send_error(
                    stream,
                    "502 Bad Gateway",
                    &format!("ffmpeg read failed: {err}"),
                );
            }
            return Err(format!("read ffmpeg output: {err}"));
        }
    };

    shared.fetched.store(true, Ordering::Relaxed);
    let sub_url = shared.subtitle.lock().ok().and_then(|slot| {
        slot.as_ref()
            .map(|(sub_id, _)| format!("{}/sub-{sub_id}.srt", shared.sub_base_url))
    });
    let headers = stream_headers(target, sub_url.as_deref());
    let mut headers: Vec<(&str, String)> = headers
        .into_iter()
        .filter(|(name, _)| *name != "Content-Length")
        .collect();
    headers.push(("Transfer-Encoding", "chunked".into()));
    if write_head(stream, "200 OK", &headers).is_err() {
        kill_one(&shared.children, id);
        if let Some(reader) = progress_reader {
            let _ = reader.join();
        }
        return Ok(());
    }

    let mut result = Ok(());
    let mut pending = first_read;
    loop {
        if shared.stop.load(Ordering::Relaxed) {
            break;
        }
        if pending > 0 {
            let chunk_head = format!("{pending:x}\r\n");
            if write_all_checked(stream, chunk_head.as_bytes(), &shared.stop).is_err()
                || write_all_checked(stream, &buffer[..pending], &shared.stop).is_err()
                || write_all_checked(stream, b"\r\n", &shared.stop).is_err()
                || stream.flush().is_err()
            {
                break;
            }
        }
        match stdout.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => pending = read,
            Err(err) => {
                result = Err(format!("read ffmpeg output: {err}"));
                break;
            }
        }
    }
    let _ = write_all_checked(stream, b"0\r\n\r\n", &shared.stop);
    let _ = stream.flush();
    kill_one(&shared.children, id);
    if let Some(reader) = progress_reader {
        let _ = reader.join();
    }
    result
}

fn kill_one(children: &Arc<Mutex<Vec<(u64, Child)>>>, id: u64) {
    let child = match children.lock() {
        Ok(mut guard) => guard
            .iter()
            .position(|(cid, _)| *cid == id)
            .map(|pos| guard.remove(pos).1),
        Err(_) => None,
    };
    if let Some(mut child) = child {
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_parsing_covers_open_suffix_and_invalid_ranges() {
        assert_eq!(
            parse_range("bytes=0-9", 100),
            Ok(ByteRange::Partial { start: 0, end: 9 })
        );
        assert_eq!(
            parse_range("bytes=90-", 100),
            Ok(ByteRange::Partial { start: 90, end: 99 })
        );
        assert_eq!(
            parse_range("bytes=-10", 100),
            Ok(ByteRange::Partial { start: 90, end: 99 })
        );
        assert_eq!(
            parse_range("bytes=-500", 100),
            Ok(ByteRange::Partial { start: 0, end: 99 })
        );
        assert_eq!(
            parse_range("bytes=50-500", 100),
            Ok(ByteRange::Partial { start: 50, end: 99 })
        );
        assert!(parse_range("bytes=100-101", 100).is_err());
        assert!(parse_range("bytes=10-5", 100).is_err());
        assert!(parse_range("bytes=0-1,4-5", 100).is_err());
        assert!(parse_range("items=0-1", 100).is_err());
        assert!(parse_range("bytes=0-1", 0).is_err());
    }

    #[test]
    fn token_comparison_and_percent_encoding() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert_eq!(
            percent_encode("My Movie (1).mp4"),
            "My%20Movie%20%281%29.mp4"
        );
        let token = random_token().unwrap();
        assert_eq!(token.len(), 32);
        assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn connection_slot_enforces_the_cap() {
        let counter = Arc::new(AtomicUsize::new(0));
        let a = ConnSlot::try_acquire(&counter, 1).unwrap();
        assert!(ConnSlot::try_acquire(&counter, 1).is_none());
        drop(a);
        assert!(ConnSlot::try_acquire(&counter, 1).is_some());
    }

    #[test]
    fn serves_a_file_with_ranges_and_rejects_a_bad_token() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("clip.mp4");
        std::fs::write(&file_path, b"0123456789abcdef").unwrap();
        let target = ServeTarget::local(&file_path, "video/mp4", PlayMode::Direct);
        let mut server = MediaServer::start_on(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            target,
            "tok123".into(),
        )
        .unwrap();
        let info = server.info().clone();
        let port = info.port;

        let request = |raw: &str| -> String {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            stream.write_all(raw.as_bytes()).unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).unwrap();
            response
        };

        let full = request("GET /s/tok123/clip.mp4 HTTP/1.1\r\nHost: x\r\n\r\n");
        assert!(full.starts_with("HTTP/1.1 200 OK"));
        assert!(full.contains("Content-Length: 16"));
        assert!(full.ends_with("0123456789abcdef"));

        let partial = request("GET /s/tok123/clip.mp4 HTTP/1.1\r\nRange: bytes=4-7\r\n\r\n");
        assert!(partial.starts_with("HTTP/1.1 206 Partial Content"));
        assert!(partial.contains("Content-Range: bytes 4-7/16"));
        assert!(partial.contains("Content-Length: 4"));
        assert!(partial.ends_with("4567"));

        let head = request("HEAD /s/tok123/clip.mp4 HTTP/1.1\r\n\r\n");
        assert!(head.contains("Content-Length: 16"));
        assert!(!head.ends_with("0123456789abcdef"));

        let bad = request("GET /s/nope/clip.mp4 HTTP/1.1\r\n\r\n");
        assert!(bad.starts_with("HTTP/1.1 403 Forbidden"));
        let missing = request("GET /other HTTP/1.1\r\n\r\n");
        assert!(missing.starts_with("HTTP/1.1 404 Not Found"));
        let invalid = request("GET /s/tok123/clip.mp4 HTTP/1.1\r\nRange: bytes=99-\r\n\r\n");
        assert!(invalid.starts_with("HTTP/1.1 416"));
        server.stop();
    }

    #[test]
    fn streamed_mpegts_urls_use_ts_extension() {
        assert_eq!(
            served_url_name("SaMple.avi", &PlayMode::Direct),
            "SaMple.avi"
        );
        assert_eq!(served_url_name("SaMple.avi", &PlayMode::Remux), "SaMple.ts");
        assert_eq!(
            served_url_name("SaMple.avi", &PlayMode::Transcode),
            "SaMple.ts"
        );
        assert_eq!(
            served_url_name(".hidden", &PlayMode::Transcode),
            ".hidden.ts"
        );
    }

    #[test]
    fn url_direct_relays_206_range_with_dlna_op_01() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("movie.mp4");
        std::fs::write(&file, b"0123456789abcdef").unwrap();
        let mut upstream = MediaServer::start_on(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            ServeTarget::local(&file, "video/mp4", PlayMode::Direct),
            "up".into(),
        )
        .unwrap();
        let mut relay = MediaServer::start_on(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            ServeTarget::url_direct(&upstream.info().url, "movie.mp4", "video/mp4"),
            "rel".into(),
        )
        .unwrap();
        let port = relay.info().port;
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(b"GET /s/rel/movie.mp4 HTTP/1.1\r\nRange: bytes=2-5\r\n\r\n")
            .unwrap();
        let mut buf = String::new();
        s.read_to_string(&mut buf).unwrap();
        assert!(buf.starts_with("HTTP/1.1 206 Partial Content"));
        assert!(buf.contains("contentFeatures.dlna.org: DLNA.ORG_OP=01"));
        assert!(buf.contains("Content-Range: bytes 2-5/16"));
        assert!(buf.contains("Content-Length: 4"));
        assert!(buf.ends_with("2345"));
        assert!(relay.has_fetched());
        relay.stop();
        upstream.stop();
    }
}
