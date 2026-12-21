//! Hayato Streaming: cast local movies and URLs to an LG webOS TV over
//! DLNA/UPnP AVTransport, with a token-gated ephemeral LAN server and an
//! ffmpeg remux/transcode fallback.

pub mod cast;
pub mod cli;
pub mod http;
pub mod media;
pub mod mpv;
pub mod pick;
pub mod rqbit_client;
pub mod screen;
pub mod server;
pub mod session;
pub mod ssdp;
pub mod store;
pub mod sub_ui;
pub mod subtitles;
pub mod torrent;
pub mod upnp;
pub mod xml;

use std::io;

use hayato_ui::{App, Design, Header};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

pub const VERSION: &str = include_str!("../../../../VERSION");

pub fn version() -> &'static str {
    VERSION.trim()
}

pub use cli::run_cli;

/// Parse TUI launch arguments: optional `tui`/`--tui` and optional `--file <path>`.
/// Returns `Some(prefill_file)` if these args belong to the TUI, or `None` if
/// they should be dispatched to the headless CLI.
pub fn parse_tui_args(args: &[String]) -> Option<Option<String>> {
    let mut rest = args;
    if let Some(first) = rest.first()
        && matches!(first.as_str(), "tui" | "--tui")
    {
        rest = &rest[1..];
    }
    match rest {
        [] => Some(None),
        [flag, path] if flag == "--file" => Some(Some(path.clone())),
        _ => None,
    }
}

/// Run the Studio screen in an already-prepared terminal (used by
/// `hayato streaming`). Returns the shell's exit code.
pub fn run_tui(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    design: &Design,
    args: &[String],
) -> Result<i32, String> {
    let Some(prefill_file) = parse_tui_args(args) else {
        return Ok(run_cli(args));
    };
    let mut screen = match prefill_file {
        Some(path) => screen::StreamingScreen::new_with_file(path),
        None => screen::StreamingScreen::new(),
    };
    let mut app = App::new(Header::new("Hayato").subtitle("Streaming"))
        .design(design.clone())
        .screen(&mut screen);
    app.run(terminal)
        .map_err(|e| format!("the terminal stopped answering: {e}"))
}
