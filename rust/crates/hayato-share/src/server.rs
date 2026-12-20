//! Ephemeral LAN HTTP server backing both **Hayato Share** and **Hayato Drop**.
//!
//! Zero resident daemons, zero new Cargo crates:
//! - Multi-threaded `std::net::TcpListener` bound to an ephemeral port.
//! - 128-bit CSPRNG token from `/dev/urandom` checked with constant-time equality.
//! - Active `hayato-theme` CSS variables injected into responsive mobile web cards.
//! - Supports single files, folders / multi-file ZIP bundles (via `zip`), inline
//!   images, text snippets (with HTTP-safe 1-tap copy), URLs, and two-way
//!   phone→Hayato upload (`/upload`) + clipboard push (`/clip`).
//! - 5-minute auto-expire TTL (extendable in-TUI) and automatic cleanup on `Drop`.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::SharePayload;

pub const DEFAULT_TTL: Duration = Duration::from_secs(300);
const MAX_UPLOAD_BYTES: u64 = 512 * 1024 * 1024;
const MAX_CLIP_BYTES: u64 = 1024 * 1024;
/// Total bytes one Share session accepts from phones before it answers 413.
pub const MAX_SESSION_UPLOAD_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Free space an upload must leave behind on the receiving filesystem.
pub const MIN_FREE_RESERVE_BYTES: u64 = 256 * 1024 * 1024;
/// Concurrent request handlers per LAN server (Share and Connect each).
pub const MAX_CONCURRENT_CONNS: usize = 32;
/// The whole request head must arrive within this window (slowloris guard).
pub const HEADER_DEADLINE: Duration = Duration::from_secs(10);

#[derive(Clone, Debug)]
pub struct TransferTelemetry {
    pub seq: u64,
    pub transfers: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub active_label: String,
    pub last_event: String,
    pub expires_at: Instant,
    pub expired: bool,
    /// Bytes accepted (or reserved by an upload in flight) this session.
    pub uploaded_total: u64,
}

impl Default for TransferTelemetry {
    fn default() -> Self {
        Self {
            seq: 0,
            transfers: 0,
            bytes_done: 0,
            bytes_total: 0,
            active_label: String::new(),
            last_event: "Waiting for a device on the same Wi-Fi\u{2026}".to_string(),
            expires_at: Instant::now() + DEFAULT_TTL,
            expired: false,
            uploaded_total: 0,
        }
    }
}

#[derive(Clone, Debug)]
pub enum ServeKind {
    File {
        path: PathBuf,
        filename: String,
        size: u64,
        mime: &'static str,
        is_image: bool,
        ephemeral: bool,
    },
    Text {
        content: String,
        label: String,
    },
    Url {
        url: String,
        title: String,
    },
    Receive {
        dest_dir: PathBuf,
    },
}

pub struct ShareServer {
    pub url: String,
    pub ip: String,
    pub port: u16,
    pub token: String,
    pub kind: ServeKind,
    stop: Arc<AtomicBool>,
    pub telemetry: Arc<Mutex<TransferTelemetry>>,
    ephemeral_path: Option<PathBuf>,
}

impl Drop for ShareServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(p) = self.ephemeral_path.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}

impl ShareServer {
    pub fn start(payload: &SharePayload, receive_dir: PathBuf) -> Result<Self, String> {
        let recv_dir = receive_dir.clone();
        let (kind, ephemeral_path) = prepare_serve_kind(payload, receive_dir)?;
        let ip = detect_lan_ip();
        let listener =
            bind_lan_listener(&ip).map_err(|e| format!("Could not bind LAN port: {e}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("Could not configure listener: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Could not read local port: {e}"))?
            .port();
        let token = generate_token();
        let url = format!("http://{ip}:{port}/{token}/");

        let stop = Arc::new(AtomicBool::new(false));
        let telemetry = Arc::new(Mutex::new(TransferTelemetry::default()));
        let theme_css = active_theme_css();

        let stop_bg = Arc::clone(&stop);
        let tel_bg = Arc::clone(&telemetry);
        let kind_bg = kind.clone();
        let token_bg = token.clone();
        let active_conns = Arc::new(AtomicUsize::new(0));

        std::thread::spawn(move || {
            while !stop_bg.load(Ordering::Relaxed) {
                let is_expired = tel_bg
                    .lock()
                    .map(|mut t| {
                        if Instant::now() >= t.expires_at {
                            if !t.expired {
                                t.expired = true;
                                t.seq += 1;
                                t.last_event =
                                    "Session expired (press r to extend +5 min)".to_string();
                            }
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if is_expired {
                    std::thread::sleep(Duration::from_millis(120));
                    continue;
                }
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let Some(slot) = ConnSlot::try_acquire(&active_conns, MAX_CONCURRENT_CONNS)
                        else {
                            // Over the cap: drop the socket instead of pinning a thread.
                            drop(stream);
                            continue;
                        };
                        let tok = token_bg.clone();
                        let k = kind_bg.clone();
                        let tel = Arc::clone(&tel_bg);
                        let css = theme_css.clone();
                        let rdir = recv_dir.clone();
                        std::thread::spawn(move || {
                            let _slot = slot;
                            handle_client(stream, &tok, &k, &rdir, &css, &tel);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(60));
                    }
                    Err(_) => break,
                }
            }
        });

        Ok(Self {
            url,
            ip,
            port,
            token,
            kind,
            stop,
            telemetry,
            ephemeral_path,
        })
    }

    pub fn extend_ttl(&self, extra: Duration) {
        if let Ok(mut t) = self.telemetry.lock() {
            let base = t.expires_at.max(Instant::now());
            t.expires_at = base + extra;
            t.expired = false;
            t.seq += 1;
            t.last_event = "Extended session by +5 minutes".to_string();
        }
    }

    pub fn snapshot(&self) -> TransferTelemetry {
        self.telemetry.lock().map(|t| t.clone()).unwrap_or_default()
    }
}

pub fn default_downloads_dir() -> PathBuf {
    dirs::download_dir().unwrap_or_else(|| {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
        PathBuf::from(home).join("Downloads")
    })
}

/// Counts one live request handler; the count drops when the slot is dropped.
pub struct ConnSlot(Arc<AtomicUsize>);

impl ConnSlot {
    pub fn try_acquire(counter: &Arc<AtomicUsize>, max: usize) -> Option<Self> {
        let prev = counter.fetch_add(1, Ordering::SeqCst);
        if prev >= max {
            counter.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        Some(Self(Arc::clone(counter)))
    }
}

impl Drop for ConnSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Bind an ephemeral port on the detected LAN address only, so the server does
/// not also answer on VPN, hotspot or container interfaces. Falls back to all
/// interfaces only when that address cannot be bound.
pub fn bind_lan_listener(ip: &str) -> std::io::Result<TcpListener> {
    match TcpListener::bind((ip, 0)) {
        Ok(l) => Ok(l),
        Err(_) => TcpListener::bind("0.0.0.0:0"),
    }
}

/// Bytes available to an unprivileged user on the filesystem holding `dir`.
pub fn free_space_bytes(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c_path` is a valid NUL-terminated string and `st` is a valid out pointer.
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut st) };
    if rc != 0 {
        return None;
    }
    Some((st.f_bavail as u64).saturating_mul(st.f_frsize as u64))
}

/// Decide whether an upload of `len` bytes may start. `used` is what this
/// session already accepted, `free` the bytes free on the target filesystem
/// (`None` when unknown, which does not block the upload).
pub fn upload_admission(
    len: u64,
    max_single: u64,
    used: u64,
    budget: u64,
    free: Option<u64>,
) -> Result<(), &'static str> {
    if len == 0 || len > max_single {
        return Err("Too large");
    }
    if used.saturating_add(len) > budget {
        return Err("Session quota reached");
    }
    if let Some(free) = free
        && free < len.saturating_add(MIN_FREE_RESERVE_BYTES)
    {
        return Err("Not enough free space");
    }
    Ok(())
}

/// Accept only `http://` and `https://` links with no control characters.
pub fn is_safe_http_url(raw: &str) -> bool {
    let t = raw.trim();
    let lower = t.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"));
    rest.is_some_and(|host| !host.is_empty())
        && t.len() <= 4096
        && !t.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Detect the primary LAN IPv4 address without sending any network packets.
pub fn detect_lan_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0")
        && sock.connect("8.8.8.8:80").is_ok()
        && let Ok(addr) = sock.local_addr()
    {
        return addr.ip().to_string();
    }
    "127.0.0.1".to_string()
}

/// Generate a 32-hex-character (128-bit) session token from `/dev/urandom`.
pub fn generate_token() -> String {
    let mut bytes = [0u8; 16];
    if let Ok(mut f) = File::open("/dev/urandom")
        && f.read_exact(&mut bytes).is_ok()
    {
        return bytes.iter().map(|b| format!("{b:02x}")).collect();
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "{:016x}{:016x}",
        nanos,
        nanos.rotate_left(17) ^ (u128::from(std::process::id()) << 32)
    )
}

/// Constant-time byte comparison to prevent token timing side channels.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Sanitize an uploaded filename to a safe basename (preventing path traversal).
pub fn sanitize_filename(raw: &str) -> String {
    let base = Path::new(raw)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("upload.bin");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_start_matches('.');
    if trimmed.is_empty() {
        "upload.bin".to_string()
    } else {
        trimmed.to_string()
    }
}

/// HTML-escape untrusted strings before interpolating into served HTML.
pub fn html_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

pub fn human_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GiB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

/// Atomically create a non-colliding file in `dest_dir`, appending `-1`, `-2`, …
/// if `safe_name` already exists. Received files are private (`0600`); the
/// person can relax the mode afterwards.
pub fn create_unique_file(dest_dir: &Path, safe_name: &str) -> std::io::Result<(PathBuf, File)> {
    std::fs::create_dir_all(dest_dir)?;
    let candidate = dest_dir.join(safe_name);
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&candidate)
    {
        Ok(f) => return Ok((candidate, f)),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let stem = Path::new(safe_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(safe_name);
    let ext = Path::new(safe_name)
        .extension()
        .and_then(|s| s.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    for i in 1..=9999 {
        let path = dest_dir.join(format!("{stem}-{i}{ext}"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(f) => return Ok((path, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "too many colliding filenames",
    ))
}

fn mime_for_path(path: &Path) -> (&'static str, bool) {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => ("image/png", true),
        "jpg" | "jpeg" => ("image/jpeg", true),
        "webp" => ("image/webp", true),
        "gif" => ("image/gif", true),
        "svg" => ("image/svg+xml", true),
        "zip" => ("application/zip", false),
        "pdf" => ("application/pdf", false),
        "mp4" => ("video/mp4", false),
        "mp3" => ("audio/mpeg", false),
        "txt" | "md" | "json" | "toml" | "rs" | "sh" => ("text/plain; charset=utf-8", false),
        _ => ("application/octet-stream", false),
    }
}

fn create_zip_bundle(paths: &[PathBuf]) -> Result<(PathBuf, String, u64), String> {
    let runtime = std::env::var("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    let base_name = if paths.len() == 1 {
        paths[0]
            .file_name()
            .and_then(|n| n.to_str())
            .map(sanitize_filename)
            .unwrap_or_else(|| "bundle".to_string())
    } else {
        format!("hayato-share-{}items", paths.len())
    };
    let zip_name = format!("{base_name}.zip");
    let zip_path = runtime.join(format!(
        "hayato-share-{}-{}.zip",
        std::process::id(),
        &generate_token()[..8]
    ));
    let _ = std::fs::remove_file(&zip_path);

    // `-y` stores a symlink as a link instead of following it into ~/.ssh or
    // ~/.config; `--` ends option parsing so a file named `-x…` stays a path.
    let mut cmd = Command::new("zip");
    cmd.arg("-r").arg("-q").arg("-y").arg(&zip_path).arg("--");
    for p in paths {
        cmd.arg(p);
    }
    let status = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("zip failed to start: {e}"))?;
    if !status.status.success() {
        let err = String::from_utf8_lossy(&status.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "zip failed to archive selection".to_string()
        } else {
            format!("zip failed: {err}")
        });
    }
    let size = std::fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0);
    Ok((zip_path, zip_name, size))
}

pub fn prepare_serve_kind(
    payload: &SharePayload,
    receive_dir: PathBuf,
) -> Result<(ServeKind, Option<PathBuf>), String> {
    match payload {
        SharePayload::File(path) => {
            let meta = std::fs::metadata(path)
                .map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
            if meta.is_dir() {
                let (zip_path, zip_name, size) = create_zip_bundle(std::slice::from_ref(path))?;
                Ok((
                    ServeKind::File {
                        path: zip_path.clone(),
                        filename: zip_name,
                        size,
                        mime: "application/zip",
                        is_image: false,
                        ephemeral: true,
                    },
                    Some(zip_path),
                ))
            } else {
                let filename = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("file")
                    .to_string();
                let (mime, is_image) = mime_for_path(path);
                Ok((
                    ServeKind::File {
                        path: path.clone(),
                        filename,
                        size: meta.len(),
                        mime,
                        is_image,
                        ephemeral: false,
                    },
                    None,
                ))
            }
        }
        SharePayload::Files(paths) => {
            if paths.is_empty() {
                return Err("No files selected to share".to_string());
            }
            if paths.len() == 1 && paths[0].is_file() {
                return prepare_serve_kind(&SharePayload::File(paths[0].clone()), receive_dir);
            }
            let (zip_path, zip_name, size) = create_zip_bundle(paths)?;
            Ok((
                ServeKind::File {
                    path: zip_path.clone(),
                    filename: zip_name,
                    size,
                    mime: "application/zip",
                    is_image: false,
                    ephemeral: true,
                },
                Some(zip_path),
            ))
        }
        SharePayload::Image {
            path, ephemeral, ..
        } => {
            let meta = std::fs::metadata(path)
                .map_err(|e| format!("Cannot read image {}: {e}", path.display()))?;
            let filename = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("image.png")
                .to_string();
            let (mime, _) = mime_for_path(path);
            Ok((
                ServeKind::File {
                    path: path.clone(),
                    filename,
                    size: meta.len(),
                    mime,
                    is_image: true,
                    ephemeral: *ephemeral,
                },
                ephemeral.then(|| path.clone()),
            ))
        }
        SharePayload::Text { content, label, .. } => Ok((
            ServeKind::Text {
                content: content.clone(),
                label: label.clone().unwrap_or_else(|| "Shared Text".to_string()),
            },
            None,
        )),
        // Every source (CLI `--url`, a manifest, Connect offers) passes here, so
        // the scheme check lives here: anything but http(s) is served as text,
        // never placed in an href (`javascript:`/`data:` stay inert).
        SharePayload::Url { url, title, .. } if is_safe_http_url(url) => Ok((
            ServeKind::Url {
                url: url.trim().to_string(),
                title: title.clone().unwrap_or_else(|| url.trim().to_string()),
            },
            None,
        )),
        SharePayload::Url { url, title, .. } => Ok((
            ServeKind::Text {
                content: url.clone(),
                label: title.clone().unwrap_or_else(|| "Shared Text".to_string()),
            },
            None,
        )),
        SharePayload::Receive { dest_dir } => Ok((
            ServeKind::Receive {
                dest_dir: if dest_dir.as_os_str().is_empty() {
                    receive_dir
                } else {
                    dest_dir.clone()
                },
            },
            None,
        )),
    }
}

#[derive(Clone)]
pub struct ThemeCss {
    pub slug: String,
    pub bg: String,
    pub bg_deep: String,
    pub surface: String,
    pub surface_hi: String,
    pub border: String,
    pub text: String,
    pub body: String,
    pub muted: String,
    pub accent: String,
    pub cursor: String,
    pub gold: String,
    pub ok: String,
    pub danger: String,
}

pub fn active_theme_css() -> ThemeCss {
    let paths = hayato_theme::store::Paths::from_env();
    let slug = hayato_theme::store::active(&paths).unwrap_or_else(|| "tokyo-night".to_string());
    hayato_theme::builtin::get(&slug)
        .or_else(|| hayato_theme::builtin::get("tokyo-night"))
        .and_then(|text| hayato_theme::Theme::parse(text).ok())
        .map(|t| {
            let r = t.roles();
            ThemeCss {
                slug: slug.clone(),
                bg: t.colors.background.hashed(),
                bg_deep: r.faint.hashed(),
                surface: r.surface.hashed(),
                surface_hi: r.surface_alt.hashed(),
                border: r.border.hashed(),
                text: r.strong.hashed(),
                body: r.text.hashed(),
                muted: r.dim.hashed(),
                accent: r.accent.hashed(),
                cursor: r.accent_alt.hashed(),
                gold: r.warn.hashed(),
                ok: r.ok.hashed(),
                danger: r.danger.hashed(),
            }
        })
        .unwrap_or(ThemeCss {
            slug: "tokyo-night".to_string(),
            bg: "#1a1b26".to_string(),
            bg_deep: "#16161e".to_string(),
            surface: "#24283b".to_string(),
            surface_hi: "#292e42".to_string(),
            border: "#3b4261".to_string(),
            text: "#c0caf5".to_string(),
            body: "#a9b1d6".to_string(),
            muted: "#565f89".to_string(),
            accent: "#7dcfff".to_string(),
            cursor: "#ff9e64".to_string(),
            gold: "#e0af68".to_string(),
            ok: "#9ece6a".to_string(),
            danger: "#f7768e".to_string(),
        })
}

pub fn security_headers(content_type: &str, content_len: usize) -> String {
    format!(
        "HTTP/1.1 200 OK\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {content_len}\r\n\
         Cache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\n\
         Content-Security-Policy: default-src 'self' 'unsafe-inline'; connect-src 'self' wss: https:; img-src 'self' data:\r\n\
         Connection: close\r\n\r\n"
    )
}

fn render_mobile_page(token: &str, kind: &ServeKind, css: &ThemeCss) -> String {
    let open_recv = matches!(kind, ServeKind::Receive { .. });
    let (term_title, term_meta, kind_chip, primary) = match kind {
        ServeKind::File {
            filename,
            size,
            is_image,
            ..
        } => {
            let safe_name = html_escape(filename);
            let sz = human_size(*size);
            let preview = if *is_image {
                format!(
                    "<img class='preview' src='/{token}/raw' alt='{safe_name}'><p class='hint'>Long-press image to Save to Photos</p>"
                )
            } else {
                String::new()
            };
            let body = format!(
                "<h2 class='item-title'>{safe_name}</h2>{preview}\
                 <div class='actions'>\
                   <a class='btn btn-primary' href='/{token}/download' download='{safe_name}'>Download File</a>\
                   <button id='webshare' class='btn' style='display:none' onclick='shareFile()'>Share via Phone\u{2026}</button>\
                 </div>\
                 <script>if(navigator.share){{document.getElementById('webshare').style.display='inline-flex';}}\
                 async function shareFile(){{try{{const r=await fetch('/{token}/download');const b=await r.blob();\
                 const f=new File([b],{fname_js},{{type:b.type}});await navigator.share({{files:[f],title:{fname_js}}});}}catch(_e){{}}}}</script>",
                fname_js = serde_json::to_string(filename).unwrap_or_else(|_| "\"file\"".to_string())
            );
            ("share --file".to_string(), sz.clone(), format!("FILE · {sz}"), body)
        }
        ServeKind::Text { content, label } => {
            let safe_label = html_escape(label);
            let safe_body = html_escape(content);
            let sz = human_size(content.len() as u64);
            let body = format!(
                "<h2 class='item-title'>{safe_label}</h2>\
                 <textarea id='txt' readonly>{safe_body}</textarea>\
                 <div class='actions'>\
                   <button class='btn btn-primary' onclick='copyTxt()'>Copy Text</button>\
                   <a class='btn' href='/{token}/download' download='hayato-share.txt'>Download .txt</a>\
                   <button id='webshare' class='btn' style='display:none' onclick='shareTxt()'>Share\u{2026}</button>\
                 </div><p id='cp' class='hint'></p>\
                 <script>if(navigator.share){{document.getElementById('webshare').style.display='inline-flex';}}\
                 function copyTxt(){{const el=document.getElementById('txt');el.select();el.setSelectionRange(0,999999);\
                 if(navigator.clipboard&&navigator.clipboard.writeText){{navigator.clipboard.writeText(el.value).then(()=>{{document.getElementById('cp').textContent='Copied!';}}).catch(()=>{{document.execCommand('copy');document.getElementById('cp').textContent='Copied!';}});}}\
                 else{{document.execCommand('copy');document.getElementById('cp').textContent='Copied!';}}}}\
                 async function shareTxt(){{try{{await navigator.share({{text:document.getElementById('txt').value}});}}catch(_e){{}}}}</script>"
            );
            ("share --text".to_string(), sz.clone(), format!("TEXT · {sz}"), body)
        }
        ServeKind::Url { url, title } => {
            let safe_title = html_escape(title);
            let safe_url = html_escape(url);
            let body = format!(
                "<h2 class='item-title'>{safe_title}</h2>\
                 <p class='url'>{safe_url}</p>\
                 <textarea id='txt' style='position:absolute;left:-9999px' readonly>{safe_url}</textarea>\
                 <div class='actions'>\
                   <a class='btn btn-primary' href='{safe_url}' rel='noopener noreferrer'>Open Link</a>\
                   <button class='btn' onclick='copyUrl()'>Copy Link</button>\
                   <button id='webshare' class='btn' style='display:none' onclick='shareUrl()'>Share\u{2026}</button>\
                 </div><p id='cp' class='hint'></p>\
                 <script>if(navigator.share){{document.getElementById('webshare').style.display='inline-flex';}}\
                 function copyUrl(){{const el=document.getElementById('txt');el.select();if(navigator.clipboard){{navigator.clipboard.writeText(el.value).catch(()=>document.execCommand('copy'));}}else{{document.execCommand('copy');}}document.getElementById('cp').textContent='Link copied!';}}\
                 async function shareUrl(){{try{{await navigator.share({{url:document.getElementById('txt').value}});}}catch(_e){{}}}}</script>"
            );
            ("share --url".to_string(), "http(s)".to_string(), "LINK".to_string(), body)
        }
        ServeKind::Receive { .. } => (
            "share --receive".to_string(),
            "~/Downloads".to_string(),
            "RECEIVE".to_string(),
            "<h2 class='item-title'>Send to Hayato</h2>\
             <p class='hint'>Upload files directly to ~/Downloads or push text straight to the desktop clipboard.</p>"
                .to_string(),
        ),
    };

    let details_open = if open_recv { " open" } else { "" };
    let safe_slug = html_escape(&css.slug);
    let recv_drawer = format!(
        "<section class='term'>\
           <div class='term-head'><span class='term-title'><span class='dot'></span>send \u{2192} hayato</span><span class='term-meta'>~/Downloads + clip</span></div>\
           <div class='term-body'>\
             <details class='drawer'{details_open}><summary>Upload files or push clipboard</summary>\
               <div class='recv-box'>\
                 <input id='uf' type='file' multiple>\
                 <button class='btn btn-primary' onclick='upFiles()'>Upload to ~/Downloads</button>\
                 <progress id='up' value='0' max='100' style='display:none'></progress>\
                 <p id='us' class='hint'></p>\
                 <hr>\
                 <textarea id='ct' rows='3' placeholder='Paste text or URL to send to Hayato clipboard\u{2026}'></textarea>\
                 <button class='btn' onclick='sendClip()'>Send to Clipboard</button>\
                 <p id='cs' class='hint'></p>\
               </div>\
             </details>\
           </div>\
         </section>\
         <script>\
         function upFiles(){{const inp=document.getElementById('uf');if(!inp.files.length)return;\
         const bar=document.getElementById('up');const st=document.getElementById('us');bar.style.display='block';\
         let idx=0;function next(){{if(idx>=inp.files.length){{st.textContent='Sent '+inp.files.length+' file(s) to ~/Downloads!';return;}}\
         const f=inp.files[idx++];st.textContent='Uploading '+f.name+'...';\
         const xhr=new XMLHttpRequest();xhr.open('POST','/{token}/upload');xhr.setRequestHeader('X-Filename',f.name);\
         xhr.upload.onprogress=e=>{{if(e.lengthComputable)bar.value=Math.round((e.loaded/e.total)*100);}};\
         xhr.onload=()=>{{if(xhr.status===200)next();else st.textContent='Upload failed ('+xhr.status+')';}};\
         xhr.onerror=()=>{{st.textContent='Network error';}};xhr.send(f);}}next();}}\
         async function sendClip(){{const t=document.getElementById('ct').value;if(!t)return;\
         const r=await fetch('/{token}/clip',{{method:'POST',body:t}});\
         document.getElementById('cs').textContent=r.ok?'Copied to Hayato clipboard!':'Failed';}}\
         const THEMES=['active','tokyo-night','hackerman','solarized','gruvbox','nord','catppuccin-latte'];\
         let ti=0;\
         function cycleTheme(){{ti=(ti+1)%THEMES.length;const th=THEMES[ti];document.documentElement.setAttribute('data-theme',th);\
         const n=document.getElementById('tname');if(n)n.textContent=th==='active'?{slug_js}:th;}}\
         document.addEventListener('keydown',e=>{{if(e.ctrlKey&&e.key.toLowerCase()==='t'){{e.preventDefault();cycleTheme();}}}});\
         </script>",
        slug_js =
            serde_json::to_string(&css.slug).unwrap_or_else(|_| "\"tokyo-night\"".to_string())
    );

    format!(
        "<!doctype html><html lang='en' data-theme='active'><head><meta charset='utf-8'>\
         <meta name='viewport' content='width=device-width,initial-scale=1'>\
         <meta name='theme-color' content='{bg_deep}'>\
         <title>Hayato_ Share · LAN Drop</title><style>\
         :root,[data-theme='active']{{\
           --bg:{bg};--bg-deep:{bg_deep};--surface:{surface};--surface-hi:{surface_hi};\
           --border:{border};--text:{text};--body:{body};--muted:{muted};\
           --accent:{accent};--cursor:{cursor};--gold:{gold};--ok:{ok};--danger:{danger};\
           --shadow:rgba(0,0,0,.45);--nav-bg:rgba(22,22,30,.90);\
           --mono:ui-monospace,'JetBrains Mono',SFMono-Regular,Menlo,Consolas,monospace}}\
         [data-theme='tokyo-night']{{--bg:#1a1b26;--bg-deep:#16161e;--surface:#24283b;--surface-hi:#292e42;--border:#3b4261;--text:#c0caf5;--body:#a9b1d6;--muted:#565f89;--accent:#7dcfff;--cursor:#ff9e64;--gold:#e0af68;--ok:#9ece6a;--danger:#f7768e;--nav-bg:rgba(22,22,30,.90)}}\
         [data-theme='hackerman']{{--bg:#0b0f10;--bg-deep:#070a0b;--surface:#12191c;--surface-hi:#182328;--border:#22443a;--text:#d4f5e9;--body:#9ad8c1;--muted:#4c7a6b;--accent:#00ff9c;--cursor:#00d4ff;--gold:#a6ff00;--ok:#00ff9c;--danger:#ff4d6d;--nav-bg:rgba(7,10,11,.92)}}\
         [data-theme='solarized']{{--bg:#002b36;--bg-deep:#001f27;--surface:#073642;--surface-hi:#0d4554;--border:#1e4a55;--text:#eee8d5;--body:#93a1a1;--muted:#657b83;--accent:#2aa198;--cursor:#e8743b;--gold:#b58900;--ok:#859900;--danger:#dc322f;--nav-bg:rgba(0,31,39,.92)}}\
         [data-theme='gruvbox']{{--bg:#282828;--bg-deep:#1d2021;--surface:#32302f;--surface-hi:#3c3836;--border:#504945;--text:#ebdbb2;--body:#d5c4a1;--muted:#928374;--accent:#83a598;--cursor:#fe8019;--gold:#fabd2f;--ok:#b8bb26;--danger:#fb4934;--nav-bg:rgba(29,32,33,.92)}}\
         [data-theme='nord']{{--bg:#2e3440;--bg-deep:#242933;--surface:#3b4252;--surface-hi:#434c5e;--border:#4c566a;--text:#eceff4;--body:#d8dee9;--muted:#7b88a1;--accent:#88c0d0;--cursor:#d08770;--gold:#ebcb8b;--ok:#a3be8c;--danger:#bf616a;--nav-bg:rgba(36,41,51,.92)}}\
         [data-theme='catppuccin-latte']{{--bg:#eff1f5;--bg-deep:#e6e9ef;--surface:#ffffff;--surface-hi:#dce0e8;--border:#bcc0cc;--text:#4c4f69;--body:#5c5f77;--muted:#7c7f93;--accent:#1e66f5;--cursor:#fe640b;--gold:#df8e1d;--ok:#40a02b;--danger:#d20f39;--shadow:rgba(76,79,105,.14);--nav-bg:rgba(230,233,239,.92)}}\
         *{{box-sizing:border-box}}\
         body{{margin:0;background:var(--bg);color:var(--body);font-family:var(--mono);font-size:14px;line-height:1.55;-webkit-font-smoothing:antialiased;padding-bottom:2rem}}\
         .bar-nav{{position:sticky;top:0;z-index:20;background:var(--nav-bg);backdrop-filter:blur(10px);border-bottom:1px solid var(--surface-hi)}}\
         .bar-in{{max-width:560px;margin:0 auto;padding:8px 14px;display:flex;align-items:center;gap:10px;flex-wrap:wrap}}\
         .brand{{display:inline-flex;align-items:center;gap:8px;color:var(--text);font-weight:800;font-size:15px;letter-spacing:-.03em}}\
         .mark{{padding:2px 7px;border:1px solid var(--border);background:var(--surface);border-radius:4px;font-size:13px}}\
         .cur{{color:var(--cursor)}}.blink{{animation:blink 1.05s steps(1) infinite}}@keyframes blink{{50%{{opacity:0}}}}\
         .bar-right{{margin-left:auto;display:flex;align-items:center;gap:8px}}\
         .theme-btn{{display:inline-flex;align-items:center;gap:6px;padding:4px 9px;background:var(--surface);color:var(--text);border:1px solid var(--border);border-radius:4px;font-family:var(--mono);font-size:11.5px;cursor:pointer}}\
         .theme-btn:hover{{border-color:var(--accent)}}\
         .sw{{width:8px;height:8px;border-radius:2px;background:linear-gradient(135deg,var(--gold),var(--accent))}}\
         .ver-pill{{font-size:11.5px;color:var(--ok);padding:3px 8px;border:1px solid var(--surface-hi);background:var(--bg-deep);border-radius:4px}}\
         .wrap{{max-width:560px;margin:0 auto;padding:14px;display:flex;flex-direction:column;gap:14px}}\
         .hero-strip{{display:flex;flex-direction:column;gap:8px}}\
         .status-line{{display:inline-flex;align-items:center;gap:8px;width:fit-content;font-size:12px;color:var(--accent);background:var(--surface);border:1px solid var(--surface-hi);padding:4px 10px;border-radius:4px}}\
         .pulse{{width:7px;height:7px;border-radius:50%;background:var(--ok)}}\
         .chips{{display:flex;flex-wrap:wrap;gap:6px}}\
         .t-chip{{padding:2px 7px;background:var(--bg-deep);border:1px solid var(--surface-hi);border-radius:4px;font-size:11.5px;color:var(--muted)}}\
         .t-chip b{{color:var(--text)}}\
         .term{{background:var(--bg-deep);border:1px solid var(--border);border-radius:8px;overflow:hidden;box-shadow:0 12px 32px var(--shadow)}}\
         .term-head{{display:flex;align-items:center;justify-content:space-between;gap:10px;padding:8px 13px;background:var(--surface);border-bottom:1px solid var(--surface-hi);font-size:12.5px}}\
         .term-title{{display:inline-flex;align-items:center;gap:8px;color:var(--text);font-weight:700}}\
         .dot{{width:8px;height:8px;border-radius:50%;background:var(--cursor);display:inline-block}}\
         .term-meta{{font-size:11.5px;color:var(--muted)}}\
         .term-body{{padding:13px}}\
         .item-title{{margin:0 0 10px;font-size:1.1rem;color:var(--text);word-break:break-word}}\
         .url{{font-family:var(--mono);font-size:12.5px;color:var(--accent);word-break:break-all;background:var(--bg);padding:8px 10px;border-radius:6px;border:1px solid var(--border);margin:0 0 10px}}\
         .preview{{width:100%;max-height:52vh;object-fit:contain;border-radius:6px;border:1px solid var(--border);background:var(--bg);margin-bottom:6px}}\
         textarea,input[type=file]{{width:100%;background:var(--bg);color:var(--text);border:1px solid var(--border);border-radius:5px;padding:8px 10px;font-family:var(--mono);font-size:12.5px}}\
         textarea{{min-height:100px;resize:vertical}}\
         .actions{{display:flex;flex-wrap:wrap;gap:8px;margin-top:10px}}\
         .btn{{display:inline-flex;align-items:center;justify-content:center;gap:6px;padding:8px 12px;border-radius:5px;font-family:var(--mono);font-size:12.5px;font-weight:700;border:1px solid var(--border);background:var(--surface);color:var(--text);cursor:pointer;text-decoration:none;transition:transform .1s ease,border-color .15s ease}}\
         .btn:hover{{transform:translateY(-1px);border-color:var(--accent)}}\
         .btn-primary{{background:var(--accent);border-color:var(--accent);color:var(--bg-deep)}}\
         .hint{{color:var(--muted);font-size:12px;margin:6px 0 0}}hr{{border:0;border-top:1px solid var(--surface-hi);margin:10px 0}}\
         summary{{cursor:pointer;font-weight:700;color:var(--accent);font-size:13px}}.recv-box{{margin-top:10px;display:flex;flex-direction:column;gap:8px}}\
         progress{{width:100%;height:7px;accent-color:var(--ok)}}\
         </style></head><body>\
         <header class='bar-nav'><div class='bar-in'>\
           <span class='brand'><span class='mark'>H<span class='cur'>_</span></span>Hayato<span class='cur blink'>_</span></span>\
           <span class='ver-pill'>SHARE // LAN</span>\
           <div class='bar-right'>\
             <button class='theme-btn' onclick='cycleTheme()' type='button'><span class='sw'></span><span class='cur'>^T</span> <span id='tname'>{safe_slug}</span></button>\
           </div>\
         </div></header>\
         <main class='wrap'>\
           <section class='hero-strip'>\
             <div class='status-line'><span class='pulse'></span><span>HAYATO SHARE · zero daemon · ephemeral LAN drop</span></div>\
             <div class='chips'>\
               <span class='t-chip'><b>{kind_chip}</b></span>\
               <span class='t-chip'><b>Zero-install</b> browser drop</span>\
               <span class='t-chip'><b>Auto-expire</b> 5m</span>\
             </div>\
           </section>\
           <section class='term'>\
             <div class='term-head'><span class='term-title'><span class='dot'></span>{term_title}</span><span class='term-meta'>{term_meta}</span></div>\
             <div class='term-body'>{primary}</div>\
           </section>\
           {recv_drawer}\
         </main></body></html>",
        bg = css.bg,
        bg_deep = css.bg_deep,
        surface = css.surface,
        surface_hi = css.surface_hi,
        border = css.border,
        text = css.text,
        body = css.body,
        muted = css.muted,
        accent = css.accent,
        cursor = css.cursor,
        gold = css.gold,
        ok = css.ok,
        danger = css.danger
    )
}

fn handle_client(
    mut stream: TcpStream,
    token: &str,
    kind: &ServeKind,
    default_recv_dir: &Path,
    css: &ThemeCss,
    telemetry: &Arc<Mutex<TransferTelemetry>>,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let mut header_buf = Vec::with_capacity(4096);
    let mut byte = [0u8; 1];
    let head_started = Instant::now();
    while header_buf.len() < 16_384 {
        if head_started.elapsed() > HEADER_DEADLINE {
            return;
        }
        match stream.read(&mut byte) {
            Ok(0) | Err(_) => return,
            Ok(_) => {
                header_buf.push(byte[0]);
                if header_buf.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
        }
    }
    let header_str = String::from_utf8_lossy(&header_buf);
    let mut lines = header_str.lines();
    let req_line = lines.next().unwrap_or("");
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let req_path = parts.next().unwrap_or("");

    let mut content_length: u64 = 0;
    let mut filename_hdr = String::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().unwrap_or(0);
            } else if k.eq_ignore_ascii_case("x-filename") {
                filename_hdr = v.trim().to_string();
            }
        }
    }

    let prefix = format!("/{token}");
    let req_bytes = req_path.as_bytes();
    let pref_bytes = prefix.as_bytes();
    if req_bytes.len() < pref_bytes.len()
        || !constant_time_eq(&req_bytes[..pref_bytes.len()], pref_bytes)
    {
        let _ = stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 9\r\n\r\nForbidden");
        return;
    }
    let sub = &req_path[prefix.len()..];

    match (method, sub) {
        ("GET", "" | "/") => {
            let html = render_mobile_page(token, kind, css);
            let hdr = security_headers("text/html; charset=utf-8", html.len());
            let _ = stream.write_all(hdr.as_bytes());
            let _ = stream.write_all(html.as_bytes());
        }
        ("GET", "/download" | "/raw") => match kind {
            ServeKind::File {
                path,
                filename,
                size,
                mime,
                ..
            } => {
                if let Ok(mut file) = File::open(path) {
                    // Never serve untrusted SVGs inline on the token origin without sandbox CSP.
                    let is_svg = mime.starts_with("image/svg");
                    let disp = if sub == "/raw" && !is_svg {
                        "inline".to_string()
                    } else {
                        format!("attachment; filename=\"{}\"", sanitize_filename(filename))
                    };
                    let csp = if is_svg {
                        "Content-Security-Policy: sandbox\r\n"
                    } else {
                        ""
                    };
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\n\
                         Content-Disposition: {disp}\r\n\
                         {csp}\
                         Content-Length: {size}\r\n\
                         Cache-Control: no-store\r\n\
                         X-Content-Type-Options: nosniff\r\n\
                         Connection: close\r\n\r\n"
                    );
                    if stream.write_all(hdr.as_bytes()).is_ok() {
                        if let Ok(mut t) = telemetry.lock() {
                            t.bytes_done = 0;
                            t.bytes_total = *size;
                            t.active_label = format!("Sending {filename}");
                            t.seq += 1;
                        }
                        let mut buf = [0u8; 32_768];
                        let mut sent: u64 = 0;
                        let mut ok = true;
                        loop {
                            match file.read(&mut buf) {
                                Ok(0) => break,
                                Ok(n) => {
                                    if stream.write_all(&buf[..n]).is_err() {
                                        ok = false;
                                        break;
                                    }
                                    sent += n as u64;
                                    if let Ok(mut t) = telemetry.lock() {
                                        t.bytes_done = sent;
                                        t.seq += 1;
                                    }
                                }
                                Err(_) => {
                                    ok = false;
                                    break;
                                }
                            }
                        }
                        if let Ok(mut t) = telemetry.lock() {
                            t.active_label.clear();
                            if ok {
                                t.transfers += 1;
                                t.bytes_done = *size;
                                t.last_event = format!("Sent {filename} ({})", human_size(*size));
                            }
                            t.seq += 1;
                        }
                    }
                } else {
                    let _ = stream
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\n\r\nNot Found");
                }
            }
            ServeKind::Text { content, .. } => {
                let bytes = content.as_bytes();
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\n\
                     Content-Disposition: attachment; filename=\"hayato-share.txt\"\r\n\
                     Content-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                    bytes.len()
                );
                if stream.write_all(hdr.as_bytes()).is_ok()
                    && stream.write_all(bytes).is_ok()
                    && let Ok(mut t) = telemetry.lock()
                {
                    t.transfers += 1;
                    t.last_event = format!("Sent text ({})", human_size(bytes.len() as u64));
                    t.seq += 1;
                }
            }
            _ => {
                let _ = stream
                    .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\n\r\nNot Found");
            }
        },
        ("POST", "/upload") => {
            let dest_dir = match kind {
                ServeKind::Receive { dest_dir } => dest_dir.as_path(),
                _ => default_recv_dir,
            };
            if std::fs::create_dir_all(dest_dir).is_err() {
                let _ = stream.write_all(b"HTTP/1.1 500 Error\r\nContent-Length: 5\r\n\r\nError");
                return;
            }
            // Reserve the bytes up front so parallel uploads cannot overshoot.
            let admitted = telemetry
                .lock()
                .map(|mut t| {
                    let verdict = upload_admission(
                        content_length,
                        MAX_UPLOAD_BYTES,
                        t.uploaded_total,
                        MAX_SESSION_UPLOAD_BYTES,
                        free_space_bytes(dest_dir),
                    );
                    if verdict.is_ok() {
                        t.uploaded_total = t.uploaded_total.saturating_add(content_length);
                    }
                    verdict
                })
                .unwrap_or(Err("Busy"));
            if let Err(reason) = admitted {
                let resp = format!(
                    "HTTP/1.1 413 Payload Too Large\r\nContent-Length: {}\r\n\r\n{reason}",
                    reason.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                return;
            }
            let release = |t: &Arc<Mutex<TransferTelemetry>>| {
                if let Ok(mut t) = t.lock() {
                    t.uploaded_total = t.uploaded_total.saturating_sub(content_length);
                }
            };
            let safe_name = sanitize_filename(&filename_hdr);
            if let Ok((dest_path, mut out_file)) = create_unique_file(dest_dir, &safe_name) {
                let saved_name = dest_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&safe_name)
                    .to_string();
                if let Ok(mut t) = telemetry.lock() {
                    t.bytes_done = 0;
                    t.bytes_total = content_length;
                    t.active_label = format!("Receiving {saved_name}");
                    t.seq += 1;
                }
                let mut remaining = content_length;
                let mut buf = [0u8; 32_768];
                let mut got: u64 = 0;
                let mut ok = true;
                while remaining > 0 {
                    let want = (remaining as usize).min(buf.len());
                    match stream.read(&mut buf[..want]) {
                        Ok(0) | Err(_) => {
                            ok = false;
                            break;
                        }
                        Ok(n) => {
                            if out_file.write_all(&buf[..n]).is_err() {
                                ok = false;
                                break;
                            }
                            remaining -= n as u64;
                            got += n as u64;
                            if let Ok(mut t) = telemetry.lock() {
                                t.bytes_done = got;
                                t.seq += 1;
                            }
                        }
                    }
                }
                if ok && out_file.sync_all().is_ok() {
                    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nOK");
                    if let Ok(mut t) = telemetry.lock() {
                        t.transfers += 1;
                        t.active_label.clear();
                        t.last_event = format!(
                            "Received {saved_name} ({}) \u{2192} {}",
                            human_size(content_length),
                            dest_dir.display()
                        );
                        t.seq += 1;
                    }
                } else {
                    release(telemetry);
                    if let Ok(mut t) = telemetry.lock() {
                        t.active_label.clear();
                        t.seq += 1;
                    }
                    let _ = std::fs::remove_file(&dest_path);
                    let _ =
                        stream.write_all(b"HTTP/1.1 500 Error\r\nContent-Length: 5\r\n\r\nError");
                }
            } else {
                release(telemetry);
                let _ = stream.write_all(b"HTTP/1.1 500 Error\r\nContent-Length: 5\r\n\r\nError");
            }
        }
        ("POST", "/clip") => {
            if content_length == 0 || content_length > MAX_CLIP_BYTES {
                let _ = stream.write_all(
                    b"HTTP/1.1 413 Payload Too Large\r\nContent-Length: 9\r\n\r\nToo large",
                );
                return;
            }
            let mut body = vec![0u8; content_length as usize];
            if stream.read_exact(&mut body).is_ok() {
                let text = String::from_utf8_lossy(&body).to_string();
                let copied = Command::new("wl-copy")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .and_then(|mut child| {
                        if let Some(mut stdin) = child.stdin.take() {
                            let _ = stdin.write_all(text.as_bytes());
                        }
                        child.wait()
                    })
                    .map(|s| s.success())
                    .unwrap_or(false);
                if copied {
                    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nOK");
                    if let Ok(mut t) = telemetry.lock() {
                        t.transfers += 1;
                        t.last_event = format!(
                            "Received snippet ({}) \u{2192} clipboard",
                            human_size(content_length)
                        );
                        t.seq += 1;
                    }
                } else {
                    let _ =
                        stream.write_all(b"HTTP/1.1 500 Error\r\nContent-Length: 5\r\n\r\nError");
                }
            }
        }
        _ => {
            let _ =
                stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\n\r\nNot Found");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_filename_blocks_path_traversal() {
        assert_eq!(sanitize_filename("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_filename(".hidden"), "hidden");
        assert_eq!(sanitize_filename("photo 01.jpg"), "photo 01.jpg");
        assert_eq!(sanitize_filename("///"), "upload.bin");
    }

    #[test]
    fn generate_token_is_32_hex_chars_and_constant_time_eq_works() {
        let tok = generate_token();
        assert_eq!(tok.len(), 32);
        assert!(tok.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(constant_time_eq(tok.as_bytes(), tok.as_bytes()));
        assert!(!constant_time_eq(b"abcdef", b"abcdeg"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
    }

    #[test]
    fn html_escape_neutralizes_xss_payloads() {
        assert_eq!(
            html_escape("<script>alert('x\"&')</script>"),
            "&lt;script&gt;alert(&#39;x&quot;&amp;&#39;)&lt;/script&gt;"
        );
    }

    #[test]
    fn create_unique_file_never_overwrites_existing() {
        let dir = std::env::temp_dir().join(format!("hayato-share-uniq-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (p1, _) = create_unique_file(&dir, "note.txt").unwrap();
        let (p2, _) = create_unique_file(&dir, "note.txt").unwrap();
        assert_eq!(p1.file_name().unwrap(), "note.txt");
        assert_eq!(p2.file_name().unwrap(), "note-1.txt");
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&p1).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "received files are private");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upload_admission_caps_size_quota_and_free_space() {
        let mib = 1024 * 1024;
        assert_eq!(
            upload_admission(0, 10 * mib, 0, 20 * mib, None),
            Err("Too large")
        );
        assert_eq!(
            upload_admission(11 * mib, 10 * mib, 0, 20 * mib, None),
            Err("Too large")
        );
        assert!(upload_admission(10 * mib, 10 * mib, 0, 20 * mib, None).is_ok());
        assert_eq!(
            upload_admission(10 * mib, 10 * mib, 15 * mib, 20 * mib, None),
            Err("Session quota reached")
        );
        assert_eq!(
            upload_admission(mib, 10 * mib, 0, 20 * mib, Some(MIN_FREE_RESERVE_BYTES)),
            Err("Not enough free space")
        );
        assert!(
            upload_admission(
                mib,
                10 * mib,
                0,
                20 * mib,
                Some(MIN_FREE_RESERVE_BYTES + mib)
            )
            .is_ok()
        );
    }

    #[test]
    fn conn_slot_caps_concurrent_handlers_and_releases_on_drop() {
        let counter = Arc::new(AtomicUsize::new(0));
        let a = ConnSlot::try_acquire(&counter, 2).unwrap();
        let _b = ConnSlot::try_acquire(&counter, 2).unwrap();
        assert!(ConnSlot::try_acquire(&counter, 2).is_none());
        drop(a);
        assert!(ConnSlot::try_acquire(&counter, 2).is_some());
        assert_eq!(counter.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn url_payloads_must_be_http_or_https_from_every_source() {
        assert!(is_safe_http_url("https://example.org/a?b=c"));
        assert!(is_safe_http_url("HTTP://example.org"));
        assert!(!is_safe_http_url("javascript:alert(1)"));
        assert!(!is_safe_http_url("data:text/html,<script>"));
        assert!(!is_safe_http_url("https://exa mple.org"));
        assert!(!is_safe_http_url("https://"));
        let bad = SharePayload::Url {
            url: "javascript:alert(1)".into(),
            title: None,
            source: crate::ShareSource::Cli,
        };
        let (kind, _) = prepare_serve_kind(&bad, std::env::temp_dir()).unwrap();
        assert!(matches!(kind, ServeKind::Text { .. }));
        let good = SharePayload::Url {
            url: " https://example.org ".into(),
            title: None,
            source: crate::ShareSource::Cli,
        };
        let (kind, _) = prepare_serve_kind(&good, std::env::temp_dir()).unwrap();
        assert!(matches!(kind, ServeKind::Url { ref url, .. } if url == "https://example.org"));
    }

    #[test]
    fn zip_bundle_stores_symlinks_as_links_and_treats_dash_names_as_paths() {
        if Command::new("zip").arg("-v").output().is_err() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside-secret");
        std::fs::write(&outside, "do-not-bundle").unwrap();
        let folder = dir.path().join("proj");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("a.txt"), "a").unwrap();
        std::os::unix::fs::symlink(&outside, folder.join("link")).unwrap();
        let dash = dir.path().join("-x");
        std::fs::write(&dash, "dash").unwrap();
        let (zip_path, _, _) = create_zip_bundle(&[folder, dash]).unwrap();
        let bytes = std::fs::read(&zip_path).unwrap();
        let _ = std::fs::remove_file(&zip_path);
        let hay = String::from_utf8_lossy(&bytes);
        assert!(
            !hay.contains("do-not-bundle"),
            "link target content was archived"
        );
    }
}
