//! Capture hub (`hayato capture [--tab shot|record|camera|scan|colour]`, R24).
//!
//! Unifies `Shot` (`CaptureScreen`), `Record` (`StudioScreen::Screen`),
//! `Camera` (`StudioScreen::Photo`), `Scan` (OCR/QR/Translate picker), and
//! `Colour` (`ColourScreen`) behind a single [`CaptureTab`] enum and clickable
//! tab strip (`Ctrl+1..5`, `Ctrl+PgDn`/`Ctrl+PgUp`, `F23`). Live recording
//! continues to hand off to `Studio`'s `LiveHudScreen` unchanged.

use std::cell::{Cell, RefCell};
use std::process::{Command, Stdio};
use std::time::Duration;

use hayato_ui::widgets::put;
use hayato_ui::{
    BodyCtx, Design, Glyph, Header, KeyHint, ListAction, ListState, Outcome, Row, Screen,
    TextStyle, draw_card,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

use super::capture::CaptureScreen;
use super::colour::ColourScreen;
use super::studio::screen::{StudioMode, StudioScreen};

const HIT_TAB_BASE: usize = 31_000;

/// Active tab of the Capture hub (persisted as last tab in future iterations).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureTab {
    Shot,
    Record,
    Camera,
    Scan,
    Colour,
}

impl CaptureTab {
    pub const ALL: [Self; 5] = [
        Self::Shot,
        Self::Record,
        Self::Camera,
        Self::Scan,
        Self::Colour,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Shot => "Shot",
            Self::Record => "Record",
            Self::Camera => "Camera",
            Self::Scan => "Scan",
            Self::Colour => "Colour",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Shot => "shot",
            Self::Record => "record",
            Self::Camera => "camera",
            Self::Scan => "scan",
            Self::Colour => "colour",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_lowercase().as_str() {
            "shot" | "screenshot" => Some(Self::Shot),
            "record" | "studio" | "screen" => Some(Self::Record),
            "camera" | "photo" | "webcam" => Some(Self::Camera),
            "scan" | "lens" | "ocr" => Some(Self::Scan),
            "colour" | "color" | "picker" => Some(Self::Colour),
            _ => None,
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|&t| t == self).unwrap_or(0)
    }

    fn step(self, delta: isize) -> Self {
        let len = Self::ALL.len() as isize;
        let next = (self.index() as isize + delta).rem_euclid(len) as usize;
        Self::ALL[next]
    }
}

/// Canonical rows per tab, exposed for `hayato capture [--tab <tab>] --rows`.
pub fn rows(tab: CaptureTab) -> Vec<(&'static str, &'static str, &'static str)> {
    match tab {
        CaptureTab::Shot => vec![
            (
                "shot:save:screen",
                "Whole screen",
                "save to ~/Pictures/Screenshots",
            ),
            ("shot:save:area", "Area (save)", "drag a box with slurp"),
            (
                "shot:copy:area",
                "Area \u{2192} clipboard",
                "paste anywhere",
            ),
            ("shot:save:window", "Window", "click a window to capture"),
            ("annotate", "Annotate area", "arrows, text, crop (swappy)"),
        ],
        CaptureTab::Record => vec![
            (
                "record:screen",
                "Screen Record",
                "screen or area to ~/Videos",
            ),
            ("record:webcam", "Webcam Video", "camera video to ~/Videos"),
        ],
        CaptureTab::Camera => vec![("camera:photo", "Photo Snap", "webcam photo to ~/Pictures")],
        CaptureTab::Scan => vec![
            ("scan:ocr", "Text in an area", "OCR (tesseract), copied"),
            ("scan:qr", "QR code in an area", "decode a code or link"),
            (
                "scan:translate-area",
                "Translate an area",
                "OCR, then Translate",
            ),
            (
                "scan:translate-clip",
                "Translate clipboard",
                "the copied text",
            ),
        ],
        CaptureTab::Colour => vec![("colour:pick", "Pick a pixel", "copy hex & inspect palette")],
    }
}

/// Scan tab (`Capture · Scan`): non-filter action list with single-letter hotkeys
/// (`a` OCR, `q` QR, `t` Translate area, `c` Translate clipboard).
struct ScanTabScreen {
    list: ListState,
    rows_height: Cell<u16>,
    keybar: Vec<KeyHint>,
    chosen_action: Option<&'static str>,
}

impl ScanTabScreen {
    fn new() -> Self {
        let mut list = ListState::new();
        list.set_rows(vec![
            Row::new("Text in an area")
                .glyph(Glyph::Eye)
                .detail("OCR (tesseract), copied")
                .value("a"),
            Row::new("QR code in an area")
                .glyph(Glyph::Qr)
                .detail("decode a code or link")
                .value("q"),
            Row::new("Translate an area")
                .glyph(Glyph::Globe)
                .detail("OCR, then Translate")
                .value("t"),
            Row::new("Translate clipboard")
                .glyph(Glyph::Clipboard)
                .detail("the copied text")
                .value("c"),
        ]);
        Self {
            list,
            rows_height: Cell::new(10),
            keybar: vec![
                KeyHint::new("Enter", "read"),
                KeyHint::new("a/q/t/c", "quick pick"),
                KeyHint::new("Esc", "close"),
            ],
            chosen_action: None,
        }
    }

    fn action_for_index(idx: usize) -> Option<&'static str> {
        match idx {
            0 => Some("scan:ocr"),
            1 => Some("scan:qr"),
            2 => Some("scan:translate-area"),
            3 => Some("scan:translate-clip"),
            _ => None,
        }
    }

    fn trigger(&mut self, action: &'static str) -> Outcome {
        self.chosen_action = Some(action);
        Outcome::Done(hayato_ui::app::exit::OK)
    }
}

impl Screen for ScanTabScreen {
    fn draw(&mut self, ctx: &mut BodyCtx) {
        let inner = draw_card(ctx.buf, ctx.area, ctx.design, Some("What to read"), true);
        self.rows_height.set(inner.height);
        self.list.render(inner, ctx.buf, ctx.design, true);
    }

    fn key(&mut self, key: KeyEvent, design: &Design) -> Outcome {
        if key.kind != KeyEventKind::Press {
            return Outcome::Continue;
        }
        let plain = !key.modifiers.contains(KeyModifiers::CONTROL)
            && !key.modifiers.contains(KeyModifiers::ALT);
        if plain {
            match key.code {
                KeyCode::Char('a') => return self.trigger("scan:ocr"),
                KeyCode::Char('q') => return self.trigger("scan:qr"),
                KeyCode::Char('t') => return self.trigger("scan:translate-area"),
                KeyCode::Char('c') => return self.trigger("scan:translate-clip"),
                _ => {}
            }
        }
        match self.list.handle(key, self.rows_height.get(), design) {
            ListAction::Activated(idx) => {
                if let Some(act) = Self::action_for_index(idx) {
                    self.trigger(act)
                } else {
                    Outcome::Continue
                }
            }
            _ => Outcome::Continue,
        }
    }

    fn hit(&self, area: Rect, x: u16, y: u16, design: &Design) -> Option<usize> {
        let inner = Rect {
            x: area.x + 2,
            y: area.y + 1,
            width: area.width.saturating_sub(4),
            height: area.height.saturating_sub(2),
        };
        self.list.hit_row(inner, x, y, design)
    }

    fn click(&mut self, row: Option<usize>) -> Outcome {
        if let Some(vis) = row {
            self.list.set_cursor(vis);
            if let Some(idx) = self.list.selected_index()
                && let Some(act) = Self::action_for_index(idx)
            {
                return self.trigger(act);
            }
        }
        Outcome::Continue
    }

    fn keybar(&self) -> Option<&[KeyHint]> {
        Some(&self.keybar)
    }
}

pub struct CaptureHubScreen {
    active: CaptureTab,
    for_test: bool,
    shot: Option<CaptureScreen>,
    record: Option<StudioScreen>,
    camera: Option<StudioScreen>,
    scan: ScanTabScreen,
    colour: Option<ColourScreen>,
    tab_hits: RefCell<Vec<(CaptureTab, Rect)>>,
    header: Header,
    keybar: Vec<KeyHint>,
}

impl CaptureHubScreen {
    pub fn new(initial: CaptureTab) -> Self {
        Self::build(initial, false)
    }

    pub fn for_test(initial: CaptureTab) -> Self {
        Self::build(initial, true)
    }

    fn build(initial: CaptureTab, for_test: bool) -> Self {
        let mut screen = Self {
            active: initial,
            for_test,
            shot: None,
            record: None,
            camera: None,
            scan: ScanTabScreen::new(),
            colour: None,
            tab_hits: RefCell::new(Vec::new()),
            header: Header::new("Hayato"),
            keybar: Vec::new(),
        };
        screen.ensure_active();
        screen.sync_chrome();
        screen
    }

    pub fn active_tab(&self) -> CaptureTab {
        self.active
    }

    fn ensure_active(&mut self) {
        match self.active {
            CaptureTab::Shot => {
                if self.shot.is_none() {
                    self.shot = Some(CaptureScreen::new());
                }
            }
            CaptureTab::Record => {
                if self.record.is_none() {
                    self.record = Some(if self.for_test {
                        StudioScreen::for_test_embedded(StudioMode::Screen)
                    } else {
                        StudioScreen::new_embedded(StudioMode::Screen)
                    });
                }
            }
            CaptureTab::Camera => {
                if self.camera.is_none() {
                    self.camera = Some(if self.for_test {
                        StudioScreen::for_test_embedded(StudioMode::Photo)
                    } else {
                        StudioScreen::new_embedded(StudioMode::Photo)
                    });
                }
            }
            CaptureTab::Scan => {}
            CaptureTab::Colour => {
                if self.colour.is_none() {
                    self.colour = Some(ColourScreen::new());
                }
            }
        }
    }

    fn active_ref(&self) -> Option<&dyn Screen> {
        match self.active {
            CaptureTab::Shot => self.shot.as_ref().map(|s| s as &dyn Screen),
            CaptureTab::Record => self.record.as_ref().map(|s| s as &dyn Screen),
            CaptureTab::Camera => self.camera.as_ref().map(|s| s as &dyn Screen),
            CaptureTab::Scan => Some(&self.scan as &dyn Screen),
            CaptureTab::Colour => self.colour.as_ref().map(|s| s as &dyn Screen),
        }
    }

    fn active_mut(&mut self) -> Option<&mut dyn Screen> {
        match self.active {
            CaptureTab::Shot => self.shot.as_mut().map(|s| s as &mut dyn Screen),
            CaptureTab::Record => self.record.as_mut().map(|s| s as &mut dyn Screen),
            CaptureTab::Camera => self.camera.as_mut().map(|s| s as &mut dyn Screen),
            CaptureTab::Scan => Some(&mut self.scan as &mut dyn Screen),
            CaptureTab::Colour => self.colour.as_mut().map(|s| s as &mut dyn Screen),
        }
    }

    fn switch_tab(&mut self, tab: CaptureTab) {
        if self.active != tab {
            self.active = tab;
            self.ensure_active();
            self.sync_chrome();
        }
    }

    fn sync_chrome(&mut self) {
        let subtitle = format!("Capture \u{00b7} {}", self.active.label());
        let raw_status = self
            .active_ref()
            .and_then(|s| s.header())
            .and_then(|h| h.status.clone())
            .unwrap_or_else(|| "ready".to_string());
        let status = if raw_status.chars().count() > 42 {
            let mut s: String = raw_status.chars().take(41).collect();
            s.push('\u{2026}');
            s
        } else {
            raw_status
        };
        self.header = Header::new("Hayato").subtitle(subtitle).status(status);

        let mut hints: Vec<KeyHint> = self
            .active_ref()
            .and_then(|s| s.keybar())
            .map(|slice| slice.to_vec())
            .unwrap_or_default();
        let esc = hints
            .last()
            .is_some_and(|h| h.key == "Esc")
            .then(|| hints.pop().unwrap());
        if !hints.iter().any(|h| h.key == "^1-5") {
            hints.push(KeyHint::new("^1-5", "tab"));
        }
        if !hints.iter().any(|h| h.key == "?") {
            hints.push(KeyHint::new("?", "keys"));
        }
        if let Some(esc_hint) = esc {
            hints.push(esc_hint);
        } else {
            hints.push(KeyHint::new("Esc", "close"));
        }
        self.keybar = hints;
    }

    fn split_area(area: Rect, design: &Design) -> (Rect, Rect) {
        let strip_h = design.row_stride().max(1).min(area.height);
        let strip = Rect {
            x: area.x,
            y: area.y,
            width: area.width,
            height: strip_h,
        };
        let content = Rect {
            x: area.x,
            y: area.y.saturating_add(strip_h),
            width: area.width,
            height: area.height.saturating_sub(strip_h),
        };
        (strip, content)
    }

    fn draw_tab_strip(&self, ctx: &mut BodyCtx, strip: Rect) {
        let mut hits = self.tab_hits.borrow_mut();
        hits.clear();
        let mut x = strip.x.saturating_add(1);
        let y = strip.y;
        for tab in CaptureTab::ALL {
            let active = tab == self.active;
            let text = if active {
                format!("[ {} ]", tab.label())
            } else {
                format!("  {}  ", tab.label())
            };
            let w = UnicodeWidthStr::width(text.as_str()) as u16;
            if x >= strip.right() {
                break;
            }
            let style = if active {
                ctx.design.style(TextStyle::Title)
            } else {
                ctx.design.style(TextStyle::Dim)
            };
            let end_x = put(ctx.buf, x, y, &text, strip.right().saturating_sub(x), style);
            hits.push((
                tab,
                Rect {
                    x,
                    y,
                    width: end_x
                        .saturating_sub(x)
                        .max(w.min(strip.right().saturating_sub(x))),
                    height: strip.height,
                },
            ));
            x = end_x.saturating_add(1);
        }
        let hint = "^1 \u{2026} ^5";
        let hint_w = UnicodeWidthStr::width(hint) as u16;
        if strip.right().saturating_sub(x) > hint_w + 1 {
            let hx = strip.right().saturating_sub(hint_w + 1);
            put(
                ctx.buf,
                hx,
                y,
                hint,
                hint_w,
                ctx.design.style(TextStyle::Dim),
            );
        }
    }
}

impl Screen for CaptureHubScreen {
    fn draw(&mut self, ctx: &mut BodyCtx) {
        let (strip, content) = Self::split_area(ctx.area, ctx.design);
        self.draw_tab_strip(ctx, strip);
        self.ensure_active();
        if let Some(child) = self.active_mut() {
            let mut child_ctx = BodyCtx {
                area: content,
                buf: ctx.buf,
                design: ctx.design,
            };
            child.draw(&mut child_ctx);
        }
    }

    fn key(&mut self, key: KeyEvent, design: &Design) -> Outcome {
        if key.kind != KeyEventKind::Press {
            return Outcome::Continue;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl {
            let switched = match key.code {
                KeyCode::Char('1') => Some(CaptureTab::Shot),
                KeyCode::Char('2') => Some(CaptureTab::Record),
                KeyCode::Char('3') => Some(CaptureTab::Camera),
                KeyCode::Char('4') => Some(CaptureTab::Scan),
                KeyCode::Char('5') => Some(CaptureTab::Colour),
                KeyCode::PageDown => Some(self.active.step(1)),
                KeyCode::PageUp => Some(self.active.step(-1)),
                KeyCode::Tab => Some(self.active.step(
                    if key.modifiers.contains(KeyModifiers::SHIFT) {
                        -1
                    } else {
                        1
                    },
                )),
                KeyCode::BackTab => Some(self.active.step(-1)),
                _ => None,
            };
            if let Some(tab) = switched {
                self.switch_tab(tab);
                return Outcome::Consumed;
            }
        }
        if key.code == KeyCode::F(23) {
            self.switch_tab(self.active.step(1));
            return Outcome::Consumed;
        }
        self.ensure_active();
        let outcome = self
            .active_mut()
            .map_or(Outcome::Continue, |child| child.key(key, design));
        self.sync_chrome();
        outcome
    }

    fn hit(&self, area: Rect, x: u16, y: u16, design: &Design) -> Option<usize> {
        for (idx, (_, rect)) in self.tab_hits.borrow().iter().enumerate() {
            if x >= rect.x && x < rect.right() && y >= rect.y && y < rect.bottom() {
                return Some(HIT_TAB_BASE + idx);
            }
        }
        let (_, content) = Self::split_area(area, design);
        self.active_ref()
            .and_then(|child| child.hit(content, x, y, design))
    }

    fn click(&mut self, row: Option<usize>) -> Outcome {
        if let Some(idx) = row
            && idx >= HIT_TAB_BASE
            && let Some(&tab) = CaptureTab::ALL.get(idx - HIT_TAB_BASE)
        {
            self.switch_tab(tab);
            return Outcome::Consumed;
        }
        let outcome = self
            .active_mut()
            .map_or(Outcome::Continue, |child| child.click(row));
        self.sync_chrome();
        outcome
    }

    fn event(&mut self, event: &Event, design: &Design) -> Outcome {
        let outcome = self
            .active_mut()
            .map_or(Outcome::Continue, |child| child.event(event, design));
        self.sync_chrome();
        outcome
    }

    fn header(&self) -> Option<&Header> {
        Some(&self.header)
    }

    fn keybar(&self) -> Option<&[KeyHint]> {
        Some(&self.keybar)
    }

    fn needs_tick(&self) -> Option<Duration> {
        self.active_ref().and_then(|c| c.needs_tick())
    }

    fn desired_size(&self) -> Option<(u16, u16)> {
        self.active_ref()
            .and_then(Screen::desired_size)
            .or(Some(crate::command::Shape::Studio.px()))
    }

    fn tick(&mut self) -> Outcome {
        let outcome = self.active_mut().map_or(Outcome::Continue, |c| c.tick());
        self.sync_chrome();
        outcome
    }

    fn phase(&self) -> Option<&'static str> {
        Some(self.active.slug())
    }

    fn allows_help_key(&self) -> bool {
        self.active_ref().is_none_or(|c| c.allows_help_key())
    }

    fn help_session_keys(&self) -> &[(&'static str, &'static str)] {
        &[
            ("Alt+Ctrl+C", "open Capture"),
            ("Alt+Shift+S", "quick area screenshot"),
            ("Alt+Ctrl+R", "Capture \u{00b7} Record"),
            ("Alt+I", "Capture \u{00b7} Scan"),
        ]
    }
}

/// Parse `--tab <slug>` (or bare tab slug) from CLI args.
pub fn parse_tab_arg(args: &[String]) -> CaptureTab {
    args.windows(2)
        .find(|w| w[0] == "--tab")
        .and_then(|w| CaptureTab::parse(&w[1]))
        .or_else(|| {
            args.iter()
                .find(|a| !a.starts_with('-'))
                .and_then(|a| CaptureTab::parse(a))
        })
        .unwrap_or(CaptureTab::Shot)
}

/// `hayato capture [--tab shot|record|camera|scan|colour]` (R24).
pub fn menu(
    args: &[String],
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    design: &Design,
) -> Result<i32, crate::Failure> {
    let tab = parse_tab_arg(args);
    let mut screen = CaptureHubScreen::new(tab);
    let code = crate::run_screen(terminal, design, "Capture", &mut screen)?;
    if let Some(action) = screen.scan.chosen_action {
        let exe = std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "hayato".to_string());
        let child_args: &[&str] = match action {
            "scan:translate-clip" => &["menu", "translate"],
            _ => &["menu", "lens", "--detach"],
        };
        let _ = Command::new(&exe)
            .args(child_args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
    Ok(code)
}
