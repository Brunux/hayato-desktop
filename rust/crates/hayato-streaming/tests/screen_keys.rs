//! The Source screen's keys and inline validation: typing, Esc clearing then
//! backing out, Tab switching mode, `p` toggling proxy, missing file staying
//! in Source, and `?` reaching the input while typing.

use hayato_streaming::screen::{Fixture, Phase, SourceMode, StreamingScreen};
use hayato_streaming::session::TransportSnapshot;
use hayato_streaming::ssdp::Device;
use hayato_streaming::store::StoredState;
use hayato_ui::{Design, KeyHint, Outcome, Screen};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn tv() -> Device {
    Device {
        name: "[LG] webOS TV UP7700PSB".into(),
        manufacturer: "LG Electronics.".into(),
        model: "LG TV".into(),
        udn: "uuid:mock".into(),
        location: "http://192.0.2.1:1503/".into(),
        av_transport: "http://192.0.2.1:1503/AVTransport/x/control.xml".into(),
        rendering_control: "http://192.0.2.1:1503/RenderingControl/x/control.xml".into(),
    }
}

fn screen(mode: SourceMode, input: &str) -> StreamingScreen {
    StreamingScreen::from_fixture(Fixture {
        phase: Phase::Source { mode },
        devices: vec![tv()],
        selected_tv: Some("uuid:mock".into()),
        source_mode: mode,
        recents: StoredState::default(),
        title: String::new(),
        source_text: String::new(),
        reason: String::new(),
        mode_label: "",
        url: String::new(),
        transport: TransportSnapshot::default(),
        error_text: String::new(),
        input_text: input.into(),
        progress: None,
        pointer_mode: false,
    })
}

fn press(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn send(screen: &mut StreamingScreen, key: KeyEvent) -> Outcome {
    screen.key(key, &Design::solarized().with_reduced_motion(true))
}

fn hint_keys(screen: &StreamingScreen) -> Vec<String> {
    screen
        .keybar()
        .unwrap_or(&[])
        .iter()
        .map(|h: &KeyHint| h.key.clone())
        .collect()
}

#[test]
fn esc_clears_a_draft_then_backs_out_to_choose_tv() {
    let mut s = screen(SourceMode::File, "draft.mkv");
    assert_eq!(s.phase_name(), "source-file");
    assert_eq!(send(&mut s, press(KeyCode::Esc)), Outcome::Consumed);
    assert_eq!(s.phase_name(), "source-file");
    assert_eq!(send(&mut s, press(KeyCode::Esc)), Outcome::Consumed);
    assert_eq!(s.phase_name(), "choose-tv");
}

#[test]
fn tab_switches_to_url_and_p_toggles_proxy_only_when_the_draft_is_empty() {
    let mut s = screen(SourceMode::File, "");
    assert_eq!(send(&mut s, press(KeyCode::Tab)), Outcome::Consumed);
    assert_eq!(s.phase_name(), "source-url");
    assert!(hint_keys(&s).iter().any(|k| k == "^P"));
    assert_eq!(send(&mut s, press(KeyCode::Char('p'))), Outcome::Consumed);
    assert!(hint_keys(&s).iter().any(|k| k == "^P"));
    // With a draft, `p` types into the field instead of toggling, while `^P` still toggles.
    assert_eq!(send(&mut s, press(KeyCode::Char('h'))), Outcome::Consumed);
    assert_eq!(send(&mut s, press(KeyCode::Char('p'))), Outcome::Consumed);
    assert_eq!(
        send(
            &mut s,
            KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL)
        ),
        Outcome::Consumed
    );
    assert_eq!(s.phase_name(), "source-url");
}

#[test]
fn a_missing_file_is_an_inline_error_and_stays_in_source() {
    let mut s = screen(SourceMode::File, "no-such-movie.mkv");
    assert_eq!(send(&mut s, press(KeyCode::Enter)), Outcome::Consumed);
    assert_eq!(s.phase_name(), "source-file");
}

#[test]
fn a_bad_url_is_an_inline_error_and_stays_in_source() {
    let mut s = screen(SourceMode::Url, "ftp://example.org/movie.mp4");
    assert_eq!(send(&mut s, press(KeyCode::Enter)), Outcome::Consumed);
    assert_eq!(s.phase_name(), "source-url");
}

#[test]
fn help_is_allowed_everywhere_but_while_typing_a_source() {
    let mut file = screen(SourceMode::File, "");
    assert!(!file.allows_help_key());
    assert_eq!(send(&mut file, press(KeyCode::Tab)), Outcome::Consumed);
    assert!(!file.allows_help_key());
    let choosing = StreamingScreen::from_fixture(Fixture {
        phase: Phase::ChooseTv,
        devices: vec![tv()],
        selected_tv: Some("uuid:mock".into()),
        source_mode: SourceMode::File,
        recents: StoredState::default(),
        title: String::new(),
        source_text: String::new(),
        reason: String::new(),
        mode_label: "",
        url: String::new(),
        transport: TransportSnapshot::default(),
        error_text: String::new(),
        input_text: String::new(),
        progress: None,
        pointer_mode: false,
    });
    assert!(choosing.allows_help_key());
}

#[test]
fn ctrl_o_opens_pick_file_disables_help_and_esc_returns_to_source() {
    let mut s = screen(SourceMode::File, "draft.mkv");
    assert_eq!(
        send(
            &mut s,
            KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL)
        ),
        Outcome::Consumed
    );
    assert_eq!(s.phase_name(), "pick-file");
    assert!(!s.allows_help_key());
    assert!(hint_keys(&s).iter().any(|k| k == "^H"));
    // Typing filters; first Esc clears filter, second Esc returns to Source.
    assert_eq!(send(&mut s, press(KeyCode::Char('m'))), Outcome::Consumed);
    assert_eq!(send(&mut s, press(KeyCode::Esc)), Outcome::Consumed);
    assert_eq!(s.phase_name(), "pick-file");
    assert_eq!(send(&mut s, press(KeyCode::Esc)), Outcome::Consumed);
    assert_eq!(s.phase_name(), "source-file");
}

#[test]
fn esc_in_failed_returns_to_source_instead_of_closing() {
    let mut s = StreamingScreen::from_fixture(Fixture {
        phase: Phase::Failed {
            retry: hayato_streaming::screen::RetryTarget::Cast,
        },
        devices: vec![tv()],
        selected_tv: Some("uuid:mock".into()),
        source_mode: SourceMode::File,
        recents: StoredState::default(),
        title: String::new(),
        source_text: "demo.mkv".into(),
        reason: String::new(),
        mode_label: "",
        url: String::new(),
        transport: TransportSnapshot::default(),
        error_text: "TV did not answer".into(),
        input_text: "demo.mkv".into(),
        progress: None,
        pointer_mode: false,
    });
    assert!(hint_keys(&s).iter().any(|k| k == "?"));
    assert_eq!(send(&mut s, press(KeyCode::Esc)), Outcome::Consumed);
    assert_eq!(s.phase_name(), "source-file");
}

#[test]
fn failed_screen_arrows_move_cursor_and_enter_dispatches_action() {
    let make = || {
        StreamingScreen::from_fixture(Fixture {
            phase: Phase::Failed {
                retry: hayato_streaming::screen::RetryTarget::Cast,
            },
            devices: vec![tv()],
            selected_tv: Some("uuid:mock".into()),
            source_mode: SourceMode::File,
            recents: StoredState::default(),
            title: String::new(),
            source_text: "demo.mkv".into(),
            reason: String::new(),
            mode_label: "",
            url: String::new(),
            transport: TransportSnapshot::default(),
            error_text: "TV is busy (UPnP 701)".into(),
            input_text: "demo.mkv".into(),
            progress: None,
            pointer_mode: false,
        })
    };

    // Down once -> Change source; Up back clamps at Retry.
    let mut s = make();
    assert_eq!(send(&mut s, press(KeyCode::Down)), Outcome::Consumed);
    assert_eq!(send(&mut s, press(KeyCode::Enter)), Outcome::Consumed);
    assert_eq!(s.phase_name(), "source-file");

    // Down twice (or j/j) -> Choose another TV; extra Down clamps at 2.
    let mut s = make();
    assert_eq!(send(&mut s, press(KeyCode::Char('j'))), Outcome::Consumed);
    assert_eq!(send(&mut s, press(KeyCode::Char('j'))), Outcome::Consumed);
    assert_eq!(send(&mut s, press(KeyCode::Down)), Outcome::Consumed);
    assert_eq!(send(&mut s, press(KeyCode::Enter)), Outcome::Consumed);
    assert_eq!(s.phase_name(), "choose-tv");

    // Down then Up -> back to Retry; missing fixture file stays in failed (not source/choose-tv).
    let mut s = make();
    assert_eq!(send(&mut s, press(KeyCode::Down)), Outcome::Consumed);
    assert_eq!(send(&mut s, press(KeyCode::Up)), Outcome::Consumed);
    assert_eq!(send(&mut s, press(KeyCode::Enter)), Outcome::Consumed);
    assert_eq!(s.phase_name(), "failed");
}

#[test]
fn parse_tui_args_accepts_file_flag_and_rejects_cli_subcommands() {
    assert_eq!(hayato_streaming::parse_tui_args(&[]), Some(None));
    assert_eq!(
        hayato_streaming::parse_tui_args(&["--file".into(), "/tmp/demo.mkv".into()]),
        Some(Some("/tmp/demo.mkv".into()))
    );
    assert_eq!(
        hayato_streaming::parse_tui_args(&["tui".into(), "--file".into(), "/tmp/a.mp4".into()]),
        Some(Some("/tmp/a.mp4".into()))
    );
    assert_eq!(hayato_streaming::parse_tui_args(&["discover".into()]), None);
}

#[test]
fn playing_s_opens_subtitles_and_sync_keys_update_offset() {
    let mut recents = StoredState::default();
    recents.subtitles.provider = Some(hayato_streaming::subtitles::SubProvider::Wyzie);
    recents.subtitles.api_key = Some("test-key".into());
    let mut s = StreamingScreen::from_fixture(Fixture {
        phase: Phase::Playing,
        devices: vec![tv()],
        selected_tv: Some("uuid:mock".into()),
        source_mode: SourceMode::File,
        recents,
        title: "Inception.2010.1080p.WEB-DL.mkv".into(),
        source_text: "/home/brunux/Videos/Inception.2010.1080p.WEB-DL.mkv".into(),
        reason: String::new(),
        mode_label: "remux",
        url: String::new(),
        transport: TransportSnapshot::default(),
        error_text: String::new(),
        input_text: String::new(),
        progress: None,
        pointer_mode: false,
    });
    assert_eq!(send(&mut s, press(KeyCode::Char('s'))), Outcome::Consumed);
    assert_eq!(s.phase_name(), "subtitles");
    assert_eq!(send(&mut s, press(KeyCode::Char(']'))), Outcome::Consumed);
    assert_eq!(send(&mut s, press(KeyCode::Char('['))), Outcome::Consumed);
    assert_eq!(send(&mut s, press(KeyCode::Char('o'))), Outcome::Consumed);
    assert_eq!(s.phase_name(), "subtitle-search");
    assert!(hint_keys(&s).iter().any(|k| k == "b"));
    assert_eq!(send(&mut s, press(KeyCode::Esc)), Outcome::Consumed);
    assert_eq!(s.phase_name(), "subtitles");
    // No live CastWorker in fixture, so return_from_subtitles falls back safely to Source.
    assert_eq!(send(&mut s, press(KeyCode::Esc)), Outcome::Consumed);
    assert_eq!(s.phase_name(), "source-file");
}

#[test]
fn subtitle_search_hit_uses_stride_2_scroll_and_visible_results() {
    use hayato_streaming::sub_ui::{SearchFilter, SubReturnTo, SubUiState};
    use hayato_streaming::subtitles::{SubProvider, SubtitleResult};
    use hayato_ui::{App, Header};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let mk = |id: &str, rel: &str, hi: bool| SubtitleResult {
        id: id.into(),
        release: rel.into(),
        language: "es".into(),
        provider: SubProvider::Wyzie,
        source_site: "charlie".into(),
        format: "srt".into(),
        encoding: "UTF-8".into(),
        hearing_impaired: hi,
        forced: false,
        fps: "23.976".into(),
        downloads: Some(100),
        uploader: String::new(),
        match_label: "partial",
        matched_tags: vec![],
        download_url: format!("https://sub.wyzie.io/c/{id}"),
        file_id: None,
    };
    let recents = StoredState::default();
    let mut sub = SubUiState::new(&recents.subtitles);
    sub.results = vec![
        mk("r0", "First.HI", true),
        mk("r1", "Second.Clean", false),
        mk("r2", "Third.Clean", false),
    ];
    sub.search_filter = SearchFilter::NoHi;
    sub.search_cursor = 1;
    sub.search_scroll = 1; // scrolls past r1 so slot 0 points to visible index 1 (r2).

    let mut s = StreamingScreen::from_fixture(Fixture {
        phase: Phase::SubtitleSearch {
            return_to: SubReturnTo::Playing,
        },
        devices: vec![tv()],
        selected_tv: Some("uuid:mock".into()),
        source_mode: SourceMode::File,
        recents,
        title: "movie.mkv".into(),
        source_text: "/tmp/movie.mkv".into(),
        reason: String::new(),
        mode_label: "remux",
        url: String::new(),
        transport: TransportSnapshot::default(),
        error_text: String::new(),
        input_text: String::new(),
        progress: None,
        pointer_mode: false,
    })
    .with_sub_state(sub);

    let mut app = App::new(Header::new("Hayato").subtitle("Streaming"))
        .design(Design::solarized().with_reduced_motion(true))
        .screen(&mut s);
    let mut terminal = Terminal::new(TestBackend::new(152, 45)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();

    // First visible row inside the Search Online list card (left pane starts after TV rail).
    let design = Design::solarized().with_reduced_motion(true);
    let body = ratatui::layout::Rect::new(0, 2, 152, 42);
    assert_eq!(s.hit(body, 60, 7, &design), Some(8001));
}

#[test]
fn source_recents_delete_and_undo_keep_focus_and_unwind_cleanly() {
    let recents = StoredState {
        recents: vec![
            hayato_streaming::store::RecentFile {
                path: "/tmp/first.mkv".into(),
                played_at: 2,
                missing: false,
            },
            hayato_streaming::store::RecentFile {
                path: "/tmp/second.mp4".into(),
                played_at: 1,
                missing: false,
            },
        ],
        ..StoredState::default()
    };
    let mut s = StreamingScreen::from_fixture(Fixture {
        phase: Phase::Source {
            mode: SourceMode::File,
        },
        devices: vec![tv()],
        selected_tv: Some("uuid:mock".into()),
        source_mode: SourceMode::File,
        recents,
        title: String::new(),
        source_text: String::new(),
        reason: String::new(),
        mode_label: "",
        url: String::new(),
        transport: TransportSnapshot::default(),
        error_text: String::new(),
        input_text: String::new(),
        progress: None,
        pointer_mode: false,
    });
    // Down focuses Recents; Del removes selected history entry (with undo hint).
    assert_eq!(send(&mut s, press(KeyCode::Down)), Outcome::Consumed);
    assert!(hint_keys(&s).iter().any(|k| k == "Del"));
    assert_eq!(send(&mut s, press(KeyCode::Delete)), Outcome::Consumed);
    assert!(hint_keys(&s).iter().any(|k| k == "^Z"));
    // Undo restores the removed entry.
    assert_eq!(
        send(
            &mut s,
            KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL)
        ),
        Outcome::Consumed
    );
    assert!(!hint_keys(&s).iter().any(|k| k == "^Z"));
    // Esc unwinds Recents -> Input -> ChooseTv.
    assert_eq!(send(&mut s, press(KeyCode::Esc)), Outcome::Consumed);
    assert_eq!(s.phase_name(), "source-file");
    assert!(hint_keys(&s).iter().any(|k| k == "^O"));
    assert_eq!(send(&mut s, press(KeyCode::Esc)), Outcome::Consumed);
    assert_eq!(s.phase_name(), "choose-tv");
}

#[test]
fn playing_focus_switches_between_controls_and_subtitles_and_esc_unwinds() {
    let mut s = StreamingScreen::from_fixture(Fixture {
        phase: Phase::Playing,
        devices: vec![tv()],
        selected_tv: Some("uuid:mock".into()),
        source_mode: SourceMode::File,
        recents: StoredState::default(),
        title: "demo.mkv".into(),
        source_text: "/tmp/demo.mkv".into(),
        reason: String::new(),
        mode_label: "remux",
        url: String::new(),
        transport: TransportSnapshot::default(),
        error_text: String::new(),
        input_text: String::new(),
        progress: None,
        pointer_mode: false,
    });
    assert!(hint_keys(&s).iter().any(|k| k == "Space"));
    assert!(hint_keys(&s).iter().any(|k| k == "-+"));
    // Down auto-focuses embedded Subtitles pane.
    assert_eq!(send(&mut s, press(KeyCode::Down)), Outcome::Consumed);
    assert!(hint_keys(&s).iter().any(|k| k == "[]"));
    // Up at row 0 returns focus cleanly to Controls.
    assert_eq!(send(&mut s, press(KeyCode::Up)), Outcome::Consumed);
    assert!(hint_keys(&s).iter().any(|k| k == "Space"));
    // Down again, then Esc unwinds Subtitles -> Controls instead of closing the window.
    assert_eq!(send(&mut s, press(KeyCode::Down)), Outcome::Consumed);
    assert!(hint_keys(&s).iter().any(|k| k == "[]"));
    assert_eq!(send(&mut s, press(KeyCode::Esc)), Outcome::Consumed);
    assert!(hint_keys(&s).iter().any(|k| k == "Space"));
    // Tab toggles back to Subtitles, and a second Esc in Controls closes.
    assert_eq!(send(&mut s, press(KeyCode::Tab)), Outcome::Consumed);
    assert!(hint_keys(&s).iter().any(|k| k == "[]"));
    assert_eq!(send(&mut s, press(KeyCode::Esc)), Outcome::Consumed);
    assert_eq!(send(&mut s, press(KeyCode::Esc)), Outcome::Continue);
}

#[test]
fn local_mpv_hides_volume_and_proxy_controls_and_adapts_verbs() {
    use hayato_streaming::session::LOCAL_TARGET_ID;

    let mut s = StreamingScreen::from_fixture(Fixture {
        phase: Phase::Source {
            mode: SourceMode::Url,
        },
        devices: vec![tv()],
        selected_tv: Some(LOCAL_TARGET_ID.into()),
        source_mode: SourceMode::Url,
        recents: StoredState::default(),
        title: String::new(),
        source_text: String::new(),
        reason: String::new(),
        mode_label: "mpv",
        url: String::new(),
        transport: TransportSnapshot::default(),
        error_text: String::new(),
        input_text: String::new(),
        progress: None,
        pointer_mode: false,
    });
    let hints = hint_keys(&s);
    assert!(!hints.iter().any(|k| k == "^P"));
    assert!(s.keybar().unwrap_or(&[]).iter().any(|h| h.label == "play"));

    let mut playing = StreamingScreen::from_fixture(Fixture {
        phase: Phase::Playing,
        devices: vec![tv()],
        selected_tv: Some(LOCAL_TARGET_ID.into()),
        source_mode: SourceMode::File,
        recents: StoredState::default(),
        title: "demo.mkv".into(),
        source_text: "/tmp/demo.mkv".into(),
        reason: "native playback in mpv (no ffmpeg transcoding)".into(),
        mode_label: "mpv",
        url: "local IPC (0600)".into(),
        transport: TransportSnapshot {
            state: "PLAYING".into(),
            status: "OK".into(),
            position_secs: Some(12),
            duration_secs: Some(120),
            volume: None,
            muted: None,
        },
        error_text: String::new(),
        input_text: String::new(),
        progress: None,
        pointer_mode: false,
    });
    assert!(!hint_keys(&playing).iter().any(|k| k == "-+"));
    assert_eq!(
        send(&mut playing, press(KeyCode::Char('+'))),
        Outcome::Consumed
    );
    assert_eq!(
        send(&mut playing, press(KeyCode::Char('-'))),
        Outcome::Consumed
    );
    assert_eq!(
        send(&mut playing, press(KeyCode::Char('m'))),
        Outcome::Consumed
    );
    let _ = &mut s;
}

#[test]
fn switching_file_and_url_keeps_separate_drafts() {
    let mut s = screen(SourceMode::Url, "magnet:?xt=urn:btih:0123456789abcdef");
    // Switching URL -> File clears the visible field instead of leaking the magnet URI.
    assert_eq!(send(&mut s, press(KeyCode::Tab)), Outcome::Consumed);
    assert_eq!(s.phase_name(), "source-file");
    // Pressing Esc now backs out to ChooseTv instead of clearing the hidden magnet draft.
    assert_eq!(send(&mut s, press(KeyCode::Esc)), Outcome::Consumed);
    assert_eq!(s.phase_name(), "choose-tv");

    // Going URL -> File -> URL preserves both drafts cleanly.
    let mut s2 = screen(SourceMode::Url, "magnet:?xt=urn:btih:0123456789abcdef");
    assert_eq!(send(&mut s2, press(KeyCode::Tab)), Outcome::Consumed);
    assert_eq!(s2.phase_name(), "source-file");
    assert_eq!(send(&mut s2, press(KeyCode::Tab)), Outcome::Consumed);
    assert_eq!(s2.phase_name(), "source-url");
    // Draft is still present in URL mode, so first Esc clears it instead of leaving Source.
    assert_eq!(send(&mut s2, press(KeyCode::Esc)), Outcome::Consumed);
    assert_eq!(s2.phase_name(), "source-url");
    assert_eq!(send(&mut s2, press(KeyCode::Esc)), Outcome::Consumed);
    assert_eq!(s2.phase_name(), "choose-tv");
}
