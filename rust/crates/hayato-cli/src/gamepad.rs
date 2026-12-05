//! The session's controller mapper: a gamepad as arrow keys for the framework's
//! own windows.
//!
//! The framework windows (the root menu, Settings, Files, every `hayato` TUI)
//! are `foot` surfaces with an app id starting `hayato-`. They already read
//! arrows, Enter and Escape; this process reads `/dev/input` through evdev and
//! injects exactly those keys with `wtype` when one of those windows has focus.
//!
//! Three buttons carry the Games library's own actions — X opens the options,
//! Y the manual, L1 the game's folder in Files — as unbound **`F21`–`F23`** keysyms.
//! A bare letter would type into another screen's filter, and `Alt+<letter>`
//! would collide with Sway's global `$mod` bindings.
//!
//! The button table is not in this file: it is [`crate::padmap`], the same one
//! the Controller screen (`hayato menu controller`) edits and saves to
//! `~/.config/hayato/pad.json`. This loop reloads that file when inotify
//! reports a write in its directory and the mtime changed, so a remap takes
//! effect at once and never needs a restart.
//!
//! Idle costs nothing: the loop blocks in poll(2) on the pad nodes and one
//! inotify descriptor (`/dev/input` for hotplug, the pad.json directory for
//! remaps). The focused window is asked of sway only when a pad event wants
//! to send a key, so with no pad connected nothing is spawned and the process
//! does not wake (invariant 15).
//!
//! The Games library reads the pad itself (`hayato-games`), RetroArch and the
//! HTML games keep their own input, and a plain `foot` shell or any other app is
//! left alone, so the same D-pad cannot move two things at once.
//!
//! It is the session's one resident input helper. The lock file keeps a second
//! login (or a restarted sway) from starting a second mapper.

use std::collections::BTreeSet;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use crate::padmap::{Action, Bindings};

struct Pad {
    path: PathBuf,
    device: evdev::Device,
    x: (i32, i32),
    y: (i32, i32),
}

/// The scan forgets what is no longer there.
///
/// A pad that is switched off, or whose Bluetooth link drops, leaves a dead
/// node behind. The kernel hands the next device the lowest free number, so a
/// DualShock 4 that reconnects very often lands on the *same* `event10` it had
/// before. Remembering that node as already examined would leave the mapper
/// reading a dead handle: the pad connects, the light is on, and no button
/// does anything until the session is restarted. Forgetting it is what makes
/// the reconnect work.
fn forget_gone(known: &mut BTreeSet<PathBuf>, present: &BTreeSet<PathBuf>) {
    known.retain(|path| present.contains(path));
}

pub fn run() -> i32 {
    let lock = lock_path();
    let Some(_lock_guard) = acquire_lock(&lock) else {
        return 0;
    };

    let mut bindings = Bindings::load();
    let mut config_mtime = config_stamp();
    let mut pads: Vec<Pad> = Vec::new();
    let mut known: BTreeSet<PathBuf> = BTreeSet::new();
    let watch = Watch::open();
    let mut rescan = true;
    let mut last_fallback = Instant::now();
    let mut focus = Focus::default();
    let mut stick = (0.0_f32, 0.0_f32);
    let mut direction = "";
    let mut next = Instant::now();
    let mut combo = (false, false);

    loop {
        if rescan {
            rescan = false;
            scan(&mut pads, &mut known);
        }

        // The process sleeps in poll(2) until a pad sends an event, a node
        // appears or goes in /dev/input, or pad.json changes. Only a held stick
        // (the auto-repeat) or a missing inotify sets a timer.
        let held = stick_direction(stick);
        let now = Instant::now();
        let repeat_at = if !direction.is_empty() {
            Some(next)
        } else if !held.is_empty() {
            // The stick is held over a window that is not ours: look again
            // in a second, as the old focus poll did.
            Some(now + FOCUS_TTL)
        } else {
            None
        };
        let fallback = match &watch {
            Some(watch) => watch.fallback(),
            None => Some(FALLBACK_SCAN),
        };
        let fallback_at = fallback.map(|every| last_fallback + every);
        let timeout = poll_timeout(now, [repeat_at, fallback_at]);

        let mut fds: Vec<libc::pollfd> = pads
            .iter()
            .map(|pad| libc::pollfd {
                fd: pad.device.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            })
            .collect();
        if let Some(watch) = &watch {
            fds.push(libc::pollfd {
                fd: watch.fd,
                events: libc::POLLIN,
                revents: 0,
            });
        }
        // SAFETY: `fds` is a live, correctly sized array for the whole call.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) };
        if ready < 0 {
            if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                std::thread::sleep(Duration::from_secs(1));
            }
            continue;
        }

        if let Some(watch) = &watch {
            if fds.last().is_some_and(|fd| fd.revents != 0) {
                let changes = watch.drain();
                if changes.input {
                    rescan = true;
                }
                if changes.config {
                    let mtime = config_stamp();
                    if mtime != config_mtime {
                        config_mtime = mtime;
                        bindings = Bindings::load();
                    }
                }
            }
        }
        if let Some(every) = fallback {
            if last_fallback.elapsed() >= every {
                last_fallback = Instant::now();
                let mtime = config_stamp();
                if mtime != config_mtime {
                    config_mtime = mtime;
                    bindings = Bindings::load();
                }
                if watch.as_ref().is_none_or(|watch| watch.input_wd < 0) {
                    rescan = true;
                }
            }
        }

        let mut dead: Vec<usize> = Vec::new();
        for (index, pad) in pads.iter_mut().enumerate() {
            if fds.get(index).is_none_or(|fd| fd.revents == 0) {
                continue;
            }
            let events = match pad.device.fetch_events() {
                Ok(events) => events,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(_) => {
                    // The node is gone: forget the handle too, so the scan
                    // opens it again when the pad comes back on the same number.
                    dead.push(index);
                    continue;
                }
            };
            for event in events {
                match event.destructure() {
                    evdev::EventSummary::Key(_, key, 1) => {
                        if let Some(action) = bindings.action_for(key) {
                            if focus.active() {
                                send_action(action);
                            }
                        }
                        match key {
                            evdev::KeyCode::BTN_SELECT => combo.0 = true,
                            evdev::KeyCode::BTN_START => combo.1 = true,
                            _ => {}
                        }
                        if combo.0 && combo.1 {
                            if focus.active() {
                                send_key("Escape");
                            }
                            combo = (false, false);
                        }
                    }
                    evdev::EventSummary::Key(_, key, 0) => match key {
                        evdev::KeyCode::BTN_SELECT => combo.0 = false,
                        evdev::KeyCode::BTN_START => combo.1 = false,
                        _ => {}
                    },
                    evdev::EventSummary::AbsoluteAxis(_, axis, value) => match axis {
                        evdev::AbsoluteAxisCode::ABS_X => stick.0 = normalise(value, pad.x),
                        evdev::AbsoluteAxisCode::ABS_Y => stick.1 = normalise(value, pad.y),
                        evdev::AbsoluteAxisCode::ABS_HAT0X if value != 0 && focus.active() => {
                            send_key(if value < 0 { "Left" } else { "Right" });
                        }
                        evdev::AbsoluteAxisCode::ABS_HAT0Y if value != 0 && focus.active() => {
                            send_key(if value < 0 { "Up" } else { "Down" });
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
        }

        for index in dead.into_iter().rev() {
            let pad = pads.remove(index);
            known.remove(&pad.path);
        }

        let dir = stick_direction(stick);
        let now = Instant::now();
        if dir.is_empty() {
            direction = "";
        } else if dir != direction {
            if focus.active() {
                direction = dir;
                next = now + Duration::from_millis(260);
                send_key(dir);
            } else {
                direction = "";
            }
        } else if now >= next {
            if focus.active() {
                next = now + Duration::from_millis(170);
                send_key(dir);
            } else {
                direction = "";
            }
        }
    }
}

/// How long a focus answer is trusted: the same second the old timer used,
/// but the question is only asked when a pad wants to send a key.
const FOCUS_TTL: Duration = Duration::from_secs(1);
/// The rescan and pad.json period when inotify is unavailable.
const FALLBACK_SCAN: Duration = Duration::from_secs(2);
/// The pad.json period when only its directory could not be watched.
const FALLBACK_CONFIG: Duration = Duration::from_secs(5);

/// The focused app id, asked of sway only when a pad event needs it.
#[derive(Default)]
struct Focus {
    app: String,
    at: Option<Instant>,
}

impl Focus {
    /// Whether a `hayato-*` window has focus. With no pad there is no event,
    /// so `swaymsg` is never spawned.
    fn active(&mut self) -> bool {
        if self.at.is_none_or(|at| at.elapsed() >= FOCUS_TTL) {
            self.app = focused_app().unwrap_or_default();
            self.at = Some(Instant::now());
        }
        self.app.starts_with("hayato-")
    }
}

/// The stick's direction, past the dead zone.
fn stick_direction(stick: (f32, f32)) -> &'static str {
    if stick.0 < -0.55 {
        "Left"
    } else if stick.0 > 0.55 {
        "Right"
    } else if stick.1 < -0.55 {
        "Up"
    } else if stick.1 > 0.55 {
        "Down"
    } else {
        ""
    }
}

/// The poll(2) timeout in milliseconds until the earliest deadline, or `-1`
/// (block) when there is none.
fn poll_timeout<const N: usize>(now: Instant, deadlines: [Option<Instant>; N]) -> i32 {
    let Some(earliest) = deadlines.into_iter().flatten().min() else {
        return -1;
    };
    let left = earliest.saturating_duration_since(now);
    // Round up so the wake lands on or after the deadline, never just before.
    let millis = left.as_micros().div_ceil(1000);
    millis.min(i32::MAX as u128) as i32
}

/// Opens every `/dev/input/event*` that is new and keeps the gamepads.
fn scan(pads: &mut Vec<Pad>, known: &mut BTreeSet<PathBuf>) {
    let devices: Vec<(PathBuf, evdev::Device)> = evdev::enumerate().collect();
    let present: BTreeSet<PathBuf> = devices.iter().map(|(path, _)| path.clone()).collect();
    forget_gone(known, &present);
    pads.retain(|pad| present.contains(&pad.path));
    for (path, device) in devices {
        if !known.insert(path.clone()) {
            continue;
        }
        let gamepad = device
            .supported_keys()
            .map(|keys| keys.contains(evdev::KeyCode::BTN_SOUTH))
            .unwrap_or(false);
        if !gamepad {
            continue;
        }
        let mut x = (-32768, 32767);
        let mut y = (-32768, 32767);
        if let Ok(info) = device.get_absinfo() {
            for (axis, abs) in info {
                match axis {
                    evdev::AbsoluteAxisCode::ABS_X => x = (abs.minimum(), abs.maximum()),
                    evdev::AbsoluteAxisCode::ABS_Y => y = (abs.minimum(), abs.maximum()),
                    _ => {}
                }
            }
        }
        pads.push(Pad { path, device, x, y });
    }
}

/// Hotplug: udev creates the node, then sets its ACL (`IN_ATTRIB`), which is
/// when the session user can open it.
const INPUT_MASK: u32 = libc::IN_CREATE | libc::IN_DELETE | libc::IN_ATTRIB | libc::IN_MOVED_TO;
/// A remap: written in place or renamed over `pad.json`.
const CONFIG_WRITE: u32 = libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_CREATE;
const CONFIG_MASK: u32 = CONFIG_WRITE | libc::IN_MOVED_FROM | libc::IN_DELETE;

/// One inotify descriptor watching `/dev/input` (hotplug) and the directory
/// that holds `pad.json` (remaps), so neither needs a timer.
struct Watch {
    fd: i32,
    input_wd: i32,
    config_wd: i32,
}

#[derive(Default, Debug, PartialEq, Eq)]
struct Changes {
    input: bool,
    config: bool,
}

impl Watch {
    fn open() -> Option<Self> {
        // SAFETY: plain syscall with constant flags.
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            return None;
        }
        let input_wd = add_watch(fd, std::path::Path::new("/dev/input"), INPUT_MASK);
        let config_wd = match Bindings::path() {
            Some(path) => {
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                watch_parent(fd, &path)
            }
            None => -1,
        };
        Some(Self {
            fd,
            input_wd,
            config_wd,
        })
    }

    /// The timer still needed for whatever could not be watched.
    fn fallback(&self) -> Option<Duration> {
        if self.input_wd < 0 {
            Some(FALLBACK_SCAN)
        } else if self.config_wd < 0 {
            Some(FALLBACK_CONFIG)
        } else {
            None
        }
    }

    fn drain(&self) -> Changes {
        let mut changes = Changes::default();
        let mut buf = [0u8; 4096];
        loop {
            // SAFETY: reads into the stack buffer, at most its length.
            let read = unsafe { libc::read(self.fd, buf.as_mut_ptr().cast(), buf.len()) };
            if read <= 0 {
                break;
            }
            let seen = inotify_changes(&buf[..read as usize], self.input_wd, self.config_wd);
            changes.input |= seen.input;
            changes.config |= seen.config;
        }
        changes
    }
}

/// Watches the directory that holds `path`: the file itself may not exist
/// yet, and a rename over it replaces the inode a file watch would hold.
fn watch_parent(fd: i32, path: &std::path::Path) -> i32 {
    match path.parent() {
        Some(dir) => add_watch(fd, dir, CONFIG_MASK),
        None => -1,
    }
}

fn add_watch(fd: i32, path: &std::path::Path, mask: u32) -> i32 {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return -1;
    };
    // SAFETY: `path` is a valid NUL-terminated string for the call.
    unsafe { libc::inotify_add_watch(fd, path.as_ptr(), mask) }
}

/// Which watches a buffer of `struct inotify_event` records touched. A queue
/// overflow (`wd == -1`) counts as both, so nothing is missed.
fn inotify_changes(buf: &[u8], input_wd: i32, config_wd: i32) -> Changes {
    const HEADER: usize = 16;
    let mut changes = Changes::default();
    let mut offset = 0;
    while offset + HEADER <= buf.len() {
        let word = |at: usize| [buf[at], buf[at + 1], buf[at + 2], buf[at + 3]];
        let wd = i32::from_ne_bytes(word(offset));
        let len = u32::from_ne_bytes(word(offset + 12)) as usize;
        if wd == -1 {
            changes.input = true;
            changes.config = true;
        } else if wd == input_wd {
            changes.input = true;
        } else if wd == config_wd {
            changes.config = true;
        }
        offset += HEADER + len;
    }
    changes
}

/// What a table action becomes on the keyboard: a standard navigation key or an
/// unbound `F21`–`F23` keysym for the Games library's extra buttons.
fn send_action(action: Action) {
    if let Some(keysym) = action.pad_keysym() {
        send_key(keysym);
        return;
    }
    let key = match action {
        Action::Nothing => return,
        Action::Up => "Up",
        Action::Down => "Down",
        Action::Left => "Left",
        Action::Right => "Right",
        Action::Enter => "Return",
        Action::Escape => "Escape",
        // `pad_keysym()` handled these three above.
        Action::Options | Action::Manual | Action::Folder => return,
    };
    send_key(key);
}

/// The pad file's mtime, or `None` when there is no file yet. The mapper reads
/// the table again when this changes, which is how a remap applies without a
/// restart.
fn config_stamp() -> Option<SystemTime> {
    let path = Bindings::path()?;
    std::fs::metadata(path).ok()?.modified().ok()
}

fn send_key(name: &str) {
    let _ = Command::new("wtype")
        .arg("-k")
        .arg(name)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn normalise(value: i32, (min, max): (i32, i32)) -> f32 {
    if max <= min {
        return 0.0;
    }
    (2.0 * (value - min) as f32 / (max - min) as f32) - 1.0
}

/// The app id of the focused sway node, if it is a Wayland window.
fn focused_app() -> Option<String> {
    let output = Command::new("swaymsg")
        .args(["-t", "get_tree", "-r"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let tree: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    find_focused(&tree)
}

fn find_focused(node: &serde_json::Value) -> Option<String> {
    if node.get("focused").and_then(|value| value.as_bool()) == Some(true) {
        if let Some(app) = node.get("app_id").and_then(|value| value.as_str()) {
            return Some(app.to_string());
        }
    }
    for key in ["nodes", "floating_nodes"] {
        if let Some(children) = node.get(key).and_then(|value| value.as_array()) {
            for child in children {
                if let Some(app) = find_focused(child) {
                    return Some(app);
                }
            }
        }
    }
    None
}

fn lock_path() -> PathBuf {
    hayato_ui::runtime::runtime_dir().join("hayato-gamepad.pid")
}

/// Hold an exclusive `flock` on `lock` for the lifetime of the mapper so two
/// instances cannot race past a read-then-write PID check (C-015).
fn acquire_lock(lock: &Path) -> Option<std::fs::File> {
    use std::io::Write;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;

    if let Some(parent) = lock.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(lock)
        .ok()?;
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc != 0 {
        return None;
    }
    let _ = file.set_len(0);
    let _ = write!(file, "{}", std::process::id());
    let _ = file.flush();
    Some(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pad_that_reconnects_on_the_same_node_is_examined_again() {
        let node = PathBuf::from("/dev/input/event10");
        let mut known = BTreeSet::from([node.clone()]);
        // The pad goes away: the node is gone, so nothing is remembered.
        forget_gone(&mut known, &BTreeSet::new());
        assert!(known.is_empty(), "a vanished node must be forgotten");
        // It comes back on the very same number, as a DualShock 4 often does.
        let present = BTreeSet::from([node.clone()]);
        forget_gone(&mut known, &present);
        assert!(
            known.insert(node),
            "the node must be opened again, not skipped as known"
        );
    }

    #[test]
    fn a_node_that_stays_is_not_opened_twice() {
        let node = PathBuf::from("/dev/input/event3");
        let present = BTreeSet::from([node.clone()]);
        let mut known = BTreeSet::from([node.clone()]);
        forget_gone(&mut known, &present);
        assert!(
            !known.insert(node),
            "a node still open must not be reopened"
        );
    }

    #[test]
    fn idle_with_no_deadline_blocks_forever() {
        let now = Instant::now();
        assert_eq!(poll_timeout(now, [None, None]), -1);
    }

    #[test]
    fn the_earliest_deadline_wins_and_rounds_up() {
        let now = Instant::now();
        let soon = now + Duration::from_micros(170_400);
        let later = now + Duration::from_secs(2);
        assert_eq!(poll_timeout(now, [Some(later), Some(soon)]), 171);
        assert_eq!(poll_timeout(now, [Some(now), None]), 0);
    }

    #[test]
    fn the_stick_dead_zone_matches_the_old_mapper() {
        assert_eq!(stick_direction((0.0, 0.0)), "");
        assert_eq!(stick_direction((-0.6, 0.0)), "Left");
        assert_eq!(stick_direction((0.6, 0.9)), "Right");
        assert_eq!(stick_direction((0.5, -0.6)), "Up");
        assert_eq!(stick_direction((0.0, 0.56)), "Down");
    }

    fn changes(input: bool, config: bool) -> Changes {
        Changes { input, config }
    }

    fn record(wd: i32, name: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&wd.to_ne_bytes());
        out.extend_from_slice(&libc::IN_CREATE.to_ne_bytes());
        out.extend_from_slice(&0u32.to_ne_bytes());
        out.extend_from_slice(&(name.len() as u32).to_ne_bytes());
        out.extend_from_slice(name);
        out
    }

    #[test]
    fn inotify_records_are_routed_by_watch() {
        let mut buf = record(1, b"event12\0\0\0\0\0\0\0\0\0");
        assert_eq!(inotify_changes(&buf, 1, 2), changes(true, false));
        buf.extend(record(2, b"pad.json\0\0\0\0\0\0\0\0"));
        assert_eq!(inotify_changes(&buf, 1, 2), changes(true, true));
        assert_eq!(inotify_changes(&record(2, b""), 1, 2), changes(false, true));
        // A queue overflow names no watch and must count as both.
        assert_eq!(inotify_changes(&record(-1, b""), 1, 2), changes(true, true));
        // A truncated tail is ignored, not read past.
        assert_eq!(inotify_changes(&[0u8; 7], 1, 2), Changes::default());
    }

    #[test]
    fn pid_lock_uses_runtime_dir_and_rejects_second_holder() {
        let lock = lock_path();
        assert!(lock.ends_with("hayato-gamepad.pid"));
        assert_ne!(lock.parent(), Some(Path::new("/tmp")));

        let tmp = std::env::temp_dir().join(format!("hayato-pad-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let p = tmp.join("hayato-gamepad.pid");
        let guard = acquire_lock(&p);
        assert!(guard.is_some(), "first holder acquires flock");
        assert!(
            acquire_lock(&p).is_none(),
            "second holder is rejected while flock is held"
        );
        drop(guard);
        assert!(
            acquire_lock(&p).is_some(),
            "lock becomes available after drop"
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
