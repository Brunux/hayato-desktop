//! **Share hub** (`hayato share [--tab send|receive|phone|qr]`,
//! `hayato menu share`): one tabbed window unifying Send (`ShareScreen`),
//! Receive (`ShareScreen` in Receive preset), Phone (`ConnectScreen`), and
//! QR (`QrScreen`).
//!
//! Zero-daemon contract: network listeners (`ShareServer`, `PeerScanner`,
//! `ConnectServer`) are created lazily only when their tab becomes active and
//! torn down immediately on tab switch (unless `Phone` has an active transfer
//! or pairing approval in flight) and on window close.

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

use hayato_ui::widgets::{put, put_trunc};
use hayato_ui::{BodyCtx, Design, Header, KeyHint, Outcome, Screen, TextStyle};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

const HIT_TAB_BASE: usize = 90_000;

use super::connect::screen::ConnectRequest;
use super::connect::{ConnectScreen, pick_path_to_send};
use super::qr::QrScreen;
use super::share::screen::ShareScreen;
use super::share::server::default_downloads_dir;
use super::share::{SharePayload, SharePreset, ShareSource, parse_cli};
use crate::Failure;

/// The four tabs of the Share hub (R25).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareTab {
    Send,
    Receive,
    Phone,
    Qr,
}

impl ShareTab {
    pub const ALL: [ShareTab; 4] = [
        ShareTab::Send,
        ShareTab::Receive,
        ShareTab::Phone,
        ShareTab::Qr,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            ShareTab::Send => "send",
            ShareTab::Receive => "receive",
            ShareTab::Phone => "phone",
            ShareTab::Qr => "qr",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            ShareTab::Send => "Send",
            ShareTab::Receive => "Receive",
            ShareTab::Phone => "Phone",
            ShareTab::Qr => "QR",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "send" | "share" => Some(ShareTab::Send),
            "receive" | "drop" => Some(ShareTab::Receive),
            "phone" | "connect" => Some(ShareTab::Phone),
            "qr" | "qrcode" => Some(ShareTab::Qr),
            _ => None,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            ShareTab::Send => ShareTab::Receive,
            ShareTab::Receive => ShareTab::Phone,
            ShareTab::Phone => ShareTab::Qr,
            ShareTab::Qr => ShareTab::Send,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            ShareTab::Send => ShareTab::Qr,
            ShareTab::Receive => ShareTab::Send,
            ShareTab::Phone => ShareTab::Receive,
            ShareTab::Qr => ShareTab::Phone,
        }
    }

    pub const fn from_digit(n: u8) -> Option<Self> {
        match n {
            1 => Some(ShareTab::Send),
            2 => Some(ShareTab::Receive),
            3 => Some(ShareTab::Phone),
            4 => Some(ShareTab::Qr),
            _ => None,
        }
    }
}

/// Static headless row summary for `hayato share [--tab <slug>] --rows`.
pub fn rows(tab: ShareTab) -> Vec<&'static str> {
    match tab {
        ShareTab::Send => vec!["LAN QR", "Direct QR", "LocalSend", "Clipboard", "Notes"],
        ShareTab::Receive => vec!["Receive uploads over Wi-Fi", "Open Downloads"],
        ShareTab::Phone => vec!["Overview", "Transfer", "Remote", "Alerts"],
        ShareTab::Qr => vec!["Wi-Fi network QR", "Clipboard QR", "Type text QR"],
    }
}

/// Parse `--tab <slug>`, `--tab=<slug>`, or `--receive` from CLI arguments.
pub fn parse_tab_arg(args: &[String]) -> Option<ShareTab> {
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--tab" {
            if let Some(val) = args.get(i + 1) {
                return ShareTab::from_slug(val);
            }
        } else if let Some(val) = a.strip_prefix("--tab=") {
            return ShareTab::from_slug(val);
        } else if a == "--receive" {
            return Some(ShareTab::Receive);
        }
        i += 1;
    }
    None
}

/// Strip `--tab <slug>` / `--tab=<slug>` so remaining payload flags pass cleanly
/// to `share::parse_cli`.
fn strip_tab_args(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--tab" {
            i += 2;
            continue;
        }
        if a.starts_with("--tab=") || a == "--rows" {
            i += 1;
            continue;
        }
        out.push(args[i].clone());
        i += 1;
    }
    out
}

/// Tabbed Share hub (`hayato share [--tab send|receive|phone|qr]`).
pub struct ShareHubScreen {
    active: ShareTab,
    send_payload: SharePayload,
    send_preset: SharePreset,
    receive_dir: PathBuf,
    send: Option<ShareScreen>,
    receive: Option<ShareScreen>,
    phone: Option<ConnectScreen>,
    qr: Option<QrScreen>,
    for_test: bool,
    last_error: Option<String>,
    header: Header,
    keybar: Vec<KeyHint>,
    tab_hits: RefCell<Vec<(Rect, ShareTab)>>,
}

impl ShareHubScreen {
    pub fn new(
        initial: ShareTab,
        send_payload: SharePayload,
        send_preset: SharePreset,
        receive_dir: PathBuf,
    ) -> Self {
        let mut s = Self {
            active: initial,
            send_payload,
            send_preset,
            receive_dir,
            send: None,
            receive: None,
            phone: None,
            qr: None,
            for_test: false,
            last_error: None,
            header: Header::new("Hayato").subtitle("Share"),
            keybar: Vec::new(),
            tab_hits: RefCell::new(Vec::new()),
        };
        s.ensure_active();
        s.sync_chrome();
        s
    }

    #[doc(hidden)]
    pub fn for_test(initial: ShareTab) -> Self {
        let send_payload = SharePayload::Text {
            content: "https://hayato.dev".to_string(),
            label: Some("Sample link".to_string()),
            source: ShareSource::Clipboard,
        };
        let mut s = Self {
            active: initial,
            send_payload,
            send_preset: SharePreset::Sheet,
            receive_dir: PathBuf::from("/tmp/hayato-share-test"),
            send: None,
            receive: None,
            phone: None,
            qr: None,
            for_test: true,
            last_error: None,
            header: Header::new("Hayato").subtitle("Share"),
            keybar: Vec::new(),
            tab_hits: RefCell::new(Vec::new()),
        };
        s.ensure_active();
        s.sync_chrome();
        s
    }

    pub fn active_tab(&self) -> ShareTab {
        self.active
    }

    /// True if the backing child screen for `tab` is currently instantiated.
    /// Used by tests to verify zero-daemon lazy creation and teardown on switch.
    pub fn has_live_tab(&self, tab: ShareTab) -> bool {
        match tab {
            ShareTab::Send => self.send.is_some(),
            ShareTab::Receive => self.receive.is_some(),
            ShareTab::Phone => self.phone.is_some(),
            ShareTab::Qr => self.qr.is_some(),
        }
    }

    pub fn take_connect_request(&mut self) -> Option<ConnectRequest> {
        self.phone.as_mut().and_then(|p| p.pending_request.take())
    }

    pub fn send_path_to_phone(&mut self, path: PathBuf) {
        if let Some(p) = self.phone.as_mut() {
            p.send_path(path);
        }
    }

    pub fn set_phone_sync_folder(&mut self, dir: PathBuf) {
        if let Some(p) = self.phone.as_mut() {
            p.set_sync_folder(dir);
        }
    }

    fn teardown_inactive(&mut self) {
        if self.active != ShareTab::Send {
            self.send = None;
        }
        if self.active != ShareTab::Receive {
            self.receive = None;
        }
        if self.active != ShareTab::Phone
            && !self
                .phone
                .as_ref()
                .is_some_and(ConnectScreen::is_session_live)
        {
            self.phone = None;
        }
    }

    fn ensure_active(&mut self) {
        self.last_error = None;
        match self.active {
            ShareTab::Send => {
                if self.send.is_none() {
                    if self.for_test {
                        self.send = Some(ShareScreen::for_test(self.send_payload.clone()));
                    } else {
                        match ShareScreen::new(self.send_payload.clone(), self.send_preset) {
                            Ok(screen) => self.send = Some(screen),
                            Err(e) => self.last_error = Some(e),
                        }
                    }
                }
            }
            ShareTab::Receive => {
                if self.receive.is_none() {
                    let payload = SharePayload::Receive {
                        dest_dir: self.receive_dir.clone(),
                    };
                    if self.for_test {
                        self.receive = Some(ShareScreen::for_test(payload));
                    } else {
                        match ShareScreen::new(payload, SharePreset::Receive) {
                            Ok(screen) => self.receive = Some(screen),
                            Err(e) => self.last_error = Some(e),
                        }
                    }
                }
            }
            ShareTab::Phone => {
                if self.phone.is_none() {
                    if self.for_test {
                        self.phone = Some(ConnectScreen::for_test());
                    } else {
                        match ConnectScreen::new() {
                            Ok(screen) => self.phone = Some(screen),
                            Err(e) => self.last_error = Some(e),
                        }
                    }
                }
            }
            ShareTab::Qr => {
                if self.qr.is_none() {
                    self.qr = Some(QrScreen::new());
                }
            }
        }
    }

    fn active_ref(&self) -> Option<&dyn Screen> {
        match self.active {
            ShareTab::Send => self.send.as_ref().map(|s| s as &dyn Screen),
            ShareTab::Receive => self.receive.as_ref().map(|s| s as &dyn Screen),
            ShareTab::Phone => self.phone.as_ref().map(|s| s as &dyn Screen),
            ShareTab::Qr => self.qr.as_ref().map(|s| s as &dyn Screen),
        }
    }

    fn active_mut(&mut self) -> Option<&mut dyn Screen> {
        match self.active {
            ShareTab::Send => self.send.as_mut().map(|s| s as &mut dyn Screen),
            ShareTab::Receive => self.receive.as_mut().map(|s| s as &mut dyn Screen),
            ShareTab::Phone => self.phone.as_mut().map(|s| s as &mut dyn Screen),
            ShareTab::Qr => self.qr.as_mut().map(|s| s as &mut dyn Screen),
        }
    }

    fn switch_tab(&mut self, tab: ShareTab) {
        if self.active != tab {
            self.active = tab;
            self.teardown_inactive();
            self.ensure_active();
            self.sync_chrome();
        }
    }

    fn sync_chrome(&mut self) {
        let subtitle = format!("Share \u{00b7} {}", self.active.label());
        let raw_status = if self.last_error.is_some() {
            "unavailable".to_string()
        } else {
            self.active_ref()
                .and_then(|s| s.header())
                .and_then(|h| h.status.clone())
                .unwrap_or_else(|| "ready".to_string())
        };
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
        for tab in ShareTab::ALL {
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

impl Screen for ShareHubScreen {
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
            ("Alt+Ctrl+U", "open Share"),
            ("Ctrl+1..4", "switch Share tab"),
        ]
    }

    fn needs_tick(&self) -> Option<Duration> {
        let active = self.active_ref().and_then(Screen::needs_tick);
        let bg_phone = if self.active != ShareTab::Phone {
            self.phone.as_ref().and_then(Screen::needs_tick)
        } else {
            None
        };
        match (active, bg_phone) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    fn desired_size(&self) -> Option<(u16, u16)> {
        self.active_ref()
            .and_then(Screen::desired_size)
            .or(Some(crate::command::Shape::Wide.px()))
    }

    fn draw(&mut self, ctx: &mut BodyCtx) {
        let (strip, content) = Self::split_area(ctx.area, ctx.design);
        self.draw_tab_strip(ctx, strip);

        if let Some(err) = self.last_error.clone() {
            if content.height > 0 && content.width > 4 {
                put_trunc(
                    ctx.buf,
                    content.x.saturating_add(2),
                    content.y.saturating_add(1),
                    &err,
                    content.width.saturating_sub(4),
                    ctx.design.style(TextStyle::Danger),
                );
            }
            return;
        }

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
                    if let Some(tab) = ShareTab::from_digit((c as u8) - b'0') {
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
            && let Some(&tab) = ShareTab::ALL.get(idx - HIT_TAB_BASE)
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
        let mut outcome = self.active_mut().map_or(Outcome::Continue, Screen::tick);
        if self.active != ShareTab::Phone
            && let Some(phone) = self.phone.as_mut()
            && !matches!(phone.tick(), Outcome::Continue)
            && matches!(outcome, Outcome::Continue)
        {
            outcome = Outcome::Consumed;
        }
        self.sync_chrome();
        outcome
    }
}

/// Entrypoint for `hayato share [--tab send|receive|phone|qr]` (`hayato menu share`).
pub fn menu(
    args: &[String],
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    design: &Design,
) -> Result<i32, Failure> {
    let explicit_tab = parse_tab_arg(args);
    let rest = strip_tab_args(args);
    let (payload, preset) = parse_cli(&rest).map_err(|e| Failure::new("Share", e))?;

    let (initial, send_payload, send_preset, receive_dir) = match explicit_tab {
        Some(tab) => {
            let dir = match &payload {
                SharePayload::Receive { dest_dir } => dest_dir.clone(),
                _ => default_downloads_dir(),
            };
            (tab, payload, preset, dir)
        }
        None => match &payload {
            SharePayload::Receive { dest_dir } => {
                (ShareTab::Receive, payload.clone(), preset, dest_dir.clone())
            }
            _ => (ShareTab::Send, payload, preset, default_downloads_dir()),
        },
    };

    let mut screen = ShareHubScreen::new(initial, send_payload, send_preset, receive_dir);
    loop {
        let code = crate::run_screen(terminal, design, "Share", &mut screen)?;
        match screen.take_connect_request() {
            Some(ConnectRequest::PickFileToSend) => {
                if let Some(chosen) = pick_path_to_send(terminal, design, false)? {
                    screen.send_path_to_phone(chosen);
                }
            }
            Some(ConnectRequest::PickSyncFolder) => {
                if let Some(chosen) = pick_path_to_send(terminal, design, true)? {
                    screen.set_phone_sync_folder(chosen);
                }
            }
            None => return Ok(code),
        }
    }
}
