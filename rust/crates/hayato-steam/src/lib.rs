//! Steam downloader (`hayato menu steam`): a Studio screen that resolves a
//! Steam app through PICS, lets the person pick Linux/Windows/macOS depots,
//! downloads them into `~/Downloads/steam/<app-id>` with `steamroom`, and signs
//! in with a QR code (or uses Steam anonymously for free apps).
//!
//! One screen, mutually exclusive phases: Compose, Resolving, Confirm, LoginQr,
//! Downloading and Error. Workers run on their own thread with a current-thread
//! Tokio runtime and report over a channel; the UI polls in `tick()`.

pub mod parse;
pub mod store;
pub mod worker;

use std::process::{Command, Stdio};
use std::time::Duration;

use hayato_ui::widgets::{put, put_trunc};
use hayato_ui::{
    BodyCtx, ColorRole, Design, Glyph, Header, Input, InputAction, KeyHint, Outcome, QrCode,
    Screen, TextStyle, draw_card, draw_progress,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use self::parse::{LibraryEntry, Platform, human_bytes};
use self::worker::{DownloadProgress, DownloadSummary, JobHandle, Resolution, Stage, UiEvent};

enum Phase {
    Compose,
    Resolving { app_id: u32 },
    Confirm,
    LoginQr { url: Option<String> },
    Downloading,
    Error { stage: Stage, message: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PhaseKind {
    Compose,
    Resolving,
    Confirm,
    LoginQr,
    Downloading,
    Error,
}

impl Phase {
    fn kind(&self) -> PhaseKind {
        match self {
            Phase::Compose => PhaseKind::Compose,
            Phase::Resolving { .. } => PhaseKind::Resolving,
            Phase::Confirm => PhaseKind::Confirm,
            Phase::LoginQr { .. } => PhaseKind::LoginQr,
            Phase::Downloading => PhaseKind::Downloading,
            Phase::Error { .. } => PhaseKind::Error,
        }
    }
}

/// The Steam downloader screen.
pub struct SteamScreen {
    input: Input,
    platform: Platform,
    library: Vec<LibraryEntry>,
    library_cursor: usize,
    phase: Phase,
    job: Option<JobHandle>,
    resolution: Option<Resolution>,
    progress: Option<DownloadProgress>,
    summary: Option<DownloadSummary>,
    account: Option<String>,
    status_note: Option<String>,
    qr: Option<QrCode>,
    qr_note: Option<String>,
    header: Header,
    keybar: Vec<KeyHint>,
    hits: std::cell::RefCell<Vec<(Rect, usize)>>,
}

impl Default for SteamScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl SteamScreen {
    pub fn new() -> Self {
        let (account, account_error) = match store::default_path() {
            Some(path) => match store::load_from(&path) {
                Ok(Some(acc)) => (Some(acc.account), None),
                Ok(None) => (None, None),
                Err(err) => (None, Some(err)),
            },
            None => (None, None),
        };
        let library = scan_library();
        let header = Header::new("Hayato")
            .subtitle("Steam")
            .status(format!("{} games in ~/Downloads/steam", library.len()));
        let mut screen = Self {
            input: Input::new(),
            platform: Platform::Linux,
            library,
            library_cursor: 0,
            phase: Phase::Compose,
            job: None,
            resolution: None,
            progress: None,
            summary: None,
            account,
            status_note: account_error,
            qr: None,
            qr_note: None,
            header,
            keybar: Vec::new(),
            hits: std::cell::RefCell::new(Vec::with_capacity(16)),
        };
        screen.refresh_chrome();
        screen
    }

    fn reload_library(&mut self) {
        self.library = scan_library();
        if self.library_cursor >= self.library.len() {
            self.library_cursor = self.library.len().saturating_sub(1);
        }
    }

    fn refresh_chrome(&mut self) {
        self.header.status = Some(match &self.phase {
            Phase::Compose => {
                if self.library.is_empty() {
                    "no games yet · ~/Downloads/steam".to_string()
                } else {
                    format!("{} games in ~/Downloads/steam", self.library.len())
                }
            }
            Phase::Resolving { app_id } => format!("checking app {app_id}"),
            Phase::Confirm => "ready to download".to_string(),
            Phase::LoginQr { url } => {
                if url.is_some() {
                    "scan the QR code with Steam".to_string()
                } else {
                    "asking Steam for a QR code…".to_string()
                }
            }
            Phase::Downloading => self
                .progress
                .as_ref()
                .map(|progress| format!("{}%", percent(progress)))
                .unwrap_or_else(|| "starting download".to_string()),
            Phase::Error { .. } => "error".to_string(),
        });
        self.keybar = match &self.phase {
            Phase::Compose => vec![
                KeyHint::new("Enter", "look up"),
                KeyHint::new("Tab", "platform"),
                KeyHint::new("^L", "QR sign-in"),
                KeyHint::new("^R", "reload"),
                KeyHint::new("^O", "open folder"),
                KeyHint::new("Esc", "close"),
            ],
            Phase::Resolving { .. } => vec![KeyHint::new("Esc", "cancel")],
            Phase::Confirm => vec![
                KeyHint::new("Enter", "download"),
                KeyHint::new("Tab", "platform"),
                KeyHint::new("^L", "QR sign-in"),
                KeyHint::new("Esc", "back"),
            ],
            Phase::LoginQr { .. } => vec![
                KeyHint::new("^Y", "copy link"),
                KeyHint::new("Esc", "cancel"),
            ],
            Phase::Downloading => vec![KeyHint::new("Esc", "cancel"), KeyHint::new("^N", "new")],
            Phase::Error { .. } => vec![
                KeyHint::new("Enter", "back"),
                KeyHint::new("^L", "QR sign-in"),
                KeyHint::new("^N", "new"),
            ],
        };
    }

    fn fail(&mut self, stage: Stage, message: impl Into<String>) {
        self.job = None;
        self.phase = Phase::Error {
            stage,
            message: message.into(),
        };
        self.refresh_chrome();
    }

    fn start_resolve(&mut self, app_id: u32) {
        let token_path = store::default_path();
        let job = worker::spawn_resolve(app_id, self.platform, token_path);
        self.job = Some(job);
        self.phase = Phase::Resolving { app_id };
        self.resolution = None;
        self.progress = None;
        self.summary = None;
        self.status_note = None;
        self.qr = None;
        self.qr_note = None;
        self.refresh_chrome();
    }

    fn start_qr(&mut self) {
        let Some(token_path) = store::default_path() else {
            self.fail(
                Stage::Internal,
                "Could not find Hayato's state directory for the Steam sign-in",
            );
            return;
        };
        let job = worker::spawn_qr(token_path);
        self.job = Some(job);
        self.phase = Phase::LoginQr { url: None };
        self.qr = None;
        self.qr_note = None;
        self.refresh_chrome();
    }

    fn start_download(&mut self) {
        let Some(resolution) = self.resolution.clone() else {
            self.fail(
                Stage::Download,
                "Nothing to download — look up the app again",
            );
            return;
        };
        let destination = parse::app_dir(&parse::home_dir(), resolution.app_id);
        let token_path = store::default_path();
        let initial = DownloadProgress {
            downloaded: 0,
            total: resolution.total_size.max(1),
            files_done: 0,
            files_total: 0,
            depot_index: 0,
            depot_count: resolution.depots.len(),
            current_file: String::new(),
            status: format!("Preparing {} depots", resolution.depots.len()),
        };
        let job = worker::spawn_download(resolution, destination, token_path);
        self.job = Some(job);
        self.phase = Phase::Downloading;
        self.progress = Some(initial);
        self.summary = None;
        self.status_note = None;
        self.refresh_chrome();
    }

    fn cancel_job(&mut self) {
        if let Some(job) = self.job.take() {
            job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn back_to_compose(&mut self, note: Option<&str>) {
        self.cancel_job();
        self.phase = Phase::Compose;
        self.qr = None;
        self.qr_note = None;
        self.progress = None;
        if let Some(note) = note {
            self.status_note = Some(note.to_string());
        }
        self.reload_library();
        self.refresh_chrome();
    }

    fn apply_event(&mut self, event: UiEvent) -> bool {
        match event {
            UiEvent::QrReady { url } => {
                self.qr = QrCode::encode(&url);
                self.phase = Phase::LoginQr { url: Some(url) };
                true
            }
            UiEvent::LoginDone { account } => {
                self.job = None;
                self.account = Some(account.clone());
                self.phase = Phase::Compose;
                self.qr = None;
                self.qr_note = None;
                self.status_note = Some(format!("Signed in to Steam as {account}"));
                self.reload_library();
                true
            }
            UiEvent::Resolved(resolution) => {
                self.job = None;
                self.resolution = Some(*resolution);
                self.phase = Phase::Confirm;
                true
            }
            UiEvent::DownloadStatus(status) => {
                if let Some(progress) = &mut self.progress {
                    progress.status = status;
                }
                true
            }
            UiEvent::DownloadProgress(progress) => {
                self.progress = Some(progress);
                true
            }
            UiEvent::DownloadDone(summary) => {
                self.job = None;
                self.progress = None;
                let name = self
                    .resolution
                    .as_ref()
                    .map(|resolution| resolution.name.clone())
                    .unwrap_or_else(|| "Steam app".to_string());
                let note = if summary.bytes_downloaded == 0 && summary.files_skipped > 0 {
                    format!(
                        "{name} is already up to date in {}",
                        summary.destination.display()
                    )
                } else {
                    format!(
                        "Saved {name}: {} files ({}) in {}",
                        summary.files_completed,
                        human_bytes(summary.bytes_downloaded),
                        summary.destination.display()
                    )
                };
                self.summary = Some(summary);
                self.phase = Phase::Compose;
                self.status_note = Some(note);
                self.reload_library();
                true
            }
            UiEvent::Failed { stage, message } => {
                self.job = None;
                self.progress = None;
                self.phase = Phase::Error { stage, message };
                self.reload_library();
                true
            }
            UiEvent::Cancelled => {
                self.job = None;
                self.progress = None;
                self.phase = Phase::Compose;
                self.qr = None;
                self.qr_note = None;
                self.status_note =
                    Some("Cancelled — partial files stay in ~/Downloads/steam".to_string());
                self.reload_library();
                true
            }
        }
    }

    fn copy_qr_link(&mut self) {
        let url = match &self.phase {
            Phase::LoginQr { url: Some(url) } => url.clone(),
            _ => return,
        };
        if !hayato_ui::launch::have_cmd("wl-copy") {
            self.qr_note = Some("wl-copy is not available — copy the link by hand".into());
            return;
        }
        match Command::new("wl-copy")
            .arg(&url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
        {
            Ok(status) if status.success() => {
                self.qr_note = Some("Sign-in link copied to the clipboard".into());
            }
            _ => {
                self.qr_note = Some("Could not copy the sign-in link".into());
            }
        }
    }

    fn open_folder(&mut self) {
        let dir = self
            .library
            .get(self.library_cursor)
            .map(|entry| entry.dir.clone())
            .unwrap_or_else(|| parse::library_dir(&parse::home_dir()));
        let dir_text = dir.to_string_lossy().into_owned();
        let hayato_bin = hayato_ui::launch::sibling_or_path("hayato");
        let hayato_str = hayato_bin.to_string_lossy();
        match hayato_ui::launch::spawn_detached_argv(&hayato_str, &["menu", "files", &dir_text]) {
            Ok(()) => self.status_note = Some(format!("Opened {}", dir.display())),
            Err(err) => {
                self.status_note = Some(format!("Could not open {}: {err}", dir.display()));
            }
        }
    }

    fn move_library(&mut self, down: bool) {
        if self.library.is_empty() {
            return;
        }
        if down {
            if self.library_cursor + 1 < self.library.len() {
                self.library_cursor += 1;
            }
        } else {
            self.library_cursor = self.library_cursor.saturating_sub(1);
        }
    }
}

fn scan_library() -> Vec<LibraryEntry> {
    parse::scan_library(&parse::library_dir(&parse::home_dir()))
}

fn percent(progress: &DownloadProgress) -> u16 {
    if progress.total == 0 {
        return 0;
    }
    let value = (progress.downloaded as f64 / progress.total as f64 * 100.0).round();
    value.clamp(0.0, 100.0) as u16
}

fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let width = width.max(8);
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            if line.is_empty() {
                line.push_str(word);
            } else if line.chars().count() + 1 + word.chars().count() <= width {
                line.push(' ');
                line.push_str(word);
            } else {
                lines.push(std::mem::take(&mut line));
                line.push_str(word);
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

impl Screen for SteamScreen {
    fn allows_help_key(&self) -> bool {
        !matches!(self.phase, Phase::Compose)
    }

    fn needs_tick(&self) -> Option<Duration> {
        match &self.phase {
            Phase::Resolving { .. } | Phase::LoginQr { .. } | Phase::Downloading => {
                Some(Duration::from_millis(100))
            }
            _ => None,
        }
    }

    fn tick(&mut self) -> Outcome {
        if let Some(job) = &self.job {
            let mut events = Vec::new();
            let mut disconnected = false;
            loop {
                match job.rx.try_recv() {
                    Ok(event) => events.push(event),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
            for event in events {
                self.apply_event(event);
            }
            if disconnected
                && self.job.is_some()
                && matches!(
                    self.phase,
                    Phase::Resolving { .. } | Phase::LoginQr { .. } | Phase::Downloading
                )
            {
                let stage = match &self.phase {
                    Phase::Resolving { .. } => Stage::Resolve,
                    Phase::LoginQr { .. } => Stage::LoginQr,
                    Phase::Downloading => Stage::Download,
                    _ => Stage::Internal,
                };
                self.fail(stage, "The Steam worker stopped before it finished");
            }
            self.refresh_chrome();
        }
        Outcome::Continue
    }

    fn draw(&mut self, ctx: &mut BodyCtx) {
        self.hits.borrow_mut().clear();
        self.header.status = Some(match &self.phase {
            Phase::Compose => {
                if self.library.is_empty() {
                    "no games yet · ~/Downloads/steam".to_string()
                } else {
                    format!("{} games in ~/Downloads/steam", self.library.len())
                }
            }
            Phase::Resolving { app_id } => format!("checking app {app_id}"),
            Phase::Confirm => "ready to download".to_string(),
            Phase::LoginQr { url } => {
                if url.is_some() {
                    "scan with Steam".to_string()
                } else {
                    "asking Steam for a QR code…".to_string()
                }
            }
            Phase::Downloading => self
                .progress
                .as_ref()
                .map(|progress| format!("{}%", percent(progress)))
                .unwrap_or_else(|| "starting download".to_string()),
            Phase::Error { .. } => "error".to_string(),
        });
        match &self.phase {
            Phase::Compose => self.draw_compose(ctx),
            Phase::Resolving { app_id } => {
                let app_id = *app_id;
                self.draw_resolving(ctx, app_id);
            }
            Phase::Confirm => self.draw_confirm(ctx),
            Phase::LoginQr { url } => {
                let url = url.clone();
                self.draw_login_qr(ctx, url.as_deref());
            }
            Phase::Downloading => self.draw_downloading(ctx),
            Phase::Error { message, .. } => {
                let message = message.clone();
                self.draw_error(ctx, &message);
            }
        }
    }

    fn key(&mut self, key: KeyEvent, design: &Design) -> Outcome {
        if key.kind != KeyEventKind::Press {
            return Outcome::Continue;
        }
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match self.phase.kind() {
            PhaseKind::Compose => {
                if control {
                    match key.code {
                        KeyCode::Char('l') | KeyCode::Char('L') => {
                            self.start_qr();
                            return Outcome::Consumed;
                        }
                        KeyCode::Char('r') | KeyCode::Char('R') => {
                            self.reload_library();
                            self.status_note = Some("Library reloaded".into());
                            self.refresh_chrome();
                            return Outcome::Consumed;
                        }
                        KeyCode::Char('o') | KeyCode::Char('O') => {
                            self.open_folder();
                            return Outcome::Consumed;
                        }
                        KeyCode::Char('n') | KeyCode::Char('N') => {
                            self.input.clear();
                            self.status_note = None;
                            return Outcome::Consumed;
                        }
                        _ => {}
                    }
                }
                match key.code {
                    KeyCode::Tab => {
                        self.platform = self.platform.next();
                        return Outcome::Consumed;
                    }
                    KeyCode::BackTab => {
                        self.platform = self.platform.prev();
                        return Outcome::Consumed;
                    }
                    KeyCode::Up => {
                        self.move_library(false);
                        return Outcome::Consumed;
                    }
                    KeyCode::Down => {
                        self.move_library(true);
                        return Outcome::Consumed;
                    }
                    KeyCode::Enter => {
                        match parse::parse_app_id(self.input.text()) {
                            Ok(app_id) => self.start_resolve(app_id),
                            Err(message) => {
                                self.fail(Stage::Resolve, message);
                            }
                        }
                        return Outcome::Consumed;
                    }
                    KeyCode::Esc => {
                        if !self.input.text().is_empty() {
                            self.input.clear();
                            self.status_note = None;
                            return Outcome::Consumed;
                        }
                        return Outcome::Done(hayato_ui::app::exit::ESCAPE);
                    }
                    _ => {}
                }
                match self.input.handle(key) {
                    InputAction::Ignored => Outcome::Continue,
                    _ => Outcome::Consumed,
                }
            }
            PhaseKind::Resolving => {
                if key.code == KeyCode::Esc
                    || (control && matches!(key.code, KeyCode::Char('n' | 'N')))
                {
                    self.back_to_compose(Some("Lookup cancelled"));
                }
                Outcome::Consumed
            }
            PhaseKind::Confirm => {
                if control {
                    match key.code {
                        KeyCode::Char('l') | KeyCode::Char('L') => {
                            self.start_qr();
                            return Outcome::Consumed;
                        }
                        KeyCode::Char('n') | KeyCode::Char('N') => {
                            self.input.clear();
                            self.back_to_compose(None);
                            return Outcome::Consumed;
                        }
                        _ => {}
                    }
                }
                match key.code {
                    KeyCode::Enter => {
                        self.start_download();
                        Outcome::Consumed
                    }
                    KeyCode::Tab | KeyCode::BackTab => {
                        if key.code == KeyCode::BackTab {
                            self.platform = self.platform.prev();
                        } else {
                            self.platform = self.platform.next();
                        }
                        if let Some(resolution) = &self.resolution {
                            let app_id = resolution.app_id;
                            self.start_resolve(app_id);
                        }
                        Outcome::Consumed
                    }
                    KeyCode::Esc => {
                        self.back_to_compose(None);
                        Outcome::Consumed
                    }
                    _ => Outcome::Consumed,
                }
            }
            PhaseKind::LoginQr => {
                if control && matches!(key.code, KeyCode::Char('y' | 'Y')) {
                    self.copy_qr_link();
                    return Outcome::Consumed;
                }
                if key.code == KeyCode::Esc {
                    self.back_to_compose(Some("Sign-in cancelled"));
                }
                Outcome::Consumed
            }
            PhaseKind::Downloading => {
                let _ = design;
                if key.code == KeyCode::Esc
                    || (control && matches!(key.code, KeyCode::Char('n' | 'N')))
                {
                    if let Some(job) = &self.job {
                        job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    if let Some(progress) = &mut self.progress {
                        progress.status = "Stopping the download…".to_string();
                    }
                }
                Outcome::Consumed
            }
            PhaseKind::Error => {
                if control {
                    match key.code {
                        KeyCode::Char('l') | KeyCode::Char('L') => {
                            self.start_qr();
                            return Outcome::Consumed;
                        }
                        KeyCode::Char('n') | KeyCode::Char('N') => {
                            self.input.clear();
                            self.back_to_compose(None);
                            return Outcome::Consumed;
                        }
                        _ => {}
                    }
                }
                match key.code {
                    KeyCode::Enter | KeyCode::Esc => {
                        self.back_to_compose(None);
                        Outcome::Consumed
                    }
                    _ => Outcome::Consumed,
                }
            }
        }
    }

    fn hit(&self, _area: Rect, x: u16, y: u16, _design: &Design) -> Option<usize> {
        self.hits
            .borrow()
            .iter()
            .rev()
            .find(|(rect, _)| x >= rect.x && x < rect.right() && y >= rect.y && y < rect.bottom())
            .map(|(_, id)| *id)
    }

    fn click(&mut self, row: Option<usize>) -> Outcome {
        let Some(id) = row else {
            return Outcome::Continue;
        };
        match (self.phase.kind(), id) {
            (PhaseKind::Compose, 100..=199) => {
                if let Some(platform) = Platform::ALL.get(id - 100).copied() {
                    self.platform = platform;
                }
                Outcome::Consumed
            }
            (PhaseKind::Compose, 200..) => {
                let idx = id - 200;
                if idx < self.library.len() {
                    self.library_cursor = idx;
                    self.input.set(self.library[idx].app_id.to_string());
                }
                Outcome::Consumed
            }
            (PhaseKind::Confirm, 300) => {
                self.start_download();
                Outcome::Consumed
            }
            (PhaseKind::Confirm, 301) => {
                self.platform = self.platform.next();
                if let Some(resolution) = &self.resolution {
                    let app_id = resolution.app_id;
                    self.start_resolve(app_id);
                }
                Outcome::Consumed
            }
            (PhaseKind::Resolving, 302) => {
                self.back_to_compose(Some("Lookup cancelled"));
                Outcome::Consumed
            }
            (PhaseKind::LoginQr, 302) => {
                self.back_to_compose(Some("Sign-in cancelled"));
                Outcome::Consumed
            }
            (PhaseKind::LoginQr, 303) => {
                self.copy_qr_link();
                Outcome::Consumed
            }
            (PhaseKind::Confirm | PhaseKind::Error, 302) => {
                self.back_to_compose(None);
                Outcome::Consumed
            }
            (PhaseKind::Downloading, 304) => {
                if let Some(job) = &self.job {
                    job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                if let Some(progress) = &mut self.progress {
                    progress.status = "Stopping the download…".to_string();
                }
                Outcome::Consumed
            }
            (PhaseKind::Error, 305) => {
                self.start_qr();
                Outcome::Consumed
            }
            _ => Outcome::Continue,
        }
    }

    fn keybar(&self) -> Option<&[KeyHint]> {
        Some(&self.keybar)
    }

    fn header(&self) -> Option<&Header> {
        Some(&self.header)
    }

    fn phase(&self) -> Option<&'static str> {
        Some(match &self.phase {
            Phase::Compose => "steam.compose",
            Phase::Resolving { .. } => "steam.resolving",
            Phase::Confirm => "steam.confirm",
            Phase::LoginQr { .. } => "steam.login-qr",
            Phase::Downloading => "steam.downloading",
            Phase::Error { .. } => "steam.error",
        })
    }
}

impl SteamScreen {
    fn draw_compose(&self, ctx: &mut BodyCtx) {
        let (left, right) = hayato_ui::split_panes(ctx.area, 58, 52);
        let inner = draw_card(ctx.buf, left, ctx.design, Some("Steam game"), true);
        if inner.width >= 16 && inner.height >= 5 {
            let dim = ctx.design.style(TextStyle::Dim);
            let body = ctx.design.style(TextStyle::Body);
            let accent = Style::default()
                .fg(ctx.design.color(ColorRole::Accent))
                .add_modifier(Modifier::BOLD);
            let mut y = inner.y;
            put_trunc(
                ctx.buf,
                inner.x,
                y,
                "App ID or Steam store link",
                inner.width,
                accent,
            );
            y += 1;
            let input_rect = Rect::new(inner.x, y, inner.width, 1);
            self.input.render(
                input_rect,
                ctx.buf,
                ctx.design,
                "480 or https://store.steampowered.com/app/480/",
            );
            y += 2;

            if y < inner.bottom() {
                put_trunc(
                    ctx.buf,
                    inner.x,
                    y,
                    "Platform (Tab cycles)",
                    inner.width,
                    accent,
                );
                y += 1;
            }
            if y < inner.bottom() {
                let mut x = inner.x;
                for (index, platform) in Platform::ALL.iter().enumerate() {
                    if index > 0 {
                        x = put(ctx.buf, x, y, "  ", inner.right().saturating_sub(x), dim);
                    }
                    let selected = *platform == self.platform;
                    let label = if selected {
                        format!("[ ● {} ]", platform.label())
                    } else {
                        format!("  ○ {}  ", platform.label())
                    };
                    let style = if selected { accent } else { dim };
                    let start_x = x;
                    let max_w = inner.right().saturating_sub(x);
                    x = put(ctx.buf, x, y, &label, max_w, style);
                    let w = x.saturating_sub(start_x);
                    if w > 0 {
                        self.hits
                            .borrow_mut()
                            .push((Rect::new(start_x, y, w, 1), 100 + index));
                    }
                }
                y += 1;
            }
            if y < inner.bottom() {
                let dest = parse::app_dir(&parse::home_dir(), 0);
                let parent = dest.parent().unwrap_or(&dest);
                put_trunc(
                    ctx.buf,
                    inner.x,
                    y,
                    &format!("Destination   {}/<app-id>", parent.display()),
                    inner.width,
                    dim,
                );
                y += 1;
            }
            if y < inner.bottom() {
                let account_line = match &self.account {
                    Some(account) => format!("Signed in as {account} · Ctrl+L signs in again"),
                    None => "Anonymous access for free apps · Ctrl+L QR sign-in".to_string(),
                };
                put_trunc(ctx.buf, inner.x, y, &account_line, inner.width, dim);
                y += 1;
            }
            if y < inner.bottom() {
                y += 1;
            }
            if let Some(note) = &self.status_note
                && y < inner.bottom().saturating_sub(1)
            {
                for line in wrap_text(note, inner.width as usize)
                    .into_iter()
                    .take(inner.bottom().saturating_sub(1).saturating_sub(y) as usize)
                {
                    put_trunc(
                        ctx.buf,
                        inner.x,
                        y,
                        &line,
                        inner.width,
                        Style::default().fg(ctx.design.color(ColorRole::Ok)),
                    );
                    y += 1;
                }
            }
            if inner.height >= 2 {
                put_trunc(
                    ctx.buf,
                    inner.x,
                    inner.bottom().saturating_sub(1),
                    "Enter looks up depots on Steam",
                    inner.width,
                    body,
                );
            }
        }

        if let Some(right_area) = right {
            let inner = draw_card(
                ctx.buf,
                right_area,
                ctx.design,
                Some("Library · ~/Downloads/steam"),
                false,
            );
            if inner.width < 8 || inner.height < 2 {
                return;
            }
            let dim = ctx.design.style(TextStyle::Dim);
            let body = ctx.design.style(TextStyle::Body);
            let accent = Style::default()
                .fg(ctx.design.color(ColorRole::Accent))
                .add_modifier(Modifier::BOLD);
            let mut y = inner.y;
            let bottom = inner.bottom().saturating_sub(1);
            if self.library.is_empty() {
                put_trunc(
                    ctx.buf,
                    inner.x,
                    y,
                    "No games yet — downloaded games land here",
                    inner.width,
                    dim,
                );
            } else {
                for (index, entry) in self.library.iter().enumerate() {
                    if y >= bottom {
                        break;
                    }
                    let row_y = y;
                    let selected = index == self.library_cursor;
                    let marker = if selected { "▸ " } else { "  " };
                    let status = entry.status_label();
                    let status_w = unicode_width::UnicodeWidthStr::width(status) as u16;
                    let left_w = inner.width.saturating_sub(status_w + 2);
                    let label = format!("{marker}{} {}", Glyph::Download.cell(), entry.name);
                    let style = if selected { accent } else { body };
                    put_trunc(ctx.buf, inner.x, y, &label, left_w, style);
                    let sx = inner.right().saturating_sub(status_w);
                    put_trunc(
                        ctx.buf,
                        sx,
                        y,
                        status,
                        status_w,
                        Style::default().fg(ctx.design.color(entry.status_role())),
                    );
                    y += 1;
                    if y < bottom {
                        let meta = format!(
                            "     {} · {} · {}",
                            entry.app_id,
                            entry.platform,
                            entry.dir.display()
                        );
                        put_trunc(ctx.buf, inner.x, y, &meta, inner.width, dim);
                        y += 1;
                    }
                    let row_h = y.saturating_sub(row_y).max(1);
                    self.hits
                        .borrow_mut()
                        .push((Rect::new(inner.x, row_y, inner.width, row_h), 200 + index));
                }
            }
            put_trunc(
                ctx.buf,
                inner.x,
                bottom,
                &format!(
                    "{} in library · ↑↓ choose · Ctrl+O opens folder",
                    self.library.len()
                ),
                inner.width,
                dim,
            );
        }
    }

    fn draw_resolving(&self, ctx: &mut BodyCtx, app_id: u32) {
        let inner = draw_card(ctx.buf, ctx.area, ctx.design, Some("Checking Steam"), true);
        let dim = ctx.design.style(TextStyle::Dim);
        let accent = Style::default()
            .fg(ctx.design.color(ColorRole::Accent))
            .add_modifier(Modifier::BOLD);
        if inner.width >= 8 && inner.height >= 3 {
            put_trunc(
                ctx.buf,
                inner.x,
                inner.y + 1,
                &format!("Looking up app {app_id} on Steam…"),
                inner.width,
                accent,
            );
            put_trunc(
                ctx.buf,
                inner.x,
                inner.y + 3,
                &format!(
                    "Platform: {} · PICS metadata and public depots",
                    self.platform.label()
                ),
                inner.width,
                dim,
            );
            put_trunc(
                ctx.buf,
                inner.x,
                inner.bottom().saturating_sub(1),
                "Esc cancels the lookup",
                inner.width,
                dim,
            );
            self.hits.borrow_mut().push((
                Rect::new(inner.x, inner.bottom().saturating_sub(1), inner.width, 1),
                302,
            ));
        }
    }

    fn draw_confirm(&self, ctx: &mut BodyCtx) {
        let Some(resolution) = &self.resolution else {
            self.draw_error(ctx, "No app metadata is loaded");
            return;
        };
        let inner = draw_card(
            ctx.buf,
            ctx.area,
            ctx.design,
            Some("Confirm download"),
            true,
        );
        if inner.width < 16 || inner.height < 5 {
            return;
        }
        let dim = ctx.design.style(TextStyle::Dim);
        let body = ctx.design.style(TextStyle::Body);
        let accent = Style::default()
            .fg(ctx.design.color(ColorRole::Accent))
            .add_modifier(Modifier::BOLD);
        let mut y = inner.y;
        put_trunc(
            ctx.buf,
            inner.x,
            y,
            &format!("{}  (app {})", resolution.name, resolution.app_id),
            inner.width,
            accent,
        );
        y += 1;
        put_trunc(
            ctx.buf,
            inner.x,
            y,
            &format!(
                "Platform: {} · {} depots · {} on disk · {} download",
                resolution.platform.label(),
                resolution.depots.len(),
                human_bytes(resolution.total_size),
                human_bytes(resolution.total_download)
            ),
            inner.width,
            body,
        );
        y += 1;
        let dest = parse::app_dir(&parse::home_dir(), resolution.app_id);
        put_trunc(
            ctx.buf,
            inner.x,
            y,
            &format!("Destination: {}", dest.display()),
            inner.width,
            dim,
        );
        y += 1;
        let account_line = match (&resolution.account, &self.account) {
            (Some(account), _) | (None, Some(account)) => format!("Steam sign-in: {account}"),
            _ => "Steam sign-in: anonymous".to_string(),
        };
        put_trunc(ctx.buf, inner.x, y, &account_line, inner.width, dim);
        y += 2;
        let bottom = inner.bottom().saturating_sub(1);
        if y < bottom {
            put_trunc(ctx.buf, inner.x, y, "Depots", inner.width, accent);
            y += 1;
        }
        for depot in &resolution.depots {
            if y >= bottom {
                break;
            }
            let name = depot
                .name
                .as_deref()
                .map(|name| format!(" — {name}"))
                .unwrap_or_default();
            let size = depot
                .size
                .map(|size| {
                    let dl = depot
                        .download_size
                        .map(|d| format!(" · {} download", human_bytes(d)))
                        .unwrap_or_default();
                    format!(" · {}{dl}", human_bytes(size))
                })
                .unwrap_or_default();
            put_trunc(
                ctx.buf,
                inner.x,
                y,
                &format!("  depot {}{name}{size}", depot.depot_id),
                inner.width,
                body,
            );
            y += 1;
        }
        put_trunc(
            ctx.buf,
            inner.x,
            bottom,
            "Enter starts downloading · Tab changes platform · Esc goes back",
            inner.width,
            dim,
        );
        let third = inner.width / 3;
        let mut hits = self.hits.borrow_mut();
        hits.push((Rect::new(inner.x, bottom, third, 1), 300));
        hits.push((Rect::new(inner.x + third, bottom, third, 1), 301));
        hits.push((
            Rect::new(
                inner.x + third * 2,
                bottom,
                inner.width.saturating_sub(third * 2),
                1,
            ),
            302,
        ));
    }

    fn draw_login_qr(&self, ctx: &mut BodyCtx, url: Option<&str>) {
        let dim = ctx.design.style(TextStyle::Dim);
        let accent = Style::default()
            .fg(ctx.design.color(ColorRole::Accent))
            .add_modifier(Modifier::BOLD);
        let mut y = ctx.area.y;
        put_trunc(
            ctx.buf,
            ctx.area.x,
            y,
            "Sign in to Steam: scan this QR code in the Steam mobile app",
            ctx.area.width,
            accent,
        );
        y += 1;
        let bottom_reserved = 2u16;
        let qr_area = Rect::new(
            ctx.area.x,
            y,
            ctx.area.width,
            ctx.area.height.saturating_sub(2 + bottom_reserved),
        );
        match url {
            None => {
                put_trunc(
                    ctx.buf,
                    ctx.area.x,
                    y + 1,
                    "Asking Steam for a QR code…",
                    ctx.area.width,
                    dim,
                );
            }
            Some(url) => {
                if let Some(qr) = &self.qr {
                    let fallback = format!("QR code does not fit here — link: {url}");
                    hayato_ui::draw_qr_fit(ctx.buf, qr_area, ctx.design, qr, &fallback);
                } else {
                    let mut line_y = qr_area.y + 1;
                    put_trunc(
                        ctx.buf,
                        ctx.area.x,
                        line_y,
                        "qrencode is not available — copy this link into Steam:",
                        ctx.area.width,
                        accent,
                    );
                    line_y += 1;
                    for line in wrap_text(url, ctx.area.width as usize) {
                        if line_y >= qr_area.bottom() {
                            break;
                        }
                        put_trunc(
                            ctx.buf,
                            ctx.area.x,
                            line_y,
                            &line,
                            ctx.area.width,
                            ctx.design.style(TextStyle::Body),
                        );
                        line_y += 1;
                    }
                }
                let url_y = qr_area
                    .bottom()
                    .min(ctx.area.bottom().saturating_sub(bottom_reserved));
                put_trunc(ctx.buf, ctx.area.x, url_y, url, ctx.area.width, dim);
            }
        }
        if let Some(note) = &self.qr_note {
            put_trunc(
                ctx.buf,
                ctx.area.x,
                ctx.area.bottom().saturating_sub(bottom_reserved),
                note,
                ctx.area.width,
                Style::default().fg(ctx.design.color(ColorRole::Ok)),
            );
        }
        put_trunc(
            ctx.buf,
            ctx.area.x,
            ctx.area.bottom().saturating_sub(1),
            "Waiting for approval · Ctrl+Y copies the link · Esc cancels",
            ctx.area.width,
            dim,
        );
        let foot_y = ctx.area.bottom().saturating_sub(1);
        let half = ctx.area.width / 2;
        let mut hits = self.hits.borrow_mut();
        hits.push((Rect::new(ctx.area.x, foot_y, half, 1), 303));
        hits.push((
            Rect::new(
                ctx.area.x + half,
                foot_y,
                ctx.area.width.saturating_sub(half),
                1,
            ),
            302,
        ));
    }

    fn draw_downloading(&self, ctx: &mut BodyCtx) {
        let inner = draw_card(ctx.buf, ctx.area, ctx.design, Some("Downloading"), true);
        if inner.width < 16 || inner.height < 5 {
            return;
        }
        let dim = ctx.design.style(TextStyle::Dim);
        let body = ctx.design.style(TextStyle::Body);
        let accent = Style::default()
            .fg(ctx.design.color(ColorRole::Accent))
            .add_modifier(Modifier::BOLD);
        let name = self
            .resolution
            .as_ref()
            .map(|resolution| resolution.name.clone())
            .unwrap_or_else(|| "Steam app".to_string());
        let app_id = self
            .resolution
            .as_ref()
            .map(|resolution| resolution.app_id)
            .unwrap_or(0);
        let platform = self
            .resolution
            .as_ref()
            .map(|resolution| resolution.platform)
            .unwrap_or(self.platform);
        let mut y = inner.y;
        put_trunc(
            ctx.buf,
            inner.x,
            y,
            &format!("{name}  (app {app_id}) · {}", platform.label()),
            inner.width,
            accent,
        );
        y += 1;
        let bottom = inner.bottom().saturating_sub(1);
        if let Some(progress) = &self.progress {
            if y < bottom {
                let pct = percent(progress);
                let frac = if progress.total == 0 {
                    0.0
                } else {
                    (progress.downloaded as f64 / progress.total as f64).clamp(0.0, 1.0)
                };
                put_trunc(
                    ctx.buf,
                    inner.x,
                    y,
                    &format!(
                        "{} / {} · {pct}%",
                        human_bytes(progress.downloaded),
                        human_bytes(progress.total)
                    ),
                    inner.width,
                    body,
                );
                y += 1;
                if y < bottom {
                    draw_progress(
                        ctx.buf,
                        Rect::new(inner.x, y, inner.width, 1),
                        ctx.design,
                        frac,
                        &format!("{pct}%"),
                        ColorRole::Accent,
                    );
                    y += 2;
                }
                if y < bottom {
                    put_trunc(
                        ctx.buf,
                        inner.x,
                        y,
                        &format!(
                            "Depot {}/{} · files {}/{}",
                            progress.depot_index + 1,
                            progress.depot_count.max(1),
                            progress.files_done,
                            progress.files_total
                        ),
                        inner.width,
                        dim,
                    );
                    y += 1;
                }
                if y < bottom {
                    put_trunc(ctx.buf, inner.x, y, &progress.status, inner.width, body);
                    y += 1;
                }
                if y < bottom && !progress.current_file.is_empty() {
                    put_trunc(
                        ctx.buf,
                        inner.x,
                        y,
                        &format!("File  {}", progress.current_file),
                        inner.width,
                        dim,
                    );
                    y += 1;
                }
                if y < bottom {
                    put_trunc(
                        ctx.buf,
                        inner.x,
                        y,
                        &format!(
                            "Destination  {}",
                            parse::app_dir(&parse::home_dir(), app_id).display()
                        ),
                        inner.width,
                        dim,
                    );
                }
            }
        }
        put_trunc(
            ctx.buf,
            inner.x,
            bottom,
            "Esc cancels (verified files stay) · Ctrl+N cancels and returns",
            inner.width,
            dim,
        );
        self.hits
            .borrow_mut()
            .push((Rect::new(inner.x, bottom, inner.width, 1), 304));
    }

    fn draw_error(&self, ctx: &mut BodyCtx, message: &str) {
        let inner = draw_card(ctx.buf, ctx.area, ctx.design, Some("Steam"), true);
        if inner.width < 8 || inner.height < 3 {
            return;
        }
        let dim = ctx.design.style(TextStyle::Dim);
        let danger = Style::default().fg(ctx.design.color(ColorRole::Danger));
        let bottom = inner.bottom().saturating_sub(1);
        for (offset, line) in wrap_text(message, inner.width as usize)
            .into_iter()
            .take(bottom.saturating_sub(inner.y) as usize)
            .enumerate()
        {
            put_trunc(
                ctx.buf,
                inner.x,
                inner.y + offset as u16,
                &line,
                inner.width,
                danger,
            );
        }
        put_trunc(
            ctx.buf,
            inner.x,
            bottom,
            "Enter goes back · Ctrl+L signs in with QR · Ctrl+N starts over",
            inner.width,
            dim,
        );
        let third = inner.width / 3;
        let mut hits = self.hits.borrow_mut();
        hits.push((Rect::new(inner.x, bottom, third, 1), 302));
        hits.push((Rect::new(inner.x + third, bottom, third, 1), 305));
        hits.push((
            Rect::new(
                inner.x + third * 2,
                bottom,
                inner.width.saturating_sub(third * 2),
                1,
            ),
            302,
        ));
    }
}

/// Interactive `hayato-steam` / `hayato menu steam`.
pub const VERSION: &str = include_str!("../../../../VERSION");

pub fn version() -> &'static str {
    VERSION.trim()
}

pub fn run_tui(
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    design: &Design,
) -> Result<i32, String> {
    let mut screen = SteamScreen::new();
    hayato_ui::App::new(hayato_ui::Header::new("Hayato").subtitle("Steam"))
        .design(design.clone())
        .screen(&mut screen)
        .run(terminal)
        .map_err(|e| format!("steam window stopped: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_cycles_the_platform_and_typing_edits_the_app_field() {
        let design = Design::solarized();
        let mut screen = SteamScreen::new();
        assert_eq!(screen.platform, Platform::Linux);
        let _ = screen.key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE), &design);
        assert_eq!(screen.platform, Platform::Windows);
        let _ = screen.key(
            KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT),
            &design,
        );
        assert_eq!(screen.platform, Platform::Linux);
        for ch in "480".chars() {
            let _ = screen.key(
                KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE),
                &design,
            );
        }
        assert_eq!(screen.input.text(), "480");
        let _ = screen.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &design);
        assert!(screen.input.text().is_empty());
    }

    #[test]
    fn an_invalid_app_id_lands_in_error_and_enter_returns_to_compose() {
        let design = Design::solarized();
        let mut screen = SteamScreen::new();
        for ch in "spacewar".chars() {
            let _ = screen.key(
                KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE),
                &design,
            );
        }
        let _ = screen.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &design);
        assert!(matches!(screen.phase, Phase::Error { .. }));
        let _ = screen.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &design);
        assert!(matches!(screen.phase, Phase::Compose));
    }

    #[test]
    fn wrapping_keeps_every_word() {
        let lines = wrap_text(
            "Saved Spacewar: 8 files (1.8 MB) in /home/u/Downloads/steam/480",
            24,
        );
        assert!(lines.len() > 1);
        let joined = lines.join(" ");
        assert!(joined.contains("Spacewar"));
        assert!(joined.contains("/home/u/Downloads/steam/480"));
    }

    #[test]
    fn clicking_platform_pill_switches_platform() {
        let design = Design::solarized();
        let mut screen = SteamScreen::new();
        let area = Rect::new(0, 0, 120, 32);
        let mut buf = ratatui::buffer::Buffer::empty(area);
        let mut ctx = BodyCtx {
            area,
            buf: &mut buf,
            design: &design,
        };
        screen.draw(&mut ctx);
        let win_rect = screen
            .hits
            .borrow()
            .iter()
            .copied()
            .find(|(_, id)| *id == 101)
            .map(|(r, _)| r)
            .expect("Windows platform pill hit region");
        let id = screen.hit(area, win_rect.x, win_rect.y, &design);
        assert_eq!(id, Some(101));
        assert_eq!(screen.click(id), Outcome::Consumed);
        assert_eq!(screen.platform, Platform::Windows);
    }
}
