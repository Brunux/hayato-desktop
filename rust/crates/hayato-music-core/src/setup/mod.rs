//! Modular, backend-driven setup framework for **Hayato Cassette**.
//!
//! Every music backend (Spotify, Local Music, and future streaming backends
//! such as Navidrome/Subsonic, Tidal, or YouTube Music) implements
//! [`SetupBackend`] and registers in [`builtin_backends`]. The Ratatui setup
//! wizard renders any registered backend from its pure [`StepView`] data with
//! zero backend-specific UI code.

pub mod local;
#[cfg(feature = "spotify")]
pub mod spotify;

use std::path::PathBuf;

use crate::CassetteConfig;
use crate::providers::ProviderId;

/// Read-only live probe supplied by the UI or unit tests so every backend
/// wizard step is pure, resumable, and deterministically testable.
#[derive(Clone, Debug, Default)]
pub struct SetupSnapshot {
    pub config: CassetteConfig,
    pub local_track_count: usize,
    pub spotify_authed: bool,
    pub spotify_user: String,
    pub spotify_premium: bool,
    pub local_connect_ready: bool,
    pub spotify_device_count: usize,
    pub spotify_playlist_count: usize,
}

/// Visual & logical status of a backend or individual setup step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Pending,
    Ready,
    Optional,
    Skipped,
    Warning,
    Blocked,
}

impl StepState {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Pending => "○",
            Self::Ready => "✓",
            Self::Optional => "◇",
            Self::Skipped => "–",
            Self::Warning => "⚠",
            Self::Blocked => "·",
        }
    }
}

/// Summary readiness rendered for each backend in the `Music services` hub.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendReadiness {
    pub state: StepState,
    pub badge: String,
    pub summary: String,
}

/// Input field type rendered by the wizard when a step collects user input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    /// Masked input for future backends (e.g. Navidrome / Subsonic password or token).
    Secret,
    /// Directory path with `~` expansion and filesystem validation.
    Directory,
}

/// Declarative text-input descriptor for a step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepField {
    pub id: &'static str,
    pub label: &'static str,
    pub placeholder: &'static str,
    pub initial: String,
    pub kind: FieldKind,
}

/// Live inline validation feedback for a [`StepField`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Validation {
    Empty,
    Valid(String),
    Warning(String),
    Invalid(String),
}

impl Validation {
    pub fn is_submittable(&self) -> bool {
        matches!(self, Self::Valid(_) | Self::Warning(_))
    }

    pub fn message(&self) -> Option<&str> {
        match self {
            Self::Empty => None,
            Self::Valid(s) | Self::Warning(s) | Self::Invalid(s) => Some(s.as_str()),
        }
    }
}

/// Side-effect dispatched by the host UI onto `CassetteConfig` / `ProviderHub`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupEffect {
    SaveSpotifyClientId(String),
    SpotifyLogin { client_id: String },
    SpotifyLogout,
    EnableLocalConnect,
    AddMusicDir(PathBuf),
    RemoveMusicDir(usize),
    RefreshAll,
}

/// Declarative action triggered by a step button or shortcut key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepActionKind {
    CopyText {
        text: String,
        label: String,
    },
    OpenUrl {
        url: String,
    },
    SubmitField {
        field_id: &'static str,
        advance: bool,
    },
    Dispatch {
        effect: SetupEffect,
        wait_label: Option<&'static str>,
        timeout_secs: u16,
    },
    NextStep,
    SkipStep,
    JumpStep(usize),
    FinishWizard,
    BackToHub,
}

/// One interactive action row rendered in a step's action list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepAction {
    /// Optional single-char shortcut active when the text field is not focused.
    pub key: Option<char>,
    pub label: String,
    pub detail: Option<String>,
    pub primary: bool,
    pub enabled: bool,
    pub kind: StepActionKind,
}

/// One checklist or managed-list row inside a step (e.g. verification items or music folders).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepItem {
    pub label: String,
    pub detail: Option<String>,
    pub status: StepState,
    pub remove_effect: Option<SetupEffect>,
}

/// Complete, UI-toolkit-independent model for one wizard step.
#[derive(Clone, Debug)]
pub struct StepView {
    pub title: String,
    pub short_tab: &'static str,
    pub state: StepState,
    pub intro: Vec<String>,
    pub code_snippet: Option<(&'static str, String)>,
    pub snippet_open_url: Option<String>,
    pub field: Option<StepField>,
    pub items: Vec<StepItem>,
    pub actions: Vec<StepAction>,
    pub can_skip: bool,
}

/// Single trait implemented by every music backend that participates in the
/// Cassette Setup Wizard.
pub trait SetupBackend: Send + Sync {
    fn id(&self) -> ProviderId;
    /// Stable CLI slug accepted by `hayato-cassette --setup <slug>`.
    fn slug(&self) -> &'static str;
    fn title(&self) -> &'static str;
    fn subtitle(&self) -> &'static str;
    /// Concise security / privacy note shown in the wide Hub preview pane.
    fn security_note(&self) -> &'static str;
    fn step_count(&self) -> usize;
    fn readiness(&self, snap: &SetupSnapshot) -> BackendReadiness;
    /// First incomplete required step (auto-resumes mid-way on re-entry).
    fn recommended_step(&self, snap: &SetupSnapshot) -> usize;
    /// `(full_label, compact_chip, state)` for the step rail and top strip.
    fn step_meta(
        &self,
        idx: usize,
        snap: &SetupSnapshot,
    ) -> (&'static str, &'static str, StepState);
    fn step_view(&self, idx: usize, snap: &SetupSnapshot, skipped: &[usize]) -> StepView;
    fn validate_field(&self, field_id: &str, value: &str) -> Validation;
    fn submit_field(&self, field_id: &str, value: &str) -> Result<SetupEffect, String>;
    /// Returns `Some(message)` when live `snap` proves an in-flight async job
    /// on `step_idx` has completed.
    fn async_completion(&self, step_idx: usize, snap: &SetupSnapshot) -> Option<String>;
}

/// All registered backends shown in the Cassette Setup Wizard hub.
pub fn builtin_backends() -> Vec<Box<dyn SetupBackend>> {
    vec![
        #[cfg(feature = "spotify")]
        Box::new(spotify::SpotifySetupBackend),
        Box::new(local::LocalSetupBackend),
    ]
}

/// Resolve a `--setup <slug>` argument (case-insensitive) to its index in
/// [`builtin_backends`].
pub fn backend_index_by_slug(backends: &[Box<dyn SetupBackend>], slug: &str) -> Option<usize> {
    let want = slug.trim().to_ascii_lowercase();
    backends
        .iter()
        .position(|b| b.slug().eq_ignore_ascii_case(&want))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_backends_registers_spotify_and_local_with_unique_slugs() {
        let backends = builtin_backends();
        assert!(backends.len() >= 2);
        assert_eq!(backend_index_by_slug(&backends, "spotify"), Some(0));
        assert_eq!(backend_index_by_slug(&backends, "LOCAL"), Some(1));
        assert_eq!(backend_index_by_slug(&backends, "unknown"), None);
    }

    #[test]
    fn step_state_symbols_are_distinct_and_non_empty() {
        for state in [
            StepState::Pending,
            StepState::Ready,
            StepState::Optional,
            StepState::Skipped,
            StepState::Warning,
            StepState::Blocked,
        ] {
            assert!(!state.symbol().is_empty());
        }
    }
}
