//! Witnesses for the Agents hub (R29):
//!
//! 1. All three tabs (`Agents`, `Console`, `Local model`) render cleanly at
//!    80×24 and 152×45 in Normal, Tablet, and light (`flexoki-light`) themes.
//! 2. `Ctrl+1..3`, `Ctrl+PgDn`/`Ctrl+PgUp`, and `F23` switch tabs cleanly.
//! 3. `hayato menu agents --tab <slug> --rows` answers headlessly for every tab.
//! 4. Scratchpad keys documented in `07-agents.md` (`Alt+minus`, `Alt+Shift+minus`)
//!    exist in `etc/sway/config` (EF-002).

use std::fs;
use std::path::Path;
use std::process::Command;

use hayato_cli::system::agents_hub::{AgentsHubScreen, AgentsTab};
use hayato_ui::{App, Density, Design, Header, Outcome, Screen};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

fn render_text(screen: &mut AgentsHubScreen, design: &Design, width: u16, height: u16) -> String {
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
fn agents_hub_renders_all_three_tabs_at_both_grids_and_densities() {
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
            for tab in AgentsTab::ALL {
                let mut screen = AgentsHubScreen::for_test(tab);
                let out = render_text(&mut screen, design, w, h);
                let expected_title = format!("Agents \u{00b7} {}", tab.label());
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
fn agents_hub_switches_tabs_with_ctrl_digits_pg_and_f23() {
    let design = Design::solarized();
    let mut screen = AgentsHubScreen::for_test(AgentsTab::Agents);
    assert_eq!(screen.active_tab(), AgentsTab::Agents);

    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut screen);
        assert!(matches!(
            app.handle(key(KeyCode::Char('2'), KeyModifiers::CONTROL)),
            Outcome::Continue
        ));
    }
    assert_eq!(screen.active_tab(), AgentsTab::Console);

    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut screen);
        assert!(matches!(
            app.handle(key(KeyCode::F(23), KeyModifiers::NONE)),
            Outcome::Continue
        ));
    }
    assert_eq!(screen.active_tab(), AgentsTab::Local);
    assert_eq!(screen.phase(), Some("local"));

    {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut screen);
        assert!(matches!(
            app.handle(key(KeyCode::PageUp, KeyModifiers::CONTROL)),
            Outcome::Continue
        ));
    }
    assert_eq!(screen.active_tab(), AgentsTab::Console);

    // Tab wraps cleanly through Local -> Agents, and BackTab/Ctrl+BackTab wrap backward.
    for (ev, expected) in [
        (key(KeyCode::Tab, KeyModifiers::NONE), AgentsTab::Local),
        (key(KeyCode::Tab, KeyModifiers::NONE), AgentsTab::Agents),
        (key(KeyCode::BackTab, KeyModifiers::SHIFT), AgentsTab::Local),
        (key(KeyCode::Tab, KeyModifiers::CONTROL), AgentsTab::Agents),
        (
            key(KeyCode::BackTab, KeyModifiers::CONTROL),
            AgentsTab::Local,
        ),
    ] {
        let mut app = App::new(Header::new("Hayato"))
            .design(design.clone())
            .screen(&mut screen);
        assert!(matches!(app.handle(ev), Outcome::Continue));
        drop(app);
        assert_eq!(screen.active_tab(), expected);
    }
}

#[test]
fn agents_rows_flag_answers_headlessly_and_scratchpad_keys_exist() {
    let bin = env!("CARGO_BIN_EXE_hayato");
    for tab in AgentsTab::ALL {
        let out = Command::new(bin)
            .args(["menu", "agents", "--tab", tab.slug(), "--rows"])
            .output()
            .expect("run hayato menu agents --rows");
        assert!(
            out.status.success(),
            "hayato menu agents --tab {} --rows failed: {}",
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

    // EF-002 witness: scratchpad keys documented in 07-agents.md exist in etc/sway/config.
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let sway_cfg = manifest_dir
        .join("../../../uis/sway/files/etc/sway/config")
        .canonicalize()
        .expect("etc/sway/config exists");
    let raw = fs::read_to_string(&sway_cfg).expect("read etc/sway/config");
    assert!(
        raw.contains("bindsym $mod+minus scratchpad show"),
        "missing $mod+minus scratchpad binding documented in 07-agents.md"
    );
    assert!(
        raw.contains("bindsym $mod+Shift+minus move scratchpad"),
        "missing $mod+Shift+minus scratchpad binding documented in 07-agents.md"
    );
}
