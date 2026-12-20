//! Canonical naming witness (R22, EF-010).
//!
//! For every tool in [`hayato_cli::tools::TOOLS`]:
//! - its menu label in `menu::entries(Surface::All)` equals `tools::name(id)`;
//! - its `.desktop` `Name=` (when shipped) equals `tools::name(id)`;
//! - its TUI screen `Header` subtitle equals `tools::name(id)`.

use std::fs;
use std::path::PathBuf;

use hayato_cli::greeter::settings::GreeterSettingsScreen;
use hayato_cli::menu::{Context, Surface, entries};
use hayato_cli::system::{
    about::AboutScreen, apps::AppsScreen, audio::AudioScreen, bluetooth::BluetoothScreen,
    calc::CalcScreen, clean::CleanScreen, clip::ClipScreen, dev::DevScreen, display::DisplayScreen,
    display::Output as DisplayOutput, emoji::EmojiScreen, kill::KillScreen, notify::NotifyScreen,
    remind::RemindScreen, run::RunScreen, settings::SettingsScreen, setup::SetupScreen,
    software::SoftwareScreen, steam::SteamScreen, theme_picker::ThemePickerScreen, vpn::VpnScreen,
    window::WindowScreen,
};
use hayato_cli::tools::{TOOLS, ToolId, name};
use hayato_ui::{Density, Screen};

fn desktop_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../uis/sway/files/usr/share/applications")
}

fn desktop_name(file: &str) -> String {
    let path = desktop_dir().join(file);
    let content = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    content
        .lines()
        .find_map(|line| line.strip_prefix("Name="))
        .unwrap_or_else(|| panic!("{} has no Name= line", path.display()))
        .trim()
        .to_string()
}

#[test]
fn menu_labels_and_desktop_names_match_tools_registry() {
    let all_rows = entries(Surface::All, &Context::default());
    for tool in TOOLS {
        if tool.key != "menu" {
            let row = all_rows
                .iter()
                .find(|entry| entry.key == tool.key)
                .unwrap_or_else(|| {
                    panic!(
                        "ToolId::{:?} (key `{}`) missing from menu::entries(Surface::All)",
                        tool.id, tool.key
                    )
                });
            assert_eq!(
                row.label, tool.name,
                "menu label for `{}` disagrees with tools::name({:?})",
                tool.key, tool.id
            );
        }
        if let Some(desktop) = tool.desktop {
            assert_eq!(
                desktop_name(desktop),
                tool.name,
                ".desktop Name= in `{desktop}` disagrees with tools::name({:?})",
                tool.id
            );
        }
    }
}

fn assert_header(screen: &dyn Screen, id: ToolId) {
    let header = screen
        .header()
        .unwrap_or_else(|| panic!("screen for {id:?} returned no Header"));
    let expected = name(id);
    assert_eq!(
        header.subtitle.as_deref(),
        Some(expected),
        "Header subtitle for {id:?} disagrees with tools::name"
    );
}

#[test]
fn screen_headers_match_tools_registry() {
    let root = std::env::temp_dir().join(format!("hayato-names-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for dir in ["home", "config", "state", "data", "run"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    unsafe {
        std::env::set_var("HOME", root.join("home"));
        std::env::set_var("XDG_CONFIG_HOME", root.join("config"));
        std::env::set_var("XDG_STATE_HOME", root.join("state"));
        std::env::set_var("XDG_DATA_HOME", root.join("data"));
        std::env::set_var("XDG_RUNTIME_DIR", root.join("run"));
    }

    assert_header(&AboutScreen::new(), ToolId::About);
    assert_header(&AppsScreen::new(), ToolId::Applications);
    assert_header(&AudioScreen::new(), ToolId::Sound);
    assert_header(&BluetoothScreen::new(), ToolId::Bluetooth);
    assert_header(&CalcScreen::new(), ToolId::Calculator);
    assert_header(&CleanScreen::new(), ToolId::FreeSpace);
    assert_header(&ClipScreen::new(), ToolId::Clipboard);
    assert_header(&DevScreen::new(), ToolId::BackupHealth);
    assert_header(
        &DisplayScreen::from_outputs(
            vec![DisplayOutput {
                name: "eDP-1".into(),
                make: "Panel".into(),
                model: "Internal".into(),
                serial: String::new(),
                width: 1920,
                height: 1080,
                scale: 1.0,
                x: 0,
                y: 0,
                active: true,
                mode_width: 1920,
                mode_height: 1080,
                mode_refresh: 60_000,
            }],
            vec![],
        ),
        ToolId::Displays,
    );
    assert_header(&EmojiScreen::new(), ToolId::Emoji);
    assert_header(
        &GreeterSettingsScreen::new(
            root.join("config/greeter.toml"),
            vec![],
            Density::Normal,
            true,
            false,
        ),
        ToolId::LoginScreen,
    );
    assert_header(&KillScreen::new(), ToolId::Activity);
    assert_header(&NotifyScreen::new(), ToolId::Notifications);
    assert_header(&RemindScreen::new(), ToolId::Reminders);
    assert_header(&RunScreen::new(), ToolId::Run);
    assert_header(&SettingsScreen::new_for_test(), ToolId::Settings);
    assert_header(&SetupScreen::for_snapshot(), ToolId::Setup);
    assert_header(&SteamScreen::new(), ToolId::Steam);
    assert_header(&SoftwareScreen::for_snapshot_discover(), ToolId::Software);
    assert_header(&ThemePickerScreen::new(), ToolId::Themes);
    assert_header(&VpnScreen::for_snapshot(), ToolId::Vpn);
    assert_header(&WindowScreen::new(), ToolId::Windows);
}

#[test]
fn manual_chapters_01_through_13_exist_and_have_headings() {
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let doc_dir = manifest_dir
        .join("../../../uis/sway/files/usr/share/doc/hayato")
        .canonicalize()
        .expect("doc/hayato exists");

    let mut chapters: Vec<String> = std::fs::read_dir(&doc_dir)
        .expect("read doc/hayato")
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".md"))
        .collect();
    chapters.sort();

    assert_eq!(
        chapters.len(),
        13,
        "expected 13 manual chapters (01..13), found: {chapters:?}"
    );
    for idx in 1..=13usize {
        let prefix = format!("{idx:02}-");
        let file = chapters
            .iter()
            .find(|n| n.starts_with(&prefix))
            .unwrap_or_else(|| panic!("missing chapter starting with `{prefix}` in {chapters:?}"));
        let body = std::fs::read_to_string(doc_dir.join(file)).expect("read chapter");
        assert!(
            body.lines().any(|l| l.starts_with("# ")),
            "chapter `{file}` is missing a top-level `# ` heading"
        );
    }
}
