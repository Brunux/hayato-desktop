//! `hayato-cassette` (alias `hayato-music`) — terminal-native Cyberdeck music
//! player for Hayato OS.

mod art;
mod screen;
mod sway_ipc;
mod wizard;

use std::io::{self, IsTerminal};
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI32, Ordering};

use hayato_music_core::{NowPlayingFile, PlayState, load_config, runtime_dir};
use hayato_ui::{App, Design, Header};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{
    DisableFocusChange, DisableMouseCapture, EnableFocusChange, EnableMouseCapture,
};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};

use screen::{CassetteScreen, THEME_RELOAD_FLAG, clear_now_playing};

const VERSION: &str = include_str!("../../../../VERSION");
static SAVED_STDERR_FD: AtomicI32 = AtomicI32::new(-1);

fn redirect_stderr_to_log() {
    let _ = std::fs::create_dir_all(runtime_dir());
    let log_path = runtime_dir().join("cassette.log");
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&log_path)
        .or_else(|_| std::fs::OpenOptions::new().write(true).open("/dev/null"));
    let Ok(file) = file else {
        return;
    };
    unsafe {
        if SAVED_STDERR_FD.load(Ordering::Relaxed) < 0 {
            let saved = libc::dup(2);
            if saved >= 0 {
                let _ = libc::fcntl(saved, libc::F_SETFD, libc::FD_CLOEXEC);
                SAVED_STDERR_FD.store(saved, Ordering::Relaxed);
            }
        }
        let _ = libc::dup2(file.as_raw_fd(), 2);
    }
}

fn restore_stderr_fd() {
    let saved = SAVED_STDERR_FD.swap(-1, Ordering::Relaxed);
    if saved >= 0 {
        unsafe {
            let _ = libc::dup2(saved, 2);
            let _ = libc::close(saved);
        }
    }
}

extern "C" fn handle_sigusr1(_: libc::c_int) {
    THEME_RELOAD_FLAG.store(true, Ordering::Relaxed);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("{}", VERSION.trim());
        return;
    }
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "hayato-cassette {} — Hayato OS Cyberdeck music player",
            VERSION.trim()
        );
        println!();
        println!(
            "usage: hayato-cassette [--toggle | --bar | --mini | --play FILE | --setup [SERVICE]]"
        );
        return;
    }
    if args.iter().any(|a| a == "--bar") {
        println!("{}", bar_json());
        return;
    }
    if args.iter().any(|a| a == "--toggle") {
        toggle_window();
        return;
    }

    if let Some(bad) = unknown_flag(&args) {
        eprintln!("hayato-cassette: unknown option: {bad}");
        eprintln!(
            "usage: hayato-cassette [--toggle | --bar | --mini | --play FILE | --setup [SERVICE]]"
        );
        std::process::exit(2);
    }

    let start_setup = parse_setup_flag(&args);
    let start_mini = start_setup.is_none() && args.iter().any(|a| a == "--mini");
    let play_file = parse_play_file(&args);

    // If invoked without a TTY (e.g. from root menu or keybinding), spawn foot
    if !io::stdout().is_terminal() && std::env::var_os("WAYLAND_DISPLAY").is_some() {
        spawn_in_foot(start_mini, play_file.as_deref(), start_setup.as_ref());
        return;
    }

    // Install SIGUSR1 handler for live theme reload
    unsafe {
        libc::signal(libc::SIGUSR1, handle_sigusr1 as *const () as usize);
    }

    let pid_file = runtime_dir().join("hayato-cassette.pid");
    let _ = std::fs::create_dir_all(runtime_dir());
    let _ = std::fs::write(&pid_file, std::process::id().to_string());

    let code = run_tui(play_file, start_mini, start_setup);

    clear_now_playing();
    let _ = std::fs::remove_file(runtime_dir().join("mode"));
    let _ = std::fs::remove_file(&pid_file);
    std::process::exit(code);
}

fn parse_setup_flag(args: &[String]) -> Option<Option<String>> {
    for (i, arg) in args.iter().enumerate() {
        if arg == "--" {
            break;
        }
        if arg == "--setup" {
            let service = args
                .get(i + 1)
                .filter(|next| !next.starts_with('-'))
                .cloned();
            return Some(service);
        }
        if let Some(rest) = arg.strip_prefix("--setup=") {
            let service = (!rest.is_empty()).then(|| rest.to_string());
            return Some(service);
        }
    }
    None
}

fn parse_play_file(args: &[String]) -> Option<PathBuf> {
    if let Some(w) = args.windows(2).find(|w| w[0] == "--play") {
        return Some(PathBuf::from(&w[1]));
    }
    let mut skip_next = false;
    for arg in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if arg == "--play" || arg == "--setup" {
            skip_next = true;
            continue;
        }
        if arg == "--" {
            continue;
        }
        if !arg.starts_with('-') {
            return Some(PathBuf::from(arg));
        }
    }
    None
}

fn unknown_flag(args: &[String]) -> Option<&str> {
    let mut skip_next = false;
    for arg in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if arg == "--" {
            break;
        }
        if arg == "--play" {
            skip_next = true;
            continue;
        }
        if arg == "--setup" || arg.starts_with("--setup=") {
            continue;
        }
        if arg.starts_with('-')
            && !matches!(
                arg.as_str(),
                "-V" | "--version" | "-h" | "--help" | "--bar" | "--toggle" | "--mini"
            )
        {
            return Some(arg.as_str());
        }
    }
    None
}

fn run_tui(
    play_file: Option<PathBuf>,
    start_mini: bool,
    start_setup: Option<Option<String>>,
) -> i32 {
    if enable_raw_mode().is_err() {
        return 3;
    }
    redirect_stderr_to_log();
    let mut stdout = io::stdout();
    let _ = execute!(
        stdout,
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableFocusChange
    );

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let mut out = io::stdout();
        let _ = execute!(
            out,
            DisableFocusChange,
            DisableMouseCapture,
            LeaveAlternateScreen
        );
        restore_stderr_fd();
        default_hook(info);
    }));

    let Ok(mut terminal) = Terminal::new(CrosstermBackend::new(io::stdout())) else {
        let _ = disable_raw_mode();
        restore_stderr_fd();
        return 3;
    };

    let design = Design::for_session(std::env::var("XDG_RUNTIME_DIR").ok().as_deref());
    let mut screen = CassetteScreen::new(play_file, start_mini, &design);
    if let Some(service) = start_setup {
        screen.open_setup_wizard(service.as_deref());
    }
    let code = App::new(Header::new("Hayato").subtitle("Cassette"))
        .design(design)
        .screen(&mut screen)
        .run(&mut terminal)
        .unwrap_or(3);

    let _ = disable_raw_mode();
    let mut out = io::stdout();
    let _ = execute!(
        out,
        DisableFocusChange,
        DisableMouseCapture,
        LeaveAlternateScreen
    );
    restore_stderr_fd();
    code
}

fn is_mini_state() -> bool {
    let mode_path = runtime_dir().join("mode");
    if let Ok(text) = std::fs::read_to_string(mode_path) {
        return text.trim() == "mini";
    }
    load_config().mini_mode
}

fn toggle_window() {
    let mini = is_mini_state();
    match sway_ipc::window_state() {
        sway_ipc::WindowState::Visible => {
            let _ = sway_ipc::hide_to_scratchpad();
        }
        sway_ipc::WindowState::Hidden => {
            let _ = sway_ipc::show_from_scratchpad(mini);
        }
        sway_ipc::WindowState::Absent => {
            spawn_in_foot(mini, None, None);
        }
    }
}

fn spawn_in_foot(mini: bool, play_file: Option<&std::path::Path>, setup: Option<&Option<String>>) {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("hayato-cassette"));
    let mut cmd = Command::new("foot");
    cmd.args([
        "--app-id",
        sway_ipc::APP_ID,
        "--window-size-pixels",
        if mini && setup.is_none() {
            "560x300"
        } else {
            "1120x680"
        },
        "--",
    ])
    .arg(exe);
    if mini && setup.is_none() {
        cmd.arg("--mini");
    }
    if let Some(p) = play_file {
        cmd.arg("--play").arg(p);
    }
    if let Some(service) = setup {
        cmd.arg("--setup");
        if let Some(slug) = service {
            cmd.arg(slug);
        }
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let _ = cmd.spawn();
}

/// Waybar `custom/cassette` JSON payload (`<1 ms`, zero D-Bus).
fn bar_json() -> String {
    bar_json_from(NowPlayingFile::read_live().as_ref())
}

fn format_time(secs: u64) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

fn progress_bucket(position_secs: u64, duration_secs: u64) -> u64 {
    position_secs
        .min(duration_secs)
        .saturating_mul(100)
        .checked_div(duration_secs)
        .map_or(0, |pct| (pct / 5 * 5).min(100))
}

fn bar_json_from(now: Option<&NowPlayingFile>) -> String {
    let Some(now) = now.filter(|n| n.state != PlayState::Stopped && !n.title.is_empty()) else {
        return r#"{"class":"empty"}"#.to_string();
    };
    let (icon, state_word, class) = if now.state == PlayState::Playing {
        ("\u{f001}", "PLAYING", "playing")
    } else {
        ("\u{00b7}", "PAUSED", "paused")
    };
    let short_title = if now.title.chars().count() > 20 {
        format!("{}…", now.title.chars().take(19).collect::<String>())
    } else {
        now.title.clone()
    };
    let text = format!("{icon} {short_title}");
    let tooltip = format!(
        "<span alpha='50%'>╭─</span> <b>CASSETTE // {state_word}</b>\n\
         <span alpha='45%'>│</span> <span alpha='60%'>TRK</span>  {}\n\
         <span alpha='45%'>│</span> <span alpha='60%'>ART</span>  {}\n\
         <span alpha='45%'>│</span> <span alpha='60%'>SRC</span>  {} · {} / {}\n\
         <span alpha='45%'>│</span> <span alpha='65%'>[LMB] open · [RMB] play/pause · [SCR] next/prev</span>\n\
         <span alpha='50%'>╰─</span> <span alpha='65%'>Esc hides the window · q inside it quits</span>",
        escape_pango(&now.title),
        escape_pango(&now.artist),
        escape_pango(&now.codec_label),
        format_time(now.position_secs),
        format_time(now.duration_secs),
    );
    let pct_class = format!("p{}", progress_bucket(now.position_secs, now.duration_secs));
    serde_json::json!({
        "text": text,
        "tooltip": tooltip,
        "class": [class, pct_class],
    })
    .to_string()
}

fn escape_pango(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_now(state: PlayState, title: &str) -> NowPlayingFile {
        NowPlayingFile {
            pid: 1,
            state,
            title: title.to_string(),
            artist: "Artist".to_string(),
            album: "Album".to_string(),
            source_label: "LOCAL".to_string(),
            codec_label: "FLAC".to_string(),
            position_secs: 10,
            duration_secs: 120,
            volume_pct: 80,
        }
    }

    #[test]
    fn bar_json_formats_and_truncates_at_twenty_chars() {
        assert_eq!(bar_json_from(None), r#"{"class":"empty"}"#);
        let stopped = sample_now(PlayState::Stopped, "Song");
        assert_eq!(bar_json_from(Some(&stopped)), r#"{"class":"empty"}"#);

        let mut playing = sample_now(PlayState::Playing, "A Very Long Track Name & <Title>");
        playing.artist = "Artist & Co".to_string();
        let v: serde_json::Value = serde_json::from_str(&bar_json_from(Some(&playing))).unwrap();
        assert_eq!(v["class"], serde_json::json!(["playing", "p5"]));
        let text = v["text"].as_str().unwrap();
        assert!(text.starts_with("\u{f001} "));
        assert!(text.ends_with('…'));
        assert_eq!(text.chars().count(), 2 + 20);
        let tip = v["tooltip"].as_str().unwrap();
        assert!(tip.contains("CASSETTE // PLAYING"));
        assert!(tip.contains("[LMB] open · [RMB] play/pause · [SCR] next/prev"));
        assert!(
            tip.contains("q inside it quits"),
            "the bar must say how to quit"
        );

        let paused = sample_now(PlayState::Paused, "Short");
        let vp: serde_json::Value = serde_json::from_str(&bar_json_from(Some(&paused))).unwrap();
        assert_eq!(vp["class"], serde_json::json!(["paused", "p5"]));
        assert_eq!(vp["text"], "\u{00b7} Short");

        assert_eq!(progress_bucket(0, 0), 0);
        assert_eq!(progress_bucket(150, 120), 100);
    }

    #[test]
    fn unknown_flag_rejects_unrecognized_flags_without_launching() {
        let s = |v: &[&str]| v.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
        assert_eq!(unknown_flag(&s(&["--bar"])), None);
        assert_eq!(unknown_flag(&s(&["--setup"])), None);
        assert_eq!(unknown_flag(&s(&["--setup", "spotify"])), None);
        assert_eq!(unknown_flag(&s(&["--setup=local"])), None);
        assert_eq!(
            unknown_flag(&s(&["--mini", "--play", "-odd-name.flac"])),
            None
        );
        assert_eq!(unknown_flag(&s(&["--unknown"])), Some("--unknown"));
        assert_eq!(parse_setup_flag(&s(&["--setup"])), Some(None));
        assert_eq!(
            parse_setup_flag(&s(&["--setup", "spotify"])),
            Some(Some("spotify".to_string()))
        );
        assert_eq!(
            parse_setup_flag(&s(&["--setup=local"])),
            Some(Some("local".to_string()))
        );
        assert_eq!(parse_play_file(&s(&["--setup", "spotify"])), None);
    }
}
