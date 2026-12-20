//! Loopback integration with fake `ffprobe`/`ffmpeg` scripts (no system
//! media tools required): a local MKV is probed as remux, the TV fetches the
//! ephemeral stream URL, real `-progress` lines become a fraction/ETA, and
//! teardown kills/reaps the child and closes the listener.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use hayato_streaming::media::{self, ModeChoice, PlayMode};
use hayato_streaming::session::{CastSession, CastStep};
use hayato_streaming::ssdp::Device;

#[derive(Default)]
struct TvLog {
    actions: Vec<String>,
    fetch: Option<(u16, String)>,
}

struct MockTv {
    port: u16,
    log: Arc<Mutex<TvLog>>,
    stop: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
}

impl MockTv {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let log = Arc::new(Mutex::new(TvLog::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let thread_log = Arc::clone(&log);
        let thread_stop = Arc::clone(&stop);
        let join = thread::spawn(move || {
            while !thread_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = handle_tv(stream, &thread_log);
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            port,
            log,
            stop,
            join: Some(join),
        }
    }

    fn device(&self) -> Device {
        Device {
            name: "[LG] webOS TV UP7700PSB".into(),
            manufacturer: "LG Electronics.".into(),
            model: "LG TV".into(),
            udn: "uuid:fake".into(),
            location: format!("http://127.0.0.1:{}/", self.port),
            av_transport: format!("http://127.0.0.1:{}/AVTransport/control.xml", self.port),
            rendering_control: format!(
                "http://127.0.0.1:{}/RenderingControl/control.xml",
                self.port
            ),
        }
    }
}

impl Drop for MockTv {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn handle_tv(mut stream: TcpStream, log: &Arc<Mutex<TvLog>>) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_millis(500)))?;
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let read = match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(err)
                if err.kind() == std::io::ErrorKind::WouldBlock
                    || err.kind() == std::io::ErrorKind::TimedOut =>
            {
                if buffer.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
                continue;
            }
            Err(err) => return Err(err),
        };
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(head_end) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buffer[..head_end]).to_string();
            let content_length = head
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    if name.eq_ignore_ascii_case("content-length") {
                        value.trim().parse::<usize>().ok()
                    } else {
                        None
                    }
                })
                .unwrap_or(0);
            let body_start = head_end + 4;
            while buffer.len() < body_start + content_length {
                let read = stream.read(&mut chunk)?;
                if read == 0 {
                    break;
                }
                buffer.extend_from_slice(&chunk[..read]);
            }
            break;
        }
    }
    let text = String::from_utf8_lossy(&buffer).to_string();
    let body = text.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
    let action = body
        .split_once("<u:")
        .and_then(|(_, rest)| rest.split_once('>'))
        .map(|(name, _)| name.trim().to_string())
        .unwrap_or_default();
    let action = action.split_whitespace().next().unwrap_or("").to_string();
    log.lock().unwrap().actions.push(action.clone());
    let uri = if action == "SetAVTransportURI" {
        body.split_once("<CurrentURI>")
            .and_then(|(_, rest)| rest.split_once("</CurrentURI>"))
            .map(|(uri, _)| uri.to_string())
    } else {
        None
    };
    if let Some(uri) = uri
        && let Some((host_port, path)) = uri
            .strip_prefix("http://")
            .and_then(|rest| rest.split_once('/'))
            .map(|(host, path)| (host.to_string(), format!("/{path}")))
        && let Ok(addr) = host_port.parse::<std::net::SocketAddr>()
    {
        let log = Arc::clone(log);
        thread::spawn(move || {
            let mut stream = match TcpStream::connect_timeout(&addr, Duration::from_secs(1)) {
                Ok(stream) => stream,
                Err(_) => return,
            };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let request =
                format!("GET {path} HTTP/1.1\r\nHost: {host_port}\r\nConnection: close\r\n\r\n");
            if stream.write_all(request.as_bytes()).is_err() {
                return;
            }
            let mut response = Vec::new();
            let mut buf = [0u8; 4096];
            while response.len() < 4096 {
                match stream.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => response.extend_from_slice(&buf[..n]),
                    Err(_) => break,
                }
                // The fake ffmpeg keeps the stream open after its bytes; stop
                // once the expected payload has arrived.
                if response.windows(7).any(|w| w == b"TSBYTES") {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&response).to_string();
            let status = text
                .split_whitespace()
                .nth(1)
                .and_then(|code| code.parse::<u16>().ok())
                .unwrap_or(0);
            log.lock().unwrap().fetch = Some((status, text));
        });
    }
    let inner = match action.as_str() {
        "SetAVTransportURI" | "Play" | "Pause" | "Stop" | "Seek" | "SetVolume" | "SetMute" => {
            format!(r#"<u:{action}Response xmlns:u="urn:schemas-upnp-org:service:AVTransport:1"/>"#)
        }
        "GetTransportInfo" => "<CurrentTransportState>PLAYING</CurrentTransportState><CurrentTransportStatus>OK</CurrentTransportStatus><CurrentSpeed>1</CurrentSpeed>".into(),
        "GetPositionInfo" => "<RelTime>00:00:02</RelTime><TrackDuration>00:00:10</TrackDuration><TrackURI></TrackURI>".into(),
        "GetVolume" => "<CurrentVolume>50</CurrentVolume>".into(),
        "GetMute" => "<CurrentMute>0</CurrentMute>".into(),
        _ => "<Fault><UPnPError><errorCode>401</errorCode></UPnPError></Fault>".into(),
    };
    let response_body = format!(
        "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body>{inner}</s:Body></s:Envelope>"
    );
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        response_body.len(),
        response_body
    );
    stream.write_all(response.as_bytes())?;
    stream.flush()
}

fn write_script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, body).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[test]
fn fake_remux_stream_reports_progress_and_teardown_kills_the_child() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let pid_file = dir.path().join("ffmpeg.pid");
    write_script(
        &bin,
        "ffprobe",
        r#"#!/bin/sh
if [ "$1" = "-version" ]; then
  echo "ffprobe fake"
  exit 0
fi
cat <<'EOF'
{"streams":[{"codec_type":"video","codec_name":"h264"},{"codec_type":"audio","codec_name":"ac3"}],"format":{"format_name":"matroska,webm","duration":"10.0"}}
EOF
"#,
    );
    write_script(
        &bin,
        "ffmpeg",
        r#"#!/bin/sh
if [ "$1" = "-version" ]; then
  echo "ffmpeg fake"
  exit 0
fi
echo $$ > "$HAYATO_FAKE_PID"
echo "out_time_us=2000000" >&2
echo "speed=2.0x" >&2
echo "total_size=1024" >&2
echo "progress=continue" >&2
printf 'TSBYTES1234567890'
exec sleep 30
"#,
    );

    // Safety: this test binary contains one test; no sibling thread reads PATH.
    unsafe {
        let old_path = std::env::var("PATH").unwrap_or_default();
        std::env::set_var("PATH", format!("{}:{old_path}", bin.display()));
        std::env::set_var("HAYATO_FAKE_PID", &pid_file);
    }

    let movie = dir.path().join("demo.avi");
    fs::write(&movie, b"not mirrored here").unwrap();
    let tv = MockTv::start();
    let mut steps = Vec::new();
    let mut session = CastSession::start_local(tv.device(), &movie, ModeChoice::Auto, |step| {
        steps.push(step);
    })
    .unwrap();
    assert_eq!(session.info().decision.mode, PlayMode::Remux);
    assert_eq!(session.info().mode, PlayMode::Remux);
    assert_eq!(
        steps,
        vec![CastStep::Probing, CastStep::Remuxing, CastStep::Connecting]
    );

    let deadline = Instant::now() + Duration::from_secs(3);
    let progress = loop {
        if let Some(progress) = session.progress()
            && progress.out_time_us.is_some()
        {
            break progress;
        }
        assert!(
            Instant::now() < deadline,
            "fake ffmpeg never reported progress"
        );
        thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(progress.out_time_us, Some(2_000_000));
    assert_eq!(progress.speed, Some(2.0));
    assert_eq!(progress.total_size, Some(1024));
    let fraction = media::progress_fraction(progress.out_time_us, Some(10.0)).unwrap();
    assert!((fraction - 0.2).abs() < 1e-6);
    assert_eq!(
        media::eta_seconds(progress.out_time_us, Some(10.0), progress.speed),
        Some(4)
    );

    let fetch_deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some((status, response)) = tv.log.lock().unwrap().fetch.clone() {
            assert_eq!(status, 200, "TV fetch response: {response}");
            assert!(response.contains("TSBYTES"), "{response}");
            break;
        }
        assert!(
            Instant::now() < fetch_deadline,
            "mock TV never fetched the stream; actions: {:?}",
            tv.log.lock().unwrap().actions
        );
        thread::sleep(Duration::from_millis(20));
    }
    assert!(session.has_fetched());
    let server_info = session.server_handle().unwrap().info().clone();
    let port = server_info
        .url
        .split("://")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .and_then(|host_port| host_port.rsplit_once(':'))
        .and_then(|(_, port)| port.parse::<u16>().ok())
        .unwrap();
    let token = server_info
        .url
        .split("/s/")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .unwrap()
        .to_string();
    assert_eq!(token.len(), 32, "128-bit hex token");

    let pid: u32 = fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(Path::new(&format!("/proc/{pid}")).exists());

    session.stop();
    session.stop();
    let stops = tv
        .log
        .lock()
        .unwrap()
        .actions
        .iter()
        .filter(|a| *a == "Stop")
        .count();
    assert_eq!(stops, 1, "teardown sends Stop exactly once");
    assert!(
        !Path::new(&format!("/proc/{pid}")).exists(),
        "ffmpeg child {pid} survived teardown"
    );
    let refused = TcpStream::connect_timeout(
        &format!("127.0.0.1:{port}").parse().unwrap(),
        Duration::from_millis(300),
    );
    assert!(refused.is_err(), "listener still accepted after stop");
}
