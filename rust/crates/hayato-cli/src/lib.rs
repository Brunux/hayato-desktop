//! `hayato`, the session's multi-call binary.
#![allow(clippy::collapsible_if)]
#![allow(clippy::let_and_return)]
#![allow(clippy::manual_strip)]
#![allow(unused_imports)]
#![allow(dead_code)]

//!
//! One binary answers to every name the session calls it by (`hayato menu`,
//! `hayato-files`, …), decides where it should run, and owns the terminal and the
//! error story in one place. The commands themselves arrive in later specs; the
//! shape they plug into is this file.
//!
//! ```text
//! hayato menu            the session menu     (spec 007)
//! hayato menu palette    every row, ranked    (spec 007; 012 adds the apps)
//! hayato ask [question]  one question to the default agent (spec 007)
//! hayato menu files      the file list         (spec 009)
//! hayato menu find       every file, as it walks (spec 009)
//! hayato menu grep       inside the files      (spec 009)
//! hayato open PATH       the one opener        (spec 009)
//! hayato --help          the table above, from the same data check-system reads
//! hayato --version       the repository's VERSION, compiled in
//! ```
//!
//! Exit codes are the shell's contract (spec 001 §Design): `0` did something,
//! `1` Escape (nothing happened), `2` usage, `3` the action failed and the
//! reason was already shown - so `|| exit 0` in a binding stays correct.

#![allow(clippy::new_without_default)]
#![allow(clippy::vec_init_then_push)]
#![allow(clippy::question_mark)]
#![allow(unused_variables)]
#![allow(clippy::needless_return)]
#![allow(clippy::useless_format)]
#![allow(clippy::let_unit_value)]
#![allow(clippy::needless_borrows_for_generic_args)]
#![allow(clippy::unnecessary_sort_by)]
#![allow(unused_mut)]
pub mod ask;
pub mod command;
pub mod files;
pub mod gamepad;
pub mod greeter;
pub mod host;
pub mod installer;
pub mod mcp;
pub mod menu;
mod notify;
pub mod padmap;
pub mod paths;
pub mod system;
pub mod task_cmd;
pub mod term;
mod theme;
pub mod tools;
pub mod version;

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::time::Duration;

use hayato_ui::app::exit::FAILED as EXIT_FAILED;
use hayato_ui::app::exit::{OK as EXIT_OK, USAGE as EXIT_USAGE};
use hayato_ui::{App, Design, FailureScreen, Header, KeyHint, Screen};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use command::{COMMANDS, ResolveError, Resolved};
use host::{Env, Launch};

/// Why a command could not do what it was asked, in the two lines the card
/// shows: the summary says what failed, the detail says what to do about it.
pub struct Failure {
    pub summary: String,
    pub detail: String,
}

impl Failure {
    pub fn new(summary: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            summary: summary.into(),
            detail: detail.into(),
        }
    }
}

/// The whole process, with everything it reads injected so the tests can drive
/// it without a session.
pub fn run(argv: Vec<String>, env: &Env) -> i32 {
    let argv0 = argv
        .first()
        .cloned()
        .unwrap_or_else(|| "hayato".to_string());
    let args: Vec<String> = argv.iter().skip(1).cloned().collect();

    // The headless task runner: a menu starts a slow action by spawning
    // `hayato --task-run <id>` detached. It has no terminal and no window, so it
    // is dispatched before the command table and never enters the terminal.
    if args.first().map(String::as_str) == Some("--task-run") {
        let id = args.get(1).cloned().unwrap_or_default();
        return task_cmd::run(&id);
    }
    // The Ask task's child (spec 007): the agent, once, in its own group. It
    // is what the runner above starts, so it has no terminal either.
    if args.first().map(String::as_str) == Some("--ask-run") {
        return ask::run(&args[1..]);
    }

    if let Some(code) = global(&args) {
        return code;
    }

    let resolved = match command::resolve(&argv0, &args) {
        Ok(resolved) => resolved,
        Err(ResolveError::NoCommand) => {
            eprintln!("hayato {}", version::version());
            eprintln!("usage: hayato <command> [args]");
            eprintln!();
            print_commands(&mut io::stderr());
            return EXIT_USAGE;
        }
        Err(ResolveError::Unknown(name)) => {
            eprintln!("hayato: unknown command '{name}'");
            print_commands(&mut io::stderr());
            return EXIT_USAGE;
        }
    };

    if let Some(code) = query(&resolved) {
        return code;
    }

    match host::plan(&resolved, env) {
        Launch::Direct => run_direct(&resolved),
        Launch::Inline => run_inline(&resolved),
        Launch::Spawn { program, args, .. } => match host::spawn(&program, &args) {
            Ok(()) => EXIT_OK,
            Err(error) => {
                eprintln!("hayato: cannot open a window with {program}: {error}");
                eprintln!("hayato: run it inside a terminal with HAYATO_UI=1 to see the reason");
                EXIT_FAILED
            }
        },
        Launch::NoTerminal => {
            eprintln!("hayato {}: no terminal to draw in", resolved.spec.path);
            eprintln!("hayato: run it in a terminal, or from the session where `foot` exists");
            EXIT_FAILED
        }
    }
}

/// The flags that never resolve to a command: they are how a person (or
/// `check-system.sh`) reads the table without starting a UI.
fn global(args: &[String]) -> Option<i32> {
    let first = args.first().map(String::as_str)?;
    match first {
        "-V" | "--version" => {
            println!("{}", version::version());
            Some(EXIT_OK)
        }
        "-h" | "--help" => {
            let mut out = io::stdout();
            let _ = writeln!(out, "hayato {} - the Hayato session UI", version::version());
            let _ = writeln!(out);
            let _ = writeln!(out, "usage: hayato <command> [args]");
            let _ = writeln!(out, "       <symlink name> [args]");
            let _ = writeln!(out);
            print_commands(&mut out);
            let _ = writeln!(out);
            let _ = writeln!(out, "options:");
            let _ = writeln!(out, "  -h, --help      this list");
            let _ = writeln!(
                out,
                "  -V, --version   the version this image was built with"
            );
            let _ = writeln!(
                out,
                "  --glyphs        the codepoints the windows draw, one per line"
            );
            let _ = writeln!(
                out,
                "  --glyph-font    the font the TUI alphabet was filtered against"
            );
            let _ = writeln!(
                out,
                "  --symlinks      the names the session calls this binary by"
            );
            let _ = writeln!(
                out,
                "  --icon-names    the theme pictures a card can ask for, one per line"
            );
            Some(EXIT_OK)
        }
        // The codepoints the widgets draw, so `check-system.sh` can ask a font
        // for each one. A box-drawing glyph no font has is a hole in the frame
        // that logs nothing, which is why the list travels with the binary.
        //
        // Two alphabets, one list: the frame's box-drawing characters and the
        // Nerd Font names a row's picture comes from (spec 003). The name beside
        // a codepoint is what the report calls a hole.
        "--glyphs" => {
            let mut out = io::stdout();
            let mut seen = BTreeMap::new();
            for glyph in hayato_ui::GLYPHS {
                seen.insert(*glyph as u32, "frame");
            }
            for glyph in hayato_ui::Glyph::all() {
                if let Some(ch) = glyph.codepoint() {
                    seen.entry(ch as u32).or_insert(glyph.name());
                }
            }
            for (codepoint, name) in seen {
                let _ = writeln!(out, "U+{codepoint:04X}\t{name}");
            }
            Some(EXIT_OK)
        }
        // The pin the alphabet was generated against, for the witness: the check
        // compares it with the font installed on the machine, because a font
        // upgrade that drops a codepoint turns that row into an empty box.
        "--glyph-font" => {
            let mut out = io::stdout();
            let _ = writeln!(out, "family={}", hayato_ui::glyphs::FONT_FAMILY);
            if !hayato_ui::glyphs::EXTRA_FAMILIES.is_empty() {
                let _ = writeln!(out, "extra={}", hayato_ui::glyphs::EXTRA_FAMILIES);
            }
            let _ = writeln!(out, "file={}", hayato_ui::glyphs::FONT_FILE);
            let _ = writeln!(out, "sha256={}", hayato_ui::glyphs::FONT_SHA256);
            let _ = writeln!(out, "nerd={}", hayato_ui::glyphs::NERD_VERSION);
            let _ = writeln!(out, "drawn={}", hayato_ui::glyphs::DRAWN);
            let _ = writeln!(out, "fallback={}", hayato_ui::glyphs::FALLBACK);
            for glyph in hayato_ui::Glyph::all() {
                if glyph.codepoint().is_none() {
                    let _ = writeln!(out, "text={} {}", glyph.name(), glyph.token());
                }
            }
            Some(EXIT_OK)
        }
        // The theme names a card can ask for (spec 006). `check-system.sh` asks
        // the installed Hayato theme for each one: a name the binary draws and
        // the theme lacks is a notification that logs nothing and draws nothing.
        "--icon-names" => {
            let mut out = io::stdout();
            let names: std::collections::BTreeSet<&str> = hayato_ui::card::names().collect();
            for name in names {
                let _ = writeln!(out, "{name}");
            }
            Some(EXIT_OK)
        }
        // Machine-readable, for the witness: the links the installer creates
        // today, from the same table `--help` prints.
        "--symlinks" => {
            let mut out = io::stdout();
            for (name, path) in command::installed_symlinks() {
                let _ = writeln!(out, "{name}\t{path}");
            }
            Some(EXIT_OK)
        }
        _ => None,
    }
}

/// A question a command answers on stdout without a window: what
/// `check-system.sh` or waybar reads. It is decided before the host, because
/// from the session the host would open a `foot` for a line of text.
fn query(resolved: &Resolved) -> Option<i32> {
    let args: Vec<&str> = resolved.args.iter().map(String::as_str).collect();
    match (resolved.spec.path, args.as_slice()) {
        ("menu", ["--rows"]) | ("menu all", ["--rows"]) | ("menu palette", ["--rows"]) => {
            let surface = if resolved.spec.path == "menu" {
                menu::Surface::Root
            } else {
                menu::Surface::All
            };
            // `key<TAB>group<TAB>label<TAB>runs`, in the order the menu draws them.
            // The table alone, not this machine's context: the check compares rows,
            // and a row's detail (which agent it starts) is not part of what it is.
            let mut out = io::stdout();
            for entry in menu::entries(surface, &menu::Context::default()) {
                let _ = writeln!(
                    out,
                    "{}\t{}\t{}\t{}",
                    entry.key,
                    entry.group.label(),
                    entry.label,
                    menu::runs(entry.action)
                );
            }
            Some(EXIT_OK)
        }
        ("menu", ["--rows", "--all"])
        | ("menu", ["--all", "--rows"])
        | ("menu all", ["--rows", "--all"]) => {
            let mut out = io::stdout();
            for item in menu::indexed_entries(&menu::Context::default()) {
                let _ = writeln!(
                    out,
                    "{}\t{}\t{}\t{}",
                    item.key,
                    item.group_label,
                    item.label,
                    menu::runs(item.action)
                );
            }
            Some(EXIT_OK)
        }
        // Streaming ships as its own standalone binary (`hayato-streaming`) so
        // editing DLNA/subtitles never recompiles `hayato-cli`. `exec` hands
        // off before `hayato-cli` touches the terminal or opens a window.
        ("streaming", _) => Some(hayato_ui::launch::exec_tool(
            "hayato-streaming",
            &resolved.args,
            EXIT_FAILED,
        )),
        ("menu steam", _) => Some(hayato_ui::launch::exec_tool(
            "hayato-steam",
            &resolved.args,
            EXIT_FAILED,
        )),
        ("capture", _) | ("menu capture", _) if args.contains(&"--rows") => {
            let tab = system::capture_hub::parse_tab_arg(&resolved.args);
            let mut out = io::stdout();
            for (key, label, detail) in system::capture_hub::rows(tab) {
                let _ = writeln!(out, "{key}\t{label}\t{detail}");
            }
            Some(EXIT_OK)
        }
        ("menu games", ["--rows"]) => {
            for row in system::games::rows() {
                println!("{row}");
            }
            Some(EXIT_OK)
        }
        ("menu controller", ["--rows"]) => {
            for row in system::pad::rows() {
                println!("{row}");
            }
            Some(EXIT_OK)
        }
        ("menu display", ["--status"] | ["status"]) => {
            println!("{}", system::display::status());
            Some(EXIT_OK)
        }
        ("menu display", ["--panel-on", "--command"] | ["--command"]) => {
            println!("{}", system::display::panel_on_command());
            Some(EXIT_OK)
        }
        ("menu display", ["--panel-on"]) => match system::display::panel_on() {
            Ok(()) => Some(EXIT_OK),
            Err(err) => {
                eprintln!("{err}");
                Some(EXIT_FAILED)
            }
        },
        ("menu display", ["--hotplug-check"]) => {
            println!("{}", system::display::hotplug_check());
            Some(EXIT_OK)
        }
        ("menu display", ["--apply-mirror"]) => {
            match system::display::apply_mirror_and_remember() {
                Ok(()) => Some(EXIT_OK),
                Err(err) => {
                    eprintln!("{err}");
                    Some(EXIT_FAILED)
                }
            }
        }
        ("menu display", ["--rows"]) => {
            let mut out = io::stdout();
            for (key, label, detail) in system::display::rows() {
                let _ = writeln!(out, "{key}\t{label}\t{detail}");
            }
            Some(EXIT_OK)
        }
        ("menu vnc", ["status", "--bar"] | ["--status", "--bar"]) => {
            println!("{}", system::vnc::status_bar());
            Some(EXIT_OK)
        }
        ("menu vnc", ["status"] | ["--status"]) => {
            println!("{}", system::vnc::status());
            Some(EXIT_OK)
        }
        ("menu vnc", ["start"]) => match system::vnc::start(system::vnc::Mode::View) {
            Ok(()) => Some(EXIT_OK),
            Err(err) => {
                eprintln!("{err}");
                Some(EXIT_FAILED)
            }
        },
        ("menu vnc", ["control"]) => match system::vnc::start(system::vnc::Mode::Control) {
            Ok(()) => Some(EXIT_OK),
            Err(err) => {
                eprintln!("{err}");
                Some(EXIT_FAILED)
            }
        },
        ("menu vnc", ["stop"]) => match system::vnc::stop() {
            Ok(()) => Some(EXIT_OK),
            Err(err) => {
                eprintln!("{err}");
                Some(EXIT_FAILED)
            }
        },
        ("menu vnc", ["--command"]) => {
            println!(
                "view: {}",
                system::vnc::command_line(system::vnc::Mode::View).join(" ")
            );
            println!(
                "control: {}",
                system::vnc::command_line(system::vnc::Mode::Control).join(" ")
            );
            println!("{}", system::vnc::tunnel_command());
            Some(EXIT_OK)
        }
        ("menu bluetooth", ["status"] | ["--status"]) => {
            println!("{}", system::bluetooth::status());
            Some(EXIT_OK)
        }
        ("menu vpn", ["status"] | ["--status"]) => {
            println!("{}", system::vpn::status());
            Some(EXIT_OK)
        }
        ("menu vpn", ["bar"] | ["--bar"]) => {
            println!("{}", system::vpn::bar_json());
            Some(EXIT_OK)
        }
        ("menu vpn", ["disconnect"] | ["--disconnect"]) => Some(system::vpn::disconnect_active()),
        ("menu format" | "menu swap", ["--candidates"]) => {
            let mut out = io::stdout();
            for d in system::disk::candidates_from_machine() {
                let _ = writeln!(out, "{}", d.dev());
            }
            Some(EXIT_OK)
        }
        ("menu swap", ["--status"] | ["status"]) => {
            println!("{}", system::swap::Status::from_machine().line());
            Some(EXIT_OK)
        }
        ("menu settings", ["--rows"]) => {
            let mut out = io::stdout();
            for (key, label, runs) in system::settings::rows() {
                let _ = writeln!(out, "{key}\t{label}\t{runs}");
            }
            Some(EXIT_OK)
        }
        ("menu settings", ["--sections"]) => {
            let mut out = io::stdout();
            for (key, label, detail) in system::settings::sections() {
                let _ = writeln!(out, "{key}\t{label}\t{detail}");
            }
            Some(EXIT_OK)
        }
        ("menu settings", ["--status"] | ["status"]) => {
            println!("{}", system::settings::status());
            Some(EXIT_OK)
        }
        // The recorder's state and the exact argv the menu runs, so a check
        // can prove Stop signals wf-recorder itself and that no card is drawn
        // into the file. `--start` and `--stop-wait` are the detached halves
        // the window re-executes; the rest is read-only.
        ("menu capture", ["--status"] | ["status"]) => {
            println!("{}", system::capture::status());
            Some(EXIT_OK)
        }
        ("menu capture", ["--start", rest @ ..]) => {
            let area = rest.first().is_some_and(|arg| *arg == "area");
            Some(system::capture::start_headless(area))
        }
        ("menu capture", ["--stop-wait", pid, file]) => match pid.parse::<u32>() {
            Ok(pid) => Some(system::capture::stop_wait(pid, file)),
            Err(_) => {
                eprintln!("not a pid: {pid}");
                Some(EXIT_FAILED)
            }
        },
        ("menu capture", ["--argv", file, rest @ ..]) => {
            let geometry = rest
                .first()
                .copied()
                .filter(|geometry| !geometry.is_empty());
            for arg in system::capture::recorder_argv(std::path::Path::new(file), geometry, None) {
                println!("{arg}");
            }
            Some(EXIT_OK)
        }
        ("menu keys", ["--rows"]) => {
            let mut out = io::stdout();
            for b in system::keys::rows() {
                let _ = writeln!(
                    out,
                    "{}\t{}\t{}\t{}",
                    b.keys, b.description, b.command, b.category
                );
            }
            Some(EXIT_OK)
        }
        ("menu about", ["--views"]) => {
            let mut out = io::stdout();
            for (key, title, cmd) in system::about::views() {
                let _ = writeln!(out, "{key}\t{title}\t{cmd}");
            }
            Some(EXIT_OK)
        }
        ("menu net", ["--status"] | ["status"]) => {
            println!("{}", system::net::status_json());
            Some(EXIT_OK)
        }
        ("menu net", ["--portal"] | ["portal"]) => {
            println!(
                "{}",
                system::portal::portal_url().unwrap_or_else(|| "none".to_string())
            );
            Some(EXIT_OK)
        }
        ("menu clean", ["--dry-run"] | ["dry-run"]) => {
            system::clean::dry_run();
            Some(EXIT_OK)
        }
        ("menu files", _) if resolved.args.iter().any(|a| a == "--rows" || a == "rows") => {
            let tab =
                files::hub::parse_tab_arg(&resolved.args).unwrap_or(files::hub::FilesTab::Browse);
            let mut out = io::stdout();
            for label in files::hub::rows(tab) {
                let _ = writeln!(out, "{}\t{label}", tab.slug());
            }
            Some(EXIT_OK)
        }
        ("menu places", ["--rows"] | ["rows"]) => {
            let mut out = io::stdout();
            for (key, label, target) in system::places::rows() {
                let _ = writeln!(out, "{key}\t{label}\t{target}");
            }
            Some(EXIT_OK)
        }
        ("menu places", ["--bar"] | ["bar"]) => {
            println!("{}", system::places::bar_json());
            Some(EXIT_OK)
        }
        // Run region capture (slurp + grim + OCR/QR) *before* spawning the
        // floating foot window so the popup never blocks the screen during selection.
        ("menu lens", []) => Some(system::lens::capture_and_launch(false)),
        ("menu lens", ["--detach"]) => Some(system::lens::detach_capture()),
        ("menu lens", ["--after-menu"]) => Some(system::lens::capture_and_launch(true)),
        ("share", _) if resolved.args.iter().any(|a| a == "--rows" || a == "rows") => {
            let tab = system::share_hub::parse_tab_arg(&resolved.args)
                .unwrap_or(system::share_hub::ShareTab::Send);
            let mut out = io::stdout();
            for label in system::share_hub::rows(tab) {
                let _ = writeln!(out, "{}\t{label}", tab.slug());
            }
            Some(EXIT_OK)
        }
        ("share", _) => system::share::try_capture_stdin(&resolved.args),
        ("connect", _) => system::connect::try_query(&resolved.args),
        ("sysmon", ["--bar"] | ["bar"]) => {
            println!("{}", system::sysmon::bar_json());
            Some(EXIT_OK)
        }
        ("menu studio", _) => system::studio::try_query(&resolved.args),
        ("menu notes", ["--rows"] | ["rows"]) => {
            let mut out = io::stdout();
            for (key, label, detail) in system::notes::rows() {
                let _ = writeln!(out, "{key}\t{label}\t{detail}");
            }
            Some(EXIT_OK)
        }
        ("menu notes", ["--dir"] | ["dir"]) => {
            println!("{}", system::notes::notes_dir().display());
            Some(EXIT_OK)
        }
        ("menu software", _) if resolved.args.iter().any(|a| a == "--rows" || a == "rows") => {
            let tab = system::software::parse_tab_arg(&resolved.args)
                .unwrap_or(system::software::Tab::Discover);
            let mut out = io::stdout();
            for label in system::software::rows(tab) {
                let _ = writeln!(out, "{}\t{label}", tab.slug());
            }
            Some(EXIT_OK)
        }
        ("menu agents", _) if resolved.args.iter().any(|a| a == "--rows" || a == "rows") => {
            let tab = system::agents_hub::parse_tab_arg(&resolved.args)
                .unwrap_or(system::agents_hub::AgentsTab::Agents);
            let mut out = io::stdout();
            for label in system::agents_hub::rows(tab) {
                let _ = writeln!(out, "{}\t{label}", tab.slug());
            }
            Some(EXIT_OK)
        }
        ("menu agents", ["--default"]) => Some(system::agents::cli_default()),
        ("menu agents", ["--env", agent, account]) => Some(system::agents::cli_env(agent, account)),
        ("menu agents", ["--new", agent]) => Some(system::agents::cli_new(agent)),
        ("menu translate", ["--languages"]) => {
            system::translate::print_languages();
            Some(EXIT_OK)
        }
        ("menu translate", ["--target-name"]) => {
            system::translate::print_target_name();
            Some(EXIT_OK)
        }
        ("menu translate", []) => Some(system::translate::run_translate()),
        ("menu theme", ["--list"] | ["list"]) => {
            system::theme_picker::print_list();
            Some(EXIT_OK)
        }
        ("menu theme", ["--current"] | ["current"]) => {
            system::theme_picker::print_current();
            Some(EXIT_OK)
        }
        ("menu theme", ["--rows"] | ["rows"]) => {
            let mut out = io::stdout();
            for (key, label, detail) in system::theme_picker::rows() {
                let _ = writeln!(out, "{key}\t{label}\t{detail}");
            }
            Some(EXIT_OK)
        }
        ("menu setup", ["--status"] | ["status"]) => {
            println!("{}", system::setup::status_summary());
            Some(EXIT_OK)
        }
        ("menu software", ["--status"] | ["status"]) => {
            println!("{}", system::software::status_summary());
            Some(EXIT_OK)
        }
        ("menu software", ["--updates"] | ["updates"]) => {
            system::software::print_updates();
            Some(EXIT_OK)
        }
        ("menu software", ["--search", q]) => {
            system::software::print_search(q);
            Some(EXIT_OK)
        }
        ("menu software", ["--cleanup-dry"] | ["cleanup-dry"]) => {
            system::clean::dry_run();
            Some(EXIT_OK)
        }
        ("installer", ["--check"] | ["check"]) => Some(installer::check()),
        ("installer", ["apply", ..]) => {
            let rest: Vec<String> = resolved.args.iter().skip(1).cloned().collect();
            Some(installer::apply(&rest))
        }
        ("greeter", _) => greeter::try_query(resolved),
        _ => None,
    }
}

fn print_commands(out: &mut impl Write) {
    let _ = writeln!(out, "commands:");
    for spec in COMMANDS {
        let _ = writeln!(out, "  {:<14} {}", spec.path, spec.summary);
    }
}

/// Draw in the terminal this process already has.
/// A command with no surface: it writes its files and says what it did, so it
/// runs where it was called - a `foot` window for a `mv` would steal the focus.
fn run_direct(resolved: &Resolved) -> i32 {
    match resolved.spec.path {
        "gamepad" => {
            if resolved
                .args
                .iter()
                .any(|arg| arg == "--help" || arg == "-h")
            {
                println!(
                    "hayato gamepad: a USB or Bluetooth pad as arrows, Enter and Escape for the framework windows"
                );
                EXIT_OK
            } else {
                gamepad::run()
            }
        }
        "theme" => theme::run(resolved),
        "notify" => notify::run(resolved),
        "quake" => system::quake::run(&resolved.args),
        "mcp" => mcp::run(resolved),
        "task stop" => task_cmd::stop(resolved),
        "open" => open_path(resolved),
        "menu dictate" => system::dictate::run(&resolved.args),
        "sysmon" => system::sysmon::run(&resolved.args),
        other => {
            eprintln!("hayato {other}: this command has no direct handler");
            EXIT_USAGE
        }
    }
}

fn run_inline(resolved: &Resolved) -> i32 {
    let session = match term::Session::enter() {
        Ok(session) => session,
        Err(error) => {
            eprintln!("hayato: cannot use this terminal: {error}");
            return EXIT_FAILED;
        }
    };
    let mut terminal = match Terminal::new(CrosstermBackend::new(io::stdout())) {
        Ok(terminal) => terminal,
        Err(error) => {
            eprintln!("hayato: cannot size this terminal: {error}");
            return EXIT_FAILED;
        }
    };
    let design = Design::for_session(std::env::var("XDG_RUNTIME_DIR").ok().as_deref());
    // The one place a panic can be forced on purpose: the acceptance test sets
    // `HAYATO_FORCE_PANIC=1` to prove the hook restores the cursor and the
    // alternate screen, so it has to happen while the terminal is in UI mode.
    if std::env::var_os("HAYATO_FORCE_PANIC").is_some() {
        panic!("HAYATO_FORCE_PANIC: the frame's panic path");
    }

    let code = match execute(resolved, &mut terminal, &design) {
        Ok(code) => code,
        Err(failure) => {
            show_failure(&mut terminal, &design, &failure);
            EXIT_FAILED
        }
    };

    // The terminal is restored by `session`'s Drop after `terminal` goes away.
    drop(session);
    code
}

fn execute(
    resolved: &Resolved,
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    design: &Design,
) -> Result<i32, Failure> {
    match resolved.spec.path {
        "menu" => session_menu(resolved, terminal, design, menu::Surface::Root),
        "menu power" => session_menu(resolved, terminal, design, menu::Surface::Root),
        "menu format" => system::format::menu(terminal, design),
        "menu swap" => system::swap::menu(terminal, design),
        "menu display" => system::display::menu_with_args(&resolved.args, terminal, design),
        "menu open" => files::open_ui::menu(&resolved.args, terminal, design),
        "menu tz" => system::tz::menu(terminal, design),
        "menu dns" => system::dns::menu(terminal, design),
        "menu vnc" => system::vnc::menu(terminal, design),
        "menu vpn" => system::vpn::menu(terminal, design),
        "menu settings" => system::settings::menu_with_args(&resolved.args, terminal, design),
        "menu ssh" => system::ssh::menu(terminal, design),
        "menu all" | "menu palette" => session_menu(resolved, terminal, design, menu::Surface::All),
        "ask" => session_menu(resolved, terminal, design, menu::Surface::Root),
        "menu files" => files_menu(resolved, terminal, design),
        "menu find" => {
            if resolved.args.is_empty() {
                let tabbed = Resolved {
                    spec: resolved.spec,
                    args: vec!["--tab".into(), "find".into()],
                };
                files_menu(&tabbed, terminal, design)
            } else {
                find_menu(resolved, terminal, design)
            }
        }
        "menu grep" => {
            if resolved.args.is_empty() {
                let tabbed = Resolved {
                    spec: resolved.spec,
                    args: vec!["--tab".into(), "contents".into()],
                };
                files_menu(&tabbed, terminal, design)
            } else {
                grep_menu(resolved, terminal, design)
            }
        }
        "menu games" => system::games::menu_with_args(&resolved.args, terminal, design),
        "menu steam" => Err(Failure::new(
            "hayato-steam runs as a standalone binary",
            "launch `hayato-steam` directly (handled before terminal init)",
        )),
        "menu controller" => system::pad::menu(terminal, design),
        "menu media" => system::media::menu(terminal, design),
        "menu notify" => system::notify::menu(terminal, design),
        "menu clip" => system::clip::menu(terminal, design),
        "menu emoji" => system::emoji::menu(terminal, design),
        "capture" | "menu capture" => system::capture_hub::menu(&resolved.args, terminal, design),
        "menu studio" => {
            let standalone = resolved
                .args
                .iter()
                .any(|a| matches!(a.as_str(), "--hud" | "--bar" | "--stop"));
            if standalone {
                system::studio::menu(&resolved.args, terminal, design)
            } else if resolved.args.iter().any(|a| a == "photo") {
                system::capture_hub::menu(&["--tab".into(), "camera".into()], terminal, design)
            } else {
                system::capture_hub::menu(&["--tab".into(), "record".into()], terminal, design)
            }
        }
        "menu qr" => {
            if resolved.args.is_empty() {
                system::share_hub::menu(&["--tab".into(), "qr".into()], terminal, design)
            } else {
                system::qr::menu_with_args(&resolved.args, terminal, design)
            }
        }
        "menu lens" => system::lens::menu(&resolved.args, terminal, design),
        "menu drop" => {
            if resolved.args.is_empty() {
                system::share_hub::menu(&["--tab".into(), "receive".into()], terminal, design)
            } else {
                system::drop::menu(&resolved.args, terminal, design)
            }
        }
        "streaming" => Err(Failure::new(
            "hayato-streaming runs as a standalone binary",
            "launch `hayato-streaming` directly (handled before terminal init)",
        )),
        "share" => system::share_hub::menu(&resolved.args, terminal, design),
        "connect" => {
            if resolved.args.is_empty() {
                system::share_hub::menu(&["--tab".into(), "phone".into()], terminal, design)
            } else {
                system::connect::menu(&resolved.args, terminal, design)
            }
        }
        "menu remind" => system::remind::menu(terminal, design),
        "menu calc" => system::calc::menu(terminal, design),
        "menu colour" => {
            if resolved.args.is_empty() {
                system::capture_hub::menu(&["--tab".into(), "colour".into()], terminal, design)
            } else {
                system::colour::menu(terminal, design)
            }
        }
        "menu audio" => system::audio::menu(terminal, design),
        "menu bluetooth" => system::bluetooth::menu(terminal, design),
        "menu apps" => system::apps::menu(terminal, design),
        "menu window" => system::window::menu(terminal, design),
        "menu run" => system::run::menu(terminal, design),
        "menu help" => system::help::menu(&resolved.args, terminal, design),
        "menu learn" => system::help::menu_tab(system::help::HelpTab::Manual, terminal, design),
        "menu keys" => system::help::menu_tab(system::help::HelpTab::Keys, terminal, design),
        "menu pkg" => system::software::menu_pkg_alias(&resolved.args, terminal, design),
        "menu software" => system::software::menu_with_args(&resolved.args, terminal, design),
        "menu dev" => system::dev::menu(terminal, design),
        "menu about" => system::help::menu_tab(system::help::HelpTab::About, terminal, design),
        "menu net" => system::net::menu(terminal, design),
        "menu notes" => system::notes::menu(terminal, design),
        "menu agents" => system::agents_hub::menu(&resolved.args, terminal, design),
        "agent-console" => system::agent_console::menu(&resolved.args, terminal, design),
        "menu places" => {
            if resolved.args.is_empty() {
                let tabbed = Resolved {
                    spec: resolved.spec,
                    args: vec!["--tab".into(), "places".into()],
                };
                files_menu(&tabbed, terminal, design)
            } else {
                system::places::menu_with_args(&resolved.args, terminal, design)
            }
        }
        "menu clean" => {
            system::software::menu_with_args(&["--tab".into(), "cleanup".into()], terminal, design)
        }
        "menu kill" => system::kill::menu(terminal, design),
        "menu download" => system::download::menu(terminal, design),
        "menu layout" => system::layout::menu(terminal, design),
        "menu file-actions" => system::file_actions::menu(&resolved.args, terminal, design),
        "menu translate" => system::translate::menu(&resolved.args, terminal, design),
        "menu dictate" => system::dictate::menu_with_args(&resolved.args),
        "menu theme" => system::theme_picker::menu(terminal, design),
        "menu greeter" => greeter::settings::menu(terminal, design),
        "menu setup" => system::setup::menu(&resolved.args, terminal, design),
        "menu welcome" => {
            if resolved.args.iter().any(|a| a == "--live") {
                system::live_welcome::menu(terminal, design)
            } else if resolved.args.iter().any(|a| a == "--briefing") {
                system::help::menu_tab(system::help::HelpTab::Tour, terminal, design)
            } else {
                system::setup::menu(&resolved.args, terminal, design)
            }
        }
        "task attach" => task_cmd::attach(resolved, terminal, design),
        "installer" => {
            let dry_run = resolved.args.iter().any(|a| a == "--dry-run");
            installer::menu(terminal, design, dry_run)
        }
        "greeter" => greeter::menu(&resolved.args, terminal, design),
        other => Err(Failure::new(
            format!("`{other}` is in the table but has no implementation"),
            "this is a bug: the command table and this match disagree",
        )),
    }
}

/// The root menu, the palette and the Ask strip: one window, three ways in.
///
/// Escape writes nothing - frecency is written on a launch, never on a look -
/// which is still the test for "a menu is a process, not a daemon". A chosen
/// row runs after the terminal is restored and the window is gone, in the
/// order `bar-menu`'s `exec` had.
fn session_menu(
    resolved: &Resolved,
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    design: &Design,
    surface: menu::Surface,
) -> Result<i32, Failure> {
    let asking = resolved.spec.path == "ask";
    let (filter, mut power) = if asking {
        (None, None)
    } else {
        menu_options(resolved)?
    };
    // `menu power` is `hayato-power`: the same screen, opened on the Power list
    // rather than on the root rows. An explicit `--power ACTION` still wins,
    // so `menu power --power reboot` opens that confirm directly.
    if resolved.spec.path == "menu power" && power.is_none() {
        power = Some(None);
    }
    let vars: BTreeMap<String, String> = std::env::vars().collect();
    let paths = paths::Paths::resolve(&vars).map_err(|error| {
        Failure::new("cannot find the session state directory", error.to_string())
    })?;
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "hayato".to_string());
    let setup = menu::screen::Setup {
        surface,
        context: menu::Context::from_vars(&vars),
        agent: ask::choose(&vars),
        ask: asking.then(|| resolved.args.join(" ")),
        filter,
        power,
        hibernate_gate: system::power::Hibernate::from_machine().refusal(),
        state: paths.state,
        exe,
        vars,
    };
    let state = setup.state.clone();
    let home = setup
        .vars
        .get("HOME")
        .cloned()
        .unwrap_or_else(|| "/".into());
    let mut screen = menu::screen::MenuScreen::new(setup);
    loop {
        let code = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut screen)
            .run(terminal)
            .map_err(|error| Failure::new("the terminal stopped answering", error.to_string()))?;
        match screen.chosen.take() {
            None => return Ok(code),
            Some(menu::screen::Picked::Run { key, argv }) => {
                if !argv.is_empty()
                    && let Ok(sub_resolved) = command::resolve(&argv[0], &argv[1..])
                    && should_run_inline_from_menu(&sub_resolved)
                {
                    menu::remember(&state, &key);
                    match execute(&sub_resolved, terminal, design) {
                        Ok(sub_code) if sub_code == hayato_ui::app::exit::ESCAPE => {
                            screen.clear_filter();
                            continue;
                        }
                        Ok(sub_code) => return Ok(sub_code),
                        Err(failure) => {
                            show_failure(terminal, design, &failure);
                            return Ok(EXIT_FAILED);
                        }
                    }
                }
                return act(menu::screen::Picked::Run { key, argv }, &state, &home);
            }
            Some(picked) => return act(picked, &state, &home),
        }
    }
}

/// Only `Pick` surfaces match the `900×600` menu host cleanly; `Compact`,
/// `Studio`, `Wide`, and `Full` surfaces must spawn their own sized window
/// at Frame 0 instead of getting squeezed into Menu's `900×600` frame.
fn should_run_inline_from_menu(resolved: &Resolved) -> bool {
    matches!(resolved.spec.shape, command::Shape::Pick)
        && !matches!(
            resolved.spec.path,
            "menu"
                | "menu all"
                | "menu palette"
                | "ask"
                | "capture"
                | "menu capture"
                | "menu studio"
                | "menu lens"
                | "menu translate"
                | "menu dictate"
        )
}

type PowerOpen = Option<Option<menu::SessionAction>>;

/// `--filter TEXT` (the filter already typed) and `--power [ACTION]` (the
/// Power list, or one action's confirm with Cancel selected): the two ways
/// `hayato mcp` opens this window for the person (spec 008).
fn menu_options(resolved: &Resolved) -> Result<(Option<String>, PowerOpen), Failure> {
    let unknown = |word: &str| {
        Failure::new(
            format!("`{word}` is not something this menu knows"),
            format!(
                "try: hayato {} [--filter TEXT] [--power [logout|reboot|poweroff]]",
                resolved.spec.path
            ),
        )
    };
    let (mut filter, mut power) = (None, None);
    let mut words = resolved.args.iter().peekable();
    while let Some(word) = words.next() {
        match word.as_str() {
            "--filter" => match words.next() {
                Some(text) => filter = Some(text.clone()),
                None => return Err(unknown("--filter")),
            },
            "--power" => {
                let action = match words.peek().map(|w| w.as_str()) {
                    Some("logout") => Some(menu::SessionAction::Logout),
                    Some("reboot") => Some(menu::SessionAction::Reboot),
                    Some("poweroff") => Some(menu::SessionAction::Poweroff),
                    _ => None,
                };
                if action.is_some() {
                    words.next();
                }
                power = Some(action);
            }
            other => return Err(unknown(other)),
        }
    }
    Ok((filter, power))
}

/// Do what the window chose. Everything here is a value from the table: a
/// program and its words, or one of the three things the menu does itself.
fn act(picked: menu::screen::Picked, state: &std::path::Path, home: &str) -> Result<i32, Failure> {
    use menu::screen::Picked;
    match picked {
        Picked::Run { key, argv } => match menu::spawn_detached(&argv, home) {
            Ok(()) => {
                menu::remember(state, &key);
                Ok(EXIT_OK)
            }
            Err(error) => {
                // The window is already gone, so the reason goes on a card.
                let _ = hayato_ui::Card::new("Menu")
                    .body(format!("Could not start {}: {error}", argv[0]))
                    .urgency(hayato_ui::Urgency::Critical)
                    .send();
                Ok(EXIT_FAILED)
            }
        },
        Picked::Password { key } => {
            menu::remember(state, &key);
            // The secret card copies the value and names only the label, so
            // mako's history never holds the password (spec 006).
            let sent = menu::password().map(|value| {
                let card = hayato_ui::Card::secret("a new password", &value);
                let copied = card.urgency_level() != hayato_ui::Urgency::Critical;
                let _ = card.send();
                copied
            });
            match sent {
                Ok(true) => Ok(EXIT_OK),
                Ok(false) => Ok(EXIT_FAILED),
                Err(error) => {
                    let _ = hayato_ui::Card::new("Password")
                        .body(format!("No password was copied: {error}"))
                        .urgency(hayato_ui::Urgency::Critical)
                        .send();
                    Ok(EXIT_FAILED)
                }
            }
        }
        Picked::Session(action) => Ok(if menu::run_session(action) {
            EXIT_OK
        } else {
            EXIT_FAILED
        }),
    }
}

/// `hayato open PATH` (`hayato-view`): the opener table for one path, and the
/// program it names takes this process's place, the way the script's `exec`
/// did - GIO and `xdg-open` see the viewer, not a launcher that exited.
fn open_path(resolved: &Resolved) -> i32 {
    let usage = || {
        eprintln!("usage: hayato open PATH   (or hayato-view PATH, or a file:// URI)");
        EXIT_USAGE
    };
    let words: Vec<&String> = resolved
        .args
        .iter()
        .filter(|a| a.as_str() != "--")
        .collect();
    let [arg] = words.as_slice() else {
        return usage();
    };
    let cwd = std::env::current_dir().unwrap_or_else(|_| "/".into());
    let Some(path) = files::open::path_from_arg(arg, &cwd) else {
        return usage();
    };
    let tools = files::open::System::from_env();
    match files::open::resolve(&path, files::open::is_text(&path), &tools) {
        Ok(files::open::Resolve::Launch(plan)) => {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
            if plan.image_hint {
                files::image_hint(&home);
            }
            use std::os::unix::process::CommandExt;
            let mut command = std::process::Command::new(&plan.argv[0]);
            if let Some((key, value)) = system::doc_tools::dark_env(&plan.argv[0]) {
                command.env(key, value);
            }
            let error = command.args(&plan.argv[1..]).exec();
            files::refuse(&path, &format!("Could not start {}: {error}", plan.argv[0]));
            EXIT_FAILED
        }
        Ok(files::open::Resolve::Router(_)) => {
            let exe = files::self_exe();
            let shown = path.display().to_string();
            use std::os::unix::process::CommandExt;
            let error = std::process::Command::new(&exe)
                .args(["menu", "open", "--", &shown])
                .exec();
            files::refuse(&path, &format!("Could not start {exe}: {error}"));
            EXIT_FAILED
        }
        Err(refusal) => {
            files::refuse(&path, refusal.message());
            EXIT_FAILED
        }
    }
}

/// The session's home and state, for the three file surfaces.
fn file_paths() -> Result<(std::path::PathBuf, std::path::PathBuf), Failure> {
    let vars: BTreeMap<String, String> = std::env::vars().collect();
    let paths = paths::Paths::resolve(&vars).map_err(|error| {
        Failure::new("cannot find the session state directory", error.to_string())
    })?;
    let home = vars
        .get("HOME")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| Failure::new("HOME is not set", "the file surfaces start there"))?;
    Ok((home, paths.state))
}

/// One directory argument, after the flags a surface accepts.
fn dir_arg(
    given: Option<&String>,
    home: &std::path::Path,
) -> Result<Option<std::path::PathBuf>, Failure> {
    let Some(given) = given else { return Ok(None) };
    let path = if given == "~" {
        home.to_path_buf()
    } else if let Some(rest) = given.strip_prefix("~/") {
        home.join(rest)
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| "/".into())
            .join(given)
    };
    match std::fs::canonicalize(&path) {
        Ok(dir) if dir.is_dir() => Ok(Some(dir)),
        _ => Err(Failure::new(
            format!("{} is not a folder", path.display()),
            "give a folder, or nothing to start where you were",
        )),
    }
}

pub(crate) fn run_screen(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    design: &Design,
    title: &str,
    screen: &mut dyn Screen,
) -> Result<i32, Failure> {
    App::new(Header::new("Hayato").subtitle(title.to_string()))
        .design(design.clone())
        .screen(screen)
        .run(terminal)
        .map_err(|error| Failure::new("the terminal stopped answering", error.to_string()))
}

/// `hayato menu files [--tab browse|find|contents|places] [--hidden] [--search] [DIR]` (`hayato-files`).
fn files_menu(
    resolved: &Resolved,
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    design: &Design,
) -> Result<i32, Failure> {
    let (home, state) = file_paths()?;
    let (mut hidden, mut search, mut dir) = (false, false, None);
    let mut tab = files::hub::parse_tab_arg(&resolved.args).unwrap_or(files::hub::FilesTab::Browse);
    let mut words = resolved.args.iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "--hidden" => hidden = true,
            "--search" => search = true,
            "--tab" => {
                let Some(val) = words.next() else {
                    return Err(Failure::new(
                        "`--tab` needs a tab name",
                        "try: hayato menu files --tab browse|find|contents|places",
                    ));
                };
                tab = files::hub::FilesTab::from_slug(val).ok_or_else(|| {
                    Failure::new(
                        format!("unknown Files tab `{val}`"),
                        "try: hayato menu files --tab browse|find|contents|places",
                    )
                })?;
            }
            arg if arg.starts_with("--tab=") => {
                let val = &arg[6..];
                tab = files::hub::FilesTab::from_slug(val).ok_or_else(|| {
                    Failure::new(
                        format!("unknown Files tab `{val}`"),
                        "try: hayato menu files --tab browse|find|contents|places",
                    )
                })?;
            }
            "--" => dir = words.next(),
            flag if flag.starts_with('-') => {
                return Err(Failure::new(
                    format!("`{flag}` is not something this list knows"),
                    "try: hayato menu files [--tab browse|find|contents|places] [--hidden] [--search] [DIR]",
                ));
            }
            _ => dir = Some(word),
        }
    }
    let memory = state.join("files-last");
    let mode = if search {
        files::browse::Mode::Search
    } else {
        files::browse::Mode::Browse
    };
    let given = dir_arg(dir, &home)?;
    let start = match mode {
        files::browse::Mode::Search => home.clone(),
        files::browse::Mode::Browse => files::browse::start_dir(given.as_deref(), &memory, &home),
    };
    if mode == files::browse::Mode::Browse {
        files::browse::remember(&memory, &start);
    }
    let path_var = std::env::var("PATH").unwrap_or_default();
    let setup = files::browse::Setup {
        dir: start.clone(),
        mode,
        hidden,
        home: home.clone(),
        memory,
        path_var: path_var.clone(),
    };
    let mut screen = files::hub::FilesHubScreen::new(
        tab,
        setup,
        given.unwrap_or_else(|| home.clone()),
        None,
        home.clone(),
        path_var,
    );
    loop {
        let code = run_screen(terminal, design, "Files", &mut screen)?;
        if code != 0 {
            return Ok(code);
        }
        if let Some(place_key) = screen.take_place_choice() {
            match place_key.as_str() {
                "action:eject" => {
                    let mut eject = system::places::EjectScreen::new();
                    let _ = run_screen(terminal, design, "Eject Drives", &mut eject)?;
                    screen.refresh_places(None);
                    continue;
                }
                k if k.starts_with("eject:") => {
                    let mp = &k[6..];
                    let note = if let Some(drive) = system::places::mounted_drives()
                        .into_iter()
                        .find(|d| d.mountpoint == mp)
                    {
                        match system::places::unmount_drive(&drive) {
                            Ok(msg) | Err(msg) => msg,
                        }
                    } else {
                        format!("{mp} is not a removable drive")
                    };
                    screen.refresh_places(Some(note));
                    continue;
                }
                "action:swap" => {
                    let res = system::swap::menu(terminal, design)?;
                    if res == hayato_ui::app::exit::ESCAPE {
                        screen.refresh_places(None);
                        continue;
                    }
                    return Ok(res);
                }
                "action:format" => {
                    let res = system::format::menu(terminal, design)?;
                    if res == hayato_ui::app::exit::ESCAPE {
                        screen.refresh_places(None);
                        continue;
                    }
                    return Ok(res);
                }
                k if k.starts_with("term:") => {
                    let path = &k[5..];
                    let escaped = path.replace('\'', "'\\''");
                    system::spawn_detached(&format!("exec foot --working-directory '{escaped}'"));
                    return Ok(0);
                }
                k if k.starts_with("open:") => {
                    let path = std::path::PathBuf::from(&k[5..]);
                    screen.open_dir_in_browse(path);
                    continue;
                }
                k if k.starts_with("mount:") => {
                    let dev = &k[6..];
                    let out = std::process::Command::new("udisksctl")
                        .args(["mount", "-b", dev])
                        .output();
                    match out {
                        Ok(res) if res.status.success() => {
                            let text = String::from_utf8_lossy(&res.stdout);
                            if let Some(pos) = text.rfind(" at ") {
                                let mp = text[pos + 4..].trim().trim_end_matches('.');
                                screen.open_dir_in_browse(std::path::PathBuf::from(mp));
                                continue;
                            }
                            screen.refresh_places(Some(format!("Mounted {dev}")));
                            continue;
                        }
                        Ok(res) => {
                            let err = String::from_utf8_lossy(&res.stderr);
                            screen.refresh_places(Some(format!(
                                "Could not mount {dev}: {}",
                                err.trim()
                            )));
                            continue;
                        }
                        Err(e) => {
                            screen.refresh_places(Some(format!("Could not mount {dev}: {e}")));
                            continue;
                        }
                    }
                }
                _ => return Ok(0),
            }
        }
        let chosen = screen.take_chosen();
        drop(screen);
        return Ok(files::finish(chosen, code, &home.display().to_string()));
    }
}

/// `hayato menu find [DIR]` (`hayato-find`, Search+Shift).
fn find_menu(
    resolved: &Resolved,
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    design: &Design,
) -> Result<i32, Failure> {
    let (home, _) = file_paths()?;
    let words: Vec<&String> = resolved
        .args
        .iter()
        .filter(|a| a.as_str() != "--")
        .collect();
    if words.len() > 1 || words.first().is_some_and(|w| w.starts_with('-')) {
        return Err(Failure::new(
            "hayato menu find takes one folder",
            "try: hayato menu find [DIR]",
        ));
    }
    let root = dir_arg(words.first().copied(), &home)?.unwrap_or_else(|| home.clone());
    let path = std::env::var("PATH").unwrap_or_default();
    let fd = files::browse::fd_program(&path);
    let mut screen = files::find::FindScreen::new(
        root,
        home.clone(),
        fd,
        Some(files::preview::Previewer::for_session(&home)),
    );
    let code = run_screen(terminal, design, "Find", &mut screen)?;
    let chosen = screen.chosen.take();
    // The walk ends with the window, before anything is opened.
    drop(screen);
    Ok(files::finish(chosen, code, &home.display().to_string()))
}

/// `hayato menu grep [TEXT]` (`hayato-grep`, Alt+Ctrl+G).
fn grep_menu(
    resolved: &Resolved,
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    design: &Design,
) -> Result<i32, Failure> {
    let (home, _) = file_paths()?;
    let words: Vec<&str> = resolved
        .args
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "--")
        .collect();
    let query = (!words.is_empty()).then(|| words.join(" "));
    let path = std::env::var("PATH").unwrap_or_default();
    let rg = files::open::on_path(&path, "rg").then(|| "rg".to_string());
    let mut screen = files::grep::GrepScreen::new(home.clone(), home.clone(), rg, query);
    let code = run_screen(terminal, design, "Search inside files", &mut screen)?;
    let chosen = screen.chosen.take();
    drop(screen);
    Ok(files::finish(chosen, code, &home.display().to_string()))
}

/// The error card: what failed, and the one thing to try next.
///
/// It waits for a key because a card that closes itself is a card nobody read,
/// but never for ever - a broken input must not be able to hang the session.
fn show_failure(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    design: &Design,
    failure: &Failure,
) {
    let mut screen = FailureScreen::new(failure.summary.clone(), failure.detail.clone());
    let mut app = App::new(Header::new("Hayato").subtitle("failed"))
        .design(design.clone())
        .keybar(vec![KeyHint::new("any key", "close")])
        .screen(&mut screen);
    let _ = app.run_until(terminal, Some(Duration::from_secs(30)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_spawns_wide_commands_in_their_own_window() {
        let s = |words: &[&str]| words.iter().map(|w| (*w).to_string()).collect::<Vec<_>>();
        let connect = command::resolve("hayato", &s(&["connect"])).unwrap();
        assert!(
            !should_run_inline_from_menu(&connect),
            "connect (Shape::Wide) must exit bar-menu so host::plan opens hayato-wide"
        );
        let installer = command::resolve("hayato", &s(&["installer"])).unwrap();
        assert!(!should_run_inline_from_menu(&installer));
        let files = command::resolve("hayato", &s(&["menu", "files"])).unwrap();
        assert!(
            !should_run_inline_from_menu(&files),
            "files (Shape::Studio) must spawn its own 1140x740 window"
        );
        let bt = command::resolve("hayato", &s(&["menu", "bluetooth"])).unwrap();
        assert!(should_run_inline_from_menu(&bt));
    }
}
