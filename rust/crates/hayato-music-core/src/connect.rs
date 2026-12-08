//! Embedded in-process Spotify Connect receiver (`librespot`) so **Hayato Cassette**
//! plays Spotify audio directly on **this Chromebook** by default — with zero
//! resident background daemons when Cassette is closed.
//!
//! Authentication & lifecycle:
//! - Cached credentials live in `~/.config/hayato/cassette/librespot/credentials.json` (`0600`).
//! - On launch, if cached credentials exist, `Spirc` connects immediately and activates
//!   `"Hayato Cassette"` as a `DeviceType::Chromebook` Spotify Connect receiver.
//! - If not yet paired, Cassette listens on nothing. When the person picks This Device
//!   (`PairOAuth`), it:
//!   1. Runs 1-click browser PKCE pairing using `librespot`'s built-in Keymaster client
//!      ID with the `streaming` scope (silent — zero stdout writes; loopback callback).
//!   2. Starts advertising `"Hayato Cassette"` via LAN Zeroconf (`librespot-discovery`)
//!      so tapping it in any Spotify app on the same Wi-Fi pairs it too.
//! - The Zeroconf advert (mDNS + a TCP listener on all interfaces) runs only while
//!   receiver credentials exist or after that explicit pick, and stops on log out
//!   (`ClearAndDisconnect`). Browsing the library never opens a LAN listener.
//! - On `Drop` / `Shutdown`, `Spirc::shutdown()` disconnects cleanly.

use std::fs;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;

use futures_util::StreamExt;
use librespot_connect::{ConnectConfig, Spirc};
use librespot_core::authentication::Credentials;
use librespot_core::cache::Cache;
use librespot_core::config::{DeviceType, SessionConfig};
use librespot_core::session::Session;
use librespot_discovery::Discovery;
use librespot_playback::audio_backend::{self, Sink, SinkResult};
use librespot_playback::config::{AudioFormat, Bitrate, PlayerConfig};
use librespot_playback::convert::Converter;
use librespot_playback::decoder::AudioPacket;
use librespot_playback::mixer::{self, MixerConfig};
use librespot_playback::player::Player;
use serde_json::Value;
use tokio::sync::mpsc as tokio_mpsc;

use crate::dsp::PcmTapWriter;
use crate::spotify::{
    curl_post_form_public, generate_pkce, random_state, url_encode_public, wait_for_oauth_code,
};
use crate::{
    AudioCacheStats, RepeatMode, audio_cache_dir, clear_audio_cache_dir, config_dir, fnv1a_64,
    format_bytes, format_cache_limit, scan_audio_cache,
};

/// Display name advertised to Spotify Connect for this Chromebook.
pub const LOCAL_CONNECT_NAME: &str = "Hayato Cassette";

const STREAMING_REDIRECT_URI: &str = "http://127.0.0.1:8898/login";

#[derive(Clone, Debug)]
pub enum ConnectEvent {
    Ready { device_id: String },
    Unpaired,
    CacheStats(AudioCacheStats),
    Status(String),
    Error(String),
}

#[derive(Debug)]
enum ConnectCmd {
    PairOAuth(Arc<AtomicBool>),
    ClearAndDisconnect,
    SetAudioCacheMb(u32),
    ClearAudioCache,
    Play,
    Pause,
    Next,
    Prev,
    SeekMs(u32),
    SetVolumePct(u8),
    SetShuffle(bool),
    SetRepeat(RepeatMode),
    Shutdown,
}

/// Handle to the embedded in-process Spotify Connect receiver thread.
pub struct LocalConnect {
    tx: tokio_mpsc::UnboundedSender<ConnectCmd>,
}

impl LocalConnect {
    pub fn spawn(
        initial_volume_pct: u8,
        audio_cache_mb: u32,
        tap: Arc<Mutex<PcmTapWriter>>,
        pcm_active: Arc<AtomicBool>,
        ev_tx: Sender<ConnectEvent>,
    ) -> Self {
        let (tx, rx) = tokio_mpsc::unbounded_channel();
        let _ = thread::Builder::new()
            .name("cassette-connect".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                else {
                    let _ = ev_tx.send(ConnectEvent::Error(
                        "Failed to start local Spotify Connect runtime".into(),
                    ));
                    return;
                };
                rt.block_on(connect_loop(
                    initial_volume_pct,
                    audio_cache_mb,
                    tap,
                    pcm_active,
                    rx,
                    ev_tx,
                ));
            });
        Self { tx }
    }

    pub fn pair_oauth(&self) {
        self.pair_oauth_cancelable(Arc::new(AtomicBool::new(false)));
    }

    pub fn pair_oauth_cancelable(&self, cancel: Arc<AtomicBool>) {
        let _ = self.tx.send(ConnectCmd::PairOAuth(cancel));
    }

    pub fn clear_and_disconnect(&self) {
        let _ = self.tx.send(ConnectCmd::ClearAndDisconnect);
    }

    pub fn set_audio_cache_mb(&self, mb: u32) {
        let _ = self.tx.send(ConnectCmd::SetAudioCacheMb(mb));
    }

    pub fn clear_audio_cache(&self) {
        let _ = self.tx.send(ConnectCmd::ClearAudioCache);
    }

    pub fn play(&self) {
        let _ = self.tx.send(ConnectCmd::Play);
    }

    pub fn pause(&self) {
        let _ = self.tx.send(ConnectCmd::Pause);
    }

    pub fn next(&self) {
        let _ = self.tx.send(ConnectCmd::Next);
    }

    pub fn prev(&self) {
        let _ = self.tx.send(ConnectCmd::Prev);
    }

    pub fn seek_ms(&self, pos_ms: u32) {
        let _ = self.tx.send(ConnectCmd::SeekMs(pos_ms));
    }

    pub fn set_volume_pct(&self, pct: u8) {
        let _ = self.tx.send(ConnectCmd::SetVolumePct(pct));
    }

    pub fn set_shuffle(&self, on: bool) {
        let _ = self.tx.send(ConnectCmd::SetShuffle(on));
    }

    pub fn set_repeat(&self, mode: RepeatMode) {
        let _ = self.tx.send(ConnectCmd::SetRepeat(mode));
    }
}

impl Drop for LocalConnect {
    fn drop(&mut self) {
        let _ = self.tx.send(ConnectCmd::Shutdown);
    }
}

pub fn credentials_dir() -> PathBuf {
    config_dir().join("librespot")
}

pub fn has_cached_credentials() -> bool {
    credentials_dir().join("credentials.json").is_file()
}

/// Stable 40-hex-char device ID derived from the machine hostname so Spotify
/// remembers this Chromebook across Cassette restarts.
pub fn stable_device_id() -> String {
    let host = fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "hayato-chromebook".to_string());
    let h1 = fnv1a_64(format!("hayato-cassette-1:{host}").as_bytes());
    let h2 = fnv1a_64(format!("hayato-cassette-2:{host}").as_bytes());
    let h3 = fnv1a_64(format!("hayato-cassette-3:{host}").as_bytes());
    format!("{h1:016x}{h2:016x}{:08x}", (h3 & 0xFFFF_FFFF) as u32)
}

struct ActiveSpirc {
    spirc: Spirc,
    task: tokio::task::JoinHandle<()>,
}

impl ActiveSpirc {
    fn stop(self) {
        let _ = self.spirc.shutdown();
        self.task.abort();
    }
}

/// Wraps `librespot`'s audio sink to mirror decoded stereo PCM straight into
/// Cassette's real-time 32-band FFT spectrum & oscilloscope analyzer.
struct TapSink {
    inner: Box<dyn Sink>,
    tap: Arc<Mutex<PcmTapWriter>>,
    active: Arc<AtomicBool>,
    buf: Vec<f32>,
}

impl Sink for TapSink {
    fn start(&mut self) -> SinkResult<()> {
        self.active.store(true, Ordering::Relaxed);
        self.inner.start()
    }

    fn stop(&mut self) -> SinkResult<()> {
        self.active.store(false, Ordering::Relaxed);
        self.inner.stop()
    }

    fn write(&mut self, packet: AudioPacket, converter: &mut Converter) -> SinkResult<()> {
        if let AudioPacket::Samples(ref samples) = packet {
            self.active.store(true, Ordering::Relaxed);
            self.buf.clear();
            self.buf.extend(samples.iter().map(|&s| s as f32));
            if let Ok(mut guard) = self.tap.try_lock() {
                guard.push_interleaved(&self.buf, 2);
            }
        }
        self.inner.write(packet, converter)
    }
}

impl Drop for TapSink {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Relaxed);
    }
}

async fn start_spirc(
    device_id: &str,
    initial_volume_pct: u8,
    cache: &Cache,
    credentials: Credentials,
    tap: Arc<Mutex<PcmTapWriter>>,
    pcm_active: Arc<AtomicBool>,
) -> Result<ActiveSpirc, String> {
    let session_cfg = SessionConfig {
        device_id: device_id.to_string(),
        autoplay: Some(true),
        ..SessionConfig::default()
    };

    let session = Session::new(session_cfg, Some(cache.clone()));

    let backend = audio_backend::find(None)
        .ok_or_else(|| "No local audio backend available for Spotify Connect".to_string())?;
    let mixer_fn = mixer::find(None)
        .ok_or_else(|| "No audio mixer available for Spotify Connect".to_string())?;
    let mixer =
        mixer_fn(MixerConfig::default()).map_err(|e| format!("init Spotify Connect mixer: {e}"))?;

    let player_cfg = PlayerConfig {
        bitrate: Bitrate::Bitrate320,
        ..PlayerConfig::default()
    };
    let player = Player::new(
        player_cfg,
        session.clone(),
        mixer.get_soft_volume(),
        move || {
            Box::new(TapSink {
                inner: backend(None, AudioFormat::default()),
                tap,
                active: pcm_active,
                buf: Vec::with_capacity(4096),
            })
        },
    );

    let init_vol = ((u32::from(initial_volume_pct.min(100)) * u32::from(u16::MAX)) / 100) as u16;
    let connect_cfg = ConnectConfig {
        name: LOCAL_CONNECT_NAME.to_string(),
        device_type: DeviceType::Chromebook,
        initial_volume: init_vol,
        ..ConnectConfig::default()
    };

    let (spirc, spirc_task) = Spirc::new(connect_cfg, session, credentials, player, mixer)
        .await
        .map_err(|e| format!("Spotify Connect session failed: {e}"))?;

    let _ = spirc.activate();
    let task = tokio::spawn(spirc_task);
    tighten_credentials_perms();
    Ok(ActiveSpirc { spirc, task })
}

fn tighten_credentials_perms() {
    let p = credentials_dir().join("credentials.json");
    if p.is_file() {
        let _ = fs::set_permissions(&p, fs::Permissions::from_mode(0o600));
    }
}

fn build_librespot_cache(
    cred_dir: &Path,
    audio_dir: &Path,
    audio_cache_mb: u32,
) -> Result<Cache, String> {
    let (audio_loc, size_limit) = if audio_cache_mb == 0 {
        (None, None)
    } else {
        (
            Some(audio_dir.to_path_buf()),
            Some(u64::from(audio_cache_mb) * 1024 * 1024),
        )
    };
    Cache::new(Some(cred_dir.to_path_buf()), None, audio_loc, size_limit)
        .map_err(|e| format!("Failed to open local Spotify Connect cache: {e}"))
}

async fn connect_loop(
    initial_volume_pct: u8,
    mut audio_cache_mb: u32,
    tap: Arc<Mutex<PcmTapWriter>>,
    pcm_active: Arc<AtomicBool>,
    mut cmd_rx: tokio_mpsc::UnboundedReceiver<ConnectCmd>,
    ev_tx: Sender<ConnectEvent>,
) {
    let cred_dir = credentials_dir();
    let _ = fs::create_dir_all(&cred_dir);
    let _ = fs::set_permissions(&cred_dir, fs::Permissions::from_mode(0o700));
    let audio_dir = audio_cache_dir();

    let mut cache = match build_librespot_cache(&cred_dir, &audio_dir, audio_cache_mb) {
        Ok(c) => c,
        Err(e) => {
            let _ = ev_tx.send(ConnectEvent::Error(e));
            return;
        }
    };
    let _ = ev_tx.send(ConnectEvent::CacheStats(scan_audio_cache(&audio_dir)));

    let device_id = stable_device_id();
    let client_id = SessionConfig::default().client_id;
    let mut active: Option<ActiveSpirc> = None;

    // 1. Auto-start immediately if we already have cached streaming credentials.
    if let Some(creds) = cache.credentials() {
        let _ = ev_tx.send(ConnectEvent::Status(
            "Connecting This Device audio (Hayato Cassette)…".into(),
        ));
        match start_spirc(
            &device_id,
            initial_volume_pct,
            &cache,
            creds,
            Arc::clone(&tap),
            Arc::clone(&pcm_active),
        )
        .await
        {
            Ok(sp) => {
                active = Some(sp);
                let _ = ev_tx.send(ConnectEvent::Ready {
                    device_id: device_id.clone(),
                });
            }
            Err(e) => {
                let _ = ev_tx.send(ConnectEvent::Error(e));
                let _ = ev_tx.send(ConnectEvent::Unpaired);
            }
        }
    } else {
        let _ = ev_tx.send(ConnectEvent::Unpaired);
    }

    // 2. LAN Zeroconf (mDNS + a TCP listener on every interface) is opt-in: it
    //    starts only when this device already holds receiver credentials or the
    //    person picks This Device, and stops when they are cleared. Opening
    //    Cassette to browse the library advertises nothing on the network.
    let mut discovery = if advertise_on_launch(cache.credentials().is_some()) {
        launch_discovery(&device_id, &client_id)
    } else {
        None
    };

    loop {
        let wake = if let Some(disc) = discovery.as_mut() {
            tokio::select! {
                cmd = cmd_rx.recv() => Wake::Cmd(cmd),
                ev = disc.next() => match ev {
                    Some(creds) => Wake::Paired(creds),
                    None => Wake::DiscoveryEnded,
                },
            }
        } else {
            Wake::Cmd(cmd_rx.recv().await)
        };
        let cmd = match wake {
            Wake::Cmd(cmd) => cmd,
            Wake::DiscoveryEnded => {
                discovery = None;
                continue;
            }
            Wake::Paired(creds) => {
                if let Some(old) = active.take() {
                    old.stop();
                }
                cache.save_credentials(&creds);
                tighten_credentials_perms();
                match start_spirc(
                    &device_id,
                    initial_volume_pct,
                    &cache,
                    creds,
                    Arc::clone(&tap),
                    Arc::clone(&pcm_active),
                )
                .await
                {
                    Ok(sp) => {
                        active = Some(sp);
                        let _ = ev_tx.send(ConnectEvent::Ready {
                            device_id: device_id.clone(),
                        });
                        let _ = ev_tx.send(ConnectEvent::Status(
                            "This Device audio ready (Hayato Cassette)".into(),
                        ));
                    }
                    Err(e) => {
                        let _ = ev_tx.send(ConnectEvent::Error(e));
                    }
                }
                continue;
            }
        };
        match discovery_after(cmd.as_ref(), discovery.is_some()) {
            DiscoveryChange::Start => discovery = launch_discovery(&device_id, &client_id),
            DiscoveryChange::Stop => discovery = None,
            DiscoveryChange::Keep => {}
        }
        if !handle_cmd(
            cmd,
            &mut active,
            &device_id,
            &client_id,
            initial_volume_pct,
            &cred_dir,
            &audio_dir,
            &mut audio_cache_mb,
            &mut cache,
            &tap,
            &pcm_active,
            &ev_tx,
        )
        .await
        {
            break;
        }
    }

    if let Some(sp) = active.take() {
        sp.stop();
    }
}

/// What woke the receiver loop.
enum Wake {
    Cmd(Option<ConnectCmd>),
    Paired(Credentials),
    DiscoveryEnded,
}

#[derive(Debug, PartialEq, Eq)]
enum DiscoveryChange {
    Start,
    Stop,
    Keep,
}

/// The LAN advert starts at launch only for a device that was already enabled
/// as This Device (it holds receiver credentials).
fn advertise_on_launch(has_credentials: bool) -> bool {
    has_credentials
}

/// Picking This Device starts the LAN advert; clearing the credentials (log
/// out) stops it. Nothing else changes it.
fn discovery_after(cmd: Option<&ConnectCmd>, running: bool) -> DiscoveryChange {
    match cmd {
        Some(ConnectCmd::PairOAuth(_)) if !running => DiscoveryChange::Start,
        Some(ConnectCmd::ClearAndDisconnect) if running => DiscoveryChange::Stop,
        _ => DiscoveryChange::Keep,
    }
}

fn launch_discovery(device_id: &str, client_id: &str) -> Option<Discovery> {
    Discovery::builder(device_id.to_string(), client_id.to_string())
        .name(LOCAL_CONNECT_NAME)
        .device_type(DeviceType::Chromebook)
        .launch()
        .ok()
}

#[allow(clippy::too_many_arguments)]
async fn handle_cmd(
    cmd: Option<ConnectCmd>,
    active: &mut Option<ActiveSpirc>,
    device_id: &str,
    client_id: &str,
    initial_volume_pct: u8,
    cred_dir: &Path,
    audio_dir: &Path,
    audio_cache_mb: &mut u32,
    cache: &mut Cache,
    tap: &Arc<Mutex<PcmTapWriter>>,
    pcm_active: &Arc<AtomicBool>,
    ev_tx: &Sender<ConnectEvent>,
) -> bool {
    match cmd {
        None | Some(ConnectCmd::Shutdown) => return false,
        Some(ConnectCmd::ClearAndDisconnect) => {
            if let Some(sp) = active.take() {
                sp.stop();
            }
            let _ = fs::remove_file(credentials_dir().join("credentials.json"));
            let _ = ev_tx.send(ConnectEvent::Unpaired);
        }
        Some(ConnectCmd::SetAudioCacheMb(mb)) => {
            *audio_cache_mb = mb;
            match build_librespot_cache(cred_dir, audio_dir, mb) {
                Ok(new_cache) => {
                    *cache = new_cache;
                    if active.is_some()
                        && let Some(creds) = cache.credentials()
                    {
                        if let Some(old) = active.take() {
                            old.stop();
                        }
                        match start_spirc(
                            device_id,
                            initial_volume_pct,
                            cache,
                            creds,
                            Arc::clone(tap),
                            Arc::clone(pcm_active),
                        )
                        .await
                        {
                            Ok(sp) => {
                                *active = Some(sp);
                                let _ = ev_tx.send(ConnectEvent::Ready {
                                    device_id: device_id.to_string(),
                                });
                            }
                            Err(e) => {
                                let _ = ev_tx.send(ConnectEvent::Error(e));
                            }
                        }
                    }
                    let _ = ev_tx.send(ConnectEvent::CacheStats(scan_audio_cache(audio_dir)));
                    let _ = ev_tx.send(ConnectEvent::Status(format!(
                        "Song cache limit: {}",
                        format_cache_limit(mb)
                    )));
                }
                Err(e) => {
                    let _ = ev_tx.send(ConnectEvent::Error(e));
                }
            }
        }
        Some(ConnectCmd::ClearAudioCache) => {
            let freed = clear_audio_cache_dir(audio_dir);
            if let Ok(new_cache) = build_librespot_cache(cred_dir, audio_dir, *audio_cache_mb) {
                *cache = new_cache;
                if active.is_some()
                    && let Some(creds) = cache.credentials()
                {
                    if let Some(old) = active.take() {
                        old.stop();
                    }
                    match start_spirc(
                        device_id,
                        initial_volume_pct,
                        cache,
                        creds,
                        Arc::clone(tap),
                        Arc::clone(pcm_active),
                    )
                    .await
                    {
                        Ok(sp) => {
                            *active = Some(sp);
                            let _ = ev_tx.send(ConnectEvent::Ready {
                                device_id: device_id.to_string(),
                            });
                        }
                        Err(e) => {
                            let _ = ev_tx.send(ConnectEvent::Error(e));
                        }
                    }
                }
            }
            let _ = ev_tx.send(ConnectEvent::CacheStats(scan_audio_cache(audio_dir)));
            let _ = ev_tx.send(ConnectEvent::Status(format!(
                "Cleared song cache ({} tracks, {} freed)",
                freed.tracks,
                format_bytes(freed.bytes)
            )));
        }
        Some(ConnectCmd::Play) => {
            if let Some(sp) = active.as_ref() {
                let _ = sp.spirc.play();
            }
        }
        Some(ConnectCmd::Pause) => {
            if let Some(sp) = active.as_ref() {
                let _ = sp.spirc.pause();
            }
        }
        Some(ConnectCmd::Next) => {
            if let Some(sp) = active.as_ref() {
                let _ = sp.spirc.next();
            }
        }
        Some(ConnectCmd::Prev) => {
            if let Some(sp) = active.as_ref() {
                let _ = sp.spirc.prev();
            }
        }
        Some(ConnectCmd::SeekMs(ms)) => {
            if let Some(sp) = active.as_ref() {
                let _ = sp.spirc.set_position_ms(ms);
            }
        }
        Some(ConnectCmd::SetVolumePct(pct)) => {
            if let Some(sp) = active.as_ref() {
                let vol = ((u32::from(pct.min(100)) * u32::from(u16::MAX)) / 100) as u16;
                let _ = sp.spirc.set_volume(vol);
            }
        }
        Some(ConnectCmd::SetShuffle(on)) => {
            if let Some(sp) = active.as_ref() {
                let _ = sp.spirc.shuffle(on);
            }
        }
        Some(ConnectCmd::SetRepeat(mode)) => {
            if let Some(sp) = active.as_ref() {
                match mode {
                    RepeatMode::Off => {
                        let _ = sp.spirc.repeat(false);
                        let _ = sp.spirc.repeat_track(false);
                    }
                    RepeatMode::All => {
                        let _ = sp.spirc.repeat_track(false);
                        let _ = sp.spirc.repeat(true);
                    }
                    RepeatMode::One => {
                        let _ = sp.spirc.repeat(false);
                        let _ = sp.spirc.repeat_track(true);
                    }
                }
            }
        }
        Some(ConnectCmd::PairOAuth(cancel)) => {
            let _ = ev_tx.send(ConnectEvent::Status(
                "Opening browser to enable This Device audio…".into(),
            ));
            let cid = client_id.to_string();
            let cancel_bg = Arc::clone(&cancel);
            let res =
                tokio::task::spawn_blocking(move || run_streaming_pkce(&cid, &cancel_bg)).await;
            match res {
                Ok(Ok(access_token)) => {
                    if let Some(old) = active.take() {
                        old.stop();
                    }
                    let creds = Credentials::with_access_token(access_token);
                    match start_spirc(
                        device_id,
                        initial_volume_pct,
                        cache,
                        creds,
                        Arc::clone(tap),
                        Arc::clone(pcm_active),
                    )
                    .await
                    {
                        Ok(sp) => {
                            *active = Some(sp);
                            let _ = ev_tx.send(ConnectEvent::Ready {
                                device_id: device_id.to_string(),
                            });
                            let _ = ev_tx.send(ConnectEvent::Status(
                                "This Device audio enabled (Hayato Cassette)".into(),
                            ));
                        }
                        Err(e) => {
                            let _ = ev_tx.send(ConnectEvent::Error(e));
                        }
                    }
                }
                Ok(Err(e)) => {
                    if cancel.load(Ordering::Relaxed) {
                        let _ = ev_tx.send(ConnectEvent::Status(
                            "Cancelled This Device audio pairing".into(),
                        ));
                    } else {
                        let _ = ev_tx.send(ConnectEvent::Error(e));
                    }
                }
                Err(e) => {
                    let _ = ev_tx.send(ConnectEvent::Error(format!("OAuth task failed: {e}")));
                }
            }
        }
    }
    true
}

/// Silent browser PKCE flow requesting the `streaming` scope using librespot's
/// built-in Keymaster client ID (never writes to stdout, safe inside Ratatui TUI).
fn run_streaming_pkce(client_id: &str, cancel: &AtomicBool) -> Result<String, String> {
    let listener = TcpListener::bind("127.0.0.1:8898")
        .map_err(|e| format!("bind 127.0.0.1:8898 for local audio login: {e}"))?;
    let _ = listener.set_nonblocking(true);

    let (verifier, challenge) = generate_pkce();
    let state = random_state();
    let url = format!(
        "https://accounts.spotify.com/authorize?response_type=code&client_id={}&scope=streaming&redirect_uri={}&code_challenge_method=S256&code_challenge={}&state={}",
        url_encode_public(client_id),
        url_encode_public(STREAMING_REDIRECT_URI),
        url_encode_public(&challenge),
        url_encode_public(&state),
    );

    let _ = crate::spawn_reaped(
        Command::new("xdg-open")
            .arg(&url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
    );

    let code = wait_for_oauth_code(
        &listener,
        &state,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n<html><body style='background:#111;color:#eee;font-family:monospace;padding:2rem'><h2>Hayato Cassette This Device Audio Enabled!</h2><p>You can close this tab and return to Hayato Cassette.</p></body></html>",
        "Timed out waiting for This Device audio login (120s)",
        "Spotify rejected streaming login",
        cancel,
    )?;

    let form = format!(
        "grant_type=authorization_code&code={}&redirect_uri={}&client_id={}&code_verifier={}",
        url_encode_public(&code),
        url_encode_public(STREAMING_REDIRECT_URI),
        url_encode_public(client_id),
        url_encode_public(&verifier),
    );
    let body = curl_post_form_public("https://accounts.spotify.com/api/token", &form)
        .map_err(|e| format!("curl token exchange failed: {e}"))?;
    let v: Value = serde_json::from_str(&body).map_err(|e| format!("parse token JSON: {e}"))?;
    v["access_token"]
        .as_str()
        .map(String::from)
        .ok_or_else(|| format!("missing access_token: {body}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_device_id_is_deterministic_40_hex() {
        let a = stable_device_id();
        let b = stable_device_id();
        assert_eq!(a, b);
        assert_eq!(a.len(), 40);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn a_device_that_never_enabled_this_device_advertises_nothing() {
        assert!(!advertise_on_launch(false));
        assert!(advertise_on_launch(true));
    }

    #[test]
    fn only_picking_this_device_starts_the_lan_advert() {
        let pair = ConnectCmd::PairOAuth(Arc::new(AtomicBool::new(false)));
        let clear = ConnectCmd::ClearAndDisconnect;
        let play = ConnectCmd::Play;
        assert_eq!(discovery_after(Some(&pair), false), DiscoveryChange::Start);
        assert_eq!(discovery_after(Some(&pair), true), DiscoveryChange::Keep);
        assert_eq!(discovery_after(Some(&clear), true), DiscoveryChange::Stop);
        assert_eq!(discovery_after(Some(&clear), false), DiscoveryChange::Keep);
        assert_eq!(discovery_after(Some(&play), false), DiscoveryChange::Keep);
        assert_eq!(discovery_after(None, true), DiscoveryChange::Keep);
    }

    #[test]
    fn build_librespot_cache_respects_disabled_and_size_limit() {
        let dir = tempfile::tempdir().unwrap();
        let cred = dir.path().join("cred");
        let audio = dir.path().join("audio");

        // Disabled (0 MB) does not create audio cache directory.
        let off = build_librespot_cache(&cred, &audio, 0).unwrap();
        assert!(
            off.file_path(librespot_core::FileId::from([1u8; 20].as_slice()))
                .is_none()
        );
        assert!(!audio.exists());

        // Enabled (>0 MB) creates audio directory and enables file lookups.
        let on = build_librespot_cache(&cred, &audio, 512).unwrap();
        assert!(
            on.file_path(librespot_core::FileId::from([1u8; 20].as_slice()))
                .is_some()
        );
        assert!(audio.is_dir());
    }
}
