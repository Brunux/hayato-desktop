//! Single tool, alias, and deep-link registry for Hayato unified search (R20).
//!
//! Feeds:
//! - Legacy CLI / frecency alias migration (`ALIASES`, `canonical_key`);
//! - Search keywords for [`crate::menu::table`] items (`keywords_for_key`);
//! - Tier 1 missing catalog tools (`EXTRA_TOOLS`) and Tier 2 hub tabs (`HUB_TABS`).

use hayato_ui::Glyph;

use crate::menu::table::{Action, Arg, Group, MenuItem, Program};

/// Canonical identity for every non-hub tool (R22).
///
/// One name per tool: `tools::name(id)` feeds `menu/table.rs`, screen `Header`
/// subtitles, `.desktop` `Name=` checks (`tests/names.rs`), and the manual.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolId {
    Terminal,
    Filer,
    Notes,
    Download,
    Music,
    Streaming,
    Games,
    Steam,
    Browser,
    Clipboard,
    Calculator,
    Emoji,
    Reminders,
    Password,
    Translate,
    Ask,
    Dictation,
    Settings,
    WiFi,
    Bluetooth,
    Sound,
    Themes,
    Notifications,
    Software,
    BackupHealth,
    Vpn,
    Dns,
    DateTime,
    Displays,
    ScreenSharing,
    RemoteLogin,
    Swap,
    Format,
    FreeSpace,
    Activity,
    Windows,
    Applications,
    Run,
    Menu,
    Setup,
    InstallHayato,
    LoginScreen,
    Power,
    Lock,
    Screensaver,
    Suspend,
    Hibernate,
    About,
    Agents,
}

/// Compile-time canonical plain name for a tool (`IA-proposal.md` §4).
pub const fn name(id: ToolId) -> &'static str {
    match id {
        ToolId::Terminal => "Terminal",
        ToolId::Filer => "Filer",
        ToolId::Notes => "Notes",
        ToolId::Download => "Download",
        ToolId::Music => "Music",
        ToolId::Streaming => "Streaming",
        ToolId::Games => "Games",
        ToolId::Steam => "Steam",
        ToolId::Browser => "Browser",
        ToolId::Clipboard => "Clipboard",
        ToolId::Calculator => "Calculator",
        ToolId::Emoji => "Emoji",
        ToolId::Reminders => "Reminders",
        ToolId::Password => "Password",
        ToolId::Translate => "Translate",
        ToolId::Ask => "Ask",
        ToolId::Dictation => "Dictation",
        ToolId::Settings => "Settings",
        ToolId::WiFi => "Wi-Fi",
        ToolId::Bluetooth => "Bluetooth",
        ToolId::Sound => "Sound",
        ToolId::Themes => "Themes",
        ToolId::Notifications => "Notifications",
        ToolId::Software => "Software",
        ToolId::BackupHealth => "Backup & Health",
        ToolId::Vpn => "VPN",
        ToolId::Dns => "DNS",
        ToolId::DateTime => "Date & time",
        ToolId::Displays => "Displays",
        ToolId::ScreenSharing => "Screen sharing",
        ToolId::RemoteLogin => "Remote login",
        ToolId::Swap => "Swap",
        ToolId::Format => "Format",
        ToolId::FreeSpace => "Free space",
        ToolId::Activity => "Activity",
        ToolId::Windows => "Windows",
        ToolId::Applications => "Applications",
        ToolId::Run => "Run",
        ToolId::Menu => "Menu",
        ToolId::Setup => "Setup",
        ToolId::InstallHayato => "Install Hayato",
        ToolId::LoginScreen => "Login screen",
        ToolId::Power => "Power",
        ToolId::Lock => "Lock",
        ToolId::Screensaver => "Screensaver",
        ToolId::Suspend => "Suspend",
        ToolId::Hibernate => "Hibernate",
        ToolId::About => "About",
        ToolId::Agents => "Agents",
    }
}

/// Metadata linking each canonical [`ToolId`] to its menu key and `.desktop` file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolMeta {
    pub id: ToolId,
    pub key: &'static str,
    pub name: &'static str,
    pub desktop: Option<&'static str>,
}

const fn meta(id: ToolId, key: &'static str, desktop: Option<&'static str>) -> ToolMeta {
    ToolMeta {
        id,
        key,
        name: name(id),
        desktop,
    }
}

/// Canonical non-hub tool table audited by `tests/names.rs` (R22).
pub const TOOLS: &[ToolMeta] = &[
    meta(ToolId::Terminal, "terminal", None),
    meta(ToolId::Filer, "files-window", None),
    meta(ToolId::Notes, "notes", Some("org.hayato.notes.desktop")),
    meta(
        ToolId::Download,
        "download",
        Some("org.hayato.download.desktop"),
    ),
    meta(
        ToolId::Music,
        "cassette",
        Some("org.hayato.cassette.desktop"),
    ),
    meta(ToolId::Streaming, "streaming", None),
    meta(ToolId::Games, "games", Some("org.hayato.games.desktop")),
    meta(ToolId::Steam, "steam", Some("org.hayato.steam.desktop")),
    meta(ToolId::Browser, "browser", None),
    meta(
        ToolId::Clipboard,
        "clip",
        Some("org.hayato.clipboard.desktop"),
    ),
    meta(
        ToolId::Calculator,
        "calc",
        Some("org.hayato.calculator.desktop"),
    ),
    meta(ToolId::Emoji, "emoji", Some("org.hayato.emoji.desktop")),
    meta(ToolId::Reminders, "remind", None),
    meta(ToolId::Password, "password", None),
    meta(ToolId::Translate, "translate", None),
    meta(ToolId::Ask, "ask", Some("org.hayato.ask.desktop")),
    meta(
        ToolId::Dictation,
        "dictate",
        Some("org.hayato.dictate.desktop"),
    ),
    meta(
        ToolId::Settings,
        "settings",
        Some("org.hayato.settings.desktop"),
    ),
    meta(ToolId::WiFi, "wifi", Some("org.hayato.wifi.desktop")),
    meta(
        ToolId::Bluetooth,
        "bt",
        Some("org.hayato.bluetooth.desktop"),
    ),
    meta(
        ToolId::Sound,
        "audio",
        Some("org.hayato.audio-output.desktop"),
    ),
    meta(ToolId::Themes, "theme", Some("org.hayato.theme.desktop")),
    meta(
        ToolId::Notifications,
        "notify",
        Some("org.hayato.notifications.desktop"),
    ),
    meta(ToolId::Software, "software", None),
    meta(ToolId::BackupHealth, "dev", Some("org.hayato.dev.desktop")),
    meta(ToolId::Vpn, "vpn", None),
    meta(ToolId::Dns, "dns", None),
    meta(ToolId::DateTime, "tz", None),
    meta(ToolId::Displays, "display", None),
    meta(ToolId::ScreenSharing, "vnc", None),
    meta(ToolId::RemoteLogin, "ssh", None),
    meta(ToolId::Swap, "swap", None),
    meta(ToolId::Format, "format", None),
    meta(ToolId::FreeSpace, "clean", None),
    meta(ToolId::Activity, "kill", None),
    meta(ToolId::Windows, "window", None),
    meta(ToolId::Applications, "apps", None),
    meta(ToolId::Run, "run", None),
    meta(ToolId::Menu, "menu", Some("org.hayato.menu.desktop")),
    meta(ToolId::Setup, "setup", None),
    meta(
        ToolId::InstallHayato,
        "install",
        Some("org.hayato.install.desktop"),
    ),
    meta(ToolId::LoginScreen, "greeter-settings", None),
    meta(ToolId::Power, "power", Some("org.hayato.power.desktop")),
    meta(ToolId::Lock, "lock", Some("org.hayato.lock.desktop")),
    meta(
        ToolId::Screensaver,
        "screensaver",
        Some("org.hayato.screensaver.desktop"),
    ),
    meta(
        ToolId::Suspend,
        "suspend",
        Some("org.hayato.suspend.desktop"),
    ),
    meta(
        ToolId::Hibernate,
        "hibernate",
        Some("org.hayato.hibernate.desktop"),
    ),
    meta(ToolId::About, "about", Some("org.hayato.about.desktop")),
    meta(ToolId::Agents, "agents", Some("org.hayato.agents.desktop")),
];

/// A legacy key paired with its canonical key (frecency migration & CLI aliases).
pub const ALIASES: &[(&str, &str)] = &[
    ("studio", "capture:record"),
    ("camera", "capture:camera"),
    ("lens", "capture:scan"),
    ("colour", "capture:colour"),
    ("color", "capture:colour"),
    ("capture", "capture:shot"),
    ("drop", "share:receive"),
    ("qr", "share:qr"),
    ("connect", "share:phone"),
    ("share", "share:send"),
    ("find", "files:find"),
    ("grep", "files:contents"),
    ("places", "files:places"),
    ("eject", "files:places"),
    ("files", "files:browse"),
    ("controller", "games:controller"),
    ("games", "games:library"),
    ("cassette", "music:library"),
    ("media", "music:other-players"),
    ("quake", "agents:console"),
    ("model", "agents:local-model"),
    ("agents", "agents:agents"),
    ("learn", "help:manual"),
    ("keys", "help:keys"),
    ("about", "help:about"),
    ("welcome", "help:tour"),
    ("pkg", "software:packages"),
    ("software", "software:discover"),
    ("palette", "all"),
    ("kill", "activity"),
    ("dev", "backup"),
    ("tz", "date-time"),
    ("display", "displays"),
    ("vnc", "screen-sharing"),
    ("ssh", "remote-login"),
    ("files-window", "filer"),
];

/// Map a legacy key (from CLI or `~/.local/state/hayato/frecency.json`) to its
/// canonical target key, or return `key` unchanged if it has no alias.
pub fn canonical_key(key: &str) -> &str {
    ALIASES
        .iter()
        .find_map(|&(old, new)| (old == key).then_some(new))
        .unwrap_or(key)
}

/// Every legacy alias pointing to `canonical`.
pub fn aliases_for(canonical: &str) -> Vec<&'static str> {
    ALIASES
        .iter()
        .filter_map(|&(old, target)| (target == canonical).then_some(old))
        .collect()
}

/// Extra search keywords for existing [`crate::menu::table`] item keys so typing
/// old names, canonical names, or brand names always reaches them from Root.
pub fn keywords_for_key(key: &str) -> &'static [&'static str] {
    match key {
        "browser" => &["web", "chromium", "internet", "hayato-browser"],
        "all" => &["palette", "all tools", "every tool", "directory"],
        "files" => &["browse", "hayato-files", "tui"],
        "files-window" => &["filer", "files (window)", "hayato-filer", "pcmanfm", "gtk"],
        "grep" => &["contents", "ripgrep", "rg", "files contents", "search"],
        "places" => &["drives", "usb", "sd", "mount", "eject", "files places"],
        "eject" => &["places", "unmount", "usb", "sd", "drive"],
        "cassette" => &[
            "cassette",
            "music",
            "spotify",
            "library",
            "player",
            "hayato-cassette",
        ],
        "streaming" => &[
            "cast",
            "dlna",
            "upnp",
            "tv",
            "television",
            "chromecast",
            "hayato-streaming",
        ],
        "games" => &["roms", "retroarch", "library", "controller", "pad"],
        "steam" => &[
            "steam",
            "games",
            "downloader",
            "download",
            "depot",
            "valve",
            "pc",
        ],
        "capture" => &[
            "screenshot",
            "shot",
            "grimshot",
            "screen",
            "area",
            "studio",
            "lens",
        ],
        "studio" => &["record", "recording", "webcam", "video", "capture record"],
        "camera" => &["webcam", "photo", "studio", "capture camera"],
        "lens" => &["scan", "ocr", "qr", "translate", "capture scan"],
        "colour" => &["color", "picker", "hex", "eyedropper", "capture colour"],
        "share" => &["send", "localsend", "lan", "qr", "transfer"],
        "drop" => &["receive", "share receive", "phone", "upload"],
        "qr" => &["qrcode", "wifi qr", "share qr"],
        "connect" => &["phone", "kdeconnect", "share phone", "pairing"],
        "agent" => &["agents", "claude", "opencode", "default"],
        "agents" => &["claude", "codex", "opencode", "gemini", "ai"],
        "model" => &["local model", "ollama", "llama", "agents local model"],
        "settings" => &["preferences", "control center", "config"],
        "wifi" => &["net", "network", "bar-net", "wireless"],
        "bt" => &["bluetooth", "bar-bt", "headset", "pair"],
        "audio" => &[
            "audio output",
            "sound",
            "mixer",
            "volume",
            "bar-audio",
            "pipewire",
        ],
        "theme" | "theme-picker" => &[
            "themes",
            "theme selector",
            "appearance",
            "palette",
            "wallpaper",
        ],
        "notify" => &["notifications", "dnd", "history"],
        "software" => &["apps", "catalog", "updates", "discover", "cleanup"],
        "pkg" => &["packages", "apt", "software packages", "install"],
        "dev" => &[
            "developer",
            "backup",
            "health",
            "export",
            "restore",
            "diagnostics",
        ],
        "learn" => &["help", "manual", "docs", "help manual"],
        "keys" => &["keybindings", "shortcuts", "help keys", "sway"],
        "about" => &["system info", "kernel", "uptime", "help about"],
        "tz" => &["time zone", "date & time", "timezone", "clock"],
        "display" => &[
            "display arrangement",
            "displays",
            "monitor",
            "hdmi",
            "arrange",
        ],
        "vnc" => &["remote desktop", "screen sharing", "wayvnc", "vnc"],
        "ssh" => &["ssh", "remote login", "openssh"],
        "swap" => &["auxiliary swap", "swap", "memory"],
        "format" => &["format a disk", "format", "erase", "usb", "sd"],
        "clean" => &["free space", "disk usage", "ncdu", "storage"],
        "kill" => &["end a process", "activity", "processes", "cpu", "memory"],
        "install" => &["installer", "install hayato", "emmc"],
        "setup" => &["setup assistant", "personal setup", "first run"],
        "greeter-settings" => &["greeter settings", "greeter", "login screen", "greetd"],
        "apps" => &["applications", "launcher", "desktop"],
        "window" => &["window switcher", "windows", "switcher", "alt+tab"],
        "run" => &["run command", "path", "palette"],
        "media" => &["mpris", "other players", "music other players"],
        "sysmon" => &["btop", "activity", "cpu", "ram", "processes"],
        "layout-next" => &["keyboard layout", "bar-key"],
        "power" => &[
            "lock",
            "suspend",
            "hibernate",
            "logout",
            "reboot",
            "shutdown",
        ],
        _ => &[],
    }
}

/// Searchable hub tab / catalog deep-link definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeepLink {
    pub key: &'static str,
    pub label: &'static str,
    pub home: &'static str,
    pub keywords: &'static [&'static str],
    pub glyph: Glyph,
    pub action: Action,
}

const fn hayato(args: &'static [Arg]) -> Action {
    Action::Run {
        program: Program::System("hayato"),
        args,
    }
}

const fn session(name: &'static str) -> Action {
    Action::Run {
        program: Program::Session(name),
        args: &[],
    }
}

/// Catalog tools that historically had a CLI/key/script entry but no row in `ROOT`
/// or `PALETTE_EXTRA`, indexed directly in Tier 1 (`Tools`).
pub const EXTRA_TOOLS: &[(&MenuItem, &[&str])] = &[
    (
        &MenuItem {
            key: "find",
            label: "Find",
            detail: "every file under a folder, as it walks",
            glyph: Glyph::Search,
            group: Group::Work,
            action: hayato(&[Arg::Lit("menu"), Arg::Lit("find")]),
        },
        &["files find", "fd", "locate", "hayato-find"],
    ),
    (
        &MenuItem {
            key: "translate",
            label: "Translate",
            detail: "translate selected text or clipboard",
            glyph: Glyph::Globe,
            group: Group::Utilities,
            action: hayato(&[Arg::Lit("menu"), Arg::Lit("translate")]),
        },
        &["language", "languages", "ocr", "dictionary"],
    ),
    (
        &MenuItem {
            key: "controller",
            label: "Controller",
            detail: "gamepad button map & pairing",
            glyph: Glyph::Play,
            group: Group::Play,
            action: hayato(&[Arg::Lit("menu"), Arg::Lit("controller")]),
        },
        &["gamepad", "pad", "games controller", "hayato-pad"],
    ),
    (
        &MenuItem {
            key: "quake",
            label: "Quake console",
            detail: "drop-down agent console",
            glyph: Glyph::Terminal,
            group: Group::Ai,
            action: hayato(&[Arg::Lit("quake")]),
        },
        &["console", "dropdown", "scratchpad", "agents console"],
    ),
    (
        &MenuItem {
            key: "welcome",
            label: "Welcome / Tour",
            detail: "first-login briefing and 4-tab tour",
            glyph: Glyph::Sparkle,
            group: Group::System,
            action: hayato(&[
                Arg::Lit("menu"),
                Arg::Lit("welcome"),
                Arg::Lit("--briefing"),
            ]),
        },
        &["briefing", "tour", "help tour", "onboarding"],
    ),
];

/// Every hub tab deep-link across the 8 hubs, indexed in Tier 2 (`DeepLinks`).
pub const HUB_TABS: &[DeepLink] = &[
    // Files hub
    DeepLink {
        key: "files:browse",
        label: "Files › Browse",
        home: "Files",
        keywords: &["files", "hayato-files", "folders", "preview"],
        glyph: Glyph::Folder,
        action: hayato(&[
            Arg::Lit("menu"),
            Arg::Lit("files"),
            Arg::Lit("--tab"),
            Arg::Lit("browse"),
        ]),
    },
    DeepLink {
        key: "files:find",
        label: "Files › Find",
        home: "Files",
        keywords: &["find", "hayato-find", "search files", "fd"],
        glyph: Glyph::Search,
        action: hayato(&[
            Arg::Lit("menu"),
            Arg::Lit("files"),
            Arg::Lit("--tab"),
            Arg::Lit("find"),
        ]),
    },
    DeepLink {
        key: "files:contents",
        label: "Files › Contents",
        home: "Files",
        keywords: &["grep", "hayato-grep", "ripgrep", "search inside files"],
        glyph: Glyph::Search,
        action: hayato(&[
            Arg::Lit("menu"),
            Arg::Lit("files"),
            Arg::Lit("--tab"),
            Arg::Lit("contents"),
        ]),
    },
    DeepLink {
        key: "files:places",
        label: "Files › Places",
        home: "Files",
        keywords: &["places", "eject", "drives", "usb", "sd", "hayato-places"],
        glyph: Glyph::Disk,
        action: hayato(&[
            Arg::Lit("menu"),
            Arg::Lit("files"),
            Arg::Lit("--tab"),
            Arg::Lit("places"),
        ]),
    },
    // Capture hub
    DeepLink {
        key: "capture:shot",
        label: "Capture › Shot",
        home: "Capture",
        keywords: &["capture", "screenshot", "area", "window", "annotate"],
        glyph: Glyph::Capture,
        action: hayato(&[Arg::Lit("capture"), Arg::Lit("--tab"), Arg::Lit("shot")]),
    },
    DeepLink {
        key: "capture:record",
        label: "Capture › Record",
        home: "Capture",
        keywords: &[
            "studio",
            "record",
            "screen record",
            "video",
            "hayato-studio",
        ],
        glyph: Glyph::Video,
        action: hayato(&[Arg::Lit("capture"), Arg::Lit("--tab"), Arg::Lit("record")]),
    },
    DeepLink {
        key: "capture:camera",
        label: "Capture › Camera",
        home: "Capture",
        keywords: &["camera", "webcam", "photo", "hayato-camera"],
        glyph: Glyph::Camera,
        action: hayato(&[Arg::Lit("capture"), Arg::Lit("--tab"), Arg::Lit("camera")]),
    },
    DeepLink {
        key: "capture:scan",
        label: "Capture › Scan",
        home: "Capture",
        keywords: &["lens", "ocr", "qr", "translate", "hayato-lens"],
        glyph: Glyph::Eye,
        action: hayato(&[Arg::Lit("capture"), Arg::Lit("--tab"), Arg::Lit("scan")]),
    },
    DeepLink {
        key: "capture:colour",
        label: "Capture › Colour",
        home: "Capture",
        keywords: &["colour", "color", "picker", "hex", "hayato-color"],
        glyph: Glyph::Brush,
        action: hayato(&[Arg::Lit("capture"), Arg::Lit("--tab"), Arg::Lit("colour")]),
    },
    // Share hub
    DeepLink {
        key: "share:send",
        label: "Share › Send",
        home: "Share",
        keywords: &["share", "send", "localsend", "lan", "hayato-share"],
        glyph: Glyph::Qr,
        action: hayato(&[Arg::Lit("share"), Arg::Lit("--tab"), Arg::Lit("send")]),
    },
    DeepLink {
        key: "share:receive",
        label: "Share › Receive",
        home: "Share",
        keywords: &["drop", "receive", "upload", "hayato-drop"],
        glyph: Glyph::Download,
        action: hayato(&[Arg::Lit("share"), Arg::Lit("--tab"), Arg::Lit("receive")]),
    },
    DeepLink {
        key: "share:phone",
        label: "Share › Phone",
        home: "Share",
        keywords: &[
            "connect",
            "phone",
            "kdeconnect",
            "pairing",
            "hayato-connect",
        ],
        glyph: Glyph::Wifi,
        action: hayato(&[Arg::Lit("share"), Arg::Lit("--tab"), Arg::Lit("phone")]),
    },
    DeepLink {
        key: "share:qr",
        label: "Share › QR",
        home: "Share",
        keywords: &["qr", "qrcode", "wifi qr", "hayato-qr"],
        glyph: Glyph::Qr,
        action: hayato(&[Arg::Lit("share"), Arg::Lit("--tab"), Arg::Lit("qr")]),
    },
    // Agents hub
    DeepLink {
        key: "agents:agents",
        label: "Agents › Agents",
        home: "Agents",
        keywords: &["agents", "claude", "codex", "opencode", "hayato-agents"],
        glyph: Glyph::People,
        action: hayato(&[
            Arg::Lit("menu"),
            Arg::Lit("agents"),
            Arg::Lit("--tab"),
            Arg::Lit("agents"),
        ]),
    },
    DeepLink {
        key: "agents:console",
        label: "Agents › Console",
        home: "Agents",
        keywords: &["quake", "console", "dropdown", "hayato-quake"],
        glyph: Glyph::Terminal,
        action: hayato(&[
            Arg::Lit("menu"),
            Arg::Lit("agents"),
            Arg::Lit("--tab"),
            Arg::Lit("console"),
        ]),
    },
    DeepLink {
        key: "agents:local-model",
        label: "Agents › Local model",
        home: "Agents",
        keywords: &["model", "local model", "ollama", "llama", "hayato-model"],
        glyph: Glyph::Chip,
        action: hayato(&[
            Arg::Lit("menu"),
            Arg::Lit("agents"),
            Arg::Lit("--tab"),
            Arg::Lit("local"),
        ]),
    },
    // Software hub
    DeepLink {
        key: "software:discover",
        label: "Software › Discover",
        home: "Software",
        keywords: &["software", "apps", "catalog", "discover"],
        glyph: Glyph::Box,
        action: hayato(&[
            Arg::Lit("menu"),
            Arg::Lit("software"),
            Arg::Lit("--tab"),
            Arg::Lit("discover"),
        ]),
    },
    DeepLink {
        key: "software:installed",
        label: "Software › Installed",
        home: "Software",
        keywords: &["installed", "apps", "remove", "uninstall", "software"],
        glyph: Glyph::Box,
        action: hayato(&[
            Arg::Lit("menu"),
            Arg::Lit("software"),
            Arg::Lit("--tab"),
            Arg::Lit("installed"),
        ]),
    },
    DeepLink {
        key: "software:updates",
        label: "Software › Updates",
        home: "Software",
        keywords: &["updates", "upgrade", "apt", "software"],
        glyph: Glyph::Box,
        action: hayato(&[
            Arg::Lit("menu"),
            Arg::Lit("software"),
            Arg::Lit("--tab"),
            Arg::Lit("updates"),
        ]),
    },
    DeepLink {
        key: "software:packages",
        label: "Software › Packages",
        home: "Software",
        keywords: &["pkg", "packages", "apt", "hayato-pkg"],
        glyph: Glyph::Box,
        action: hayato(&[
            Arg::Lit("menu"),
            Arg::Lit("software"),
            Arg::Lit("--tab"),
            Arg::Lit("packages"),
        ]),
    },
    DeepLink {
        key: "software:cleanup",
        label: "Software › Clean up",
        home: "Software",
        keywords: &["clean", "cleanup", "free space", "software"],
        glyph: Glyph::Trash,
        action: hayato(&[
            Arg::Lit("menu"),
            Arg::Lit("software"),
            Arg::Lit("--tab"),
            Arg::Lit("cleanup"),
        ]),
    },
    // Help hub
    DeepLink {
        key: "help:manual",
        label: "Help › Manual",
        home: "Help",
        keywords: &["learn", "manual", "field manual", "docs", "hayato-learn"],
        glyph: Glyph::Book,
        action: hayato(&[
            Arg::Lit("menu"),
            Arg::Lit("help"),
            Arg::Lit("--tab"),
            Arg::Lit("manual"),
        ]),
    },
    DeepLink {
        key: "help:keys",
        label: "Help › Keys",
        home: "Help",
        keywords: &["keys", "keybindings", "shortcuts", "hayato-keys"],
        glyph: Glyph::Keyboard,
        action: hayato(&[
            Arg::Lit("menu"),
            Arg::Lit("help"),
            Arg::Lit("--tab"),
            Arg::Lit("keys"),
        ]),
    },
    DeepLink {
        key: "help:tour",
        label: "Help › Tour",
        home: "Help",
        keywords: &["welcome", "briefing", "tour", "onboarding"],
        glyph: Glyph::Sparkle,
        action: hayato(&[
            Arg::Lit("menu"),
            Arg::Lit("help"),
            Arg::Lit("--tab"),
            Arg::Lit("tour"),
        ]),
    },
    DeepLink {
        key: "help:about",
        label: "Help › About",
        home: "Help",
        keywords: &["about", "system", "kernel", "uptime", "hayato-about"],
        glyph: Glyph::Info,
        action: hayato(&[
            Arg::Lit("menu"),
            Arg::Lit("help"),
            Arg::Lit("--tab"),
            Arg::Lit("about"),
        ]),
    },
    // Games & Music
    DeepLink {
        key: "games:library",
        label: "Games › Library",
        home: "Games",
        keywords: &["games", "roms", "retroarch"],
        glyph: Glyph::Play,
        action: hayato(&[Arg::Lit("menu"), Arg::Lit("games")]),
    },
    DeepLink {
        key: "games:controller",
        label: "Games › Controller",
        home: "Games",
        keywords: &["controller", "gamepad", "pad"],
        glyph: Glyph::Play,
        action: hayato(&[Arg::Lit("menu"), Arg::Lit("controller")]),
    },
    DeepLink {
        key: "music:library",
        label: "Music › Library",
        home: "Music",
        keywords: &["cassette", "music", "spotify", "library", "hayato-cassette"],
        glyph: Glyph::Music,
        action: Action::Run {
            program: Program::System("hayato-cassette"),
            args: &[Arg::Lit("--toggle")],
        },
    },
    DeepLink {
        key: "music:other-players",
        label: "Music › Other players",
        home: "Music",
        keywords: &["media", "mpris", "playerctl", "hayato-media"],
        glyph: Glyph::Music,
        action: hayato(&[Arg::Lit("menu"), Arg::Lit("media")]),
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn canonical_aliases_resolve_legacy_keys() {
        assert_eq!(canonical_key("studio"), "capture:record");
        assert_eq!(canonical_key("lens"), "capture:scan");
        assert_eq!(canonical_key("pkg"), "software:packages");
        assert_eq!(canonical_key("keys"), "help:keys");
        assert_eq!(canonical_key("palette"), "all");
        assert_eq!(canonical_key("wifi"), "wifi");
    }

    #[test]
    fn hub_tabs_have_unique_keys_and_canonical_targets() {
        let keys: BTreeSet<&str> = HUB_TABS.iter().map(|t| t.key).collect();
        assert_eq!(keys.len(), HUB_TABS.len());
        for &(_, target) in ALIASES {
            if target.contains(':') {
                assert!(
                    keys.contains(target),
                    "alias target `{target}` missing from HUB_TABS"
                );
            }
        }
    }
}
