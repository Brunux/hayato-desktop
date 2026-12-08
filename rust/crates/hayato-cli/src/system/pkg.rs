//! Package search, install, remove, and system upgrade (`hayato-pkg`, `hayato menu pkg`).
//!
//! Searches Debian repositories with `apt-cache search`, marks installed
//! packages via `dpkg-query`, and runs `apt-get install`, `remove`, `update`,
//! and `full-upgrade` asynchronously inside an in-window [`TaskView`] with
//! step checklists and streaming logs — never blocking the UI thread or
//! spawning external notifications.

use std::cell::Cell;
use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use hayato_ui::widgets::{BRAILLE_SPINNER, Confirm, ConfirmAction, put, put_trunc};
use hayato_ui::{
    BodyCtx, ColorRole, Design, Glyph, Header, Input, KeyHint, ListAction, ListState, Outcome, Row,
    Screen, TaskView, TextStyle, draw_card, draw_empty, draw_filter_bar,
};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use crate::system::missing;
use crate::system::pkg_guard::{self, Verdict};
use crate::system::privileged;

/// A package entry.
#[derive(Clone, Debug)]
pub struct PackageEntry {
    pub name: String,
    pub description: String,
    pub installed: bool,
}

/// Cached metadata from `apt-cache show <pkg>`.
#[derive(Clone, Debug, Default)]
pub struct PackageInfo {
    pub version: String,
    pub section: String,
    pub installed_size: String,
    pub homepage: String,
    pub description: Vec<String>,
}

/// The transaction a guard prompt is holding back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pending {
    Install(String),
    Remove(String),
    FullUpgrade,
}

/// The simulation said something the person must see before (or instead of)
/// running the transaction: a warning with a Cancel-first confirm, or a block
/// with no way forward.
pub enum GuardPrompt {
    Warn { pending: Pending, confirm: Confirm },
    Blocked { title: String, lines: Vec<String> },
}

/// Result returned by a background search or safety simulation.
enum PkgWorkResult {
    Search {
        query: String,
        packages: Vec<PackageEntry>,
        first_info: Option<(String, PackageInfo)>,
    },
    Guard {
        pending: Pending,
        verdict: Result<Verdict, String>,
    },
}

/// Opaque channel handle for an in-flight background search or safety check.
pub struct PkgWork(Receiver<PkgWorkResult>);

/// Stage of the package screen. `Installing` owns the task view, so a stage
/// that says "installing" cannot exist without the view that draws it.
pub enum PkgStage {
    Query,
    Results,
    Working {
        card_title: &'static str,
        title: String,
        detail: String,
        work: PkgWork,
        return_to_results: bool,
        started_at: Instant,
        tick: usize,
    },
    Guard(Box<GuardPrompt>),
    Installing(Box<TaskView>),
}

/// The Package Manager Studio screen state.
pub struct PkgScreen {
    input: Input,
    packages: Vec<PackageEntry>,
    detail_cache: HashMap<String, PackageInfo>,
    list: ListState,
    quick_list: ListState,
    header: Header,
    keybar: Vec<KeyHint>,
    results_keyhints: Vec<KeyHint>,
    working_keyhints: Vec<KeyHint>,
    guard_keyhints: Vec<KeyHint>,
    rows_height: Cell<u16>,
    stage: PkgStage,
    query: String,
}

impl Default for PkgScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl PkgScreen {
    /// True when the package screen is showing a modal confirmation, progress spinner, or
    /// running APT task where the parent tabbed hub must not steal `Tab` navigation.
    pub fn is_modal(&self) -> bool {
        !matches!(self.stage, PkgStage::Query | PkgStage::Results)
    }
    pub fn new() -> Self {
        let list = ListState::new().with_empty("no packages matched").ranked();
        let mut quick_list = ListState::new();
        quick_list.set_rows(vec![
            Row::new("Update package lists")
                .glyph(Glyph::Sync)
                .detail("apt-get update \u{00b7} refresh repository indexes (Ctrl+U)")
                .value("update"),
            Row::new("Upgrade installed packages")
                .glyph(Glyph::Sparkles)
                .detail("apt-get update && apt-get full-upgrade -y (Ctrl+G)")
                .value("upgrade"),
        ]);

        Self {
            input: Input::new(),
            packages: Vec::new(),
            detail_cache: HashMap::new(),
            list,
            quick_list,
            header: Header::new("Hayato")
                .subtitle("Packages")
                .status("Type a package name and press Enter \u{00b7} or pick an action below"),
            keybar: vec![
                KeyHint::new("Enter", "search / run"),
                KeyHint::new("^U", "apt update"),
                KeyHint::new("^G", "full-upgrade"),
                KeyHint::new("Esc", "close"),
            ],
            results_keyhints: vec![
                KeyHint::new("Enter", "install"),
                KeyHint::new("^X", "remove"),
                KeyHint::new("^U", "apt update"),
                KeyHint::new("^G", "full-upgrade"),
                KeyHint::new("Esc", "new search"),
            ],
            working_keyhints: vec![KeyHint::new("Esc", "cancel")],
            rows_height: Cell::new(16),
            guard_keyhints: Vec::new(),
            stage: PkgStage::Query,
            query: String::new(),
        }
    }

    /// A search that is already typed (the Find/Grep screen sends the person
    /// here with the package that provides the missing tool).
    pub fn new_with_query(query: Option<&str>) -> Self {
        let mut screen = Self::new();
        if let Some(query) = query.filter(|query| !query.trim().is_empty()) {
            screen.input = Input::with_text(query.to_string());
            screen.search(query);
        }
        screen
    }

    fn load_installed() -> std::collections::HashSet<String> {
        let mut installed = std::collections::HashSet::new();
        let output = Command::new("dpkg-query")
            .args(["-W", "-f=${db:Status-Abbrev}${Package}\n"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output();
        if let Ok(output) = output
            && output.status.success()
        {
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout.lines() {
                if let Some(pkg) = line.strip_prefix("ii ") {
                    installed.insert(pkg.trim().to_string());
                } else if let Some(pkg) = line.strip_prefix("ii") {
                    installed.insert(pkg.trim().to_string());
                }
            }
        }
        installed
    }

    fn fetch_package_info(name: &str, fallback_desc: &str) -> PackageInfo {
        let output = Command::new("apt-cache")
            .args(["show", "--", name])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output();
        match output {
            Ok(out) if out.status.success() => {
                parse_apt_show(&String::from_utf8_lossy(&out.stdout))
            }
            _ => PackageInfo {
                description: vec![fallback_desc.to_string()],
                ..Default::default()
            },
        }
    }

    fn execute_search(query: &str) -> (Vec<PackageEntry>, Option<(String, PackageInfo)>) {
        let (output, installed) = std::thread::scope(|scope| {
            let inst_handle = scope.spawn(Self::load_installed);
            let out = Command::new("apt-cache")
                .args(["search", "--", query])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .output();
            let inst = inst_handle.join().unwrap_or_default();
            (out, inst)
        });
        let mut packages = Vec::new();

        if let Ok(output) = output
            && output.status.success()
        {
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout.lines().take(80) {
                if let Some(dash_pos) = line.find(" - ") {
                    let name = line[..dash_pos].trim().to_string();
                    let desc = line[dash_pos + 3..].chars().take(72).collect::<String>();
                    packages.push(PackageEntry {
                        installed: installed.contains(&name),
                        name,
                        description: desc,
                    });
                } else if !line.is_empty() {
                    let name = line.trim().to_string();
                    packages.push(PackageEntry {
                        installed: installed.contains(&name),
                        name,
                        description: String::new(),
                    });
                }
            }
        }

        packages.sort_by(|a, b| {
            let a_exact = a.name == query;
            let b_exact = b.name == query;
            b_exact
                .cmp(&a_exact)
                .then_with(|| b.installed.cmp(&a.installed))
                .then_with(|| a.name.cmp(&b.name))
        });

        let first_info = packages.first().map(|first| {
            (
                first.name.clone(),
                Self::fetch_package_info(&first.name, &first.description),
            )
        });
        (packages, first_info)
    }

    pub fn search(&mut self, query: &str) {
        let q = query.trim().to_string();
        if q.is_empty() {
            return;
        }
        let return_to_results =
            matches!(self.stage, PkgStage::Results) && !self.packages.is_empty();
        self.query = q.clone();
        let (tx, rx) = mpsc::channel();
        let title = format!("Searching Debian APT for \"{q}\"");
        self.header = Header::new("Hayato")
            .subtitle("Packages")
            .status(format!("{} {title}…", BRAILLE_SPINNER[0]));
        self.stage = PkgStage::Working {
            card_title: "Searching packages",
            title,
            detail: "Querying apt-cache and installed package state…".to_string(),
            work: PkgWork(rx),
            return_to_results,
            started_at: Instant::now(),
            tick: 0,
        };
        std::thread::spawn(move || {
            let (packages, first_info) = Self::execute_search(&q);
            let _ = tx.send(PkgWorkResult::Search {
                query: q,
                packages,
                first_info,
            });
        });
    }

    fn apply_search_results(
        &mut self,
        query: String,
        packages: Vec<PackageEntry>,
        first_info: Option<(String, PackageInfo)>,
    ) {
        self.query = query;
        self.packages = packages;
        if let Some((name, info)) = first_info {
            self.detail_cache.insert(name, info);
        }
        self.list
            .set_rows(self.packages.iter().map(Self::package_row).collect());
        self.stage = PkgStage::Results;
        self.header = Header::new("Hayato")
            .subtitle(format!("Packages \u{00b7} \"{}\"", self.query))
            .status(format!(
                "{} matches \u{00b7} type to filter \u{00b7} Enter installs",
                self.packages.len()
            ));
    }

    fn selected_package(&self) -> Option<&PackageEntry> {
        let idx = self.list.selected_index()?;
        self.packages.get(idx)
    }

    fn ensure_selected_info(&mut self) {
        let Some(pkg) = self.selected_package().cloned() else {
            return;
        };
        if self.detail_cache.contains_key(&pkg.name) {
            return;
        }
        let info = Self::fetch_package_info(&pkg.name, &pkg.description);
        self.detail_cache.insert(pkg.name, info);
    }

    fn split_panes(area: Rect) -> (Rect, Option<Rect>) {
        super::split_panes(area, 52, 48)
    }

    fn draw_inspector(&self, buf: &mut Buffer, area: Rect, design: &Design) {
        let title = match self.stage {
            PkgStage::Query => "APT Studio",
            _ => "Package Inspector",
        };
        draw_card(buf, area, design, Some(title), false);
        let inner = Rect::new(
            area.x + 2,
            area.y + 1,
            area.width.saturating_sub(4),
            area.height.saturating_sub(2),
        );
        if inner.width < 12 || inner.height < 6 {
            return;
        }
        let dim = design.style(TextStyle::Dim);
        let body = design.style(TextStyle::Body);
        let accent = Style::default()
            .fg(design.color(ColorRole::Accent))
            .add_modifier(Modifier::BOLD);

        if matches!(self.stage, PkgStage::Query) {
            put_trunc(
                buf,
                inner.x,
                inner.y,
                &format!("{}  Debian & Hayato APT", Glyph::Box.cell()),
                inner.width,
                accent,
            );
            let lines = [
                "Search any Debian or Hayato package by name or keyword.",
                "",
                "Workflow",
                "  1. Type a package name and press Enter to search",
                "  2. Inspect version, size & description live here",
                "  3. Press Enter to install or Ctrl+X to remove",
                "",
                "Shortcuts",
                "  Ctrl+U   Refresh repository indexes (apt update)",
                "  Ctrl+G   Upgrade all installed packages (full-upgrade)",
                "  Esc      Clear search or close window",
            ];
            for (y, line) in (inner.y + 2..).zip(lines) {
                if y >= inner.bottom() {
                    break;
                }
                let st = if line == "Workflow" || line == "Shortcuts" {
                    accent
                } else if line.starts_with("  ") {
                    body
                } else {
                    dim
                };
                put_trunc(buf, inner.x, y, line, inner.width, st);
            }
            return;
        }

        let Some(pkg) = self.selected_package() else {
            draw_empty(
                buf,
                inner,
                design,
                "No package selected",
                "Select a package on the left to inspect its metadata",
            );
            return;
        };

        let badge = if pkg.installed {
            "[ INSTALLED ]"
        } else {
            "[ AVAILABLE ]"
        };
        let badge_style = Style::default()
            .fg(design.color(if pkg.installed {
                ColorRole::Ok
            } else {
                ColorRole::Accent
            }))
            .add_modifier(Modifier::BOLD);
        put_trunc(
            buf,
            inner.x,
            inner.y,
            &pkg.name,
            inner.width.saturating_sub(15),
            accent,
        );
        let bx = inner.right().saturating_sub(badge.len() as u16);
        if bx > inner.x + 4 {
            put_trunc(buf, bx, inner.y, badge, badge.len() as u16, badge_style);
        }

        let mut y = inner.y + 2;
        if let Some(info) = self.detail_cache.get(&pkg.name) {
            for (k, v) in [
                ("Version", info.version.as_str()),
                ("Section", info.section.as_str()),
                ("Size", info.installed_size.as_str()),
                ("Homepage", info.homepage.as_str()),
            ] {
                if v.is_empty() || y >= inner.bottom().saturating_sub(3) {
                    continue;
                }
                let line = format!("{k:<9} {v}");
                put_trunc(buf, inner.x, y, &line, inner.width, dim);
                y += 1;
            }
            y += 1;
            let max_y = inner.bottom().saturating_sub(2);
            let w = usize::from(inner.width.max(1));
            'outer: for para in &info.description {
                if y >= max_y {
                    break;
                }
                if para.is_empty() {
                    y += 1;
                    continue;
                }
                let chars: Vec<char> = para.chars().collect();
                for chunk in chars.chunks(w) {
                    if y >= max_y {
                        break 'outer;
                    }
                    let s: String = chunk.iter().collect();
                    put_trunc(buf, inner.x, y, &s, inner.width, body);
                    y += 1;
                }
            }
        } else if !pkg.description.is_empty() && y < inner.bottom().saturating_sub(2) {
            put_trunc(buf, inner.x, y, &pkg.description, inner.width, body);
        }

        let cta = if pkg.installed {
            "Enter reinstalls · Ctrl+X removes · Esc returns to search"
        } else {
            "Enter installs via apt-get · Esc returns to search"
        };
        put_trunc(
            buf,
            inner.x,
            inner.bottom().saturating_sub(1),
            cta,
            inner.width,
            dim,
        );
    }

    pub fn package_row(pkg: &PackageEntry) -> Row {
        let glyph = if pkg.installed {
            Glyph::Check
        } else {
            Glyph::Box
        };
        let mut detail = pkg.description.clone();
        if pkg.installed {
            detail = format!("{detail} \u{00b7} installed");
        }
        let mut row = Row::new(&pkg.name).glyph(glyph).detail(detail);
        if pkg.installed {
            row = row.value("installed");
        }
        row
    }

    /// Simulate first in the background, then either run, ask, or refuse (`pkg_guard`).
    fn guarded(&mut self, pending: Pending) {
        let return_to_results = matches!(self.stage, PkgStage::Results) && !self.query.is_empty();
        let (title, detail) = match &pending {
            Pending::Install(name) => (
                format!("Checking install safety for {name}"),
                "Running apt-get -s --no-install-recommends & safety guard…".to_string(),
            ),
            Pending::Remove(name) => (
                format!("Checking removal safety for {name}"),
                "Verifying kernel, boot & desktop session dependencies…".to_string(),
            ),
            Pending::FullUpgrade => (
                "Checking system upgrade safety".to_string(),
                "Simulating apt-get full-upgrade against protected packages…".to_string(),
            ),
        };
        let (tx, rx) = mpsc::channel();
        self.header = Header::new("Hayato")
            .subtitle("Packages")
            .status(format!("{} {title}…", BRAILLE_SPINNER[0]));
        self.stage = PkgStage::Working {
            card_title: "Checking safety and dependencies",
            title,
            detail,
            work: PkgWork(rx),
            return_to_results,
            started_at: Instant::now(),
            tick: 0,
        };
        std::thread::spawn(move || {
            let verdict = match &pending {
                Pending::Install(name) => pkg_guard::check_install(&[name.as_str()]),
                Pending::Remove(name) => pkg_guard::check_remove(&[name.as_str()]),
                Pending::FullUpgrade => pkg_guard::check_full_upgrade(),
            };
            let _ = tx.send(PkgWorkResult::Guard { pending, verdict });
        });
    }

    fn finish_guard(&mut self, pending: Pending, verdict: Result<Verdict, String>) {
        let what = match &pending {
            Pending::Install(name) => format!("Install {name}"),
            Pending::Remove(name) => format!("Remove {name}"),
            Pending::FullUpgrade => "Upgrade installed packages".to_string(),
        };
        match verdict {
            Ok(Verdict::Allow) => self.run_pending(pending),
            Ok(Verdict::Warn(lines)) => self.enter_guard(GuardPrompt::Warn {
                confirm: Confirm::new(format!("{what}?"), lines.join("\n"))
                    .with_options(&["Cancel", "Continue"])
                    .destructive(matches!(pending, Pending::Remove(_))),
                pending,
            }),
            Ok(Verdict::Block(lines)) => self.enter_guard(GuardPrompt::Blocked {
                title: format!("{what}: blocked for safety"),
                lines,
            }),
            // No simulation, no certainty: ask instead of guessing.
            Err(error) => self.enter_guard(GuardPrompt::Warn {
                confirm: Confirm::new(
                    format!("{what}?"),
                    format!("Could not simulate it first: {error}"),
                )
                .with_options(&["Cancel", "Continue"]),
                pending,
            }),
        }
    }

    fn restore_idle_header(&mut self) {
        if matches!(self.stage, PkgStage::Results) && !self.query.is_empty() {
            self.header = Header::new("Hayato")
                .subtitle(format!("Packages \u{00b7} \"{}\"", self.query))
                .status(format!(
                    "{} matches \u{00b7} type to filter \u{00b7} Enter installs",
                    self.packages.len()
                ));
        } else {
            self.header = Header::new("Hayato")
                .subtitle("Packages")
                .status("Type a package name and press Enter \u{00b7} or pick an action below");
        }
    }

    fn enter_guard(&mut self, prompt: GuardPrompt) {
        self.guard_keyhints = match &prompt {
            GuardPrompt::Warn { .. } => vec![
                KeyHint::new("\u{2190}/\u{2192}", "choose"),
                KeyHint::new("Enter", "confirm"),
                KeyHint::new("Esc", "cancel"),
            ],
            GuardPrompt::Blocked { .. } => vec![KeyHint::new("Esc", "back")],
        };
        self.stage = PkgStage::Guard(Box::new(prompt));
    }

    fn leave_guard(&mut self) {
        self.stage = if self.query.is_empty() {
            PkgStage::Query
        } else {
            PkgStage::Results
        };
        self.restore_idle_header();
    }

    fn run_pending(&mut self, pending: Pending) {
        match pending {
            Pending::Install(name) => self.run_install(&name),
            Pending::Remove(name) => self.run_remove(&name),
            Pending::FullUpgrade => self.run_full_upgrade(),
        }
    }

    fn start_install(&mut self, name: &str) {
        self.guarded(Pending::Install(name.to_string()));
    }

    fn start_remove(&mut self, name: &str) {
        self.guarded(Pending::Remove(name.to_string()));
    }

    fn start_full_upgrade(&mut self) {
        self.guarded(Pending::FullUpgrade);
    }

    fn guard_key(&mut self, key: KeyEvent) -> Outcome {
        let PkgStage::Guard(prompt) = &mut self.stage else {
            return Outcome::Continue;
        };
        match &mut **prompt {
            GuardPrompt::Blocked { .. } => {
                if matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Backspace) {
                    self.leave_guard();
                }
                Outcome::Consumed
            }
            GuardPrompt::Warn { pending, confirm } => match confirm.handle(key) {
                ConfirmAction::Chosen(1) => {
                    let pending = pending.clone();
                    self.run_pending(pending);
                    Outcome::Consumed
                }
                ConfirmAction::Chosen(_) | ConfirmAction::Cancelled => {
                    self.leave_guard();
                    Outcome::Consumed
                }
                ConfirmAction::None => Outcome::Consumed,
            },
        }
    }

    fn run_install(&mut self, name: &str) {
        let tag = format!("pkg-install-{}", std::process::id());
        let cmd = pkg_guard::install_argv(name);
        let labels = vec![format!("apt-get install -y --no-install-recommends {name}")];
        let req = privileged::PrivRequest::new(
            "Packages",
            format!("Install {name}"),
            "Package changes apply to the whole system, for every user.",
        )
        .runs(labels.clone());
        if let Ok(view) = privileged::start_task(
            &req,
            &tag,
            format!("Install {name}"),
            labels,
            false,
            vec![cmd],
        ) {
            self.stage = PkgStage::Installing(Box::new(view));
        }
    }

    fn run_remove(&mut self, name: &str) {
        let tag = format!("pkg-remove-{}", std::process::id());
        let cmd = vec![
            "sudo".to_string(),
            "-n".to_string(),
            "DEBIAN_FRONTEND=noninteractive".to_string(),
            "apt-get".to_string(),
            "remove".to_string(),
            "-y".to_string(),
            name.to_string(),
        ];
        let labels = vec![format!("apt-get remove -y {name}")];
        let req = privileged::PrivRequest::new(
            "Packages",
            format!("Remove {name}"),
            "Package changes apply to the whole system, for every user.",
        )
        .runs(labels.clone());
        if let Ok(view) = privileged::start_task(
            &req,
            &tag,
            format!("Remove {name}"),
            labels,
            false,
            vec![cmd],
        ) {
            self.stage = PkgStage::Installing(Box::new(view));
        }
    }

    fn start_update_lists(&mut self) {
        let tag = format!("pkg-update-{}", std::process::id());
        let cmd = vec![
            "sudo".to_string(),
            "-n".to_string(),
            "apt-get".to_string(),
            "update".to_string(),
        ];
        let labels = vec!["apt-get update".to_string()];
        let req = privileged::PrivRequest::new(
            "Packages",
            "Update package lists",
            "Package changes apply to the whole system, for every user.",
        )
        .runs(labels.clone());
        if let Ok(view) =
            privileged::start_task(&req, &tag, "Update package lists", labels, true, vec![cmd])
        {
            self.stage = PkgStage::Installing(Box::new(view));
        }
    }

    fn run_full_upgrade(&mut self) {
        let tag = format!("pkg-upgrade-{}", std::process::id());
        let steps = vec![
            vec![
                "sudo".to_string(),
                "-n".to_string(),
                "apt-get".to_string(),
                "update".to_string(),
            ],
            vec![
                "sudo".to_string(),
                "-n".to_string(),
                "DEBIAN_FRONTEND=noninteractive".to_string(),
                "apt-get".to_string(),
                "full-upgrade".to_string(),
                "-y".to_string(),
                "--no-install-recommends".to_string(),
                "-o".to_string(),
                "Dpkg::Options::=--force-confdef".to_string(),
                "-o".to_string(),
                "Dpkg::Options::=--force-confold".to_string(),
            ],
        ];
        let labels = vec![
            "Refresh package lists (apt-get update)".to_string(),
            "Upgrade installed packages (apt-get full-upgrade -y)".to_string(),
        ];
        let req = privileged::PrivRequest::new(
            "Packages",
            "System package upgrade",
            "Package changes apply to the whole system, for every user.",
        )
        .runs(labels.clone());
        if let Ok(view) =
            privileged::start_task(&req, &tag, "System package upgrade", labels, false, steps)
        {
            self.stage = PkgStage::Installing(Box::new(view));
        }
    }
}

impl Screen for PkgScreen {
    fn needs_tick(&self) -> Option<Duration> {
        match &self.stage {
            PkgStage::Installing(tv) => tv.needs_tick(),
            PkgStage::Working { .. } => Some(Duration::from_millis(80)),
            _ => None,
        }
    }

    fn tick(&mut self) -> Outcome {
        if let PkgStage::Working {
            work,
            tick,
            title,
            return_to_results,
            ..
        } = &mut self.stage
        {
            match work.0.try_recv() {
                Ok(PkgWorkResult::Search {
                    query,
                    packages,
                    first_info,
                }) => {
                    self.apply_search_results(query, packages, first_info);
                    return Outcome::Consumed;
                }
                Ok(PkgWorkResult::Guard { pending, verdict }) => {
                    self.finish_guard(pending, verdict);
                    return Outcome::Consumed;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let back = *return_to_results;
                    self.stage = if back {
                        PkgStage::Results
                    } else {
                        PkgStage::Query
                    };
                    self.restore_idle_header();
                    return Outcome::Consumed;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    *tick = (*tick + 1) % BRAILLE_SPINNER.len();
                    let sp = BRAILLE_SPINNER[*tick];
                    self.header = Header::new("Hayato")
                        .subtitle("Packages")
                        .status(format!("{sp} {title}…"));
                    return Outcome::Consumed;
                }
            }
        }
        match &mut self.stage {
            PkgStage::Installing(tv) => tv.tick(),
            _ => Outcome::Continue,
        }
    }

    fn draw(&mut self, ctx: &mut BodyCtx) {
        if let PkgStage::Installing(tv) = &mut self.stage {
            tv.draw(ctx);
            return;
        }
        if let PkgStage::Working {
            card_title,
            title,
            detail,
            started_at,
            tick,
            ..
        } = &self.stage
        {
            draw_card(ctx.buf, ctx.area, ctx.design, Some(card_title), true);
            let inner = Rect::new(
                ctx.area.x + 2,
                ctx.area.y + 1,
                ctx.area.width.saturating_sub(4),
                ctx.area.height.saturating_sub(2),
            );
            if inner.width >= 16 && inner.height >= 4 {
                let sp = BRAILLE_SPINNER[*tick % BRAILLE_SPINNER.len()];
                let elapsed = started_at.elapsed().as_secs();
                let heading = if elapsed > 0 {
                    format!("{sp} {title} ({elapsed}s)")
                } else {
                    format!("{sp} {title}…")
                };
                let accent = Style::default()
                    .fg(ctx.design.color(ColorRole::Accent))
                    .add_modifier(Modifier::BOLD);
                put_trunc(ctx.buf, inner.x, inner.y + 1, &heading, inner.width, accent);
                if inner.height >= 4 {
                    put_trunc(
                        ctx.buf,
                        inner.x,
                        inner.y + 3,
                        detail,
                        inner.width,
                        ctx.design.style(TextStyle::Dim),
                    );
                }
                if inner.height >= 6 {
                    put_trunc(
                        ctx.buf,
                        inner.x,
                        inner.y + 5,
                        "Press Esc to cancel.",
                        inner.width,
                        ctx.design.style(TextStyle::Dim),
                    );
                }
            }
            return;
        }
        if let PkgStage::Guard(prompt) = &self.stage {
            match &**prompt {
                GuardPrompt::Warn { confirm, .. } => {
                    confirm.render(ctx.area, ctx.buf, ctx.design);
                }
                GuardPrompt::Blocked { title, lines } => {
                    let inner = draw_card(ctx.buf, ctx.area, ctx.design, Some(title), true);
                    let danger = Style::default()
                        .fg(ctx.design.color(ColorRole::Danger))
                        .add_modifier(Modifier::BOLD);
                    let body = ctx.design.style(TextStyle::Body);
                    for (y, line) in (inner.y + 1..).zip(lines) {
                        if y >= inner.bottom() {
                            break;
                        }
                        let style = if line.starts_with("would ") {
                            danger
                        } else {
                            body
                        };
                        put_trunc(
                            ctx.buf,
                            inner.x + 1,
                            y,
                            &format!("\u{2717} {line}"),
                            inner.width.saturating_sub(2),
                            style,
                        );
                    }
                }
            }
            return;
        }

        let (left, right) = Self::split_panes(ctx.area);
        let card_title = match &self.stage {
            PkgStage::Query => "Search",
            PkgStage::Results => "Results",
            PkgStage::Working { card_title, .. } => card_title,
            PkgStage::Installing(_) | PkgStage::Guard(_) => "Installing",
        };
        draw_card(ctx.buf, left, ctx.design, Some(card_title), true);

        match &self.stage {
            PkgStage::Query => {
                let (filter, rows) = Self::list_layout(left);
                let mut x = put(
                    ctx.buf,
                    filter.x,
                    filter.y,
                    Glyph::Search.cell(),
                    filter.width,
                    ctx.design.style(TextStyle::Title),
                );
                x = put(
                    ctx.buf,
                    x,
                    filter.y,
                    " ",
                    filter.right().saturating_sub(x),
                    ctx.design.style(TextStyle::Body),
                );
                if self.input.text().is_empty() {
                    put_trunc(
                        ctx.buf,
                        x,
                        filter.y,
                        "type a package name or keyword and press Enter\u{2026}",
                        filter.right().saturating_sub(x),
                        ctx.design.style(TextStyle::Dim),
                    );
                } else {
                    let end = put_trunc(
                        ctx.buf,
                        x,
                        filter.y,
                        self.input.text(),
                        filter.right().saturating_sub(x + 2),
                        ctx.design.style(TextStyle::Title),
                    );
                    put(
                        ctx.buf,
                        end,
                        filter.y,
                        "\u{2588}",
                        filter.right().saturating_sub(end),
                        ratatui::style::Style::default().fg(ctx.design.color(ColorRole::Accent)),
                    );
                }
                self.rows_height.set(rows.height);
                self.quick_list.render(rows, ctx.buf, ctx.design, true);
            }
            PkgStage::Results => {
                let (filter, rows) = Self::list_layout(left);
                let hint = format!(
                    "results for \"{}\" \u{00b7} type to filter \u{00b7} Enter installs",
                    self.query
                );
                draw_filter_bar(
                    ctx.buf,
                    filter,
                    ctx.design,
                    self.list.filter(),
                    &hint,
                    self.list.visible_len(),
                    self.list.len(),
                );
                self.rows_height.set(rows.height);
                self.list.render(rows, ctx.buf, ctx.design, true);
            }
            PkgStage::Working { .. } | PkgStage::Installing(_) | PkgStage::Guard(_) => {}
        }

        if let Some(right_area) = right {
            self.draw_inspector(ctx.buf, right_area, ctx.design);
        }
    }

    fn key(&mut self, key: KeyEvent, design: &Design) -> Outcome {
        if key.kind != KeyEventKind::Press {
            return Outcome::Continue;
        }

        if let PkgStage::Working {
            return_to_results, ..
        } = &self.stage
        {
            if key.modifiers.contains(KeyModifiers::CONTROL)
                && matches!(key.code, KeyCode::Char('c' | 'C'))
            {
                return Outcome::Continue;
            }
            if matches!(key.code, KeyCode::Esc | KeyCode::Backspace) {
                let back = *return_to_results;
                self.stage = if back {
                    PkgStage::Results
                } else {
                    PkgStage::Query
                };
                self.restore_idle_header();
            }
            return Outcome::Consumed;
        }

        if matches!(self.stage, PkgStage::Guard(_)) {
            return self.guard_key(key);
        }

        if matches!(self.stage, PkgStage::Installing(_)) {
            let outcome = match &mut self.stage {
                PkgStage::Installing(tv) => tv.key(key, design),
                _ => unreachable!("stage was just matched"),
            };
            return match outcome {
                Outcome::Done(_) => {
                    if !self.query.is_empty() {
                        let q = self.query.clone();
                        self.search(&q);
                    } else {
                        self.stage = PkgStage::Query;
                    }
                    Outcome::Consumed
                }
                other => other,
            };
        }

        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('u') | KeyCode::Char('U') => {
                    self.start_update_lists();
                    return Outcome::Consumed;
                }
                KeyCode::Char('g') | KeyCode::Char('G') => {
                    self.start_full_upgrade();
                    return Outcome::Consumed;
                }
                KeyCode::Char('x') | KeyCode::Char('X')
                    if matches!(self.stage, PkgStage::Results) =>
                {
                    if let Some(selected) = self.list.selected_index()
                        && let Some(pkg) = self.packages.get(selected).cloned()
                        && pkg.installed
                    {
                        self.start_remove(&pkg.name);
                    }
                    return Outcome::Consumed;
                }
                _ => {}
            }
        }

        if matches!(self.stage, PkgStage::Query) {
            if matches!(key.code, KeyCode::Char(_) | KeyCode::Backspace)
                && !key.modifiers.contains(KeyModifiers::CONTROL)
                && !key.modifiers.contains(KeyModifiers::ALT)
            {
                let _ = self.input.handle(key);
                return Outcome::Consumed;
            }
            match key.code {
                KeyCode::Enter => {
                    let query = self.input.text().trim().to_string();
                    if !query.is_empty() {
                        self.search(&query);
                        return Outcome::Consumed;
                    }
                    match self.quick_list.selected_index() {
                        Some(0) => self.start_update_lists(),
                        Some(1) => self.start_full_upgrade(),
                        _ => {}
                    }
                    return Outcome::Consumed;
                }
                KeyCode::Esc => {
                    if !self.input.text().is_empty() {
                        self.input.clear();
                        return Outcome::Consumed;
                    }
                    return Outcome::Done(hayato_ui::app::exit::ESCAPE);
                }
                _ => {
                    let _ = self.quick_list.handle(key, self.rows_height.get(), design);
                }
            }
            return Outcome::Continue;
        }

        if matches!(self.stage, PkgStage::Results) {
            let rows_height = self.rows_height.get();
            if key.code == KeyCode::Esc {
                if !self.list.filter().is_empty() {
                    self.list.set_filter("");
                    return Outcome::Consumed;
                }
                self.stage = PkgStage::Query;
                self.header = Header::new("Hayato")
                    .subtitle("Packages")
                    .status("Type a package name and press Enter \u{00b7} or pick an action below");
                return Outcome::Consumed;
            }
            if matches!(key.code, KeyCode::Char(_) | KeyCode::Backspace)
                && !key.modifiers.contains(KeyModifiers::CONTROL)
                && !key.modifiers.contains(KeyModifiers::ALT)
            {
                self.list.type_filter(key);
                self.ensure_selected_info();
                return Outcome::Consumed;
            }
            match self.list.handle(key, rows_height, design) {
                ListAction::Activated(index) => {
                    if let Some(pkg) = self.packages.get(index).cloned() {
                        self.start_install(&pkg.name);
                    }
                    Outcome::Consumed
                }
                ListAction::Moved => {
                    self.ensure_selected_info();
                    Outcome::Consumed
                }
                ListAction::Ignored => Outcome::Continue,
            }
        } else {
            Outcome::Continue
        }
    }

    fn click(&mut self, row: Option<usize>) -> Outcome {
        let Some(row) = row else {
            return Outcome::Continue;
        };
        if let PkgStage::Guard(prompt) = &mut self.stage {
            if let GuardPrompt::Warn { pending, confirm } = &mut **prompt {
                match confirm.click(row) {
                    ConfirmAction::Chosen(1) => {
                        let pending = pending.clone();
                        self.run_pending(pending);
                    }
                    ConfirmAction::Chosen(_) | ConfirmAction::Cancelled => self.leave_guard(),
                    ConfirmAction::None => {}
                }
            } else {
                self.leave_guard();
            }
            return Outcome::Consumed;
        }
        if matches!(self.stage, PkgStage::Query) {
            self.quick_list.set_cursor(row);
            match self.quick_list.selected_index() {
                Some(0) => self.start_update_lists(),
                Some(1) => self.start_full_upgrade(),
                _ => {}
            }
            return Outcome::Consumed;
        }
        if matches!(self.stage, PkgStage::Results) {
            self.list.set_cursor(row);
            if let Some(index) = self.list.selected_index()
                && let Some(pkg) = self.packages.get(index).cloned()
            {
                self.start_install(&pkg.name);
            }
            return Outcome::Consumed;
        }
        Outcome::Continue
    }

    fn hit(&self, area: Rect, x: u16, y: u16, design: &Design) -> Option<usize> {
        if let PkgStage::Guard(prompt) = &self.stage {
            return match &**prompt {
                GuardPrompt::Warn { confirm, .. } => confirm.hit(area, design, x, y),
                GuardPrompt::Blocked { .. } => Some(0),
            };
        }
        let (left, _) = Self::split_panes(area);
        let (_, rows) = Self::list_layout(left);
        match &self.stage {
            PkgStage::Query => self.quick_list.hit_row(rows, x, y, design),
            PkgStage::Results => self.list.hit_row(rows, x, y, design),
            PkgStage::Working { .. } | PkgStage::Installing(_) | PkgStage::Guard(_) => None,
        }
    }

    fn keybar(&self) -> Option<&[KeyHint]> {
        match &self.stage {
            PkgStage::Query => Some(&self.keybar),
            PkgStage::Results => Some(&self.results_keyhints),
            PkgStage::Working { .. } => Some(&self.working_keyhints),
            PkgStage::Guard(_) => Some(&self.guard_keyhints),
            PkgStage::Installing(tv) => tv.keybar(),
        }
    }

    fn header(&self) -> Option<&Header> {
        if let PkgStage::Installing(tv) = &self.stage {
            return tv.header();
        }
        Some(&self.header)
    }

    fn phase(&self) -> Option<&'static str> {
        Some(match &self.stage {
            PkgStage::Query => "query",
            PkgStage::Results => "results",
            PkgStage::Working { .. } => "working",
            PkgStage::Guard(_) => "guard",
            PkgStage::Installing(_) => "installing",
        })
    }
}

impl PkgScreen {
    fn list_layout(area: Rect) -> (Rect, Rect) {
        let inner = Rect {
            x: area.x + 2,
            y: area.y + 1,
            width: area.width.saturating_sub(4),
            height: area.height.saturating_sub(2),
        };
        let filter = Rect {
            height: 1.min(inner.height),
            ..inner
        };
        let rows = Rect {
            y: inner.y + 2,
            height: inner.height.saturating_sub(2),
            ..inner
        };
        (filter, rows)
    }
}

/// `hayato menu pkg` (`hayato-pkg`): package search and install.
pub fn menu(
    terminal: &mut ratatui::Terminal<ratatui::backend::CrosstermBackend<std::io::Stdout>>,
    design: &Design,
) -> Result<i32, crate::Failure> {
    menu_with_args(&[], terminal, design)
}

/// `hayato menu pkg [--search QUERY]`: the Find/Grep screens use `--search`
/// to land on the package that provides the tool they are missing.
pub fn menu_with_args(
    args: &[String],
    terminal: &mut ratatui::Terminal<ratatui::backend::CrosstermBackend<std::io::Stdout>>,
    design: &Design,
) -> Result<i32, crate::Failure> {
    if let Some(said) = missing(&["apt-cache", "apt-get", "dpkg-query", "sudo"]) {
        return Err(crate::Failure::new(
            "Packages",
            format!("{said} (apt, dpkg, sudo)"),
        ));
    }
    let query = args
        .iter()
        .position(|arg| arg == "--search")
        .and_then(|at| args.get(at + 1))
        .or_else(|| args.first().filter(|arg| !arg.starts_with('-')))
        .map(String::as_str);
    let mut screen = PkgScreen::new_with_query(query);
    crate::run_screen(terminal, design, "Packages", &mut screen)
}

/// Parse the first stanza of `apt-cache show <pkg>` output.
pub fn parse_apt_show(text: &str) -> PackageInfo {
    let mut info = PackageInfo::default();
    let mut in_desc = false;
    for line in text.lines() {
        if line.trim().is_empty() && !info.version.is_empty() {
            break;
        }
        if let Some(rest) = line.strip_prefix("Version:") {
            info.version = rest.trim().to_string();
            in_desc = false;
        } else if let Some(rest) = line.strip_prefix("Section:") {
            info.section = rest.trim().to_string();
            in_desc = false;
        } else if let Some(rest) = line.strip_prefix("Installed-Size:") {
            let kb: u64 = rest.trim().parse().unwrap_or(0);
            info.installed_size = if kb >= 1024 {
                format!("{:.1} MB", kb as f64 / 1024.0)
            } else {
                format!("{kb} KB")
            };
            in_desc = false;
        } else if let Some(rest) = line.strip_prefix("Homepage:") {
            info.homepage = rest.trim().to_string();
            in_desc = false;
        } else if let Some(rest) = line
            .strip_prefix("Description-en:")
            .or_else(|| line.strip_prefix("Description:"))
        {
            info.description.push(rest.trim().to_string());
            in_desc = true;
        } else if in_desc && line.starts_with(' ') {
            let trimmed = line.trim();
            if trimmed == "." {
                info.description.push(String::new());
            } else {
                info.description.push(trimmed.to_string());
            }
        } else {
            in_desc = false;
        }
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_apt_show_extracts_metadata_and_description() {
        let sample = "\
Package: ripgrep
Version: 14.1.1-1
Installed-Size: 4608
Section: utils
Homepage: https://github.com/BurntSushi/ripgrep
Description-en: Recursively searches directories for a regex pattern
 ripgrep is a line-oriented search tool.
 .
 Fast and respects gitignore.
";
        let info = parse_apt_show(sample);
        assert_eq!(info.version, "14.1.1-1");
        assert_eq!(info.section, "utils");
        assert_eq!(info.installed_size, "4.5 MB");
        assert_eq!(info.homepage, "https://github.com/BurntSushi/ripgrep");
        assert_eq!(info.description.len(), 4);
    }

    #[test]
    fn package_row_installed() {
        let pkg = PackageEntry {
            name: "firefox".to_string(),
            description: "Web browser".to_string(),
            installed: true,
        };
        let row = PkgScreen::package_row(&pkg);
        assert!(
            row.detail
                .as_deref()
                .is_some_and(|d| d.contains("installed"))
        );
    }

    #[test]
    fn package_row_not_installed() {
        let pkg = PackageEntry {
            name: "vim".to_string(),
            description: "Editor".to_string(),
            installed: false,
        };
        let row = PkgScreen::package_row(&pkg);
        assert!(
            !row.detail
                .as_deref()
                .is_some_and(|d| d.contains("installed"))
        );
    }

    #[test]
    fn working_stage_spins_renders_and_cancels_or_finishes() {
        let mut screen = PkgScreen::new();
        let design = Design::solarized();
        let (tx, rx) = mpsc::channel();
        screen.stage = PkgStage::Working {
            card_title: "Checking safety and dependencies",
            title: "Checking install safety for ripgrep".to_string(),
            detail: "Running apt-get -s --no-install-recommends & safety guard…".to_string(),
            work: PkgWork(rx),
            return_to_results: false,
            started_at: Instant::now(),
            tick: 0,
        };

        assert_eq!(screen.phase(), Some("working"));
        assert_eq!(screen.needs_tick(), Some(Duration::from_millis(80)));

        let mut buf = Buffer::empty(Rect::new(0, 0, 80, 20));
        let mut ctx = BodyCtx {
            area: Rect::new(0, 0, 80, 20),
            buf: &mut buf,
            design: &design,
        };
        screen.draw(&mut ctx);
        let text: String = (0..20)
            .flat_map(|y| (0..80).map(move |x| (x, y)))
            .map(|(x, y)| buf[(x, y)].symbol())
            .collect();
        assert!(text.contains("Checking safety and dependencies"));
        assert!(text.contains("Checking install safety for ripgrep"));
        assert!(text.contains(BRAILLE_SPINNER[0]));

        assert_eq!(screen.tick(), Outcome::Consumed);
        assert!(
            screen
                .header()
                .and_then(|h| h.status.as_deref())
                .is_some_and(|s| s.contains(BRAILLE_SPINNER[1]))
        );

        // Sending search results transitions cleanly to Results.
        tx.send(PkgWorkResult::Search {
            query: "ripgrep".to_string(),
            packages: vec![PackageEntry {
                name: "ripgrep".to_string(),
                description: "Recursively searches directories".to_string(),
                installed: false,
            }],
            first_info: None,
        })
        .unwrap();
        assert_eq!(screen.tick(), Outcome::Consumed);
        assert_eq!(screen.phase(), Some("results"));
        assert_eq!(screen.needs_tick(), None);

        // Esc during Working returns cleanly to the previous stage.
        let (_tx2, rx2) = mpsc::channel();
        screen.stage = PkgStage::Working {
            card_title: "Checking safety and dependencies",
            title: "Checking install safety for ripgrep".to_string(),
            detail: "Simulating…".to_string(),
            work: PkgWork(rx2),
            return_to_results: true,
            started_at: Instant::now(),
            tick: 0,
        };
        assert_eq!(
            screen.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &design),
            Outcome::Consumed
        );
        assert_eq!(screen.phase(), Some("results"));
    }
}
