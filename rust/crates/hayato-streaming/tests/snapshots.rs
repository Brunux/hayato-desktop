//! Golden snapshots of the Streaming Studio phases at both grids: the compact
//! single card (`80×24`) and the wide TV rail + main card (`152×45`).
//!
//! Run with `UPDATE_SNAPSHOTS=1 cargo test -p hayato-streaming --test snapshots`
//! to regenerate. `check-desktop.sh` fails when one of these files is missing.

use std::fs;
use std::path::{Path, PathBuf};

use hayato_streaming::screen::{
    AfterStop, Fixture, Phase, RetryTarget, SourceMode, StreamingScreen,
};
use hayato_streaming::session::{CastStep, TransportSnapshot};
use hayato_streaming::ssdp::Device;
use hayato_streaming::store::{RecentFile, StoredState};
use hayato_ui::{App, Design, Header};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

const SIZES: [(u16, u16); 2] = [(80, 24), (152, 45)];

const STATES: &[&str] = &[
    "discovering",
    "discovering-empty",
    "choose-tv",
    "no-devices",
    "source-file",
    "source-url",
    "source-url-proxy",
    "casting-probe",
    "casting-remux",
    "casting-transcode",
    "playing",
    "playing-paused",
    "playing-live",
    "playing-pointer",
    "stopping",
    "failed-cast",
    "failed-source",
    "help-playing",
];

fn design() -> Design {
    Design::solarized().with_reduced_motion(true)
}

fn lg_tv() -> Device {
    Device {
        name: "[LG] webOS TV UP7700PSB".into(),
        manufacturer: "LG Electronics.".into(),
        model: "LG TV".into(),
        udn: "uuid:2b077802-4c76-333f-f4a4-3127ea4cfc31".into(),
        location: "http://192.168.100.13:1503/".into(),
        av_transport:
            "http://192.168.100.13:1503/AVTransport/2b077802-4c76-333f-f4a4-3127ea4cfc31/control.xml"
                .into(),
        rendering_control:
            "http://192.168.100.13:1503/RenderingControl/2b077802-4c76-333f-f4a4-3127ea4cfc31/control.xml"
                .into(),
    }
}

fn bedroom_tv() -> Device {
    Device {
        name: "[LG] webOS TV SM9000PUA".into(),
        manufacturer: "LG Electronics.".into(),
        model: "LG TV".into(),
        udn: "uuid:9d1c9a50-1f7a-4f7e-9d09-2f7ee7c4a3b1".into(),
        location: "http://192.168.100.24:1503/".into(),
        av_transport:
            "http://192.168.100.24:1503/AVTransport/9d1c9a50-1f7a-4f7e-9d09-2f7ee7c4a3b1/control.xml"
                .into(),
        rendering_control:
            "http://192.168.100.24:1503/RenderingControl/9d1c9a50-1f7a-4f7e-9d09-2f7ee7c4a3b1/control.xml"
                .into(),
    }
}

fn base_recents(proxy: bool) -> StoredState {
    StoredState {
        tvs: vec![lg_tv().to_saved(), bedroom_tv().to_saved()],
        recents: vec![
            RecentFile {
                path: "Cargo.toml".into(),
                played_at: 1,
                missing: false,
            },
            RecentFile {
                path: "src/lib.rs".into(),
                played_at: 1,
                missing: false,
            },
            RecentFile {
                path: "Videos/concert.mkv".into(),
                played_at: 1,
                missing: false,
            },
        ],
        last_tv: Some("uuid:2b077802-4c76-333f-f4a4-3127ea4cfc31".into()),
        proxy,
        ..StoredState::default()
    }
}

fn playing_transport() -> TransportSnapshot {
    TransportSnapshot {
        state: "PLAYING".into(),
        status: "OK".into(),
        position_secs: Some(12),
        duration_secs: Some(3723),
        volume: Some(61),
        muted: Some(false),
    }
}

fn fixture(phase: Phase, devices: Vec<Device>, proxy: bool) -> Fixture {
    Fixture {
        phase,
        devices,
        selected_tv: Some("uuid:2b077802-4c76-333f-f4a4-3127ea4cfc31".into()),
        source_mode: SourceMode::File,
        recents: base_recents(proxy),
        title: "demo.mkv".into(),
        source_text: "/home/brunux/Videos/demo.mkv".into(),
        reason: "remux to MPEG-TS: h264 / aac fits, container .mkv does not".into(),
        mode_label: "remux",
        url: "http://192.168.100.14:49152/s/demo.mkv?token=0123456789abcdef".into(),
        transport: playing_transport(),
        error_text: String::new(),
        input_text: String::new(),
        progress: None,
        pointer_mode: false,
    }
}

fn source_fixture(mode: SourceMode, proxy: bool) -> Fixture {
    let (input, label) = match mode {
        SourceMode::File => ("/home/brunux/Videos/demo.mkv", "probing"),
        SourceMode::Url => ("https://example.org/clip.mp4", "direct"),
    };
    Fixture {
        phase: Phase::Source { mode },
        source_mode: mode,
        input_text: input.into(),
        mode_label: label,
        ..fixture(Phase::Source { mode }, vec![lg_tv(), bedroom_tv()], proxy)
    }
}

fn casting_fixture(step: CastStep, mode_label: &'static str, progress: Option<f64>) -> Fixture {
    Fixture {
        phase: Phase::Casting { step },
        mode_label,
        progress,
        ..fixture(Phase::Casting { step }, vec![lg_tv(), bedroom_tv()], false)
    }
}

fn render(fixture: Fixture, width: u16, height: u16) -> String {
    render_with(fixture, width, height, false)
}

fn render_with(fixture: Fixture, width: u16, height: u16, help: bool) -> String {
    let mut screen = StreamingScreen::from_fixture(fixture);
    let mut app = App::new(Header::new("Hayato").subtitle("Streaming"))
        .design(design())
        .screen(&mut screen);
    if help {
        app.handle(Event::Key(KeyEvent::new(
            KeyCode::Char('?'),
            KeyModifiers::NONE,
        )));
        assert!(app.help_open(), "? did not open the help overlay");
    }
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    text(terminal.backend().buffer())
}

fn text(buf: &Buffer) -> String {
    let mut out = String::new();
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            out.push_str(buf.cell((x, y)).map(|c| c.symbol()).unwrap_or(" "));
        }
        while out.ends_with(' ') {
            out.pop();
        }
        out.push('\n');
    }
    out
}

fn snapshot(name: &str, rendered: &str) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots");
    let path = dir.join(format!("{name}.txt"));
    if std::env::var("UPDATE_SNAPSHOTS").as_deref() == Ok("1") {
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, rendered).unwrap();
        return;
    }
    let expected = fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!(
            "missing snapshot {}: run UPDATE_SNAPSHOTS=1 cargo test -p hayato-streaming --test snapshots",
            path.display()
        )
    });
    assert_eq!(rendered, expected, "snapshot {} changed", path.display());
}

fn snapshots(name: &str, mut fixture: impl FnMut() -> Fixture) {
    for (width, height) in SIZES {
        snapshot(
            &format!("streaming-{name}-{width}x{height}"),
            &render(fixture(), width, height),
        );
    }
}

#[test]
fn discovering_empty_shows_the_spinner_and_the_scan_hint() {
    snapshots("discovering-empty", || {
        let mut f = fixture(Phase::Discovering, Vec::new(), false);
        f.selected_tv = None;
        f
    });
}

#[test]
fn discovering_lists_replies_as_they_arrive() {
    snapshots("discovering", || {
        fixture(Phase::Discovering, vec![lg_tv(), bedroom_tv()], false)
    });
}

#[test]
fn choose_tv_carries_the_full_rail_on_wide_and_one_card_compact() {
    snapshots("choose-tv", || {
        fixture(Phase::ChooseTv, vec![lg_tv(), bedroom_tv()], false)
    });
}

#[test]
fn no_devices_names_the_network_hint_and_scan_again() {
    snapshots("no-devices", || {
        let mut f = fixture(Phase::NoDevices, Vec::new(), false);
        f.selected_tv = None;
        f
    });
}

#[test]
fn source_file_offers_the_mode_chips_field_and_recents_with_missing() {
    snapshots("source-file", || source_fixture(SourceMode::File, false));
}

#[test]
fn source_url_shows_the_proxy_toggle_off_and_on() {
    snapshots("source-url", || source_fixture(SourceMode::Url, false));
    snapshots("source-url-proxy", || source_fixture(SourceMode::Url, true));
}

#[test]
fn casting_probe_remux_progress_and_transcode_indeterminate() {
    snapshots("casting-probe", || {
        casting_fixture(CastStep::Probing, "probing", None)
    });
    snapshots("casting-remux", || {
        casting_fixture(CastStep::Remuxing, "remux", Some(0.47))
    });
    snapshots("casting-transcode", || {
        casting_fixture(CastStep::Transcoding, "transcode", None)
    });
}

#[test]
fn playing_shows_title_source_state_progress_and_volume() {
    snapshots("playing", || {
        fixture(Phase::Playing, vec![lg_tv(), bedroom_tv()], false)
    });
}

#[test]
fn playing_paused_reads_paused_not_playing() {
    snapshots("playing-paused", || {
        let mut f = fixture(Phase::Playing, vec![lg_tv(), bedroom_tv()], false);
        f.transport.state = "PAUSED_PLAYBACK".into();
        f
    });
}

#[test]
fn playing_live_has_no_duration_and_says_live() {
    snapshots("playing-live", || {
        let mut f = fixture(Phase::Playing, vec![lg_tv(), bedroom_tv()], false);
        f.transport.duration_secs = None;
        f.transport.position_secs = Some(12);
        f
    });
}

#[test]
fn playing_pointer_variant_swaps_the_key_band_for_action_pills() {
    snapshots("playing-pointer", || {
        let mut f = fixture(Phase::Playing, vec![lg_tv(), bedroom_tv()], false);
        f.pointer_mode = true;
        f
    });
}

#[test]
fn stopping_says_what_teardown_is_doing() {
    snapshots("stopping", || {
        fixture(
            Phase::Stopping {
                then: AfterStop::Source,
            },
            vec![lg_tv(), bedroom_tv()],
            false,
        )
    });
}

#[test]
fn failed_names_the_error_source_and_the_three_ways_out() {
    snapshots("failed-cast", || {
        let mut f = fixture(
            Phase::Failed {
                retry: RetryTarget::Cast,
            },
            vec![lg_tv(), bedroom_tv()],
            false,
        );
        f.error_text = "Cast rejected by the TV (UPnP 714: Illegal MIME type)".into();
        f
    });
    snapshots("failed-source", || {
        let mut f = fixture(
            Phase::Failed {
                retry: RetryTarget::Source,
            },
            vec![lg_tv(), bedroom_tv()],
            false,
        );
        f.error_text = "ffprobe not found — install ffmpeg".into();
        f
    });
}

#[test]
fn help_overlay_builds_from_the_key_band() {
    for (width, height) in SIZES {
        let rendered = render_with(
            fixture(Phase::Playing, vec![lg_tv(), bedroom_tv()], false),
            width,
            height,
            true,
        );
        snapshot(
            &format!("streaming-help-playing-{width}x{height}"),
            &rendered,
        );
    }
}

#[test]
fn snapshots_are_checked_for_both_grids() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots");
    if std::env::var("UPDATE_SNAPSHOTS").as_deref() == Ok("1") {
        return;
    }
    for name in STATES {
        for (width, height) in SIZES {
            let path = dir.join(format!("streaming-{name}-{width}x{height}.txt"));
            assert!(path.is_file(), "missing snapshot {}", path.display());
        }
    }
}
