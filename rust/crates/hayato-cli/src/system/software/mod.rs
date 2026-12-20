//! Re-export shim for [`hayato_software::software`] (single source of truth).

use std::io;

use hayato_ui::Design;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

pub use hayato_software::software::{
    NEEDED, SoftwareScreen, Tab, apt, catalog, meta_cache, parse_tab_arg, print_search,
    print_updates, rows, status_summary,
};

use crate::Failure;
use crate::system::missing;

pub fn menu_with_args(
    args: &[String],
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    design: &Design,
) -> Result<i32, Failure> {
    if let Some(said) = missing(NEEDED) {
        return Err(Failure::new(
            "Hayato Software",
            format!("{said} (apt, dpkg, sudo)"),
        ));
    }

    let mut initial_tab = parse_tab_arg(args).unwrap_or(Tab::Discover);
    let mut initial_query: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--updates" | "updates" => initial_tab = Tab::Updates,
            "--installed" | "installed" => initial_tab = Tab::Installed,
            "--cleanup" | "cleanup" => initial_tab = Tab::Cleanup,
            "--packages" | "packages" | "--pkg" => initial_tab = Tab::Packages,
            "--tab" => {
                i += 1;
            }
            "--search" => {
                if let Some(q) = args.get(i + 1) {
                    initial_query = Some(q.clone());
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }

    loop {
        let mut screen = SoftwareScreen::new(initial_tab, initial_query.as_deref());
        let code = crate::run_screen(terminal, design, "Software", &mut screen)?;
        if screen.open_advanced_pkg {
            initial_tab = Tab::Packages;
            initial_query = None;
            continue;
        }
        return Ok(code);
    }
}

/// Alias entrypoint for `hayato menu pkg [QUERY]` (`hayato-pkg`): opens
/// Software directly on the `Packages` tab with an optional initial query.
pub fn menu_pkg_alias(
    args: &[String],
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    design: &Design,
) -> Result<i32, Failure> {
    if let Some(said) = missing(NEEDED) {
        return Err(Failure::new(
            "Hayato Software",
            format!("{said} (apt, dpkg, sudo)"),
        ));
    }
    let query_words: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| !a.starts_with('-'))
        .collect();
    let initial_query = (!query_words.is_empty()).then(|| query_words.join(" "));
    let mut screen = SoftwareScreen::new(Tab::Packages, initial_query.as_deref());
    crate::run_screen(terminal, design, "Software", &mut screen)
}
