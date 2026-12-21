//! `hayato-streaming` — Hayato Streaming Studio (TUI + CLI).
//!
//! Reuses [`hayato_ui::term`] (single source of truth for raw mode, Kitty
//! keyboard pop, panic/signal termios restore) and [`hayato_ui::launch`]
//! (anti-nesting `HAYATO_UI=1` guard + `foot` spawn with stderr preserved).

use std::io::{self, IsTerminal};

use hayato_streaming::cli::USAGE;
use hayato_streaming::screen::STUDIO_SIZE;
use hayato_streaming::{run_tui, store, subtitles};
use hayato_ui::Design;
use hayato_ui::launch::{should_spawn_foot, spawn_foot};
use hayato_ui::term::Session as TerminalSession;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

fn self_test() -> Result<(), String> {
    let mut st = store::StoredState::default();
    st.record_subtitle_status(
        "demo.mkv",
        "self-test-id",
        "Demo.1080p",
        store::SubtitleTryStatus::Applied,
        0,
    );
    let json = serde_json::to_string(&st).map_err(|e| format!("serialize state: {e}"))?;
    let back: store::StoredState =
        serde_json::from_str(&json).map_err(|e| format!("deserialize state: {e}"))?;
    if back.subtitle_status("demo.mkv", "self-test-id") != Some(store::SubtitleTryStatus::Applied) {
        return Err("subtitle history round-trip failed".into());
    }
    let srt = subtitles::srt::vtt_to_srt("WEBVTT\n\n00:01.000 --> 00:02.000\nOk\n");
    if !srt.contains("00:00:01,000 --> 00:00:02,000") {
        return Err("vtt_to_srt smoke check failed".into());
    }
    Ok(())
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
        match self_test() {
            Ok(()) => {
                println!("ok");
                return;
            }
            Err(err) => {
                eprintln!("hayato-streaming: self-test failed: {err}");
                std::process::exit(1);
            }
        }
    }
    let tui_mode = hayato_streaming::parse_tui_args(&args).is_some();
    if !tui_mode {
        std::process::exit(hayato_streaming::run_cli(&args));
    }
    if should_spawn_foot(io::stdout().is_terminal()) {
        let exe = std::env::current_exe().unwrap_or_else(|_| "hayato-streaming".into());
        let mut child_args = vec!["tui".to_string()];
        if let Some(Some(path)) = hayato_streaming::parse_tui_args(&args) {
            child_args.push("--file".to_string());
            child_args.push(path);
        }
        if let Err(err) = spawn_foot("hayato-studio", Some(STUDIO_SIZE), &exe, &child_args) {
            eprintln!("hayato-streaming: cannot open foot window: {err}");
            std::process::exit(3);
        }
        return;
    }
    let session = match TerminalSession::enter() {
        Ok(session) => session,
        Err(error) => {
            eprintln!("hayato-streaming: cannot use this terminal: {error}");
            std::process::exit(3);
        }
    };
    // Let SIGHUP/SIGTERM/SIGINT unwind so `Drop` stops the TV and ffmpeg cleanly.
    hayato_ui::term::enable_graceful_shutdown();
    let mut terminal = match Terminal::new(CrosstermBackend::new(io::stdout())) {
        Ok(terminal) => terminal,
        Err(error) => {
            eprintln!("hayato-streaming: cannot size this terminal: {error}");
            drop(session);
            std::process::exit(3);
        }
    };
    let design = Design::for_session(std::env::var("XDG_RUNTIME_DIR").ok().as_deref());
    let code = match run_tui(&mut terminal, &design, &args) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("hayato-streaming: {error}");
            3
        }
    };
    drop(session);
    std::process::exit(code);
}
