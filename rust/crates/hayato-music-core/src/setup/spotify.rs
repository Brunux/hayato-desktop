//! Spotify backend setup module for the Cassette Setup Wizard.
//!
//! Guides the user cleanly through Spotify's 4 real-world setup steps:
//! 1. Developer app & Client ID (copyable Redirect URI + 32-hex validation)
//! 2. Browser PKCE sign-in (`127.0.0.1:8898/callback`)
//! 3. Optional This Device audio (`librespot` Connect receiver, zero daemon when closed)
//! 4. Live verification & summary checklist

use crate::providers::ProviderId;
use crate::spotify::REDIRECT_URI;

use super::{
    BackendReadiness, FieldKind, SetupBackend, SetupEffect, SetupSnapshot, StepAction,
    StepActionKind, StepField, StepItem, StepState, StepView, Validation,
};

pub const SPOTIFY_DASHBOARD_URL: &str = "https://developer.spotify.com/dashboard";

/// Validate a Spotify Developer Dashboard Client ID (32 ASCII hex characters).
pub fn validate_spotify_client_id(raw: &str) -> Validation {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Validation::Empty;
    }
    let bad_char = trimmed.chars().find(|c| !c.is_ascii_hexdigit());
    if let Some(ch) = bad_char {
        return Validation::Invalid(format!("Client ID must be hexadecimal (unexpected '{ch}')"));
    }
    let len = trimmed.len();
    if len != 32 {
        return Validation::Invalid(format!("Expected 32 hex chars (got {len})"));
    }
    Validation::Valid("Valid 32-hex Client ID".to_string())
}

pub fn has_valid_client_id(snap: &SetupSnapshot) -> bool {
    matches!(
        validate_spotify_client_id(&snap.config.spotify_client_id),
        Validation::Valid(_)
    )
}

fn masked_client_id(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 10 {
        format!("{}…{}", &trimmed[..4], &trimmed[trimmed.len() - 4..])
    } else if trimmed.is_empty() {
        "Not set".to_string()
    } else {
        trimmed.to_string()
    }
}

pub struct SpotifySetupBackend;

impl SetupBackend for SpotifySetupBackend {
    fn id(&self) -> ProviderId {
        ProviderId::Spotify
    }

    fn slug(&self) -> &'static str {
        "spotify"
    }

    fn title(&self) -> &'static str {
        "Spotify"
    }

    fn subtitle(&self) -> &'static str {
        "Streaming, playlists & This Device Connect audio"
    }

    fn security_note(&self) -> &'static str {
        "Tokens stay 0600 in ~/.config/hayato/cassette/. No LAN listener opens unless you opt into This Device audio in Step 3."
    }

    fn step_count(&self) -> usize {
        4
    }

    fn readiness(&self, snap: &SetupSnapshot) -> BackendReadiness {
        let cid_ok = has_valid_client_id(snap);
        let done_required = usize::from(cid_ok) + usize::from(snap.spotify_authed);
        let done_all = done_required + usize::from(snap.local_connect_ready);

        if cid_ok && snap.spotify_authed && snap.local_connect_ready {
            BackendReadiness {
                state: StepState::Ready,
                badge: "Ready".to_string(),
                summary: format!("{} · This Device active", snap.spotify_user),
            }
        } else if cid_ok && snap.spotify_authed {
            let tier = if snap.spotify_premium {
                "Premium"
            } else {
                "Free"
            };
            BackendReadiness {
                state: if snap.spotify_premium {
                    StepState::Ready
                } else {
                    StepState::Warning
                },
                badge: format!("Linked · {tier}"),
                summary: format!("{} · remote speakers ready", snap.spotify_user),
            }
        } else if done_all > 0 {
            BackendReadiness {
                state: StepState::Pending,
                badge: format!("Partial · {done_all}/3"),
                summary: "Client ID saved — finish browser sign-in".to_string(),
            }
        } else {
            BackendReadiness {
                state: StepState::Pending,
                badge: "Not set up".to_string(),
                summary: "Needs a free Spotify Developer Client ID".to_string(),
            }
        }
    }

    fn recommended_step(&self, snap: &SetupSnapshot) -> usize {
        if !has_valid_client_id(snap) {
            0
        } else if !snap.spotify_authed {
            1
        } else if snap.spotify_premium && !snap.local_connect_ready {
            2
        } else {
            3
        }
    }

    fn step_meta(
        &self,
        idx: usize,
        snap: &SetupSnapshot,
    ) -> (&'static str, &'static str, StepState) {
        let cid_ok = has_valid_client_id(snap);
        match idx {
            0 => (
                "Developer app",
                "App",
                if cid_ok {
                    StepState::Ready
                } else {
                    StepState::Pending
                },
            ),
            1 => (
                "Sign in",
                "Auth",
                if snap.spotify_authed {
                    if snap.spotify_premium {
                        StepState::Ready
                    } else {
                        StepState::Warning
                    }
                } else if !cid_ok {
                    StepState::Blocked
                } else {
                    StepState::Pending
                },
            ),
            2 => (
                "This Device audio",
                "Audio",
                if snap.local_connect_ready {
                    StepState::Ready
                } else {
                    StepState::Optional
                },
            ),
            _ => (
                "Verify & ready",
                "Ready",
                if cid_ok && snap.spotify_authed {
                    StepState::Ready
                } else {
                    StepState::Pending
                },
            ),
        }
    }

    fn step_view(&self, idx: usize, snap: &SetupSnapshot, skipped: &[usize]) -> StepView {
        let cid_ok = has_valid_client_id(snap);
        match idx {
            0 => StepView {
                title: "Developer app & Client ID".to_string(),
                short_tab: "App",
                state: if cid_ok {
                    StepState::Ready
                } else {
                    StepState::Pending
                },
                intro: vec![
                    "1. Open Spotify Developer Dashboard and create an app (check Web API)."
                        .to_string(),
                    "2. Add this exact Redirect URI in your app settings, then paste your Client ID:"
                        .to_string(),
                ],
                code_snippet: Some(("Redirect URI", REDIRECT_URI.to_string())),
                snippet_open_url: Some(SPOTIFY_DASHBOARD_URL.to_string()),
                field: Some(StepField {
                    id: "client_id",
                    label: "Client ID",
                    placeholder: "Paste 32-character Spotify Developer Client ID",
                    initial: snap.config.spotify_client_id.clone(),
                    kind: FieldKind::Text,
                }),
                items: Vec::new(),
                actions: vec![
                    StepAction {
                        key: None,
                        label: if cid_ok {
                            "Save & continue to Sign in".to_string()
                        } else {
                            "Save Client ID & continue".to_string()
                        },
                        detail: Some("Validates and stores Client ID in config.json".to_string()),
                        primary: true,
                        enabled: true,
                        kind: StepActionKind::SubmitField {
                            field_id: "client_id",
                            advance: true,
                        },
                    },
                    StepAction {
                        key: Some('o'),
                        label: "Open Spotify Developer Dashboard".to_string(),
                        detail: Some(SPOTIFY_DASHBOARD_URL.to_string()),
                        primary: false,
                        enabled: true,
                        kind: StepActionKind::OpenUrl {
                            url: SPOTIFY_DASHBOARD_URL.to_string(),
                        },
                    },
                    StepAction {
                        key: Some('y'),
                        label: "Copy Redirect URI to clipboard".to_string(),
                        detail: Some(REDIRECT_URI.to_string()),
                        primary: false,
                        enabled: true,
                        kind: StepActionKind::CopyText {
                            text: REDIRECT_URI.to_string(),
                            label: REDIRECT_URI.to_string(),
                        },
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
            },
            1 => {
                if !cid_ok {
                    return StepView {
                        title: "Sign in with Spotify".to_string(),
                        short_tab: "Auth",
                        state: StepState::Blocked,
                        intro: vec![
                            "A valid 32-character Spotify Developer Client ID is required before browser login."
                                .to_string(),
                            "Set your Client ID in Step 1 first so Spotify can accept the OAuth PKCE redirect."
                                .to_string(),
                        ],
                        code_snippet: None,
                        snippet_open_url: None,
                        field: None,
                        items: vec![StepItem {
                            label: "Developer Client ID".to_string(),
                            detail: Some("Missing or invalid — configure in Step 1".to_string()),
                            status: StepState::Blocked,
                            remove_effect: None,
                        }],
                        actions: vec![
                            StepAction {
                                key: Some('1'),
                                label: "Go to Step 1 (set Client ID)".to_string(),
                                detail: None,
                                primary: true,
                                enabled: true,
                                kind: StepActionKind::JumpStep(0),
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
                    };
                }

                let mut items = vec![StepItem {
                    label: "Developer Client ID".to_string(),
                    detail: Some(masked_client_id(&snap.config.spotify_client_id)),
                    status: StepState::Ready,
                    remove_effect: None,
                }];

                let (state, intro, actions) = if snap.spotify_authed {
                    let tier_detail = if snap.spotify_premium {
                        format!("{} · Premium (full playback & Connect)", snap.spotify_user)
                    } else {
                        format!(
                            "{} · Free (browsing works; remote/This Device audio requires Premium)",
                            snap.spotify_user
                        )
                    };
                    items.push(StepItem {
                        label: "Spotify account".to_string(),
                        detail: Some(tier_detail),
                        status: if snap.spotify_premium {
                            StepState::Ready
                        } else {
                            StepState::Warning
                        },
                        remove_effect: None,
                    });
                    (
                        if snap.spotify_premium {
                            StepState::Ready
                        } else {
                            StepState::Warning
                        },
                        vec![
                            "Your Spotify account is linked via OAuth 2.0 PKCE (token stored 0600)."
                                .to_string(),
                        ],
                        vec![
                            StepAction {
                                key: None,
                                label: "Continue to This Device audio".to_string(),
                                detail: None,
                                primary: true,
                                enabled: true,
                                kind: StepActionKind::NextStep,
                            },
                            StepAction {
                                key: Some('r'),
                                label: "Re-authenticate in browser".to_string(),
                                detail: Some("Refresh OAuth session on 127.0.0.1:8898".to_string()),
                                primary: false,
                                enabled: true,
                                kind: StepActionKind::Dispatch {
                                    effect: SetupEffect::SpotifyLogin {
                                        client_id: snap.config.spotify_client_id.clone(),
                                    },
                                    wait_label: Some("Waiting for Spotify browser login…"),
                                    timeout_secs: 120,
                                },
                            },
                            StepAction {
                                key: Some('x'),
                                label: "Sign out of Spotify".to_string(),
                                detail: Some("Removes saved token & disconnects Connect".to_string()),
                                primary: false,
                                enabled: true,
                                kind: StepActionKind::Dispatch {
                                    effect: SetupEffect::SpotifyLogout,
                                    wait_label: None,
                                    timeout_secs: 0,
                                },
                            },
                        ],
                    )
                } else {
                    items.push(StepItem {
                        label: "Spotify account".to_string(),
                        detail: Some("Not signed in yet".to_string()),
                        status: StepState::Pending,
                        remove_effect: None,
                    });
                    (
                        StepState::Pending,
                        vec![
                            "Authorize Cassette in your browser using OAuth 2.0 PKCE (127.0.0.1:8898/callback)."
                                .to_string(),
                            "Your credentials stay private (mode 0600) and never appear in process arguments."
                                .to_string(),
                        ],
                        vec![
                            StepAction {
                                key: None,
                                label: "Sign in with Spotify in browser".to_string(),
                                detail: Some("Opens your default browser for PKCE approval".to_string()),
                                primary: true,
                                enabled: true,
                                kind: StepActionKind::Dispatch {
                                    effect: SetupEffect::SpotifyLogin {
                                        client_id: snap.config.spotify_client_id.clone(),
                                    },
                                    wait_label: Some("Waiting for Spotify browser login…"),
                                    timeout_secs: 120,
                                },
                            },
                            StepAction {
                                key: Some('1'),
                                label: "Back to Step 1 (check Client ID)".to_string(),
                                detail: None,
                                primary: false,
                                enabled: true,
                                kind: StepActionKind::JumpStep(0),
                            },
                        ],
                    )
                };

                StepView {
                    title: "Sign in with Spotify".to_string(),
                    short_tab: "Auth",
                    state,
                    intro,
                    code_snippet: None,
                    snippet_open_url: None,
                    field: None,
                    items,
                    actions,
                    can_skip: false,
                }
            }
            2 => {
                let was_skipped = skipped.contains(&2);
                let state = if snap.local_connect_ready {
                    StepState::Ready
                } else if was_skipped {
                    StepState::Skipped
                } else {
                    StepState::Optional
                };
                let mut intro = vec![
                    "Play Spotify directly on this Chromebook with live 32-band FFT spectrum & oscilloscope."
                        .to_string(),
                    "Zero background daemon when closed · No LAN listener opens until you opt in."
                        .to_string(),
                ];
                if snap.spotify_authed && !snap.spotify_premium {
                    intro.push(
                        "Note: Spotify Free accounts cannot stream via Connect — you can safely skip this step."
                            .to_string(),
                    );
                }
                let items = vec![StepItem {
                    label: "Embedded Connect receiver (Hayato Cassette)".to_string(),
                    detail: Some(if snap.local_connect_ready {
                        "Active — plays Spotify directly on this Chromebook".to_string()
                    } else if was_skipped {
                        "Skipped — use external speakers or phone Connect".to_string()
                    } else {
                        "Optional — 1-click browser pairing or tap \"Hayato Cassette\" in Spotify app"
                            .to_string()
                    }),
                    status: state,
                    remove_effect: None,
                }];
                let actions = if snap.local_connect_ready {
                    vec![
                        StepAction {
                            key: None,
                            label: "Continue to Verify & ready".to_string(),
                            detail: None,
                            primary: true,
                            enabled: true,
                            kind: StepActionKind::NextStep,
                        },
                        StepAction {
                            key: Some('r'),
                            label: "Re-pair This Device audio".to_string(),
                            detail: None,
                            primary: false,
                            enabled: true,
                            kind: StepActionKind::Dispatch {
                                effect: SetupEffect::EnableLocalConnect,
                                wait_label: Some(
                                    "Waiting for browser or phone tap on \"Hayato Cassette\"…",
                                ),
                                timeout_secs: 120,
                            },
                        },
                    ]
                } else {
                    vec![
                        StepAction {
                            key: None,
                            label: "Enable This Device audio".to_string(),
                            detail: Some(
                                "Opens browser PKCE login or listens for LAN Spotify Connect"
                                    .to_string(),
                            ),
                            primary: snap.spotify_premium || !snap.spotify_authed,
                            enabled: true,
                            kind: StepActionKind::Dispatch {
                                effect: SetupEffect::EnableLocalConnect,
                                wait_label: Some(
                                    "Waiting for browser or phone tap on \"Hayato Cassette\"…",
                                ),
                                timeout_secs: 120,
                            },
                        },
                        StepAction {
                            key: Some('s'),
                            label: "Skip (use external speakers / phone)".to_string(),
                            detail: None,
                            primary: snap.spotify_authed && !snap.spotify_premium,
                            enabled: true,
                            kind: StepActionKind::SkipStep,
                        },
                    ]
                };
                StepView {
                    title: "This Device audio (optional)".to_string(),
                    short_tab: "Audio",
                    state,
                    intro,
                    code_snippet: None,
                    snippet_open_url: None,
                    field: None,
                    items,
                    actions,
                    can_skip: true,
                }
            }
            _ => {
                let all_required = cid_ok && snap.spotify_authed;
                let audio_state = if snap.local_connect_ready {
                    StepState::Ready
                } else if skipped.contains(&2) {
                    StepState::Skipped
                } else {
                    StepState::Optional
                };
                let items = vec![
                    StepItem {
                        label: "Developer Client ID".to_string(),
                        detail: Some(masked_client_id(&snap.config.spotify_client_id)),
                        status: if cid_ok {
                            StepState::Ready
                        } else {
                            StepState::Pending
                        },
                        remove_effect: None,
                    },
                    StepItem {
                        label: "Spotify account".to_string(),
                        detail: Some(if snap.spotify_authed {
                            let tier = if snap.spotify_premium {
                                "Premium"
                            } else {
                                "Free"
                            };
                            format!("{} · {tier}", snap.spotify_user)
                        } else {
                            "Not signed in".to_string()
                        }),
                        status: if snap.spotify_authed {
                            if snap.spotify_premium {
                                StepState::Ready
                            } else {
                                StepState::Warning
                            }
                        } else {
                            StepState::Pending
                        },
                        remove_effect: None,
                    },
                    StepItem {
                        label: "This Device audio".to_string(),
                        detail: Some(if snap.local_connect_ready {
                            "Hayato Cassette (active)".to_string()
                        } else if skipped.contains(&2) {
                            "Skipped (using remote devices)".to_string()
                        } else {
                            "Not enabled (optional)".to_string()
                        }),
                        status: audio_state,
                        remove_effect: None,
                    },
                    StepItem {
                        label: "Library & devices".to_string(),
                        detail: Some(format!(
                            "{} playlist{} · {} device{}",
                            snap.spotify_playlist_count,
                            if snap.spotify_playlist_count == 1 {
                                ""
                            } else {
                                "s"
                            },
                            snap.spotify_device_count,
                            if snap.spotify_device_count == 1 {
                                ""
                            } else {
                                "s"
                            }
                        )),
                        status: if snap.spotify_authed {
                            StepState::Ready
                        } else {
                            StepState::Pending
                        },
                        remove_effect: None,
                    },
                ];
                let intro = if all_required {
                    vec!["Spotify is configured and ready to use in Hayato Cassette.".to_string()]
                } else {
                    vec![
                        "Complete Steps 1 and 2 above to finish connecting your Spotify account."
                            .to_string(),
                    ]
                };
                StepView {
                    title: "Verify & ready".to_string(),
                    short_tab: "Ready",
                    state: if all_required {
                        StepState::Ready
                    } else {
                        StepState::Pending
                    },
                    intro,
                    code_snippet: None,
                    snippet_open_url: None,
                    field: None,
                    items,
                    actions: vec![
                        StepAction {
                            key: None,
                            label: "Start listening".to_string(),
                            detail: Some("Refresh library and return to Cassette".to_string()),
                            primary: true,
                            enabled: true,
                            kind: StepActionKind::FinishWizard,
                        },
                        StepAction {
                            key: Some('r'),
                            label: "Refresh library & device check".to_string(),
                            detail: None,
                            primary: false,
                            enabled: true,
                            kind: StepActionKind::Dispatch {
                                effect: SetupEffect::RefreshAll,
                                wait_label: Some("Refreshing Spotify playlists & devices…"),
                                timeout_secs: 20,
                            },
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
                }
            }
        }
    }

    fn validate_field(&self, field_id: &str, value: &str) -> Validation {
        match field_id {
            "client_id" => validate_spotify_client_id(value),
            _ => Validation::Empty,
        }
    }

    fn submit_field(&self, field_id: &str, value: &str) -> Result<SetupEffect, String> {
        match field_id {
            "client_id" => match validate_spotify_client_id(value) {
                Validation::Valid(_) | Validation::Warning(_) => {
                    Ok(SetupEffect::SaveSpotifyClientId(value.trim().to_string()))
                }
                Validation::Empty => Err("Enter your 32-character Spotify Client ID".to_string()),
                Validation::Invalid(msg) => Err(msg),
            },
            _ => Err(format!("Unknown field: {field_id}")),
        }
    }

    fn async_completion(&self, step_idx: usize, snap: &SetupSnapshot) -> Option<String> {
        match step_idx {
            1 if snap.spotify_authed => {
                let tier = if snap.spotify_premium {
                    "Premium"
                } else {
                    "Free"
                };
                Some(format!("Signed in as {} · {tier}", snap.spotify_user))
            }
            2 if snap.local_connect_ready => {
                Some("This Device audio enabled (Hayato Cassette)".to_string())
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_id_validator_accepts_32_hex_and_rejects_malformed() {
        let good = "4f8b9c21a0e34d7b89c102e4a5f6b7c8";
        assert!(matches!(
            validate_spotify_client_id(good),
            Validation::Valid(_)
        ));
        assert!(matches!(
            validate_spotify_client_id(&format!("  {good}\n")),
            Validation::Valid(_)
        ));
        assert_eq!(validate_spotify_client_id("   "), Validation::Empty);
        assert!(matches!(
            validate_spotify_client_id("4f8b9c21"),
            Validation::Invalid(msg) if msg.contains("got 8")
        ));
        assert!(matches!(
            validate_spotify_client_id("4f8b9c21a0e34d7b89c102e4a5f6b7cz"),
            Validation::Invalid(msg) if msg.contains("hexadecimal")
        ));
    }

    #[test]
    fn recommended_step_resumes_at_first_incomplete_step() {
        let b = SpotifySetupBackend;
        let mut snap = SetupSnapshot::default();
        assert_eq!(b.recommended_step(&snap), 0);

        snap.config.spotify_client_id = "4f8b9c21a0e34d7b89c102e4a5f6b7c8".into();
        assert_eq!(b.recommended_step(&snap), 1);

        snap.spotify_authed = true;
        snap.spotify_user = "Bruno".into();
        snap.spotify_premium = true;
        assert_eq!(b.recommended_step(&snap), 2);

        snap.local_connect_ready = true;
        assert_eq!(b.recommended_step(&snap), 3);

        // Free tier skips optional Connect step on resume.
        snap.spotify_premium = false;
        snap.local_connect_ready = false;
        assert_eq!(b.recommended_step(&snap), 3);
    }

    #[test]
    fn step_2_blocks_cleanly_without_client_id_and_offers_jump_to_step_1() {
        let b = SpotifySetupBackend;
        let snap = SetupSnapshot::default();
        let view = b.step_view(1, &snap, &[]);
        assert_eq!(view.state, StepState::Blocked);
        assert!(
            view.actions
                .iter()
                .any(|a| a.kind == StepActionKind::JumpStep(0))
        );
    }

    #[test]
    fn async_completion_detects_auth_and_local_connect() {
        let b = SpotifySetupBackend;
        let mut snap = SetupSnapshot::default();
        assert!(b.async_completion(1, &snap).is_none());
        snap.spotify_authed = true;
        snap.spotify_user = "Bruno".into();
        snap.spotify_premium = true;
        assert!(
            b.async_completion(1, &snap)
                .is_some_and(|m| m.contains("Bruno") && m.contains("Premium"))
        );
        assert!(b.async_completion(2, &snap).is_none());
        snap.local_connect_ready = true;
        assert!(b.async_completion(2, &snap).is_some());
    }
}
