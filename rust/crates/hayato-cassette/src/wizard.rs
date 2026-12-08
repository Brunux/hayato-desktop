//! Modular, backend-driven **Setup Wizard** TUI for **Hayato Cassette**.
//!
//! Renders any backend registered in `hayato_music_core::setup::builtin_backends()`
//! with zero backend-specific layout or navigation code:
//! - **Level 0 (`Music services` Hub)**: lists every backend with live readiness
//!   badges; wide grids (`>= 84` cols) show a step-checklist preview on the right.
//! - **Level 1 (Resumable Jumpable Stepper)**: auto-resumes at the backend's
//!   first incomplete required step, advances smoothly with `Enter`, and supports
//!   direct step jumping via left rail (`>= 84`), top chips (`< 84`), `Tab`, or `1..=9`.

use std::cell::Cell;
use std::time::Instant;

use hayato_music_core::providers::ProviderId;
use hayato_music_core::setup::{
    FieldKind, SetupBackend, SetupEffect, SetupSnapshot, StepActionKind, StepState, StepView,
    Validation, backend_index_by_slug, builtin_backends,
};
use hayato_ui::widgets::{draw_card, put, put_trunc};
use hayato_ui::{
    BRAILLE_SPINNER, ColorRole, Design, Glyph, Header, Input, InputAction, KeyHint, ListAction,
    ListState, Row, TextStyle,
};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

/// Dual-pane breakpoint matching `hayato_cli::system::DUAL_PANE_MIN_WIDTH` (Invariant 5).
pub const WIZARD_DUAL_PANE_MIN_WIDTH: u16 = 84;

/// Hit-code namespace owned exclusively by the Setup Wizard (never collides with Cassette).
pub const HIT_WIZARD_BASE: usize = 9_000;
const HIT_HUB_ROW_BASE: usize = HIT_WIZARD_BASE + 100;
const HIT_STEP_BASE: usize = HIT_WIZARD_BASE + 200;
const HIT_BACK_TO_HUB: usize = HIT_WIZARD_BASE + 290;
const HIT_SNIPPET_COPY: usize = HIT_WIZARD_BASE + 300;
const HIT_SNIPPET_OPEN: usize = HIT_WIZARD_BASE + 301;
const HIT_INPUT_FIELD: usize = HIT_WIZARD_BASE + 310;
const HIT_ITEM_ROW_BASE: usize = HIT_WIZARD_BASE + 400;
const HIT_ACTION_ROW_BASE: usize = HIT_WIZARD_BASE + 500;

/// Where the wizard was entered from so `Esc` unwinds naturally.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WizardOrigin {
    Hub,
    DirectBackend,
}

/// Active keyboard focus region inside a backend step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepFocus {
    Rail,
    Input,
    Items,
    Actions,
}

/// In-flight or completed async job state for the active step.
#[derive(Clone, Debug)]
pub enum WizardJob {
    Idle,
    Running {
        label: String,
        started_at: Instant,
        timeout_secs: u16,
    },
    Succeeded(String),
    Failed(String),
}

/// Single enum owning the entire wizard screen state.
#[allow(clippy::large_enum_variant)]
pub enum WizardView {
    Hub {
        list: ListState,
    },
    Backend {
        backend_idx: usize,
        step_idx: usize,
        focus: StepFocus,
        input: Input,
        validation: Validation,
        items: ListState,
        actions: ListState,
        job: WizardJob,
        skipped: Vec<usize>,
        view_cache: StepView,
    },
}

/// Action requested by the wizard for `CassetteScreen` to execute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WizardOutcome {
    None,
    Close,
    FinishAndRefresh,
    Effect(SetupEffect),
    CancelAuth,
    CopyText { text: String, label: String },
    OpenUrl(String),
}

/// Inline status banner inside the wizard card (auto-clears on step change).
#[derive(Clone, Debug)]
struct WizardFeedback {
    tone: ColorRole,
    text: String,
}

/// Shared layout geometry computed identically by `draw()` and `hit()`.
#[derive(Clone, Debug, Default)]
struct WizardLayout {
    wide: bool,
    hub_list: Rect,
    hub_preview: Rect,
    rail_card: Rect,
    rail_inner: Rect,
    rail_back: Rect,
    chips_bar: Rect,
    chips_back: Rect,
    step_card: Rect,
    step_inner: Rect,
    snippet_row: Rect,
    snippet_copy: Rect,
    snippet_open: Rect,
    input_label_y: Option<u16>,
    input_field: Rect,
    items_list: Rect,
    actions_list: Rect,
    feedback_row: Rect,
}

/// Self-contained Setup Wizard controller hosted inside `CassettePhase::SetupWizard`.
pub struct SetupWizardState {
    backends: Vec<Box<dyn SetupBackend>>,
    origin: WizardOrigin,
    view: WizardView,
    feedback: Option<WizardFeedback>,
    spinner_idx: usize,
    blink_epoch: Instant,
    last_width: Cell<u16>,
    items_height: Cell<u16>,
    actions_height: Cell<u16>,
    hub_height: Cell<u16>,
}

impl SetupWizardState {
    /// Open the wizard at the `Music services` Hub, or directly on a backend slug
    /// (e.g. `Some("spotify")` or `Some("local")`) resuming at its first incomplete step.
    pub fn open(snap: &SetupSnapshot, direct_slug: Option<&str>) -> Self {
        let backends = builtin_backends();
        let mut state = Self {
            backends,
            origin: WizardOrigin::Hub,
            view: WizardView::Hub {
                list: ListState::new().with_empty("No music services registered"),
            },
            feedback: None,
            spinner_idx: 0,
            blink_epoch: Instant::now(),
            last_width: Cell::new(120),
            items_height: Cell::new(6),
            actions_height: Cell::new(6),
            hub_height: Cell::new(8),
        };
        if let Some(slug) = direct_slug
            && let Some(idx) = backend_index_by_slug(&state.backends, slug)
        {
            state.origin = WizardOrigin::DirectBackend;
            state.enter_backend(idx, snap, None);
        } else {
            state.rebuild_hub(snap);
        }
        state
    }

    pub fn is_job_running(&self) -> bool {
        matches!(
            &self.view,
            WizardView::Backend {
                job: WizardJob::Running { .. },
                ..
            }
        )
    }

    pub fn input_focused(&self) -> bool {
        matches!(
            &self.view,
            WizardView::Backend {
                focus: StepFocus::Input,
                ..
            }
        )
    }

    /// Needs periodic ticks while an async job spinner is active OR while a text
    /// input cursor is blinking (zero extra idle wakeups otherwise).
    pub fn needs_tick(&self, reduced_motion: bool) -> Option<std::time::Duration> {
        if self.is_job_running() {
            return Some(std::time::Duration::from_millis(80));
        }
        if self.input_focused() && !reduced_motion {
            return Some(std::time::Duration::from_millis(500));
        }
        None
    }

    pub fn tick(&mut self) {
        if let WizardView::Backend { job, .. } = &mut self.view
            && let WizardJob::Running {
                started_at,
                timeout_secs,
                ..
            } = job
        {
            self.spinner_idx = (self.spinner_idx + 1) % BRAILLE_SPINNER.len();
            let limit = *timeout_secs;
            if limit > 0 && started_at.elapsed().as_secs() >= u64::from(limit) {
                *job = WizardJob::Failed(format!("Timed out after {limit}s — press r to retry"));
            }
        }
    }

    pub fn header(&self) -> Header {
        let status = match &self.view {
            WizardView::Hub { .. } => "Setup · Services".to_string(),
            WizardView::Backend {
                backend_idx,
                job: WizardJob::Running { .. },
                ..
            } => {
                let sp = BRAILLE_SPINNER[self.spinner_idx % BRAILLE_SPINNER.len()];
                format!("{sp} Setup · {}", self.backends[*backend_idx].title())
            }
            WizardView::Backend { backend_idx, .. } => {
                format!("Setup · {}", self.backends[*backend_idx].title())
            }
        };
        Header::new("Hayato").subtitle("Cassette").status(status)
    }

    pub fn keybar(&self) -> Vec<KeyHint> {
        match &self.view {
            WizardView::Hub { .. } => vec![
                KeyHint::new("Enter", "configure"),
                KeyHint::new("r", "rescan"),
                KeyHint::new("Esc", "close"),
            ],
            WizardView::Backend {
                focus,
                job,
                view_cache,
                ..
            } => {
                if matches!(job, WizardJob::Running { .. }) {
                    return vec![
                        KeyHint::new("r", "retry"),
                        KeyHint::new("Tab", "step"),
                        KeyHint::new("Esc", "cancel wait"),
                    ];
                }
                if matches!(job, WizardJob::Failed(_)) {
                    return vec![
                        KeyHint::new("r", "retry"),
                        KeyHint::new("^Y", "copy error"),
                        KeyHint::new("Tab", "step"),
                        KeyHint::new("Esc", "back"),
                    ];
                }
                if *focus == StepFocus::Input {
                    let mut hints = vec![KeyHint::new("Enter", "save")];
                    if view_cache.code_snippet.is_some() {
                        hints.push(KeyHint::new("^Y", "copy URI"));
                    }
                    hints.push(KeyHint::new("^L", "clear"));
                    hints.push(KeyHint::new("Tab", "step"));
                    hints.push(KeyHint::new("Esc", "actions"));
                    return hints;
                }
                let mut hints = vec![KeyHint::new("Enter", "run")];
                if view_cache.code_snippet.is_some() {
                    hints.push(KeyHint::new("y", "copy URI"));
                }
                if view_cache.snippet_open_url.is_some() {
                    hints.push(KeyHint::new("o", "open"));
                }
                if view_cache.can_skip {
                    hints.push(KeyHint::new("s", "skip"));
                }
                hints.push(KeyHint::new("Tab", "step"));
                hints.push(KeyHint::new(
                    "Esc",
                    if self.origin == WizardOrigin::Hub {
                        "services"
                    } else {
                        "close"
                    },
                ));
                hints
            }
        }
    }

    /// Synchronize wizard state after `CassetteScreen` receives live provider events
    /// or mutates `config`.
    pub fn on_snapshot_changed(&mut self, snap: &SetupSnapshot) {
        match &mut self.view {
            WizardView::Hub { .. } => {
                self.rebuild_hub(snap);
            }
            WizardView::Backend {
                backend_idx,
                step_idx,
                job,
                ..
            } => {
                let b_idx = *backend_idx;
                let s_idx = *step_idx;
                if matches!(job, WizardJob::Running { .. })
                    && let Some(msg) = self.backends[b_idx].async_completion(s_idx, snap)
                {
                    *job = WizardJob::Succeeded(msg.clone());
                    self.feedback = Some(WizardFeedback {
                        tone: ColorRole::Ok,
                        text: format!("✓ {msg}"),
                    });
                }
                self.refresh_step_view(snap, false);
            }
        }
    }

    /// Notify the wizard that a background `RefreshAll` / `CollectionsUpdated`
    /// finished (used by scan/verify steps).
    pub fn on_library_refreshed(&mut self, snap: &SetupSnapshot) {
        if let WizardView::Backend {
            job: WizardJob::Running { label, .. },
            ..
        } = &mut self.view
            && (label.contains("Scanning") || label.contains("Refreshing"))
        {
            *self.job_mut().unwrap() = WizardJob::Succeeded("Library & devices updated".into());
            self.feedback = Some(WizardFeedback {
                tone: ColorRole::Ok,
                text: "✓ Library & devices updated".to_string(),
            });
        }
        self.on_snapshot_changed(snap);
    }

    /// Surface an error from `ProviderEvent::Error` directly inside an in-flight
    /// wizard step with recovery shortcuts.
    pub fn on_provider_error(&mut self, err: &str) {
        if let WizardView::Backend { job, .. } = &mut self.view
            && matches!(job, WizardJob::Running { .. })
        {
            *job = WizardJob::Failed(err.to_string());
            self.feedback = Some(WizardFeedback {
                tone: ColorRole::Danger,
                text: format!("✕ {err}"),
            });
        }
    }

    /// Set a short transient feedback line (e.g. after copying Redirect URI).
    pub fn set_feedback(&mut self, tone: ColorRole, text: impl Into<String>) {
        self.feedback = Some(WizardFeedback {
            tone,
            text: text.into(),
        });
    }

    /// Test helper: force a specific step & job state for deterministic snapshots.
    #[allow(dead_code)]
    pub fn set_test_state(&mut self, step_idx: usize, job: WizardJob, snap: &SetupSnapshot) {
        if let WizardView::Backend {
            backend_idx,
            step_idx: cur,
            job: cur_job,
            ..
        } = &mut self.view
        {
            let max = self.backends[*backend_idx].step_count().saturating_sub(1);
            *cur = step_idx.min(max);
            *cur_job = job;
        }
        self.refresh_step_view(snap, true);
    }

    fn job_mut(&mut self) -> Option<&mut WizardJob> {
        match &mut self.view {
            WizardView::Backend { job, .. } => Some(job),
            WizardView::Hub { .. } => None,
        }
    }

    fn rebuild_hub(&mut self, snap: &SetupSnapshot) {
        let rows: Vec<Row> = self
            .backends
            .iter()
            .map(|b| {
                let r = b.readiness(snap);
                let glyph = match b.id() {
                    ProviderId::Spotify => Glyph::Wifi,
                    ProviderId::Local => Glyph::Folder,
                };
                let mut row = Row::new(b.title())
                    .detail(format!("{} · {}", b.subtitle(), r.summary))
                    .value(r.badge)
                    .glyph(glyph);
                row = match r.state {
                    StepState::Ready => row.tone(ColorRole::Ok),
                    StepState::Warning => row.tone(ColorRole::Warn),
                    _ => row,
                };
                row
            })
            .collect();
        if let WizardView::Hub { list } = &mut self.view {
            list.update_rows(rows);
        } else {
            let mut list = ListState::new().with_empty("No music services registered");
            list.set_rows(rows);
            self.view = WizardView::Hub { list };
        }
    }

    fn enter_backend(
        &mut self,
        backend_idx: usize,
        snap: &SetupSnapshot,
        step_override: Option<usize>,
    ) {
        let backend_idx = backend_idx.min(self.backends.len().saturating_sub(1));
        let step_idx = step_override
            .unwrap_or_else(|| self.backends[backend_idx].recommended_step(snap))
            .min(self.backends[backend_idx].step_count().saturating_sub(1));
        let skipped = Vec::new();
        let view_cache = self.backends[backend_idx].step_view(step_idx, snap, &skipped);
        let (input, validation, focus) =
            Self::init_step_input(self.backends[backend_idx].as_ref(), &view_cache, true);
        let items = Self::build_items_list(&view_cache);
        let actions = Self::build_actions_list(&view_cache);
        self.feedback = None;
        self.view = WizardView::Backend {
            backend_idx,
            step_idx,
            focus,
            input,
            validation,
            items,
            actions,
            job: WizardJob::Idle,
            skipped,
            view_cache,
        };
    }

    fn init_step_input(
        backend: &dyn SetupBackend,
        view: &StepView,
        prefer_input_focus: bool,
    ) -> (Input, Validation, StepFocus) {
        let mut input = Input::new();
        let mut validation = Validation::Empty;
        let focus = if let Some(field) = &view.field {
            input.set(&field.initial);
            validation = backend.validate_field(field.id, input.text());
            if prefer_input_focus {
                StepFocus::Input
            } else {
                StepFocus::Actions
            }
        } else {
            StepFocus::Actions
        };
        (input, validation, focus)
    }

    fn build_items_list(view: &StepView) -> ListState {
        let mut list = ListState::new().with_empty("");
        let rows: Vec<Row> = view
            .items
            .iter()
            .map(|item| {
                let mut r = Row::new(format!("{}  {}", item.status.symbol(), item.label));
                if let Some(d) = &item.detail {
                    r = r.detail(d.clone());
                }
                match item.status {
                    StepState::Ready => r.tone(ColorRole::Ok),
                    StepState::Warning => r.tone(ColorRole::Warn),
                    StepState::Blocked => r.tone(ColorRole::Danger),
                    _ => r,
                }
            })
            .collect();
        list.set_rows(rows);
        list
    }

    fn build_actions_list(view: &StepView) -> ListState {
        let mut list = ListState::new().with_empty("");
        let rows: Vec<Row> = view
            .actions
            .iter()
            .map(|act| {
                let prefix = if act.primary { "▸ " } else { "  " };
                let mut r = Row::new(format!("{prefix}{}", act.label));
                if let Some(d) = &act.detail {
                    r = r.detail(d.clone());
                }
                if let Some(k) = act.key {
                    r = r.value(k.to_string());
                } else if act.primary {
                    r = r.value("Enter");
                }
                if !act.enabled {
                    r = r.tone(ColorRole::Muted);
                }
                r
            })
            .collect();
        let primary_idx = view.actions.iter().position(|a| a.primary).unwrap_or(0);
        list.set_rows(rows);
        if primary_idx < view.actions.len() {
            list.select_index(primary_idx);
        }
        list
    }

    fn refresh_step_view(&mut self, snap: &SetupSnapshot, reset_input: bool) {
        let WizardView::Backend {
            backend_idx,
            step_idx,
            focus,
            input,
            validation,
            items,
            actions,
            skipped,
            view_cache,
            ..
        } = &mut self.view
        else {
            return;
        };
        let backend = self.backends[*backend_idx].as_ref();
        let new_view = backend.step_view(*step_idx, snap, skipped);
        if reset_input {
            let (new_in, new_val, new_focus) = Self::init_step_input(backend, &new_view, true);
            *input = new_in;
            *validation = new_val;
            *focus = new_focus;
        } else if let Some(field) = &new_view.field {
            *validation = backend.validate_field(field.id, input.text());
        } else {
            *validation = Validation::Empty;
            if *focus == StepFocus::Input {
                *focus = StepFocus::Actions;
            }
        }
        let prev_item = items.selected_index();
        let prev_action = actions.selected_index();
        *items = Self::build_items_list(&new_view);
        if let Some(i) = prev_item
            && i < new_view.items.len()
        {
            items.select_index(i);
        }
        *actions = Self::build_actions_list(&new_view);
        if !reset_input
            && let Some(a) = prev_action
            && a < new_view.actions.len()
        {
            actions.select_index(a);
        }
        *view_cache = new_view;
    }

    fn jump_step(&mut self, next_step: usize, snap: &SetupSnapshot) -> WizardOutcome {
        let cancel_needed = self.is_job_running();
        if let WizardView::Backend {
            backend_idx,
            step_idx,
            job,
            ..
        } = &mut self.view
        {
            let max = self.backends[*backend_idx].step_count().saturating_sub(1);
            *step_idx = next_step.min(max);
            *job = WizardJob::Idle;
        }
        self.feedback = None;
        self.refresh_step_view(snap, true);
        if cancel_needed {
            WizardOutcome::CancelAuth
        } else {
            WizardOutcome::None
        }
    }

    fn back_to_hub(&mut self, snap: &SetupSnapshot) -> WizardOutcome {
        let cancel_needed = self.is_job_running();
        self.feedback = None;
        self.origin = WizardOrigin::Hub;
        self.rebuild_hub(snap);
        if cancel_needed {
            WizardOutcome::CancelAuth
        } else {
            WizardOutcome::None
        }
    }

    fn execute_action(&mut self, kind: StepActionKind, snap: &SetupSnapshot) -> WizardOutcome {
        match kind {
            StepActionKind::CopyText { text, label } => WizardOutcome::CopyText { text, label },
            StepActionKind::OpenUrl { url } => WizardOutcome::OpenUrl(url),
            StepActionKind::SubmitField { field_id, advance } => {
                let (b_idx, s_idx, raw) = match &self.view {
                    WizardView::Backend {
                        backend_idx,
                        step_idx,
                        input,
                        ..
                    } => (*backend_idx, *step_idx, input.text().to_string()),
                    WizardView::Hub { .. } => return WizardOutcome::None,
                };
                match self.backends[b_idx].submit_field(field_id, &raw) {
                    Ok(effect) => {
                        self.feedback = Some(WizardFeedback {
                            tone: ColorRole::Ok,
                            text: "✓ Saved".to_string(),
                        });
                        if advance {
                            let next = (s_idx + 1).min(self.backends[b_idx].step_count() - 1);
                            if let WizardView::Backend { step_idx, job, .. } = &mut self.view {
                                *step_idx = next;
                                *job = WizardJob::Idle;
                            }
                            self.refresh_step_view(snap, true);
                        } else if let WizardView::Backend {
                            input, validation, ..
                        } = &mut self.view
                        {
                            input.set("");
                            *validation = Validation::Empty;
                        }
                        WizardOutcome::Effect(effect)
                    }
                    Err(msg) => {
                        if let WizardView::Backend {
                            validation, focus, ..
                        } = &mut self.view
                        {
                            *validation = Validation::Invalid(msg.clone());
                            *focus = StepFocus::Input;
                        }
                        self.feedback = Some(WizardFeedback {
                            tone: ColorRole::Danger,
                            text: format!("✕ {msg}"),
                        });
                        WizardOutcome::None
                    }
                }
            }
            StepActionKind::Dispatch {
                effect,
                wait_label,
                timeout_secs,
            } => {
                if let Some(label) = wait_label {
                    self.spinner_idx = 0;
                    if let WizardView::Backend { job, .. } = &mut self.view {
                        *job = WizardJob::Running {
                            label: label.to_string(),
                            started_at: Instant::now(),
                            timeout_secs,
                        };
                    }
                    self.feedback = None;
                }
                WizardOutcome::Effect(effect)
            }
            StepActionKind::NextStep => {
                let next = match &self.view {
                    WizardView::Backend {
                        backend_idx,
                        step_idx,
                        ..
                    } => (*step_idx + 1).min(self.backends[*backend_idx].step_count() - 1),
                    WizardView::Hub { .. } => return WizardOutcome::None,
                };
                self.jump_step(next, snap)
            }
            StepActionKind::SkipStep => {
                let next = match &mut self.view {
                    WizardView::Backend {
                        backend_idx,
                        step_idx,
                        skipped,
                        ..
                    } => {
                        if !skipped.contains(step_idx) {
                            skipped.push(*step_idx);
                        }
                        (*step_idx + 1).min(self.backends[*backend_idx].step_count() - 1)
                    }
                    WizardView::Hub { .. } => return WizardOutcome::None,
                };
                self.jump_step(next, snap)
            }
            StepActionKind::JumpStep(target) => self.jump_step(target, snap),
            StepActionKind::FinishWizard => {
                if self.is_job_running() {
                    return WizardOutcome::CancelAuth;
                }
                WizardOutcome::FinishAndRefresh
            }
            StepActionKind::BackToHub => self.back_to_hub(snap),
        }
    }

    pub fn handle_key(
        &mut self,
        key: KeyEvent,
        design: &Design,
        snap: &SetupSnapshot,
    ) -> WizardOutcome {
        if key.kind != KeyEventKind::Press {
            return WizardOutcome::None;
        }
        // Zero `Alt` keybindings inside TUI windows.
        if key.modifiers.contains(KeyModifiers::ALT) {
            return WizardOutcome::None;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let wide = self.last_width.get() >= WIZARD_DUAL_PANE_MIN_WIDTH;

        match &mut self.view {
            WizardView::Hub { list } => match key.code {
                KeyCode::Esc => WizardOutcome::Close,
                KeyCode::Char('r' | 'R') => {
                    self.set_feedback(ColorRole::AccentAlt, "Refreshing library & services…");
                    WizardOutcome::Effect(SetupEffect::RefreshAll)
                }
                KeyCode::Enter | KeyCode::Char(' ') => {
                    let idx = list.selected_index().unwrap_or(0);
                    self.enter_backend(idx, snap, None);
                    WizardOutcome::None
                }
                _ => {
                    if let ListAction::Activated(idx) =
                        list.handle(key, self.hub_height.get(), design)
                    {
                        self.enter_backend(idx, snap, None);
                    }
                    WizardOutcome::None
                }
            },
            WizardView::Backend { .. } => {
                // Global Ctrl shortcuts that work even while typing in the field.
                if ctrl {
                    match key.code {
                        KeyCode::Char('y' | 'Y') => {
                            if let WizardView::Backend {
                                job: WizardJob::Failed(err),
                                ..
                            } = &self.view
                            {
                                return WizardOutcome::CopyText {
                                    text: err.clone(),
                                    label: "error details".to_string(),
                                };
                            }
                            if let WizardView::Backend { view_cache, .. } = &self.view
                                && let Some((_, snippet)) = &view_cache.code_snippet
                            {
                                return WizardOutcome::CopyText {
                                    text: snippet.clone(),
                                    label: snippet.clone(),
                                };
                            }
                            return WizardOutcome::None;
                        }
                        KeyCode::Char('l' | 'L') => {
                            if let WizardView::Backend {
                                focus: StepFocus::Input,
                                backend_idx,
                                input,
                                validation,
                                view_cache,
                                ..
                            } = &mut self.view
                            {
                                input.set("");
                                *validation = view_cache
                                    .field
                                    .as_ref()
                                    .map(|f| self.backends[*backend_idx].validate_field(f.id, ""))
                                    .unwrap_or(Validation::Empty);
                            }
                            return WizardOutcome::None;
                        }
                        KeyCode::Char('r' | 'R') => {
                            return self.trigger_retry(snap);
                        }
                        _ => return WizardOutcome::None,
                    }
                }

                // Esc unwind ladder: Running job -> Input blur -> Hub -> Close.
                if key.code == KeyCode::Esc {
                    if self.is_job_running() {
                        if let WizardView::Backend { job, .. } = &mut self.view {
                            *job = WizardJob::Idle;
                        }
                        self.set_feedback(ColorRole::Warn, "Cancelled wait — ready to retry");
                        return WizardOutcome::CancelAuth;
                    }
                    if self.input_focused() {
                        if let WizardView::Backend { focus, .. } = &mut self.view {
                            *focus = StepFocus::Actions;
                        }
                        return WizardOutcome::None;
                    }
                    return match self.origin {
                        WizardOrigin::Hub => self.back_to_hub(snap),
                        WizardOrigin::DirectBackend => WizardOutcome::Close,
                    };
                }

                // Tab / Shift+Tab cycle steps cleanly from any focus.
                if key.code == KeyCode::Tab || key.code == KeyCode::BackTab {
                    let (cur, total) = match &self.view {
                        WizardView::Backend {
                            backend_idx,
                            step_idx,
                            ..
                        } => (*step_idx, self.backends[*backend_idx].step_count()),
                        WizardView::Hub { .. } => return WizardOutcome::None,
                    };
                    let forward =
                        key.code == KeyCode::Tab && !key.modifiers.contains(KeyModifiers::SHIFT);
                    let next = if forward {
                        (cur + 1) % total
                    } else {
                        (cur + total - 1) % total
                    };
                    return self.jump_step(next, snap);
                }

                // While a job is Running, keep navigation safe & allow `r` retry or `1..=9` jump.
                if self.is_job_running() {
                    match key.code {
                        KeyCode::Char('r' | 'R') => return self.trigger_retry(snap),
                        KeyCode::Char(c) if c.is_ascii_digit() && c != '0' => {
                            let idx = (c as usize) - ('1' as usize);
                            return self.jump_step(idx, snap);
                        }
                        _ => return WizardOutcome::None,
                    }
                }

                // Input focus: printable chars strictly edit the field (never trigger single-char shortcuts!).
                if self.input_focused() {
                    match key.code {
                        KeyCode::Down => {
                            if let WizardView::Backend {
                                focus, view_cache, ..
                            } = &mut self.view
                            {
                                *focus = if !view_cache.items.is_empty() {
                                    StepFocus::Items
                                } else {
                                    StepFocus::Actions
                                };
                            }
                            return WizardOutcome::None;
                        }
                        KeyCode::Enter => {
                            let submit = match &self.view {
                                WizardView::Backend { view_cache, .. } => view_cache
                                    .actions
                                    .iter()
                                    .find(|a| matches!(a.kind, StepActionKind::SubmitField { .. }))
                                    .map(|a| a.kind.clone()),
                                WizardView::Hub { .. } => None,
                            };
                            if let Some(kind) = submit {
                                return self.execute_action(kind, snap);
                            }
                            return WizardOutcome::None;
                        }
                        _ => {
                            if let WizardView::Backend {
                                backend_idx,
                                input,
                                validation,
                                view_cache,
                                ..
                            } = &mut self.view
                                && matches!(input.handle(key), InputAction::Changed)
                            {
                                self.blink_epoch = Instant::now();
                                if let Some(field) = &view_cache.field {
                                    *validation = self.backends[*backend_idx]
                                        .validate_field(field.id, input.text());
                                }
                            }
                            return WizardOutcome::None;
                        }
                    }
                }

                // Non-input focus (`Rail`, `Items`, `Actions`).
                let cur_focus = match &self.view {
                    WizardView::Backend { focus, .. } => *focus,
                    WizardView::Hub { .. } => return WizardOutcome::None,
                };

                match key.code {
                    KeyCode::Char(c) if c.is_ascii_digit() && c != '0' => {
                        let idx = (c as usize) - ('1' as usize);
                        let count = match &self.view {
                            WizardView::Backend { backend_idx, .. } => {
                                self.backends[*backend_idx].step_count()
                            }
                            WizardView::Hub { .. } => 0,
                        };
                        if idx < count {
                            return self.jump_step(idx, snap);
                        }
                        return WizardOutcome::None;
                    }
                    KeyCode::Char(']') => {
                        let (cur, total) = match &self.view {
                            WizardView::Backend {
                                backend_idx,
                                step_idx,
                                ..
                            } => (*step_idx, self.backends[*backend_idx].step_count()),
                            WizardView::Hub { .. } => return WizardOutcome::None,
                        };
                        return self.jump_step((cur + 1) % total, snap);
                    }
                    KeyCode::Char('[') => {
                        let (cur, total) = match &self.view {
                            WizardView::Backend {
                                backend_idx,
                                step_idx,
                                ..
                            } => (*step_idx, self.backends[*backend_idx].step_count()),
                            WizardView::Hub { .. } => return WizardOutcome::None,
                        };
                        return self.jump_step((cur + total - 1) % total, snap);
                    }
                    KeyCode::Left | KeyCode::Char('h') => {
                        if wide {
                            if let WizardView::Backend { focus, .. } = &mut self.view {
                                *focus = StepFocus::Rail;
                            }
                            return WizardOutcome::None;
                        }
                        let (cur, total) = match &self.view {
                            WizardView::Backend {
                                backend_idx,
                                step_idx,
                                ..
                            } => (*step_idx, self.backends[*backend_idx].step_count()),
                            WizardView::Hub { .. } => return WizardOutcome::None,
                        };
                        return self.jump_step((cur + total - 1) % total, snap);
                    }
                    KeyCode::Right | KeyCode::Char('l') => {
                        if wide && cur_focus == StepFocus::Rail {
                            if let WizardView::Backend {
                                focus, view_cache, ..
                            } = &mut self.view
                            {
                                *focus = if view_cache.field.is_some() {
                                    StepFocus::Input
                                } else {
                                    StepFocus::Actions
                                };
                            }
                            return WizardOutcome::None;
                        }
                        if !wide {
                            let (cur, total) = match &self.view {
                                WizardView::Backend {
                                    backend_idx,
                                    step_idx,
                                    ..
                                } => (*step_idx, self.backends[*backend_idx].step_count()),
                                WizardView::Hub { .. } => return WizardOutcome::None,
                            };
                            return self.jump_step((cur + 1) % total, snap);
                        }
                        return WizardOutcome::None;
                    }
                    KeyCode::Char('i') => {
                        if let WizardView::Backend {
                            focus, view_cache, ..
                        } = &mut self.view
                            && view_cache.field.is_some()
                        {
                            *focus = StepFocus::Input;
                            self.blink_epoch = Instant::now();
                        }
                        return WizardOutcome::None;
                    }
                    KeyCode::Char('y' | 'Y') => {
                        if let WizardView::Backend {
                            job: WizardJob::Failed(err),
                            ..
                        } = &self.view
                        {
                            return WizardOutcome::CopyText {
                                text: err.clone(),
                                label: "error details".to_string(),
                            };
                        }
                        if let WizardView::Backend { view_cache, .. } = &self.view
                            && let Some((_, snippet)) = &view_cache.code_snippet
                        {
                            return WizardOutcome::CopyText {
                                text: snippet.clone(),
                                label: snippet.clone(),
                            };
                        }
                        return WizardOutcome::None;
                    }
                    KeyCode::Char('b' | 'B') => return self.back_to_hub(snap),
                    KeyCode::Char('s' | 'S') => {
                        if let WizardView::Backend { view_cache, .. } = &self.view
                            && view_cache.can_skip
                        {
                            return self.execute_action(StepActionKind::SkipStep, snap);
                        }
                        return WizardOutcome::None;
                    }
                    KeyCode::Char('r' | 'R') => {
                        return self.trigger_retry(snap);
                    }
                    KeyCode::Delete | KeyCode::Backspace if cur_focus == StepFocus::Items => {
                        let eff = match &self.view {
                            WizardView::Backend {
                                items, view_cache, ..
                            } => items
                                .selected_index()
                                .and_then(|i| view_cache.items.get(i))
                                .and_then(|it| it.remove_effect.clone()),
                            WizardView::Hub { .. } => None,
                        };
                        if let Some(effect) = eff {
                            self.set_feedback(ColorRole::Ok, "✓ Removed folder");
                            return WizardOutcome::Effect(effect);
                        }
                        return WizardOutcome::None;
                    }
                    _ => {}
                }

                // Match action-declared single-char shortcut keys (`o`, `x`, `n`, etc.).
                if let KeyCode::Char(ch) = key.code {
                    let lower = ch.to_ascii_lowercase();
                    let matched = match &self.view {
                        WizardView::Backend { view_cache, .. } => view_cache
                            .actions
                            .iter()
                            .find(|a| a.enabled && a.key == Some(lower))
                            .map(|a| a.kind.clone()),
                        WizardView::Hub { .. } => None,
                    };
                    if let Some(kind) = matched {
                        return self.execute_action(kind, snap);
                    }
                }

                match cur_focus {
                    StepFocus::Rail => {
                        let (cur, total) = match &self.view {
                            WizardView::Backend {
                                backend_idx,
                                step_idx,
                                ..
                            } => (*step_idx, self.backends[*backend_idx].step_count()),
                            WizardView::Hub { .. } => return WizardOutcome::None,
                        };
                        match key.code {
                            KeyCode::Up | KeyCode::Char('k') => {
                                self.jump_step(cur.saturating_sub(1), snap)
                            }
                            KeyCode::Down | KeyCode::Char('j') => {
                                self.jump_step((cur + 1).min(total.saturating_sub(1)), snap)
                            }
                            KeyCode::Enter | KeyCode::Char(' ') => {
                                if let WizardView::Backend {
                                    focus, view_cache, ..
                                } = &mut self.view
                                {
                                    *focus = if view_cache.field.is_some() {
                                        StepFocus::Input
                                    } else {
                                        StepFocus::Actions
                                    };
                                }
                                WizardOutcome::None
                            }
                            _ => WizardOutcome::None,
                        }
                    }
                    StepFocus::Items => {
                        if matches!(key.code, KeyCode::Up | KeyCode::Char('k'))
                            && let WizardView::Backend {
                                items,
                                focus,
                                view_cache,
                                ..
                            } = &mut self.view
                            && items.selected_index().unwrap_or(0) == 0
                            && view_cache.field.is_some()
                        {
                            *focus = StepFocus::Input;
                            return WizardOutcome::None;
                        }
                        if matches!(key.code, KeyCode::Down | KeyCode::Char('j'))
                            && let WizardView::Backend {
                                items,
                                focus,
                                view_cache,
                                ..
                            } = &mut self.view
                            && items.selected_index().unwrap_or(0) + 1 >= view_cache.items.len()
                        {
                            *focus = StepFocus::Actions;
                            return WizardOutcome::None;
                        }
                        if let WizardView::Backend { items, .. } = &mut self.view {
                            let _ = items.handle(key, self.items_height.get(), design);
                        }
                        WizardOutcome::None
                    }
                    StepFocus::Actions => {
                        if matches!(key.code, KeyCode::Up | KeyCode::Char('k'))
                            && let WizardView::Backend {
                                actions,
                                focus,
                                view_cache,
                                ..
                            } = &mut self.view
                            && actions.selected_index().unwrap_or(0) == 0
                        {
                            if view_cache.items.iter().any(|i| i.remove_effect.is_some()) {
                                *focus = StepFocus::Items;
                                return WizardOutcome::None;
                            }
                            if view_cache.field.is_some() {
                                *focus = StepFocus::Input;
                                return WizardOutcome::None;
                            }
                        }
                        if key.code == KeyCode::Char(' ') {
                            let chosen = match &self.view {
                                WizardView::Backend {
                                    actions,
                                    view_cache,
                                    ..
                                } => actions
                                    .selected_index()
                                    .and_then(|i| view_cache.actions.get(i))
                                    .filter(|a| a.enabled)
                                    .map(|a| a.kind.clone()),
                                WizardView::Hub { .. } => None,
                            };
                            if let Some(kind) = chosen {
                                return self.execute_action(kind, snap);
                            }
                            return WizardOutcome::None;
                        }
                        let activated = if let WizardView::Backend { actions, .. } = &mut self.view
                        {
                            match actions.handle(key, self.actions_height.get(), design) {
                                ListAction::Activated(idx) => Some(idx),
                                _ => None,
                            }
                        } else {
                            None
                        };
                        if let Some(idx) = activated
                            && let WizardView::Backend { view_cache, .. } = &self.view
                            && let Some(act) = view_cache.actions.get(idx)
                            && act.enabled
                        {
                            return self.execute_action(act.kind.clone(), snap);
                        }
                        WizardOutcome::None
                    }
                    StepFocus::Input => WizardOutcome::None,
                }
            }
        }
    }

    fn trigger_retry(&mut self, snap: &SetupSnapshot) -> WizardOutcome {
        let retry_kind = match &self.view {
            WizardView::Backend { view_cache, .. } => view_cache
                .actions
                .iter()
                .find(|a| a.key == Some('r') || matches!(a.kind, StepActionKind::Dispatch { .. }))
                .map(|a| a.kind.clone()),
            WizardView::Hub { .. } => None,
        };
        if let Some(kind) = retry_kind {
            self.execute_action(kind, snap)
        } else {
            WizardOutcome::None
        }
    }

    pub fn handle_scroll(&mut self, up: bool, design: &Design) {
        let code = if up { KeyCode::Up } else { KeyCode::Down };
        let synth = KeyEvent::new(code, KeyModifiers::NONE);
        match &mut self.view {
            WizardView::Hub { list } => {
                let _ = list.handle(synth, self.hub_height.get(), design);
            }
            WizardView::Backend {
                focus,
                items,
                actions,
                ..
            } => match focus {
                StepFocus::Items => {
                    let _ = items.handle(synth, self.items_height.get(), design);
                }
                _ => {
                    let _ = actions.handle(synth, self.actions_height.get(), design);
                }
            },
        }
    }

    /// Pure layout calculation shared identically between `draw()` and `hit()`.
    fn compute_layout(&self, area: Rect, design: &Design) -> WizardLayout {
        let mut lay = WizardLayout {
            wide: area.width >= WIZARD_DUAL_PANE_MIN_WIDTH,
            ..WizardLayout::default()
        };
        match &self.view {
            WizardView::Hub { .. } => {
                if lay.wide {
                    let left_w = ((area.width as u32 * 40) / 100).clamp(32, 46) as u16;
                    let left_card = Rect::new(area.x, area.y, left_w, area.height);
                    let right_card = Rect::new(
                        area.x + left_w + 1,
                        area.y,
                        area.width.saturating_sub(left_w + 1),
                        area.height,
                    );
                    lay.hub_list = Rect::new(
                        left_card.x + 2,
                        left_card.y + 3,
                        left_card.width.saturating_sub(4),
                        left_card.height.saturating_sub(4),
                    );
                    lay.hub_preview = right_card;
                } else {
                    lay.hub_list = Rect::new(
                        area.x + 2,
                        area.y + 3,
                        area.width.saturating_sub(4),
                        area.height.saturating_sub(5),
                    );
                }
            }
            WizardView::Backend {
                view_cache, job, ..
            } => {
                if lay.wide {
                    let rail_w = 30u16.min(area.width / 3).max(24);
                    lay.rail_card = Rect::new(area.x, area.y, rail_w, area.height);
                    lay.rail_inner = Rect::new(
                        lay.rail_card.x + 2,
                        lay.rail_card.y + 1,
                        lay.rail_card.width.saturating_sub(4),
                        lay.rail_card.height.saturating_sub(2),
                    );
                    if lay.rail_inner.height >= 2 {
                        lay.rail_back = Rect::new(
                            lay.rail_inner.x,
                            lay.rail_inner.bottom().saturating_sub(1),
                            lay.rail_inner.width,
                            1,
                        );
                    }
                    lay.step_card = Rect::new(
                        area.x + rail_w + 1,
                        area.y,
                        area.width.saturating_sub(rail_w + 1),
                        area.height,
                    );
                } else {
                    let chip_h = design.row_stride();
                    lay.chips_bar = Rect::new(area.x, area.y, area.width, chip_h.min(area.height));
                    let back_w = 11u16.min(lay.chips_bar.width);
                    lay.chips_back = Rect::new(
                        lay.chips_bar.right().saturating_sub(back_w),
                        lay.chips_bar.y,
                        back_w,
                        lay.chips_bar.height,
                    );
                    lay.step_card = Rect::new(
                        area.x,
                        area.y + chip_h,
                        area.width,
                        area.height.saturating_sub(chip_h),
                    );
                }

                let inner = Rect::new(
                    lay.step_card.x + 2,
                    lay.step_card.y + 1,
                    lay.step_card.width.saturating_sub(4),
                    lay.step_card.height.saturating_sub(2),
                );
                lay.step_inner = inner;
                if inner.height == 0 || inner.width == 0 {
                    return lay;
                }

                let mut y = inner.y;
                let max_y = inner.bottom().saturating_sub(1); // reserve bottom row for feedback
                lay.feedback_row = Rect::new(inner.x, max_y, inner.width, 1);

                // Intro lines (1..=2 compact, up to 3 wide)
                let intro_cap = if lay.wide { 3 } else { 2 };
                let intro_lines = view_cache.intro.len().min(intro_cap) as u16;
                y = (y + intro_lines).min(max_y);

                // Optional code snippet strip (e.g. Redirect URI + Copy/Open pills)
                if view_cache.code_snippet.is_some() && y < max_y {
                    lay.snippet_row = Rect::new(inner.x, y, inner.width, 1);
                    let open_w = if view_cache.snippet_open_url.is_some() {
                        10u16
                    } else {
                        0
                    };
                    let copy_w = 10u16;
                    if inner.width >= copy_w + open_w + 18 {
                        if open_w > 0 {
                            lay.snippet_open =
                                Rect::new(inner.right().saturating_sub(open_w), y, open_w, 1);
                        }
                        lay.snippet_copy = Rect::new(
                            inner.right().saturating_sub(open_w + copy_w + 1),
                            y,
                            copy_w,
                            1,
                        );
                    }
                    y = (y + 2).min(max_y);
                } else if intro_lines > 0 && y < max_y {
                    y = (y + 1).min(max_y);
                }

                // Active job status banner (2 lines when Running/Failed/Succeeded)
                if !matches!(job, WizardJob::Idle) && y + 2 <= max_y {
                    y = (y + 3).min(max_y);
                }

                // Optional text input field (label + input row + 1 gap)
                if view_cache.field.is_some() && y + 2 <= max_y {
                    lay.input_label_y = Some(y);
                    lay.input_field = Rect::new(inner.x, y + 1, inner.width, 1);
                    y = (y + 3).min(max_y);
                }

                // Remaining vertical space split between `items` and `actions`
                let remaining = max_y.saturating_sub(y);
                let stride = design.row_stride();
                let items_n = view_cache.items.len() as u16;
                let actions_n = view_cache.actions.len() as u16;
                let min_actions = (actions_n.min(4) * stride).max(2).min(remaining);

                if items_n > 0 && remaining > min_actions + 1 {
                    let want_items =
                        (items_n * stride).min(remaining.saturating_sub(min_actions + 1));
                    lay.items_list = Rect::new(inner.x, y, inner.width, want_items);
                    y = (y + want_items + 1).min(max_y);
                }

                let act_h = max_y.saturating_sub(y);
                if act_h > 0 {
                    lay.actions_list = Rect::new(inner.x, y, inner.width, act_h);
                }
            }
        }
        lay
    }

    pub fn hit(&self, area: Rect, x: u16, y: u16, design: &Design) -> Option<usize> {
        let inside = |r: Rect| {
            r.width > 0 && r.height > 0 && x >= r.x && x < r.right() && y >= r.y && y < r.bottom()
        };
        let lay = self.compute_layout(area, design);
        match &self.view {
            WizardView::Hub { list } => {
                if inside(lay.hub_list) {
                    return list
                        .hit_row(lay.hub_list, x, y, design)
                        .map(|r| HIT_HUB_ROW_BASE + r);
                }
                None
            }
            WizardView::Backend {
                backend_idx,
                items,
                actions,
                ..
            } => {
                let step_count = self.backends[*backend_idx].step_count();
                if lay.wide {
                    if inside(lay.rail_back) {
                        return Some(HIT_BACK_TO_HUB);
                    }
                    if inside(lay.rail_inner) {
                        let stride = design.row_stride();
                        let start_y = lay.rail_inner.y + 1;
                        if y >= start_y {
                            let idx = ((y - start_y) / stride) as usize;
                            if idx < step_count {
                                return Some(HIT_STEP_BASE + idx);
                            }
                        }
                    }
                } else {
                    if inside(lay.chips_back) {
                        return Some(HIT_BACK_TO_HUB);
                    }
                    if inside(lay.chips_bar) {
                        let mut cx = lay.chips_bar.x + 1;
                        for idx in 0..step_count {
                            let (_, chip, _) = self.backends[*backend_idx]
                                .step_meta(idx, &SetupSnapshot::default());
                            let w = (chip.chars().count() as u16) + 4;
                            let chip_rect = Rect::new(cx, lay.chips_bar.y, w, lay.chips_bar.height);
                            if inside(chip_rect) {
                                return Some(HIT_STEP_BASE + idx);
                            }
                            cx = cx.saturating_add(w + 1);
                        }
                    }
                }

                if inside(lay.snippet_copy) {
                    return Some(HIT_SNIPPET_COPY);
                }
                if inside(lay.snippet_open) {
                    return Some(HIT_SNIPPET_OPEN);
                }
                if inside(lay.input_field) {
                    return Some(HIT_INPUT_FIELD);
                }
                if inside(lay.items_list) {
                    return items
                        .hit_row(lay.items_list, x, y, design)
                        .map(|r| HIT_ITEM_ROW_BASE + r);
                }
                if inside(lay.actions_list) {
                    return actions
                        .hit_row(lay.actions_list, x, y, design)
                        .map(|r| HIT_ACTION_ROW_BASE + r);
                }
                None
            }
        }
    }

    pub fn click(&mut self, code: usize, snap: &SetupSnapshot) -> WizardOutcome {
        if code == HIT_BACK_TO_HUB {
            return self.back_to_hub(snap);
        }
        if code == HIT_SNIPPET_COPY {
            if let WizardView::Backend { view_cache, .. } = &self.view
                && let Some((_, snippet)) = &view_cache.code_snippet
            {
                return WizardOutcome::CopyText {
                    text: snippet.clone(),
                    label: snippet.clone(),
                };
            }
            return WizardOutcome::None;
        }
        if code == HIT_SNIPPET_OPEN {
            if let WizardView::Backend { view_cache, .. } = &self.view
                && let Some(url) = &view_cache.snippet_open_url
            {
                return WizardOutcome::OpenUrl(url.clone());
            }
            return WizardOutcome::None;
        }
        if code == HIT_INPUT_FIELD {
            if let WizardView::Backend { focus, .. } = &mut self.view {
                *focus = StepFocus::Input;
                self.blink_epoch = Instant::now();
            }
            return WizardOutcome::None;
        }
        if (HIT_HUB_ROW_BASE..HIT_STEP_BASE).contains(&code) {
            let idx = code - HIT_HUB_ROW_BASE;
            if idx < self.backends.len() {
                self.enter_backend(idx, snap, None);
            }
            return WizardOutcome::None;
        }
        if (HIT_STEP_BASE..HIT_BACK_TO_HUB).contains(&code) {
            let idx = code - HIT_STEP_BASE;
            return self.jump_step(idx, snap);
        }
        if (HIT_ITEM_ROW_BASE..HIT_ACTION_ROW_BASE).contains(&code) {
            let idx = code - HIT_ITEM_ROW_BASE;
            if let WizardView::Backend { items, focus, .. } = &mut self.view {
                items.select_index(idx);
                *focus = StepFocus::Items;
            }
            return WizardOutcome::None;
        }
        if code >= HIT_ACTION_ROW_BASE {
            let idx = code - HIT_ACTION_ROW_BASE;
            let kind = if let WizardView::Backend {
                actions,
                focus,
                view_cache,
                ..
            } = &mut self.view
            {
                actions.select_index(idx);
                *focus = StepFocus::Actions;
                view_cache
                    .actions
                    .get(idx)
                    .filter(|a| a.enabled)
                    .map(|a| a.kind.clone())
            } else {
                None
            };
            if let Some(k) = kind {
                return self.execute_action(k, snap);
            }
        }
        WizardOutcome::None
    }

    pub fn draw(&mut self, area: Rect, buf: &mut Buffer, design: &Design, snap: &SetupSnapshot) {
        self.last_width.set(area.width);
        let lay = self.compute_layout(area, design);
        match &mut self.view {
            WizardView::Hub { list } => {
                if lay.wide {
                    let left_card = Rect::new(
                        area.x,
                        area.y,
                        lay.hub_preview.x.saturating_sub(area.x + 1),
                        area.height,
                    );
                    let inner = draw_card(buf, left_card, design, Some("Music services"), true);
                    if inner.height >= 2 {
                        let _ = put_trunc(
                            buf,
                            inner.x,
                            inner.y,
                            "Choose a service to configure:",
                            inner.width,
                            design.style(TextStyle::Dim),
                        );
                    }
                    self.hub_height.set(lay.hub_list.height);
                    list.render(lay.hub_list, buf, design, true);

                    let selected_idx = list
                        .selected_index()
                        .unwrap_or(0)
                        .min(self.backends.len().saturating_sub(1));
                    let backend = self.backends[selected_idx].as_ref();
                    let p_inner =
                        draw_card(buf, lay.hub_preview, design, Some(backend.title()), false);
                    Self::draw_hub_preview(p_inner, buf, design, backend, snap);
                } else {
                    let inner = draw_card(buf, area, design, Some("Music services"), true);
                    if inner.height >= 2 {
                        let _ = put_trunc(
                            buf,
                            inner.x,
                            inner.y,
                            "Choose a music service to set up or manage.",
                            inner.width,
                            design.style(TextStyle::Dim),
                        );
                    }
                    self.hub_height.set(lay.hub_list.height);
                    list.render(lay.hub_list, buf, design, true);
                    if inner.height >= 4 {
                        let hint = self
                            .feedback
                            .as_ref()
                            .map(|f| (f.tone, f.text.as_str()))
                            .unwrap_or((
                                ColorRole::Muted,
                                "Enter configures · r rescans · Esc closes",
                            ));
                        let _ = put_trunc(
                            buf,
                            inner.x,
                            inner.bottom().saturating_sub(1),
                            hint.1,
                            inner.width,
                            Style::default().fg(design.color(hint.0)),
                        );
                    }
                }
            }
            WizardView::Backend {
                backend_idx,
                step_idx,
                focus,
                input,
                validation,
                items,
                actions,
                job,
                skipped,
                view_cache,
            } => {
                let backend = self.backends[*backend_idx].as_ref();
                let step_count = backend.step_count();
                let step_num = *step_idx + 1;

                // 1. Navigation chrome: Left Step Rail (wide) or Compact Top Chips (< 84)
                if lay.wide {
                    let rail_title = format!("{} setup", backend.title());
                    let r_inner = draw_card(
                        buf,
                        lay.rail_card,
                        design,
                        Some(&rail_title),
                        *focus == StepFocus::Rail,
                    );
                    let stride = design.row_stride();
                    let mut ry = r_inner.y + 1;
                    for i in 0..step_count {
                        if ry >= lay.rail_back.y.saturating_sub(1) {
                            break;
                        }
                        let (label, _, raw_state) = backend.step_meta(i, snap);
                        let state = if skipped.contains(&i) && raw_state != StepState::Ready {
                            StepState::Skipped
                        } else {
                            raw_state
                        };
                        let active = i == *step_idx;
                        let sym = if active && state != StepState::Ready {
                            "●"
                        } else {
                            state.symbol()
                        };
                        let marker = if active { "┃" } else { " " };
                        let marker_style = if active {
                            Style::default()
                                .fg(design.color(ColorRole::Accent))
                                .add_modifier(Modifier::BOLD)
                        } else {
                            design.style(TextStyle::Dim)
                        };
                        let _ = put(buf, r_inner.x, ry, marker, 1, marker_style);
                        let line = format!(" {} {sym} {label}", i + 1);
                        let line_style = if active {
                            Style::default()
                                .fg(design.color(ColorRole::Accent))
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Self::state_style(state, design)
                        };
                        let _ = put_trunc(
                            buf,
                            r_inner.x + 1,
                            ry,
                            &line,
                            r_inner.width.saturating_sub(1),
                            line_style,
                        );
                        ry = ry.saturating_add(stride);
                    }
                    if lay.rail_back.height > 0 {
                        let sep_y = lay.rail_back.y.saturating_sub(1);
                        if sep_y > r_inner.y {
                            let rule = "─".repeat(r_inner.width as usize);
                            let _ = put_trunc(
                                buf,
                                r_inner.x,
                                sep_y,
                                &rule,
                                r_inner.width,
                                design.style(TextStyle::Dim),
                            );
                        }
                        let _ = put_trunc(
                            buf,
                            lay.rail_back.x,
                            lay.rail_back.y,
                            " ← All music services  [b]",
                            lay.rail_back.width,
                            design.style(TextStyle::Dim),
                        );
                    }
                } else if lay.chips_bar.height > 0 {
                    let mut cx = lay.chips_bar.x + 1;
                    for i in 0..step_count {
                        let (_, chip, raw_state) = backend.step_meta(i, snap);
                        let state = if skipped.contains(&i) && raw_state != StepState::Ready {
                            StepState::Skipped
                        } else {
                            raw_state
                        };
                        let active = i == *step_idx;
                        let sym = if active && state != StepState::Ready {
                            "●"
                        } else {
                            state.symbol()
                        };
                        let text = format!(" {}{sym}{chip} ", i + 1);
                        let w = text.chars().count() as u16;
                        if cx + w >= lay.chips_back.x {
                            break;
                        }
                        let style = if active {
                            Style::default()
                                .bg(design.color(ColorRole::Selection))
                                .fg(design.color(ColorRole::SelectionText))
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default()
                                .bg(design.color(ColorRole::Bg))
                                .fg(design.color(ColorRole::Muted))
                        };
                        let _ = put_trunc(buf, cx, lay.chips_bar.y, &text, w, style);
                        cx = cx.saturating_add(w + 1);
                    }
                    let _ = put_trunc(
                        buf,
                        lay.chips_back.x,
                        lay.chips_back.y,
                        "← Services",
                        lay.chips_back.width,
                        design.style(TextStyle::Dim),
                    );
                }

                // 2. Step detail card
                let card_title = if lay.wide {
                    format!("Step {step_num} of {step_count} · {}", view_cache.title)
                } else {
                    format!("Step {step_num} · {}", view_cache.title)
                };
                let inner = draw_card(
                    buf,
                    lay.step_card,
                    design,
                    Some(&card_title),
                    *focus != StepFocus::Rail,
                );
                if inner.height == 0 || inner.width == 0 {
                    return;
                }

                // Intro lines
                let intro_cap = if lay.wide { 3 } else { 2 };
                let mut y = inner.y;
                for line in view_cache.intro.iter().take(intro_cap) {
                    if y >= lay.feedback_row.y {
                        break;
                    }
                    let _ = put_trunc(
                        buf,
                        inner.x,
                        y,
                        line,
                        inner.width,
                        design.style(TextStyle::Body),
                    );
                    y += 1;
                }

                // Optional copyable code snippet row (e.g. Redirect URI)
                if let Some((label, snippet)) = &view_cache.code_snippet
                    && lay.snippet_row.height > 0
                {
                    let text_w = if lay.snippet_copy.width > 0 {
                        lay.snippet_copy.x.saturating_sub(lay.snippet_row.x + 1)
                    } else {
                        lay.snippet_row.width
                    };
                    let snippet_line = format!("{label}: {snippet}");
                    let _ = put_trunc(
                        buf,
                        lay.snippet_row.x,
                        lay.snippet_row.y,
                        &snippet_line,
                        text_w,
                        Style::default()
                            .fg(design.color(ColorRole::AccentAlt))
                            .add_modifier(Modifier::BOLD),
                    );
                    if lay.snippet_copy.width > 0 {
                        let _ = put_trunc(
                            buf,
                            lay.snippet_copy.x,
                            lay.snippet_copy.y,
                            "[y] Copy",
                            lay.snippet_copy.width,
                            Style::default().fg(design.color(ColorRole::Accent)),
                        );
                    }
                    if lay.snippet_open.width > 0 {
                        let _ = put_trunc(
                            buf,
                            lay.snippet_open.x,
                            lay.snippet_open.y,
                            "[o] Open",
                            lay.snippet_open.width,
                            Style::default().fg(design.color(ColorRole::Accent)),
                        );
                    }
                    y = lay.snippet_row.y + 2;
                } else if !view_cache.intro.is_empty() {
                    y = y.saturating_add(1);
                }

                // Live job status band (Running spinner / Succeeded / Failed)
                if !matches!(job, WizardJob::Idle) && y + 1 < lay.feedback_row.y {
                    match job {
                        WizardJob::Running {
                            label,
                            started_at,
                            timeout_secs,
                        } => {
                            let sp = BRAILLE_SPINNER[self.spinner_idx % BRAILLE_SPINNER.len()];
                            let elapsed = started_at.elapsed().as_secs();
                            let timer = if *timeout_secs > 0 {
                                format!("{elapsed}s / {timeout_secs}s")
                            } else {
                                format!("{elapsed}s")
                            };
                            let timer_w = timer.chars().count() as u16;
                            let _ = put_trunc(
                                buf,
                                inner.x,
                                y,
                                &format!("{sp} {label}"),
                                inner.width.saturating_sub(timer_w + 2),
                                Style::default()
                                    .fg(design.color(ColorRole::AccentAlt))
                                    .add_modifier(Modifier::BOLD),
                            );
                            if inner.width > timer_w + 4 {
                                let _ = put(
                                    buf,
                                    inner.right().saturating_sub(timer_w),
                                    y,
                                    &timer,
                                    timer_w,
                                    design.style(TextStyle::Dim),
                                );
                            }
                            let _ = put_trunc(
                                buf,
                                inner.x + 2,
                                y + 1,
                                "Complete the prompt in your browser — Cassette connects automatically (Esc cancels).",
                                inner.width.saturating_sub(2),
                                design.style(TextStyle::Dim),
                            );
                        }
                        WizardJob::Succeeded(msg) => {
                            let _ = put_trunc(
                                buf,
                                inner.x,
                                y,
                                &format!("✓ {msg}"),
                                inner.width,
                                Style::default()
                                    .fg(design.color(ColorRole::Ok))
                                    .add_modifier(Modifier::BOLD),
                            );
                        }
                        WizardJob::Failed(err) => {
                            let _ = put_trunc(
                                buf,
                                inner.x,
                                y,
                                &format!("✕ {err}"),
                                inner.width,
                                Style::default()
                                    .fg(design.color(ColorRole::Danger))
                                    .add_modifier(Modifier::BOLD),
                            );
                            let _ = put_trunc(
                                buf,
                                inner.x + 2,
                                y + 1,
                                "Press r to retry, 1 to check Client ID, or ^Y to copy error.",
                                inner.width.saturating_sub(2),
                                design.style(TextStyle::Dim),
                            );
                        }
                        WizardJob::Idle => {}
                    }
                }

                // Optional input field (uses ColorRole::Bg inside Surface card per Invariant 9!)
                if let (Some(field), Some(label_y)) = (&view_cache.field, lay.input_label_y) {
                    let _ = put_trunc(
                        buf,
                        inner.x,
                        label_y,
                        field.label,
                        inner.width / 2,
                        Style::default()
                            .fg(design.color(if *focus == StepFocus::Input {
                                ColorRole::Accent
                            } else {
                                ColorRole::Text
                            }))
                            .add_modifier(Modifier::BOLD),
                    );
                    if let Some(msg) = validation.message() {
                        let (sym, role) = match validation {
                            Validation::Valid(_) => ("✓ ", ColorRole::Ok),
                            Validation::Warning(_) => ("⚠ ", ColorRole::Warn),
                            Validation::Invalid(_) => ("✕ ", ColorRole::Danger),
                            Validation::Empty => ("", ColorRole::Muted),
                        };
                        let badge = format!("{sym}{msg}");
                        let bw = (badge.chars().count() as u16).min(inner.width / 2);
                        let _ = put_trunc(
                            buf,
                            inner.right().saturating_sub(bw),
                            label_y,
                            &badge,
                            bw,
                            Style::default().fg(design.color(role)),
                        );
                    }
                    let blink_on = design.reduced_motion()
                        || (self.blink_epoch.elapsed().as_millis() / 500).is_multiple_of(2);
                    if field.kind == FieldKind::Secret && !input.text().is_empty() {
                        let mut masked = Input::new();
                        masked.set("•".repeat(input.text().chars().count()));
                        masked.render_field(
                            lay.input_field,
                            buf,
                            design,
                            field.placeholder,
                            *focus == StepFocus::Input,
                            blink_on,
                            ColorRole::Bg,
                            TextStyle::Body,
                        );
                    } else {
                        input.render_field(
                            lay.input_field,
                            buf,
                            design,
                            field.placeholder,
                            *focus == StepFocus::Input,
                            blink_on,
                            ColorRole::Bg,
                            TextStyle::Body,
                        );
                    }
                }

                // Optional checklist / managed folder items
                if lay.items_list.height > 0 {
                    self.items_height.set(lay.items_list.height);
                    items.render(lay.items_list, buf, design, *focus == StepFocus::Items);
                }

                // Step action buttons list
                if lay.actions_list.height > 0 {
                    self.actions_height.set(lay.actions_list.height);
                    actions.render(lay.actions_list, buf, design, *focus == StepFocus::Actions);
                }

                // Bottom feedback row
                if let Some(fb) = &self.feedback
                    && lay.feedback_row.height > 0
                {
                    let _ = put_trunc(
                        buf,
                        lay.feedback_row.x,
                        lay.feedback_row.y,
                        &fb.text,
                        lay.feedback_row.width,
                        Style::default().fg(design.color(fb.tone)),
                    );
                }
            }
        }
    }

    fn draw_hub_preview(
        area: Rect,
        buf: &mut Buffer,
        design: &Design,
        backend: &dyn SetupBackend,
        snap: &SetupSnapshot,
    ) {
        if area.height < 4 || area.width < 12 {
            return;
        }
        let mut y = area.y;
        let _ = put_trunc(
            buf,
            area.x,
            y,
            backend.subtitle(),
            area.width,
            design.style(TextStyle::Body),
        );
        y += 2;

        let count = backend.step_count();
        let done = (0..count)
            .filter(|&i| backend.step_meta(i, snap).2 == StepState::Ready)
            .count();
        let progress = format!("Setup progress · {done} of {count} steps ready");
        let _ = put_trunc(
            buf,
            area.x,
            y,
            &progress,
            area.width,
            Style::default()
                .fg(design.color(ColorRole::Accent))
                .add_modifier(Modifier::BOLD),
        );
        y += 1;

        let rule = "─".repeat(area.width as usize);
        let _ = put_trunc(
            buf,
            area.x,
            y,
            &rule,
            area.width,
            design.style(TextStyle::Dim),
        );
        y += 1;

        for i in 0..count {
            if y >= area.bottom().saturating_sub(4) {
                break;
            }
            let (label, _, state) = backend.step_meta(i, snap);
            let line = format!("  {}  {}  {label}", i + 1, state.symbol());
            let _ = put_trunc(
                buf,
                area.x,
                y,
                &line,
                area.width,
                Self::state_style(state, design),
            );
            y += 1;
        }

        if y + 3 < area.bottom() {
            y += 1;
            let _ = put_trunc(
                buf,
                area.x,
                y,
                "Privacy & security",
                area.width,
                Style::default()
                    .fg(design.color(ColorRole::Text))
                    .add_modifier(Modifier::BOLD),
            );
            y += 1;
            let _ = put_trunc(
                buf,
                area.x,
                y,
                backend.security_note(),
                area.width,
                design.style(TextStyle::Dim),
            );
        }

        let cta = format!("▸ [Enter] Configure {}", backend.title());
        let _ = put_trunc(
            buf,
            area.x,
            area.bottom().saturating_sub(1),
            &cta,
            area.width,
            Style::default()
                .fg(design.color(ColorRole::Accent))
                .add_modifier(Modifier::BOLD),
        );
    }

    fn state_style(state: StepState, design: &Design) -> Style {
        match state {
            StepState::Ready => Style::default().fg(design.color(ColorRole::Ok)),
            StepState::Warning => Style::default().fg(design.color(ColorRole::Warn)),
            StepState::Blocked => Style::default().fg(design.color(ColorRole::Danger)),
            StepState::Pending | StepState::Optional | StepState::Skipped => {
                design.style(TextStyle::Dim)
            }
        }
    }
}
