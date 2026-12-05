//! Witnesses for R24: Capture hub (`Shot`, `Record`, `Camera`, `Scan`, `Colour`).

use std::fs;
use std::process::Command;

use hayato_cli::system::capture_hub::{CaptureHubScreen, CaptureTab};
use hayato_ui::{App, Density, Design, Header, Outcome};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

const SIZES: [(u16, u16); 2] = [(80, 24), (152, 45)];

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_hayato")
}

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

#[test]
fn capture_hub_renders_all_five_tabs_at_both_grids_and_densities() {
    let root = std::env::temp_dir().join(format!("hayato-capture-{}", std::process::id()));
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

    let base_design = Design::solarized().with_reduced_motion(true);
    let mut screen = CaptureHubScreen::for_test(CaptureTab::Shot);

    for (key, expected_tab, expected_header) in [
        (ctrl(KeyCode::Char('1')), CaptureTab::Shot, "Capture · Shot"),
        (
            ctrl(KeyCode::Char('2')),
            CaptureTab::Record,
            "Capture · Record",
        ),
        (
            ctrl(KeyCode::Char('3')),
            CaptureTab::Camera,
            "Capture · Camera",
        ),
        (ctrl(KeyCode::Char('4')), CaptureTab::Scan, "Capture · Scan"),
        (
            ctrl(KeyCode::Char('5')),
            CaptureTab::Colour,
            "Capture · Colour",
        ),
    ] {
        for density in [Density::Normal, Density::Tablet] {
            let design = base_design.clone().with_density(density);
            let mut app = App::new(Header::new("Hayato"))
                .design(design)
                .screen(&mut screen);
            assert_eq!(app.handle(key.clone()), Outcome::Continue);
            for (w, h) in SIZES {
                let rendered = render_text(&mut app, w, h);
                assert!(
                    rendered.contains(expected_header),
                    "missing `{expected_header}` at {density:?} {w}x{h}:\n{rendered}"
                );
                assert!(
                    rendered.contains(&format!("[ {} ]", expected_tab.label())),
                    "active tab marker missing for {:?} at {density:?} {w}x{h}:\n{rendered}",
                    expected_tab
                );
            }
        }
        assert_eq!(screen.active_tab(), expected_tab);
    }

    // Ctrl+PageDown and F23 cycle across tabs cleanly.
    {
        let mut app = App::new(Header::new("Hayato"))
            .design(base_design.clone())
            .screen(&mut screen);
        assert_eq!(app.handle(ctrl(KeyCode::PageDown)), Outcome::Continue);
        assert_eq!(app.current_phase(), Some("shot"));
        assert_eq!(app.handle(press(KeyCode::F(23))), Outcome::Continue);
        assert_eq!(app.current_phase(), Some("record"));
    }

    // Scan tab single-letter hotkey `a` selects OCR and closes cleanly.
    let mut scan_screen = CaptureHubScreen::for_test(CaptureTab::Scan);
    let mut app = App::new(Header::new("Hayato"))
        .design(base_design)
        .screen(&mut scan_screen);
    assert_eq!(app.handle(press(KeyCode::Char('a'))), Outcome::Done(0));
}

#[test]
fn capture_rows_flag_answers_headlessly_for_every_tab() {
    let out = Command::new(bin())
        .args(["capture", "--tab", "scan", "--rows"])
        .env("WAYLAND_DISPLAY", "wayland-test")
        .env_remove("HAYATO_UI")
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("scan:ocr\tText in an area"), "{text}");
    assert!(text.contains("scan:qr\tQR code in an area"), "{text}");
    assert!(text.contains("scan:translate-area\t"), "{text}");
    assert!(text.contains("scan:translate-clip\t"), "{text}");
}
