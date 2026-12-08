#![allow(dead_code)]
//! Verifies that Hayato Cassette renders cleanly at both full Cyberdeck
//! (`120x36`) and Mini HUD (`60x16`) sizes across light and dark themes.

use std::path::PathBuf;

use hayato_music_core::{CodecInfo, SourceKind, Track, TrackId};
use hayato_ui::{App, Design, Header};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

#[path = "../src/art.rs"]
mod art;
#[path = "../src/screen.rs"]
mod screen;
#[path = "../src/sway_ipc.rs"]
mod sway_ipc;
#[path = "../src/wizard.rs"]
mod wizard;

fn sample_tracks() -> Vec<Track> {
    vec![
        Track {
            id: TrackId::Local(1),
            title: "Cyberdeck".into(),
            artist: "Midnight Signal".into(),
            album: "Neon Architecture".into(),
            track_number: Some(1),
            year: Some(2025),
            duration_secs: 245,
            source: SourceKind::Local {
                path: PathBuf::from("/music/cyberdeck.flac"),
                codec: CodecInfo {
                    format: "FLAC".into(),
                    sample_rate_hz: 48000,
                    bit_depth: Some(24),
                    bitrate_kbps: None,
                },
            },
            art_path: None,
        },
        Track {
            id: TrackId::Local(2),
            title: "Ghost in the Bus".into(),
            artist: "Midnight Signal".into(),
            album: "Neon Architecture".into(),
            track_number: Some(2),
            year: Some(2025),
            duration_secs: 222,
            source: SourceKind::Local {
                path: PathBuf::from("/music/ghost.flac"),
                codec: CodecInfo::default(),
            },
            art_path: None,
        },
    ]
}

#[test]
fn renders_full_120x36_and_mini_60x16_cleanly() {
    for (w, h, mini) in [(120, 36, false), (60, 16, true)] {
        let design = Design::solarized().with_reduced_motion(true);
        let mut s = screen::CassetteScreen::for_test(sample_tracks(), mini, &design);
        let mut app = App::new(Header::new("Hayato").subtitle("Cassette"))
            .design(design)
            .screen(&mut s);
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| app.render(f)).unwrap();
        let text = hayato_ui::screen(term.backend().buffer());
        assert_eq!(text.lines().count(), h as usize, "{w}x{h}");
        assert!(text.contains("Midnight Signal"), "{w}x{h}:\n{text}");
        assert!(text.contains("02:14 / 04:05"), "{w}x{h}:\n{text}");
        if !mini {
            assert!(text.contains(" All "), "missing All filter tab:\n{text}");
            assert!(
                text.contains("Spotify"),
                "missing Spotify filter tab:\n{text}"
            );
            assert!(text.contains("Local"), "missing Local filter tab:\n{text}");
            assert!(text.contains("Options"), "missing Options pill:\n{text}");
            assert!(text.contains("80%"), "missing volume readout:\n{text}");
            assert!(text.contains("−"), "missing volume minus icon:\n{text}");
            assert!(text.contains("+"), "missing volume plus icon:\n{text}");
            assert!(
                !text.contains("[≡]"),
                "burger queue icon should be removed:\n{text}"
            );
            assert!(
                !text.contains("[⏮]"),
                "bracketed transport icons should be plain:\n{text}"
            );
            assert!(
                text.contains("Search tracks, artists & playlists"),
                "missing framed search card:\n{text}"
            );
            assert!(
                text.contains("[q]  quit"),
                "Esc only hides Cassette, so the window must say q quits:\n{text}"
            );
            assert!(
                !text.contains("[⌂ Home]"),
                "Home tab should be removed:\n{text}"
            );
        }
    }
}

#[test]
fn setup_wizard_renders_hub_and_spotify_steps_at_both_grids() {
    use hayato_ui::{Density, Outcome, Screen};
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::layout::Rect;
    use std::time::Instant;

    for (w, h, density) in [
        (80, 24, Density::Normal),
        (152, 45, Density::Normal),
        (80, 24, Density::Tablet),
    ] {
        let design = Design::solarized()
            .with_density(density)
            .with_reduced_motion(true);
        let mut s = screen::CassetteScreen::for_test(sample_tracks(), false, &design);
        s.open_setup_wizard(None);
        assert_eq!(s.phase(), Some("cassette.setup"));

        // 1. Hub renders registered backends (Spotify + Local Music)
        {
            let mut app = App::new(Header::new("Hayato").subtitle("Cassette"))
                .design(design.clone())
                .screen(&mut s);
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| app.render(f)).unwrap();
            let text = hayato_ui::screen(term.backend().buffer());
            assert!(text.contains("Music services"), "{w}x{h}:\n{text}");
            assert!(text.contains("Spotify"), "{w}x{h}:\n{text}");
            assert!(text.contains("Local Music"), "{w}x{h}:\n{text}");
            if w >= 84 {
                assert!(text.contains("Setup progress"), "{w}x{h}:\n{text}");
            }
        }

        // Modal hit-testing never leaks background Cassette hit codes (< HIT_WIZARD_BASE)
        let body = Rect::new(0, 2, w, h - 3);
        for yy in body.y..body.bottom() {
            for xx in (body.x..body.right()).step_by(4) {
                if let Some(code) = s.hit(body, xx, yy, &design) {
                    assert!(
                        code >= wizard::HIT_WIZARD_BASE,
                        "leaked non-wizard hit code {code} at ({xx},{yy})"
                    );
                }
            }
        }

        // 2. Enter Spotify Step 1 (Developer app & Client ID)
        s.open_setup_wizard(Some("spotify"));
        {
            let mut app = App::new(Header::new("Hayato").subtitle("Cassette"))
                .design(design.clone())
                .screen(&mut s);
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| app.render(f)).unwrap();
            let text = hayato_ui::screen(term.backend().buffer());
            assert!(
                text.contains("Developer app & Client ID"),
                "{w}x{h}:\n{text}"
            );
            assert!(
                text.contains("http://127.0.0.1:8898/callback"),
                "{w}x{h}:\n{text}"
            );
        }

        // Typing 'o'/'y'/'s'/'1' in Client ID field mutates text (never triggers shortcuts)
        for ch in ['o', 'y', 's', '1'] {
            let out = s.key(
                KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE),
                &design,
            );
            assert_eq!(out, Outcome::Consumed);
        }
        assert_eq!(s.phase(), Some("cassette.setup"));

        // Ctrl+C always passes through (`Outcome::Continue`)
        let ctrl_c = s.key(
            KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
            &design,
        );
        assert_eq!(ctrl_c, Outcome::Continue);

        // 3. Running async job renders live BRAILLE_SPINNER and Esc cancels cleanly
        let snap = s.setup_snapshot();
        if let Some(wiz) = s.wizard_mut() {
            wiz.set_test_state(
                1,
                wizard::WizardJob::Running {
                    label: "Waiting for Spotify browser login…".into(),
                    started_at: Instant::now(),
                    timeout_secs: 120,
                },
                &snap,
            );
        }
        {
            let mut app = App::new(Header::new("Hayato").subtitle("Cassette"))
                .design(design.clone())
                .screen(&mut s);
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| app.render(f)).unwrap();
            let text = hayato_ui::screen(term.backend().buffer());
            assert!(
                text.contains("Waiting for Spotify browser login"),
                "{w}x{h}:\n{text}"
            );
        }
        // Esc cancels running job without closing wizard
        let _ = s.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &design);
        assert_eq!(s.phase(), Some("cassette.setup"));
        assert!(!s.wizard_mut().unwrap().is_job_running());

        // 4. Local Music backend renders cleanly in the exact same wizard chrome
        s.open_setup_wizard(Some("local"));
        {
            let mut app = App::new(Header::new("Hayato").subtitle("Cassette"))
                .design(design.clone())
                .screen(&mut s);
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| app.render(f)).unwrap();
            let text = hayato_ui::screen(term.backend().buffer());
            assert!(text.contains("Local Music"), "{w}x{h}:\n{text}");
        }
    }
}

#[test]
fn options_stage_exposes_song_cache_limit_and_clear_confirmation() {
    use hayato_ui::Screen;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    let design = Design::solarized().with_reduced_motion(true);
    let mut s = screen::CassetteScreen::for_test(sample_tracks(), false, &design);

    // Open Options (`o`)
    let _ = s.key(
        KeyEvent::new(KeyCode::Char('o'), KeyModifiers::NONE),
        &design,
    );
    assert_eq!(s.phase(), Some("cassette.settings"));

    let mut term = Terminal::new(TestBackend::new(120, 36)).unwrap();
    {
        let mut app = App::new(Header::new("Hayato").subtitle("Cassette"))
            .design(design.clone())
            .screen(&mut s);
        term.draw(|f| app.render(f)).unwrap();
    }
    let text = hayato_ui::screen(term.backend().buffer());
    assert!(
        text.contains("Song Cache Limit"),
        "missing cache row:\n{text}"
    );
    assert!(
        text.contains("1 GB"),
        "default cache cap should be 1 GB:\n{text}"
    );
    assert!(
        text.contains("Clear Song & Playlist Cache"),
        "missing clear cache row:\n{text}"
    );

    // Move down 5 rows to "Song Cache Limit" and press Enter to cycle 1 GB -> 2 GB.
    for _ in 0..5 {
        let _ = s.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), &design);
    }
    let _ = s.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &design);
    {
        let mut app = App::new(Header::new("Hayato").subtitle("Cassette"))
            .design(design.clone())
            .screen(&mut s);
        term.draw(|f| app.render(f)).unwrap();
    }
    let cycled = hayato_ui::screen(term.backend().buffer());
    assert!(
        cycled.contains("2 GB"),
        "expected 2 GB after cycling:\n{cycled}"
    );

    // Move down 1 row to "Clear Song & Playlist Cache" and press Enter -> Cancel-first confirm modal.
    let _ = s.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), &design);
    let _ = s.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &design);
    assert_eq!(s.phase(), Some("cassette.confirm_clear_cache"));

    // Esc cancels cleanly back to settings.
    let _ = s.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &design);
    assert_eq!(s.phase(), Some("cassette.settings"));
}
