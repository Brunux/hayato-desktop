//! The shared admin password card (`PrivGate`) and the types around it.
//!
//! Installed systems need a password for sudo; the live image does not. Every
//! root action asks `sudo -n true` first (`hayato_cli::system::privileged`), and
//! only when that says "a password is required" does this card replace the
//! window's body (invariant 11). It never feeds the password to the command:
//! the verifier it is given runs `sudo -S -p '' -v` with the password on stdin,
//! which primes sudo's timestamp for this terminal, and the command then runs
//! unchanged as `sudo -n`.
//!
//! The rules this module keeps, and tests:
//!
//! - one phase enum, [`PrivPhase`], owns the data of each state (invariant 12);
//! - the password lives in an [`Input`] while it is typed and in a [`Secret`]
//!   after Enter. Both are moved, never copied, and a `Secret` zeroes its whole
//!   buffer when it is dropped. Neither prints its text through `Debug`;
//! - the card counts the tries (three), not sudo: each verify sends one line
//!   and then EOF, so sudo never asks again on its own;
//! - `draw` and `hit` share one [`PrivGate::layout`], and every button is at
//!   least 3 rows by 12 columns, so a finger can hit it in tablet density;
//! - Ctrl+C is never consumed (`Outcome::Continue`), so the window can close.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use unicode_width::UnicodeWidthStr;

use crate::app::{BodyCtx, Outcome, Screen, exit};
use crate::design::{ColorRole, Design, Space, TextStyle};
use crate::widgets::{BRAILLE_SPINNER, Header, Input, KeyHint, draw_card_with, put, put_trunc};

// ---------------------------------------------------------------------------
// The secret
// ---------------------------------------------------------------------------

/// A password on its way to `sudo -S -v`. No `Debug`, no `Clone`: the bytes
/// exist once, and [`Drop`] overwrites the whole allocation (not only `len`,
/// because an edited field leaves deleted bytes in the spare capacity).
pub struct Secret(Vec<u8>);

impl Secret {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    /// The bytes, for the one place that writes them to a pipe.
    pub fn expose(&self) -> &[u8] {
        &self.0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<&str> for Secret {
    fn from(text: &str) -> Self {
        Self(text.as_bytes().to_vec())
    }
}

impl From<String> for Secret {
    fn from(text: String) -> Self {
        Self(text.into_bytes())
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

/// Zero every byte of `buf`'s allocation, then empty it. Volatile writes and a
/// compiler fence keep the optimiser from removing stores to memory that is
/// about to be freed.
pub fn wipe(buf: &mut Vec<u8>) {
    let capacity = buf.capacity();
    let ptr = buf.as_mut_ptr();
    for index in 0..capacity {
        // SAFETY: `index < capacity`, so the write stays inside the allocation;
        // writing a `u8` needs no initialised old value.
        unsafe { std::ptr::write_volatile(ptr.add(index), 0u8) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    buf.clear();
}

// ---------------------------------------------------------------------------
// Requests and answers
// ---------------------------------------------------------------------------

/// What the card is asking for: the action (the card title, per invariant 18),
/// one sentence saying why it needs root, and the human step labels it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivRequest {
    /// The window's surface name, for the header (`Hayato · Software`).
    pub surface: String,
    pub action: String,
    pub reason: String,
    pub runs: Vec<String>,
}

impl PrivRequest {
    pub fn new(
        surface: impl Into<String>,
        action: impl Into<String>,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            surface: surface.into(),
            action: action.into(),
            reason: reason.into(),
            runs: Vec::new(),
        }
    }

    /// The step labels the action runs (`apt-get install vlc`), never the
    /// `sudo` word or an environment assignment.
    pub fn runs(mut self, runs: Vec<String>) -> Self {
        self.runs = runs;
        self
    }

    /// One step label.
    pub fn run(mut self, label: impl Into<String>) -> Self {
        self.runs.push(label.into());
        self
    }
}

/// What `sudo -n true` said, without asking anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// The timestamp is fresh, or sudo needs no password (the live image).
    Ready,
    NeedsPassword,
    NotAllowed,
    /// No window and no terminal to ask in (an MCP host, a pipe).
    Headless,
}

/// What one `sudo -S -v` said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Granted,
    WrongPassword,
    Locked,
    NotAllowed,
    Failed(String),
}

/// Why nothing was changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Denial {
    Cancelled,
    TooManyTries,
    Locked,
    NotAllowed,
    /// sudo refused in a way the card does not know; its last line.
    Failed(String),
}

impl Denial {
    /// The sentence the card (or the host's banner) shows.
    pub fn message(&self) -> String {
        match self {
            Denial::Cancelled => "Cancelled. Nothing was changed.".to_string(),
            Denial::TooManyTries => "Three wrong passwords. Nothing was changed.".to_string(),
            Denial::Locked => "This account is locked after too many wrong passwords. Wait a few minutes, then try again. Nothing was changed.".to_string(),
            Denial::NotAllowed => "Your account cannot make system changes. Ask the owner of this computer to add you to the sudo group. Nothing was changed.".to_string(),
            Denial::Failed(line) => {
                let line = line.trim().trim_end_matches('.');
                format!("sudo refused: {line}. Nothing was changed.")
            }
        }
    }

    /// The header's status word (invariant 20: a state is always a word).
    pub fn status(&self) -> &'static str {
        match self {
            Denial::NotAllowed => "Not allowed",
            Denial::Locked => "Locked",
            Denial::Cancelled | Denial::TooManyTries | Denial::Failed(_) => "Nothing changed",
        }
    }
}

/// How many wrong passwords the card accepts before it gives up.
pub const MAX_TRIES: u8 = 3;

const STATUS_ASKING: &str = "Admin password needed";
const STATUS_CHECKING: &str = "Checking password\u{2026}";
const HINT_LONG: &str =
    "Your login password. Hayato remembers it for a few minutes, then asks again.";
const HINT_SHORT: &str = "Your login password. Hayato remembers it for a few minutes.";
const NOTE_TWO: &str = "That password is not right. 2 tries left.";
const NOTE_ONE: &str = "That password is not right. 1 try left.";
const CHECKING: &str = "Checking password\u{2026}";

/// The card is at most this wide; on the 152-column grid it is centred.
const CARD_MAX_W: u16 = 96;
/// A button is a framed box: 3 rows, and at least 12 columns (a finger).
const BUTTON_H: u16 = 3;
const BUTTON_MIN_W: u16 = 12;
const BUTTON_GAP: u16 = 3;

// ---------------------------------------------------------------------------
// The phase
// ---------------------------------------------------------------------------

/// The card's one state (invariant 12). Each variant owns its data: the field
/// exists only while asking, the verify channel only while verifying.
pub enum PrivPhase {
    Idle,
    Asking {
        req: PrivRequest,
        /// Masked; never filtered, searched or remembered.
        input: Input,
        tries_left: u8,
        note: Option<&'static str>,
    },
    Verifying {
        req: PrivRequest,
        tries_left: u8,
        rx: Receiver<Verdict>,
    },
    Denied {
        req: PrivRequest,
        why: Denial,
    },
    /// Transient: the host resumes its action.
    Granted {
        req: PrivRequest,
    },
}

impl PrivPhase {
    pub fn request(&self) -> Option<&PrivRequest> {
        match self {
            PrivPhase::Idle => None,
            PrivPhase::Asking { req, .. }
            | PrivPhase::Verifying { req, .. }
            | PrivPhase::Denied { req, .. }
            | PrivPhase::Granted { req } => Some(req),
        }
    }

    /// The stable label for `Screen::phase` and the opt-in state log. Only the
    /// variant name: never the field, never the request.
    pub fn label(&self) -> &'static str {
        match self {
            PrivPhase::Idle => "privilege.idle",
            PrivPhase::Asking { .. } => "privilege.asking",
            PrivPhase::Verifying { .. } => "privilege.verifying",
            PrivPhase::Denied { .. } => "privilege.denied",
            PrivPhase::Granted { .. } => "privilege.granted",
        }
    }
}

/// Where the keys go inside the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Field,
    Button(usize),
}

/// One line of the card's content, in drawing order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Reason(usize),
    Blank,
    Runs(usize),
    RunsFolded,
    Label,
    Field,
    Checking,
    Message(usize),
    Hint,
    Note,
}

/// The geometry `draw` and `hit` share.
pub struct GateLayout {
    pub card: Rect,
    /// The password field's row, while there is one.
    pub field: Option<Rect>,
    /// The buttons under the card, left to right.
    pub buttons: Vec<Rect>,
    lines: Vec<(Line, u16)>,
    reason: Vec<String>,
    message: Vec<String>,
}

/// The verifier the card calls off the UI thread with the typed password.
pub type Verifier = fn(Secret) -> Verdict;

/// The shared admin password card. It is a [`Screen`], so a host can run it
/// in its own window shell, or draw it in place of its body.
pub struct PrivGate {
    phase: PrivPhase,
    user: String,
    verify: Verifier,
    focus: Focus,
    header: Header,
    keybar: Vec<KeyHint>,
    frame: usize,
}

impl PrivGate {
    /// Ask for `user`'s password for `req`.
    pub fn ask(req: PrivRequest, user: impl Into<String>, verify: Verifier) -> Self {
        let mut gate = Self::idle(user, verify);
        gate.set_phase(PrivPhase::Asking {
            req,
            input: masked_input(),
            tries_left: MAX_TRIES,
            note: None,
        });
        gate
    }

    /// Show the outcome card straight away (the probe said "not allowed").
    pub fn denied(
        req: PrivRequest,
        user: impl Into<String>,
        why: Denial,
        verify: Verifier,
    ) -> Self {
        let mut gate = Self::idle(user, verify);
        gate.set_phase(PrivPhase::Denied { req, why });
        gate
    }

    fn idle(user: impl Into<String>, verify: Verifier) -> Self {
        Self {
            phase: PrivPhase::Idle,
            user: user.into(),
            verify,
            focus: Focus::Field,
            header: Header::new("Hayato"),
            keybar: Vec::new(),
            frame: 0,
        }
    }

    /// The current phase, for the host and the tests.
    pub fn state(&self) -> &PrivPhase {
        &self.phase
    }

    pub fn is_granted(&self) -> bool {
        matches!(self.phase, PrivPhase::Granted { .. })
    }

    pub fn denial(&self) -> Option<&Denial> {
        match &self.phase {
            PrivPhase::Denied { why, .. } => Some(why),
            _ => None,
        }
    }

    /// Tries left while asking or verifying.
    pub fn tries_left(&self) -> Option<u8> {
        match &self.phase {
            PrivPhase::Asking { tries_left, .. } | PrivPhase::Verifying { tries_left, .. } => {
                Some(*tries_left)
            }
            _ => None,
        }
    }

    /// The one transition point: the header word and the key bar follow the
    /// phase, so neither can disagree with it.
    fn set_phase(&mut self, phase: PrivPhase) {
        self.phase = phase;
        let surface = self
            .phase
            .request()
            .map(|req| req.surface.clone())
            .unwrap_or_default();
        let status = match &self.phase {
            PrivPhase::Idle | PrivPhase::Asking { .. } => STATUS_ASKING,
            PrivPhase::Verifying { .. } => STATUS_CHECKING,
            PrivPhase::Denied { why, .. } => why.status(),
            PrivPhase::Granted { .. } => "Granted",
        };
        let mut header = Header::new("Hayato");
        if !surface.is_empty() {
            header = header.subtitle(surface);
        }
        self.header = header.status(status);
        self.keybar = match &self.phase {
            PrivPhase::Asking { .. } => vec![
                KeyHint::new("Enter", "continue"),
                KeyHint::new("Tab", "buttons"),
                KeyHint::new("^U", "clear"),
                KeyHint::new("Esc", "cancel"),
            ],
            PrivPhase::Denied {
                why: Denial::TooManyTries,
                ..
            } => vec![
                KeyHint::new("Enter", "back"),
                KeyHint::new("r", "try again"),
                KeyHint::new("Esc", "back"),
            ],
            PrivPhase::Denied { .. } => {
                vec![KeyHint::new("Enter", "back"), KeyHint::new("Esc", "back")]
            }
            PrivPhase::Idle | PrivPhase::Verifying { .. } | PrivPhase::Granted { .. } => Vec::new(),
        };
        self.focus = match &self.phase {
            PrivPhase::Denied { .. } => Focus::Button(0),
            _ => Focus::Field,
        };
    }

    fn labels(&self) -> &'static [&'static str] {
        match &self.phase {
            PrivPhase::Denied {
                why: Denial::TooManyTries,
                ..
            } => &["Back", "Try again"],
            PrivPhase::Denied { .. } => &["Back"],
            _ => &["Cancel", "Continue"],
        }
    }

    /// Esc, or the Cancel button: zero the field and say so.
    fn cancel(&mut self) -> Outcome {
        let old = std::mem::replace(&mut self.phase, PrivPhase::Idle);
        match old {
            PrivPhase::Asking { req, mut input, .. } => {
                input.wipe();
                self.set_phase(PrivPhase::Denied {
                    req,
                    why: Denial::Cancelled,
                });
                Outcome::Done(exit::ESCAPE)
            }
            other => {
                self.phase = other;
                Outcome::Consumed
            }
        }
    }

    /// Enter with text in the field: move the password into a [`Secret`] and
    /// hand it to the verifier on its own thread (PAM's ~2 s delay after a
    /// miss must not freeze the window).
    fn submit(&mut self) -> Outcome {
        let old = std::mem::replace(&mut self.phase, PrivPhase::Idle);
        match old {
            PrivPhase::Asking {
                req,
                mut input,
                tries_left,
                note,
            } => {
                if input.text().is_empty() {
                    self.phase = PrivPhase::Asking {
                        req,
                        input,
                        tries_left,
                        note,
                    };
                    self.focus = Focus::Field;
                    return Outcome::Consumed;
                }
                let secret = input.take_secret();
                let verify = self.verify;
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(verify(secret));
                });
                self.frame = 0;
                self.set_phase(PrivPhase::Verifying {
                    req,
                    tries_left,
                    rx,
                });
                Outcome::Consumed
            }
            other => {
                self.phase = other;
                Outcome::Consumed
            }
        }
    }

    /// Apply what the verifier said. Public so a test can drive the state
    /// machine without a thread.
    pub fn apply_verdict(&mut self, verdict: Verdict) {
        let old = std::mem::replace(&mut self.phase, PrivPhase::Idle);
        let (req, tries_left) = match old {
            PrivPhase::Verifying {
                req, tries_left, ..
            } => (req, tries_left),
            other => {
                self.phase = other;
                return;
            }
        };
        let next = match verdict {
            Verdict::Granted => PrivPhase::Granted { req },
            Verdict::WrongPassword => {
                let left = tries_left.saturating_sub(1);
                if left == 0 {
                    PrivPhase::Denied {
                        req,
                        why: Denial::TooManyTries,
                    }
                } else {
                    PrivPhase::Asking {
                        req,
                        input: masked_input(),
                        tries_left: left,
                        note: Some(if left == 1 { NOTE_ONE } else { NOTE_TWO }),
                    }
                }
            }
            Verdict::Locked => PrivPhase::Denied {
                req,
                why: Denial::Locked,
            },
            Verdict::NotAllowed => PrivPhase::Denied {
                req,
                why: Denial::NotAllowed,
            },
            Verdict::Failed(line) => PrivPhase::Denied {
                req,
                why: Denial::Failed(line),
            },
        };
        self.set_phase(next);
    }

    /// `r` / Try again after three misses: a fresh field and three tries.
    fn retry(&mut self) -> Outcome {
        let old = std::mem::replace(&mut self.phase, PrivPhase::Idle);
        match old {
            PrivPhase::Denied {
                req,
                why: Denial::TooManyTries,
            } => {
                self.set_phase(PrivPhase::Asking {
                    req,
                    input: masked_input(),
                    tries_left: MAX_TRIES,
                    note: None,
                });
                Outcome::Consumed
            }
            other => {
                self.phase = other;
                Outcome::Consumed
            }
        }
    }

    /// Wait (at most `timeout`) for a verify in flight, for tests.
    #[doc(hidden)]
    pub fn wait_verdict(&mut self, timeout: Duration) {
        let verdict = match &self.phase {
            PrivPhase::Verifying { rx, .. } => match rx.recv_timeout(timeout) {
                Ok(verdict) => verdict,
                Err(_) => return,
            },
            _ => return,
        };
        self.apply_verdict(verdict);
    }

    /// The button at `index` was chosen (Enter on it, or a tap).
    fn press(&mut self, index: usize) -> Outcome {
        let asking = matches!(self.phase, PrivPhase::Asking { .. });
        let denied = matches!(self.phase, PrivPhase::Denied { .. });
        match (asking, denied, index) {
            (true, _, 0) => self.cancel(),
            (true, _, _) => self.submit(),
            (_, true, 0) => Outcome::Done(exit::FAILED),
            (_, true, _) => self.retry(),
            _ => Outcome::Consumed,
        }
    }

    fn handle_key(&mut self, key: KeyEvent) -> Outcome {
        if key.kind != KeyEventKind::Press {
            return Outcome::Consumed;
        }
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        // Ctrl+C is the shell's: the window closes (Navigation §4).
        if control && matches!(key.code, KeyCode::Char('c' | 'C')) {
            return Outcome::Continue;
        }
        if key.modifiers.contains(KeyModifiers::ALT) {
            return Outcome::Consumed;
        }
        let buttons = self.labels().len();
        // `None` while asking, `Some(retry offered)` on an outcome card, and
        // the verifying phase ignores keys: the field is read-only then.
        let denied: Option<bool> = match &self.phase {
            PrivPhase::Asking { .. } => None,
            PrivPhase::Denied { why, .. } => Some(*why == Denial::TooManyTries),
            _ => return Outcome::Consumed,
        };
        if let Some(retry) = denied {
            return match key.code {
                KeyCode::Esc => Outcome::Done(exit::FAILED),
                KeyCode::Char('r' | 'R') if retry && !control => self.retry(),
                KeyCode::Tab | KeyCode::Right | KeyCode::BackTab | KeyCode::Left if buttons > 1 => {
                    let current = match self.focus {
                        Focus::Button(i) => i,
                        Focus::Field => 0,
                    };
                    let reverse = matches!(key.code, KeyCode::BackTab | KeyCode::Left)
                        || (key.code == KeyCode::Tab
                            && key.modifiers.contains(KeyModifiers::SHIFT));
                    let next = if reverse {
                        (current + buttons - 1) % buttons
                    } else {
                        (current + 1) % buttons
                    };
                    self.focus = Focus::Button(next);
                    Outcome::Consumed
                }
                KeyCode::Enter => {
                    let index = match self.focus {
                        Focus::Button(i) => i,
                        Focus::Field => 0,
                    };
                    self.press(index)
                }
                _ => Outcome::Consumed,
            };
        }
        match key.code {
            KeyCode::Esc => return self.cancel(),
            KeyCode::Tab => {
                if key.modifiers.contains(KeyModifiers::SHIFT) {
                    self.focus = match self.focus {
                        Focus::Field => Focus::Button(buttons - 1),
                        Focus::Button(0) => Focus::Field,
                        Focus::Button(i) => Focus::Button(i - 1),
                    };
                } else {
                    self.focus = match self.focus {
                        Focus::Field => Focus::Button(0),
                        Focus::Button(i) if i + 1 < buttons => Focus::Button(i + 1),
                        Focus::Button(_) => Focus::Field,
                    };
                }
                return Outcome::Consumed;
            }
            KeyCode::BackTab => {
                self.focus = match self.focus {
                    Focus::Field => Focus::Button(buttons - 1),
                    Focus::Button(0) => Focus::Field,
                    Focus::Button(i) => Focus::Button(i - 1),
                };
                return Outcome::Consumed;
            }
            KeyCode::Left | KeyCode::Right if matches!(self.focus, Focus::Button(_)) => {
                if let Focus::Button(i) = self.focus {
                    self.focus = if key.code == KeyCode::Left {
                        Focus::Button(i.saturating_sub(1))
                    } else {
                        Focus::Button((i + 1).min(buttons - 1))
                    };
                }
                return Outcome::Consumed;
            }
            KeyCode::Enter => {
                return match self.focus {
                    Focus::Field => self.submit(),
                    Focus::Button(i) => self.press(i),
                };
            }
            _ => {}
        }
        let PrivPhase::Asking { input, .. } = &mut self.phase else {
            return Outcome::Consumed;
        };
        // Ctrl+U clears (and zeroes) the field; Ctrl+W and the rest are the
        // shared Input's editing keys.
        if control && matches!(key.code, KeyCode::Char('u' | 'U')) {
            input.wipe();
            self.focus = Focus::Field;
            return Outcome::Consumed;
        }
        if Input::handles_edit_key(key) {
            let _ = input.handle(key);
            self.focus = Focus::Field;
        }
        Outcome::Consumed
    }

    /// Which content lines fit in `max_rows`: the hint drops first, then the
    /// blank lines, then a long "Runs" list folds to "N steps". The reason,
    /// the field and the buttons never drop.
    fn plan(&self, reason_n: usize, message_n: usize, max_rows: u16, stride: u16) -> Vec<Line> {
        let mut last = Vec::new();
        for (hint, blanks, folded) in [
            (true, true, false),
            (false, true, false),
            (false, false, false),
            (false, false, true),
        ] {
            let lines = self.build(reason_n, message_n, hint, blanks, folded);
            if lines.len() as u16 * stride <= max_rows {
                return lines;
            }
            last = lines;
        }
        last
    }

    fn build(
        &self,
        reason_n: usize,
        message_n: usize,
        hint: bool,
        blanks: bool,
        folded: bool,
    ) -> Vec<Line> {
        let Some(req) = self.phase.request() else {
            return Vec::new();
        };
        let mut lines = Vec::with_capacity(16);
        for index in 0..reason_n {
            lines.push(Line::Reason(index));
        }
        if !req.runs.is_empty() {
            if blanks {
                lines.push(Line::Blank);
            }
            if folded && req.runs.len() > 1 {
                lines.push(Line::RunsFolded);
            } else {
                for index in 0..req.runs.len() {
                    lines.push(Line::Runs(index));
                }
            }
        }
        if blanks {
            lines.push(Line::Blank);
        }
        match &self.phase {
            PrivPhase::Denied { .. } => {
                for index in 0..message_n {
                    lines.push(Line::Message(index));
                }
            }
            PrivPhase::Verifying { .. } => {
                lines.push(Line::Label);
                lines.push(Line::Field);
                lines.push(Line::Checking);
            }
            PrivPhase::Asking { note, .. } => {
                lines.push(Line::Label);
                lines.push(Line::Field);
                if hint {
                    lines.push(Line::Hint);
                }
                if note.is_some() {
                    if blanks {
                        lines.push(Line::Blank);
                    }
                    lines.push(Line::Note);
                }
            }
            PrivPhase::Idle | PrivPhase::Granted { .. } => {}
        }
        lines
    }

    /// The card, the field and the buttons for `area`: the one geometry both
    /// [`Screen::draw`] and [`Screen::hit`] use.
    pub fn layout(&self, area: Rect, design: &Design) -> GateLayout {
        let stride = design.row_stride().max(1);
        let width = area.width.min(CARD_MAX_W);
        let x = area.x + area.width.saturating_sub(width) / 2;
        let pad = design.padding(Space::One);
        let inner_w = width.saturating_sub(2 + 2 * pad).max(1);
        let reason = self
            .phase
            .request()
            .map(|req| wrap(&req.reason, inner_w))
            .unwrap_or_default();
        let message = match &self.phase {
            PrivPhase::Denied { why, .. } => wrap(&why.message(), inner_w),
            _ => Vec::new(),
        };
        let buttons_h = BUTTON_H.min(area.height);
        let card_max_h = area.height.saturating_sub(buttons_h);
        let content_max = card_max_h.saturating_sub(2);
        let plan = self.plan(reason.len(), message.len(), content_max, stride);
        // The last line needs no gap after it.
        let rows = (plan.len() as u16 * stride).saturating_sub(stride.saturating_sub(1));
        let card_h = (rows + 2).min(card_max_h);
        let card = Rect::new(x, area.y, width, card_h);

        let mut lines = Vec::with_capacity(plan.len());
        let mut field = None;
        let mut y = card.y + 1;
        let bottom = card.bottom().saturating_sub(1);
        for line in plan {
            if y >= bottom {
                break;
            }
            if line == Line::Field {
                field = Some(Rect::new(card.x + 1, y, card.width.saturating_sub(2), 1));
            }
            lines.push((line, y));
            y = y.saturating_add(stride);
        }

        let labels = self.labels();
        let widths: Vec<u16> = labels
            .iter()
            .map(|label| (UnicodeWidthStr::width(*label) as u16 + 6).max(BUTTON_MIN_W))
            .collect();
        let total: u16 =
            widths.iter().sum::<u16>() + BUTTON_GAP * (widths.len().saturating_sub(1) as u16);
        let mut bx = card.x + card.width.saturating_sub(total) / 2;
        let by = card.bottom();
        let mut buttons = Vec::with_capacity(widths.len());
        for w in widths {
            if by.saturating_add(buttons_h) > area.bottom() || buttons_h == 0 {
                break;
            }
            buttons.push(Rect::new(
                bx,
                by,
                w.min(area.right().saturating_sub(bx)),
                buttons_h,
            ));
            bx = bx.saturating_add(w + BUTTON_GAP);
        }
        GateLayout {
            card,
            field,
            buttons,
            lines,
            reason,
            message,
        }
    }

    fn tone(&self, design: &Design) -> (ColorRole, Style) {
        let role = match &self.phase {
            PrivPhase::Denied {
                why: Denial::NotAllowed,
                ..
            } => ColorRole::Danger,
            PrivPhase::Denied { .. } => ColorRole::Warn,
            _ => ColorRole::Accent,
        };
        (
            role,
            Style::default()
                .fg(design.color(role))
                .add_modifier(Modifier::BOLD),
        )
    }

    fn draw_gate(&self, buf: &mut Buffer, area: Rect, design: &Design) {
        // The card replaces the body: nothing of the host may show through.
        buf.set_style(area, design.style(TextStyle::Body));
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_symbol(" ");
                }
            }
        }
        let Some(req) = self.phase.request() else {
            return;
        };
        let layout = self.layout(area, design);
        let (role, title_style) = self.tone(design);
        let inner = draw_card_with(
            buf,
            layout.card,
            design,
            Some(&req.action),
            role,
            title_style,
        );
        let body = design.style(TextStyle::Body);
        let dim = design.style(TextStyle::Dim);
        let code = design.style(TextStyle::Code);
        for (line, y) in &layout.lines {
            let y = *y;
            match *line {
                Line::Reason(i) => {
                    if let Some(text) = layout.reason.get(i) {
                        put_trunc(buf, inner.x, y, text, inner.width, body);
                    }
                }
                Line::Blank => {}
                Line::Runs(i) => {
                    let Some(label) = req.runs.get(i) else {
                        continue;
                    };
                    if i == 0 {
                        put(buf, inner.x, y, "Runs", inner.width, dim);
                    }
                    if req.runs.len() == 1 {
                        put_trunc(
                            buf,
                            inner.x + 6,
                            y,
                            label,
                            inner.width.saturating_sub(6),
                            code,
                        );
                    } else {
                        let number = format!("{:>2}", i + 1);
                        put(buf, inner.x + 6, y, &number, 2, dim);
                        put_trunc(
                            buf,
                            inner.x + 10,
                            y,
                            label,
                            inner.width.saturating_sub(10),
                            code,
                        );
                    }
                }
                Line::RunsFolded => {
                    put(buf, inner.x, y, "Runs", inner.width, dim);
                    let text = format!("{} steps", req.runs.len());
                    put(
                        buf,
                        inner.x + 6,
                        y,
                        &text,
                        inner.width.saturating_sub(6),
                        code,
                    );
                }
                Line::Label => {
                    let text = format!("Password for {}", self.user);
                    put_trunc(buf, inner.x, y, &text, inner.width, body);
                }
                Line::Field => {
                    if let Some(rect) = layout.field {
                        self.draw_field(buf, rect, design);
                    }
                }
                Line::Checking => {
                    let spin = BRAILLE_SPINNER[self.frame % BRAILLE_SPINNER.len()];
                    let x = put(
                        buf,
                        inner.x,
                        y,
                        spin,
                        inner.width,
                        Style::default().fg(design.color(ColorRole::Accent)),
                    );
                    put(buf, x + 1, y, CHECKING, inner.width.saturating_sub(2), dim);
                }
                Line::Message(i) => {
                    if let Some(text) = layout.message.get(i) {
                        put_trunc(
                            buf,
                            inner.x,
                            y,
                            text,
                            inner.width,
                            Style::default().fg(design.color(role)),
                        );
                    }
                }
                Line::Hint => {
                    let hint = if UnicodeWidthStr::width(HINT_LONG) as u16 <= inner.width {
                        HINT_LONG
                    } else {
                        HINT_SHORT
                    };
                    put_trunc(buf, inner.x, y, hint, inner.width, dim);
                }
                Line::Note => {
                    if let PrivPhase::Asking {
                        note: Some(note), ..
                    } = &self.phase
                    {
                        put_trunc(
                            buf,
                            inner.x,
                            y,
                            note,
                            inner.width,
                            Style::default().fg(design.color(ColorRole::Warn)),
                        );
                    }
                }
            }
        }
        self.draw_buttons(buf, &layout, design);
    }

    /// The masked field: a focus bar, one `•` per character, a block cursor.
    /// The cursor is solid (no blink), so reduced motion changes nothing here.
    fn draw_field(&self, buf: &mut Buffer, rect: Rect, design: &Design) {
        if rect.width < 3 {
            return;
        }
        let bg = design.color(ColorRole::Surface);
        let accent = design.color(ColorRole::Accent);
        buf.set_style(
            rect,
            Style::default().bg(bg).fg(design.color(ColorRole::Text)),
        );
        let (count, editable) = match &self.phase {
            PrivPhase::Asking { input, .. } => (input.text().chars().count(), true),
            _ => (0, false),
        };
        let focused = editable && self.focus == Focus::Field;
        if focused {
            put(
                buf,
                rect.x,
                rect.y,
                "\u{258d}",
                1,
                Style::default().fg(accent).bg(bg),
            );
        }
        let room = usize::from(rect.width.saturating_sub(3));
        let shown = count.min(room) as u16;
        let bullet = Style::default().fg(design.color(ColorRole::Text)).bg(bg);
        for i in 0..shown {
            put(buf, rect.x + 1 + i, rect.y, "\u{2022}", 1, bullet);
        }
        if focused {
            put(
                buf,
                rect.x + 1 + shown,
                rect.y,
                " ",
                1,
                Style::default().bg(accent),
            );
        }
    }

    fn draw_buttons(&self, buf: &mut Buffer, layout: &GateLayout, design: &Design) {
        let labels = self.labels();
        let busy = matches!(self.phase, PrivPhase::Verifying { .. });
        for (index, rect) in layout.buttons.iter().enumerate() {
            let Some(label) = labels.get(index) else {
                continue;
            };
            let selected = self.focus == Focus::Button(index);
            let (role, style) = if selected {
                (ColorRole::Accent, design.style(TextStyle::Key))
            } else if busy {
                (ColorRole::Border, design.style(TextStyle::Dim))
            } else {
                (ColorRole::Border, design.style(TextStyle::Body))
            };
            let inner = draw_card_with(buf, *rect, design, None, role, style);
            let w = UnicodeWidthStr::width(*label) as u16;
            let row = rect.y + rect.height / 2;
            let x = rect.x + rect.width.saturating_sub(w) / 2;
            if selected {
                buf.set_style(
                    Rect::new(inner.x, row, inner.width, 1),
                    design.style(TextStyle::Key),
                );
            }
            put(
                buf,
                x,
                row,
                label,
                rect.right().saturating_sub(x + 1),
                style,
            );
        }
    }
}

impl Drop for PrivGate {
    fn drop(&mut self) {
        if let PrivPhase::Asking { input, .. } = &mut self.phase {
            input.wipe();
        }
    }
}

impl Screen for PrivGate {
    fn draw(&mut self, ctx: &mut BodyCtx) {
        self.draw_gate(ctx.buf, ctx.area, ctx.design);
    }

    fn key(&mut self, key: KeyEvent, _design: &Design) -> Outcome {
        self.handle_key(key)
    }

    /// Row `0` is the field, `1 + i` is button `i`.
    fn hit(&self, area: Rect, x: u16, y: u16, design: &Design) -> Option<usize> {
        let layout = self.layout(area, design);
        let inside = |r: &Rect| x >= r.x && x < r.right() && y >= r.y && y < r.bottom();
        if let Some(field) = layout.field
            && inside(&field)
        {
            return Some(0);
        }
        layout.buttons.iter().position(inside).map(|i| i + 1)
    }

    fn click(&mut self, row: Option<usize>) -> Outcome {
        match row {
            Some(0) => {
                if matches!(self.phase, PrivPhase::Asking { .. }) {
                    self.focus = Focus::Field;
                }
                Outcome::Consumed
            }
            Some(i) => {
                if matches!(self.phase, PrivPhase::Verifying { .. }) {
                    return Outcome::Consumed;
                }
                self.focus = Focus::Button(i - 1);
                self.press(i - 1)
            }
            None => Outcome::Consumed,
        }
    }

    fn keybar(&self) -> Option<&[KeyHint]> {
        Some(&self.keybar)
    }

    fn header(&self) -> Option<&Header> {
        Some(&self.header)
    }

    /// The spinner is essential progress (invariant 20), so it ticks even with
    /// reduced motion; nothing else animates.
    fn needs_tick(&self) -> Option<Duration> {
        match self.phase {
            PrivPhase::Verifying { .. } => Some(Duration::from_millis(100)),
            _ => None,
        }
    }

    fn tick(&mut self) -> Outcome {
        let verdict = match &self.phase {
            PrivPhase::Verifying { rx, .. } => match rx.try_recv() {
                Ok(verdict) => Some(verdict),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    Some(Verdict::Failed("the password check stopped".to_string()))
                }
            },
            _ => return Outcome::Continue,
        };
        self.frame = self.frame.wrapping_add(1);
        if let Some(verdict) = verdict {
            self.apply_verdict(verdict);
        }
        if self.is_granted() {
            Outcome::Done(exit::OK)
        } else {
            Outcome::Continue
        }
    }

    fn phase(&self) -> Option<&'static str> {
        Some(self.phase.label())
    }
}

fn masked_input() -> Input {
    let mut input = Input::new().with_masked(true);
    // Room for any password up front, so typing never reallocates and leaves
    // a copy of the first characters in freed memory.
    input.set(String::with_capacity(256));
    input
}

/// Greedy word wrap to `width` columns.
fn wrap(text: &str, width: u16) -> Vec<String> {
    let width = usize::from(width.max(1));
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let need = UnicodeWidthStr::width(line.as_str())
            + usize::from(!line.is_empty())
            + UnicodeWidthStr::width(word);
        if !line.is_empty() && need > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::Density;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl(ch: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL)
    }

    fn granted(_: Secret) -> Verdict {
        Verdict::Granted
    }

    fn wrong(_: Secret) -> Verdict {
        Verdict::WrongPassword
    }

    fn request() -> PrivRequest {
        PrivRequest::new(
            "Software",
            "Install vlc",
            "Installing software changes the system for every user.",
        )
        .run("apt-get install --no-install-recommends vlc")
    }

    fn type_text(gate: &mut PrivGate, text: &str) {
        for ch in text.chars() {
            let _ = gate.handle_key(key(KeyCode::Char(ch)));
        }
    }

    fn render(gate: &mut PrivGate, w: u16, h: u16, design: &Design) -> String {
        let area = Rect::new(0, 0, w, h);
        let mut buf = Buffer::empty(area);
        let mut ctx = BodyCtx {
            area,
            buf: &mut buf,
            design,
        };
        gate.draw(&mut ctx);
        crate::screen(&buf)
    }

    #[test]
    fn an_empty_enter_does_nothing() {
        let mut gate = PrivGate::ask(request(), "brunux", granted);
        assert_eq!(gate.handle_key(key(KeyCode::Enter)), Outcome::Consumed);
        assert_eq!(gate.state().label(), "privilege.asking");
        assert_eq!(gate.tries_left(), Some(MAX_TRIES));
    }

    #[test]
    fn escape_cancels_and_ctrl_c_belongs_to_the_shell() {
        let mut gate = PrivGate::ask(request(), "brunux", granted);
        assert_eq!(gate.handle_key(ctrl('c')), Outcome::Continue);
        assert_eq!(gate.state().label(), "privilege.asking");
        type_text(&mut gate, "abc");
        assert_eq!(
            gate.handle_key(key(KeyCode::Esc)),
            Outcome::Done(exit::ESCAPE)
        );
        assert_eq!(gate.denial(), Some(&Denial::Cancelled));
        assert_eq!(
            Denial::Cancelled.message(),
            "Cancelled. Nothing was changed."
        );
    }

    #[test]
    fn a_right_password_is_granted_through_the_verifier_thread() {
        let mut gate = PrivGate::ask(request(), "brunux", granted);
        type_text(&mut gate, "hunter2");
        let _ = gate.handle_key(key(KeyCode::Enter));
        assert_eq!(gate.state().label(), "privilege.verifying");
        assert_eq!(gate.needs_tick(), Some(Duration::from_millis(100)));
        // Keys do nothing while sudo is checking.
        let _ = gate.handle_key(key(KeyCode::Char('x')));
        let _ = gate.handle_key(key(KeyCode::Esc));
        assert_eq!(gate.state().label(), "privilege.verifying");
        gate.wait_verdict(Duration::from_secs(5));
        assert!(gate.is_granted());
    }

    #[test]
    fn three_wrong_passwords_end_in_too_many_tries_and_r_starts_over() {
        let mut gate = PrivGate::ask(request(), "brunux", wrong);
        for left in [2u8, 1] {
            type_text(&mut gate, "nope");
            let _ = gate.handle_key(key(KeyCode::Enter));
            gate.apply_verdict(Verdict::WrongPassword);
            assert_eq!(gate.state().label(), "privilege.asking");
            assert_eq!(gate.tries_left(), Some(left));
            let PrivPhase::Asking { note, input, .. } = gate.state() else {
                panic!("asking again");
            };
            assert!(input.text().is_empty(), "a fresh field after a miss");
            assert_eq!(*note, Some(if left == 1 { NOTE_ONE } else { NOTE_TWO }));
        }
        type_text(&mut gate, "nope");
        let _ = gate.handle_key(key(KeyCode::Enter));
        gate.apply_verdict(Verdict::WrongPassword);
        assert_eq!(gate.denial(), Some(&Denial::TooManyTries));
        assert_eq!(gate.handle_key(key(KeyCode::Char('r'))), Outcome::Consumed);
        assert_eq!(gate.tries_left(), Some(MAX_TRIES));
    }

    #[test]
    fn locked_and_not_allowed_are_outcome_cards_with_a_back_button() {
        for (verdict, why, status) in [
            (Verdict::Locked, Denial::Locked, "Locked"),
            (Verdict::NotAllowed, Denial::NotAllowed, "Not allowed"),
        ] {
            let mut gate = PrivGate::ask(request(), "brunux", granted);
            type_text(&mut gate, "pw");
            let _ = gate.handle_key(key(KeyCode::Enter));
            gate.apply_verdict(verdict);
            assert_eq!(gate.denial(), Some(&why));
            assert_eq!(gate.header().unwrap().status.as_deref(), Some(status));
            assert_eq!(gate.labels(), &["Back"]);
            assert_eq!(
                gate.handle_key(key(KeyCode::Enter)),
                Outcome::Done(exit::FAILED)
            );
        }
    }

    #[test]
    fn a_failed_verdict_quotes_sudo() {
        let mut gate = PrivGate::ask(request(), "brunux", granted);
        type_text(&mut gate, "pw");
        let _ = gate.handle_key(key(KeyCode::Enter));
        gate.apply_verdict(Verdict::Failed("unable to open audit system.".into()));
        assert_eq!(
            gate.denial().unwrap().message(),
            "sudo refused: unable to open audit system. Nothing was changed."
        );
    }

    #[test]
    fn tab_reaches_the_buttons_and_cancel_comes_first() {
        let mut gate = PrivGate::ask(request(), "brunux", granted);
        type_text(&mut gate, "pw");
        let _ = gate.handle_key(key(KeyCode::Tab));
        assert_eq!(gate.focus, Focus::Button(0));
        assert_eq!(
            gate.handle_key(key(KeyCode::Enter)),
            Outcome::Done(exit::ESCAPE),
            "Enter on the first button cancels"
        );
    }

    #[test]
    fn the_secret_is_zeroed_and_never_printed() {
        let mut buf = b"hunter2-xyz".to_vec();
        buf.reserve(64);
        wipe(&mut buf);
        let raw = unsafe { std::slice::from_raw_parts(buf.as_ptr(), buf.capacity()) };
        assert!(raw.iter().all(|b| *b == 0));

        let mut input = Input::new().with_masked(true);
        input.set("hunter2-xyz");
        assert!(!format!("{input:?}").contains("hunter2"));
        let secret = input.take_secret();
        assert_eq!(secret.expose(), b"hunter2-xyz");
        assert!(input.text().is_empty());

        let mut gate = PrivGate::ask(request(), "brunux", granted);
        type_text(&mut gate, "hunter2-xyz");
        let PrivPhase::Asking { input, .. } = gate.state() else {
            panic!("asking");
        };
        assert!(!format!("{input:?}").contains("hunter2"));
    }

    #[test]
    fn the_card_shows_bullets_the_reason_and_the_runs_never_the_password() {
        let design = Design::solarized().with_reduced_motion(true);
        for (w, h) in [(80u16, 21u16), (152, 42)] {
            let mut gate = PrivGate::ask(request(), "brunux", granted);
            type_text(&mut gate, "hunter2-xyz");
            let text = render(&mut gate, w, h, &design);
            assert!(text.contains("Install vlc"), "{text}");
            assert!(text.contains("Installing software changes the system"));
            assert!(text.contains("Runs"));
            assert!(text.contains("apt-get install --no-install-recommends vlc"));
            assert!(text.contains("Password for brunux"));
            assert!(text.contains("\u{2022}\u{2022}\u{2022}"));
            assert!(!text.contains("hunter2"));
            assert!(text.contains("Cancel") && text.contains("Continue"));
        }
    }

    #[test]
    fn buttons_are_finger_sized_in_tablet_density_and_hit_matches_draw() {
        let design = Design::solarized().with_density(Density::Tablet);
        for (w, h) in [(80u16, 20u16), (152, 39)] {
            let gate = PrivGate::ask(request(), "brunux", granted);
            let area = Rect::new(0, 0, w, h);
            let layout = gate.layout(area, &design);
            assert_eq!(layout.buttons.len(), 2, "{w}x{h}");
            for rect in &layout.buttons {
                assert!(rect.height >= 3 && rect.width >= 12, "{rect:?}");
                assert_eq!(
                    gate.hit(area, rect.x + 1, rect.y + 1, &design),
                    Some(1 + layout.buttons.iter().position(|r| r == rect).unwrap())
                );
            }
            let field = layout.field.expect("the field never drops");
            assert_eq!(gate.hit(area, field.x + 2, field.y, &design), Some(0));
        }
    }

    #[test]
    fn a_short_body_drops_the_hint_and_folds_the_runs_but_keeps_the_field() {
        let design = Design::solarized();
        let req = request().runs(vec![
            "sgdisk --zap-all /dev/sda".into(),
            "sgdisk -n 1:0:0 /dev/sda".into(),
            "mkfs.ext4 -F /dev/sda1".into(),
        ]);
        let gate = PrivGate::ask(req, "brunux", granted);
        let layout = gate.layout(Rect::new(0, 0, 80, 10), &design);
        assert!(layout.field.is_some());
        assert!(!layout.lines.iter().any(|(l, _)| *l == Line::Hint));
        assert!(layout.lines.iter().any(|(l, _)| *l == Line::RunsFolded));
    }
}
