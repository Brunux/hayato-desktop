//! A loopback mock TV: the session pushes `SetAVTransportURI` + `Play`, reads
//! state, and the single idempotent teardown sends `Stop` exactly once.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use hayato_streaming::cast::{CastEvent, CastWorker};
use hayato_streaming::media::ModeChoice;
use hayato_streaming::session::CastSession;
use hayato_streaming::ssdp::Device;

#[derive(Default)]
struct TvLog {
    actions: Vec<String>,
    last_uri: String,
}

struct TvConfig {
    play_delay: Duration,
    transport_fault: bool,
    reject_first_set_uri_701: AtomicBool,
}

struct MockTv {
    port: u16,
    log: Arc<Mutex<TvLog>>,
    stop: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
}

impl MockTv {
    fn start() -> Self {
        Self::start_with(Duration::ZERO, false)
    }

    fn start_with_delay(play_delay: Duration) -> Self {
        Self::start_with(play_delay, false)
    }

    fn start_with(play_delay: Duration, transport_fault: bool) -> Self {
        Self::start_full(play_delay, transport_fault, false)
    }

    fn start_with_701_once() -> Self {
        Self::start_full(Duration::ZERO, false, true)
    }

    fn start_full(
        play_delay: Duration,
        transport_fault: bool,
        reject_first_set_uri_701: bool,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let log = Arc::new(Mutex::new(TvLog::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let config = Arc::new(TvConfig {
            play_delay,
            transport_fault,
            reject_first_set_uri_701: AtomicBool::new(reject_first_set_uri_701),
        });
        let thread_log = Arc::clone(&log);
        let thread_stop = Arc::clone(&stop);
        let thread_config = Arc::clone(&config);
        let join = thread::spawn(move || {
            while !thread_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = handle(stream, &thread_log, &thread_config, &thread_stop);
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
            udn: "uuid:mock".into(),
            location: format!("http://127.0.0.1:{}/", self.port),
            av_transport: format!("http://127.0.0.1:{}/AVTransport/control.xml", self.port),
            rendering_control: format!(
                "http://127.0.0.1:{}/RenderingControl/control.xml",
                self.port
            ),
        }
    }

    fn actions(&self) -> Vec<String> {
        self.log.lock().unwrap().actions.clone()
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

fn handle(
    mut stream: TcpStream,
    log: &Mutex<TvLog>,
    config: &TvConfig,
    stop: &AtomicBool,
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_millis(800)))?;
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
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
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
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or("");
    let action = body
        .split_once("<u:")
        .and_then(|(_, rest)| rest.split_once('>'))
        .map(|(name, _)| name.trim().to_string())
        .unwrap_or_default();
    let action = action.split_whitespace().next().unwrap_or("").to_string();
    {
        let mut log = log.lock().unwrap();
        log.actions.push(action.clone());
    }
    // Simulate the TV showing its "accept this connection" prompt: `Play`
    // stays unanswered until the person accepts (or the test cancels).
    if action == "Play" && !config.play_delay.is_zero() {
        let started = std::time::Instant::now();
        while started.elapsed() < config.play_delay {
            if stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(25));
        }
    }
    let (status_line, response_body) = if action == "SetAVTransportURI"
        && config
            .reject_first_set_uri_701
            .swap(false, Ordering::SeqCst)
    {
        (
            "500 Internal Server Error",
            "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body><u:Fault><detail><UPnPError><errorCode>701</errorCode><errorDescription>Transition not available</errorDescription></UPnPError></detail></u:Fault></s:Body></s:Envelope>".to_string(),
        )
    } else if action == "GetTransportInfo" && config.transport_fault {
        // Simulate a TV that stops answering status probes while its player
        // is still loading; playback itself must keep running locally.
        (
            "500 Internal Server Error",
            "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body><u:Fault><detail><UPnPError><errorCode>501</errorCode><errorDescription>Action Failed</errorDescription></UPnPError></detail></u:Fault></s:Body></s:Envelope>".to_string(),
        )
    } else {
        let response_body = match action.as_str() {
        "SetAVTransportURI" => {
            let uri = body
                .split_once("<CurrentURI>")
                .and_then(|(_, rest)| rest.split_once("</CurrentURI>"))
                .map(|(uri, _)| uri.to_string())
                .unwrap_or_default();
            log.lock().unwrap().last_uri = uri;
            soap_response("SetAVTransportURI", "<u:SetAVTransportURIResponse/>")
        }
        "GetTransportInfo" => soap_response(
            "GetTransportInfo",
            "<CurrentTransportState>PLAYING</CurrentTransportState><CurrentTransportStatus>OK</CurrentTransportStatus>",
        ),
        "GetPositionInfo" => soap_response(
            "GetPositionInfo",
            "<RelTime>00:00:12</RelTime><TrackDuration>01:02:03</TrackDuration>",
        ),
        "GetVolume" => soap_response("GetVolume", "<CurrentVolume>55</CurrentVolume>"),
        "GetMute" => soap_response("GetMute", "<CurrentMute>0</CurrentMute>"),
        "Seek" | "Pause" | "Play" | "Stop" | "SetVolume" | "SetMute" => format!(
            "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body><u:{action}Response xmlns:u=\"urn:schemas-upnp-org:service:AVTransport:1\"/></s:Body></s:Envelope>"
        ),
        _ => "<s:Envelope><s:Body><u:Fault><detail><UPnPError><errorCode>401</errorCode></UPnPError></detail></u:Fault></s:Body></s:Envelope>".into(),
    };
        ("200 OK", response_body)
    };
    let response = format!(
        "HTTP/1.1 {status_line}\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        response_body.len(),
        response_body
    );
    stream.write_all(response.as_bytes())?;
    stream.flush()
}

fn soap_response(action: &str, inner: &str) -> String {
    format!(
        "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body><u:{action}Response xmlns:u=\"urn:schemas-upnp-org:service:AVTransport:1\">{inner}</u:{action}Response></s:Body></s:Envelope>"
    )
}

#[test]
fn state_poll_errors_do_not_tear_down_a_playing_cast() {
    // The TV can answer status probes with an error (or time out) while its
    // player is loading or a connection prompt is on screen. That is not a
    // reason to stop the cast: the old worker failed after three poll errors.
    let tv = MockTv::start_with(Duration::ZERO, true);
    let worker = CastWorker::start_url(
        hayato_streaming::session::OutputTarget::Dlna(tv.device()),
        "http://192.0.2.10/clip.mp4".into(),
        false,
    );
    let mut events = Vec::new();
    let started = std::time::Instant::now();
    while started.elapsed() < Duration::from_millis(3800) {
        while let Some(event) = worker.try_event() {
            events.push(event);
        }
        thread::sleep(Duration::from_millis(50));
    }
    while let Some(event) = worker.try_event() {
        events.push(event);
    }
    assert!(
        events
            .iter()
            .any(|event| matches!(event, CastEvent::Started { .. })),
        "{events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, CastEvent::Failed(_) | CastEvent::Stopped)),
        "state polls must not end the cast: {events:?}"
    );
    drop(worker);
    assert!(tv.actions().iter().any(|action| action == "Stop"));
}

#[test]
fn a_session_pushes_to_the_tv_reads_state_and_stops_once() {
    let tv = MockTv::start();
    let device = tv.device();
    let mut steps = Vec::new();
    let mut session = CastSession::start_url(device, "http://192.0.2.10/clip.mp4", false, |step| {
        steps.push(step)
    })
    .unwrap();
    let actions = tv.actions();
    assert!(
        actions.contains(&"SetAVTransportURI".to_string()),
        "{actions:?}"
    );
    assert!(actions.contains(&"Play".to_string()), "{actions:?}");
    assert_eq!(
        tv.log.lock().unwrap().last_uri,
        "http://192.0.2.10/clip.mp4"
    );
    assert_eq!(session.info().decision.mode.label(), "direct");

    let snapshot = session.refresh().unwrap();
    assert!(snapshot.is_playing());
    assert_eq!(snapshot.position_secs, Some(12));
    assert_eq!(snapshot.duration_secs, Some(3723));
    assert_eq!(snapshot.volume, Some(55));
    assert_eq!(snapshot.muted, Some(false));

    session.pause().unwrap();
    session.resume().unwrap();
    session.seek(-5, true).unwrap();
    session.set_volume(70).unwrap();
    session.set_mute(true).unwrap();
    let actions = tv.actions();
    for expected in ["Pause", "Play", "Seek", "SetVolume", "SetMute"] {
        assert!(
            actions.iter().any(|a| a == expected),
            "missing {expected} in {actions:?}"
        );
    }

    let stops_before = tv.actions().iter().filter(|a| *a == "Stop").count();
    session.stop();
    session.stop();
    drop(session);
    assert_eq!(
        tv.actions().iter().filter(|a| *a == "Stop").count(),
        stops_before + 1,
        "the single idempotent teardown sends Stop once"
    );
    assert_eq!(steps.len(), 1, "direct URL only reports Connecting");
}

#[test]
fn transport_handle_drives_pause_seek_volume_and_mute() {
    let tv = MockTv::start();
    let handle = hayato_streaming::session::transport_handle(tv.device());
    handle.pause().unwrap();
    handle.resume().unwrap();
    handle.seek("01:02:03").unwrap();
    handle.seek("+10").unwrap();
    assert_eq!(handle.volume("-5").unwrap(), 50);
    assert!(handle.mute("toggle").unwrap());
    handle.stop().unwrap();
    let actions = tv.actions();
    for expected in ["Pause", "Play", "Seek", "SetVolume", "SetMute", "Stop"] {
        assert!(actions.iter().any(|a| a == expected), "{actions:?}");
    }
}

#[test]
fn local_file_requires_a_readable_regular_file() {
    let tv = MockTv::start();
    let device = tv.device();
    let err = CastSession::start_local(
        device,
        std::path::Path::new("/definitely/not/here.mkv"),
        ModeChoice::Auto,
        |_| {},
    )
    .err()
    .unwrap();
    assert!(err.starts_with("file not found:"), "{err}");
    assert!(tv.actions().is_empty());
}

#[test]
fn a_late_tv_accept_after_the_old_timeout_still_starts_playback() {
    // The old client gave up on `Play` after 4 s, leaving the TV on its
    // connection prompt with a dead ephemeral URL. Accepting at 4.3 s works.
    let tv = MockTv::start_with_delay(Duration::from_millis(4300));
    let device = tv.device();
    let started = std::time::Instant::now();
    let mut session =
        CastSession::start_url(device, "http://192.0.2.10/clip.mp4", false, |_| {}).unwrap();
    assert!(started.elapsed() >= Duration::from_millis(4300));
    let actions = tv.actions();
    assert!(
        actions.contains(&"SetAVTransportURI".to_string()),
        "{actions:?}"
    );
    assert!(actions.contains(&"Play".to_string()), "{actions:?}");
    session.stop();
}

#[test]
fn cancelling_while_the_tv_prompt_is_open_returns_promptly() {
    let tv = MockTv::start_with_delay(Duration::from_secs(10));
    let device = tv.device();
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancelled);
    let setter = thread::spawn(move || {
        thread::sleep(Duration::from_millis(150));
        flag.store(true, Ordering::Relaxed);
    });
    let started = std::time::Instant::now();
    let err =
        CastSession::start_url_while(device, "http://192.0.2.10/clip.mp4", false, |_| {}, &|| {
            cancelled.load(Ordering::Relaxed)
        })
        .err()
        .unwrap();
    assert!(err.contains("cancelled while waiting"), "{err}");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "cancel took {:?}",
        started.elapsed()
    );
    setter.join().unwrap();
}

#[test]
fn upnp_701_sends_stop_and_retries_push_once() {
    let tv = MockTv::start_with_701_once();
    let device = tv.device();
    let mut session =
        CastSession::start_url(device, "http://192.0.2.10/clip.mp4", false, |_| {}).unwrap();
    let actions = tv.actions();
    assert_eq!(
        actions,
        vec!["SetAVTransportURI", "Stop", "SetAVTransportURI", "Play"]
    );
    session.stop();
}

#[test]
fn seek_parses_signed_mm_ss_and_rejects_double_signs() {
    let tv = MockTv::start();
    let handle = hayato_streaming::session::transport_handle(tv.device());
    assert!(handle.seek("-0:05").is_ok());
    assert!(handle.seek("+01:02").is_ok());
    assert!(handle.seek("+-10").is_err());
    assert!(handle.seek("--10").is_err());
    assert_eq!(handle.volume("+999").unwrap(), 100);
}
