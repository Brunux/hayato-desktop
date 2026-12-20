//! `hayato-steam` — Hayato Steam Downloader Studio.
//!
//! Reuses [`hayato_ui::term`] (single source of truth for raw mode, Kitty
//! keyboard pop, panic/signal termios restore) and [`hayato_ui::launch`]
//! (anti-nesting `HAYATO_UI=1` guard + `foot` spawn with stderr preserved).

use std::io::{self, IsTerminal};

use hayato_steam::{parse, run_tui, store, version};
use hayato_ui::Design;
use hayato_ui::launch::{should_spawn_foot, spawn_foot};
use hayato_ui::term::Session as TerminalSession;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

const USAGE: &str = "\
usage: hayato-steam [--self-test] [--version] [--help]
       Opens the Steam Downloader Studio (PICS lookup, QR sign-in, depot download).";

const STUDIO_SIZE: (u16, u16) = (1140, 740);

fn self_test() -> Result<(), String> {
    let parsed = parse::parse_app_id("https://store.steampowered.com/app/480/Spacewar/")?;
    if parsed != 480 {
        return Err(format!("expected app id 480, got {parsed}"));
    }
    let acc = store::SteamAccount::new("check", "token");
    let json = serde_json::to_string(&acc).map_err(|e| format!("encode account: {e}"))?;
    let back: store::SteamAccount =
        serde_json::from_str(&json).map_err(|e| format!("decode account: {e}"))?;
    if back != acc {
        return Err("SteamAccount round-trip mismatch".into());
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("{}", version());
        return;
    }
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "hayato-steam {} — download Steam depots into ~/Downloads/steam",
            version()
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
                eprintln!("hayato-steam: self-test failed: {err}");
                std::process::exit(1);
            }
        }
    }
    if should_spawn_foot(io::stdout().is_terminal()) {
        let exe = std::env::current_exe().unwrap_or_else(|_| "hayato-steam".into());
        if let Err(err) = spawn_foot("hayato-studio", Some(STUDIO_SIZE), &exe, &args) {
            eprintln!("hayato-steam: cannot open foot window: {err}");
            std::process::exit(3);
        }
        return;
    }
    let session = match TerminalSession::enter() {
        Ok(session) => session,
        Err(error) => {
            eprintln!("hayato-steam: cannot use this terminal: {error}");
            std::process::exit(3);
        }
    };
    let mut terminal = match Terminal::new(CrosstermBackend::new(io::stdout())) {
        Ok(terminal) => terminal,
        Err(error) => {
            eprintln!("hayato-steam: cannot size this terminal: {error}");
            drop(session);
            std::process::exit(3);
        }
    };
    let design = Design::for_session(std::env::var("XDG_RUNTIME_DIR").ok().as_deref());
    let code = match run_tui(&mut terminal, &design) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("hayato-steam: {error}");
            3
        }
    };
    drop(session);
    std::process::exit(code);
}
