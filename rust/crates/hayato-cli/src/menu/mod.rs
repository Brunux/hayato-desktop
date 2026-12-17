//! `hayato menu` and `hayato menu palette` (spec 007).
//!
//! The root menu is `bar-menu` as data ([`table`]): the same rows, groups and
//! order, filtered while typing with the session's one ranking
//! ([`hayato_ui::ListState::ranked`]) and boosted by what the person launches
//! ([`frecency`]). The palette is the same surface over every row the menu
//! has, plus the framework commands that need no question and the built-in
//! themes. A chosen row is an [`Action`], run after the window is gone.

pub mod frecency;
pub mod screen;
pub mod table;

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use hayato_ui::{Card, Glyph, Row};

pub use table::{Action, Arg, Group, MenuItem, Program, SessionAction};

use frecency::Frecency;

/// Which list a menu window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Root,
    All,
}

impl Surface {
    /// Legacy alias kept for source compatibility (`menu palette` -> `menu all`).
    #[allow(non_upper_case_globals)]
    pub const Palette: Self = Self::All;
}

/// Which search tier an indexed item belongs to (R20).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SearchTier {
    Tools = 0,
    DeepLinks = 1,
    Apps = 2,
    Themes = 3,
}

/// A row at run time: a table row, a deep link, an app, or a built-in theme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub key: String,
    pub label: String,
    pub detail: String,
    pub glyph: Glyph,
    pub group: Group,
    pub action: Choice,
}

/// An indexed row searched when typing from `Alt+Space` (R20).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchItem {
    pub key: String,
    /// Canonical destination key used to deduplicate overlapping Tier 1–3 hits
    /// (e.g., `theme` vs `settings:theme` vs `org.hayato.theme.desktop`).
    pub canonical: String,
    pub label: String,
    pub home: String,
    pub detail: String,
    pub keywords: Vec<String>,
    pub glyph: Glyph,
    pub group_label: String,
    pub tier: SearchTier,
    pub action: Choice,
}

fn canonical_tool_dest(key: &str) -> String {
    match key {
        "learn" => "help:manual".to_string(),
        "keys" => "help:keys".to_string(),
        "welcome" => "help:tour".to_string(),
        "about" => "help:about".to_string(),
        "studio" => "capture:record".to_string(),
        "camera" => "capture:camera".to_string(),
        "lens" => "capture:scan".to_string(),
        "colour" => "capture:colour".to_string(),
        "drop" => "share:receive".to_string(),
        "connect" => "share:phone".to_string(),
        "qr" => "share:qr".to_string(),
        "find" => "files:find".to_string(),
        "grep" => "files:contents".to_string(),
        "places" => "files:places".to_string(),
        "pkg" => "software:packages".to_string(),
        "clean" => "software:cleanup".to_string(),
        "quake" => "agents:console".to_string(),
        "model" => "agents:local-model".to_string(),
        "controller" => "games:controller".to_string(),
        "media" => "music:other-players".to_string(),
        other => crate::tools::canonical_key(other).to_string(),
    }
}

fn canonical_settings_dest(key: &str) -> String {
    match key {
        "theme" => "theme".to_string(),
        "bt" => "bt".to_string(),
        "wifi" => "wifi".to_string(),
        "audio" => "audio".to_string(),
        "media" => "music:other-players".to_string(),
        "software" => "software:discover".to_string(),
        "updates" => "software:updates".to_string(),
        "clean" => "software:cleanup".to_string(),
        "notify" => "notify".to_string(),
        "display" => "display".to_string(),
        "dns" => "dns".to_string(),
        "vpn" => "vpn".to_string(),
        "vnc" => "vnc".to_string(),
        "ssh" => "ssh".to_string(),
        "tz" => "tz".to_string(),
        "greeter" => "greeter-settings".to_string(),
        "setup" => "setup".to_string(),
        "layout" => "layout".to_string(),
        "controller" => "games:controller".to_string(),
        "translate" => "translate".to_string(),
        "power" => "power".to_string(),
        other => format!("settings:{other}"),
    }
}

/// What an entry does: a table action, setting one built-in theme, a Settings
/// row deep-link, or a `.desktop` application launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Table(Action),
    Theme(&'static str),
    SettingsRow(&'static str),
    Desktop { argv: Vec<String> },
}

impl Entry {
    fn from_item(item: &MenuItem) -> Self {
        Self {
            key: item.key.to_string(),
            label: item.label.to_string(),
            detail: item.detail.to_string(),
            glyph: item.glyph,
            group: item.group,
            action: Choice::Table(item.action),
        }
    }

    pub fn row(&self, boost: u32) -> Row {
        Row::new(self.label.clone())
            .glyph(self.glyph)
            .detail(self.detail.clone())
            .value(self.group.label())
            .boost(boost)
    }
}

/// What the rows say that depends on this machine: which agent the AI rows
/// start, so a row tells the person what it will do before they choose it.
#[derive(Clone, Debug, Default)]
pub struct Context {
    /// The default agent's name, `●`-marked like the Agents menu marks it.
    pub agent: Option<String>,
    /// Why the Ask row's agent is not the default, when it is not.
    pub ask: Option<String>,
    /// Whether voice dictation is currently recording (`XDG_RUNTIME_DIR/dictate/pid`).
    pub dictate_recording: bool,
    /// Whether the system is booted from live media (`/run/live`), promoting
    /// `Install Hayato` into the adaptive Recent slot.
    pub live_media: bool,
    /// Whether a Studio screen recording is active, promoting `Stop recording`
    /// into the adaptive Recent slot.
    pub recording_active: bool,
}

impl Context {
    pub fn from_vars(vars: &BTreeMap<String, String>) -> Self {
        let default = crate::ask::default_agent(vars).unwrap_or_else(|| "opencode".to_string());
        let ask = crate::ask::choose(vars).map(|choice| match choice.note {
            Some(note) => note,
            None => format!("{}, the answer here", choice.agent.name()),
        });
        let recording_active = vars
            .get("XDG_RUNTIME_DIR")
            .filter(|d| !d.is_empty())
            .is_some_and(|dir| {
                Path::new(dir).join("hayato-studio/session.json").exists()
                    || Path::new(dir).join("hayato-studio/pid").exists()
            })
            || hayato_ui::recording::is_recording();
        Self {
            agent: Some(default),
            ask,
            dictate_recording: crate::system::dictate::is_recording(),
            live_media: !Path::new("/etc/hayato/installation").exists(),
            recording_active,
        }
    }
}

fn apply_context_details(entries: &mut [Entry], context: &Context) {
    for entry in entries {
        match entry.key.as_str() {
            "agent" => {
                if let Some(agent) = &context.agent {
                    entry.detail = format!("\u{25cf} {agent}, in ~/Work");
                }
            }
            "ask" => {
                if let Some(ask) = &context.ask {
                    entry.detail = ask.clone();
                }
            }
            "dictate" if context.dictate_recording => {
                entry.label = "Stop dictation".to_string();
                entry.detail =
                    "\u{25cf} recording \u{00b7} transcribe and type into window".to_string();
            }
            _ => {}
        }
    }
}

/// The rows of a surface, in the order they are drawn when nothing is typed.
pub fn entries(surface: Surface, context: &Context) -> Vec<Entry> {
    let mut entries: Vec<Entry> = table::ROOT
        .iter()
        .filter(|item| surface == Surface::Root || item.action != Action::AllTools)
        .map(Entry::from_item)
        .collect();
    if surface == Surface::All {
        entries.extend(table::PALETTE_EXTRA.iter().map(Entry::from_item));
        entries.extend(
            crate::tools::EXTRA_TOOLS
                .iter()
                .map(|(item, _)| Entry::from_item(item)),
        );
        for slug in hayato_theme::builtin::slugs() {
            entries.push(Entry {
                key: format!("theme-{slug}"),
                label: format!("Theme: {}", title(slug)),
                detail: "the palette and its wallpaper".to_string(),
                glyph: Glyph::Theme,
                group: Group::System,
                action: Choice::Theme(slug),
            });
        }
        // Keep every group contiguous so `Surface::All` draws one heading per group.
        entries.sort_by_key(|entry| entry.group.order());
    }
    apply_context_details(&mut entries, context);
    entries
}

/// Every static entry indexed by the root search (`--rows --all`):
/// Tier 1 (all tools), Tier 2 (hub tabs + 54 Settings rows), and Tier 4 (themes).
pub fn indexed_entries(context: &Context) -> Vec<SearchItem> {
    let mut out = Vec::new();

    // Tier 1: Tools (`ROOT` + `PALETTE_EXTRA` + catalog `EXTRA_TOOLS`)
    let mut tier1: Vec<Entry> = table::ROOT
        .iter()
        .chain(table::PALETTE_EXTRA.iter())
        .map(Entry::from_item)
        .collect();
    tier1.extend(
        crate::tools::EXTRA_TOOLS
            .iter()
            .map(|(item, _)| Entry::from_item(item)),
    );
    apply_context_details(&mut tier1, context);
    for entry in tier1 {
        let mut keywords: Vec<String> = crate::tools::keywords_for_key(&entry.key)
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        if let Some((_, extra_kw)) = crate::tools::EXTRA_TOOLS
            .iter()
            .find(|(item, _)| item.key == entry.key)
        {
            keywords.extend(extra_kw.iter().map(|s| (*s).to_string()));
        }
        let home = entry.group.heading().to_string();
        let canonical = canonical_tool_dest(&entry.key);
        out.push(SearchItem {
            key: entry.key,
            canonical,
            label: entry.label,
            home,
            detail: entry.detail,
            keywords,
            glyph: entry.glyph,
            group_label: entry.group.label().to_string(),
            tier: SearchTier::Tools,
            action: entry.action,
        });
    }

    // Tier 2a: Hub tabs
    for tab in crate::tools::HUB_TABS {
        out.push(SearchItem {
            key: tab.key.to_string(),
            canonical: tab.key.to_string(),
            label: tab.label.to_string(),
            home: tab.home.to_string(),
            detail: tab.home.to_string(),
            keywords: tab.keywords.iter().map(|s| (*s).to_string()).collect(),
            glyph: tab.glyph,
            group_label: tab.home.to_lowercase(),
            tier: SearchTier::DeepLinks,
            action: Choice::Table(tab.action),
        });
    }

    // Tier 2b: All Settings rows
    for (key, label, runs_cmd, section_label, section_glyph) in
        crate::system::settings::rows_with_section()
    {
        let home = format!("Settings \u{203a} {section_label}");
        let glyph = match key {
            "bt-radio" | "bt" => Glyph::Bluetooth,
            "audio" => Glyph::Volume,
            "media" => Glyph::Music,
            "dnd" | "notify" => Glyph::Bell,
            "theme" => Glyph::Theme,
            _ => section_glyph,
        };
        out.push(SearchItem {
            key: format!("settings:{key}"),
            canonical: canonical_settings_dest(key),
            label: label.to_string(),
            home: home.clone(),
            detail: home,
            keywords: vec![
                key.to_string(),
                section_label.to_lowercase(),
                runs_cmd.to_lowercase(),
            ],
            glyph,
            group_label: "settings".to_string(),
            tier: SearchTier::DeepLinks,
            action: Choice::SettingsRow(key),
        });
    }

    // Tier 4: Themes
    for slug in hayato_theme::builtin::slugs() {
        let key = format!("theme-{slug}");
        out.push(SearchItem {
            canonical: key.clone(),
            key,
            label: format!("Theme: {}", title(slug)),
            home: "Settings \u{203a} Appearance".to_string(),
            detail: "the palette and its wallpaper".to_string(),
            keywords: vec![slug.to_string(), "theme".to_string(), "palette".to_string()],
            glyph: Glyph::Theme,
            group_label: "theme".to_string(),
            tier: SearchTier::Themes,
            action: Choice::Theme(slug),
        });
    }

    out
}

/// Convert a scanned `.desktop` entry into a Tier 3 (`Apps`) search item, or
/// return `None` when its `Exec=` cannot form an argv vector.
pub fn desktop_search_item(entry: &crate::system::apps::DesktopEntry) -> Option<SearchItem> {
    let words = crate::system::apps::split_exec_words(&entry.exec);
    if words.is_empty() {
        return None;
    }
    let argv = if entry.terminal {
        let mut prefixed = Vec::with_capacity(words.len() + 2);
        prefixed.push("foot".to_string());
        prefixed.push("-e".to_string());
        prefixed.extend(words);
        prefixed
    } else {
        words
    };
    let mut keywords = Vec::new();
    if let Some(comment) = &entry.comment {
        keywords.push(comment.to_lowercase());
    }
    for cat in &entry.categories {
        keywords.push(cat.to_lowercase());
    }
    let key = format!(
        "app:{}",
        entry
            .name
            .to_lowercase()
            .replace(|c: char| !c.is_ascii_alphanumeric(), "-")
    );
    let canonical = argv
        .first()
        .and_then(|prog| crate::command::resolve(prog, &argv[1..]).ok())
        .map(|res| match res.spec.path {
            "menu theme" => "theme".to_string(),
            "menu bluetooth" => "bt".to_string(),
            "menu net" => "wifi".to_string(),
            "menu audio" => "audio".to_string(),
            "menu capture" | "capture" => "capture".to_string(),
            "menu studio" => "capture:record".to_string(),
            "menu lens" => "capture:scan".to_string(),
            "menu colour" => "capture:colour".to_string(),
            "share" => "share".to_string(),
            "connect" => "share:phone".to_string(),
            "menu drop" => "share:receive".to_string(),
            "menu qr" => "share:qr".to_string(),
            "menu help" | "menu learn" => "help:manual".to_string(),
            "menu keys" => "help:keys".to_string(),
            "menu about" => "help:about".to_string(),
            "menu software" => "software:discover".to_string(),
            "menu pkg" => "software:packages".to_string(),
            "menu clean" => "software:cleanup".to_string(),
            "menu files" => "files".to_string(),
            "menu settings" => "settings".to_string(),
            "menu agents" => "agents".to_string(),
            "menu games" => "games".to_string(),
            "menu steam" => "steam".to_string(),
            "menu notes" => "notes".to_string(),
            "menu clip" => "clip".to_string(),
            "menu notify" => "notify".to_string(),
            "menu calc" => "calc".to_string(),
            "menu emoji" => "emoji".to_string(),
            "menu download" => "download".to_string(),
            "menu dev" => "dev".to_string(),
            "menu power" => "power".to_string(),
            "installer" => "install".to_string(),
            _ => key.clone(),
        })
        .unwrap_or_else(|| key.clone());
    Some(SearchItem {
        canonical,
        key,
        label: entry.name.clone(),
        home: "Applications".to_string(),
        detail: entry
            .comment
            .clone()
            .unwrap_or_else(|| "Application".to_string()),
        keywords,
        glyph: crate::system::apps::entry_glyph(entry),
        group_label: "app".to_string(),
        tier: SearchTier::Apps,
        action: Choice::Desktop { argv },
    })
}

/// `rose-pine` → `Rose Pine`.
fn title(slug: &str) -> String {
    slug.split('-')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The frecency file, beside the other state the framework keeps.
pub fn frecency_path(state: &Path) -> PathBuf {
    state.join("frecency.json")
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Where a session script lives: the same directory `bar-menu` ran from.
pub fn session_bin(vars: &BTreeMap<String, String>) -> PathBuf {
    let config = match vars.get("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(vars.get("HOME").map(String::as_str).unwrap_or("/")).join(".config"),
    };
    config.join("bin")
}

/// The argument vector a [`Choice`] runs, or `None` for one the menu does
/// itself (the password, the Ask strip, the power list, a session action).
pub fn argv(choice: Choice, vars: &BTreeMap<String, String>, exe: &str) -> Option<Vec<String>> {
    let home = vars.get("HOME").cloned().unwrap_or_else(|| "/".to_string());
    match choice {
        Choice::Theme(slug) => Some(vec![
            exe.to_string(),
            "theme".to_string(),
            "set".to_string(),
            slug.to_string(),
        ]),
        Choice::SettingsRow(key) => Some(vec![
            exe.to_string(),
            "menu".to_string(),
            "settings".to_string(),
            "--row".to_string(),
            key.to_string(),
        ]),
        Choice::Desktop { argv } => Some(argv),
        Choice::Table(Action::Run { program, args }) => {
            let mut argv = vec![match program {
                Program::Session(name) => session_bin(vars).join(name).display().to_string(),
                Program::System(name) => name.to_string(),
                Program::Hayato => exe.to_string(),
            }];
            argv.extend(args.iter().map(|arg| match arg {
                Arg::Lit(text) => text.to_string(),
                Arg::Home => home.clone(),
            }));
            Some(argv)
        }
        Choice::Table(_) => None,
    }
}

/// What a row runs, in the words `check-system.sh` matches (`menu --rows`):
/// the program by its bare name - a session script or one from `PATH` - and
/// its literal words, `~` for the home directory, and `menu:<what>` for an
/// action the menu does in its own window.
pub fn runs(choice: Choice) -> String {
    match choice {
        Choice::Theme(slug) => format!("hayato theme set {slug}"),
        Choice::SettingsRow(key) => format!("hayato menu settings --row {key}"),
        Choice::Desktop { argv } => argv.join(" "),
        Choice::Table(Action::Run { program, args }) => {
            let mut words = vec![match program {
                Program::Session(name) | Program::System(name) => name,
                Program::Hayato => "hayato",
            }];
            words.extend(args.iter().map(|arg| match arg {
                Arg::Lit(text) => text,
                Arg::Home => "~",
            }));
            words.join(" ")
        }
        Choice::Table(Action::Password) => "menu:password".to_string(),
        Choice::Table(Action::Ask) => "menu:ask".to_string(),
        Choice::Table(Action::Power) => "menu:power".to_string(),
        Choice::Table(Action::AllTools) => "menu:all".to_string(),
        Choice::Table(Action::Session(action)) => format!("menu:{action:?}").to_lowercase(),
    }
}

/// Start `argv` detached from the window: a new session (`setsid`), no
/// terminal, the home directory as its working directory. The window closes
/// right after, and a SIGHUP from the closing `foot` must not reach the
/// program the person chose.
pub fn spawn_detached(argv: &[String], home: &str) -> io::Result<()> {
    use std::os::unix::process::CommandExt;
    let Some((program, args)) = argv.split_first() else {
        return Err(io::Error::other("an empty command"));
    };
    let mut command = Command::new(program);
    command
        .args(args)
        .env_remove("HAYATO_UI")
        .current_dir(home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: setsid is async-signal-safe, the only call between fork and exec.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command.spawn()?;
    let _ = child.try_wait();
    Ok(())
}

/// What a session action runs, in order: the commands `hayato-power` runs.
/// Suspend, hibernate, reboot and poweroff are logind methods the active
/// session may call, so none of them goes through sudo (invariant 31): an
/// installed system needs a password for sudo, and a power key cannot ask.
pub fn session_attempts(action: SessionAction) -> Vec<Vec<&'static str>> {
    match action {
        SessionAction::Lock => vec![vec!["sway-lock"]],
        // The lock is a step of its own in `run_session`: it has to come up
        // before the machine goes down, and `--wait` is what says it did.
        SessionAction::Suspend => vec![vec!["sway-suspend"]],
        SessionAction::Hibernate => vec![vec!["systemctl", "hibernate"]],
        SessionAction::Logout => vec![vec!["swaymsg", "exit"]],
        SessionAction::Reboot => vec![vec!["systemctl", "reboot"]],
        SessionAction::Poweroff => vec![vec!["systemctl", "poweroff"]],
    }
}

/// Run a session action; a failure is a critical card, never silence.
pub fn run_session(action: SessionAction) -> bool {
    // Lock first, then sleep: a resume that lands on an unlocked desktop is a
    // hole, and `sway-lock --wait` is the bounded wait that makes the lock be
    // up before the machine goes down (the same order the key binding has).
    if action == SessionAction::Suspend && !run_one(&["sway-lock", "--wait"]) {
        let _ = Card::new("Suspend")
            .body("The screen could not be locked, so the machine was not suspended.")
            .urgency(hayato_ui::Urgency::Critical)
            .send();
        return false;
    }
    let attempts = session_attempts(action);
    for attempt in &attempts {
        if run_one(attempt) {
            return true;
        }
    }
    let first = attempts[0].join(" ");
    let tried = if attempts.len() > 1 {
        format!("{first} failed, and so did the fallback")
    } else {
        format!("{first} failed")
    };
    let _ = Card::new("Power")
        .body(format!(
            "Could not {} ({tried})",
            action.verb().to_lowercase()
        ))
        .urgency(hayato_ui::Urgency::Critical)
        .send();
    false
}

/// One command, its own process group's business, its answer as a bool.
fn run_one(argv: &[&str]) -> bool {
    use std::os::unix::process::CommandExt;
    let Some((program, args)) = argv.split_first() else {
        return false;
    };
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    command
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

/// 16 random bytes as 32 hex characters, from the kernel's generator: no `+`,
/// `/` or `=` to re-quote when the password is pasted (the rule `bar-menu`
/// followed with `openssl rand -hex 16`).
pub fn password() -> io::Result<String> {
    use std::io::Read;
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Remember a launch; a history that cannot be written is not worth a failure.
pub fn remember(state: &Path, key: &str) {
    let mut frecency = Frecency::load(frecency_path(state));
    frecency.record(key, now());
    let _ = frecency.save();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn vars() -> BTreeMap<String, String> {
        [("HOME", "/home/b"), ("PATH", "/usr/bin")]
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn menu_table_has_no_dupes() {
        for surface in [Surface::Root, Surface::Palette] {
            let mut keys = BTreeSet::new();
            let mut labels = BTreeSet::new();
            for entry in entries(surface, &Context::default()) {
                assert!(
                    keys.insert(entry.key.clone()),
                    "duplicate key {}",
                    entry.key
                );
                assert!(
                    labels.insert(entry.label.clone()),
                    "duplicate label {}",
                    entry.label
                );
            }
        }
        for item in table::POWER {
            assert!(
                table::ROOT.iter().all(|root| root.key != item.key),
                "{} is both a root row and a power row",
                item.key
            );
        }
    }

    #[test]
    fn the_bars_click_only_functions_are_in_the_palette() {
        // A keyboard or touch user reaches what the bar's clicks do: the
        // system monitor (custom/sysmon) and the layout cycle (keyboard pill).
        let keys: Vec<&str> = table::PALETTE_EXTRA.iter().map(|i| i.key).collect();
        assert!(keys.contains(&"sysmon"));
        assert!(keys.contains(&"layout-next"));
        let all: Vec<&str> = table::ROOT
            .iter()
            .chain(table::PALETTE_EXTRA)
            .map(|i| i.key)
            .collect();
        for key in &all {
            assert_eq!(all.iter().filter(|k| *k == key).count(), 1, "{key} twice");
        }
    }

    #[test]
    fn the_root_menu_keeps_every_bar_menu_row() {
        // Every legacy bar-menu key remains reachable in ROOT or PALETTE_EXTRA,
        // and ROOT itself stays focused with zero duplicate/overlapping entries.
        let all_keys: Vec<&str> = table::ROOT
            .iter()
            .chain(table::PALETTE_EXTRA)
            .map(|i| i.key)
            .collect();
        for required in table::BAR_MENU_KEYS {
            assert!(
                all_keys.contains(required),
                "bar-menu row `{required}` missing from ROOT and PALETTE_EXTRA"
            );
        }
        let root_keys: Vec<&str> = table::ROOT.iter().map(|i| i.key).collect();
        assert_eq!(
            root_keys.len(),
            20,
            "curated root must stay <= 20 fixed rows (R21)"
        );
        assert!(root_keys.contains(&"terminal"));
        assert!(root_keys.contains(&"browser"));
        assert!(root_keys.contains(&"files"));
        assert!(root_keys.contains(&"files-window"));
        assert!(root_keys.contains(&"remind"));
        assert!(root_keys.contains(&"capture"));
        assert!(root_keys.contains(&"share"));
        assert!(root_keys.contains(&"dictate"));
        assert!(root_keys.contains(&"cassette"));
        assert!(root_keys.contains(&"steam"));
        assert!(root_keys.contains(&"all"));
        assert!(!root_keys.contains(&"drop"));
        assert!(!root_keys.contains(&"camera"));
        assert!(!root_keys.contains(&"qr"));
    }

    #[test]
    fn the_groups_read_in_bar_menus_order() {
        let mut seen: Vec<Group> = Vec::new();
        for item in table::ROOT {
            if seen.last() != Some(&item.group) {
                assert!(
                    !seen.contains(&item.group),
                    "{} breaks its group {:?} in two",
                    item.key,
                    item.group
                );
                seen.push(item.group);
            }
        }
        assert_eq!(
            seen,
            vec![
                Group::Work,
                Group::Capture,
                Group::Play,
                Group::Ai,
                Group::System,
                Group::Session,
            ]
        );
    }

    #[test]
    fn action_never_contains_a_shell_metacharacter() {
        // A row is a program and its words. Nothing in the table may look like
        // shell, because nothing in the table is ever given to one - and a row
        // that needed `;`, `|` or `$` would be a row that needs a shell.
        const META: &[char] = &[
            ';', '|', '&', '$', '`', '<', '>', '(', ')', '{', '}', '*', '?', '\\', '\n', '"', '\'',
        ];
        let all = table::ROOT
            .iter()
            .chain(table::POWER)
            .chain(table::PALETTE_EXTRA);
        for item in all {
            if let Action::Run { program, args } = item.action {
                let name = match program {
                    Program::Session(n) | Program::System(n) => n,
                    Program::Hayato => "hayato",
                };
                assert!(
                    !name.contains(META) && !name.contains(' '),
                    "{}: {name}",
                    item.key
                );
                assert!(
                    !matches!(name, "sh" | "bash" | "dash" | "zsh"),
                    "{} runs a shell",
                    item.key
                );
                for arg in args {
                    if let Arg::Lit(text) = arg {
                        assert!(!text.contains(META), "{}: {text:?}", item.key);
                        assert_ne!(*text, "-c", "{} passes -c", item.key);
                    }
                }
            }
        }
        // And the argument vectors the actions become carry no shell either.
        for entry in entries(Surface::Palette, &Context::default()) {
            if let Some(argv) = argv(entry.action, &vars(), "/usr/bin/hayato") {
                assert!(!argv.iter().any(|a| a == "-c"), "{}: {argv:?}", entry.key);
            }
        }
    }

    #[test]
    fn a_row_becomes_its_program_and_its_words() {
        let v = vars();
        let get = |key: &str| {
            entries(Surface::Palette, &Context::default())
                .into_iter()
                .find(|e| e.key == key)
                .unwrap()
                .action
        };
        assert_eq!(
            argv(get("files"), &v, "/usr/bin/hayato").unwrap(),
            vec!["/home/b/.config/bin/hayato-files"]
        );
        assert_eq!(
            argv(get("files-window"), &v, "/usr/bin/hayato").unwrap(),
            vec!["hayato-filer", "/home/b"]
        );
        assert_eq!(
            argv(get("agent"), &v, "/usr/bin/hayato").unwrap(),
            vec!["/home/b/.config/bin/hayato-agents", "--default"]
        );
        assert_eq!(
            argv(get("theme-next"), &v, "/usr/bin/hayato").unwrap(),
            vec!["/usr/bin/hayato", "theme", "next"]
        );
        assert_eq!(
            argv(get("theme-rose-pine"), &v, "/usr/bin/hayato").unwrap(),
            vec!["/usr/bin/hayato", "theme", "set", "rose-pine"]
        );
        // The rows the menu does itself have no command line at all.
        for key in ["password", "ask", "power"] {
            assert_eq!(argv(get(key), &v, "/usr/bin/hayato"), None, "{key}");
        }
    }

    #[test]
    fn rows_say_what_they_run_in_the_words_the_check_matches() {
        let rows = entries(Surface::All, &Context::default());
        let runs_of = |key: &str| runs(rows.iter().find(|e| e.key == key).unwrap().action.clone());
        assert_eq!(runs_of("dev"), "hayato menu dev");
        assert_eq!(runs_of("agent"), "hayato-agents --default");
        assert_eq!(runs_of("files-window"), "hayato-filer ~");
        assert_eq!(runs_of("ssh"), "hayato menu ssh");
        assert_eq!(runs_of("theme-next"), "hayato theme next");
        assert_eq!(runs_of("theme-nord"), "hayato theme set nord");
        assert_eq!(runs_of("ask"), "menu:ask");
        assert_eq!(runs_of("power"), "menu:power");
        assert_eq!(runs_of("password"), "menu:password");
    }

    #[test]
    fn the_session_actions_run_what_rofi_power_runs() {
        assert_eq!(
            session_attempts(SessionAction::Reboot),
            vec![vec!["systemctl", "reboot"]]
        );
        assert_eq!(
            session_attempts(SessionAction::Poweroff),
            vec![vec!["systemctl", "poweroff"]]
        );
        assert_eq!(
            session_attempts(SessionAction::Logout),
            vec![vec!["swaymsg", "exit"]]
        );
        assert_eq!(
            session_attempts(SessionAction::Lock),
            vec![vec!["sway-lock"]]
        );
        // The lock is a separate step before this one, not part of it.
        assert_eq!(
            session_attempts(SessionAction::Suspend),
            vec![vec!["sway-suspend"]]
        );
        assert_eq!(
            session_attempts(SessionAction::Hibernate),
            vec![vec!["systemctl", "hibernate"]]
        );
        // Invariant 31: no power action reaches sudo.
        for action in [
            SessionAction::Suspend,
            SessionAction::Hibernate,
            SessionAction::Reboot,
            SessionAction::Poweroff,
        ] {
            assert!(session_attempts(action).iter().all(|a| a[0] != "sudo"));
        }
    }

    #[test]
    fn only_the_three_that_end_the_session_ask() {
        assert!(!SessionAction::Lock.ends_session());
        assert!(!SessionAction::Suspend.ends_session());
        assert!(!SessionAction::Hibernate.ends_session());
        assert!(SessionAction::Logout.ends_session());
        assert!(SessionAction::Reboot.ends_session());
        assert!(SessionAction::Poweroff.ends_session());
    }

    #[test]
    fn the_rows_say_which_agent_they_start() {
        let context = Context {
            agent: Some("claude".to_string()),
            ask: Some("Claude Code, the answer here".to_string()),
            ..Context::default()
        };
        let rows = entries(Surface::All, &context);
        let detail = |key: &str| rows.iter().find(|e| e.key == key).unwrap().detail.clone();
        assert_eq!(detail("agent"), "\u{25cf} claude, in ~/Work");
        assert_eq!(detail("ask"), "Claude Code, the answer here");
    }

    #[test]
    fn the_password_is_32_hex_characters() {
        let a = password().unwrap();
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, password().unwrap());
    }

    #[test]
    fn a_theme_slug_reads_as_a_name() {
        assert_eq!(title("rose-pine"), "Rose Pine");
        assert_eq!(title("solarized"), "Solarized");
    }

    #[test]
    fn indexed_entries_cover_tools_hub_tabs_settings_and_themes_without_dupes() {
        let items = indexed_entries(&Context::default());
        let mut keys = BTreeSet::new();
        for item in &items {
            assert!(
                keys.insert(item.key.clone()),
                "duplicate indexed key {}",
                item.key
            );
        }
        for (row_key, _, _) in crate::system::settings::rows() {
            assert!(
                keys.contains(&format!("settings:{row_key}")),
                "missing Settings row `settings:{row_key}` from indexed_entries"
            );
        }
        for tab in crate::tools::HUB_TABS {
            assert!(keys.contains(tab.key), "missing hub tab `{}`", tab.key);
        }
    }
}
