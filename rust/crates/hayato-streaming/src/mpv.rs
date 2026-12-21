//! Managed local `mpv` playback backend over a private `0600` JSON IPC socket.
//!
//! Spawns `mpv` with `--no-terminal`, `--sub-auto=no`, `--force-window=immediate`,
//! `--keep-open=no`, and `--wayland-app-id=hayato-mpv`. Runtime files (the IPC
//! socket and ephemeral subtitle SRTs) live inside a `0700` per-session directory
//! removed on stop or `Drop`.

use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::media;
use crate::session::TransportSnapshot;

pub const MPV_APP_ID: &str = "hayato-mpv";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const QUIT_WAIT: Duration = Duration::from_millis(500);
const READ_LINE_LIMIT: usize = 64 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MpvState {
    pub paused: bool,
    pub position_secs: Option<f64>,
    pub duration_secs: Option<f64>,
    pub sub_delay_secs: f64,
    pub eof: bool,
    pub closed: bool,
    pub error: Option<String>,
}

impl MpvState {
    pub fn to_snapshot(&self) -> TransportSnapshot {
        let state = if self.closed || self.eof {
            "STOPPED"
        } else if self.paused {
            "PAUSED_PLAYBACK"
        } else {
            "PLAYING"
        };
        TransportSnapshot {
            state: state.to_string(),
            status: "OK".to_string(),
            position_secs: self.position_secs.map(|s| s.max(0.0) as u64),
            duration_secs: self.duration_secs.filter(|d| *d > 0.0).map(|d| d as u64),
            // Local volume is left untouched for the user to adjust on the device.
            volume: None,
            muted: None,
        }
    }
}

pub fn mpv_available() -> bool {
    media::command_available("mpv")
}

/// Build the exact `mpv` argv (exported for unit tests).
pub fn build_mpv_args(target: &str, title: &str, socket_path: &Path) -> Vec<String> {
    vec![
        "--no-terminal".to_string(),
        "--force-window=immediate".to_string(),
        "--keep-open=no".to_string(),
        "--sub-auto=no".to_string(),
        format!("--wayland-app-id={MPV_APP_ID}"),
        format!("--title=Hayato — {title}"),
        format!("--input-ipc-server={}", socket_path.display()),
        "--".to_string(),
        target.to_string(),
    ]
}

/// Create a private `0700` per-session directory under `$XDG_RUNTIME_DIR`
/// (falling back to `/tmp/hayato-streaming-<uid>`).
pub fn create_runtime_dir() -> Result<PathBuf, String> {
    let base = if let Some(xdg) = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        PathBuf::from(xdg).join("hayato-streaming")
    } else {
        let uid = unsafe { libc::geteuid() };
        PathBuf::from(format!("/tmp/hayato-streaming-{uid}"))
    };
    if !base.exists() {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&base)
            .map_err(|e| format!("create mpv runtime parent {}: {e}", base.display()))?;
    }
    let _ = fs::set_permissions(&base, fs::Permissions::from_mode(0o700));
    let id = random_hex(8)?;
    let pid = std::process::id();
    let dir = base.join(format!("mpv-{pid}-{id}"));
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .map_err(|e| format!("create mpv runtime dir {}: {e}", dir.display()))?;
    Ok(dir)
}

fn random_hex(bytes: usize) -> Result<String, String> {
    use std::io::Read;
    let mut buf = vec![0u8; bytes];
    let mut file = fs::File::open("/dev/urandom").map_err(|e| format!("open /dev/urandom: {e}"))?;
    file.read_exact(&mut buf)
        .map_err(|e| format!("read /dev/urandom: {e}"))?;
    let mut out = String::with_capacity(bytes * 2);
    for b in buf {
        out.push_str(&format!("{b:02x}"));
    }
    Ok(out)
}

fn verify_private_socket(path: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("stat mpv socket {}: {e}", path.display()))?;
    if meta.file_type().is_symlink() {
        return Err("refusing symlinked mpv IPC socket".into());
    }
    let uid = unsafe { libc::geteuid() };
    use std::os::unix::fs::MetadataExt;
    if meta.uid() != uid {
        return Err("refusing mpv IPC socket owned by another user".into());
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("chmod mpv socket: {e}"))?;
    Ok(())
}

pub struct MpvClient {
    child: Option<Child>,
    runtime_dir: PathBuf,
    socket_path: PathBuf,
    stream: Option<UnixStream>,
    reader: Option<BufReader<UnixStream>>,
    next_id: AtomicU64,
    active_sub_id: Option<i64>,
    active_sub_path: Option<PathBuf>,
    sub_gen: u64,
    state: MpvState,
    stopped: bool,
}

impl MpvClient {
    pub fn spawn(target: &str, title: &str, cancelled: &dyn Fn() -> bool) -> Result<Self, String> {
        if !mpv_available() {
            return Err("mpv not found — install mpv".into());
        }
        let runtime_dir = create_runtime_dir()?;
        let socket_path = runtime_dir.join("mpv.sock");
        let args = build_mpv_args(target, title, &socket_path);
        let child = match Command::new("mpv")
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(err) => {
                let _ = fs::remove_dir_all(&runtime_dir);
                return Err(format!("could not start mpv: {err}"));
            }
        };

        let mut client = Self {
            child: Some(child),
            runtime_dir,
            socket_path,
            stream: None,
            reader: None,
            next_id: AtomicU64::new(1),
            active_sub_id: None,
            active_sub_path: None,
            sub_gen: 0,
            state: MpvState::default(),
            stopped: false,
        };

        let started = Instant::now();
        loop {
            if cancelled() {
                client.stop();
                return Err("cancelled while starting mpv".into());
            }
            if let Some(child) = client.child.as_mut()
                && let Ok(Some(status)) = child.try_wait()
            {
                client.child = None;
                let _ = fs::remove_dir_all(&client.runtime_dir);
                client.stopped = true;
                return Err(format!("mpv exited immediately ({status})"));
            }
            if client.socket_path.exists() {
                verify_private_socket(&client.socket_path)?;
                match UnixStream::connect(&client.socket_path) {
                    Ok(stream) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                        let reader_stream = stream
                            .try_clone()
                            .map_err(|e| format!("clone mpv socket: {e}"))?;
                        client.stream = Some(stream);
                        client.reader = Some(BufReader::new(reader_stream));
                        break;
                    }
                    Err(_) => {
                        thread::sleep(Duration::from_millis(30));
                    }
                }
            }
            if started.elapsed() >= CONNECT_TIMEOUT {
                client.stop();
                return Err("mpv IPC socket did not appear in time".into());
            }
            thread::sleep(Duration::from_millis(30));
        }

        // Subscribe to bidirectional property updates so controls in the mpv
        // window and inside Hayato stay synchronized.
        for (id, prop) in [
            (1u64, "time-pos"),
            (2, "duration"),
            (3, "pause"),
            (4, "sub-delay"),
            (5, "eof-reached"),
        ] {
            let _ = client.send_raw(&json!({
                "command": ["observe_property", id, prop],
                "request_id": client.alloc_id(),
            }));
        }
        Ok(client)
    }

    fn alloc_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    pub fn state(&self) -> &MpvState {
        &self.state
    }

    pub fn is_closed(&self) -> bool {
        self.state.closed || self.state.eof
    }

    pub fn snapshot(&mut self) -> TransportSnapshot {
        self.poll_events();
        self.state.to_snapshot()
    }

    fn send_raw(&mut self, value: &Value) -> Result<(), String> {
        let Some(stream) = self.stream.as_mut() else {
            return Err("mpv IPC socket is closed".into());
        };
        let mut line = value.to_string();
        line.push('\n');
        stream
            .write_all(line.as_bytes())
            .map_err(|e| format!("write mpv IPC: {e}"))?;
        stream.flush().map_err(|e| format!("flush mpv IPC: {e}"))?;
        Ok(())
    }

    pub fn send_command(&mut self, command: Value) -> Result<Value, String> {
        let req_id = self.alloc_id();
        self.send_raw(&json!({
            "command": command,
            "request_id": req_id,
        }))?;
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut buf = Vec::with_capacity(256);
        while Instant::now() < deadline {
            let line = match self.read_next_line(&mut buf) {
                Ok(Some(line)) => line,
                Ok(None) => continue,
                Err(err) => {
                    self.state.closed = true;
                    return Err(err);
                }
            };
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if msg.get("event").is_some() {
                self.apply_event(&msg);
                continue;
            }
            if msg.get("request_id").and_then(|v| v.as_u64()) == Some(req_id) {
                let status = msg.get("error").and_then(|v| v.as_str()).unwrap_or("");
                if status == "success" {
                    return Ok(msg.get("data").cloned().unwrap_or(Value::Null));
                }
                return Err(format!("mpv error: {status}"));
            }
        }
        Err("mpv IPC reply timed out".into())
    }

    fn read_next_line(&mut self, buf: &mut Vec<u8>) -> Result<Option<String>, String> {
        let Some(reader) = self.reader.as_mut() else {
            return Err("mpv closed".into());
        };
        buf.clear();
        match reader.read_until(b'\n', buf) {
            Ok(0) => {
                self.state.closed = true;
                Ok(None)
            }
            Ok(_) => {
                if buf.len() > READ_LINE_LIMIT {
                    buf.truncate(READ_LINE_LIMIT);
                }
                let text = String::from_utf8_lossy(buf).trim().to_string();
                if text.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(text))
                }
            }
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                Ok(None)
            }
            Err(err) => Err(format!("read mpv IPC: {err}")),
        }
    }

    /// Drain any pending `property-change` / `shutdown` / `end-file` events and
    /// check whether the `mpv` child has exited.
    pub fn poll_events(&mut self) {
        if let Some(child) = self.child.as_mut()
            && let Ok(Some(_)) = child.try_wait()
        {
            self.child = None;
            self.state.closed = true;
        }
        if self.reader.is_none() || self.state.closed {
            return;
        }
        let mut buf = Vec::with_capacity(256);
        for _ in 0..64 {
            match self.read_next_line(&mut buf) {
                Ok(Some(line)) => {
                    if let Ok(msg) = serde_json::from_str::<Value>(&line) {
                        self.apply_event(&msg);
                    }
                }
                Ok(None) => break,
                Err(_) => {
                    self.state.closed = true;
                    break;
                }
            }
        }
    }

    fn apply_event(&mut self, msg: &Value) {
        apply_mpv_event(&mut self.state, msg);
    }

    pub fn set_pause(&mut self, paused: bool) -> Result<(), String> {
        self.send_command(json!(["set_property", "pause", paused]))?;
        self.state.paused = paused;
        Ok(())
    }

    pub fn seek(&mut self, seconds: i64, relative: bool) -> Result<(), String> {
        let mode = if relative { "relative" } else { "absolute" };
        self.send_command(json!(["seek", seconds, mode]))?;
        Ok(())
    }

    /// Live subtitle hot-reload: writes `srt_utf8` to a `0600` temp file in the
    /// private runtime dir, adds & selects it in `mpv`, and removes the prior
    /// Hayato-managed track without restarting video playback.
    pub fn apply_subtitle(&mut self, srt_utf8: Option<String>) -> Result<(), String> {
        let prev_id = self.active_sub_id.take();
        let prev_path = self.active_sub_path.take();

        match srt_utf8 {
            Some(text) => {
                self.sub_gen = self.sub_gen.wrapping_add(1);
                let path = self.runtime_dir.join(format!("sub-{}.srt", self.sub_gen));
                {
                    let mut file = OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .mode(0o600)
                        .open(&path)
                        .map_err(|e| format!("create mpv subtitle file: {e}"))?;
                    file.write_all(text.as_bytes())
                        .map_err(|e| format!("write mpv subtitle file: {e}"))?;
                }
                let path_str = path.display().to_string();
                if let Err(err) = self.send_command(json!(["sub-add", path_str, "select"])) {
                    let _ = fs::remove_file(&path);
                    self.active_sub_id = prev_id;
                    self.active_sub_path = prev_path;
                    return Err(err);
                }
                if let Some(old_id) = prev_id {
                    let _ = self.send_command(json!(["sub-remove", old_id]));
                }
                if let Some(old_path) = prev_path {
                    let _ = fs::remove_file(old_path);
                }
                let new_sid = self
                    .send_command(json!(["get_property", "sid"]))
                    .ok()
                    .and_then(|v| v.as_i64());
                self.active_sub_id = new_sid;
                self.active_sub_path = Some(path);
                Ok(())
            }
            None => {
                if let Some(old_id) = prev_id {
                    let _ = self.send_command(json!(["sub-remove", old_id]));
                }
                let _ = self.send_command(json!(["set_property", "sid", "no"]));
                if let Some(old_path) = prev_path {
                    let _ = fs::remove_file(old_path);
                }
                Ok(())
            }
        }
    }

    pub fn set_sub_delay_ms(&mut self, offset_ms: i64) -> Result<(), String> {
        let secs = (offset_ms as f64) / 1000.0;
        self.send_command(json!(["set_property", "sub-delay", secs]))?;
        self.state.sub_delay_secs = secs;
        Ok(())
    }

    /// Idempotent teardown: polite IPC `quit`, up to 500 ms wait, kill+reap if
    /// still alive, then remove the `0700` runtime directory and socket.
    pub fn stop(&mut self) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        self.state.closed = true;
        if self.stream.is_some() {
            let _ = self.send_raw(&json!({
                "command": ["quit"],
                "request_id": self.alloc_id(),
            }));
        }
        self.reader = None;
        self.stream = None;
        if let Some(mut child) = self.child.take() {
            let started = Instant::now();
            let mut exited = false;
            while started.elapsed() < QUIT_WAIT {
                if let Ok(Some(_)) = child.try_wait() {
                    exited = true;
                    break;
                }
                thread::sleep(Duration::from_millis(25));
            }
            if !exited {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        let _ = fs::remove_file(&self.socket_path);
        let _ = fs::remove_dir_all(&self.runtime_dir);
    }
}

impl Drop for MpvClient {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn apply_mpv_event(state: &mut MpvState, msg: &Value) {
    let event = msg.get("event").and_then(|v| v.as_str()).unwrap_or("");
    match event {
        "property-change" => {
            let name = msg.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let data = msg.get("data");
            match name {
                "time-pos" => {
                    if let Some(v) = data.and_then(|d| d.as_f64()) {
                        state.position_secs = Some(v);
                    }
                }
                "duration" => {
                    if let Some(v) = data.and_then(|d| d.as_f64()) {
                        state.duration_secs = Some(v);
                    }
                }
                "pause" => {
                    if let Some(v) = data.and_then(|d| d.as_bool()) {
                        state.paused = v;
                    }
                }
                "sub-delay" => {
                    if let Some(v) = data.and_then(|d| d.as_f64()) {
                        state.sub_delay_secs = v;
                    }
                }
                "eof-reached" if data.and_then(|d| d.as_bool()) == Some(true) => {
                    state.eof = true;
                }
                _ => {}
            }
        }
        "end-file" => {
            let reason = msg.get("reason").and_then(|v| v.as_str()).unwrap_or("");
            if reason == "eof" || reason == "quit" || reason == "stop" {
                state.eof = true;
            } else if reason == "error" {
                let detail = msg
                    .get("file_error")
                    .and_then(|v| v.as_str())
                    .unwrap_or("mpv could not play this source");
                state.error = Some(detail.to_string());
                state.closed = true;
            }
        }
        "shutdown" => {
            state.closed = true;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn build_args_use_private_ipc_floating_app_id_and_disable_auto_subs() {
        let args = build_mpv_args(
            "/home/user/demo.mkv",
            "demo.mkv",
            Path::new("/run/user/1000/hayato-streaming/mpv.sock"),
        );
        assert!(args.contains(&"--no-terminal".to_string()));
        assert!(args.contains(&"--sub-auto=no".to_string()));
        assert!(args.contains(&"--force-window=immediate".to_string()));
        assert!(args.contains(&"--keep-open=no".to_string()));
        assert!(args.contains(&"--wayland-app-id=hayato-mpv".to_string()));
        assert!(!args.iter().any(|a| a.starts_with("--volume")));
        assert_eq!(args.last().map(String::as_str), Some("/home/user/demo.mkv"));
        let sep = args.iter().position(|a| a == "--").unwrap();
        assert_eq!(sep + 2, args.len());
    }

    #[test]
    fn applies_property_change_and_end_file_events() {
        let mut state = MpvState::default();
        apply_mpv_event(
            &mut state,
            &json!({"event": "property-change", "name": "time-pos", "data": 42.8}),
        );
        apply_mpv_event(
            &mut state,
            &json!({"event": "property-change", "name": "duration", "data": 120.0}),
        );
        apply_mpv_event(
            &mut state,
            &json!({"event": "property-change", "name": "pause", "data": true}),
        );
        apply_mpv_event(
            &mut state,
            &json!({"event": "property-change", "name": "sub-delay", "data": -0.5}),
        );
        let snap = state.to_snapshot();
        assert_eq!(snap.state, "PAUSED_PLAYBACK");
        assert_eq!(snap.position_secs, Some(42));
        assert_eq!(snap.duration_secs, Some(120));
        assert_eq!(snap.volume, None);
        assert_eq!(snap.muted, None);
        assert!((state.sub_delay_secs + 0.5).abs() < f64::EPSILON);

        apply_mpv_event(&mut state, &json!({"event": "end-file", "reason": "eof"}));
        assert!(state.eof);
        assert_eq!(state.to_snapshot().state, "STOPPED");
    }

    #[test]
    fn runtime_dir_and_socket_permissions_are_private() {
        let dir = create_runtime_dir().unwrap();
        let mode = fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        let sock_path = dir.join("test.sock");
        let _listener = UnixListener::bind(&sock_path).unwrap();
        verify_private_socket(&sock_path).unwrap();
        let sock_mode = fs::metadata(&sock_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(sock_mode, 0o600);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_symlinked_socket() {
        let dir = create_runtime_dir().unwrap();
        let target = dir.join("real");
        fs::write(&target, b"").unwrap();
        let link = dir.join("link.sock");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(verify_private_socket(&link).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
