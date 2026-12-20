//! The system pickers (spec 010): the dialogs that used to be nine scripts,
//! with one safety module behind the destructive ones.
//!
//! ```text
//! hayato menu settings   the switches            (hayato-settings)
//! hayato menu power      lock … shut down        (hayato-power, `menu --power`)
//! hayato menu display    the external monitor    (hayato-display)
//! hayato menu swap       auxiliary swap          (hayato-swap)
//! hayato menu format     format a disk           (hayato-format)
//! hayato menu tz         time zone               (hayato-tz)
//! hayato menu dns        resolvers               (hayato-dns)
//! hayato menu vnc        share this screen       (hayato-vnc)
//! hayato menu ssh        remote login            (05-system.md)
//! ```
//!
//! Two rules hold the port together, and both are the reason the shell kept
//! getting these wrong:
//!
//! - **The rules are data and have tests.** [`disk`] decides which disks may
//!   be written (the shell's `ui_disk_system`/`ui_disks`), [`power`] decides
//!   whether this machine can hibernate and why not, [`fstab`] edits the one
//!   marked block that activates the auxiliary swap. Each takes the text the
//!   system tool printed, so a fixture from a real machine is a unit test and
//!   a changed `lsblk` field is a failing test instead of a wrong answer.
//! - **Nothing is handed to a shell.** Every call is an argv array built here,
//!   so a time zone, a device name or a resolver list read from a person is one
//!   argument and never a word a shell would split.
//!
//! The menus themselves share [`pick`]: one window, one filter line, one set
//! of keys, and a destructive row that cannot be reached without the confirm.
//!
//! The media and utility pickers (spec 011): ten dialogs that used to be
//! shell scripts, with one shared shape for the window.
//!
//! ```text
//! hayato menu media       what is playing           (hayato-media)
//! hayato menu notify      history and DND           (hayato-notify-history)
//! hayato menu clip        clipboard by kind         (hayato-clip)
//! hayato menu emoji       the emoji table           (hayato-emoji)
//! hayato menu capture     screenshot, OCR, record   (hayato-capture)
//! hayato menu qr          Wi-Fi QR or any text      (hayato-qr)
//! hayato menu remind      write now, be told later  (hayato-remind)
//! hayato menu calc        expression parser         (hayato-calc)
//! hayato menu colour      pixel and palette         (hayato-color)
//! hayato menu audio       sink list and mute        (bar-audio)
//! hayato menu bluetooth   scan, connect, disconnect (bar-bt)
//! ```
//!
//! The rules that keep the port honest:
//! - **The rules are data and have tests.** Each picker parses the output of
//!   a system tool (`playerctl`, `cliphist`, `makoctl`, etc.) and the fixture
//!   from a real machine is the unit test. A changed tool output is a failing
//!   test instead of a wrong answer.
//! - **Nothing is handed to a shell.** Every call is an argv array built here,
//!   so a resolver list or a device name read from a person is one argument
//!   and never a word a shell would split.
//! - **One shape for the window.** The card, the note line, the rows with a
//!   glyph, and the confirm whose first answer is Cancel — the same layout
//!   the system pickers (spec 010) use, so a new picker cannot drift.
//!
//! The launcher and reference surfaces (spec 012): nine launcher modes and
//! standalone scripts, now as `hayato menu` subcommands.
//!
//! ```text
//! hayato menu apps        .desktop entries, icons   (hayato-apps)
//! hayato menu window      window switcher           (hayato-window)
//! hayato menu run         PATH commands, Shift+Enter→foot (hayato-run)
//! hayato menu keys        parsed sway config        (hayato-keys)
//! hayato menu learn       manual + apropos          (hayato-learn)
//! hayato menu about       fastfetch facts + logs    (hayato-about)
//! hayato menu colour      pixel picker + palette    (hayato-color)
//! hayato menu pkg         apt search + install      (hayato-pkg)
//! hayato menu dev         profile export/restore    (hayato-dev)
//! ```
//!
//! The rules that keep the port honest:
//! - **The `.desktop` parser is pure and tested.** Fixtures from real
//!   `/usr/share/applications` files drive the parser; a broken entry is a
//!   failing test, not a crashed launcher.
//! - **The window switcher uses `swaymsg -t get_tree`** — recorded JSON is the
//!   fixture, so the parser works without a live compositor.
//! - **The keys parser mirrors the awk script** — same files, same comment-to-
//!   binding association, same section icons. The awk is deleted when counts match.
//! - **The markdown renderer handles the manual's subset** — headings, lists,
//!   code fences, bold, tables — with the theme's code role. No `glow` subprocess.
//! - **The revision in About equals `/etc/debian-aarch64-revision`** — the mark
//!   is sixel, cards fit at 80x24.

pub mod about;
pub mod agent_console;
pub mod agents;
pub mod agents_hub;
pub mod appearance;
pub mod apps;
pub mod audio;
pub mod bluetooth;
pub mod calc;
pub mod capture;
pub mod capture_hub;
pub mod clean;
pub mod clip;
pub mod colour;
pub mod connect;
pub mod default_apps;
pub mod dev;
pub mod dictate;
pub mod disk;
pub mod display;
pub mod dns;
pub mod doc_tools;
pub mod download;
pub mod drop;
pub mod emoji;
pub mod file_actions;
pub mod format;
pub mod fstab;
pub mod games;
pub mod help;
pub mod hostname;
pub mod idle;
pub mod keys;
pub mod kill;
pub mod layout;
pub mod learn;
pub mod lens;
pub mod live_welcome;
pub mod locale;
pub mod manual;
pub mod media;
pub mod net;
pub mod night_light;
pub mod notes;
pub mod notify;
pub mod notify_settings;
pub mod pad;
pub mod pick;
pub mod pkg;
pub mod pkg_guard;
pub mod places;
pub mod portal;
pub mod power;
pub mod privileged;
pub mod qr;
pub mod quake;
pub mod remind;
pub mod run;
pub mod settings;
pub mod setup;
pub mod share;
pub mod share_hub;
pub mod software;
pub mod ssh;
pub mod step;
pub mod studio;
pub mod swap;
pub mod sysmon;
pub mod theme_picker;
pub mod touchpad;
pub mod translate;
pub mod tz;
pub mod vnc;
pub mod vpn;
pub mod welcome;
pub mod window;
pub mod workspaces;

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use hayato_ui::{Card, Glyph, Icon, Urgency};

pub use hayato_ui::launch::{checked, missing, out};

/// `command -v`, without a shell.
pub fn have(program: &str) -> bool {
    crate::files::open::on_path(&std::env::var("PATH").unwrap_or_default(), program)
}

/// Say one thing in a card, after the window is gone or when there is none.
pub fn say(title: &str, body: impl Into<String>, urgency: Urgency, glyph: Glyph) {
    let _ = Card::new(title.to_string())
        .body(body.into())
        .icon(Icon::Glyph(glyph))
        .urgency(urgency)
        .send();
}

/// [`say`] for a file that was written: a click on the card opens its folder
/// in Files.
pub fn say_open(title: &str, body: impl Into<String>, urgency: Urgency, glyph: Glyph, path: &Path) {
    let _ = Card::new(title.to_string())
        .body(body.into())
        .icon(Icon::Glyph(glyph))
        .urgency(urgency)
        .open_path(path.to_string_lossy())
        .send();
}

/// The same line on stdout and in the card, so a `--status` read by
/// `check-system.sh` and the row a person reads cannot disagree.
pub fn print(line: &str) {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{line}");
}

/// Wait for a path to exist (for the partition node after parted).
/// Used by format and swap.
pub fn wait_for(node: &str) -> bool {
    crate::system::format::wait_for(node)
}

fn busy_bin() -> std::path::PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        let p = std::path::PathBuf::from(home).join(".config/bin/busy");
        if p.exists() {
            return p;
        }
    }
    std::path::PathBuf::from("busy")
}

/// Start a busy card with the bar spinner.
pub fn busy(tag: &str, title: &str, message: &str, icon: &str) {
    let _ = std::process::Command::new(busy_bin())
        .args(["start", tag, title, message, icon])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// End a busy card with success. `open_path` names the file the result is
/// about, so a click on the card shows its folder in Files.
pub fn busy_end(tag: &str, _title: &str, message: &str, open_path: Option<&Path>) {
    let mut command = std::process::Command::new(busy_bin());
    command
        .args(["end", tag, message])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Some(path) = open_path {
        command.env("BUSY_OPEN", path);
    }
    let _ = command.status();
}

/// End a busy card with failure. `open_path` is the file that may still be
/// worth showing, when there is one.
pub fn busy_fail(tag: &str, _title: &str, message: &str, icon: &str, open_path: Option<&Path>) {
    let mut command = std::process::Command::new(busy_bin());
    command
        .args(["fail", tag, message, icon])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Some(path) = open_path {
        command.env("BUSY_OPEN", path);
    }
    let _ = command.status();
}

/// Is the session's `busy` helper installed? Without it a caller falls back to
/// a card instead of a spinner on the bar.
pub fn have_busy() -> bool {
    let bin = busy_bin();
    (bin.is_absolute() && bin.exists()) || have("busy")
}

/// Spawn a program detached in a new session (`setsid`), removing `HAYATO_UI`
/// and disconnecting stdio, so it survives the window that asked for it. The
/// caller owns the argv: nothing here is handed to a shell.
pub fn spawn_detached_argv(program: impl AsRef<std::ffi::OsStr>, args: &[&str]) {
    use std::os::unix::process::CommandExt;
    let mut command = std::process::Command::new(program);
    command
        .args(args)
        .env_remove("HAYATO_UI")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let _ = hayato_ui::reap::spawn_reaped(&mut command);
}

/// Re-exported canonical dual-pane & QR helpers from [`hayato_ui`].
pub use hayato_ui::{DUAL_PANE_MIN_WIDTH, draw_qr_fit, fallback_qr, split_panes};

/// Spawn a shell line detached in a new session. Kept for the surfaces that
/// still sequence several external tools; new work builds an argv instead
/// (`spawn_detached_argv`).
pub fn spawn_detached(cmd: &str) {
    spawn_detached_argv("sh", &["-c", cmd]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_program_is_none_not_an_empty_answer() {
        assert!(out(&["/nonexistent/hayato-tool"]).is_none());
        assert!(checked(&["/nonexistent/hayato-tool"]).is_err());
    }

    #[test]
    fn checked_keeps_the_reason_a_tool_gave() {
        let error =
            checked(&["sh", "-c", "printf 'second line\nlast line\n' >&2; exit 3"]).unwrap_err();
        assert_eq!(error, "last line");
    }

    #[test]
    fn a_step_that_says_nothing_still_names_itself() {
        let error = checked(&["false"]).unwrap_err();
        assert!(error.starts_with("false exited"), "{error}");
    }

    #[test]
    fn a_missing_tool_is_named_once() {
        assert_eq!(missing(&["sh", "printf"]), None);
        let said = missing(&["sh", "hayato-not-a-program"]).unwrap();
        assert_eq!(said, "Missing: hayato-not-a-program");
    }

    #[test]
    fn split_panes_enables_dual_pane_at_pick_window_widths() {
        use ratatui::layout::Rect;
        assert!(split_panes(Rect::new(0, 0, 80, 24), 52, 48).1.is_none());
        let (l84, r84) = split_panes(Rect::new(0, 0, 84, 24), 52, 48);
        assert!(l84.width >= 48 && r84.unwrap().width >= 28);
        let (l96, r96) = split_panes(Rect::new(0, 0, 96, 32), 52, 48);
        assert_eq!(l96.width + 1 + r96.unwrap().width, 96);
        let (l152, r152) = split_panes(Rect::new(0, 0, 152, 45), 52, 48);
        assert_eq!((l152.width, r152.unwrap().width), (79, 72));
    }
}
