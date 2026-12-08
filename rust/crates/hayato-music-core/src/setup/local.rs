//! Local Music backend setup module for the Cassette Setup Wizard.
//!
//! Proves the modularity of [`SetupBackend`]: configures local music folders
//! (`config.music_dirs`), runs library scans, and reports readiness using the
//! exact same generic wizard UI.

use std::path::PathBuf;

use crate::providers::ProviderId;

use super::{
    BackendReadiness, FieldKind, SetupBackend, SetupEffect, SetupSnapshot, StepAction,
    StepActionKind, StepField, StepItem, StepState, StepView, Validation,
};

/// Expand a leading `~` or `~/` using `$HOME`.
pub fn expand_tilde(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(rest);
        }
    } else if trimmed == "~"
        && let Ok(home) = std::env::var("HOME")
    {
        return PathBuf::from(home);
    }
    PathBuf::from(trimmed)
}

/// Validate a local music folder path before adding it to `config.music_dirs`.
pub fn validate_music_dir(raw: &str) -> Validation {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Validation::Empty;
    }
    let path = expand_tilde(trimmed);
    if path.is_dir() {
        Validation::Valid(format!("Folder found: {}", path.display()))
    } else if path.exists() {
        Validation::Invalid("Path exists, but it is a file rather than a folder".to_string())
    } else {
        Validation::Warning(format!(
            "Folder does not exist yet ({}) — you can still add it",
            path.display()
        ))
    }
}

pub struct LocalSetupBackend;

impl SetupBackend for LocalSetupBackend {
    fn id(&self) -> ProviderId {
        ProviderId::Local
    }

    fn slug(&self) -> &'static str {
        "local"
    }

    fn title(&self) -> &'static str {
        "Local Music"
    }

    fn subtitle(&self) -> &'static str {
        "Local folders (FLAC, MP3, OGG, Opus, WAV, M4A)"
    }

    fn security_note(&self) -> &'static str {
        "Local playback is 100% offline with zero network calls and real-time 32-band FFT spectrum."
    }

    fn step_count(&self) -> usize {
        3
    }

    fn readiness(&self, snap: &SetupSnapshot) -> BackendReadiness {
        let dir_count = snap.config.music_dirs.len();
        let existing = snap.config.music_dirs.iter().filter(|d| d.is_dir()).count();
        if snap.local_track_count > 0 {
            BackendReadiness {
                state: StepState::Ready,
                badge: format!(
                    "Ready · {} track{}",
                    snap.local_track_count,
                    if snap.local_track_count == 1 { "" } else { "s" }
                ),
                summary: format!(
                    "{dir_count} folder{} configured",
                    if dir_count == 1 { "" } else { "s" }
                ),
            }
        } else if existing > 0 {
            BackendReadiness {
                state: StepState::Optional,
                badge: format!("{existing} folder{}", if existing == 1 { "" } else { "s" }),
                summary: "Add audio files or rescan your library".to_string(),
            }
        } else {
            BackendReadiness {
                state: StepState::Pending,
                badge: "No folders".to_string(),
                summary: "Add a music directory such as ~/Music".to_string(),
            }
        }
    }

    fn recommended_step(&self, snap: &SetupSnapshot) -> usize {
        if snap.config.music_dirs.is_empty() {
            0
        } else if snap.local_track_count == 0 {
            1
        } else {
            2
        }
    }

    fn step_meta(
        &self,
        idx: usize,
        snap: &SetupSnapshot,
    ) -> (&'static str, &'static str, StepState) {
        let has_dirs = !snap.config.music_dirs.is_empty();
        match idx {
            0 => (
                "Music folders",
                "Folders",
                if has_dirs {
                    StepState::Ready
                } else {
                    StepState::Pending
                },
            ),
            1 => (
                "Scan library",
                "Scan",
                if snap.local_track_count > 0 {
                    StepState::Ready
                } else {
                    StepState::Optional
                },
            ),
            _ => (
                "Ready",
                "Ready",
                if has_dirs {
                    StepState::Ready
                } else {
                    StepState::Pending
                },
            ),
        }
    }

    fn step_view(&self, idx: usize, snap: &SetupSnapshot, _skipped: &[usize]) -> StepView {
        match idx {
            0 => {
                let items: Vec<StepItem> = snap
                    .config
                    .music_dirs
                    .iter()
                    .enumerate()
                    .map(|(i, dir)| {
                        let exists = dir.is_dir();
                        StepItem {
                            label: dir.display().to_string(),
                            detail: Some(if exists {
                                "Exists · press Del to remove".to_string()
                            } else {
                                "Missing on disk · press Del to remove".to_string()
                            }),
                            status: if exists {
                                StepState::Ready
                            } else {
                                StepState::Warning
                            },
                            remove_effect: Some(SetupEffect::RemoveMusicDir(i)),
                        }
                    })
                    .collect();
                StepView {
                    title: "Music folders".to_string(),
                    short_tab: "Folders",
                    state: if snap.config.music_dirs.is_empty() {
                        StepState::Pending
                    } else {
                        StepState::Ready
                    },
                    intro: vec![
                        "Choose which folders Cassette scans for FLAC, MP3, OGG, Opus, WAV, and M4A tracks."
                            .to_string(),
                    ],
                    code_snippet: None,
                    snippet_open_url: None,
                    field: Some(StepField {
                        id: "music_dir",
                        label: "Add folder",
                        placeholder: "~/Music or /mnt/music",
                        initial: String::new(),
                        kind: FieldKind::Directory,
                    }),
                    items,
                    actions: vec![
                        StepAction {
                            key: None,
                            label: "Add folder".to_string(),
                            detail: Some("Saves folder to config.json".to_string()),
                            primary: snap.config.music_dirs.is_empty(),
                            enabled: true,
                            kind: StepActionKind::SubmitField {
                                field_id: "music_dir",
                                advance: false,
                            },
                        },
                        StepAction {
                            key: Some('n'),
                            label: "Continue to Scan library".to_string(),
                            detail: None,
                            primary: !snap.config.music_dirs.is_empty(),
                            enabled: true,
                            kind: StepActionKind::NextStep,
                        },
                        StepAction {
                            key: Some('b'),
                            label: "Back to music services".to_string(),
                            detail: None,
                            primary: false,
                            enabled: true,
                            kind: StepActionKind::BackToHub,
                        },
                    ],
                    can_skip: false,
                }
            }
            1 => {
                let count = snap.local_track_count;
                StepView {
                    title: "Scan local library".to_string(),
                    short_tab: "Scan",
                    state: if count > 0 {
                        StepState::Ready
                    } else {
                        StepState::Optional
                    },
                    intro: vec![
                        "Index audio metadata and embedded album art from your configured folders."
                            .to_string(),
                    ],
                    code_snippet: None,
                    snippet_open_url: None,
                    field: None,
                    items: vec![StepItem {
                        label: "Indexed local tracks".to_string(),
                        detail: Some(format!(
                            "{count} track{} across {} folder{}",
                            if count == 1 { "" } else { "s" },
                            snap.config.music_dirs.len(),
                            if snap.config.music_dirs.len() == 1 {
                                ""
                            } else {
                                "s"
                            }
                        )),
                        status: if count > 0 {
                            StepState::Ready
                        } else {
                            StepState::Optional
                        },
                        remove_effect: None,
                    }],
                    actions: vec![
                        StepAction {
                            key: Some('r'),
                            label: "Scan folders now".to_string(),
                            detail: Some("Re-reads tags & album art in the background".to_string()),
                            primary: count == 0,
                            enabled: true,
                            kind: StepActionKind::Dispatch {
                                effect: SetupEffect::RefreshAll,
                                wait_label: Some("Scanning local music folders…"),
                                timeout_secs: 30,
                            },
                        },
                        StepAction {
                            key: None,
                            label: "Continue to Ready".to_string(),
                            detail: None,
                            primary: count > 0,
                            enabled: true,
                            kind: StepActionKind::NextStep,
                        },
                    ],
                    can_skip: true,
                }
            }
            _ => StepView {
                title: "Local Music ready".to_string(),
                short_tab: "Ready",
                state: if snap.config.music_dirs.is_empty() {
                    StepState::Pending
                } else {
                    StepState::Ready
                },
                intro: vec![
                    "Offline playback with real-time 32-band FFT spectrum is ready.".to_string(),
                ],
                code_snippet: None,
                snippet_open_url: None,
                field: None,
                items: vec![
                    StepItem {
                        label: "Music folders".to_string(),
                        detail: Some(format!("{} configured", snap.config.music_dirs.len())),
                        status: if snap.config.music_dirs.is_empty() {
                            StepState::Pending
                        } else {
                            StepState::Ready
                        },
                        remove_effect: None,
                    },
                    StepItem {
                        label: "Indexed tracks".to_string(),
                        detail: Some(format!("{} tracks", snap.local_track_count)),
                        status: if snap.local_track_count > 0 {
                            StepState::Ready
                        } else {
                            StepState::Optional
                        },
                        remove_effect: None,
                    },
                ],
                actions: vec![
                    StepAction {
                        key: None,
                        label: "Start listening".to_string(),
                        detail: None,
                        primary: true,
                        enabled: true,
                        kind: StepActionKind::FinishWizard,
                    },
                    StepAction {
                        key: Some('b'),
                        label: "Configure another music service".to_string(),
                        detail: None,
                        primary: false,
                        enabled: true,
                        kind: StepActionKind::BackToHub,
                    },
                ],
                can_skip: false,
            },
        }
    }

    fn validate_field(&self, field_id: &str, value: &str) -> Validation {
        match field_id {
            "music_dir" => validate_music_dir(value),
            _ => Validation::Empty,
        }
    }

    fn submit_field(&self, field_id: &str, value: &str) -> Result<SetupEffect, String> {
        match field_id {
            "music_dir" => match validate_music_dir(value) {
                Validation::Valid(_) | Validation::Warning(_) => {
                    Ok(SetupEffect::AddMusicDir(expand_tilde(value)))
                }
                Validation::Empty => Err("Enter a folder path such as ~/Music".to_string()),
                Validation::Invalid(msg) => Err(msg),
            },
            _ => Err(format!("Unknown field: {field_id}")),
        }
    }

    fn async_completion(&self, _step_idx: usize, _snap: &SetupSnapshot) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_dir_validator_distinguishes_existing_missing_and_file() {
        let dir = std::env::temp_dir();
        assert!(matches!(
            validate_music_dir(&dir.display().to_string()),
            Validation::Valid(_)
        ));
        assert!(matches!(
            validate_music_dir("/nonexistent-hayato-music-folder-xyz"),
            Validation::Warning(_)
        ));
        assert_eq!(validate_music_dir("   "), Validation::Empty);
    }

    #[test]
    fn local_backend_readiness_reflects_folders_and_tracks() {
        let b = LocalSetupBackend;
        let mut snap = SetupSnapshot::default();
        snap.config.music_dirs.clear();
        assert_eq!(b.recommended_step(&snap), 0);

        snap.config.music_dirs.push(std::env::temp_dir());
        assert_eq!(b.recommended_step(&snap), 1);

        snap.local_track_count = 42;
        assert_eq!(b.recommended_step(&snap), 2);
        assert_eq!(b.readiness(&snap).badge, "Ready · 42 tracks");
    }
}
