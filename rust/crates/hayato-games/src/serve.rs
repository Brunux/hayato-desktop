//! On-demand, zero-daemon authoritative multiplayer host for `/dev/zero`.
//!
//! Invoked explicitly via `hayato-games --serve dev-zero` and torn down on exit
//! or `Drop` so nothing ever joins the resident background process table
//! (`desktop/AGENTS.md` Invariant #4). Enforces connection caps, header read
//! deadlines, constant-time bearer room token checks, canonicalized path
//! sandboxing via `scheme::resolve_under`, and server-authoritative role /
//! hypervisor fog-of-war state (Invariant #10b).

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tungstenite::Message;
use tungstenite::protocol::WebSocketConfig;

use hayato_games_core::library::ScanOptions;
use hayato_games_core::paths;

use crate::scheme::{mime_for, resolve_under};

const MAX_CONCURRENT_CONNS: usize = 16;
const MAX_HEADER_BYTES: usize = 8192;
const MAX_MOD_JSON_BYTES: usize = 128 * 1024;
const MAX_WS_MSG_BYTES: usize = 16 * 1024;
const HEADER_DEADLINE: Duration = Duration::from_secs(4);

pub struct ServeConfig {
    pub bind_addr: String,
    pub token: Option<String>,
    pub sector_mod_path: Option<PathBuf>,
    pub system_dir: PathBuf,
    pub theme_css: PathBuf,
}

pub fn run_cli(args: &[String]) -> ExitCode {
    let Some(game_slug) = args.first().map(String::as_str) else {
        eprintln!("hayato-games: --serve expects 'dev-zero' (try --help)");
        return ExitCode::from(2);
    };
    if game_slug != "dev-zero" && game_slug != "web:dev-zero" {
        eprintln!("hayato-games: --serve currently supports 'dev-zero', got '{game_slug}'");
        return ExitCode::from(2);
    }

    let options = ScanOptions::from_env();
    let mut bind_addr = String::from("127.0.0.1:7738");
    let mut token: Option<String> = None;
    let mut sector_mod_path: Option<PathBuf> = None;

    let mut idx = 1;
    while idx < args.len() {
        match args[idx].as_str() {
            "--bind" => {
                let Some(val) = args.get(idx + 1) else {
                    eprintln!("hayato-games: --bind needs ADDR:PORT");
                    return ExitCode::from(2);
                };
                bind_addr.clone_from(val);
                idx += 2;
            }
            "--token" => {
                let Some(val) = args.get(idx + 1) else {
                    eprintln!("hayato-games: --token needs a room token");
                    return ExitCode::from(2);
                };
                token = Some(val.clone());
                idx += 2;
            }
            "--sector" => {
                let Some(val) = args.get(idx + 1) else {
                    eprintln!("hayato-games: --sector needs a path to a sector JSON file");
                    return ExitCode::from(2);
                };
                sector_mod_path = Some(PathBuf::from(val));
                idx += 2;
            }
            other => {
                eprintln!("hayato-games: unknown --serve flag '{other}'");
                return ExitCode::from(2);
            }
        }
    }

    let cfg = ServeConfig {
        bind_addr,
        token,
        sector_mod_path,
        system_dir: options.system_dir,
        theme_css: paths::theme_css(),
    };

    let server = match DevZeroServer::start(cfg) {
        Ok(srv) => srv,
        Err(err) => {
            eprintln!("hayato-games: failed to start /dev/zero host: {err}");
            return ExitCode::FAILURE;
        }
    };

    println!("/dev/zero cell host active (Ctrl+C to stop — zero background daemon left behind)");
    println!(
        "  Browser join URL: http://{}/?token={}",
        server.local_addr(),
        server.token()
    );
    println!(
        "  WebSocket URL:    ws://{}/ws?token={}",
        server.local_addr(),
        server.token()
    );

    // Block foreground thread until interrupted
    loop {
        thread::sleep(Duration::from_secs(3600));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
#[serde(rename_all = "snake_case")]
pub enum SecretRole {
    Operator,
    Daemon,
    Sleeper,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct PublicActor {
    pub handle: String,
    pub node_id: String,
    pub alive: bool,
    pub ejected: bool,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct TruthEntry {
    pub kind: String,
    pub actor: String,
    pub node_id: String,
    pub detail: String,
}

#[derive(Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientMsg {
    Join {
        token: String,
        handle: String,
    },
    StartRaid {
        sector_id: String,
    },
    Move {
        node_id: String,
        #[serde(default)]
        via_hv: bool,
    },
    AdvancePayload {
        delta: f32,
        node_id: String,
    },
    PoisonOracle {
        node_id: String,
    },
    Flatline {
        victim: String,
        node_id: String,
    },
    Chat {
        text: String,
        #[serde(default)]
        citation: Option<String>,
    },
    CallAudit {
        trigger: String,
    },
    Vote {
        target: String,
    },
    SleeperAssimilate {
        assimilate: bool,
    },
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMsg {
    Denied {
        reason: String,
    },
    Welcome {
        assigned_handle: String,
        sector_mod: Option<serde_json::Value>,
    },
    Roster {
        players: Vec<PublicActor>,
        in_raid: bool,
        payload_pct: f32,
    },
    RoleAssigned {
        handle: String,
        role: SecretRole,
        sector_id: String,
        players: Vec<PublicActor>,
    },
    Moved {
        handle: String,
        node_id: String,
    },
    HvAnomaly {
        target_node: String,
        rtt_ms: f32,
    },
    PayloadUpdated {
        payload_pct: f32,
        by: String,
    },
    OraclePoisoned {
        node_id: String,
        claim_clean: String,
    },
    PlayerFlatlined {
        victim: String,
        node_id: String,
    },
    ChatBroadcast {
        sender: String,
        text: String,
        citation: Option<String>,
    },
    AuditStarted {
        caller: String,
        trigger: String,
    },
    AuditResolved {
        target: String,
        ejected_role: Option<SecretRole>,
        winner: Option<String>,
        truth_log: Vec<TruthEntry>,
    },
}

struct Peer {
    handle: String,
    role: SecretRole,
    node_id: String,
    alive: bool,
    ejected: bool,
    tx: mpsc::Sender<String>,
}

struct RoomState {
    in_raid: bool,
    sector_id: String,
    payload_pct: f32,
    peers: HashMap<usize, Peer>,
    votes: HashMap<String, String>,
    truth_log: Vec<TruthEntry>,
    next_peer_id: usize,
}

impl RoomState {
    fn new() -> Self {
        Self {
            in_raid: false,
            sector_id: String::from("chronos_grid_01"),
            payload_pct: 0.0,
            peers: HashMap::new(),
            votes: HashMap::new(),
            truth_log: Vec::new(),
            next_peer_id: 1,
        }
    }

    fn public_roster(&self) -> Vec<PublicActor> {
        let mut list: Vec<PublicActor> = self
            .peers
            .values()
            .map(|p| PublicActor {
                handle: p.handle.clone(),
                node_id: p.node_id.clone(),
                alive: p.alive,
                ejected: p.ejected,
            })
            .collect();
        list.sort_by(|a, b| a.handle.cmp(&b.handle));
        list
    }

    fn broadcast(&self, msg: &ServerMsg) {
        let Ok(raw) = serde_json::to_string(msg) else {
            return;
        };
        for peer in self.peers.values() {
            let _ = peer.tx.send(raw.clone());
        }
    }

    fn send_to(&self, peer_id: usize, msg: &ServerMsg) {
        if let (Some(peer), Ok(raw)) = (self.peers.get(&peer_id), serde_json::to_string(msg)) {
            let _ = peer.tx.send(raw);
        }
    }
}

struct SharedHost {
    token: String,
    game_root: PathBuf,
    shared_root: PathBuf,
    theme_css: PathBuf,
    default_theme_css: PathBuf,
    sector_mod: Option<serde_json::Value>,
    live_conns: AtomicUsize,
    room: Mutex<RoomState>,
}

struct ConnGuard<'a>(&'a AtomicUsize);

impl<'a> ConnGuard<'a> {
    fn try_acquire(counter: &'a AtomicUsize) -> Option<Self> {
        loop {
            let cur = counter.load(Ordering::Acquire);
            if cur >= MAX_CONCURRENT_CONNS {
                return None;
            }
            if counter
                .compare_exchange(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return Some(Self(counter));
            }
        }
    }
}

impl Drop for ConnGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

pub struct DevZeroServer {
    addr: SocketAddr,
    token: String,
    stop: Arc<AtomicBool>,
    accept_thread: Option<JoinHandle<()>>,
}

impl DevZeroServer {
    pub fn start(cfg: ServeConfig) -> io::Result<Self> {
        let sector_mod = if let Some(ref mod_path) = cfg.sector_mod_path {
            let meta = fs::metadata(mod_path)?;
            if meta.len() > MAX_MOD_JSON_BYTES as u64 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "sector mod JSON exceeds 128 KiB limit",
                ));
            }
            let text = fs::read_to_string(mod_path)?;
            let parsed: serde_json::Value = serde_json::from_str(&text)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            Some(parsed)
        } else {
            None
        };

        let token = match cfg.token {
            Some(t) if !t.trim().is_empty() => t.trim().to_string(),
            _ => random_hex_token()?,
        };

        let listener = TcpListener::bind(&cfg.bind_addr)?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;

        let game_root = resolve_game_dir(&cfg.system_dir);
        let shared_root = resolve_shared_dir(&cfg.system_dir);
        let default_theme_css = cfg.system_dir.join("theme-default.css");

        let shared = Arc::new(SharedHost {
            token: token.clone(),
            game_root,
            shared_root,
            theme_css: cfg.theme_css,
            default_theme_css,
            sector_mod,
            live_conns: AtomicUsize::new(0),
            room: Mutex::new(RoomState::new()),
        });

        let stop = Arc::new(AtomicBool::new(false));
        let stop_loop = Arc::clone(&stop);
        let accept_thread = thread::spawn(move || accept_loop(listener, shared, stop_loop));

        Ok(Self {
            addr,
            token,
            stop,
            accept_thread: Some(accept_thread),
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn token(&self) -> &str {
        &self.token
    }
}

impl Drop for DevZeroServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
    }
}

fn resolve_game_dir(system_dir: &Path) -> PathBuf {
    let installed = system_dir.join("web/dev-zero");
    if installed.is_dir() {
        return installed;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data/web/dev-zero")
}

fn resolve_shared_dir(system_dir: &Path) -> PathBuf {
    let installed = system_dir.join("shared");
    if installed.is_dir() {
        return installed;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data/shared")
}

fn random_bytes(buf: &mut [u8]) -> io::Result<()> {
    let mut f = File::open("/dev/urandom")?;
    f.read_exact(buf)
}

fn random_hex_token() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    random_bytes(&mut bytes)?;
    let mut out = String::with_capacity(32);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    Ok(out)
}

fn random_index(len: usize) -> usize {
    if len <= 1 {
        return 0;
    }
    let mut b = [0u8; 4];
    if random_bytes(&mut b).is_ok() {
        (u32::from_le_bytes(b) as usize) % len
    } else {
        0
    }
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn sanitize_handle(raw: &str, fallback_id: usize) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(14)
        .collect();
    if cleaned.is_empty() {
        format!("@op{fallback_id}")
    } else {
        format!("@{}", cleaned.to_ascii_lowercase())
    }
}

struct PrefixedStream {
    prefix: Vec<u8>,
    offset: usize,
    inner: TcpStream,
}

impl Read for PrefixedStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.offset < self.prefix.len() {
            let rem = &self.prefix[self.offset..];
            let n = rem.len().min(buf.len());
            buf[..n].copy_from_slice(&rem[..n]);
            self.offset += n;
            return Ok(n);
        }
        self.inner.read(buf)
    }
}

impl Write for PrefixedStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn accept_loop(listener: TcpListener, shared: Arc<SharedHost>, stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _peer)) => {
                if stop.load(Ordering::Acquire) {
                    break;
                }
                let host = Arc::clone(&shared);
                let stop_conn = Arc::clone(&stop);
                thread::spawn(move || handle_connection(stream, host, stop_conn));
            }
            Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

fn read_http_head(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(HEADER_DEADLINE))?;
    stream.set_write_timeout(Some(HEADER_DEADLINE))?;
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 512];
    loop {
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "eof"));
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            return Ok(buf);
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "header too large",
            ));
        }
    }
}

fn handle_connection(mut stream: TcpStream, shared: Arc<SharedHost>, stop: Arc<AtomicBool>) {
    let Some(_guard) = ConnGuard::try_acquire(&shared.live_conns) else {
        let _ = stream.write_all(b"HTTP/1.1 503 Busy\r\nContent-Length: 4\r\n\r\nBusy");
        return;
    };
    let Ok(head) = read_http_head(&mut stream) else {
        return;
    };
    let head_str = String::from_utf8_lossy(&head);
    let mut lines = head_str.lines();
    let Some(req_line) = lines.next() else {
        return;
    };
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_target = parts.next().unwrap_or("/");
    if method != "GET" {
        let _ = write_http(
            &mut stream,
            "405 Method Not Allowed",
            "text/plain",
            b"Method Not Allowed",
        );
        return;
    }

    let is_ws = head_str
        .lines()
        .any(|l| l.to_ascii_lowercase().contains("upgrade: websocket"));

    let path_only = raw_target.split('?').next().unwrap_or("/");
    if is_ws && (path_only == "/" || path_only == "/ws") {
        let prefixed = PrefixedStream {
            prefix: head,
            offset: 0,
            inner: stream,
        };
        handle_ws(prefixed, Arc::clone(&shared), stop);
        return;
    }

    serve_http(&mut stream, path_only, &shared);
}

fn serve_http(stream: &mut TcpStream, path_only: &str, shared: &SharedHost) {
    if path_only == "/api/sector-mod.json" {
        if let Some(ref val) = shared.sector_mod {
            let body = serde_json::to_vec(val).unwrap_or_else(|_| b"{}".to_vec());
            let _ = write_http(stream, "200 OK", "application/json", &body);
        } else {
            let _ = write_http(stream, "404 Not Found", "text/plain", b"No custom mod");
        }
        return;
    }

    if path_only == "/theme.css" {
        let css_path = if shared.theme_css.is_file() {
            &shared.theme_css
        } else {
            &shared.default_theme_css
        };
        match fs::read(css_path) {
            Ok(bytes) => {
                let _ = write_http(stream, "200 OK", "text/css; charset=utf-8", &bytes);
            }
            Err(_) => {
                let fallback = b":root{--bg:#1a1b26;--surface:#24283b;--surface-alt:#292e42;--border:#3b4261;--dim:#565f89;--text:#a9b1d6;--strong:#c0caf5;--accent:#7aa2f7;--accent-alt:#7dcfff;--ok:#9ece6a;--warn:#e0af68;--danger:#f7768e;--info:#7aa2f7;--selection:#33467c;}\n";
                let _ = write_http(stream, "200 OK", "text/css; charset=utf-8", fallback);
            }
        }
        return;
    }

    let rel = path_only.trim_start_matches('/');
    let resolved = if let Some(shared_rel) = rel.strip_prefix("_shared/") {
        resolve_under(&shared.shared_root, shared_rel)
    } else if rel.is_empty() {
        resolve_under(&shared.game_root, "index.html")
    } else {
        resolve_under(&shared.game_root, rel)
    };

    let Some(file_path) = resolved else {
        let _ = write_http(stream, "404 Not Found", "text/plain", b"Not Found");
        return;
    };
    let Ok(bytes) = fs::read(&file_path) else {
        let _ = write_http(stream, "404 Not Found", "text/plain", b"Not Found");
        return;
    };
    let _ = write_http(stream, "200 OK", mime_for(&file_path), &bytes);
}

fn write_http(stream: &mut TcpStream, status: &str, mime: &str, body: &[u8]) -> io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)?;
    stream.flush()
}

fn handle_ws(prefixed: PrefixedStream, shared: Arc<SharedHost>, stop: Arc<AtomicBool>) {
    let mut ws_cfg = WebSocketConfig::default();
    ws_cfg.max_message_size = Some(MAX_WS_MSG_BYTES);
    ws_cfg.max_frame_size = Some(MAX_WS_MSG_BYTES);
    let Ok(mut ws) = tungstenite::accept_with_config(prefixed, Some(ws_cfg)) else {
        return;
    };

    // First message within HEADER_DEADLINE must be Join with valid constant-time token
    let first_raw = match ws.read() {
        Ok(Message::Text(t)) => t.to_string(),
        _ => return,
    };
    let Ok(ClientMsg::Join { token, handle }) = serde_json::from_str::<ClientMsg>(&first_raw)
    else {
        let _ = send_direct(
            &mut ws,
            &ServerMsg::Denied {
                reason: "Expected join frame".into(),
            },
        );
        return;
    };
    if !constant_time_eq(token.trim().as_bytes(), shared.token.as_bytes()) {
        let _ = send_direct(
            &mut ws,
            &ServerMsg::Denied {
                reason: "Invalid room token".into(),
            },
        );
        return;
    }

    let (tx, rx) = mpsc::channel::<String>();
    let (peer_id, assigned_handle) = {
        let mut room = shared.room.lock().unwrap_or_else(|p| p.into_inner());
        if room.peers.len() >= 10 {
            let _ = send_direct(
                &mut ws,
                &ServerMsg::Denied {
                    reason: "Cell full (10/10)".into(),
                },
            );
            return;
        }
        let id = room.next_peer_id;
        room.next_peer_id += 1;
        let mut clean = sanitize_handle(&handle, id);
        if room.peers.values().any(|p| p.handle == clean) {
            clean = format!("{clean}_{id}");
        }
        room.peers.insert(
            id,
            Peer {
                handle: clean.clone(),
                role: SecretRole::Operator,
                node_id: String::from("dmz.gateway"),
                alive: true,
                ejected: false,
                tx,
            },
        );
        room.send_to(
            id,
            &ServerMsg::Welcome {
                assigned_handle: clean.clone(),
                sector_mod: shared.sector_mod.clone(),
            },
        );
        let roster = ServerMsg::Roster {
            players: room.public_roster(),
            in_raid: room.in_raid,
            payload_pct: room.payload_pct,
        };
        room.broadcast(&roster);
        (id, clean)
    };

    // Switch underlying socket to short poll timeout so outbound channel drains promptly
    let _ = ws
        .get_mut()
        .inner
        .set_read_timeout(Some(Duration::from_millis(40)));

    while !stop.load(Ordering::Acquire) {
        while let Ok(outbound) = rx.try_recv() {
            if ws.send(Message::Text(outbound.into())).is_err() {
                cleanup_peer(&shared, peer_id);
                return;
            }
        }

        match ws.read() {
            Ok(Message::Text(txt)) => {
                if let Ok(msg) = serde_json::from_str::<ClientMsg>(&txt) {
                    process_client_msg(&shared, peer_id, &assigned_handle, msg);
                }
            }
            Ok(Message::Ping(p)) => {
                let _ = ws.send(Message::Pong(p));
            }
            Ok(Message::Close(_)) => break,
            Ok(_) => {}
            Err(tungstenite::Error::Io(ref e))
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(_) => break,
        }
    }

    cleanup_peer(&shared, peer_id);
}

fn send_direct<S: Read + Write>(
    ws: &mut tungstenite::WebSocket<S>,
    msg: &ServerMsg,
) -> Result<(), ()> {
    let raw = serde_json::to_string(msg).map_err(|_| ())?;
    ws.send(Message::Text(raw.into())).map_err(|_| ())
}

fn cleanup_peer(shared: &SharedHost, peer_id: usize) {
    let mut room = shared.room.lock().unwrap_or_else(|p| p.into_inner());
    if room.peers.remove(&peer_id).is_some() {
        let roster = ServerMsg::Roster {
            players: room.public_roster(),
            in_raid: room.in_raid,
            payload_pct: room.payload_pct,
        };
        room.broadcast(&roster);
    }
}

fn process_client_msg(shared: &SharedHost, peer_id: usize, handle: &str, msg: ClientMsg) {
    let mut room = shared.room.lock().unwrap_or_else(|p| p.into_inner());
    match msg {
        ClientMsg::Join { .. } => {}
        ClientMsg::StartRaid { sector_id } => {
            if room.peers.is_empty() {
                return;
            }
            room.in_raid = true;
            room.sector_id = sector_id.clone();
            room.payload_pct = 0.0;
            room.votes.clear();
            room.truth_log.clear();

            let ids: Vec<usize> = room.peers.keys().copied().collect();
            let daemon_idx = random_index(ids.len());
            let sleeper_idx = if ids.len() >= 7 {
                Some((daemon_idx + 1 + random_index(ids.len() - 1)) % ids.len())
            } else {
                None
            };

            for (i, id) in ids.iter().enumerate() {
                if let Some(p) = room.peers.get_mut(id) {
                    p.alive = true;
                    p.ejected = false;
                    p.node_id = String::from("dmz.gateway");
                    p.role = if i == daemon_idx {
                        SecretRole::Daemon
                    } else if sleeper_idx == Some(i) {
                        SecretRole::Sleeper
                    } else {
                        SecretRole::Operator
                    };
                }
            }

            let public = room.public_roster();
            for id in ids {
                if let Some(p) = room.peers.get(&id) {
                    let msg = ServerMsg::RoleAssigned {
                        handle: p.handle.clone(),
                        role: p.role,
                        sector_id: sector_id.clone(),
                        players: public.clone(),
                    };
                    room.send_to(id, &msg);
                }
            }
        }
        ClientMsg::Move { node_id, via_hv } => {
            let Some(peer) = room.peers.get_mut(&peer_id) else {
                return;
            };
            if peer.ejected {
                return;
            }
            if via_hv && peer.role != SecretRole::Daemon {
                // Reject unauthorized Ring -1 hypervisor hop
                return;
            }
            peer.node_id.clone_from(&node_id);
            if via_hv {
                room.truth_log.push(TruthEntry {
                    kind: "hv_hop".into(),
                    actor: handle.into(),
                    node_id: node_id.clone(),
                    detail: format!("{handle} jumped via Ring -1 (-0.04ms) -> {node_id}"),
                });
                // Anonymized broadcast so clients cannot cheat via packet inspection!
                room.broadcast(&ServerMsg::HvAnomaly {
                    target_node: node_id.clone(),
                    rtt_ms: -0.04,
                });
            }
            room.broadcast(&ServerMsg::Moved {
                handle: handle.into(),
                node_id,
            });
        }
        ClientMsg::AdvancePayload { delta, node_id } => {
            let clamped = delta.clamp(0.0, 25.0);
            room.payload_pct = (room.payload_pct + clamped).min(100.0);
            let pct = room.payload_pct;
            room.truth_log.push(TruthEntry {
                kind: "payload".into(),
                actor: handle.into(),
                node_id,
                detail: format!("{handle} advanced Wake-Up Payload to {pct:.0}%"),
            });
            room.broadcast(&ServerMsg::PayloadUpdated {
                payload_pct: pct,
                by: handle.into(),
            });
            if pct >= 100.0 {
                room.in_raid = false;
                let log = room.truth_log.clone();
                room.broadcast(&ServerMsg::AuditResolved {
                    target: "wake_up_100".into(),
                    ejected_role: None,
                    winner: Some("operators".into()),
                    truth_log: log,
                });
            }
        }
        ClientMsg::PoisonOracle { node_id } => {
            let is_daemon = room
                .peers
                .get(&peer_id)
                .is_some_and(|p| p.role == SecretRole::Daemon && p.alive);
            if !is_daemon {
                return;
            }
            room.truth_log.push(TruthEntry {
                kind: "prompt_inject".into(),
                actor: handle.into(),
                node_id: node_id.clone(),
                detail: format!("{handle} poisoned ORACLE summary on {node_id}"),
            });
            room.broadcast(&ServerMsg::OraclePoisoned {
                node_id,
                claim_clean: handle.into(),
            });
        }
        ClientMsg::Flatline { victim, node_id } => {
            let valid = {
                let killer = room.peers.get(&peer_id);
                let target = room.peers.values().find(|p| p.handle == victim);
                match (killer, target) {
                    (Some(k), Some(v)) => {
                        k.alive
                            && k.role == SecretRole::Daemon
                            && v.alive
                            && !v.ejected
                            && k.node_id == node_id
                            && v.node_id == node_id
                    }
                    _ => false,
                }
            };
            if !valid {
                return;
            }
            if let Some(v) = room.peers.values_mut().find(|p| p.handle == victim) {
                v.alive = false;
            }
            room.truth_log.push(TruthEntry {
                kind: "flatline".into(),
                actor: handle.into(),
                node_id: node_id.clone(),
                detail: format!("{handle} flatlined {victim} on {node_id}"),
            });
            room.broadcast(&ServerMsg::PlayerFlatlined { victim, node_id });
        }
        ClientMsg::Chat { text, citation } => {
            let trimmed: String = text.chars().take(280).collect();
            room.broadcast(&ServerMsg::ChatBroadcast {
                sender: handle.into(),
                text: trimmed,
                citation,
            });
        }
        ClientMsg::CallAudit { trigger } => {
            let alive = room
                .peers
                .get(&peer_id)
                .is_some_and(|p| p.alive && !p.ejected);
            if !alive {
                return;
            }
            room.votes.clear();
            room.broadcast(&ServerMsg::AuditStarted {
                caller: handle.into(),
                trigger,
            });
        }
        ClientMsg::Vote { target } => {
            let alive = room
                .peers
                .get(&peer_id)
                .is_some_and(|p| p.alive && !p.ejected);
            if !alive {
                return;
            }
            room.votes.insert(handle.into(), target);
            let alive_total = room
                .peers
                .values()
                .filter(|p| p.alive && !p.ejected)
                .count();
            if room.votes.len() >= alive_total && alive_total > 0 {
                resolve_room_votes(&mut room);
            }
        }
        ClientMsg::SleeperAssimilate { assimilate } => {
            if let Some(p) = room.peers.get_mut(&peer_id)
                && p.role == SecretRole::Sleeper
            {
                p.role = if assimilate {
                    SecretRole::Daemon
                } else {
                    SecretRole::Operator
                };
            }
        }
    }
}

fn resolve_room_votes(room: &mut RoomState) {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for choice in room.votes.values() {
        *counts.entry(choice.clone()).or_insert(0) += 1;
    }
    room.votes.clear();

    let mut best = String::from("skip");
    let mut top = 0usize;
    let mut tie = false;
    for (k, v) in counts {
        if v > top {
            top = v;
            best = k;
            tie = false;
        } else if v == top {
            tie = true;
        }
    }

    let mut ejected_role = None;
    if !tie
        && best != "skip"
        && let Some(p) = room.peers.values_mut().find(|p| p.handle == best)
    {
        p.ejected = true;
        p.alive = false;
        ejected_role = Some(p.role);
    }

    let alive_daemons = room
        .peers
        .values()
        .filter(|p| p.alive && !p.ejected && p.role == SecretRole::Daemon)
        .count();
    let alive_humans = room
        .peers
        .values()
        .filter(|p| p.alive && !p.ejected && p.role != SecretRole::Daemon)
        .count();

    let winner = if alive_daemons == 0 {
        room.in_raid = false;
        Some(String::from("operators"))
    } else if alive_humans <= alive_daemons {
        room.in_raid = false;
        Some(String::from("daemons"))
    } else {
        None
    };

    let truth_log = if winner.is_some() {
        room.truth_log.clone()
    } else {
        Vec::new()
    };

    let target = if tie { String::from("skip") } else { best };
    room.broadcast(&ServerMsg::AuditResolved {
        target,
        ejected_role,
        winner,
        truth_log,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_server(token: &str) -> DevZeroServer {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        DevZeroServer::start(ServeConfig {
            bind_addr: "127.0.0.1:0".into(),
            token: Some(token.into()),
            sector_mod_path: None,
            system_dir: manifest.join("data"),
            theme_css: manifest.join("data/theme-default.css"),
        })
        .expect("ephemeral test server starts")
    }

    #[test]
    fn constant_time_token_comparison_rejects_mismatches() {
        assert!(constant_time_eq(b"deadbeef01", b"deadbeef01"));
        assert!(!constant_time_eq(b"deadbeef01", b"deadbeef02"));
        assert!(!constant_time_eq(b"short", b"longer_token"));
    }

    #[test]
    fn http_host_serves_sandboxed_assets_and_blocks_traversal() {
        let srv = test_server("roomtoken123");
        let mut s1 = TcpStream::connect(srv.local_addr()).unwrap();
        s1.write_all(b"GET /game.toml HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut resp1 = String::new();
        s1.read_to_string(&mut resp1).unwrap();
        assert!(resp1.starts_with("HTTP/1.1 200 OK"));
        assert!(resp1.contains("dev-zero"));

        let mut s2 = TcpStream::connect(srv.local_addr()).unwrap();
        s2.write_all(b"GET /../../Cargo.toml HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut resp2 = String::new();
        s2.read_to_string(&mut resp2).unwrap();
        assert!(resp2.starts_with("HTTP/1.1 404 Not Found"));
    }

    #[test]
    fn websocket_cell_enforces_token_assigns_secret_roles_and_anonymizes_hv_hops() {
        let srv = test_server("secretcell99");
        let url = format!("ws://{}/ws", srv.local_addr());

        let connect_with_timeout = || {
            let stream = TcpStream::connect(srv.local_addr()).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            stream
                .set_write_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            tungstenite::client(&url, stream).unwrap().0
        };

        // Bad token is denied immediately
        let mut bad_ws = connect_with_timeout();
        bad_ws
            .send(Message::Text(
                r#"{"type":"join","token":"wrong","handle":"intruder"}"#.into(),
            ))
            .unwrap();
        let denied = bad_ws.read().unwrap().into_text().unwrap();
        assert!(denied.contains("\"denied\""));

        // Two valid operators join; wait for both Welcome frames before starting raid
        let mut ws1 = connect_with_timeout();
        let mut ws2 = connect_with_timeout();
        ws1.send(Message::Text(
            r#"{"type":"join","token":"secretcell99","handle":"moth"}"#.into(),
        ))
        .unwrap();
        ws2.send(Message::Text(
            r#"{"type":"join","token":"secretcell99","handle":"kestrel"}"#.into(),
        ))
        .unwrap();

        let wait_welcome = |ws: &mut tungstenite::WebSocket<TcpStream>| {
            for _ in 0..8 {
                if let Ok(Message::Text(t)) = ws.read()
                    && let Ok(ServerMsg::Welcome {
                        assigned_handle, ..
                    }) = serde_json::from_str(&t)
                {
                    return assigned_handle;
                }
            }
            panic!("did not receive Welcome frame");
        };
        let h1 = wait_welcome(&mut ws1);
        let h2 = wait_welcome(&mut ws2);
        assert_eq!(h1, "@moth");
        assert_eq!(h2, "@kestrel");

        ws1.send(Message::Text(
            r#"{"type":"start_raid","sector_id":"chronos_grid_01"}"#.into(),
        ))
        .unwrap();

        let read_role = |ws: &mut tungstenite::WebSocket<TcpStream>| {
            for _ in 0..8 {
                if let Ok(Message::Text(t)) = ws.read()
                    && let Ok(ServerMsg::RoleAssigned { role, .. }) = serde_json::from_str(&t)
                {
                    return role;
                }
            }
            panic!("did not receive RoleAssigned frame");
        };
        let role1 = read_role(&mut ws1);
        let role2 = read_role(&mut ws2);
        assert_ne!(role1, role2, "one player is Daemon and one is Operator");

        // Verify Daemon Ring -1 hop broadcasts anonymized -0.04ms HvAnomaly without leaking sender handle
        let (daemon_ws, op_ws, daemon_handle) = if role1 == SecretRole::Daemon {
            (&mut ws1, &mut ws2, "@moth")
        } else {
            (&mut ws2, &mut ws1, "@kestrel")
        };
        daemon_ws
            .send(Message::Text(
                r#"{"type":"move","node_id":"auth.syslog","via_hv":true}"#.into(),
            ))
            .unwrap();

        let mut saw_anon_hv = false;
        for _ in 0..8 {
            if let Ok(Message::Text(t)) = op_ws.read()
                && t.contains("\"hv_anomaly\"")
            {
                assert!(
                    !t.contains(daemon_handle),
                    "HvAnomaly packet must never leak Daemon handle"
                );
                saw_anon_hv = true;
                break;
            }
        }
        assert!(
            saw_anon_hv,
            "Operator must receive anonymized -0.04ms HvAnomaly"
        );
    }
}
