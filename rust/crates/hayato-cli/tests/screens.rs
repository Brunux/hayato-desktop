//! The screens that have no golden file yet, rendered at both session grids.
//!
//! A screen that draws outside its area, forgets its header or panics on an
//! empty state is a bug the unit tests cannot see. These tests build each
//! screen with an isolated home (no notes, no history, no games), draw it at
//! 80×24 and 152×45, and either compare a golden file or assert the shell's
//! one header rule. Screens whose rows depend on the machine (a media player,
//! the installed desktop entries, the manual pages, the game cores) are smoke
//! renders: the layout is checked, the exact rows are not promised.
//!
//! `UPDATE_SNAPSHOTS=1` regenerates the golden files; read the diff.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use hayato_cli::command::Shape;
use hayato_cli::greeter::ipc::Backend;
use hayato_cli::greeter::screen::{GreeterScreen, GreeterSetup};
use hayato_cli::greeter::{
    GreeterConfig, GreeterState, SessionEntry, SessionKind, UserEntry, load_theme_by_slug,
};
use hayato_cli::installer::deviceinfo::DeviceInfo;
use hayato_cli::installer::preflight::{Preflight, TargetCandidate, ToolStatus};
use hayato_cli::installer::ui::InstallerScreen;
use hayato_cli::padmap::Bindings;
use hayato_cli::system::{
    about::AboutScreen, apps::AppsScreen, audio::AudioScreen, bluetooth::BluetoothScreen,
    calc::CalcScreen, capture::CaptureScreen, clean::CleanScreen, clip::ClipScreen,
    colour::ColourScreen, connect::ConnectScreen, dev::DevScreen, display::DisplayScreen,
    display::Output as DisplayOutput, emoji::EmojiScreen, games::GamesScreen, keys::KeysScreen,
    kill::KillScreen, learn::LearnScreen, media::MediaScreen, net::NetScreen, notify::NotifyScreen,
    pad::ControllerScreen, pkg::PkgScreen, qr::QrScreen, remind::RemindScreen, run::RunScreen,
    settings::SettingsScreen, setup::SetupScreen, software::SoftwareScreen, steam::SteamScreen,
    theme_picker::ThemePickerScreen, vpn::VpnScreen, window::WindowScreen,
};
use hayato_ui::{App, Density, Design, Header, Screen};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

const SIZES: [(u16, u16); 2] = [(80, 24), (152, 45)];

/// A home with nothing in it: no history, no notes, no games, no sway config.
/// One per test binary, because the environment is process-global.
fn isolated() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let root = std::env::temp_dir().join(format!("hayato-screens-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for dir in [
            "home",
            "home/Games",
            "home/Documents/Notes",
            "config",
            "state",
            "data",
            "run",
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        // SAFETY: this test binary has one thread that reads the environment
        // for the first time here; the other tests in this file call
        // `isolated()` before constructing a screen.
        unsafe {
            std::env::set_var("HOME", root.join("home"));
            std::env::set_var("XDG_CONFIG_HOME", root.join("config"));
            std::env::set_var("XDG_STATE_HOME", root.join("state"));
            std::env::set_var("XDG_DATA_HOME", root.join("data"));
            std::env::set_var("XDG_RUNTIME_DIR", root.join("run"));
        }
        root
    })
}

fn render(screen: &mut dyn Screen, width: u16, height: u16) -> String {
    let mut app = App::new(Header::new("Hayato"))
        .design(Design::solarized().with_reduced_motion(true))
        .screen(screen);
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    let mut out = String::with_capacity(usize::from(width) * usize::from(height + 1));
    for y in 0..height {
        for x in 0..width {
            out.push_str(buffer.cell((x, y)).unwrap().symbol());
        }
        out.push('\n');
    }
    out
}

fn snapshot(name: &str, rendered: &str) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.txt"));
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        fs::write(&path, rendered).unwrap();
        return;
    }
    let expected = fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!(
            "missing snapshot {}: run UPDATE_SNAPSHOTS=1 cargo test -p hayato-cli",
            path.display()
        )
    });
    assert_eq!(rendered, expected, "snapshot {} changed", path.display());
}

/// Fold `Hayato <version>` (or its `put_trunc` `Hayato <prefix>…` form when a
/// long version hits the 80-column border) inside fixed-width card borders to
/// `Hayato x.y.z` while preserving the line's column width, so bumping
/// `VERSION` never breaks golden snapshots.
fn normalize_version_for_snapshot(rendered: &str, version: &str) -> String {
    const PLACEHOLDER: &str = "Hayato x.y.z";
    let placeholder_chars = PLACEHOLDER.chars().count();
    let full = format!("Hayato {version}");
    let mut out = rendered
        .lines()
        .map(|line| {
            let matched = if let Some(pos) = line.find(&full) {
                Some((pos, full.len(), full.chars().count()))
            } else if let Some(pos) = line.find("Hayato ") {
                let rest = &line[pos + "Hayato ".len()..];
                if let Some(ell) = rest.find('…') {
                    let prefix = &rest[..ell];
                    if !prefix.is_empty() && version.starts_with(prefix) {
                        let byte_len = "Hayato ".len() + ell + '…'.len_utf8();
                        let char_len = "Hayato ".chars().count() + prefix.chars().count() + 1;
                        Some((pos, byte_len, char_len))
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };

            if let Some((pos, byte_len, char_len)) = matched {
                let before = &line[..pos];
                let after = &line[pos + byte_len..];
                if let Some(stripped) = after.strip_suffix('│') {
                    let delta = char_len as isize - placeholder_chars as isize;
                    if delta >= 0 {
                        format!(
                            "{before}{PLACEHOLDER}{stripped}{}│",
                            " ".repeat(delta as usize)
                        )
                    } else {
                        let trim = (-delta) as usize;
                        let trimmed = stripped.strip_suffix(&" ".repeat(trim)).unwrap_or(stripped);
                        format!("{before}{PLACEHOLDER}{trimmed}│")
                    }
                } else {
                    format!("{before}{PLACEHOLDER}{after}")
                }
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    if rendered.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// A deterministic screen: its rows are the same on every machine with an
/// isolated home.
fn golden(name: &str, mut make: impl FnMut() -> Box<dyn Screen>) {
    isolated();
    let root = isolated().display().to_string();
    let home = isolated().join("home").display().to_string();
    for (width, height) in SIZES {
        let mut screen = make();
        let rendered = render(screen.as_mut(), width, height)
            .replace(&home, "~")
            .replace(&root, "<tmp>");
        let rendered = normalize_version_for_snapshot(&rendered, hayato_cli::version::version());
        snapshot(&format!("{name}-{width}x{height}"), &rendered);
    }
}

/// A screen whose rows depend on the machine: check the layout and the one
/// header rule, not the exact rows.
fn smoke(name: &str, mut make: impl FnMut() -> Box<dyn Screen>) {
    isolated();
    for (width, height) in SIZES {
        let mut screen = make();
        let rendered = render(screen.as_mut(), width, height);
        let first = rendered.lines().next().unwrap_or_default();
        assert!(
            first.contains("Hayato"),
            "{name} at {width}x{height} has no product header: {first:?}"
        );
        assert_eq!(
            rendered.lines().count(),
            usize::from(height),
            "{name} at {width}x{height} drew a different number of lines"
        );
    }
}

#[test]
fn capture_is_a_list_of_actions() {
    // The rows name the folder they save to; a smoke render checks the layout
    // without pinning the runner's temp path into a golden file.
    smoke("capture", || Box::new(CaptureScreen::new()));
}

#[test]
fn qr_is_a_menu_of_two_choices() {
    // The first row names the Wi-Fi network this machine is on; smoke.
    smoke("qr", || Box::new(QrScreen::new()));
}

#[test]
fn reminders_are_empty_and_say_so() {
    golden("remind", || Box::new(RemindScreen::new()));
}

#[test]
fn calculator_starts_with_an_empty_history() {
    golden("calc", || Box::new(CalcScreen::new()));
}

#[test]
fn colour_with_no_theme_file_still_renders() {
    smoke("colour", || Box::new(ColourScreen::new()));
}

#[test]
fn developer_is_a_list_of_tools() {
    golden("dev", || Box::new(DevScreen::new()));
}

#[test]
fn emoji_without_the_font_pin_still_renders() {
    smoke("emoji", || Box::new(EmojiScreen::new()));
}

#[test]
fn notifications_are_empty_with_no_history() {
    golden("notify", || Box::new(NotifyScreen::new()));
}

#[test]
fn clipboard_is_empty_with_no_history() {
    golden("clip", || Box::new(ClipScreen::new()));
}

#[test]
fn keys_with_no_sway_config_still_renders() {
    smoke("keys", || Box::new(KeysScreen::new()));
}

#[test]
fn media_with_no_player_still_renders() {
    smoke("media", || Box::new(MediaScreen::new()));
}

#[test]
fn applications_with_no_entries_still_render() {
    smoke("apps", || Box::new(AppsScreen::new()));
}

#[test]
fn learn_with_the_manual_missing_still_renders() {
    smoke("learn", || Box::new(LearnScreen::new()));
}

#[test]
fn games_with_an_empty_library_still_renders() {
    smoke("games", || Box::new(GamesScreen::new()));
}

#[test]
fn steam_with_an_empty_library_still_renders() {
    smoke("steam", || Box::new(SteamScreen::new()));
}

#[test]
fn about_with_the_machines_own_facts_still_renders() {
    smoke("about", || Box::new(AboutScreen::new()));
}

#[test]
fn free_space_while_calculating_still_renders() {
    smoke("clean", || Box::new(CleanScreen::new()));
}

#[test]
fn connect_workspace_renders_at_both_grids() {
    smoke("connect", || Box::new(ConnectScreen::for_test()));
}

#[test]
fn audio_with_no_sink_still_renders() {
    smoke("audio", || Box::new(AudioScreen::new()));
}

#[test]
fn bluetooth_with_no_adapter_still_renders() {
    smoke("bluetooth", || Box::new(BluetoothScreen::new()));
}

#[test]
fn network_with_no_radio_still_renders() {
    smoke("net", || Box::new(NetScreen::new()));
}

#[test]
fn window_switcher_with_no_windows_still_renders() {
    smoke("window", || Box::new(WindowScreen::new()));
}

#[test]
fn run_with_the_path_still_renders() {
    smoke("run", || Box::new(RunScreen::new()));
}

#[test]
fn kill_with_the_process_table_still_renders() {
    smoke("kill", || Box::new(KillScreen::new()));
}

#[test]
fn controller_with_no_pad_still_renders() {
    smoke("controller", || {
        Box::new(ControllerScreen::new(Bindings::default(), None, Vec::new()))
    });
}

#[test]
fn packages_before_a_search_still_renders() {
    smoke("packages", || Box::new(PkgScreen::new()));
}

#[test]
fn the_theme_picker_lists_the_builtins_without_touching_the_terminal() {
    // `with_design_silent` is the same screen without the OSC preview, so the
    // snapshot can draw it and the test run cannot repaint a real terminal.
    golden("theme", || {
        Box::new(ThemePickerScreen::with_design_silent(
            &Design::solarized().with_reduced_motion(true),
        ))
    });
}

/// The installer's preflight, as the machine would report it: a board with a
/// target disk and every tool present.
fn preflight() -> Preflight {
    Preflight {
        device_info: DeviceInfo::default(),
        soc_model: "MediaTek MT8192".into(),
        total_ram: "4.0 GiB".into(),
        power_source: "Mains (USB-C)".into(),
        root_source: "/dev/mmcblk0p3".into(),
        target_disk: "/dev/sda".into(),
        target_size: "29.5 GB".into(),
        candidates: vec![TargetCandidate {
            path: "/dev/sda".into(),
            short_name: "sda".into(),
            size_human: "29.5 GB".into(),
            model: "USB DISK 3.0".into(),
            tran: Some("usb".into()),
            removable: true,
        }],
        is_safe: true,
        refusal_reason: None,
        installed_notice: None,
        hibernate_swap_detected: false,
        tools: vec![ToolStatus {
            name: "parted",
            available: true,
            description: "GPT table generator",
        }],
    }
}

#[test]
fn the_installer_starts_on_its_first_step() {
    // The wizard reads the live locale, keymap, user and hostname, so the rows
    // are this machine's: the layout is checked, the exact words are not.
    smoke("installer", || {
        Box::new(InstallerScreen::from_preflight_isolated(preflight(), true))
    });
}

fn greeter() -> Box<dyn Screen> {
    let setup = GreeterSetup {
        users: vec![UserEntry {
            username: "brunux".into(),
            display_name: "Bruno".into(),
            home: "/home/brunux".into(),
        }],
        sessions: vec![
            SessionEntry {
                name: "Sway".into(),
                exec: vec!["sway".into()],
                kind: SessionKind::Wayland,
                desktop_names: vec!["sway".into()],
                comment: None,
            },
            SessionEntry {
                name: "Bash".into(),
                exec: vec!["/bin/bash".into()],
                kind: SessionKind::X11,
                desktop_names: vec![],
                comment: None,
            },
        ],
        state: GreeterState {
            last_user: Some("brunux".into()),
            ..Default::default()
        },
        state_path: None,
        auth_marker: None,
        theme_slug: "solarized".into(),
        theme: load_theme_by_slug("solarized").unwrap(),
        greeting: "light. fast. fun.".into(),
        backend: Backend::Preview,
        preview: true,
        density: Density::Normal,
        reduced_motion: true,
        config: GreeterConfig::default(),
    };
    let mut screen = GreeterScreen::new(setup);
    // The clock is the one thing that would move between two runs.
    screen.set_clock_for_test("18:30", "Sun, 15 Nov 2026", "hayato");
    Box::new(screen)
}

#[test]
fn the_greeter_preview_draws_a_login_at_both_grids() {
    golden("greeter", greeter);
}

#[test]
fn display_studio_draws_dual_monitor_topology_at_both_grids() {
    golden("display", || {
        Box::new(DisplayScreen::from_outputs(
            vec![
                DisplayOutput {
                    name: "eDP-1".into(),
                    x: 0,
                    y: 0,
                    width: 1366,
                    height: 768,
                    scale: 1.0,
                    mode_width: 1366,
                    mode_height: 768,
                    mode_refresh: 60000,
                    active: true,
                    ..Default::default()
                },
                DisplayOutput {
                    name: "DP-1".into(),
                    x: 1366,
                    y: 0,
                    width: 1920,
                    height: 1080,
                    scale: 1.0,
                    mode_width: 1920,
                    mode_height: 1080,
                    mode_refresh: 60000,
                    active: true,
                    ..Default::default()
                },
            ],
            vec!["1920x1080@60Hz".into(), "2560x1440@60Hz".into()],
        ))
    });
}

#[test]
fn settings_control_center_draws_master_detail_at_both_grids() {
    golden("settings", || Box::new(SettingsScreen::new_for_test()));
}

#[test]
fn the_setup_assistant_renders_at_both_grids() {
    golden("setup", || Box::new(SetupScreen::for_snapshot()));
}

#[test]
fn the_setup_assistant_snapshot_survives_a_version_bump() {
    isolated();
    for ver in ["0.7.1", "0.10.12", "12.345.678"] {
        for (width, height) in SIZES {
            let mut screen = SetupScreen::for_snapshot_with_version(ver);
            let rendered = render(&mut screen, width, height);
            let normalized = normalize_version_for_snapshot(&rendered, ver);
            snapshot(&format!("setup-{width}x{height}"), &normalized);
        }
    }
}

#[test]
fn the_vpn_client_renders_tunnels_at_both_grids() {
    golden("vpn", || Box::new(VpnScreen::for_snapshot()));
    golden("vpn-form", || Box::new(VpnScreen::for_form_snapshot()));
}

#[test]
fn the_software_catalog_renders_views_at_both_grids() {
    golden("software-discover", || {
        Box::new(SoftwareScreen::for_snapshot_discover())
    });
    golden("software-category", || {
        Box::new(SoftwareScreen::for_snapshot_category())
    });
    golden("software-detail", || {
        Box::new(SoftwareScreen::for_snapshot_detail())
    });
    golden("software-updates", || {
        Box::new(SoftwareScreen::for_snapshot_updates())
    });
    golden("software-cleanup", || {
        Box::new(SoftwareScreen::for_snapshot_cleanup())
    });
}

/// The shared admin password card (invariant 31) at both grids and both
/// densities: it replaces the body (invariant 11), shows the reason and what
/// runs, masks the field, and its buttons are finger-sized in tablet density.
#[test]
fn the_admin_password_card_replaces_the_body_at_both_grids_and_densities() {
    use hayato_ui::privilege::{Denial, PrivGate, PrivRequest, Secret, Verdict};
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::layout::Rect;

    fn never(_: Secret) -> Verdict {
        Verdict::Failed("not in a test".into())
    }
    fn request() -> PrivRequest {
        PrivRequest::new(
            "Software",
            "Install vlc",
            "Installing software changes the system for every user.",
        )
        .run("apt-get install --no-install-recommends vlc")
    }
    fn draw(gate: &mut PrivGate, design: Design, width: u16, height: u16) -> String {
        let mut app = App::new(Header::new("Hayato")).design(design).screen(gate);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        hayato_ui::screen(terminal.backend().buffer())
    }

    isolated();
    for density in [Density::Normal, Density::Tablet] {
        for (width, height) in SIZES {
            let design = Design::solarized()
                .with_reduced_motion(true)
                .with_density(density);
            let label = format!("{density:?} {width}x{height}");

            let mut asking = PrivGate::ask(request(), "brunux", never);
            for ch in "hunter2-xyz".chars() {
                let key = KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE);
                let _ = asking.key(key, &design);
            }
            let text = draw(&mut asking, design.clone(), width, height);
            assert_eq!(text.lines().count(), usize::from(height), "{label}");
            assert!(text.lines().next().unwrap().contains("Hayato"), "{label}");
            assert!(
                text.contains("Software"),
                "{label}: header names the surface"
            );
            assert!(text.contains("Admin password needed"), "{label}");
            assert!(text.contains("Install vlc"), "{label}: the card title");
            assert!(text.contains("Installing software changes the system"));
            assert!(text.contains("Runs"));
            assert!(text.contains("apt-get install --no-install-recommends vlc"));
            assert!(text.contains("Password for brunux"));
            assert!(
                text.contains("\u{2022}\u{2022}\u{2022}"),
                "{label}: bullets"
            );
            assert!(
                !text.contains("hunter2"),
                "{label}: the password never shows"
            );
            assert!(text.contains("Cancel") && text.contains("Continue"));
            assert!(!text.contains("^C"), "{label}: Ctrl+C is not hinted");

            // The pills share the drawn layout and are at least 3 rows high.
            let top = design.header_height();
            let body = Rect::new(0, top, width, height - top - 1);
            let layout = asking.layout(body, &design);
            assert_eq!(layout.buttons.len(), 2, "{label}");
            for rect in &layout.buttons {
                assert!(rect.height >= 3 && rect.width >= 12, "{label}: {rect:?}");
            }

            let mut locked = PrivGate::denied(request(), "brunux", Denial::Locked, never);
            let text = draw(&mut locked, design.clone(), width, height);
            assert!(text.contains("Locked"), "{label}: the state is a word");
            assert!(text.contains("This account is locked"), "{label}");
            assert!(text.contains("Back"), "{label}");
            assert!(
                !text.contains("Password for"),
                "{label}: the field is replaced"
            );
        }
    }
}

/// A screen's base phase keeps the window the command opened.
///
/// `run_screen` sizes the window once from `foot --window-size-pixels`, then
/// only resizes when `desired_size()` changes. A base phase that asks for a
/// smaller size shrinks the window on the first draw, and leaving a temporary
/// phase (About's detail view, a QR code, a password prompt) never returns to
/// the size the person launched. Every screen here must therefore answer
/// either `None` (keep the spawn size) or exactly its command's `Shape`.
#[test]
fn the_base_phase_keeps_the_window_the_command_opened() {
    let _ = isolated();
    let design = Design::solarized().with_reduced_motion(true);

    let cases: Vec<(&str, Box<dyn Screen>, Shape)> = vec![
        ("capture", Box::new(CaptureScreen::new()), Shape::Studio),
        ("qr", Box::new(QrScreen::new()), Shape::Wide),
        ("remind", Box::new(RemindScreen::new()), Shape::Compact),
        ("calc", Box::new(CalcScreen::new()), Shape::Compact),
        ("colour", Box::new(ColourScreen::new()), Shape::Studio),
        ("dev", Box::new(DevScreen::new()), Shape::Studio),
        ("emoji", Box::new(EmojiScreen::new()), Shape::Pick),
        ("notify", Box::new(NotifyScreen::new()), Shape::Pick),
        ("clip", Box::new(ClipScreen::new()), Shape::Pick),
        ("keys", Box::new(KeysScreen::new()), Shape::Studio),
        ("media", Box::new(MediaScreen::new()), Shape::Pick),
        ("apps", Box::new(AppsScreen::new()), Shape::Pick),
        ("learn", Box::new(LearnScreen::new()), Shape::Studio),
        ("games", Box::new(GamesScreen::new()), Shape::Studio),
        ("steam", Box::new(SteamScreen::new()), Shape::Studio),
        ("about", Box::new(AboutScreen::new()), Shape::Studio),
        ("clean", Box::new(CleanScreen::new()), Shape::Studio),
        ("connect", Box::new(ConnectScreen::for_test()), Shape::Wide),
        ("audio", Box::new(AudioScreen::new()), Shape::Pick),
        ("bluetooth", Box::new(BluetoothScreen::new()), Shape::Pick),
        ("net", Box::new(NetScreen::new()), Shape::Pick),
        ("window", Box::new(WindowScreen::new()), Shape::Pick),
        ("run", Box::new(RunScreen::new()), Shape::Pick),
        ("kill", Box::new(KillScreen::new()), Shape::Pick),
        (
            "controller",
            Box::new(ControllerScreen::new(Bindings::default(), None, Vec::new())),
            Shape::Pick,
        ),
        ("packages", Box::new(PkgScreen::new()), Shape::Studio),
        (
            "settings",
            Box::new(SettingsScreen::new_for_test()),
            Shape::Studio,
        ),
        (
            "setup",
            Box::new(SetupScreen::for_snapshot()),
            Shape::Studio,
        ),
        ("vpn", Box::new(VpnScreen::for_snapshot()), Shape::Pick),
        (
            "software",
            Box::new(SoftwareScreen::for_snapshot_discover()),
            Shape::Studio,
        ),
        (
            "theme",
            Box::new(ThemePickerScreen::with_design_silent(&design)),
            Shape::Studio,
        ),
    ];

    for (label, screen, shape) in cases {
        if let Some(size) = screen.desired_size() {
            assert_eq!(
                size,
                shape.px(),
                "{label} asks for {size:?} but opens in a {} window ({:?})",
                shape.app_id(),
                shape.px()
            );
        }
    }
}

#[test]
fn the_agent_console_renders_at_both_grids() {
    use hayato_cli::system::agent_console::AgentConsoleScreen;
    golden("agent-console", || {
        Box::new(AgentConsoleScreen::for_snapshot())
    });
}

#[test]
fn the_live_welcome_renders_at_both_grids() {
    use hayato_cli::system::live_welcome::LiveWelcomeScreen;
    golden("live-welcome", || {
        Box::new(LiveWelcomeScreen::for_snapshot())
    });
}
