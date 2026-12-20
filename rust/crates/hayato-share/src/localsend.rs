//! On-demand, zero-daemon LocalSend v2 LAN peer discovery and push.
//!
//! - Joins UDP multicast `224.0.0.167:53317` *only* while `ShareScreen` is open.
//! - Announces Hayato once so nearby iOS/Android/macOS/Linux LocalSend devices
//!   reply with their own multicast JSON announcement.
//! - Pushes files or text via `curl` using LocalSend v2 HTTP/HTTPS endpoints
//!   (`/api/localsend/v2/prepare-upload` + `/upload`), requiring zero new crates.
//! - For an `https` peer the certificate must hash to the `fingerprint` it
//!   announced; curl then pins that public key (`--pinnedpubkey`), so the bytes
//!   go to the device that announced itself, not to whoever answers on its IP.
//!   The upload token travels in a `curl -K -` config on stdin, never in argv.

use std::io::Write;
use std::net::{Ipv4Addr, SocketAddrV4, TcpStream, ToSocketAddrs, UdpSocket};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::SharePayload;
use crate::server::generate_token;

const MULTICAST_ADDR: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 167);
const MULTICAST_PORT: u16 = 53317;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalSendPeer {
    pub alias: String,
    pub fingerprint: String,
    pub ip: String,
    pub port: u16,
    pub protocol: String,
    pub device_model: String,
}

#[derive(Deserialize)]
struct Announcement {
    alias: Option<String>,
    fingerprint: Option<String>,
    port: Option<u16>,
    protocol: Option<String>,
    #[serde(rename = "deviceModel")]
    device_model: Option<String>,
}

#[derive(Serialize)]
struct OurAnnouncement<'a> {
    alias: &'a str,
    version: &'a str,
    #[serde(rename = "deviceModel")]
    device_model: &'a str,
    #[serde(rename = "deviceType")]
    device_type: &'a str,
    fingerprint: &'a str,
    port: u16,
    protocol: &'a str,
    download: bool,
    announce: bool,
}

pub fn parse_announcement(raw: &str, ip: &str, self_fp: &str) -> Option<LocalSendPeer> {
    let ann: Announcement = serde_json::from_str(raw).ok()?;
    let fp = ann.fingerprint?;
    if fp == self_fp || fp.is_empty() {
        return None;
    }
    let alias = ann.alias.filter(|s| !s.trim().is_empty())?;
    let port = ann.port.unwrap_or(MULTICAST_PORT);
    if port == 0 {
        return None;
    }
    let protocol = ann
        .protocol
        .filter(|p| p == "http" || p == "https")
        .unwrap_or_else(|| "https".to_string());
    let device_model = ann.device_model.unwrap_or_else(|| "Device".to_string());
    let trunc = |s: String, max: usize| s.chars().take(max).collect::<String>();
    Some(LocalSendPeer {
        alias: trunc(alias, 64),
        fingerprint: trunc(fp, 128),
        ip: ip.to_string(),
        port,
        protocol,
        device_model: trunc(device_model, 64),
    })
}

pub struct PeerScanner {
    stop: Arc<AtomicBool>,
    peers: Arc<Mutex<Vec<LocalSendPeer>>>,
    scanning: Arc<AtomicBool>,
}

impl Drop for PeerScanner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl PeerScanner {
    pub fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let peers = Arc::new(Mutex::new(Vec::<LocalSendPeer>::new()));
        let scanning = Arc::new(AtomicBool::new(true));

        let stop_bg = Arc::clone(&stop);
        let peers_bg = Arc::clone(&peers);
        let scan_bg = Arc::clone(&scanning);

        std::thread::spawn(move || {
            let fp = generate_token();
            let sock = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, MULTICAST_PORT))
                .or_else(|_| UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)));
            let Ok(sock) = sock else {
                scan_bg.store(false, Ordering::Relaxed);
                return;
            };
            let _ = sock.join_multicast_v4(&MULTICAST_ADDR, &Ipv4Addr::UNSPECIFIED);
            let _ = sock.set_read_timeout(Some(Duration::from_millis(250)));

            let ann = OurAnnouncement {
                alias: "Hayato",
                version: "2.0",
                device_model: "Hayato OS",
                device_type: "laptop",
                fingerprint: &fp,
                port: MULTICAST_PORT,
                protocol: "http",
                download: false,
                announce: true,
            };
            if let Ok(json) = serde_json::to_vec(&ann) {
                let target = SocketAddrV4::new(MULTICAST_ADDR, MULTICAST_PORT);
                let _ = sock.send_to(&json, target);
            }

            let mut buf = [0u8; 4096];
            let deadline = std::time::Instant::now() + Duration::from_secs(4);
            while !stop_bg.load(Ordering::Relaxed) && std::time::Instant::now() < deadline {
                if let Ok((n, src)) = sock.recv_from(&mut buf) {
                    let ip = src.ip().to_string();
                    let text = String::from_utf8_lossy(&buf[..n]);
                    if let Some(peer) = parse_announcement(&text, &ip, &fp)
                        && let Ok(mut list) = peers_bg.lock()
                        && !list.iter().any(|p| p.fingerprint == peer.fingerprint)
                    {
                        list.push(peer);
                    }
                }
            }
            scan_bg.store(false, Ordering::Relaxed);
        });

        Self {
            stop,
            peers,
            scanning,
        }
    }

    pub fn is_scanning(&self) -> bool {
        self.scanning.load(Ordering::Relaxed)
    }

    pub fn snapshot(&self) -> Vec<LocalSendPeer> {
        self.peers.lock().map(|l| l.clone()).unwrap_or_default()
    }
}

/// Push a single file or text payload to a discovered LocalSend v2 peer using `curl`.
pub fn push_to_peer(peer: &LocalSendPeer, payload: &SharePayload) -> Result<String, String> {
    let (file_name, mime, bytes_len, temp_path, real_path) = match payload {
        SharePayload::File(p) | SharePayload::Image { path: p, .. } => {
            let meta = std::fs::metadata(p).map_err(|e| format!("Cannot read file: {e}"))?;
            if !meta.is_file() {
                return Err("Use Phone QR to share folders as a ZIP bundle".to_string());
            }
            let name = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("file.bin")
                .to_string();
            (
                name,
                "application/octet-stream",
                meta.len(),
                None,
                p.clone(),
            )
        }
        SharePayload::Text { content, .. } => {
            let tmp = stage_private_temp(content.as_bytes())
                .map_err(|e| format!("Could not stage text: {e}"))?;
            (
                "hayato-share.txt".to_string(),
                "text/plain",
                content.len() as u64,
                Some(tmp.clone()),
                tmp,
            )
        }
        SharePayload::Url { url, .. } => {
            let tmp = stage_private_temp(url.as_bytes())
                .map_err(|e| format!("Could not stage link: {e}"))?;
            (
                "hayato-link.txt".to_string(),
                "text/plain",
                url.len() as u64,
                Some(tmp.clone()),
                tmp,
            )
        }
        _ => return Err("Use Phone QR for multi-file or receive mode".to_string()),
    };

    let result = push_file_v2(peer, &real_path, &file_name, mime, bytes_len);
    if let Some(tmp) = temp_path {
        let _ = std::fs::remove_file(tmp);
    }
    result
}

/// Lowercase hex SHA-256 of a certificate's DER (LocalSend's `fingerprint`).
pub fn cert_fingerprint_hex(cert: &openssl::x509::X509Ref) -> Result<String, String> {
    let der = cert
        .to_der()
        .map_err(|e| format!("encode peer cert: {e}"))?;
    Ok(openssl::sha::sha256(&der)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Check `cert` against the announced fingerprint and return curl's
/// `--pinnedpubkey` value (`sha256//<base64 SPKI hash>`) for it.
pub fn pin_for_announced(cert: &openssl::x509::X509Ref, announced: &str) -> Result<String, String> {
    let got = cert_fingerprint_hex(cert)?;
    let want = announced.trim().to_ascii_lowercase();
    if want.is_empty() || !crate::server::constant_time_eq(got.as_bytes(), want.as_bytes()) {
        return Err("certificate does not match the announced fingerprint".to_string());
    }
    let spki = cert
        .public_key()
        .and_then(|k| k.public_key_to_der())
        .map_err(|e| format!("read peer public key: {e}"))?;
    Ok(format!(
        "sha256//{}",
        openssl::base64::encode_block(&openssl::sha::sha256(&spki))
    ))
}

/// Fetch an https peer's certificate and pin it to its announcement.
fn peer_pubkey_pin(peer: &LocalSendPeer) -> Result<String, String> {
    use openssl::ssl::{SslConnector, SslMethod, SslVerifyMode};
    let addr = (peer.ip.as_str(), peer.port)
        .to_socket_addrs()
        .map_err(|e| format!("resolve {}: {e}", peer.ip))?
        .next()
        .ok_or_else(|| format!("no address for {}", peer.ip))?;
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .map_err(|e| format!("connect {}: {e}", peer.alias))?;
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));
    let mut builder = SslConnector::builder(SslMethod::tls()).map_err(|e| e.to_string())?;
    // LocalSend certificates are self-signed; identity is the fingerprint.
    builder.set_verify(SslVerifyMode::NONE);
    let mut cfg = builder.build().configure().map_err(|e| e.to_string())?;
    cfg.set_verify_hostname(false);
    cfg.set_use_server_name_indication(false);
    let ssl = cfg
        .connect("localsend", tcp)
        .map_err(|e| format!("TLS to {}: {e}", peer.alias))?;
    let cert = ssl
        .ssl()
        .peer_certificate()
        .ok_or_else(|| format!("{} sent no certificate", peer.alias))?;
    pin_for_announced(&cert, &peer.fingerprint).map_err(|e| format!("{}: {e}", peer.alias))
}

fn stage_private_temp(bytes: &[u8]) -> Result<std::path::PathBuf, String> {
    use std::os::unix::fs::OpenOptionsExt;

    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let path = dir.join(format!(
        "hayato-ls-{}-{}.txt",
        std::process::id(),
        &generate_token()[..12]
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| format!("create temp: {e}"))?;
    if let Err(e) = file.write_all(bytes).and_then(|()| file.flush()) {
        let _ = std::fs::remove_file(&path);
        return Err(format!("write temp: {e}"));
    }
    Ok(path)
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Quote one `curl -K` config value (no newlines; `\` and `"` escaped).
fn curl_config_value(raw: &str) -> Result<String, String> {
    if raw.contains('\n') || raw.contains('\r') {
        return Err("value contains a newline".to_string());
    }
    Ok(format!(
        "\"{}\"",
        raw.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

/// Run curl with `args` plus a `-K -` config (URL, pins, body) written to stdin.
fn run_curl(args: &[&str], config: &str) -> Result<std::process::Output, String> {
    let mut child = Command::new("curl")
        .args(["-g", "--proto", "=http,https"])
        .args(args)
        .args(["-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl failed: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(config.as_bytes())
            .map_err(|e| format!("curl config: {e}"))?;
    }
    child
        .wait_with_output()
        .map_err(|e| format!("curl failed: {e}"))
}

fn push_file_v2(
    peer: &LocalSendPeer,
    path: &Path,
    file_name: &str,
    mime: &str,
    size: u64,
) -> Result<String, String> {
    let base = format!("{}://{}:{}", peer.protocol, peer.ip, peer.port);
    let fp = generate_token();
    let prepare_body = serde_json::json!({
        "info": {
            "alias": "Hayato",
            "version": "2.0",
            "deviceModel": "Hayato OS",
            "deviceType": "laptop",
            "fingerprint": fp,
            "port": MULTICAST_PORT,
            "protocol": "http",
            "download": false
        },
        "files": {
            "file1": {
                "id": "file1",
                "fileName": file_name,
                "size": size,
                "fileType": mime
            }
        }
    })
    .to_string();

    // https: verify the announced fingerprint, then make curl pin that key.
    // (`-k` only skips CA validation; curl still enforces --pinnedpubkey.)
    let mut pin_cfg = String::new();
    if peer.protocol == "https" {
        let pin = peer_pubkey_pin(peer)?;
        pin_cfg = format!("pinnedpubkey = {}\n", curl_config_value(&pin)?);
    }

    let prep_url = format!("{base}/api/localsend/v2/prepare-upload");
    let prep_cfg = format!(
        "{pin_cfg}url = {}\ndata = {}\n",
        curl_config_value(&prep_url)?,
        curl_config_value(&prepare_body)?
    );
    let prep = run_curl(
        &[
            "-sk",
            "--max-time",
            "25",
            "-w",
            "\n%{http_code}",
            "-X",
            "POST",
            "-H",
            "Content-Type: application/json",
        ],
        &prep_cfg,
    )?;

    let raw = String::from_utf8_lossy(&prep.stdout);
    let (body, code) = raw.rsplit_once('\n').unwrap_or(("", "000"));
    if code.trim() == "403" {
        return Err(format!("{} declined the transfer", peer.alias));
    }
    if code.trim() != "200" {
        return Err(format!(
            "{} did not accept (HTTP {})",
            peer.alias,
            code.trim()
        ));
    }

    let parsed: serde_json::Value =
        serde_json::from_str(body).map_err(|_| "Invalid LocalSend response".to_string())?;
    let session_id = parsed["sessionId"]
        .as_str()
        .ok_or_else(|| "Missing LocalSend sessionId".to_string())?;
    let file_token = parsed["files"]["file1"]
        .as_str()
        .ok_or_else(|| "Missing LocalSend upload token".to_string())?;

    let upload_url = format!(
        "{base}/api/localsend/v2/upload?sessionId={}&fileId=file1&token={}",
        percent_encode(session_id),
        percent_encode(file_token)
    );
    let up_cfg = format!("{pin_cfg}url = {}\n", curl_config_value(&upload_url)?);
    let up = run_curl(
        &[
            "-sk",
            "--max-time",
            "120",
            "-w",
            "%{http_code}",
            "-o",
            "/dev/null",
            "-X",
            "POST",
            "--data-binary",
            &format!("@{}", path.display()),
        ],
        &up_cfg,
    )
    .map_err(|e| format!("Upload failed: {e}"))?;
    let up_code = String::from_utf8_lossy(&up.stdout).trim().to_string();
    if up_code == "200" {
        Ok(format!("Sent {file_name} to {}", peer.alias))
    } else {
        Err(format!("Upload to {} failed (HTTP {up_code})", peer.alias))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_localsend_announcement_and_skips_self() {
        let json = r#"{"alias":"Bruno iPhone","fingerprint":"abc123","port":53317,"protocol":"https","deviceModel":"iPhone"}"#;
        let peer = parse_announcement(json, "192.168.1.50", "other").unwrap();
        assert_eq!(peer.alias, "Bruno iPhone");
        assert_eq!(peer.ip, "192.168.1.50");
        assert_eq!(peer.port, 53317);
        assert_eq!(peer.protocol, "https");
        assert!(parse_announcement(json, "192.168.1.50", "abc123").is_none());
    }

    #[test]
    fn curl_config_values_are_quoted_and_reject_newlines() {
        assert_eq!(
            curl_config_value("https://h/x?a=\"b\"").unwrap(),
            "\"https://h/x?a=\\\"b\\\"\""
        );
        assert!(curl_config_value("a\nb").is_err());
        assert!(curl_config_value("a\rb").is_err());
        assert_eq!(percent_encode("a&b#c d"), "a%26b%23c%20d");
    }

    #[test]
    fn parse_announcement_rejects_port_zero_and_caps_lengths() {
        let zero = r#"{"alias":"Phone","fingerprint":"fp1","port":0}"#;
        assert!(parse_announcement(zero, "192.168.1.2", "self").is_none());
        let long_alias = "A".repeat(200);
        let raw = format!(r#"{{"alias":"{long_alias}","fingerprint":"fp2","port":53317}}"#);
        let peer = parse_announcement(&raw, "192.168.1.2", "self").unwrap();
        assert_eq!(peer.alias.len(), 64);
    }
}
