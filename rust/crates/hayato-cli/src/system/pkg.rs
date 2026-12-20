//! Re-export shim for [`hayato_software::pkg`] (single source of truth).

use hayato_ui::Design;

pub use hayato_software::pkg::*;

/// `hayato menu pkg` (`hayato-pkg`): package search and install.
pub fn menu(
    terminal: &mut ratatui::Terminal<ratatui::backend::CrosstermBackend<std::io::Stdout>>,
    design: &Design,
) -> Result<i32, crate::Failure> {
    menu_with_args(&[], terminal, design)
}

/// `hayato menu pkg [--search QUERY]`: the Find/Grep screens use `--search`
/// to land on the package that provides the tool they are missing.
pub fn menu_with_args(
    args: &[String],
    terminal: &mut ratatui::Terminal<ratatui::backend::CrosstermBackend<std::io::Stdout>>,
    design: &Design,
) -> Result<i32, crate::Failure> {
    if let Some(said) = crate::system::missing(&["apt-cache", "apt-get", "dpkg-query", "sudo"]) {
        return Err(crate::Failure::new(
            "Packages",
            format!("{said} (apt, dpkg, sudo)"),
        ));
    }
    let query = args
        .iter()
        .position(|arg| arg == "--search")
        .and_then(|at| args.get(at + 1))
        .or_else(|| args.first().filter(|arg| !arg.starts_with('-')))
        .map(String::as_str);
    let mut screen = PkgScreen::new_with_query(query);
    crate::run_screen(terminal, design, "Packages", &mut screen)
}
