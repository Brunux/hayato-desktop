//! Witnesses for R33: Gamepad verbs (`F21` row actions / Tab, `F22` help
//! overlay, `F23` next tab) work uniformly through `hayato_ui::App` on every
//! hub and screen.

use std::fs;

use hayato_cli::files::hub::{FilesHubScreen, FilesTab};
use hayato_cli::system::agents_hub::{AgentsHubScreen, AgentsTab};
use hayato_cli::system::capture_hub::{CaptureHubScreen, CaptureTab};
use hayato_cli::system::help::{HelpScreen, HelpTab};
use hayato_cli::system::share_hub::{ShareHubScreen, ShareTab};
use hayato_cli::system::software::SoftwareScreen;
use hayato_ui::{App, BodyCtx, Design, Header, Outcome, Screen};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

fn press(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

struct TabSpyScreen {
    saw_tab: bool,
    saw_ctrl_pgdn: bool,
}

impl Screen for TabSpyScreen {
    fn draw(&mut self, _ctx: &mut BodyCtx) {}

    fn key(&mut self, key: KeyEvent, _design: &Design) -> Outcome {
        if key.code == KeyCode::Tab {
            self.saw_tab = true;
            return Outcome::Consumed;
        }
        if key.code == KeyCode::PageDown && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.saw_ctrl_pgdn = true;
            return Outcome::Consumed;
        }
        Outcome::Continue
    }
}

#[test]
fn app_translates_f21_to_tab_f22_to_help_and_f23_to_next_tab() {
    let design = Design::solarized();
    let mut spy = TabSpyScreen {
        saw_tab: false,
        saw_ctrl_pgdn: false,
    };

    // F21 falls back to Tab, F23 falls back to Ctrl+PageDown.
    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut spy);
        assert!(matches!(
            app.handle(press(KeyCode::F(21))),
            Outcome::Continue
        ));
        assert!(matches!(
            app.handle(press(KeyCode::F(23))),
            Outcome::Continue
        ));

        // F22 opens and closes the body-replacing help overlay.
        assert!(!app.help_open());
        assert!(matches!(
            app.handle(press(KeyCode::F(22))),
            Outcome::Continue
        ));
        assert!(app.help_open());

        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal.draw(|f| app.render(f)).unwrap();

        assert!(matches!(
            app.handle(press(KeyCode::F(22))),
            Outcome::Continue
        ));
        assert!(!app.help_open());
    }
    assert!(
        spy.saw_tab,
        "F21 must fall back to Tab on screens that ignore F21"
    );
    assert!(
        spy.saw_ctrl_pgdn,
        "F23 must fall back to Ctrl+PageDown on screens that ignore F23"
    );
}

#[test]
fn f22_help_and_f23_next_tab_work_across_every_hub() {
    let design = Design::solarized();
    let tmp = std::env::temp_dir().join(format!("hayato-pad-verbs-{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp);

    // Capture hub
    let mut cap = CaptureHubScreen::for_test(CaptureTab::Shot);
    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut cap);
        app.handle(press(KeyCode::F(23)));
        assert_eq!(app.current_phase(), Some("record"));
        app.handle(press(KeyCode::F(22)));
        assert!(app.help_open());
        app.handle(press(KeyCode::F(22)));
        assert!(!app.help_open());
    }

    // Share hub
    let mut share = ShareHubScreen::for_test(ShareTab::Send);
    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut share);
        app.handle(press(KeyCode::F(23)));
        assert_eq!(app.current_phase(), Some("receive"));
        app.handle(press(KeyCode::F(22)));
        assert!(app.help_open());
    }

    // Files hub
    let mut files = FilesHubScreen::for_test(FilesTab::Browse, tmp.clone());
    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut files);
        app.handle(press(KeyCode::F(23)));
        assert_eq!(app.current_phase(), Some("find"));
        app.handle(press(KeyCode::F(22)));
        assert!(app.help_open());
    }

    // Agents hub
    let mut agents = AgentsHubScreen::for_test(AgentsTab::Agents);
    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut agents);
        app.handle(press(KeyCode::F(23)));
        assert_eq!(app.current_phase(), Some("console"));
        app.handle(press(KeyCode::F(22)));
        assert!(app.help_open());
    }

    // Software hub
    let mut sw = SoftwareScreen::for_snapshot_discover();
    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut sw);
        app.handle(press(KeyCode::F(23)));
        assert_eq!(app.current_phase(), Some("installed"));
        app.handle(press(KeyCode::F(22)));
        assert!(app.help_open());
    }

    // Help hub
    let mut help = HelpScreen::new(HelpTab::Manual, design.clone());
    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design)
            .screen(&mut help);
        app.handle(press(KeyCode::F(23)));
        assert_eq!(app.current_phase(), Some("keys"));
        app.handle(press(KeyCode::F(22)));
        assert!(app.help_open());
    }

    let _ = fs::remove_dir_all(&tmp);
}
