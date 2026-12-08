//! Help hub (`hayato menu help [--tab manual|keys|tour|about]`, R23).
//!
//! Unifies `Manual` (`LearnScreen`), `Keys` (`KeysScreen`), `Tour`
//! (`WelcomeScreen`), and `About` (`AboutScreen`) behind a single clickable
//! tab strip (`Ctrl+1..4`, `Ctrl+PgDn`/`Ctrl+PgUp`, `F23`). Child screens are
//! lazily initialized on first visit so opening `Help · Keys` never parses the
//! manual or probes About until switched.

use std::cell::RefCell;
use std::time::Duration;

use hayato_ui::widgets::put;
use hayato_ui::{BodyCtx, Design, Header, KeyHint, Outcome, Screen, TextStyle};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

use super::about::AboutScreen;
use super::keys::KeysScreen;
use super::learn::LearnScreen;
use super::welcome::WelcomeScreen;

const HIT_TAB_BASE: usize = 30_000;

/// Active tab of the Help hub.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelpTab {
    Manual,
    Keys,
    Tour,
    About,
}

impl HelpTab {
    pub const ALL: [Self; 4] = [Self::Manual, Self::Keys, Self::Tour, Self::About];

    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => "Manual",
            Self::Keys => "Keys",
            Self::Tour => "Tour",
            Self::About => "About",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Keys => "keys",
            Self::Tour => "tour",
            Self::About => "about",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_lowercase().as_str() {
            "manual" | "learn" => Some(Self::Manual),
            "keys" | "keybindings" => Some(Self::Keys),
            "tour" | "welcome" | "briefing" => Some(Self::Tour),
            "about" => Some(Self::About),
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

pub struct HelpScreen {
    active: HelpTab,
    design: Design,
    manual: Option<LearnScreen>,
    keys: Option<KeysScreen>,
    tour: Option<WelcomeScreen>,
    about: Option<AboutScreen>,
    tab_hits: RefCell<Vec<(HelpTab, Rect)>>,
    header: Header,
    keybar: Vec<KeyHint>,
}

impl HelpScreen {
    pub fn new(initial: HelpTab, design: Design) -> Self {
        let mut screen = Self {
            active: initial,
            design,
            manual: None,
            keys: None,
            tour: None,
            about: None,
            tab_hits: RefCell::new(Vec::new()),
            header: Header::new("Hayato"),
            keybar: Vec::new(),
        };
        screen.ensure_active();
        screen.sync_chrome();
        screen
    }

    pub fn active_tab(&self) -> HelpTab {
        self.active
    }

    fn ensure_active(&mut self) {
        match self.active {
            HelpTab::Manual => {
                if self.manual.is_none() {
                    self.manual = Some(LearnScreen::new());
                }
            }
            HelpTab::Keys => {
                if self.keys.is_none() {
                    self.keys = Some(KeysScreen::new());
                }
            }
            HelpTab::Tour => {
                if self.tour.is_none() {
                    self.tour = Some(WelcomeScreen::new_embedded(&self.design));
                }
            }
            HelpTab::About => {
                if self.about.is_none() {
                    self.about = Some(AboutScreen::new());
                }
            }
        }
    }

    fn active_ref(&self) -> Option<&dyn Screen> {
        match self.active {
            HelpTab::Manual => self.manual.as_ref().map(|s| s as &dyn Screen),
            HelpTab::Keys => self.keys.as_ref().map(|s| s as &dyn Screen),
            HelpTab::Tour => self.tour.as_ref().map(|s| s as &dyn Screen),
            HelpTab::About => self.about.as_ref().map(|s| s as &dyn Screen),
        }
    }

    fn active_mut(&mut self) -> Option<&mut dyn Screen> {
        match self.active {
            HelpTab::Manual => self.manual.as_mut().map(|s| s as &mut dyn Screen),
            HelpTab::Keys => self.keys.as_mut().map(|s| s as &mut dyn Screen),
            HelpTab::Tour => self.tour.as_mut().map(|s| s as &mut dyn Screen),
            HelpTab::About => self.about.as_mut().map(|s| s as &mut dyn Screen),
        }
    }

    fn switch_tab(&mut self, tab: HelpTab) {
        if self.active != tab {
            self.active = tab;
            self.ensure_active();
            self.sync_chrome();
        }
    }

    fn sync_chrome(&mut self) {
        let subtitle = format!("Help \u{00b7} {}", self.active.label());
        let status = self
            .active_ref()
            .and_then(|s| s.header())
            .and_then(|h| h.status.clone());
        let mut header = Header::new("Hayato").subtitle(subtitle);
        if let Some(st) = status {
            header = header.status(st);
        }
        self.header = header;

        let mut hints: Vec<KeyHint> = self
            .active_ref()
            .and_then(|s| s.keybar())
            .map(|slice| slice.to_vec())
            .unwrap_or_default();
        // Insert hub-tab & help hints just before the trailing `Esc` hint (inv. 9).
        let esc = hints
            .last()
            .is_some_and(|h| h.key == "Esc")
            .then(|| hints.pop().unwrap());
        if !hints.iter().any(|h| h.key == "^1-4") {
            hints.push(KeyHint::new("^1-4", "tab"));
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

    fn strip_height(design: &Design) -> u16 {
        design.row_stride().max(1)
    }

    fn split_area(area: Rect, design: &Design) -> (Rect, Rect) {
        let strip_h = Self::strip_height(design).min(area.height);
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
        for tab in HelpTab::ALL {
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
        let hint = "^1 \u{2026} ^4";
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

impl Screen for HelpScreen {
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
                KeyCode::Char('1') => Some(HelpTab::Manual),
                KeyCode::Char('2') => Some(HelpTab::Keys),
                KeyCode::Char('3') => Some(HelpTab::Tour),
                KeyCode::Char('4') => Some(HelpTab::About),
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
        {
            if let Some(&tab) = HelpTab::ALL.get(idx - HIT_TAB_BASE) {
                self.switch_tab(tab);
                return Outcome::Consumed;
            }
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
        // A tab without a preference keeps the hub's spawn size; a temporary
        // child phase (About's detail view) may still ask for its own.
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
        // Defer to child: Learn/Keys disable `?` while typing in their filter.
        self.active_ref().is_none_or(|c| c.allows_help_key())
    }

    fn help_session_keys(&self) -> &[(&'static str, &'static str)] {
        &[
            ("Alt+/", "Help \u{00b7} Keys"),
            ("Alt+Shift+/", "Help \u{00b7} Manual"),
            ("Alt+Space", "Hayato Menu"),
        ]
    }
}

/// `hayato menu help [--tab manual|keys|tour|about]` (R23).
pub fn menu(
    args: &[String],
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    design: &Design,
) -> Result<i32, crate::Failure> {
    let tab = args
        .windows(2)
        .find(|w| w[0] == "--tab")
        .and_then(|w| HelpTab::parse(&w[1]))
        .or_else(|| args.first().and_then(|a| HelpTab::parse(a)))
        .unwrap_or(HelpTab::Manual);
    menu_tab(tab, terminal, design)
}

/// Open the Help hub directly on `tab`.
pub fn menu_tab(
    tab: HelpTab,
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    design: &Design,
) -> Result<i32, crate::Failure> {
    let mut screen = HelpScreen::new(tab, design.clone());
    let code = crate::run_screen(terminal, design, "Help", &mut screen)?;
    if let Some(action) = screen.tour.as_ref().and_then(|t| t.pending_launch) {
        match action {
            crate::system::welcome::LaunchAction::Learn => {
                return menu_tab(HelpTab::Manual, terminal, design);
            }
            crate::system::welcome::LaunchAction::Theme => {
                return crate::system::theme_picker::menu(terminal, design);
            }
            crate::system::welcome::LaunchAction::Settings => {
                return crate::system::settings::menu(terminal, design);
            }
            crate::system::welcome::LaunchAction::EnterDesktop => {}
        }
    }
    Ok(code)
}
