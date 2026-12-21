//! Minimal token-gated loopback HTTP Range server backed by `librqbit`'s
//! sequential `FileStream`.
//!
//! Binds strictly to `127.0.0.1:0`, validates a single-session `/dev/urandom`
//! path token in constant time, supports `GET`, `HEAD`, and `Range` seeking
//! (`206 Partial Content`), and drops stale streams cleanly on disconnect so
//! `librqbit` immediately reprioritizes pieces around the new seek offset.

use std::io::SeekFrom;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use librqbit::ManagedTorrent;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::time::timeout;

const MAX_HEAD_BYTES: usize = 16 * 1024;
const HEADER_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_CONNS: usize = 8;
const CHUNK_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ByteRange {
    Full,
    Partial { start: u64, end: u64 },
    Unsatisfiable,
}

pub fn parse_range_header(header: &str, total: u64) -> ByteRange {
    if total == 0 {
        return ByteRange::Unsatisfiable;
    }
    let Some(spec) = header.trim().strip_prefix("bytes=") else {
        return ByteRange::Full;
    };
    let spec = spec.split(',').next().unwrap_or("").trim();
    let Some((left, right)) = spec.split_once('-') else {
        return ByteRange::Full;
    };
    if left.is_empty() {
        let Ok(suffix) = right.trim().parse::<u64>() else {
            return ByteRange::Unsatisfiable;
        };
        if suffix == 0 {
            return ByteRange::Unsatisfiable;
        }
        let start = total.saturating_sub(suffix);
        ByteRange::Partial {
            start,
            end: total - 1,
        }
    } else {
        let Ok(start) = left.trim().parse::<u64>() else {
            return ByteRange::Unsatisfiable;
        };
        if start >= total {
            return ByteRange::Unsatisfiable;
        }
        let end = if right.trim().is_empty() {
            total - 1
        } else {
            let Ok(parsed) = right.trim().parse::<u64>() else {
                return ByteRange::Unsatisfiable;
            };
            if parsed < start {
                return ByteRange::Unsatisfiable;
            }
            parsed.min(total - 1)
        };
        ByteRange::Partial { start, end }
    }
}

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

pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}

pub fn mime_for_name(name: &str) -> &'static str {
    let low = name.to_ascii_lowercase();
    if low.ends_with(".mkv") {
        "video/x-matroska"
    } else if low.ends_with(".webm") {
        "video/webm"
    } else if low.ends_with(".avi") {
        "video/x-msvideo"
    } else if low.ends_with(".mov") {
        "video/quicktime"
    } else if low.ends_with(".ts") || low.ends_with(".m2ts") {
        "video/mp2t"
    } else {
        "video/mp4"
    }
}

pub struct StreamServer {
    pub url: String,
    shutdown: tokio::sync::watch::Sender<bool>,
}

impl StreamServer {
    pub async fn start(
        handle: Arc<ManagedTorrent>,
        file_id: usize,
        file_name: &str,
        file_len: u64,
        token: String,
    ) -> anyhow::Result<Self> {
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
        let listener = TcpListener::bind(addr).await?;
        let port = listener.local_addr()?.port();
        let encoded = percent_encode(file_name);
        let url = format!("http://127.0.0.1:{port}/s/{token}/{encoded}");
        let mime = mime_for_name(file_name);
        let (tx, mut rx) = tokio::sync::watch::channel(false);
        let sem = Arc::new(Semaphore::new(MAX_CONNS));
        let expected_prefix = format!("/s/{token}/");

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    changed = rx.changed() => {
                        if changed.is_err() || *rx.borrow() {
                            break;
                        }
                    }
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else {
                            continue;
                        };
                        let Ok(permit) = sem.clone().try_acquire_owned() else {
                            drop(stream);
                            continue;
                        };
                        let h = handle.clone();
                        let prefix = expected_prefix.clone();
                        let mut stop_rx = rx.clone();
                        tokio::spawn(async move {
                            let _permit = permit;
                            let _ = handle_conn(
                                stream,
                                h,
                                file_id,
                                file_len,
                                mime,
                                &prefix,
                                &mut stop_rx,
                            )
                            .await;
                        });
                    }
                }
            }
        });

        Ok(Self { url, shutdown: tx })
    }

    pub fn stop(&self) {
        let _ = self.shutdown.send(true);
    }
}

async fn read_head(
    reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>,
) -> anyhow::Result<(String, String, Option<String>)> {
    let mut first_line = String::new();
    let n = timeout(HEADER_TIMEOUT, reader.read_line(&mut first_line)).await??;
    if n == 0 || first_line.len() > MAX_HEAD_BYTES {
        anyhow::bail!("empty or oversized request line");
    }
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("").to_string();
    let mut range_hdr = None;
    let mut total = first_line.len();
    loop {
        let mut line = String::new();
        let bytes = timeout(HEADER_TIMEOUT, reader.read_line(&mut line)).await??;
        if bytes == 0 {
            break;
        }
        total += bytes;
        if total > MAX_HEAD_BYTES {
            anyhow::bail!("headers exceed limit");
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':')
            && k.eq_ignore_ascii_case("range")
        {
            range_hdr = Some(v.trim().to_string());
        }
    }
    Ok((method, path, range_hdr))
}

async fn handle_conn(
    stream: TcpStream,
    handle: Arc<ManagedTorrent>,
    file_id: usize,
    total_len: u64,
    mime: &'static str,
    expected_prefix: &str,
    stop_rx: &mut tokio::sync::watch::Receiver<bool>,
) -> anyhow::Result<()> {
    let _ = stream.set_nodelay(true);
    let (rd, mut wr) = stream.into_split();
    let mut reader = BufReader::new(rd);
    let (method, path, range_hdr) = read_head(&mut reader).await?;
    let path_only = path.split('?').next().unwrap_or("");
    let prefix_bytes = expected_prefix.as_bytes();
    if path_only.len() < prefix_bytes.len()
        || !constant_time_eq(&path_only.as_bytes()[..prefix_bytes.len()], prefix_bytes)
    {
        wr.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await?;
        return Ok(());
    }
    if method != "GET" && method != "HEAD" {
        wr.write_all(
            b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await?;
        return Ok(());
    }
    let selection = match range_hdr.as_deref() {
        Some(raw) => parse_range_header(raw, total_len),
        None => ByteRange::Full,
    };
    let (start, length, status, content_range) = match selection {
        ByteRange::Full => (0, total_len, "200 OK", None),
        ByteRange::Partial { start, end } => (
            start,
            end - start + 1,
            "206 Partial Content",
            Some(format!("bytes {start}-{end}/{total_len}")),
        ),
        ByteRange::Unsatisfiable => {
            let resp = format!(
                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total_len}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            wr.write_all(resp.as_bytes()).await?;
            return Ok(());
        }
    };
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nAccept-Ranges: bytes\r\nContent-Length: {length}\r\nConnection: close\r\n"
    );
    if let Some(cr) = content_range {
        head.push_str(&format!("Content-Range: {cr}\r\n"));
    }
    head.push_str("\r\n");
    wr.write_all(head.as_bytes()).await?;
    wr.flush().await?;
    if method == "HEAD" || length == 0 {
        return Ok(());
    }

    let mut file_stream = handle.stream(file_id).await?;
    if start > 0 {
        file_stream.seek(SeekFrom::Start(start)).await?;
    }
    let mut remaining = length;
    let mut buf = vec![0u8; CHUNK_BYTES];
    while remaining > 0 {
        let want = (remaining as usize).min(buf.len());
        let read_res = tokio::select! {
            changed = stop_rx.changed() => {
                if changed.is_err() || *stop_rx.borrow() {
                    break;
                }
                continue;
            }
            res = file_stream.read(&mut buf[..want]) => res,
        };
        let n = read_res?;
        if n == 0 {
            break;
        }
        wr.write_all(&buf[..n]).await?;
        remaining -= n as u64;
    }
    let _ = wr.flush().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ranges_and_rejects_bad_bounds() {
        assert_eq!(
            parse_range_header("bytes=0-9", 100),
            ByteRange::Partial { start: 0, end: 9 }
        );
        assert_eq!(
            parse_range_header("bytes=50-", 100),
            ByteRange::Partial { start: 50, end: 99 }
        );
        assert_eq!(
            parse_range_header("bytes=-16", 100),
            ByteRange::Partial { start: 84, end: 99 }
        );
        assert_eq!(
            parse_range_header("bytes=100-", 100),
            ByteRange::Unsatisfiable
        );
        assert_eq!(
            parse_range_header("bytes=20-10", 100),
            ByteRange::Unsatisfiable
        );
        assert_eq!(parse_range_header("bytes=0-1", 0), ByteRange::Unsatisfiable);
    }

    #[test]
    fn token_compare_and_percent_encode_work() {
        assert!(constant_time_eq(b"abc123", b"abc123"));
        assert!(!constant_time_eq(b"abc123", b"abc124"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert_eq!(
            percent_encode("my movie (2024).mkv"),
            "my%20movie%20%282024%29.mkv"
        );
    }
}
