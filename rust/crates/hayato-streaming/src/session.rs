//! One cast session: probe, ephemeral LAN server, AVTransport push, controls,
//! and a single idempotent teardown path.
//!
//! The TV is the transport authority: `status`, `pause`, `resume`, `stop`,
//! `seek` and volume commands talk to the TV directly. A local file needs the
//! ephemeral LAN server only while the session (or the foreground CLI cast)
//! is alive.

use std::net::{IpAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::http;
use crate::media::{self, ModeChoice, PlayDecision, PlayMode, Probe};
use crate::server::{MediaServer, ServeTarget};
use crate::ssdp::Device;
use crate::store::{SavedTv, now_unix};
use crate::upnp::{self, TransportInfo};

/// How long SetAVTransportURI + Play may wait while the TV shows its
/// "accept this connection" prompt. The wait is polled every 200 ms and ends
/// promptly when the screen/CLI request is cancelled.
/// Wait bound for the TV handshake while the person accepts the connection
/// prompt on the TV screen. Polled every 200 ms so cancel exits promptly.
pub const TV_ACCEPT_WAIT: Duration = Duration::from_secs(120);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Local { path: PathBuf },
    Url { url: String, proxy: bool },
}

impl Source {
    pub fn title(&self) -> String {
        match self {
            Source::Local { path } => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string()),
            Source::Url { url, .. } => url
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or(url)
                .to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastStep {
    Probing,
    Serving,
    Remuxing,
    Transcoding,
    Connecting,
}

impl CastStep {
    pub fn label(&self) -> &'static str {
        match self {
            CastStep::Probing => "Probing",
            CastStep::Serving => "Serving",
            CastStep::Remuxing => "Remuxing",
            CastStep::Transcoding => "Transcoding",
            CastStep::Connecting => "Connecting",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionInfo {
    pub device: Device,
    pub source: Source,
    pub title: String,
    pub decision: PlayDecision,
    pub probe: Option<Probe>,
    pub url: String,
    pub mode: PlayMode,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransportSnapshot {
    pub state: String,
    pub status: String,
    pub position_secs: Option<u64>,
    pub duration_secs: Option<u64>,
    pub volume: Option<u32>,
    pub muted: Option<bool>,
}

impl TransportSnapshot {
    pub fn is_playing(&self) -> bool {
        self.state == "PLAYING"
    }

    pub fn is_paused(&self) -> bool {
        self.state == "PAUSED_PLAYBACK" || self.state == "PAUSED_RECORDING"
    }

    pub fn is_stopped(&self) -> bool {
        matches!(self.state.as_str(), "STOPPED" | "NO_MEDIA_PRESENT")
    }
}

pub fn device_ip(device: &Device) -> Result<IpAddr, String> {
    let parsed = http::parse_url(&device.location)?;
    let host = parsed.host.trim_matches(['[', ']']);
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(ip);
    }
    let addr = (host, parsed.port)
        .to_socket_addrs()
        .map_err(|e| format!("resolve TV host {host}: {e}"))?
        .next()
        .ok_or_else(|| format!("TV host {host} resolved to no address"))?;
    Ok(addr.ip())
}

impl Device {
    pub fn ip_string(&self) -> String {
        http::parse_url(&self.location)
            .map(|u| u.host)
            .unwrap_or_default()
    }

    pub fn to_saved(&self) -> SavedTv {
        SavedTv {
            udn: self.udn.clone(),
            name: self.name.clone(),
            ip: self.ip_string(),
            model: self.model.clone(),
            location: self.location.clone(),
            av_transport: self.av_transport.clone(),
            rendering_control: self.rendering_control.clone(),
            last_seen: now_unix(),
        }
    }

    pub fn from_saved(saved: &SavedTv) -> Self {
        Device {
            name: saved.name.clone(),
            manufacturer: String::new(),
            model: saved.model.clone(),
            udn: saved.udn.clone(),
            location: saved.location.clone(),
            av_transport: saved.av_transport.clone(),
            rendering_control: saved.rendering_control.clone(),
        }
    }
}

pub fn saved_for_device(device: &Device) -> SavedTv {
    device.to_saved()
}

pub struct CastSession {
    info: SessionInfo,
    server: Option<MediaServer>,
    active: bool,
    stopped: bool,
}

impl CastSession {
    /// Probe a local file, choose direct/remux/transcode, open the ephemeral
    /// LAN server, push the URL to the TV and start playback.
    pub fn start_local(
        device: Device,
        path: &Path,
        choice: ModeChoice,
        on_step: impl FnMut(CastStep),
    ) -> Result<Self, String> {
        Self::start_local_while(device, path, choice, on_step, &|| false)
    }

    /// Like [`CastSession::start_local`], but `cancelled` aborts a pending TV
    /// connection prompt promptly (the screen's `x`/`Esc` and CLI Ctrl+C).
    pub fn start_local_while(
        device: Device,
        path: &Path,
        choice: ModeChoice,
        mut on_step: impl FnMut(CastStep),
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        let meta = std::fs::metadata(path)
            .map_err(|e| format!("file not found: {} ({e})", path.display()))?;
        if !meta.is_file() {
            return Err(format!("not a regular file: {}", path.display()));
        }
        let _ = std::fs::File::open(path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        on_step(CastStep::Probing);
        if !media::command_available("ffprobe") {
            return Err("ffprobe not found — install ffmpeg".to_string());
        }
        let probe = media::probe(path)?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "movie".to_string());
        let decision = media::decide(&name, probe.as_ref(), choice);
        if decision.mode.is_stream() && !media::command_available("ffmpeg") {
            return Err("ffmpeg not found — install ffmpeg".to_string());
        }
        match decision.mode {
            PlayMode::Direct => on_step(CastStep::Serving),
            PlayMode::Remux => on_step(CastStep::Remuxing),
            PlayMode::Transcode => on_step(CastStep::Transcoding),
        }
        let peer = device_ip(&device)?;
        let mut target = ServeTarget::local(path, &decision.mime, decision.mode.clone());
        target.duration_secs = probe.as_ref().and_then(|p| p.duration_secs);
        let server = MediaServer::start(peer, target)?;
        let url = server.info().url.clone();
        on_step(CastStep::Connecting);
        if let Err(err) = push_to_tv(&device, &url, &name, &decision, cancelled) {
            let mut server = server;
            server.stop();
            let _ = upnp::stop_quick(&device);
            if cancelled() {
                return Err("cancelled while waiting for the TV".to_string());
            }
            return Err(push_error(err));
        }
        Ok(Self {
            info: SessionInfo {
                device,
                source: Source::Local {
                    path: path.to_path_buf(),
                },
                title: name,
                mode: decision.mode.clone(),
                decision,
                probe,
                url,
            },
            server: Some(server),
            active: true,
            stopped: false,
        })
    }

    /// Cast a URL directly (the TV fetches it) or through the local ffmpeg
    /// relay when `proxy` is set.
    pub fn start_url(
        device: Device,
        raw_url: &str,
        proxy: bool,
        on_step: impl FnMut(CastStep),
    ) -> Result<Self, String> {
        Self::start_url_while(device, raw_url, proxy, on_step, &|| false)
    }

    /// Like [`CastSession::start_url`], with cancellation of a pending TV
    /// connection prompt.
    pub fn start_url_while(
        device: Device,
        raw_url: &str,
        proxy: bool,
        mut on_step: impl FnMut(CastStep),
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        let url = media::validate_url(raw_url)?;
        let title = Source::Url {
            url: url.clone(),
            proxy,
        }
        .title();
        on_step(CastStep::Connecting);
        let (push_url, decision, mode, server) = if proxy {
            if !media::command_available("ffmpeg") {
                return Err("ffmpeg not found — install ffmpeg".to_string());
            }
            on_step(CastStep::Remuxing);
            let peer = device_ip(&device)?;
            let target = ServeTarget::url_proxy(&url, &title);
            let server = MediaServer::start(peer, target)?;
            let push = server.info().url.clone();
            let decision = PlayDecision {
                mode: PlayMode::Remux,
                mime: "video/mp2t".into(),
                reason: "proxy relay through this laptop (MPEG-TS)".into(),
            };
            (push, decision, PlayMode::Remux, Some(server))
        } else {
            let mime = media::mime_for_name(&title);
            let decision = PlayDecision {
                mode: PlayMode::Direct,
                mime,
                reason: "direct URL · TV fetches the link".into(),
            };
            (url.clone(), decision, PlayMode::Direct, None)
        };
        if let Err(err) = push_to_tv(&device, &push_url, &title, &decision, cancelled) {
            if let Some(mut server) = server {
                server.stop();
            }
            let _ = upnp::stop_quick(&device);
            if cancelled() {
                return Err("cancelled while waiting for the TV".to_string());
            }
            return Err(push_error(err));
        }
        Ok(Self {
            info: SessionInfo {
                device,
                source: Source::Url {
                    url: url.clone(),
                    proxy,
                },
                title,
                decision,
                probe: None,
                url: push_url,
                mode,
            },
            server,
            active: true,
            stopped: false,
        })
    }

    pub fn info(&self) -> &SessionInfo {
        &self.info
    }

    pub fn server_handle(&self) -> Option<&MediaServer> {
        self.server.as_ref()
    }

    /// Latest ffmpeg stream progress report, or `None` until ffmpeg writes
    /// its first `-progress` block.
    pub fn progress(&self) -> Option<crate::media::FfmpegProgress> {
        self.server.as_ref().and_then(|server| server.progress())
    }

    /// True once the TV has fetched the media URL from the local server.
    pub fn has_fetched(&self) -> bool {
        self.server
            .as_ref()
            .is_none_or(|server| server.has_fetched())
    }

    pub fn refresh(&self) -> Result<TransportSnapshot, String> {
        let transport = upnp::transport_info(&self.info.device)?;
        let position = upnp::position_info(&self.info.device).unwrap_or_default();
        let volume = upnp::get_volume(&self.info.device).ok();
        let muted = upnp::get_mute(&self.info.device).ok();
        Ok(TransportSnapshot {
            state: transport.state,
            status: transport.status,
            position_secs: position.rel_time_secs,
            duration_secs: position.duration_secs,
            volume,
            muted,
        })
    }

    pub fn pause(&self) -> Result<(), String> {
        upnp::pause(&self.info.device)
    }

    pub fn resume(&self) -> Result<(), String> {
        upnp::play(&self.info.device)
    }

    pub fn seek(&self, seconds: i64, relative: bool) -> Result<(), String> {
        if relative {
            let current = upnp::position_info(&self.info.device)?
                .rel_time_secs
                .unwrap_or(0);
            let target = current.saturating_add_signed(seconds);
            upnp::seek(&self.info.device, target)
        } else {
            let target = u64::try_from(seconds)
                .map_err(|_| "seek target must not be negative".to_string())?;
            upnp::seek(&self.info.device, target)
        }
    }

    pub fn set_volume(&self, volume: u32) -> Result<(), String> {
        upnp::set_volume(&self.info.device, volume)
    }

    pub fn set_mute(&self, muted: bool) -> Result<(), String> {
        upnp::set_mute(&self.info.device, muted)
    }

    /// Apply or clear the active UTF-8 SRT subtitle while playing by updating
    /// the ephemeral server slot, re-pushing `SetAVTransportURI` + `Play` with
    /// DLNA `CaptionInfoEx`, and restoring the current playback position.
    pub fn apply_subtitle(
        &self,
        srt_utf8: Option<String>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        let Some(server) = &self.server else {
            return Err("cannot attach subtitles without a local streaming server".into());
        };
        let was_paused = upnp::transport_info(&self.info.device)
            .map(|t| t.is_paused())
            .unwrap_or(false);
        let resume_secs = upnp::position_info(&self.info.device)
            .ok()
            .and_then(|p| p.rel_time_secs)
            .unwrap_or(0);

        let sub_url = match srt_utf8 {
            Some(text) => Some(server.set_subtitle(text)),
            None => {
                server.clear_subtitle();
                None
            }
        };

        let is_stream = self.info.decision.mode.is_stream();
        if is_stream {
            server.set_start_secs(resume_secs);
        }

        let wait = http::Wait::new(TV_ACCEPT_WAIT, cancelled);
        upnp::set_uri_waiting_with_sub(
            &self.info.device,
            &self.info.url,
            &self.info.title,
            &self.info.decision.mime,
            self.info.decision.dlna_features(),
            sub_url.as_deref(),
            &wait,
        )?;
        let play_wait = http::Wait::new(TV_ACCEPT_WAIT, cancelled);
        upnp::play_waiting(&self.info.device, &play_wait)?;

        if !is_stream && resume_secs > 1 {
            std::thread::sleep(Duration::from_millis(600));
            let _ = upnp::seek(&self.info.device, resume_secs);
        }
        if was_paused {
            let _ = upnp::pause(&self.info.device);
        }
        Ok(())
    }

    pub fn transport(&self) -> Result<TransportInfo, String> {
        upnp::transport_info(&self.info.device)
    }

    /// The one idempotent teardown: TV Stop (best effort, bounded), close the
    /// listener, kill/reap ffmpeg and join the threads.
    pub fn stop(&mut self) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        if self.active {
            self.active = false;
            // Every teardown path asks the TV to stop, bounded to 500 ms;
            // a TV that is asleep or gone is ignored.
            let _ = upnp::stop_quick(&self.info.device);
        }
        if let Some(mut server) = self.server.take() {
            server.stop();
        }
    }
}

impl Drop for CastSession {
    fn drop(&mut self) {
        self.stop();
    }
}

fn push_to_tv(
    device: &Device,
    url: &str,
    title: &str,
    decision: &PlayDecision,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    let set_wait = http::Wait::new(TV_ACCEPT_WAIT, cancelled);
    upnp::set_uri_waiting_with_sub(
        device,
        url,
        title,
        &decision.mime,
        decision.dlna_features(),
        None,
        &set_wait,
    )?;
    let play_wait = http::Wait::new(TV_ACCEPT_WAIT, cancelled);
    upnp::play_waiting(device, &play_wait)?;
    Ok(())
}

fn push_error(err: String) -> String {
    if err.contains("accept the connection prompt") {
        "TV did not answer in time — accept the connection on the TV, then retry".into()
    } else if err.contains("UPnP error 716") {
        "TV could not fetch the stream — check both devices are on the same network".into()
    } else if err.contains("UPnP error 701") {
        "TV is busy or rejected the handshake — take the TV remote, accept any prompt and retry"
            .into()
    } else {
        err
    }
}

/// A short-lived, read-only look at a TV's transport state (used by `status`).
pub fn quick_status(device: &Device) -> Result<TransportSnapshot, String> {
    let transport = upnp::transport_info(device)?;
    let position = upnp::position_info(device).unwrap_or_default();
    let volume = upnp::get_volume(device).ok();
    let muted = upnp::get_mute(device).ok();
    Ok(TransportSnapshot {
        state: transport.state,
        status: transport.status,
        position_secs: position.rel_time_secs,
        duration_secs: position.duration_secs,
        volume,
        muted,
    })
}

/// A session with no server, used only to drive transport controls against a
/// TV (pause/resume/stop/seek/volume from the CLI).
pub fn transport_handle(device: Device) -> SessionHandle {
    SessionHandle { device }
}

pub struct SessionHandle {
    device: Device,
}

impl SessionHandle {
    pub fn device(&self) -> &Device {
        &self.device
    }

    pub fn stop(&self) -> Result<(), String> {
        upnp::stop(&self.device)
    }

    pub fn pause(&self) -> Result<(), String> {
        upnp::pause(&self.device)
    }

    pub fn resume(&self) -> Result<(), String> {
        upnp::play(&self.device)
    }

    pub fn seek(&self, target: &str) -> Result<(), String> {
        let target = target.trim();
        let (relative, number) = if let Some(rest) = target.strip_prefix('+') {
            (true, rest)
        } else if let Some(rest) = target.strip_prefix('-') {
            (true, rest)
        } else {
            (false, target)
        };
        let seconds = if target.contains(':') {
            let parsed = upnp::parse_time(target)
                .or_else(|| upnp::parse_time(&format!("00:{target}")))
                .ok_or_else(|| format!("bad seek time: {target}"))?;
            parsed as i64
        } else {
            number
                .parse::<i64>()
                .map_err(|_| format!("bad seek time: {target}"))?
        };
        if relative {
            let sign = if target.starts_with('-') { -1 } else { 1 };
            let current = upnp::position_info(&self.device)
                .ok()
                .and_then(|p| p.rel_time_secs)
                .unwrap_or(0);
            let next = (current as i64 + sign * seconds).max(0) as u64;
            upnp::seek(&self.device, next)
        } else {
            upnp::seek(&self.device, seconds.max(0) as u64)
        }
    }

    pub fn volume(&self, arg: &str) -> Result<u32, String> {
        let arg = arg.trim();
        let current = upnp::get_volume(&self.device)?;
        let next = if let Some(rest) = arg.strip_prefix('+') {
            current
                + rest
                    .parse::<u32>()
                    .map_err(|_| format!("bad volume: {arg}"))?
        } else if let Some(rest) = arg.strip_prefix('-') {
            current.saturating_sub(
                rest.parse::<u32>()
                    .map_err(|_| format!("bad volume: {arg}"))?,
            )
        } else {
            arg.parse::<u32>()
                .map_err(|_| format!("bad volume: {arg}"))?
        };
        let clamped = next.min(100);
        upnp::set_volume(&self.device, clamped)?;
        Ok(clamped)
    }

    pub fn mute(&self, arg: &str) -> Result<bool, String> {
        let muted = match arg.trim() {
            "on" | "1" | "true" => true,
            "off" | "0" | "false" => false,
            "toggle" | "" => {
                let current = upnp::get_mute(&self.device)?;
                !current
            }
            other => return Err(format!("bad mute state: {other} (use on|off|toggle)")),
        };
        upnp::set_mute(&self.device, muted)?;
        Ok(muted)
    }

    pub fn status(&self) -> Result<TransportSnapshot, String> {
        quick_status(&self.device)
    }
}

pub fn format_duration(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, (secs / 60) % 60, secs % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

pub fn format_position(secs: u64, duration: Option<u64>) -> String {
    let left = format_duration(secs);
    match duration {
        Some(total) if total > 0 => format!("{left}/{}", format_duration(total)),
        _ => left,
    }
}

pub fn step_timeout() -> Duration {
    Duration::from_secs(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_positions_and_durations() {
        assert_eq!(format_duration(12), "0:12");
        assert_eq!(format_duration(3723), "1:02:03");
        assert_eq!(format_position(12, Some(3723)), "0:12/1:02:03");
        assert_eq!(format_position(12, None), "0:12");
    }

    #[test]
    fn sources_derive_readable_titles() {
        assert_eq!(
            Source::Local {
                path: PathBuf::from("/movies/demo.mkv")
            }
            .title(),
            "demo.mkv"
        );
        assert_eq!(
            Source::Url {
                url: "https://example.org/clip.mp4".into(),
                proxy: false
            }
            .title(),
            "clip.mp4"
        );
    }

    #[test]
    fn snapshot_words_classify_transport_states() {
        let mut snap = TransportSnapshot {
            state: "PLAYING".into(),
            ..TransportSnapshot::default()
        };
        assert!(snap.is_playing());
        snap.state = "PAUSED_PLAYBACK".into();
        assert!(snap.is_paused());
        snap.state = "STOPPED".into();
        assert!(snap.is_stopped());
    }
}
