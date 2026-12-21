//! Shared terminal lifecycle and restore hooks for every Hayato TUI binary.
//!
//! Single source of truth for `RESTORE` (including Kitty keyboard enhancement
//! pop `CSI < u`), raw-mode `Drop`, panic restoration, and async-signal-safe
//! `SIGINT`/`SIGTERM`/`SIGHUP` termios recovery.

use std::io::{self, Write};
use std::sync::Once;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use ratatui::crossterm::cursor;
use ratatui::crossterm::event::{
    EnableMouseCapture, KeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{EnterAlternateScreen, disable_raw_mode, enable_raw_mode};

/// The bytes that undo everything the UI turns on, in reverse order: Kitty
/// keyboard enhancement pop (`CSI < u`), focus change off (`?1004l`), mouse
/// tracking off, colours reset, cursor visible, alternate screen left.
pub const RESTORE: &str = "\x1b[<u\x1b[?1004l\x1b[?1006l\x1b[?1003l\x1b[?1002l\x1b[?1000l\
                           \x1b[0m\x1b[?25h\x1b[?1049l";

static SAVED_TERMIOS: OnceLock<libc::termios> = OnceLock::new();
static ACTIVE: AtomicBool = AtomicBool::new(false);
static TTY_FD: AtomicI32 = AtomicI32::new(-1);
static GRACEFUL_SHUTDOWN: AtomicBool = AtomicBool::new(false);
static SIGNAL_RECEIVED: AtomicI32 = AtomicI32::new(0);
static SIGNAL_COUNT: AtomicI32 = AtomicI32::new(0);

/// Opt into cooperative shutdown on `SIGINT`/`SIGTERM`/`SIGHUP`: signals are
/// recorded without `SA_RESTART` so the event loop wakes immediately and runs
/// `Drop` handlers (allowing `SIGHUP` followed by `SIGTERM` from window close).
/// A third signal force-restores termios and calls `_exit` as a last resort.
pub fn enable_graceful_shutdown() {
    SIGNAL_RECEIVED.store(0, Ordering::SeqCst);
    SIGNAL_COUNT.store(0, Ordering::SeqCst);
    GRACEFUL_SHUTDOWN.store(true, Ordering::SeqCst);
}

/// Signal number recorded after [`enable_graceful_shutdown`], if any.
pub fn shutdown_signal() -> Option<i32> {
    match SIGNAL_RECEIVED.load(Ordering::Relaxed) {
        0 => None,
        sig => Some(sig),
    }
}

/// Whether a Hayato window currently owns this terminal.
pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// A terminal in UI mode. Dropping it restores the terminal.
pub struct Session {
    _private: (),
}

impl Session {
    /// Take the terminal: raw mode, alternate screen, mouse, Kitty keyboard
    /// disambiguation, hidden cursor. Hooks are installed before changing any
    /// terminal state so even a panic during setup restores cleanly.
    pub fn enter() -> io::Result<Self> {
        install_hooks();
        enable_raw_mode()?;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            EnableMouseCapture,
            PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES),
            cursor::Hide
        )?;
        ACTIVE.store(true, Ordering::Relaxed);
        Ok(Self { _private: () })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        ACTIVE.store(false, Ordering::Relaxed);
        restore();
    }
}

/// Put the terminal back. Safe to call twice (the sequences are idempotent).
pub fn restore() {
    let _ = disable_raw_mode();
    let mut out = io::stdout();
    let _ = out.write_all(RESTORE.as_bytes());
    let _ = out.flush();
}

fn install_hooks() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let mut saved: libc::termios = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(libc::STDIN_FILENO, &mut saved) } == 0 {
            let _ = SAVED_TERMIOS.set(saved);
            TTY_FD.store(libc::STDIN_FILENO, Ordering::Relaxed);
        }

        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore();
            previous(info);
        }));

        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            unsafe {
                let mut sa: libc::sigaction = std::mem::zeroed();
                sa.sa_sigaction = on_signal as *const () as usize;
                sa.sa_flags = 0; // No SA_RESTART so poll()/read() unwind immediately.
                libc::sigemptyset(&mut sa.sa_mask);
                libc::sigaction(signal, &sa, std::ptr::null_mut());
            }
        }
    });
}

extern "C" fn on_signal(signal: libc::c_int) {
    if GRACEFUL_SHUTDOWN.load(Ordering::Relaxed) {
        let count = SIGNAL_COUNT.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = SIGNAL_RECEIVED.compare_exchange(0, signal, Ordering::SeqCst, Ordering::SeqCst);
        // Allow both SIGHUP and a follow-up SIGTERM when the compositor closes
        // the terminal (Alt+Q) so `Drop` always stops the TV and child helpers.
        if count <= 2 {
            return;
        }
    }
    if let Some(saved) = SAVED_TERMIOS.get() {
        let fd = TTY_FD.load(Ordering::Relaxed);
        if fd >= 0 {
            unsafe {
                libc::tcsetattr(fd, libc::TCSANOW, saved);
            }
        }
    }
    unsafe {
        libc::write(libc::STDOUT_FILENO, RESTORE.as_ptr().cast(), RESTORE.len());
        libc::_exit(128 + signal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_restore_sequence_undoes_everything_in_the_right_order() {
        let undo_kbd = RESTORE
            .find("\x1b[<u")
            .expect("kitty keyboard enhancement is popped");
        let undo_mouse = RESTORE.find("1003l").expect("mouse motion is turned off");
        let undo_screen = RESTORE.find("1049l").expect("the alternate screen is left");
        let show_cursor = RESTORE.find("25h").expect("the cursor comes back");
        assert!(undo_kbd < undo_screen);
        assert!(undo_mouse < show_cursor);
        assert!(show_cursor < undo_screen);
        assert!(RESTORE.starts_with("\x1b["));
    }

    #[test]
    fn the_restore_sequence_does_not_enable_anything() {
        assert!(!RESTORE.contains("\x1b[>"));
        assert!(!RESTORE.contains("1003h"));
        assert!(!RESTORE.contains("1049h"));
        assert!(!RESTORE.contains("?25l"));
    }
}
