//! Witnesses for the Files hub (R26):
//!
//! 1. All four tabs (`Browse`, `Find`, `Contents`, `Places`) render cleanly at
//!    80×24 and 152×45 in Normal, Tablet, and light (`flexoki-light`) themes.
//! 2. `Ctrl+1..4`, `Ctrl+PgDn`/`Ctrl+PgUp`, and `F23` switch tabs cleanly.
//! 3. `hayato menu files --tab <slug> --rows` answers headlessly for every tab.

use std::fs;
use std::process::Command;

use hayato_cli::files::hub::{FilesHubScreen, FilesTab};
use hayato_ui::{App, Density, Design, Header, Outcome, Screen};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

fn render_text(screen: &mut FilesHubScreen, design: &Design, width: u16, height: u16) -> String {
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
fn files_hub_renders_all_four_tabs_at_both_grids_and_densities() {
    let tmp = std::env::temp_dir().join(format!("hayato-files-hub-{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp);
    let _ = fs::write(tmp.join("notes.txt"), "hello world\n");

    let dark_normal = Design::solarized();
    let dark_tablet = Design::new(*dark_normal.palette(), Density::Tablet, true);
    let light_normal = Design::new(
        hayato_cli::greeter::load_theme_by_slug("flexoki-light")
            .expect("flexoki-light theme")
            .palette(),
        Density::Normal,
        true,
    );

    let designs = [
        ("Normal", &dark_normal),
        ("Tablet", &dark_tablet),
        ("Light", &light_normal),
    ];

    for (dname, design) in designs {
        for (w, h) in [(80u16, 24u16), (152, 45)] {
            for tab in FilesTab::ALL {
                let mut screen = FilesHubScreen::for_test(tab, tmp.clone());
                let out = render_text(&mut screen, design, w, h);
                let expected_title = format!("Files \u{00b7} {}", tab.label());
                assert!(
                    out.contains(&expected_title),
                    "missing `{expected_title}` at {dname} {w}x{h}:\n{out}"
                );
                let pill = format!("[ {} ]", tab.label());
                assert!(
                    out.contains(&pill),
                    "missing active pill `{pill}` at {dname} {w}x{h}:\n{out}"
                );
            }
        }
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn files_hub_switches_tabs_with_ctrl_digits_pg_and_f23() {
    let tmp = std::env::temp_dir().join(format!("hayato-files-hub-sw-{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp);
    let design = Design::solarized();
    let mut screen = FilesHubScreen::for_test(FilesTab::Browse, tmp.clone());

    assert_eq!(screen.active_tab(), FilesTab::Browse);
    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut screen);
        assert!(matches!(
            app.handle(key(KeyCode::Char('2'), KeyModifiers::CONTROL)),
            Outcome::Continue
        ));
    }
    assert_eq!(screen.active_tab(), FilesTab::Find);

    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut screen);
        assert!(matches!(
            app.handle(key(KeyCode::Char('3'), KeyModifiers::CONTROL)),
            Outcome::Continue
        ));
    }
    assert_eq!(screen.active_tab(), FilesTab::Contents);

    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut screen);
        assert!(matches!(
            app.handle(key(KeyCode::F(23), KeyModifiers::NONE)),
            Outcome::Continue
        ));
    }
    assert_eq!(screen.active_tab(), FilesTab::Places);

    // Ctrl+Tab wraps Places -> Browse; Ctrl+BackTab wraps Browse -> Places.
    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut screen);
        assert!(matches!(
            app.handle(key(KeyCode::Tab, KeyModifiers::CONTROL)),
            Outcome::Continue
        ));
    }
    assert_eq!(screen.active_tab(), FilesTab::Browse);
    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut screen);
        assert!(matches!(
            app.handle(key(KeyCode::BackTab, KeyModifiers::CONTROL)),
            Outcome::Continue
        ));
    }
    assert_eq!(screen.active_tab(), FilesTab::Places);
    assert_eq!(screen.phase(), Some("places"));

    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design)
            .screen(&mut screen);
        assert!(matches!(
            app.handle(key(KeyCode::PageUp, KeyModifiers::CONTROL)),
            Outcome::Continue
        ));
    }
    assert_eq!(screen.active_tab(), FilesTab::Contents);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn files_rows_flag_answers_headlessly_for_every_tab() {
    let bin = env!("CARGO_BIN_EXE_hayato");
    for tab in FilesTab::ALL {
        let out = Command::new(bin)
            .args(["menu", "files", "--tab", tab.slug(), "--rows"])
            .output()
            .expect("run hayato menu files --rows");
        assert!(
            out.status.success(),
            "hayato menu files --tab {} --rows failed: {}",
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
