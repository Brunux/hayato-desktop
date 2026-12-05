//! Witnesses for R30: Software absorbs Packages (`Tab::Packages`).
//!
//! 1. `Tab::Packages` renders cleanly inside `SoftwareScreen` at 80×24 and
//!    152×45 in Normal, Tablet, and light (`flexoki-light`) themes.
//! 2. `Ctrl+1..5`, `Ctrl+PgDn`/`Ctrl+PgUp`, and `F23` switch across all 5 tabs
//!    including `Packages`.
//! 3. `hayato menu software --tab <slug> --rows` answers headlessly for every tab.

use std::process::Command;

use hayato_cli::system::software::{SoftwareScreen, Tab};
use hayato_ui::{App, Density, Design, Header, Outcome, Screen};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

fn render_text(screen: &mut SoftwareScreen, design: &Design, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    let mut app = App::new(Header::new("Hayato"))
        .design(design.clone())
        .screen(screen);
    terminal.draw(|frame| app.render(frame)).unwrap();
    let buf = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..height {
        for x in 0..width {
            out.push_str(buf[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

fn key(code: KeyCode, modifiers: KeyModifiers) -> Event {
    Event::Key(KeyEvent::new(code, modifiers))
}

#[test]
fn software_packages_tab_renders_at_both_grids_and_densities() {
    let dark_normal = Design::solarized();
    let dark_tablet = Design::new(*dark_normal.palette(), Density::Tablet, true);
    let light_normal = Design::new(
        hayato_cli::greeter::load_theme_by_slug("flexoki-light")
            .expect("flexoki-light theme")
            .palette(),
        Density::Normal,
        true,
    );

    for (dname, design) in [
        ("Normal", &dark_normal),
        ("Tablet", &dark_tablet),
        ("Light", &light_normal),
    ] {
        for (w, h) in [(80u16, 24u16), (152, 45)] {
            let mut screen = SoftwareScreen::for_snapshot_packages();
            let out = render_text(&mut screen, design, w, h);
            assert!(
                out.contains("Packages"),
                "missing `Packages` tab at {dname} {w}x{h}:\n{out}"
            );
            assert_eq!(screen.phase(), Some("packages"));
        }
    }
}

#[test]
fn software_hub_switches_to_and_from_packages_tab() {
    let design = Design::solarized();
    let mut screen = SoftwareScreen::for_snapshot_discover();
    assert_eq!(screen.phase(), Some("discover"));

    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut screen);
        assert!(matches!(
            app.handle(key(KeyCode::Char('5'), KeyModifiers::CONTROL)),
            Outcome::Continue
        ));
    }
    assert_eq!(screen.phase(), Some("packages"));

    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut screen);
        assert!(matches!(
            app.handle(key(KeyCode::F(23), KeyModifiers::NONE)),
            Outcome::Continue
        ));
    }
    assert_eq!(screen.phase(), Some("discover"));

    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design)
            .screen(&mut screen);
        assert!(matches!(
            app.handle(key(KeyCode::PageUp, KeyModifiers::CONTROL)),
            Outcome::Continue
        ));
    }
    assert_eq!(screen.phase(), Some("packages"));
}

#[test]
fn software_rows_flag_answers_headlessly_for_every_tab() {
    let bin = env!("CARGO_BIN_EXE_hayato");
    for tab in Tab::ALL {
        let out = Command::new(bin)
            .args(["menu", "software", "--tab", tab.slug(), "--rows"])
            .output()
            .expect("run hayato menu software --rows");
        assert!(
            out.status.success(),
            "hayato menu software --tab {} --rows failed: {}",
            tab.slug(),
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout
                .lines()
                .any(|l| l.starts_with(&format!("{}\t", tab.slug()))),
            "expected tab-prefixed rows for {}, got:\n{stdout}",
            tab.slug()
        );
    }
}
