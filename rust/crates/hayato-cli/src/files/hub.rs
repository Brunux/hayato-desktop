//! **Files hub** (`hayato menu files [--tab browse|find|contents|places]`,
//! `hayato-files`): one tabbed window unifying Browse (`FilesScreen`),
//! Find (`FindScreen`), Contents (`GrepScreen`), and Places (`PlacesScreen`).

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

use hayato_ui::widgets::put;
use hayato_ui::{BodyCtx, Design, Glyph, Header, KeyHint, Outcome, Screen, TextStyle};
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

use super::Chosen;
use super::browse::{FilesScreen, Mode, Setup, fd_program};
use super::find::FindScreen;
use super::grep::GrepScreen;
use super::open::on_path;
use super::preview::Previewer;
use crate::system::places::{PlaceEntry, PlacesScreen, collect_places};

const HIT_TAB_BASE: usize = 91_000;

/// The four tabs of the Files hub (R26).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilesTab {
    Browse,
    Find,
    Contents,
    Places,
}

impl FilesTab {
    pub const ALL: [FilesTab; 4] = [
        FilesTab::Browse,
        FilesTab::Find,
        FilesTab::Contents,
        FilesTab::Places,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            FilesTab::Browse => "browse",
            FilesTab::Find => "find",
            FilesTab::Contents => "contents",
            FilesTab::Places => "places",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            FilesTab::Browse => "Browse",
            FilesTab::Find => "Find",
            FilesTab::Contents => "Contents",
            FilesTab::Places => "Places",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "browse" | "files" => Some(FilesTab::Browse),
            "find" => Some(FilesTab::Find),
            "contents" | "grep" => Some(FilesTab::Contents),
            "places" | "drives" | "eject" => Some(FilesTab::Places),
            _ => None,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            FilesTab::Browse => FilesTab::Find,
            FilesTab::Find => FilesTab::Contents,
            FilesTab::Contents => FilesTab::Places,
            FilesTab::Places => FilesTab::Browse,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            FilesTab::Browse => FilesTab::Places,
            FilesTab::Find => FilesTab::Browse,
            FilesTab::Contents => FilesTab::Find,
            FilesTab::Places => FilesTab::Contents,
        }
    }

    pub const fn from_digit(n: u8) -> Option<Self> {
        match n {
            1 => Some(FilesTab::Browse),
            2 => Some(FilesTab::Find),
            3 => Some(FilesTab::Contents),
            4 => Some(FilesTab::Places),
            _ => None,
        }
    }
}

/// Static headless row summary for `hayato menu files [--tab <slug>] --rows`.
pub fn rows(tab: FilesTab) -> Vec<&'static str> {
    match tab {
        FilesTab::Browse => vec!["Browse folder", "File actions", "Open in Filer"],
        FilesTab::Find => vec!["Find files by name (fd)", "Preview & open"],
        FilesTab::Contents => vec!["Search inside files (rg)", "Jump to match"],
        FilesTab::Places => vec!["Home & XDG folders", "Mounted drives", "Eject", "Format"],
    }
}

/// Parse `--tab <slug>` or `--tab=<slug>` from CLI arguments.
pub fn parse_tab_arg(args: &[String]) -> Option<FilesTab> {
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--tab" {
            if let Some(val) = args.get(i + 1) {
                return FilesTab::from_slug(val);
            }
        } else if let Some(val) = a.strip_prefix("--tab=") {
            return FilesTab::from_slug(val);
        }
        i += 1;
    }
    None
}

/// Tabbed Files hub (`hayato menu files [--tab browse|find|contents|places]`).
pub struct FilesHubScreen {
    active: FilesTab,
    browse_setup: Setup,
    find_root: PathBuf,
    grep_query: Option<String>,
    home: PathBuf,
    path_var: String,
    browse: Option<FilesScreen>,
    find: Option<FindScreen>,
    contents: Option<GrepScreen>,
    places: Option<PlacesScreen>,
    places_banner: Option<String>,
    for_test: bool,
    header: Header,
    keybar: Vec<KeyHint>,
    tab_hits: RefCell<Vec<(Rect, FilesTab)>>,
}

impl FilesHubScreen {
    pub fn new(
        initial: FilesTab,
        browse_setup: Setup,
        find_root: PathBuf,
        grep_query: Option<String>,
        home: PathBuf,
        path_var: String,
    ) -> Self {
        let mut s = Self {
            active: initial,
            browse_setup,
            find_root,
            grep_query,
            home,
            path_var,
            browse: None,
            find: None,
            contents: None,
            places: None,
            places_banner: None,
            for_test: false,
            header: Header::new("Hayato").subtitle("Files"),
            keybar: Vec::new(),
            tab_hits: RefCell::new(Vec::new()),
        };
        s.ensure_active();
        s.sync_chrome();
        s
    }

    #[doc(hidden)]
    pub fn for_test(initial: FilesTab, dir: PathBuf) -> Self {
        let setup = Setup {
            dir: dir.clone(),
            mode: Mode::Browse,
            hidden: false,
            home: dir.clone(),
            memory: dir.join(".files-last"),
            path_var: String::new(),
        };
        let mut s = Self {
            active: initial,
            browse_setup: setup,
            find_root: dir.clone(),
            grep_query: None,
            home: dir,
            path_var: String::new(),
            browse: None,
            find: None,
            contents: None,
            places: None,
            places_banner: None,
            for_test: true,
            header: Header::new("Hayato").subtitle("Files"),
            keybar: Vec::new(),
            tab_hits: RefCell::new(Vec::new()),
        };
        s.ensure_active();
        s.sync_chrome();
        s
    }

    pub fn active_tab(&self) -> FilesTab {
        self.active
    }

    pub fn take_chosen(&mut self) -> Option<Chosen> {
        match self.active {
            FilesTab::Browse => self.browse.as_mut().and_then(|s| s.chosen.take()),
            FilesTab::Find => self.find.as_mut().and_then(|s| s.chosen.take()),
            FilesTab::Contents => self.contents.as_mut().and_then(|s| s.chosen.take()),
            FilesTab::Places => None,
        }
    }

    pub fn take_place_choice(&mut self) -> Option<String> {
        if self.active == FilesTab::Places {
            self.places.as_mut().and_then(|s| s.chosen.take())
        } else {
            None
        }
    }

    pub fn open_dir_in_browse(&mut self, dir: PathBuf) {
        self.browse_setup.dir = dir;
        self.browse = None;
        self.active = FilesTab::Browse;
        self.ensure_active();
        self.sync_chrome();
    }

    pub fn refresh_places(&mut self, banner: Option<String>) {
        self.places_banner = banner;
        self.places = None;
        self.active = FilesTab::Places;
        self.ensure_active();
        self.sync_chrome();
    }

    fn teardown_walkers(&mut self) {
        if self.active != FilesTab::Find {
            self.find = None;
        }
        if self.active != FilesTab::Contents {
            self.contents = None;
        }
    }

    fn ensure_active(&mut self) {
        match self.active {
            FilesTab::Browse => {
                if self.browse.is_none() {
                    let previewer = (!self.for_test).then(|| Previewer::for_session(&self.home));
                    self.browse = Some(FilesScreen::new(self.browse_setup.clone(), previewer));
                }
            }
            FilesTab::Find => {
                if self.find.is_none() {
                    let fd = (!self.for_test)
                        .then(|| fd_program(&self.path_var))
                        .flatten();
                    let previewer = (!self.for_test).then(|| Previewer::for_session(&self.home));
                    self.find = Some(FindScreen::new(
                        self.find_root.clone(),
                        self.home.clone(),
                        fd,
                        previewer,
                    ));
                }
            }
            FilesTab::Contents => {
                if self.contents.is_none() {
                    let rg =
                        (!self.for_test && on_path(&self.path_var, "rg")).then(|| "rg".to_string());
                    self.contents = Some(GrepScreen::new(
                        self.home.clone(),
                        self.home.clone(),
                        rg,
                        self.grep_query.clone(),
                    ));
                }
            }
            FilesTab::Places => {
                if self.places.is_none() {
                    let places = if self.for_test {
                        vec![
                            PlaceEntry {
                                key: format!("open:{}", self.home.display()),
                                label: "Home".to_string(),
                                target: "~".to_string(),
                                glyph: Glyph::Folder,
                            },
                            PlaceEntry {
                                key: "action:eject".to_string(),
                                label: "Eject Drive".to_string(),
                                target: "Safely unmount removable media".to_string(),
                                glyph: Glyph::Disk,
                            },
                            PlaceEntry {
                                key: "action:format".to_string(),
                                label: "Format Drive".to_string(),
                                target: "Erase and format USB / SD storage".to_string(),
                                glyph: Glyph::Disk,
                            },
                        ]
                    } else {
                        collect_places()
                    };
                    self.places = Some(PlacesScreen::new(places, self.places_banner.take()));
                }
            }
        }
    }

    fn active_ref(&self) -> Option<&dyn Screen> {
        match self.active {
            FilesTab::Browse => self.browse.as_ref().map(|s| s as &dyn Screen),
            FilesTab::Find => self.find.as_ref().map(|s| s as &dyn Screen),
            FilesTab::Contents => self.contents.as_ref().map(|s| s as &dyn Screen),
            FilesTab::Places => self.places.as_ref().map(|s| s as &dyn Screen),
        }
    }

    fn active_mut(&mut self) -> Option<&mut dyn Screen> {
        match self.active {
            FilesTab::Browse => self.browse.as_mut().map(|s| s as &mut dyn Screen),
            FilesTab::Find => self.find.as_mut().map(|s| s as &mut dyn Screen),
            FilesTab::Contents => self.contents.as_mut().map(|s| s as &mut dyn Screen),
            FilesTab::Places => self.places.as_mut().map(|s| s as &mut dyn Screen),
        }
    }

    fn switch_tab(&mut self, tab: FilesTab) {
        if self.active != tab {
            self.active = tab;
            self.teardown_walkers();
            self.ensure_active();
            self.sync_chrome();
        }
    }

    fn sync_chrome(&mut self) {
        let subtitle = format!("Files \u{00b7} {}", self.active.label());
        let raw_status = self
            .active_ref()
            .and_then(|s| s.header())
            .and_then(|h| h.status.clone())
            .unwrap_or_else(|| "ready".to_string());
        let status = if raw_status.chars().count() > 40 {
            let mut s: String = raw_status.chars().take(39).collect();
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
        for tab in FilesTab::ALL {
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
                Rect {
                    x,
                    y,
                    width: end_x
                        .saturating_sub(x)
                        .max(w.min(strip.right().saturating_sub(x))),
                    height: strip.height,
                },
                tab,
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

impl Screen for FilesHubScreen {
    fn header(&self) -> Option<&Header> {
        Some(&self.header)
    }

    fn keybar(&self) -> Option<&[KeyHint]> {
        Some(&self.keybar)
    }

    fn phase(&self) -> Option<&'static str> {
        Some(self.active.slug())
    }

    fn allows_help_key(&self) -> bool {
        self.active_ref().is_none_or(Screen::allows_help_key)
    }

    fn help_session_keys(&self) -> &[(&'static str, &'static str)] {
        &[
            ("Alt+Ctrl+F", "open Files"),
            ("Alt+Shift+F", "open Filer (GTK4)"),
            ("Alt+Ctrl+G", "Files \u{00b7} Find"),
        ]
    }

    fn needs_tick(&self) -> Option<Duration> {
        self.active_ref().and_then(Screen::needs_tick)
    }

    fn desired_size(&self) -> Option<(u16, u16)> {
        self.active_ref()
            .and_then(Screen::desired_size)
            .or(Some(crate::command::Shape::Studio.px()))
    }

    fn draw(&mut self, ctx: &mut BodyCtx) {
        let (strip, content) = Self::split_area(ctx.area, ctx.design);
        self.draw_tab_strip(ctx, strip);
        self.ensure_active();
        if let Some(child) = self.active_mut() {
            let mut child_ctx = BodyCtx {
                buf: ctx.buf,
                area: content,
                design: ctx.design,
            };
            child.draw(&mut child_ctx);
        }
    }

    fn key(&mut self, key: KeyEvent, design: &Design) -> Outcome {
        if key.kind != KeyEventKind::Press {
            return Outcome::Continue;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char(c @ '1'..='4') => {
                    if let Some(tab) = FilesTab::from_digit((c as u8) - b'0') {
                        self.switch_tab(tab);
                        return Outcome::Consumed;
                    }
                }
                KeyCode::PageDown => {
                    self.switch_tab(self.active.next());
                    return Outcome::Consumed;
                }
                KeyCode::PageUp => {
                    self.switch_tab(self.active.prev());
                    return Outcome::Consumed;
                }
                KeyCode::Tab => {
                    let next = if key.modifiers.contains(KeyModifiers::SHIFT) {
                        self.active.prev()
                    } else {
                        self.active.next()
                    };
                    self.switch_tab(next);
                    return Outcome::Consumed;
                }
                KeyCode::BackTab => {
                    self.switch_tab(self.active.prev());
                    return Outcome::Consumed;
                }
                _ => {}
            }
        }
        if key.code == KeyCode::F(23) {
            self.switch_tab(self.active.next());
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
        for (idx, (rect, _)) in self.tab_hits.borrow().iter().enumerate() {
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
            && let Some(&tab) = FilesTab::ALL.get(idx - HIT_TAB_BASE)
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

    fn tick(&mut self) -> Outcome {
        let outcome = self.active_mut().map_or(Outcome::Continue, Screen::tick);
        self.sync_chrome();
        outcome
    }
}
