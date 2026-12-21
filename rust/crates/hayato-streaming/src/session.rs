//! One cast session: probe, ephemeral LAN server, AVTransport push, controls,
//! and a single idempotent teardown path.
//!
//! The TV is the transport authority: `status`, `pause`, `resume`, `stop`,
//! `seek` and volume commands talk to the TV directly. A local file needs the
//! ephemeral LAN server only while the session (or the foreground CLI cast)
//! is alive.

use std::net::{IpAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::http;
use crate::media::{self, ModeChoice, PlayDecision, PlayMode, Probe};
use crate::mpv::MpvClient;
use crate::server::{MediaServer, ServeTarget};
use crate::ssdp::Device;
use crate::store::{SavedTv, now_unix};
use crate::upnp::{self, TransportInfo};

/// Reserved `StoredState::last_tv` sentinel for local `mpv` playback.
pub const LOCAL_TARGET_ID: &str = "hayato:local";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutputTarget {
    Dlna(Device),
    LocalMpv,
}

impl OutputTarget {
    pub fn is_local(&self) -> bool {
        matches!(self, OutputTarget::LocalMpv)
    }

    pub fn id(&self) -> &str {
        match self {
            OutputTarget::Dlna(d) => {
                if d.udn.is_empty() {
                    &d.location
                } else {
                    &d.udn
                }
            }
            OutputTarget::LocalMpv => LOCAL_TARGET_ID,
        }
    }

    pub fn short_name(&self) -> &str {
        match self {
            OutputTarget::Dlna(d) => d.short_name(),
            OutputTarget::LocalMpv => "This device",
        }
    }

    pub fn is_local_alias(raw: &str) -> bool {
        matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "local" | "this-device" | "this device" | "mpv" | "localhost" | LOCAL_TARGET_ID
        )
    }
}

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
    FetchingMetadata,
    Buffering,
    Probing,
    Serving,
    Remuxing,
    Transcoding,
    Connecting,
}

impl CastStep {
    pub fn label(&self) -> &'static str {
        match self {
            CastStep::FetchingMetadata => "Fetching metadata",
            CastStep::Buffering => "Buffering",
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
    pub sub_paths: Vec<PathBuf>,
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

/// Wall-clock playback tracker used only when a renderer (e.g. LG webOS)
/// reports `RelTime = 00:00:00` for a live/chunked MPEG-TS pipe while playing.
#[derive(Debug, Default)]
struct StreamClock {
    accumulated_secs: f64,
    playing_since: Option<Instant>,
    tv_reports_position: bool,
}

impl StreamClock {
    fn sync(&mut self, playing: bool) {
        self.sync_at(playing, Instant::now());
    }

    fn sync_at(&mut self, playing: bool, now: Instant) {
        if playing {
            if self.playing_since.is_none() {
                self.playing_since = Some(now);
            }
        } else if let Some(since) = self.playing_since.take() {
            self.accumulated_secs += now.saturating_duration_since(since).as_secs_f64();
        }
    }

    fn elapsed_secs_at(&self, now: Instant) -> u64 {
        let extra = self.playing_since.map_or(0.0, |since| {
            now.saturating_duration_since(since).as_secs_f64()
        });
        (self.accumulated_secs + extra).max(0.0) as u64
    }

    fn reset(&mut self, playing: bool) {
        self.accumulated_secs = 0.0;
        self.playing_since = playing.then(Instant::now);
        self.tv_reports_position = false;
    }
}

pub struct CastSession {
    info: SessionInfo,
    server: Option<MediaServer>,
    torrent: Option<crate::torrent::TorrentSession>,
    mpv: Option<MpvClient>,
    /// Base offset (seconds) for remux/transcode streams respawned with `-ss`
    /// when applying subtitles, because the TV's `RelTime` restarts at 0.
    stream_base_secs: u64,
    stream_clock: StreamClock,
    active: bool,
    stopped: bool,
}

fn local_device_placeholder() -> Device {
    Device {
        name: "This device".into(),
        manufacturer: "Hayato".into(),
        model: "mpv".into(),
        udn: LOCAL_TARGET_ID.into(),
        location: String::new(),
        av_transport: String::new(),
        rendering_control: String::new(),
    }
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
                sub_paths: Vec::new(),
            },
            server: Some(server),
            torrent: None,
            mpv: None,
            stream_base_secs: 0,
            stream_clock: StreamClock::default(),
            active: true,
            stopped: false,
        })
    }

    /// Launch a local file directly in `mpv` (no `ffprobe`, `ffmpeg`, or LAN server).
    pub fn start_mpv_local_while(
        path: &Path,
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
        let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "movie".to_string());
        on_step(CastStep::Connecting);
        let target = abs.display().to_string();
        let mpv = MpvClient::spawn(&target, &name, cancelled)?;
        let decision = PlayDecision {
            mode: PlayMode::Direct,
            mime: media::mime_for_name(&name),
            reason: "native playback in mpv (no ffmpeg transcoding)".into(),
        };
        Ok(Self {
            info: SessionInfo {
                device: local_device_placeholder(),
                source: Source::Local { path: abs },
                title: name,
                mode: PlayMode::Direct,
                decision,
                probe: None,
                url: "local IPC (0600)".into(),
                sub_paths: Vec::new(),
            },
            server: None,
            torrent: None,
            mpv: Some(mpv),
            stream_base_secs: 0,
            stream_clock: StreamClock::default(),
            active: true,
            stopped: false,
        })
    }

    /// Launch an HTTP(S) URL directly in `mpv` (no proxy or LAN server).
    pub fn start_mpv_url_while(
        raw_url: &str,
        mut on_step: impl FnMut(CastStep),
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        let url = media::validate_url(raw_url)?;
        let title = Source::Url {
            url: url.clone(),
            proxy: false,
        }
        .title();
        on_step(CastStep::Connecting);
        let mpv = MpvClient::spawn(&url, &title, cancelled)?;
        let decision = PlayDecision {
            mode: PlayMode::Direct,
            mime: media::mime_for_name(&title),
            reason: "direct URL playback in mpv (no LAN proxy)".into(),
        };
        Ok(Self {
            info: SessionInfo {
                device: local_device_placeholder(),
                source: Source::Url { url, proxy: false },
                title,
                mode: PlayMode::Direct,
                decision,
                probe: None,
                url: "local IPC (0600)".into(),
                sub_paths: Vec::new(),
            },
            server: None,
            torrent: None,
            mpv: Some(mpv),
            stream_base_secs: 0,
            stream_clock: StreamClock::default(),
            active: true,
            stopped: false,
        })
    }

    /// Play a buffered torrent video in local `mpv`. When backed by
    /// `hayato-torrent` (`librqbit`), `mpv` reads directly from the helper's
    /// token-gated `127.0.0.1:0` sequential HTTP Range server (zero proxy hop,
    /// instant seeking). When backed by `aria2c`, opens a loopback `MediaServer`
    /// protected by `piece_waiter`.
    pub fn start_mpv_torrent_ready_while(
        ready: crate::torrent::ReadyTorrent,
        torrent: crate::torrent::TorrentSession,
        mut on_step: impl FnMut(CastStep),
        mut on_stats: impl FnMut(crate::torrent::TorrentStats),
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        on_stats(torrent.latest_stats());
        let path = ready.video_path;
        let name = ready.title;
        let mime = media::mime_for_name(&name);
        let (server, url, reason) = if let Some(stream_url) = ready.stream_url {
            (
                None,
                stream_url,
                "native playback in mpv · rqbit sequential stream".into(),
            )
        } else {
            on_step(CastStep::Serving);
            let mut target = ServeTarget::local(&path, &mime, PlayMode::Direct);
            target.piece_waiter = Some(ready.piece_waiter);
            let server = match MediaServer::start_loopback(target) {
                Ok(s) => s,
                Err(err) => {
                    let mut torrent = torrent;
                    torrent.stop();
                    return Err(err);
                }
            };
            let url = server.info().url.clone();
            (
                Some(server),
                url,
                "loopback stream in mpv (no LAN listener)".into(),
            )
        };
        on_step(CastStep::Connecting);
        let mpv = match MpvClient::spawn(&url, &name, cancelled) {
            Ok(m) => m,
            Err(err) => {
                if let Some(mut server) = server {
                    server.stop();
                }
                let mut torrent = torrent;
                torrent.stop();
                return Err(err);
            }
        };
        let decision = PlayDecision {
            mode: PlayMode::Direct,
            mime,
            reason,
        };
        Ok(Self {
            info: SessionInfo {
                device: local_device_placeholder(),
                source: Source::Local { path },
                title: name,
                mode: PlayMode::Direct,
                decision,
                probe: None,
                url,
                sub_paths: ready.sub_paths,
            },
            server,
            torrent: Some(torrent),
            mpv: Some(mpv),
            stream_base_secs: 0,
            stream_clock: StreamClock::default(),
            active: true,
            stopped: false,
        })
    }

    /// Start casting a buffered torrent video to a DLNA TV, keeping the
    /// torrent backend alive until `CastSession::stop()` tears down both TV
    /// playback and the temp cache.
    pub fn start_torrent_ready_while(
        device: Device,
        ready: crate::torrent::ReadyTorrent,
        torrent: crate::torrent::TorrentSession,
        choice: ModeChoice,
        mut on_step: impl FnMut(CastStep),
        mut on_stats: impl FnMut(crate::torrent::TorrentStats),
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        on_stats(torrent.latest_stats());
        let path = ready.video_path;
        let name = ready.title;
        let (probe, decision, server) = if let Some(stream_url) = ready.stream_url {
            if !media::command_available("ffmpeg") {
                let mut torrent = torrent;
                torrent.stop();
                return Err("ffmpeg not found — install ffmpeg".to_string());
            }
            on_step(CastStep::Probing);
            let probe = media::probe_url_while(&stream_url, cancelled)
                .ok()
                .flatten();
            if cancelled() {
                let mut torrent = torrent;
                torrent.stop();
                return Err("cancelled while probing".to_string());
            }
            let (mode, mime, probe_note) = match probe.as_ref() {
                Some(p) => {
                    let decided = media::decide(&name, Some(p), choice);
                    let v = p.video_codec.as_deref().unwrap_or("?");
                    let a = if p.audio_codecs.is_empty() {
                        "?".to_string()
                    } else {
                        p.audio_codecs.join("+")
                    };
                    (
                        decided.mode,
                        decided.mime,
                        format!("{} {v}+{a}", p.container),
                    )
                }
                None => {
                    let lower = name.to_ascii_lowercase();
                    if lower.ends_with(".mp4") || lower.ends_with(".m4v") || lower.ends_with(".mov")
                    {
                        // Mirror rqbit/TorrServer: serve unprobed MP4 directly via
                        // HTTP 206 so the TV reads `moov` natively without ffmpeg timeout.
                        (
                            PlayMode::Direct,
                            media::mime_for_name(&name),
                            "mp4 direct".to_string(),
                        )
                    } else {
                        (
                            PlayMode::Transcode,
                            "video/mp2t".to_string(),
                            "unprobed".to_string(),
                        )
                    }
                }
            };
            let decision = PlayDecision {
                mode: mode.clone(),
                mime: mime.clone(),
                reason: match mode {
                    PlayMode::Direct => format!("rqbit · {probe_note} → direct HTTP 206"),
                    PlayMode::Transcode => format!("rqbit · {probe_note} → transcode (H.264/AAC)"),
                    PlayMode::Remux => format!("rqbit · {probe_note} → remux (stereo AAC)"),
                },
            };
            let warm_target = if mode.is_stream() {
                4 * 1024 * 1024
            } else {
                1024 * 1024
            };
            // Warm the initial sequential head into librqbit before pushing
            // the URL to the TV so HTTP `200 OK` / `206` arrives immediately.
            on_step(CastStep::Buffering);
            let warm_started = Instant::now();
            while warm_started.elapsed() < Duration::from_secs(15) {
                if cancelled() {
                    let mut torrent = torrent;
                    torrent.stop();
                    return Err("cancelled while buffering".to_string());
                }
                let st = torrent.latest_stats();
                let done = st.completed_length;
                on_stats(st);
                if done >= warm_target {
                    break;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            match mode {
                PlayMode::Direct => on_step(CastStep::Serving),
                PlayMode::Transcode => on_step(CastStep::Transcoding),
                PlayMode::Remux => on_step(CastStep::Remuxing),
            }
            let peer = match device_ip(&device) {
                Ok(p) => p,
                Err(err) => {
                    let mut torrent = torrent;
                    torrent.stop();
                    return Err(err);
                }
            };
            let mut target = if mode.is_stream() {
                ServeTarget::url_proxy_with_mode(&stream_url, &name, mode)
            } else {
                ServeTarget::url_direct(&stream_url, &name, &mime)
            };
            target.duration_secs = probe.as_ref().and_then(|p| p.duration_secs);
            let server = match MediaServer::start(peer, target) {
                Ok(s) => s,
                Err(err) => {
                    let mut torrent = torrent;
                    torrent.stop();
                    return Err(err);
                }
            };
            (probe, decision, server)
        } else {
            on_step(CastStep::Probing);
            let probe = media::probe(&path).ok().flatten();
            let decision = media::decide(&name, probe.as_ref(), choice);
            if decision.mode.is_stream() && !media::command_available("ffmpeg") {
                let mut torrent = torrent;
                torrent.stop();
                return Err("ffmpeg not found — install ffmpeg".to_string());
            }
            match decision.mode {
                PlayMode::Direct => on_step(CastStep::Serving),
                PlayMode::Remux => on_step(CastStep::Remuxing),
                PlayMode::Transcode => on_step(CastStep::Transcoding),
            }
            let peer = match device_ip(&device) {
                Ok(p) => p,
                Err(err) => {
                    let mut torrent = torrent;
                    torrent.stop();
                    return Err(err);
                }
            };
            let mut target = ServeTarget::local(&path, &decision.mime, decision.mode.clone());
            target.duration_secs = probe.as_ref().and_then(|p| p.duration_secs);
            target.piece_waiter = Some(ready.piece_waiter);
            let server = match MediaServer::start(peer, target) {
                Ok(s) => s,
                Err(err) => {
                    let mut torrent = torrent;
                    torrent.stop();
                    return Err(err);
                }
            };
            (probe, decision, server)
        };
        let url = server.info().url.clone();
        on_step(CastStep::Connecting);
        if let Err(err) = push_to_tv(&device, &url, &name, &decision, cancelled) {
            let mut server = server;
            server.stop();
            let _ = upnp::stop_quick(&device);
            let mut torrent = torrent;
            torrent.stop();
            if cancelled() {
                return Err("cancelled while waiting for the TV".to_string());
            }
            return Err(push_error(err));
        }
        Ok(Self {
            info: SessionInfo {
                device,
                source: Source::Local { path },
                title: name,
                mode: decision.mode.clone(),
                decision,
                probe,
                url,
                sub_paths: ready.sub_paths,
            },
            server: Some(server),
            torrent: Some(torrent),
            mpv: None,
            stream_base_secs: 0,
            stream_clock: StreamClock::default(),
            active: true,
            stopped: false,
        })
    }

    pub fn torrent_stats(&self) -> Option<crate::torrent::TorrentStats> {
        self.torrent.as_ref().map(|t| t.latest_stats())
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
                sub_paths: Vec::new(),
            },
            server,
            torrent: None,
            mpv: None,
            stream_base_secs: 0,
            stream_clock: StreamClock::default(),
            active: true,
            stopped: false,
        })
    }

    pub fn is_local(&self) -> bool {
        self.mpv.is_some() || self.info.device.udn == LOCAL_TARGET_ID
    }

    pub fn has_torrent(&self) -> bool {
        self.torrent.is_some()
    }

    pub fn is_closed(&self) -> bool {
        self.mpv.as_ref().is_some_and(MpvClient::is_closed)
    }

    pub fn local_error(&self) -> Option<String> {
        self.mpv.as_ref().and_then(|m| m.state().error.clone())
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
        if self.is_local() {
            return true;
        }
        self.server
            .as_ref()
            .is_none_or(|server| server.has_fetched())
    }

    pub fn refresh(&mut self) -> Result<TransportSnapshot, String> {
        if let Some(mpv) = self.mpv.as_mut() {
            return Ok(mpv.snapshot());
        }
        let transport = upnp::transport_info(&self.info.device)?;
        let position = upnp::position_info(&self.info.device).unwrap_or_default();
        let volume = upnp::get_volume(&self.info.device).ok();
        let muted = upnp::get_mute(&self.info.device).ok();
        let is_stream = self.info.decision.mode.is_stream();
        let duration_secs = self
            .info
            .probe
            .as_ref()
            .and_then(|p| p.duration_secs)
            .map(|d| d as u64)
            .or(position.duration_secs.filter(|&d| d > 0));
        let position_secs = if is_stream {
            self.stream_clock.sync(transport.is_playing());
            if let Some(rel) = position.rel_time_secs
                && rel > 0
            {
                self.stream_clock.tv_reports_position = true;
                Some(rel.saturating_add(self.stream_base_secs))
            } else if self.stream_clock.tv_reports_position {
                position
                    .rel_time_secs
                    .map(|rel| rel.saturating_add(self.stream_base_secs))
            } else {
                let est = self
                    .stream_base_secs
                    .saturating_add(self.stream_clock.elapsed_secs_at(Instant::now()));
                Some(match duration_secs {
                    Some(total) if total > 0 => est.min(total),
                    _ => est,
                })
            }
        } else {
            position.rel_time_secs
        };
        Ok(TransportSnapshot {
            state: transport.state,
            status: transport.status,
            position_secs,
            duration_secs,
            volume,
            muted,
        })
    }

    pub fn pause(&mut self) -> Result<(), String> {
        if let Some(mpv) = self.mpv.as_mut() {
            return mpv.set_pause(true);
        }
        upnp::pause(&self.info.device)
    }

    pub fn resume(&mut self) -> Result<(), String> {
        if let Some(mpv) = self.mpv.as_mut() {
            return mpv.set_pause(false);
        }
        upnp::play(&self.info.device)
    }

    pub fn seek(&mut self, seconds: i64, relative: bool) -> Result<(), String> {
        if let Some(mpv) = self.mpv.as_mut() {
            return mpv.seek(seconds, relative);
        }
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
        if self.is_local() {
            return Ok(());
        }
        upnp::set_volume(&self.info.device, volume)
    }

    pub fn set_mute(&self, muted: bool) -> Result<(), String> {
        if self.is_local() {
            return Ok(());
        }
        upnp::set_mute(&self.info.device, muted)
    }

    pub fn set_sub_delay_ms(&mut self, offset_ms: i64) -> Result<(), String> {
        if let Some(mpv) = self.mpv.as_mut() {
            return mpv.set_sub_delay_ms(offset_ms);
        }
        Ok(())
    }

    /// Apply or clear the active UTF-8 SRT subtitle while playing by updating
    /// the ephemeral server slot, re-pushing `SetAVTransportURI` + `Play` with
    /// DLNA `CaptionInfoEx`, and restoring the current playback position.
    /// On local `mpv`, hot-reloads directly over IPC with zero video restart.
    pub fn apply_subtitle(
        &mut self,
        srt_utf8: Option<String>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        if let Some(mpv) = self.mpv.as_mut() {
            return mpv.apply_subtitle(srt_utf8);
        }
        let Some(server) = &self.server else {
            return Err("cannot attach subtitles without a local streaming server".into());
        };
        let was_paused = upnp::transport_info(&self.info.device)
            .map(|t| t.is_paused())
            .unwrap_or(false);
        let rel_secs = upnp::position_info(&self.info.device)
            .map_err(|err| format!("could not read TV position before applying subtitle: {err}"))?
            .rel_time_secs
            .ok_or_else(|| "TV did not report a playback position".to_string())?;
        let is_stream = self.info.decision.mode.is_stream();
        let resume_secs = if is_stream {
            if rel_secs > 0 || self.stream_clock.tv_reports_position {
                rel_secs.saturating_add(self.stream_base_secs)
            } else {
                self.stream_base_secs
                    .saturating_add(self.stream_clock.elapsed_secs_at(Instant::now()))
            }
        } else {
            rel_secs
        };

        let prev_sub = server.subtitle_slot();
        let prev_start = server.start_secs();
        let sub_url = match srt_utf8 {
            Some(text) => Some(server.set_subtitle(text)),
            None => {
                server.clear_subtitle();
                None
            }
        };
        if is_stream {
            server.set_start_secs(resume_secs);
        }

        if let Err(err) = push_to_tv_with_sub(
            &self.info.device,
            &self.info.url,
            &self.info.title,
            &self.info.decision,
            sub_url.as_deref(),
            cancelled,
        ) {
            server.restore_subtitle(prev_sub);
            if is_stream {
                server.set_start_secs(prev_start);
            }
            return Err(push_error(err));
        }

        if is_stream {
            self.stream_base_secs = resume_secs;
            self.stream_clock.reset(!was_paused);
        }
        if !is_stream && resume_secs > 1 && !cancelled() {
            // Sleep in short slices so cancel()/Drop returns promptly.
            for _ in 0..6 {
                if cancelled() {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = upnp::seek(&self.info.device, resume_secs);
        }
        if was_paused && !cancelled() {
            let _ = upnp::pause(&self.info.device);
        }
        Ok(())
    }

    pub fn transport(&self) -> Result<TransportInfo, String> {
        upnp::transport_info(&self.info.device)
    }

    /// The one idempotent teardown: TV Stop (best effort, bounded) or `mpv`
    /// IPC quit+kill+reap, close the listener, kill/reap ffmpeg, delete
    /// torrent temp data, and join the threads.
    pub fn stop(&mut self) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        if let Some(mut mpv) = self.mpv.take() {
            self.active = false;
            mpv.stop();
        } else if self.active {
            self.active = false;
            // Every teardown path asks the TV to stop, bounded to 1.5 s;
            // a TV that is asleep or gone is ignored.
            let _ = upnp::stop_quick(&self.info.device);
        }
        if let Some(mut server) = self.server.take() {
            server.stop();
        }
        if let Some(mut torrent) = self.torrent.take() {
            torrent.stop();
        }
    }
}

impl Drop for CastSession {
    fn drop(&mut self) {
        self.stop();
    }
}

fn push_once(
    device: &Device,
    url: &str,
    title: &str,
    decision: &PlayDecision,
    sub_url: Option<&str>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    let set_wait = http::Wait::new(TV_ACCEPT_WAIT, cancelled);
    upnp::set_uri_waiting_with_sub(
        device,
        url,
        title,
        &decision.mime,
        decision.dlna_features(),
        sub_url,
        &set_wait,
    )?;
    let play_wait = http::Wait::new(TV_ACCEPT_WAIT, cancelled);
    upnp::play_waiting(device, &play_wait)?;
    Ok(())
}

fn push_to_tv(
    device: &Device,
    url: &str,
    title: &str,
    decision: &PlayDecision,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    push_to_tv_with_sub(device, url, title, decision, None, cancelled)
}

fn push_to_tv_with_sub(
    device: &Device,
    url: &str,
    title: &str,
    decision: &PlayDecision,
    sub_url: Option<&str>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    match push_once(device, url, title, decision, sub_url, cancelled) {
        Ok(()) => Ok(()),
        Err(err) if err.contains("UPnP error 701") && !cancelled() => {
            // LG webOS returns 701 ("Transition not available") when a prior
            // failed or interrupted cast left the player in a stuck state.
            let _ = upnp::stop_quick(device);
            for _ in 0..4 {
                if cancelled() {
                    return Err(err);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if cancelled() {
                return Err(err);
            }
            push_once(device, url, title, decision, sub_url, cancelled)
        }
        Err(err) => Err(err),
    }
}

fn push_error(err: String) -> String {
    if err.contains("accept the connection prompt") {
        "TV did not answer in time — accept the connection on the TV, then retry".into()
    } else if err.contains("UPnP error 716") {
        "TV could not fetch the stream — check both devices are on the same network".into()
    } else if err.contains("UPnP error 501") {
        "TV could not decode or open the stream (UPnP 501) — wait a moment or try This device (mpv)"
            .into()
    } else if err.contains("UPnP error 701") {
        "TV is busy or in an error state (UPnP 701) — dismiss any popup on the TV remote and retry"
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
        let (relative, sign, number) = if let Some(rest) = target.strip_prefix('+') {
            (true, 1i64, rest)
        } else if let Some(rest) = target.strip_prefix('-') {
            (true, -1i64, rest)
        } else {
            (false, 1i64, target)
        };
        if number.is_empty() || number.starts_with(['+', '-']) {
            return Err(format!("bad seek time: {target}"));
        }
        let seconds = if number.contains(':') {
            let parsed = upnp::parse_time(number)
                .or_else(|| upnp::parse_time(&format!("00:{number}")))
                .ok_or_else(|| format!("bad seek time: {target}"))?;
            i64::try_from(parsed).map_err(|_| format!("bad seek time: {target}"))?
        } else {
            number
                .parse::<i64>()
                .map_err(|_| format!("bad seek time: {target}"))?
        };
        if relative {
            let current = upnp::position_info(&self.device)
                .ok()
                .and_then(|p| p.rel_time_secs)
                .unwrap_or(0);
            let delta = seconds.saturating_mul(sign);
            let next = current.saturating_add_signed(delta);
            upnp::seek(&self.device, next)
        } else {
            upnp::seek(&self.device, seconds.max(0) as u64)
        }
    }

    pub fn volume(&self, arg: &str) -> Result<u32, String> {
        let arg = arg.trim();
        let current = upnp::get_volume(&self.device)?;
        let next = if let Some(rest) = arg.strip_prefix('+') {
            current.saturating_add(
                rest.parse::<u32>()
                    .map_err(|_| format!("bad volume: {arg}"))?,
            )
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

    #[test]
    fn stream_clock_advances_while_playing_and_freezes_when_paused() {
        let t0 = Instant::now();
        let mut clock = StreamClock::default();
        clock.sync_at(true, t0);
        assert_eq!(clock.elapsed_secs_at(t0 + Duration::from_secs(5)), 5);
        clock.sync_at(false, t0 + Duration::from_secs(5));
        assert_eq!(clock.elapsed_secs_at(t0 + Duration::from_secs(20)), 5);
        clock.sync_at(true, t0 + Duration::from_secs(20));
        assert_eq!(clock.elapsed_secs_at(t0 + Duration::from_secs(23)), 8);
    }
}
