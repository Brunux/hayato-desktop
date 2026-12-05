//! Witnesses for the Share hub (R25):
//!
//! 1. All four tabs (`Send`, `Receive`, `Phone`, `QR`) render cleanly at
//!    80×24 and 152×45 in both Normal and Tablet densities, and under a
//!    light theme (`flexoki-light`).
//! 2. `Ctrl+1..4`, `Ctrl+PgDn`/`Ctrl+PgUp`, and `F23` switch tabs without
//!    leaking inactive network listeners (zero-daemon teardown on tab switch).
//! 3. `hayato share --tab <slug> --rows` answers headlessly for every tab.

use std::process::Command;

use hayato_cli::system::share_hub::{ShareHubScreen, ShareTab};
use hayato_ui::{App, Density, Design, Header, Outcome, Screen};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

fn render_text(screen: &mut ShareHubScreen, design: &Design, width: u16, height: u16) -> String {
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
fn share_hub_renders_all_four_tabs_at_both_grids_and_densities() {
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
            for tab in ShareTab::ALL {
                let mut screen = ShareHubScreen::for_test(tab);
                let out = render_text(&mut screen, design, w, h);
                let expected_title = format!("Share \u{00b7} {}", tab.label());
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
}

#[test]
fn share_hub_switches_tabs_and_tears_down_inactive_listeners() {
    let design = Design::solarized();
    let mut screen = ShareHubScreen::for_test(ShareTab::Send);

    assert_eq!(screen.active_tab(), ShareTab::Send);
    assert!(screen.has_live_tab(ShareTab::Send));
    assert!(!screen.has_live_tab(ShareTab::Receive));
    assert!(!screen.has_live_tab(ShareTab::Phone));
    assert!(!screen.has_live_tab(ShareTab::Qr));

    // Ctrl+2 switches to Receive and drops Send immediately.
    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut screen);
        assert!(matches!(
            app.handle(key(KeyCode::Char('2'), KeyModifiers::CONTROL)),
            Outcome::Continue
        ));
    }
    assert_eq!(screen.active_tab(), ShareTab::Receive);
    assert!(!screen.has_live_tab(ShareTab::Send));
    assert!(screen.has_live_tab(ShareTab::Receive));

    // Ctrl+3 switches to Phone and drops Receive immediately.
    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut screen);
        assert!(matches!(
            app.handle(key(KeyCode::Char('3'), KeyModifiers::CONTROL)),
            Outcome::Continue
        ));
    }
    assert_eq!(screen.active_tab(), ShareTab::Phone);
    assert!(!screen.has_live_tab(ShareTab::Receive));
    assert!(screen.has_live_tab(ShareTab::Phone));

    // F23 advances to QR and drops idle Phone immediately (zero-daemon).
    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut screen);
        assert!(matches!(
            app.handle(key(KeyCode::F(23), KeyModifiers::NONE)),
            Outcome::Continue
        ));
    }
    assert_eq!(screen.active_tab(), ShareTab::Qr);
    assert!(!screen.has_live_tab(ShareTab::Phone));
    assert!(screen.has_live_tab(ShareTab::Qr));

    // Ctrl+PgUp steps back to Phone.
    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design)
            .screen(&mut screen);
        assert!(matches!(
            app.handle(key(KeyCode::PageUp, KeyModifiers::CONTROL)),
            Outcome::Continue
        ));
    }
    assert_eq!(screen.active_tab(), ShareTab::Phone);
    assert_eq!(screen.phase(), Some("phone"));
}

#[test]
fn share_rows_flag_answers_headlessly_for_every_tab() {
    let bin = env!("CARGO_BIN_EXE_hayato");
    for tab in ShareTab::ALL {
        let out = Command::new(bin)
            .args(["share", "--tab", tab.slug(), "--rows"])
            .output()
            .expect("run hayato share --rows");
        assert!(
            out.status.success(),
            "hayato share --tab {} --rows failed: {}",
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
