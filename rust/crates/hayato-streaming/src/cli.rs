//! The headless CLI: `discover`, `devices`, `status`, `play`, `pause`,
//! `resume`, `stop`, `seek`, `volume`, `mute`.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};

use crate::http;
use crate::media::{self, ModeChoice};
use crate::rqbit_client::{self, RqbitSession};
use crate::session::{self, CastSession, OutputTarget, TransportSnapshot, format_position};
use crate::ssdp::{self, Device};
use crate::store::{SavedSourceMode, StoredState};
use crate::torrent::{self, Aria2Session, TorrentInput, TorrentSession};

static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    STOP_REQUESTED.store(true, Ordering::Relaxed);
}

pub const USAGE: &str = "\
usage: hayato-streaming [tui] [--file PATH]
       hayato-streaming discover [--timeout SECS] [--json]
       hayato-streaming devices [--json]
       hayato-streaming status [--tv NAME|IP] [--json]
       hayato-streaming play <path|url|magnet|.torrent> [--tv NAME|IP|local] [--mode auto|direct|remux|transcode] [--proxy]
       hayato-streaming pause|resume|stop [--tv NAME|IP]
       hayato-streaming seek <±N|h:mm:ss> [--tv NAME|IP]
       hayato-streaming volume <0-100|+N|-N> [--tv NAME|IP]
       hayato-streaming mute <on|off|toggle> [--tv NAME|IP]";

#[derive(Default)]
struct Flags {
    tv: Option<String>,
    json: bool,
    timeout: Option<u64>,
    mode: ModeChoice,
    proxy: bool,
    positional: Vec<String>,
}

fn parse_flags(args: &[String]) -> Result<Flags, String> {
    let mut flags = Flags::default();
    let mut iter = args.iter().peekable();
    let mut after_double_dash = false;
    while let Some(arg) = iter.next() {
        if after_double_dash {
            flags.positional.push(arg.to_string());
            continue;
        }
        match arg.as_str() {
            "--" => after_double_dash = true,
            "--tv" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--tv needs a value".to_string())?;
                flags.tv = Some(value.clone());
            }
            "--json" => flags.json = true,
            "--proxy" => flags.proxy = true,
            "--timeout" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--timeout needs a value".to_string())?;
                let secs = value
                    .parse::<u64>()
                    .map_err(|_| format!("bad --timeout: {value}"))?;
                flags.timeout = Some(secs.clamp(1, 30));
            }
            "--mode" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--mode needs a value".to_string())?;
                flags.mode = ModeChoice::parse(value)
                    .ok_or_else(|| format!("bad --mode: {value} (auto|direct|remux|transcode)"))?;
            }
            other if other.starts_with("--") => return Err(format!("unknown option: {other}")),
            other => flags.positional.push(other.to_string()),
        }
    }
    Ok(flags)
}

fn device_ip_port(device: &Device) -> String {
    match http::parse_url(&device.location) {
        Ok(parsed) => format!("{}:{}", parsed.host, parsed.port),
        Err(_) => device.location.clone(),
    }
}

fn device_json(device: &Device) -> Value {
    json!({
        "name": device.name,
        "short_name": device.short_name(),
        "manufacturer": device.manufacturer,
        "model": device.model,
        "ip": device.ip_string(),
        "udn": device.udn,
        "location": device.location,
        "av_transport": device.av_transport,
        "rendering_control": device.rendering_control,
    })
}

fn resolve_device(query: Option<&str>) -> Result<Device, String> {
    let mut state = StoredState::load();
    if let Some(q) = query {
        if let Some(saved) = state.tv_by_query(q) {
            return Ok(Device::from_saved(saved));
        }
        // Fall back to a short discovery so a TV that moved IP or was never
        // saved is still reachable by name or IP.
        if let Ok(found) = ssdp::discover(Duration::from_secs(2))
            && let Some(device) = found.into_iter().find(|d| {
                d.name.eq_ignore_ascii_case(q)
                    || d.udn.eq_ignore_ascii_case(q)
                    || d.udn.eq_ignore_ascii_case(&format!("uuid:{q}"))
                    || d.ip_string() == q
                    || d.name
                        .to_ascii_lowercase()
                        .contains(&q.to_ascii_lowercase())
            })
        {
            state.remember_tv(&device.to_saved());
            state.save();
            return Ok(device);
        }
        return Err(format!(
            "no TV matches '{q}' (run: hayato-streaming discover)"
        ));
    }
    if let Some(saved) = state.tv_by_query("")
        && !saved.location.is_empty()
    {
        return Ok(Device::from_saved(saved));
    }
    let found = ssdp::discover(Duration::from_secs(3))?;
    let Some(device) = found.into_iter().next() else {
        return Err(
            "no TV found on the local network (SSDP); check the TV is on the same Wi-Fi".into(),
        );
    };
    state.remember_tv(&device.to_saved());
    state.save();
    Ok(device)
}

fn print_snapshot(device: &Device, snapshot: &TransportSnapshot, json_out: bool) {
    if json_out {
        let value = json!({
            "name": device.name,
            "ip": device.ip_string(),
            "state": snapshot.state,
            "status": snapshot.status,
            "position_secs": snapshot.position_secs,
            "duration_secs": snapshot.duration_secs,
            "position": format_position(snapshot.position_secs.unwrap_or(0), snapshot.duration_secs),
            "volume": snapshot.volume,
            "muted": snapshot.muted,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into())
        );
    } else {
        let mut line = format!("{} · {}", device.short_name(), snapshot.state);
        if snapshot.position_secs.is_some() || snapshot.duration_secs.is_some() {
            line.push_str(" · ");
            line.push_str(&format_position(
                snapshot.position_secs.unwrap_or(0),
                snapshot.duration_secs,
            ));
        }
        if let Some(volume) = snapshot.volume {
            line.push_str(&format!(" · vol {volume}%"));
        }
        if snapshot.muted == Some(true) {
            line.push_str(" · muted");
        }
        println!("{line}");
    }
}

pub fn run_cli(args: &[String]) -> i32 {
    let Some((command, rest)) = args.split_first() else {
        eprintln!("{USAGE}");
        return 2;
    };
    let flags = match parse_flags(rest) {
        Ok(flags) => flags,
        Err(err) => {
            eprintln!("hayato-streaming: {err}");
            eprintln!("{USAGE}");
            return 2;
        }
    };
    let code = match command.as_str() {
        "discover" => cmd_discover(&flags),
        "devices" => cmd_devices(&flags),
        "status" => cmd_status(&flags),
        "play" => cmd_play(&flags),
        "pause" => cmd_simple_transport(&flags, "pause"),
        "resume" => cmd_simple_transport(&flags, "resume"),
        "stop" => cmd_simple_transport(&flags, "stop"),
        "seek" => cmd_seek(&flags),
        "volume" => cmd_volume(&flags),
        "mute" => cmd_mute(&flags),
        "-h" | "--help" | "help" => {
            println!("hayato-streaming {}", crate::version());
            println!("{USAGE}");
            return 0;
        }
        "-V" | "--version" => {
            println!("{}", crate::version());
            return 0;
        }
        other => {
            eprintln!("hayato-streaming: unknown command '{other}'");
            eprintln!("{USAGE}");
            return 2;
        }
    };
    match code {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("hayato-streaming: {err}");
            1
        }
    }
}

fn cmd_discover(flags: &Flags) -> Result<(), String> {
    let timeout = Duration::from_secs(flags.timeout.unwrap_or(3));
    let devices = ssdp::discover(timeout)?;
    let mut state = StoredState::load();
    for device in &devices {
        state.remember_tv(&device.to_saved());
    }
    state.save();
    if flags.json {
        let list: Vec<Value> = devices.iter().map(device_json).collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&Value::Array(list))
                .map_err(|e| format!("serialize JSON: {e}"))?
        );
    } else if devices.is_empty() {
        println!("No TVs found on the local network.");
    } else {
        for device in &devices {
            println!(
                "{}  {}  {}  {}",
                device.name,
                device_ip_port(device),
                if device.model.is_empty() {
                    "UPnP"
                } else {
                    &device.model
                },
                device.udn
            );
        }
    }
    Ok(())
}

fn cmd_devices(flags: &Flags) -> Result<(), String> {
    let state = StoredState::load();
    if flags.json {
        let list: Vec<Value> = state
            .tvs
            .iter()
            .map(|tv| {
                json!({
                    "name": tv.name,
                    "ip": tv.ip,
                    "model": tv.model,
                    "udn": tv.udn,
                    "location": tv.location,
                    "last_seen": tv.last_seen,
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&Value::Array(list))
                .map_err(|e| format!("serialize JSON: {e}"))?
        );
    } else if state.tvs.is_empty() {
        println!("No saved TVs yet (run: hayato-streaming discover)");
    } else {
        for tv in &state.tvs {
            let marker = if state.last_tv_matches(&tv.udn, &tv.name) {
                "*"
            } else {
                " "
            };
            println!("{marker} {}  {}  {}", tv.name, tv.ip, tv.model);
        }
    }
    Ok(())
}

fn cmd_status(flags: &Flags) -> Result<(), String> {
    let device = resolve_device(flags.tv.as_deref())?;
    let snapshot = session::quick_status(&device)?;
    print_snapshot(&device, &snapshot, flags.json);
    Ok(())
}

fn cmd_play(flags: &Flags) -> Result<(), String> {
    let Some(input) = flags.positional.first() else {
        return Err("play needs a file path, URL, .torrent, or magnet link".into());
    };
    let is_local = flags
        .tv
        .as_deref()
        .is_some_and(OutputTarget::is_local_alias);
    if is_local {
        return cmd_play_local(input);
    }
    let device = resolve_device(flags.tv.as_deref())?;
    let is_url = input.starts_with("http://")
        || input.starts_with("https://")
        || input.starts_with("HTTP://")
        || input.starts_with("HTTPS://");
    STOP_REQUESTED.store(false, Ordering::Relaxed);
    unsafe {
        libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
    }
    let cancelled = || STOP_REQUESTED.load(Ordering::Relaxed);
    let mut session = if is_url {
        let url = media::validate_url(input)?;
        match CastSession::start_url_while(device.clone(), &url, flags.proxy, |_| {}, &cancelled) {
            Ok(session) => session,
            Err(_) if cancelled() => {
                println!("Cancelled.");
                return Ok(());
            }
            Err(err) => return Err(err),
        }
    } else {
        let path = Path::new(input);
        match CastSession::start_local_while(device.clone(), path, flags.mode, |_| {}, &cancelled) {
            Ok(session) => session,
            Err(_) if cancelled() => {
                println!("Cancelled.");
                return Ok(());
            }
            Err(err) => return Err(err),
        }
    };
    let info = session.info().clone();
    {
        let mut state = StoredState::load();
        state.remember_tv(&device.to_saved());
        if is_url {
            state.source_mode = SavedSourceMode::Url;
            state.proxy = flags.proxy;
        } else {
            state.source_mode = SavedSourceMode::File;
            state.remember_recent(Path::new(input));
        }
        state.save();
    }
    println!(
        "Casting {} to {} ({})",
        info.title,
        device.short_name(),
        info.decision.reason
    );
    if let Some(server) = session.server_handle() {
        println!("Serving {}", server.info().url);
    }
    let mut last_state = String::new();
    let mut was_playing = false;
    while !STOP_REQUESTED.load(Ordering::Relaxed) {
        if let Ok(snapshot) = session.refresh() {
            if snapshot.state != last_state {
                println!(
                    "{} · {} · {}",
                    device.short_name(),
                    snapshot.state,
                    format_position(snapshot.position_secs.unwrap_or(0), snapshot.duration_secs)
                );
                last_state.clone_from(&snapshot.state);
            }
            if snapshot.is_playing() {
                was_playing = true;
            } else if was_playing && snapshot.is_stopped() {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    session.stop();
    println!("Stopped.");
    Ok(())
}

fn cmd_play_local(input: &str) -> Result<(), String> {
    let is_url = input.starts_with("http://")
        || input.starts_with("https://")
        || input.starts_with("HTTP://")
        || input.starts_with("HTTPS://");
    let is_magnet = torrent::is_magnet_uri(input);
    let is_torrent = torrent::is_torrent_path(Path::new(input));
    STOP_REQUESTED.store(false, Ordering::Relaxed);
    unsafe {
        libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
    }
    let cancelled = || STOP_REQUESTED.load(Ordering::Relaxed);
    let mut session = if is_magnet || is_torrent {
        let t_input = if is_magnet {
            TorrentInput::Magnet(input.to_string())
        } else {
            TorrentInput::File(Path::new(input).to_path_buf())
        };
        let (ready, tsession) = if rqbit_client::rqbit_available() {
            let mut rq = RqbitSession::start(&t_input)?;
            let meta = rq.wait_metadata(&cancelled, |_, _| {})?;
            let chosen = meta.videos.iter().position(|v| !v.is_sample).unwrap_or(0);
            let entry = &meta.videos[chosen];
            let ready = rq.select_and_ready(entry, &meta.infohash, false, &cancelled)?;
            (ready, TorrentSession::Rqbit(rq))
        } else {
            let mut aria2 = Aria2Session::start()?;
            let gid = aria2.add_input(&t_input)?;
            let (resolved_gid, meta) =
                aria2.wait_metadata(&t_input, &gid, &cancelled, |_, _| {})?;
            let chosen = meta.videos.iter().position(|v| !v.is_sample).unwrap_or(0);
            let entry = &meta.videos[chosen];
            let ready = aria2.start_and_buffer(
                &resolved_gid,
                entry,
                &meta.infohash,
                false,
                &cancelled,
                |_| {},
            )?;
            (ready, TorrentSession::Aria2(aria2))
        };
        CastSession::start_mpv_torrent_ready_while(ready, tsession, |_| {}, |_| {}, &cancelled)?
    } else if is_url {
        let url = media::validate_url(input)?;
        CastSession::start_mpv_url_while(&url, |_| {}, &cancelled)?
    } else {
        CastSession::start_mpv_local_while(Path::new(input), |_| {}, &cancelled)?
    };
    let info = session.info().clone();
    println!("Playing {} on This device (mpv)", info.title);
    while !STOP_REQUESTED.load(Ordering::Relaxed) {
        let _ = session.refresh();
        if session.is_closed() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let err = session.local_error();
    session.stop();
    if let Some(msg) = err {
        return Err(msg);
    }
    println!("Closed.");
    Ok(())
}

fn cmd_simple_transport(flags: &Flags, action: &str) -> Result<(), String> {
    let device = resolve_device(flags.tv.as_deref())?;
    let handle = session::transport_handle(device.clone());
    match action {
        "pause" => handle.pause()?,
        "resume" => handle.resume()?,
        "stop" => handle.stop()?,
        _ => return Err(format!("unknown transport action {action}")),
    }
    if flags.json {
        println!(
            "{}",
            json!({"ok": true, "action": action, "tv": device.name})
        );
    } else {
        println!("{} · {action} sent", device.short_name());
    }
    Ok(())
}

fn cmd_seek(flags: &Flags) -> Result<(), String> {
    let Some(target) = flags.positional.first() else {
        return Err("seek needs a target (±N or h:mm:ss)".into());
    };
    let device = resolve_device(flags.tv.as_deref())?;
    session::transport_handle(device.clone()).seek(target)?;
    if flags.json {
        println!(
            "{}",
            json!({"ok": true, "action": "seek", "target": target})
        );
    } else {
        println!("{} · seek {target}", device.short_name());
    }
    Ok(())
}

fn cmd_volume(flags: &Flags) -> Result<(), String> {
    let Some(arg) = flags.positional.first() else {
        return Err("volume needs 0-100, +N or -N".into());
    };
    let device = resolve_device(flags.tv.as_deref())?;
    let volume = session::transport_handle(device.clone()).volume(arg)?;
    if flags.json {
        println!("{}", json!({"ok": true, "volume": volume}));
    } else {
        println!("{} · volume {volume}%", device.short_name());
    }
    Ok(())
}

fn cmd_mute(flags: &Flags) -> Result<(), String> {
    let arg = flags
        .positional
        .first()
        .map(String::as_str)
        .unwrap_or("toggle");
    let device = resolve_device(flags.tv.as_deref())?;
    let muted = session::transport_handle(device.clone()).mute(arg)?;
    if flags.json {
        println!("{}", json!({"ok": true, "muted": muted}));
    } else {
        println!(
            "{} · mute {}",
            device.short_name(),
            if muted { "on" } else { "off" }
        );
    }
    Ok(())
}

/// The `play` argv the TUI also understands. Kept here so tests can assert the
/// mode parser and CLI surface without opening a window.
pub fn parse_play_args(args: &[String]) -> Result<(String, String, ModeChoice, bool), String> {
    let flags = parse_flags(args)?;
    let input = flags
        .positional
        .first()
        .cloned()
        .ok_or_else(|| "play needs a file path or URL".to_string())?;
    Ok((input, flags.tv.unwrap_or_default(), flags.mode, flags.proxy))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::PlayMode;

    #[test]
    fn parses_play_flags() {
        let args: Vec<String> = [
            "movie.mp4",
            "--tv",
            "Living Room",
            "--mode",
            "remux",
            "--proxy",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let (input, tv, mode, proxy) = parse_play_args(&args).unwrap();
        assert_eq!(input, "movie.mp4");
        assert_eq!(tv, "Living Room");
        assert_eq!(mode, ModeChoice::Remux);
        assert!(proxy);
        let bad: Vec<String> = ["movie.mp4", "--mode", "fast"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(parse_play_args(&bad).is_err());
    }

    #[test]
    fn mode_labels_and_mime_are_stable() {
        assert_eq!(PlayMode::Direct.label(), "direct");
        assert_eq!(PlayMode::Remux.mime("video/mp4"), "video/mp2t");
    }

    #[test]
    fn device_json_has_the_documented_fields() {
        let device = Device {
            name: "[LG] webOS TV UP7700PSB".into(),
            manufacturer: "LG Electronics.".into(),
            model: "LG TV".into(),
            udn: "uuid:abc".into(),
            location: "http://192.168.100.13:1503/".into(),
            av_transport: "http://192.168.100.13:1503/AVTransport/x/control.xml".into(),
            rendering_control: "http://192.168.100.13:1503/RenderingControl/x/control.xml".into(),
        };
        let value = device_json(&device);
        assert_eq!(value["short_name"], "UP7700PSB");
        assert_eq!(value["ip"], "192.168.100.13");
        assert_eq!(value["udn"], "uuid:abc");
    }
}
