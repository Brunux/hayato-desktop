//! A steady-state Playing frame copies cached cells: no per-frame format! or
//! string clones. The single test in this binary counts every allocation.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use hayato_streaming::screen::{Fixture, Phase, SourceMode, StreamingScreen};
use hayato_streaming::session::TransportSnapshot;
use hayato_streaming::ssdp::Device;
use hayato_streaming::store::StoredState;
use hayato_ui::{App, Design, Header};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.realloc(pointer, layout, new_size) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc_zeroed(layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn tv() -> Device {
    Device {
        name: "[LG] webOS TV UP7700PSB".into(),
        manufacturer: "LG Electronics.".into(),
        model: "LG TV".into(),
        udn: "uuid:2b077802-4c76-333f-f4a4-3127ea4cfc31".into(),
        location: "http://192.168.100.13:1503/".into(),
        av_transport: "http://192.168.100.13:1503/AVTransport/x/control.xml".into(),
        rendering_control: "http://192.168.100.13:1503/RenderingControl/x/control.xml".into(),
    }
}

#[test]
fn a_playing_frame_allocates_at_most_a_constant() {
    const FRAMES: usize = 100;
    let mut screen = StreamingScreen::from_fixture(Fixture {
        phase: Phase::Playing,
        devices: vec![tv()],
        selected_tv: Some("uuid:2b077802-4c76-333f-f4a4-3127ea4cfc31".into()),
        source_mode: SourceMode::File,
        recents: StoredState::default(),
        title: "demo.mkv".into(),
        source_text: "Videos/demo.mkv".into(),
        reason: "remux to MPEG-TS (video copy)".into(),
        mode_label: "remux",
        url: "http://192.168.100.14:49152/s/demo.mkv?token=abc".into(),
        transport: TransportSnapshot {
            state: "PLAYING".into(),
            status: "OK".into(),
            position_secs: Some(12),
            duration_secs: Some(3723),
            volume: Some(61),
            muted: Some(false),
        },
        error_text: String::new(),
        input_text: String::new(),
        progress: None,
        pointer_mode: false,
    });
    let mut app = App::new(Header::new("Hayato").subtitle("Streaming"))
        .design(Design::solarized().with_reduced_motion(true))
        .screen(&mut screen);
    let mut terminal = Terminal::new(TestBackend::new(152, 45)).unwrap();

    for _ in 0..10 {
        terminal.draw(|frame| app.render(frame)).unwrap();
    }
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    for _ in 0..FRAMES {
        terminal.draw(|frame| app.render(frame)).unwrap();
    }
    let after = ALLOCATIONS.load(Ordering::Relaxed);
    let per_frame = (after - before) as f64 / FRAMES as f64;
    assert!(
        per_frame <= 2.0,
        "a Playing frame allocated {per_frame} times: draw is rebuilding strings per frame"
    );
    eprintln!("playing allocations per frame: {per_frame}");
}
