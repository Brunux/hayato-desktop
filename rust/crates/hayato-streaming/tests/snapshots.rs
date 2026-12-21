//! Golden snapshots of the Streaming Studio phases at both grids: the compact
//! single card (`80×24`) and the wide TV rail + main card (`152×45`).
//!
//! Run with `UPDATE_SNAPSHOTS=1 cargo test -p hayato-streaming --test snapshots`
//! to regenerate. `check-desktop.sh` fails when one of these files is missing.

use std::fs;
use std::path::{Path, PathBuf};

use hayato_streaming::pick::{PickEntry, PickState};
use hayato_streaming::screen::{
    AfterStop, Fixture, Phase, RetryTarget, SourceMode, StreamingScreen,
};
use hayato_streaming::session::{CastStep, TransportSnapshot};
use hayato_streaming::ssdp::Device;
use hayato_streaming::store::{RecentFile, StoredState, SubtitleTryStatus};
use hayato_streaming::sub_ui::{SubReturnTo, SubUiState, SubWizardStep};
use hayato_streaming::subtitles::{SubProvider, SubtitleResult, SubtitleTrack, TrackSource};
use hayato_ui::{App, Design, Glyph, Header, Row};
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
    "pick-file",
    "casting-probe",
    "casting-remux",
    "casting-transcode",
    "playing",
    "playing-paused",
    "playing-live",
    "playing-pointer",
    "subtitles",
    "subtitle-search",
    "subtitle-wizard",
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
                path: "Videos/Inception.2010.1080p.WEB-DL.x264.AAC.mkv".into(),
                played_at: 1,
                missing: false,
            },
            RecentFile {
                path: "Downloads/Dune.Part.Two.2024.2160p.HEVC.mkv".into(),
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
fn playing_local_mpv_hides_volume_and_shows_live_subtitles() {
    use hayato_streaming::session::LOCAL_TARGET_ID;
    snapshots("playing-local-mpv", || {
        let mut f = fixture(Phase::Playing, vec![lg_tv(), bedroom_tv()], false);
        f.selected_tv = Some(LOCAL_TARGET_ID.into());
        f.mode_label = "mpv";
        f.reason = "native playback in mpv (no ffmpeg transcoding)".into();
        f.url = "local IPC (0600)".into();
        f.transport.volume = None;
        f.transport.muted = None;
        f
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
fn pick_file_lists_parent_dirs_and_media_on_both_grids() {
    for (width, height) in SIZES {
        let pick = PickState::from_fixture(
            "~/Videos/",
            vec![
                Row::new("..").glyph(Glyph::ArrowUp).detail("parent folder"),
                Row::new("holiday/").glyph(Glyph::Folder),
                Row::new("demo.mkv")
                    .glyph(Glyph::Video)
                    .detail("1.4 GB · today"),
                Row::new("concert.mkv")
                    .glyph(Glyph::Video)
                    .detail("2.1 GB · last week"),
                Row::new("notes.txt")
                    .glyph(Glyph::File)
                    .detail("2 KB · yesterday"),
            ],
            vec![
                PickEntry::Parent(PathBuf::from("/home/brunux")),
                PickEntry::Dir(PathBuf::from("/home/brunux/Videos/holiday")),
                PickEntry::File(PathBuf::from("/home/brunux/Videos/demo.mkv")),
                PickEntry::File(PathBuf::from("/home/brunux/Videos/concert.mkv")),
                PickEntry::File(PathBuf::from("/home/brunux/Videos/notes.txt")),
            ],
            "1 dir · 3 files",
            None,
        );
        let mut screen = StreamingScreen::from_fixture(fixture(
            Phase::PickFile,
            vec![lg_tv(), bedroom_tv()],
            false,
        ))
        .with_pick_state(pick);
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::new(Header::new("Hayato").subtitle("Streaming"))
            .design(design())
            .screen(&mut screen);
        terminal.draw(|frame| app.render(frame)).unwrap();
        let rendered = text(terminal.backend().buffer());
        snapshot(&format!("streaming-pick-file-{width}x{height}"), &rendered);
    }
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
fn subtitles_panel_and_search_and_wizard_render_cleanly() {
    let movie = PathBuf::from("/home/brunux/Videos/Star.Wars.Episode.III.2005.1080p.BluRay.mkv");
    let sample_srt = b"1\n00:00:10,000 --> 00:00:16,000\nThis is where the fun begins.\n";

    let results = vec![
        SubtitleResult {
            id: "wyzie-a".into(),
            release: "Star.Wars.Episode.III.2005.1080p.BluRay.x264-GROUP".into(),
            language: "es".into(),
            provider: SubProvider::Wyzie,
            source_site: "charlie".into(),
            format: "srt".into(),
            encoding: "UTF-8".into(),
            hearing_impaired: false,
            forced: false,
            fps: "23.976".into(),
            downloads: Some(3240),
            uploader: String::new(),
            match_label: "high match",
            matched_tags: vec!["1080p", "BluRay"],
            download_url: "https://sub.wyzie.io/c/a".into(),
            file_id: None,
        },
        SubtitleResult {
            id: "wyzie-b".into(),
            release: "Star.Wars.III.Revenge.of.the.Sith.2005.720p.WEBRip".into(),
            language: "es".into(),
            provider: SubProvider::Wyzie,
            source_site: "oscar".into(),
            format: "srt".into(),
            encoding: "UTF-8".into(),
            hearing_impaired: true,
            forced: false,
            fps: "25".into(),
            downloads: Some(980),
            uploader: String::new(),
            match_label: "partial",
            matched_tags: vec![],
            download_url: "https://sub.wyzie.io/c/b".into(),
            file_id: None,
        },
        SubtitleResult {
            id: "wyzie-c".into(),
            release: "Star.Wars.III.2005.DVDScr.XviD-OLD".into(),
            language: "es".into(),
            provider: SubProvider::Wyzie,
            source_site: "delta".into(),
            format: "srt".into(),
            encoding: "CP1252".into(),
            hearing_impaired: false,
            forced: false,
            fps: "25".into(),
            downloads: Some(120),
            uploader: String::new(),
            match_label: "partial",
            matched_tags: vec![],
            download_url: "https://sub.wyzie.io/c/c".into(),
            file_id: None,
        },
    ];

    for (name, phase) in [
        (
            "subtitles",
            Phase::Subtitles {
                return_to: SubReturnTo::Playing,
            },
        ),
        (
            "subtitle-search",
            Phase::SubtitleSearch {
                return_to: SubReturnTo::Playing,
            },
        ),
        (
            "subtitle-wizard",
            Phase::SubtitleWizard {
                step: SubWizardStep::Provider,
                return_to: SubReturnTo::Playing,
            },
        ),
    ] {
        for (width, height) in SIZES {
            let mut f = fixture(phase.clone(), vec![lg_tv(), bedroom_tv()], false);
            f.title = "Star.Wars.Episode.III.2005.1080p.BluRay.mkv".into();
            f.source_text = movie.display().to_string();
            f.recents.subtitles.provider = Some(SubProvider::Wyzie);
            f.recents.subtitles.default_lang = "es".into();
            f.recents.subtitles.api_key = Some("redacted-key".into());
            f.recents.record_subtitle_status(
                "Star.Wars.Episode.III.2005.1080p.BluRay.mkv",
                "wyzie-a",
                "Star.Wars.Episode.III.2005.1080p.BluRay.x264-GROUP",
                SubtitleTryStatus::Applied,
                0,
            );
            f.recents.record_subtitle_status(
                "Star.Wars.Episode.III.2005.1080p.BluRay.mkv",
                "wyzie-c",
                "Star.Wars.III.2005.DVDScr.XviD-OLD",
                SubtitleTryStatus::OutOfSync,
                0,
            );

            let mut sub = SubUiState::new(&f.recents.subtitles);
            sub.movie_path = Some(movie.clone());
            sub.search_query
                .set("Star Wars Episode III Revenge of the Sith 2005");
            sub.tracks = vec![
                SubtitleTrack::off(),
                SubtitleTrack {
                    label: "Spanish · Star.Wars.III.es.srt".into(),
                    language: "es".into(),
                    detail: "local sidecar".into(),
                    source: TrackSource::Local {
                        path: PathBuf::from("/home/brunux/Videos/Star.Wars.III.es.srt"),
                        is_vtt: false,
                    },
                },
            ];
            sub.active_index = 1;
            sub.active_label = "Spanish · Star.Wars.III.es.srt".into();
            sub.active_raw = Some((false, sample_srt.to_vec()));
            sub.rebuild_cues();
            sub.results = results.clone();

            let mut screen = StreamingScreen::from_fixture(f).with_sub_state(sub);
            let mut app = App::new(Header::new("Hayato").subtitle("Streaming"))
                .design(design())
                .screen(&mut screen);
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| app.render(frame)).unwrap();
            snapshot(
                &format!("streaming-{name}-{width}x{height}"),
                &text(terminal.backend().buffer()),
            );
        }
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
