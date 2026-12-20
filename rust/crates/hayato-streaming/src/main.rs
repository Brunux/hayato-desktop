//! `hayato-streaming` — Hayato Streaming Studio (TUI + CLI).

use std::io::{self, IsTerminal, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Once, OnceLock};

use hayato_streaming::run_tui;
use hayato_ui::Design;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::cursor;
use ratatui::crossterm::event::EnableMouseCapture;
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{EnterAlternateScreen, disable_raw_mode, enable_raw_mode};

const USAGE: &str = "\
usage: hayato-streaming [tui]
       hayato-streaming discover [--timeout SECS] [--json]
       hayato-streaming devices [--json]
       hayato-streaming status [--tv NAME|IP] [--json]
       hayato-streaming play <path|url> [--tv NAME|IP] [--mode auto|direct|remux|transcode] [--proxy]
       hayato-streaming pause|resume|stop [--tv NAME|IP]
       hayato-streaming seek <±N|h:mm:ss> [--tv NAME|IP]
       hayato-streaming volume <0-100|+N|-N> [--tv NAME|IP]
       hayato-streaming mute <on|off|toggle> [--tv NAME|IP]";

const RESTORE: &str = "\x1b[?1006l\x1b[?1003l\x1b[?1002l\x1b[?1000l\x1b[0m\x1b[?25h\x1b[?1049l";
static SAVED_TERMIOS: OnceLock<libc::termios> = OnceLock::new();
static TTY_FD: AtomicI32 = AtomicI32::new(-1);

struct TerminalSession;

impl TerminalSession {
    fn enter() -> io::Result<Self> {
        install_hooks();
        enable_raw_mode()?;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            EnableMouseCapture,
            cursor::Hide
        )?;
        Ok(Self)
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let mut out = io::stdout();
        let _ = out.write_all(RESTORE.as_bytes());
        let _ = out.flush();
    }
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
            let mut out = io::stdout();
            let _ = out.write_all(RESTORE.as_bytes());
            let _ = out.flush();
            previous(info);
        }));
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            unsafe {
                libc::signal(signal, on_signal as *const () as libc::sighandler_t);
            }
        }
    });
}

extern "C" fn on_signal(signal: libc::c_int) {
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

fn spawn_in_foot() {
    let exe = std::env::current_exe().unwrap_or_else(|_| "hayato-streaming".into());
    let _ = Command::new("foot")
        .args([
            "--app-id=hayato-studio",
            "--window-size-pixels=1140x740",
            "--log-level=error",
            "-e",
        ])
        .arg(exe)
        .arg("tui")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("{}", hayato_streaming::version());
        return;
    }
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "hayato-streaming {} — cast a file or URL to a TV (DLNA/UPnP)",
            hayato_streaming::version()
        );
        println!("{USAGE}");
        return;
    }
    if args.first().is_some_and(|a| a == "--self-test") {
        println!("ok");
        return;
    }
    let tui_mode =
        args.is_empty() || matches!(args.first().map(String::as_str), Some("tui" | "--tui"));
    if !tui_mode {
        std::process::exit(hayato_streaming::run_cli(&args));
    }
    if !io::stdout().is_terminal() && std::env::var_os("WAYLAND_DISPLAY").is_some() {
        spawn_in_foot();
        return;
    }
    let session = match TerminalSession::enter() {
        Ok(session) => session,
        Err(error) => {
            eprintln!("hayato-streaming: cannot use this terminal: {error}");
            std::process::exit(3);
        }
    };
    let mut terminal = match Terminal::new(CrosstermBackend::new(io::stdout())) {
        Ok(terminal) => terminal,
        Err(error) => {
            eprintln!("hayato-streaming: cannot size this terminal: {error}");
            drop(session);
            std::process::exit(3);
        }
    };
    let design = Design::for_session(std::env::var("XDG_RUNTIME_DIR").ok().as_deref());
    let code = match run_tui(&mut terminal, &design, &[]) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("hayato-streaming: {error}");
            3
        }
    };
    drop(session);
    std::process::exit(code);
}
