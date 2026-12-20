//! Re-export shim for [`hayato_software::clean`] (single source of truth).

use hayato_ui::Design;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

pub use hayato_software::clean::*;

/// Interactive `hayato menu clean`.
pub fn menu(
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    design: &Design,
) -> Result<i32, crate::Failure> {
    let mut screen = CleanScreen::new();
    crate::run_screen(terminal, design, "Free space", &mut screen)
}
