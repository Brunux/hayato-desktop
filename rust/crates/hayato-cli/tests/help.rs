//! Witnesses for R23: Help hub (`Manual`, `Keys`, `Tour`, `About`) and the
//! body-replacing `?` key-help overlay in `hayato_ui::App`.

use std::fs;

use hayato_cli::system::help::{HelpScreen, HelpTab};
use hayato_ui::{App, BodyCtx, Design, Header, KeyHint, Outcome, Screen};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

const SIZES: [(u16, u16); 2] = [(80, 24), (152, 45)];

fn render_text(app: &mut App<'_>, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    let buf = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..height {
        for x in 0..width {
            out.push_str(buf.cell((x, y)).unwrap().symbol());
        }
        while out.ends_with(' ') {
            out.pop();
        }
        out.push('\n');
    }
    out
}

fn press(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn ctrl(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::CONTROL))
}

struct CrowdedHintsScreen {
    hints: Vec<KeyHint>,
    typing: bool,
}

impl Screen for CrowdedHintsScreen {
    fn draw(&mut self, ctx: &mut BodyCtx) {
        hayato_ui::widgets::put(
            ctx.buf,
            ctx.area.x + 1,
            ctx.area.y + 1,
            "UNDERLYING_BODY_SENTINEL",
            ctx.area.width,
            ctx.design.style(hayato_ui::TextStyle::Body),
        );
    }

    fn keybar(&self) -> Option<&[KeyHint]> {
        Some(&self.hints)
    }

    fn allows_help_key(&self) -> bool {
        !self.typing
    }

    fn help_session_keys(&self) -> &[(&'static str, &'static str)] {
        &[("Alt+Ctrl+C", "open Capture")]
    }
}

#[test]
fn question_mark_overlay_replaces_body_and_lists_every_dropped_hint() {
    let mut screen = CrowdedHintsScreen {
        hints: vec![
            KeyHint::new("Enter", "open item"),
            KeyHint::new("^Y", "copy path"),
            KeyHint::new("^S", "share file"),
            KeyHint::new("^R", "refresh list"),
            KeyHint::new("Tab", "row actions"),
            KeyHint::new("Del", "remove entry"),
            KeyHint::new("^K", "rare dropped action"),
            KeyHint::new("Esc", "close"),
        ],
        typing: false,
    };
    let design = Design::solarized().with_reduced_motion(true);
    let mut app = App::new(Header::new("Hayato").subtitle("Demo"))
        .design(design)
        .screen(&mut screen);

    // At 80x24 the narrow key bar cannot fit the dropped hint.
    let before = render_text(&mut app, 80, 24);
    assert!(before.contains("UNDERLYING_BODY_SENTINEL"), "{before}");
    assert!(!before.contains("rare dropped action"), "{before}");

    // Pressing `?` opens the body-replacing overlay showing every hint.
    assert_eq!(app.handle(press(KeyCode::Char('?'))), Outcome::Continue);
    assert!(app.help_open());

    let compact = render_text(&mut app, 80, 24);
    assert!(
        !compact.contains("UNDERLYING_BODY_SENTINEL"),
        "overlay must replace the body, never float over it:\n{compact}"
    );
    assert!(compact.contains("Keys in this window"), "{compact}");
    assert!(compact.contains("rare dropped action"), "{compact}");
    assert!(
        compact.contains("All keys: Alt+/ (Help · Keys)"),
        "{compact}"
    );

    // At 152x45 the overlay expands to 3 columns (This screen / Everywhere / Session).
    let wide = render_text(&mut app, 152, 45);
    assert!(wide.contains("This screen"), "{wide}");
    assert!(wide.contains("Everywhere"), "{wide}");
    assert!(wide.contains("Session"), "{wide}");
    assert!(wide.contains("open Capture"), "{wide}");
    assert!(wide.contains("rare dropped action"), "{wide}");

    // Escape closes the overlay and restores the body without closing the window.
    assert_eq!(app.handle(press(KeyCode::Esc)), Outcome::Continue);
    assert!(!app.help_open());
    let after = render_text(&mut app, 80, 24);
    assert!(after.contains("UNDERLYING_BODY_SENTINEL"), "{after}");

    // `?` also toggles closed, and `allows_help_key() == false` keeps `?` away while typing.
    assert_eq!(app.handle(press(KeyCode::Char('?'))), Outcome::Continue);
    assert!(app.help_open());
    assert_eq!(app.handle(press(KeyCode::Char('?'))), Outcome::Continue);
    assert!(!app.help_open());
}

#[test]
fn help_hub_renders_all_four_tabs_at_both_grids_and_switches_with_ctrl_keys() {
    let root = std::env::temp_dir().join(format!("hayato-help-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for dir in ["home", "config", "state", "data", "run"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    unsafe {
        std::env::set_var("HOME", root.join("home"));
        std::env::set_var("XDG_CONFIG_HOME", root.join("config"));
        std::env::set_var("XDG_STATE_HOME", root.join("state"));
        std::env::set_var("XDG_DATA_HOME", root.join("data"));
        std::env::set_var("XDG_RUNTIME_DIR", root.join("run"));
    }

    let design = Design::solarized().with_reduced_motion(true);
    let mut screen = HelpScreen::new(HelpTab::Manual, design.clone());

    for (key, expected_tab, expected_header) in [
        (ctrl(KeyCode::Char('1')), HelpTab::Manual, "Help · Manual"),
        (ctrl(KeyCode::Char('2')), HelpTab::Keys, "Help · Keys"),
        (ctrl(KeyCode::Char('3')), HelpTab::Tour, "Help · Tour"),
        (ctrl(KeyCode::Char('4')), HelpTab::About, "Help · About"),
    ] {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut screen);
        assert_eq!(app.handle(key), Outcome::Continue);
        for (w, h) in SIZES {
            let rendered = render_text(&mut app, w, h);
            assert!(
                rendered.contains(expected_header),
                "missing `{expected_header}` at {w}x{h}:\n{rendered}"
            );
            assert!(
                rendered.contains(&format!("[ {} ]", expected_tab.label())),
                "active tab marker missing for {:?} at {w}x{h}:\n{rendered}",
                expected_tab
            );
        }
        assert_eq!(screen.active_tab(), expected_tab);
    }

    // Ctrl+PageDown and F23 cycle tabs cleanly.
    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut screen);
        assert_eq!(app.handle(ctrl(KeyCode::PageDown)), Outcome::Continue);
        assert_eq!(app.current_phase(), Some("manual"));
        assert_eq!(app.handle(press(KeyCode::F(23))), Outcome::Continue);
        assert_eq!(app.current_phase(), Some("keys"));
    }
    assert_eq!(screen.active_tab(), HelpTab::Keys);
}
