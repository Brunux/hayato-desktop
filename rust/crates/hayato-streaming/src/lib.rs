//! Hayato Streaming: cast local movies and URLs to an LG webOS TV over
//! DLNA/UPnP AVTransport, with a token-gated ephemeral LAN server and an
//! ffmpeg remux/transcode fallback.

pub mod cast;
pub mod cli;
pub mod http;
pub mod media;
pub mod screen;
pub mod server;
pub mod session;
pub mod ssdp;
pub mod store;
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

/// Run the Studio screen in an already-prepared terminal (used by
/// `hayato streaming`). Returns the shell's exit code.
pub fn run_tui(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    design: &Design,
    args: &[String],
) -> Result<i32, String> {
    if let Some(first) = args.first()
        && !matches!(first.as_str(), "tui" | "--tui")
    {
        return Ok(run_cli(args));
    }
    let mut screen = screen::StreamingScreen::new();
    let mut app = App::new(Header::new("Hayato").subtitle("Streaming"))
        .design(design.clone())
        .screen(&mut screen);
    app.run(terminal)
        .map_err(|e| format!("the terminal stopped answering: {e}"))
}
