//! A tiny blocking HTTP/1.1 client for LAN device descriptions and SOAP calls.
//!
//! The TV's control endpoints are plain HTTP on the local network, so this
//! crate deliberately avoids pulling a full async HTTP stack into the build.
//! The parser is small, bounded, and covered by unit tests with fixture bytes.

use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

pub type Result<T> = std::result::Result<T, String>;

const MAX_HEAD: usize = 64 * 1024;
const MAX_BODY: usize = 4 * 1024 * 1024;

/// Cancellable deadline for a request the TV may hold open while it waits
/// for the person to accept a connection prompt on screen.
pub struct Wait<'a> {
    pub deadline: Instant,
    pub cancelled: &'a dyn Fn() -> bool,
    pub poll: Duration,
}

impl<'a> Wait<'a> {
    pub fn new(timeout: Duration, cancelled: &'a dyn Fn() -> bool) -> Self {
        Self {
            deadline: Instant::now() + timeout,
            cancelled,
            poll: Duration::from_millis(200),
        }
    }
}

struct GuardedReader<'a, R> {
    inner: R,
    deadline: Instant,
    timeout: Duration,
    cancelled: Option<&'a dyn Fn() -> bool>,
}

impl<R: Read> Read for GuardedReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            if let Some(cancelled) = self.cancelled
                && cancelled()
            {
                return Err(io::Error::other("cancelled while waiting for the TV"));
            }
            if Instant::now() >= self.deadline {
                let message = if self.cancelled.is_some() {
                    "the TV did not answer in time (accept the connection prompt on the TV)"
                        .to_string()
                } else {
                    format!(
                        "the TV did not answer in time (waited {:.1} s)",
                        self.timeout.as_secs_f64()
                    )
                };
                return Err(io::Error::new(ErrorKind::TimedOut, message));
            }
            match self.inner.read(buf) {
                Ok(n) => return Ok(n),
                Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                Err(err) if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    continue;
                }
                Err(err) => return Err(err),
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedUrl {
    pub host: String,
    pub port: u16,
    pub path: String,
}

/// Parse an `http://host[:port]/path` URL. Only plain HTTP is used on the LAN.
pub fn parse_url(raw: &str) -> Result<ParsedUrl> {
    let rest = raw
        .strip_prefix("http://")
        .or_else(|| raw.strip_prefix("HTTP://"))
        .ok_or_else(|| format!("unsupported URL (expected http://): {raw}"))?;
    if rest.is_empty() {
        return Err("empty URL".to_string());
    }
    let (authority, path) = match rest.find(['/', '?', '#']) {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return Err(format!("URL has no host: {raw}"));
    }
    let (host, port) = if let Some(after_open) = authority.strip_prefix('[') {
        let (addr, rest) = after_open
            .split_once(']')
            .ok_or_else(|| format!("unclosed IPv6 host in URL: {raw}"))?;
        let host = format!("[{addr}]");
        if rest.is_empty() {
            (host, 80)
        } else if let Some(port_str) = rest.strip_prefix(':') {
            let port = port_str
                .parse::<u16>()
                .map_err(|_| format!("bad port in URL: {raw}"))?;
            (host, port)
        } else {
            return Err(format!("bad IPv6 authority in URL: {raw}"));
        }
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) if !h.is_empty() => {
                let port = p
                    .parse::<u16>()
                    .map_err(|_| format!("bad port in URL: {raw}"))?;
                (h.to_string(), port)
            }
            _ => (authority.to_string(), 80),
        }
    };
    if host.is_empty() {
        return Err(format!("URL has no host: {raw}"));
    }
    let path = if let Some((before, _)) = path.split_once('#') {
        if before.is_empty() { "/" } else { before }
    } else if path.is_empty() {
        "/"
    } else {
        path
    };
    let path = if path.starts_with('?') {
        format!("/{path}")
    } else {
        path.to_string()
    };
    if path.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(format!(
            "URL path contains whitespace or control chars: {raw}"
        ));
    }
    Ok(ParsedUrl { host, port, path })
}

/// Resolve a relative URL reference (a device's `controlURL`) against the
/// description URL that advertised it.
pub fn resolve_url(base: &str, reference: &str) -> Result<String> {
    let reference = reference.trim();
    if reference.starts_with("http://") || reference.starts_with("HTTP://") {
        return Ok(reference.to_string());
    }
    let base = parse_url(base)?;
    let authority = if base.port == 80 {
        base.host.clone()
    } else {
        format!("{}:{}", base.host, base.port)
    };
    if reference.starts_with('/') {
        Ok(format!("http://{authority}{reference}"))
    } else {
        let dir = base.path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        let joined = format!("{dir}/{reference}");
        Ok(format!("http://{authority}{joined}"))
    }
}

fn parse_head(head: &[u8]) -> Result<(u16, BTreeMap<String, String>)> {
    let text = std::str::from_utf8(head).map_err(|_| "HTTP header is not UTF-8".to_string())?;
    let mut lines = text.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| "HTTP response has no status line".to_string())?;
    let mut parts = status_line.split_whitespace();
    let version = parts.next().unwrap_or("");
    if !version.starts_with("HTTP/") {
        return Err(format!("not an HTTP response: {status_line}"));
    }
    let status = parts
        .next()
        .ok_or_else(|| "HTTP status line has no code".to_string())?
        .parse::<u16>()
        .map_err(|_| format!("bad HTTP status code in: {status_line}"))?;
    let mut headers = BTreeMap::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    Ok((status, headers))
}

fn read_line_bounded<R: BufRead>(reader: &mut R, limit: usize) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let read = reader.take(limit as u64 + 1).read_until(b'\n', &mut out)?;
    if read == 0 {
        return Ok(Vec::new());
    }
    if out.len() > limit {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "HTTP line exceeds limit",
        ));
    }
    Ok(out)
}

fn decode_chunked<R: BufRead>(reader: &mut R) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    loop {
        let raw_line =
            read_line_bounded(reader, MAX_HEAD).map_err(|e| format!("read chunk header: {e}"))?;
        if raw_line.is_empty() {
            return Err("chunked body ended before the final chunk".to_string());
        }
        let line = String::from_utf8_lossy(&raw_line);
        let size_text = line
            .trim_end_matches(['\r', '\n'])
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| format!("bad chunk size: {size_text:?}"))?;
        if size == 0 {
            loop {
                let trailer = read_line_bounded(reader, MAX_HEAD)
                    .map_err(|e| format!("read chunk trailer: {e}"))?;
                if trailer.is_empty() || trailer == b"\r\n" || trailer == b"\n" {
                    break;
                }
            }
            break;
        }
        if body.len().saturating_add(size) > MAX_BODY {
            return Err("chunked response body is too large".to_string());
        }
        let start = body.len();
        body.resize(start + size, 0);
        reader
            .read_exact(&mut body[start..])
            .map_err(|e| format!("read chunk data: {e}"))?;
        let mut crlf = [0u8; 2];
        reader
            .read_exact(&mut crlf)
            .map_err(|e| format!("read chunk terminator: {e}"))?;
    }
    Ok(body)
}

/// Send one HTTP request and read the complete response.
pub fn request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    timeout: Duration,
) -> Result<Response> {
    request_inner(method, url, headers, body, timeout, None)
}

/// Send one request that may stay open while the TV waits for the person to
/// accept the connection prompt on screen. The read loop polls a short
/// interval so `wait.cancelled` ends it promptly and `wait.deadline` bounds it.
pub fn request_waiting(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    wait: &Wait<'_>,
) -> Result<Response> {
    let timeout =
        Duration::from_secs(5).min(wait.deadline.saturating_duration_since(Instant::now()));
    request_inner(
        method,
        url,
        headers,
        body,
        timeout.max(Duration::from_millis(200)),
        Some(wait),
    )
}

fn request_inner(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    timeout: Duration,
    wait: Option<&Wait<'_>>,
) -> Result<Response> {
    let parsed = parse_url(url)?;
    let deadline = wait.map_or_else(|| Instant::now() + timeout, |w| w.deadline);
    let remaining = deadline
        .saturating_duration_since(Instant::now())
        .max(Duration::from_millis(1));
    let address = format!("{}:{}", parsed.host, parsed.port);
    let mut stream = TcpStream::connect_timeout(
        &std::net::ToSocketAddrs::to_socket_addrs(&address)
            .map_err(|e| format!("resolve {address}: {e}"))?
            .next()
            .ok_or_else(|| format!("{address} resolved to no address"))?,
        timeout.min(remaining),
    )
    .map_err(|e| format!("connect {address}: {e}"))?;
    let poll = wait.map_or_else(
        || {
            timeout
                .min(Duration::from_millis(200))
                .max(Duration::from_millis(1))
        },
        |w| w.poll.max(Duration::from_millis(1)),
    );
    let _ = stream.set_read_timeout(Some(poll));
    let _ = stream.set_write_timeout(Some(timeout));

    let host_header = if parsed.port == 80 {
        parsed.host.clone()
    } else {
        format!("{}:{}", parsed.host, parsed.port)
    };
    let mut head = format!(
        "{method} {} HTTP/1.1\r\nHost: {host_header}\r\nConnection: close\r\n",
        parsed.path
    );
    let mut has_content_length = false;
    for &(name, value) in headers {
        if name.eq_ignore_ascii_case("host") || name.eq_ignore_ascii_case("connection") {
            continue;
        }
        if name.chars().any(|c| c.is_control() || c.is_whitespace())
            || value.chars().any(|c| c == '\r' || c == '\n')
        {
            return Err("HTTP header contains invalid control characters".into());
        }
        if name.eq_ignore_ascii_case("content-length") {
            has_content_length = true;
        }
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    if body.is_some() && !has_content_length {
        head.push_str(&format!(
            "Content-Length: {}\r\n",
            body.map_or(0, <[u8]>::len)
        ));
    }
    head.push_str("\r\n");
    stream
        .write_all(head.as_bytes())
        .map_err(|e| format!("send request: {e}"))?;
    if let Some(body) = body {
        stream
            .write_all(body)
            .map_err(|e| format!("send request body: {e}"))?;
    }
    let _ = stream.flush();

    let reader = GuardedReader {
        inner: stream,
        deadline,
        timeout,
        cancelled: wait.map(|w| w.cancelled),
    };
    let mut reader = BufReader::new(reader);
    let mut raw_head = Vec::new();
    loop {
        let remaining_head = MAX_HEAD.saturating_sub(raw_head.len());
        if remaining_head == 0 {
            return Err("HTTP response head is too large".to_string());
        }
        let line = read_line_bounded(&mut reader, remaining_head)
            .map_err(|e| format!("read response head: {e}"))?;
        if line.is_empty() {
            return Err("connection closed before HTTP response head".to_string());
        }
        raw_head.extend_from_slice(&line);
        if raw_head.len() > MAX_HEAD {
            return Err("HTTP response head is too large".to_string());
        }
        if raw_head.ends_with(b"\r\n\r\n") {
            break;
        }
        if raw_head.ends_with(b"\n\n") {
            break;
        }
    }
    let head_bytes = raw_head
        .strip_suffix(b"\r\n\r\n")
        .or_else(|| raw_head.strip_suffix(b"\n\n"))
        .unwrap_or(&raw_head);
    let (status, headers) = parse_head(head_bytes)?;
    let mut body = Vec::new();
    if !(100..200).contains(&status) && status != 204 && status != 304 {
        if headers
            .get("transfer-encoding")
            .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
        {
            body = decode_chunked(&mut reader)?;
        } else if let Some(length) = headers.get("content-length") {
            let length = length
                .parse::<usize>()
                .map_err(|_| "bad Content-Length in response".to_string())?;
            if length > MAX_BODY {
                return Err("HTTP response body is too large".to_string());
            }
            body.resize(length, 0);
            reader
                .read_exact(&mut body)
                .map_err(|e| format!("read response body: {e}"))?;
        } else {
            reader
                .take(MAX_BODY as u64 + 1)
                .read_to_end(&mut body)
                .map_err(|e| format!("read response body: {e}"))?;
            if body.len() > MAX_BODY {
                return Err("HTTP response body is too large".to_string());
            }
        }
    }
    Ok(Response {
        status,
        headers,
        body,
    })
}

pub fn get(url: &str, timeout: Duration) -> Result<Response> {
    request(
        "GET",
        url,
        &[("User-Agent", "Hayato-Streaming/0.1 UPnP/1.0")],
        None,
        timeout,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_http_urls_with_default_and_explicit_ports() {
        assert_eq!(
            parse_url("http://192.168.100.13:1503").unwrap(),
            ParsedUrl {
                host: "192.168.100.13".into(),
                port: 1503,
                path: "/".into(),
            }
        );
        assert_eq!(
            parse_url("http://tv.local/desc.xml?x=1").unwrap(),
            ParsedUrl {
                host: "tv.local".into(),
                port: 80,
                path: "/desc.xml?x=1".into(),
            }
        );
        assert_eq!(
            parse_url("http://[::1]/desc.xml").unwrap(),
            ParsedUrl {
                host: "[::1]".into(),
                port: 80,
                path: "/desc.xml".into(),
            }
        );
        assert_eq!(
            parse_url("http://[::1]:1503/desc.xml").unwrap(),
            ParsedUrl {
                host: "[::1]".into(),
                port: 1503,
                path: "/desc.xml".into(),
            }
        );
        assert!(parse_url("http://192.168.100.13/a\r\nX: y").is_err());
        assert!(parse_url("https://example.org").is_err());
        assert!(parse_url("http:///nohost").is_err());
    }

    #[test]
    fn resolves_relative_control_urls_against_the_description() {
        assert_eq!(
            resolve_url(
                "http://192.168.100.13:1503/rootDesc.xml",
                "/AVTransport/uuid/control.xml"
            )
            .unwrap(),
            "http://192.168.100.13:1503/AVTransport/uuid/control.xml"
        );
        assert_eq!(
            resolve_url("http://192.168.100.13:1503/a/b.xml", "c.xml").unwrap(),
            "http://192.168.100.13:1503/a/c.xml"
        );
        assert_eq!(
            resolve_url("http://host/base/", "http://other/x").unwrap(),
            "http://other/x"
        );
    }

    #[test]
    fn parses_fixture_response_heads_and_chunked_bodies() {
        let (status, headers) =
            parse_head(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Type: text/xml\r\n")
                .unwrap();
        assert_eq!(status, 200);
        assert_eq!(headers.get("content-length").unwrap(), "5");
        assert_eq!(headers.get("content-type").unwrap(), "text/xml");

        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        let mut reader = BufReader::new(&raw[..]);
        let mut raw_head = Vec::new();
        loop {
            let mut line = Vec::new();
            reader.read_until(b'\n', &mut line).unwrap();
            raw_head.extend_from_slice(&line);
            if raw_head.ends_with(b"\r\n\r\n") {
                break;
            }
        }
        assert_eq!(decode_chunked(&mut reader).unwrap(), b"hello world");
    }

    #[test]
    fn sends_a_real_request_to_a_local_listener() {
        use std::net::TcpListener;
        use std::thread;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 1024];
            let n = stream.read(&mut request).unwrap();
            let text = String::from_utf8_lossy(&request[..n]).to_string();
            assert!(text.starts_with("GET /hello HTTP/1.1\r\n"));
            assert!(text.contains("Host: 127.0.0.1:"));
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                .unwrap();
        });
        let response = get(&format!("http://{addr}/hello"), Duration::from_secs(2)).unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, b"ok");
        server.join().unwrap();
    }

    #[test]
    fn waiting_request_outlives_a_tv_prompt_beyond_the_normal_timeout() {
        use std::net::TcpListener;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::thread;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 1024];
            let n = stream.read(&mut request).unwrap();
            assert!(n > 0);
            // Longer than the old 4 s SOAP timeout, shorter than the wait.
            thread::sleep(Duration::from_millis(700));
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
        });
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancelled);
        let not_cancelled = || flag.load(Ordering::Relaxed);
        let wait = Wait::new(Duration::from_secs(3), &not_cancelled);
        let response = request_waiting(
            "POST",
            &format!("http://{addr}/prompt"),
            &[("Content-Length", "0")],
            None,
            &wait,
        )
        .unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, b"ok");
        server.join().unwrap();
    }

    #[test]
    fn a_waiting_request_stops_promptly_when_cancelled_or_timed_out() {
        use std::net::TcpListener;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::thread;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            for _ in 0..2 {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut request = [0u8; 1024];
                let _ = stream.read(&mut request);
                // Hold the response open longer than both waits below.
                thread::sleep(Duration::from_millis(700));
            }
        });

        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancelled);
        let cancelled_fn = || flag.load(Ordering::Relaxed);
        let setter = thread::spawn(move || {
            thread::sleep(Duration::from_millis(120));
            cancelled.store(true, Ordering::Relaxed);
        });
        let wait = Wait::new(Duration::from_secs(5), &cancelled_fn);
        let started = Instant::now();
        let err = request_waiting(
            "POST",
            &format!("http://{addr}/prompt"),
            &[("Content-Length", "0")],
            None,
            &wait,
        )
        .unwrap_err();
        assert!(err.contains("cancelled while waiting"), "{err}");
        assert!(started.elapsed() < Duration::from_millis(600));
        setter.join().unwrap();

        let never = || false;
        let wait = Wait::new(Duration::from_millis(100), &never);
        let started = Instant::now();
        let err = request_waiting(
            "POST",
            &format!("http://{addr}/prompt"),
            &[("Content-Length", "0")],
            None,
            &wait,
        )
        .unwrap_err();
        assert!(err.contains("did not answer in time"), "{err}");
        assert!(started.elapsed() < Duration::from_millis(600));
        server.join().unwrap();
    }

    #[test]
    fn a_plain_request_reports_a_readable_timeout_instead_of_an_os_error() {
        use std::net::TcpListener;
        use std::thread;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut request = [0u8; 1024];
                let _ = stream.read(&mut request);
                thread::sleep(Duration::from_millis(500));
            }
        });
        let started = Instant::now();
        let err = request(
            "POST",
            &format!("http://{addr}/state"),
            &[("Content-Length", "0")],
            None,
            Duration::from_millis(150),
        )
        .unwrap_err();
        assert!(err.contains("did not answer in time"), "{err}");
        assert!(!err.contains("temporarily unavailable"), "{err}");
        assert!(started.elapsed() < Duration::from_millis(450));
        server.join().unwrap();
    }
}
