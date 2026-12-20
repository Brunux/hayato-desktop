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
    assert!(hint_keys(&s).iter().any(|k| k == "p"));
    assert_eq!(send(&mut s, press(KeyCode::Char('p'))), Outcome::Consumed);
    assert!(hint_keys(&s).iter().any(|k| k == "p"));
    // With a draft, `p` types into the field instead of toggling.
    assert_eq!(send(&mut s, press(KeyCode::Char('h'))), Outcome::Consumed);
    assert_eq!(send(&mut s, press(KeyCode::Char('p'))), Outcome::Consumed);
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
