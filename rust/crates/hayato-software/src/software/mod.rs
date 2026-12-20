//! Hayato Software (`hayato menu software`): intent-first application catalog on native APT.
//!
//! Combines curated task discovery ("Edit videos", "Program in Python", "Office & documents"),
//! debounced Debian package fallback, installed app/package management, updates tracking,
//! safe cleanup (reusing `system::clean` + `apt autoremove`), and mandatory pre-flight simulation
//! through `system::pkg_guard` (`--no-install-recommends`, kernel/boot/session protection).

pub mod apt;
pub mod catalog;
pub mod meta_cache;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use hayato_ui::widgets::{
    BRAILLE_SPINNER, Confirm, ConfirmAction, Input, InputAction, put, put_trunc,
};
use hayato_ui::{
    BodyCtx, ColorRole, Design, Glyph, Header, KeyHint, ListAction, ListState, Outcome, Row,
    Screen, TaskView, TextStyle, draw_badge, draw_card_with,
};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use self::apt::{
    AccessFacts, CleanupSnapshot, DebianMatch, InstalledPkg, PackageMeta, TransactionPreview,
    UpdateEntry, format_bytes, format_kb,
};
use self::catalog::{AppWeight, Catalog};
use super::pkg_guard::{self, Verdict};
use hayato_ui::launch::{have_cmd, spawn_detached_argv};

pub const NEEDED: &[&str] = &["apt-cache", "apt-get", "dpkg-query", "sudo"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Discover,
    Installed,
    Updates,
    Cleanup,
    Packages,
}

impl Tab {
    pub const ALL: [Tab; 5] = [
        Tab::Discover,
        Tab::Installed,
        Tab::Updates,
        Tab::Cleanup,
        Tab::Packages,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Tab::Discover => "discover",
            Tab::Installed => "installed",
            Tab::Updates => "updates",
            Tab::Cleanup => "cleanup",
            Tab::Packages => "packages",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "discover" | "apps" => Some(Tab::Discover),
            "installed" => Some(Tab::Installed),
            "updates" | "update" => Some(Tab::Updates),
            "cleanup" | "clean" => Some(Tab::Cleanup),
            "packages" | "pkg" | "apt" => Some(Tab::Packages),
            _ => None,
        }
    }
}

/// Static headless row summary for `hayato menu software [--tab <slug>] --rows`.
pub fn rows(tab: Tab) -> Vec<&'static str> {
    match tab {
        Tab::Discover => vec!["Browse by task", "Search apps", "Installed apps"],
        Tab::Installed => vec!["Installed software", "Open app", "Remove app"],
        Tab::Updates => vec!["Available updates", "Update all", "Refresh lists"],
        Tab::Cleanup => vec!["Autoremove unused", "APT cache", "Residual configs"],
        Tab::Packages => vec![
            "Search Debian APT packages",
            "Update package lists",
            "Upgrade installed packages",
        ],
    }
}

/// Parse `--tab <slug>`, `--tab=<slug>`, or legacy tab flags (`--updates`,
/// `--installed`, `--cleanup`, `--packages`).
pub fn parse_tab_arg(args: &[String]) -> Option<Tab> {
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--tab" {
            if let Some(val) = args.get(i + 1) {
                return Tab::from_slug(val);
            }
        } else if let Some(val) = a.strip_prefix("--tab=") {
            return Tab::from_slug(val);
        } else if let Some(t) = match a {
            "--discover" | "discover" => Some(Tab::Discover),
            "--installed" | "installed" => Some(Tab::Installed),
            "--updates" | "updates" => Some(Tab::Updates),
            "--cleanup" | "cleanup" => Some(Tab::Cleanup),
            "--packages" | "packages" | "--pkg" => Some(Tab::Packages),
            _ => None,
        } {
            return Some(t);
        }
        i += 1;
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppRef {
    Catalog(usize),
    Debian { package: String, summary: String },
}

impl AppRef {
    fn package_name<'a>(&'a self, cat: &'a Catalog) -> &'a str {
        match self {
            AppRef::Catalog(i) => cat.apps[*i].package.as_str(),
            AppRef::Debian { package, .. } => package.as_str(),
        }
    }

    fn display_name<'a>(&'a self, cat: &'a Catalog) -> &'a str {
        match self {
            AppRef::Catalog(i) => cat.apps[*i].name.as_str(),
            AppRef::Debian { package, .. } => package.as_str(),
        }
    }
}

#[derive(Clone, Debug)]
enum PendingAction {
    Install(String),
    Remove(String),
    InstallScript(usize),
    RemoveScript(usize),
    UpdatePackages(Vec<String>),
    UpdatePackageLists,
    RunCleanup {
        autoremove: bool,
        apt_cache: bool,
        residual: Vec<String>,
        trash_thumbs: bool,
    },
}

enum ConfirmKind {
    Ask {
        action: PendingAction,
        confirm: Confirm,
        return_to: Box<Phase>,
    },
    Blocked {
        title: String,
        lines: Vec<String>,
        return_to: Box<Phase>,
    },
}

enum Phase {
    Tab(Tab),
    Category {
        intent_idx: usize,
    },
    Results {
        query: String,
    },
    Search {
        return_to: Box<Phase>,
    },
    Detail {
        app: AppRef,
        from: Box<Phase>,
    },
    Simulating {
        seq: u64,
        title: String,
        detail: String,
        return_to: Box<Phase>,
        started_at: Instant,
    },
    Confirm(Box<ConfirmKind>),
    Running {
        task: Box<TaskView>,
        return_to: Box<Phase>,
    },
}

struct DetailPayload {
    package: String,
    meta: Option<PackageMeta>,
    access: AccessFacts,
    preview: Option<TransactionPreview>,
}

enum SimOutcome {
    Install {
        pkg: String,
        preview: TransactionPreview,
    },
    Remove {
        pkg: String,
        preview: TransactionPreview,
    },
    UpdateGuard {
        pkgs: Vec<String>,
        verdict: Result<Verdict, String>,
    },
    CleanupAutoremove {
        apt_cache: bool,
        residual: Vec<String>,
        trash_thumbs: bool,
        verdict: Result<Verdict, String>,
    },
}

enum BgMsg {
    InitialUpdates(Vec<UpdateEntry>),
    BatchMeta(HashMap<String, PackageMeta>),
    DetailReady(Box<DetailPayload>),
    DebianSearch {
        query: String,
        matches: Vec<DebianMatch>,
    },
    CleanupReady(CleanupSnapshot),
    SimulationReady {
        seq: u64,
        outcome: Box<SimOutcome>,
    },
}

#[derive(Clone)]
enum RowTag {
    Heading,
    Intent(usize),
    App(AppRef),
    UpdatePkg(usize),
    CleanItem(CleanKind),
    CleanRun,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CleanKind {
    Autoremove,
    AptCache,
    Residual,
    TrashThumbs,
    OldKernelsNote,
}

#[derive(Default)]
struct HitBoxes {
    tabs: [(Tab, Rect); 5],
    search_box: Rect,
    advanced_btn: Rect,
    list_area: Rect,
    confirm_area: Rect,
    detail_buttons: Vec<(DetailBtn, Rect)>,
    update_all_btn: Rect,
    refresh_btn: Rect,
}

const HIT_TAB_BASE: usize = 100_000;
const HIT_SEARCH: usize = 100_010;
const HIT_ADVANCED: usize = 100_011;
const HIT_UPDATE_ALL: usize = 100_012;
const HIT_REFRESH: usize = 100_013;
const HIT_DETAIL_BASE: usize = 200_000;
const HIT_DETAIL_END: usize = 200_100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DetailBtn {
    Install,
    Update,
    Open,
    Remove,
    Back,
}

pub struct SoftwareScreen {
    catalog: Catalog,
    installed: HashMap<String, InstalledPkg>,
    script_installed: HashSet<String>,
    manual: HashSet<String>,
    meta: HashMap<String, PackageMeta>,
    updates: Vec<UpdateEntry>,
    cleanup: Option<CleanupSnapshot>,
    clean_sel: [bool; 4], // [autoremove, apt_cache, residual, trash_thumbs]
    detail_access: HashMap<String, AccessFacts>,
    detail_preview: HashMap<String, TransactionPreview>,
    debian_results: Vec<DebianMatch>,
    searching_debian: bool,
    loading_updates: bool,
    loading_detail: Option<String>,
    spinner_tick: usize,
    sim_seq: u64,

    phase: Phase,
    search_input: Input,
    cursor_blink_on: bool,
    last_blink: Instant,

    list: ListState,
    row_tags: Vec<RowTag>,
    rows_height: Cell<u16>,
    banner: Option<String>,

    header: Header,
    keybar: Vec<KeyHint>,
    hits: RefCell<HitBoxes>,
    bg_rx: Option<Receiver<BgMsg>>,
    bg_tx: mpsc::Sender<BgMsg>,
    pkg: Option<super::pkg::PkgScreen>,
    pub open_advanced_pkg: bool,
}

impl SoftwareScreen {
    pub fn new(initial_tab: Tab, initial_query: Option<&str>) -> Self {
        let catalog = Catalog::load();
        let installed = apt::dpkg_installed();
        let script_installed = Self::scan_script_installed(&catalog);
        let manual = apt::manual_packages();
        let (bg_tx, bg_rx) = mpsc::channel();

        let mut screen = Self {
            catalog,
            installed,
            script_installed,
            manual,
            meta: HashMap::new(),
            updates: Vec::new(),
            cleanup: None,
            clean_sel: [true, true, false, false],
            detail_access: HashMap::new(),
            detail_preview: HashMap::new(),
            debian_results: Vec::new(),
            searching_debian: false,
            loading_updates: true,
            loading_detail: None,
            spinner_tick: 0,
            sim_seq: 0,
            phase: Phase::Tab(initial_tab),
            search_input: Input::new(),
            cursor_blink_on: true,
            last_blink: Instant::now(),
            list: ListState::new(),
            row_tags: Vec::new(),
            rows_height: Cell::new(14),
            banner: None,
            header: Header::new("Hayato").subtitle("Software"),
            keybar: Vec::new(),
            hits: RefCell::new(HitBoxes::default()),
            bg_rx: Some(bg_rx),
            bg_tx,
            pkg: (initial_tab == Tab::Packages)
                .then(|| super::pkg::PkgScreen::new_with_query(initial_query)),
            open_advanced_pkg: false,
        };

        if initial_tab == Tab::Packages {
            screen.sync_chrome();
        } else if let Some(q) = initial_query.filter(|s| !s.trim().is_empty()) {
            screen.search_input.set(q.trim());
            screen.trigger_search(q.trim());
        } else {
            screen.rebuild_list();
            if initial_tab == Tab::Cleanup {
                screen.spawn_cleanup_scan();
            }
        }
        screen.spawn_initial_probes();
        screen
    }

    fn spinner_frame(&self) -> &'static str {
        BRAILLE_SPINNER[self.spinner_tick % BRAILLE_SPINNER.len()]
    }

    fn is_working(&self) -> bool {
        if matches!(self.phase, Phase::Simulating { .. }) {
            return true;
        }
        match self.base_phase() {
            Phase::Tab(Tab::Discover) => self.loading_updates,
            Phase::Tab(Tab::Updates) => self.loading_updates,
            Phase::Tab(Tab::Cleanup) => self.cleanup.is_none(),
            Phase::Results { .. } => self.searching_debian,
            Phase::Detail { app, .. } => {
                self.loading_detail.as_deref() == Some(app.package_name(&self.catalog))
            }
            _ => false,
        }
    }

    fn spawn_initial_probes(&mut self) {
        self.loading_updates = true;
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let ups = apt::fetch_upgradable();
            let _ = tx.send(BgMsg::InitialUpdates(ups));
        });
    }

    fn spawn_batch_meta(&self, pkgs: Vec<String>) {
        if pkgs.is_empty() {
            return;
        }
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let refs: Vec<&str> = pkgs.iter().map(String::as_str).collect();
            let map = apt::fetch_metadata_batch(&refs);
            let _ = tx.send(BgMsg::BatchMeta(map));
        });
    }

    fn spawn_detail_probe(&self, pkg: String, is_installed: bool, simulate: bool) {
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let meta = apt::fetch_metadata_batch(&[pkg.as_str()]).remove(&pkg);
            let access = apt::probe_access_facts(&pkg, is_installed);
            let preview = if simulate {
                Some(apt::simulate_transaction(&pkg, false))
            } else {
                None
            };
            let _ = tx.send(BgMsg::DetailReady(Box::new(DetailPayload {
                package: pkg,
                meta,
                access,
                preview,
            })));
        });
    }

    fn spawn_cleanup_scan(&self) {
        let tx = self.bg_tx.clone();
        let installed = self.installed.clone();
        std::thread::spawn(move || {
            let snap = apt::measure_cleanup(&installed);
            let _ = tx.send(BgMsg::CleanupReady(snap));
        });
    }

    fn spawn_debian_search(&mut self, query: String) {
        self.searching_debian = true;
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let matches = apt::search_debian_names(&query, 24);
            let _ = tx.send(BgMsg::DebianSearch { query, matches });
        });
    }

    fn poll_bg(&mut self) -> bool {
        let mut changed = false;
        let mut drained = Vec::new();
        if let Some(rx) = &self.bg_rx {
            while let Ok(msg) = rx.try_recv() {
                drained.push(msg);
            }
        }
        for msg in drained {
            changed = true;
            match msg {
                BgMsg::InitialUpdates(ups) => {
                    self.loading_updates = false;
                    self.updates = ups;
                    self.rebuild_list();
                }
                BgMsg::BatchMeta(map) => {
                    self.meta.extend(map);
                    self.rebuild_list();
                }
                BgMsg::DetailReady(payload) => {
                    let DetailPayload {
                        package,
                        meta,
                        access,
                        preview,
                    } = *payload;
                    if self.loading_detail.as_deref() == Some(package.as_str()) {
                        self.loading_detail = None;
                    }
                    if let Some(m) = meta {
                        self.meta.insert(package.clone(), m);
                    }
                    self.detail_access.insert(package.clone(), access);
                    if let Some(p) = preview {
                        self.detail_preview.insert(package, p);
                    }
                    self.sync_chrome();
                }
                BgMsg::DebianSearch { query, matches } => {
                    if let Phase::Results { query: cur } = self.base_phase()
                        && *cur == query
                    {
                        self.searching_debian = false;
                        self.debian_results = matches;
                        self.rebuild_list();
                    }
                }
                BgMsg::CleanupReady(snap) => {
                    self.cleanup = Some(snap);
                    if matches!(self.base_phase(), Phase::Tab(Tab::Cleanup)) {
                        self.rebuild_list();
                    }
                }
                BgMsg::SimulationReady { seq, outcome } => {
                    self.finish_simulation(seq, *outcome);
                }
            }
        }
        changed
    }

    fn scan_script_installed(catalog: &Catalog) -> HashSet<String> {
        catalog
            .apps
            .iter()
            .filter(|a| a.is_script_app() && a.is_script_installed())
            .map(|a| a.id.clone())
            .collect()
    }

    fn catalog_app(&self, app: &AppRef) -> Option<&catalog::CatalogApp> {
        match app {
            AppRef::Catalog(i) => self.catalog.apps.get(*i),
            AppRef::Debian { .. } => None,
        }
    }

    fn is_catalog_installed(&self, app: &catalog::CatalogApp) -> bool {
        if app.is_script_app() {
            self.script_installed.contains(&app.id)
        } else {
            self.installed.contains_key(&app.package)
        }
    }

    fn is_app_ref_installed(&self, app: &AppRef) -> bool {
        match app {
            AppRef::Catalog(i) => self
                .catalog
                .apps
                .get(*i)
                .is_some_and(|a| self.is_catalog_installed(a)),
            AppRef::Debian { package, .. } => self.installed.contains_key(package),
        }
    }

    fn propose_app_install(&mut self, app: &AppRef) {
        if let AppRef::Catalog(i) = app
            && self.catalog.apps[*i].is_script_app()
        {
            self.propose_transaction(PendingAction::InstallScript(*i));
            return;
        }
        let pkg = app.package_name(&self.catalog).to_string();
        self.propose_transaction(PendingAction::Install(pkg));
    }

    fn propose_app_remove(&mut self, app: &AppRef) {
        if let AppRef::Catalog(i) = app
            && self.catalog.apps[*i].is_script_app()
        {
            self.propose_transaction(PendingAction::RemoveScript(*i));
            return;
        }
        let pkg = app.package_name(&self.catalog).to_string();
        self.propose_transaction(PendingAction::Remove(pkg));
    }

    fn reload_local_packages(&mut self) {
        self.installed = apt::dpkg_installed();
        self.script_installed = Self::scan_script_installed(&self.catalog);
        self.manual = apt::manual_packages();
        self.detail_access.clear();
        self.detail_preview.clear();
        self.spawn_initial_probes();
        if matches!(self.base_phase(), Phase::Tab(Tab::Cleanup)) {
            self.cleanup = None;
            self.spawn_cleanup_scan();
        }
        self.rebuild_list();
    }

    // ─── Deterministic Snapshot Fixtures ─────────────────────────────────────

    fn snapshot_base() -> Self {
        let catalog = Catalog::load();
        let mut installed = HashMap::new();
        installed.insert(
            "shotcut".to_string(),
            InstalledPkg {
                name: "shotcut".to_string(),
                version: "26.11.15+ds-1".to_string(),
                installed_kb: 38_400,
            },
        );
        installed.insert(
            "firefox-esr".to_string(),
            InstalledPkg {
                name: "firefox-esr".to_string(),
                version: "153.5.0esr-1".to_string(),
                installed_kb: 215_040,
            },
        );
        installed.insert(
            "btop".to_string(),
            InstalledPkg {
                name: "btop".to_string(),
                version: "1.4.7-1".to_string(),
                installed_kb: 1_842,
            },
        );
        let manual = ["shotcut", "firefox-esr", "btop"]
            .into_iter()
            .map(String::from)
            .collect();
        let mut meta = HashMap::new();
        meta.insert(
            "kdenlive".to_string(),
            PackageMeta {
                package: "kdenlive".to_string(),
                candidate: "26.08.3-1".to_string(),
                section: "video".to_string(),
                download_bytes: 4_718_592,
                installed_kb: 21_196,
                homepage: "https://kdenlive.org/".to_string(),
                origin: "http://deb.debian.org/debian forky/main".to_string(),
                summary: "non-linear video editor".to_string(),
                description: vec![
                    "Kdenlive is a multi-track non-linear video editor for Linux.".to_string(),
                    "Supports proxy editing, keyframes, titles and audio mixing.".to_string(),
                ],
            },
        );
        meta.insert(
            "shotcut".to_string(),
            PackageMeta {
                package: "shotcut".to_string(),
                candidate: "26.11.15+ds-1".to_string(),
                section: "video".to_string(),
                download_bytes: 3_200_000,
                installed_kb: 38_400,
                homepage: "https://shotcut.org/".to_string(),
                origin: "http://deb.debian.org/debian forky/main".to_string(),
                summary: "cross-platform video editor".to_string(),
                description: vec![
                    "Streamlined timeline editor with wide format support.".to_string(),
                ],
            },
        );
        let updates = vec![
            UpdateEntry {
                package: "openssl".to_string(),
                suite: "forky-security".to_string(),
                old_version: "3.5.1-1".to_string(),
                new_version: "3.5.2-1".to_string(),
                is_security: true,
                held_for_safety: false,
            },
            UpdateEntry {
                package: "firefox-esr".to_string(),
                suite: "forky".to_string(),
                old_version: "153.5.0esr-1".to_string(),
                new_version: "153.5.1esr-1".to_string(),
                is_security: false,
                held_for_safety: false,
            },
            UpdateEntry {
                package: "linux-image-arm64".to_string(),
                suite: "forky".to_string(),
                old_version: "7.2.7-1".to_string(),
                new_version: "7.3.5-1".to_string(),
                is_security: false,
                held_for_safety: true,
            },
        ];
        let mut detail_access = HashMap::new();
        detail_access.insert(
            "kdenlive".to_string(),
            AccessFacts {
                installed: false,
                services: Vec::new(),
                conffiles_count: 0,
                has_setuid: false,
            },
        );
        let mut detail_preview = HashMap::new();
        detail_preview.insert(
            "kdenlive".to_string(),
            TransactionPreview {
                package: "kdenlive".to_string(),
                remove: false,
                plan: pkg_guard::Plan {
                    installs: vec![
                        "kdenlive".to_string(),
                        "kdenlive-data".to_string(),
                        "melt".to_string(),
                    ],
                    upgrades: Vec::new(),
                    removes: Vec::new(),
                },
                verdict: Verdict::Allow,
                net_disk_kb: 88_064,
                blocked_or_err: None,
            },
        );
        let cleanup = Some(CleanupSnapshot {
            reclaimable: crate::clean::Reclaimable {
                trash_bytes: 24 * 1024 * 1024,
                thumb_bytes: 18 * 1024 * 1024,
                apt_bytes: 310 * 1024 * 1024,
                journal_bytes: 140 * 1024 * 1024,
                cache_bytes: 90 * 1024 * 1024,
                free_str: "14G".to_string(),
                total_str: "58G".to_string(),
                used_ratio: 75,
            },
            autoremove_pkgs: vec!["libfoo1".to_string(), "libbar2".to_string()],
            autoremove_kb: 145_408,
            residual_configs: vec!["old-app".to_string()],
            old_kernel_count: 1,
        });
        let (bg_tx, _bg_rx) = mpsc::channel();
        Self {
            catalog,
            installed,
            script_installed: HashSet::new(),
            manual,
            meta,
            updates,
            cleanup,
            clean_sel: [true, true, false, false],
            detail_access,
            detail_preview,
            debian_results: Vec::new(),
            searching_debian: false,
            loading_updates: false,
            loading_detail: None,
            spinner_tick: 0,
            sim_seq: 0,
            phase: Phase::Tab(Tab::Discover),
            search_input: Input::new(),
            cursor_blink_on: true,
            last_blink: Instant::now(),
            list: ListState::new(),
            row_tags: Vec::new(),
            rows_height: Cell::new(14),
            banner: None,
            header: Header::new("Hayato").subtitle("Software"),
            keybar: Vec::new(),
            hits: RefCell::new(HitBoxes::default()),
            bg_rx: None,
            bg_tx,
            pkg: None,
            open_advanced_pkg: false,
        }
    }

    pub fn for_snapshot_discover() -> Self {
        let mut s = Self::snapshot_base();
        s.rebuild_list();
        s
    }

    pub fn for_snapshot_category() -> Self {
        let mut s = Self::snapshot_base();
        s.set_phase(Phase::Category { intent_idx: 0 });
        s.rebuild_list();
        s
    }

    pub fn for_snapshot_detail() -> Self {
        let mut s = Self::snapshot_base();
        s.set_phase(Phase::Detail {
            app: AppRef::Catalog(0),
            from: Box::new(Phase::Category { intent_idx: 0 }),
        });
        s.rebuild_list();
        s
    }

    pub fn for_snapshot_updates() -> Self {
        let mut s = Self::snapshot_base();
        s.set_phase(Phase::Tab(Tab::Updates));
        s.rebuild_list();
        s
    }

    pub fn for_snapshot_cleanup() -> Self {
        let mut s = Self::snapshot_base();
        s.set_phase(Phase::Tab(Tab::Cleanup));
        s.rebuild_list();
        s
    }

    pub fn for_snapshot_packages() -> Self {
        let mut s = Self::snapshot_base();
        s.switch_tab(Tab::Packages);
        s
    }

    // ─── Row Construction & State Sync ───────────────────────────────────────

    fn update_badge_value(&self, pkg: &str, weight: Option<AppWeight>) -> String {
        if self.updates.iter().any(|u| u.package == pkg) {
            return "\u{2191} update".to_string();
        }
        if self.installed.contains_key(pkg) {
            return "\u{25cf} installed".to_string();
        }
        if let Some(m) = self.meta.get(pkg)
            && m.download_bytes > 0
        {
            return format_bytes(m.download_bytes);
        }
        weight.map(|w| w.short().to_string()).unwrap_or_default()
    }

    fn rebuild_list(&mut self) {
        let mut rows = Vec::new();
        let mut tags = Vec::new();

        match self.base_phase() {
            Phase::Tab(Tab::Discover) => {
                for (idx, intent) in self.catalog.intents.iter().enumerate() {
                    let apps = self.catalog.apps_for_intent(idx);
                    let names: Vec<&str> =
                        apps.iter().take(3).map(|(_, a)| a.name.as_str()).collect();
                    let installed_cnt = apps
                        .iter()
                        .filter(|(_, a)| self.is_catalog_installed(a))
                        .count();
                    let val = if installed_cnt > 0 {
                        format!("{installed_cnt}/{} on disk", apps.len())
                    } else {
                        format!("{} apps", apps.len())
                    };
                    rows.push(
                        Row::new(&intent.title)
                            .detail(names.join(", "))
                            .glyph(intent.ui_glyph())
                            .value(val),
                    );
                    tags.push(RowTag::Intent(idx));
                }
            }
            Phase::Category { intent_idx } => {
                for (app_idx, app) in self.catalog.apps_for_intent(*intent_idx) {
                    let is_inst = self.is_catalog_installed(app);
                    let has_upd = !app.is_script_app()
                        && self.updates.iter().any(|u| u.package == app.package);
                    let glyph = if has_upd {
                        Glyph::Sync
                    } else if is_inst {
                        Glyph::Check
                    } else {
                        Glyph::Box
                    };
                    let val = if app.is_script_app() {
                        if is_inst {
                            "installed".to_string()
                        } else {
                            "script".to_string()
                        }
                    } else {
                        self.update_badge_value(&app.package, Some(app.weight))
                    };
                    let detail = if app.is_script_app() {
                        format!("~/.local/bin · {}", app.summary)
                    } else {
                        format!("{} · {}", app.weight.label(), app.summary)
                    };
                    rows.push(Row::new(&app.name).detail(detail).glyph(glyph).value(val));
                    tags.push(RowTag::App(AppRef::Catalog(app_idx)));
                }
            }
            Phase::Results { query } => {
                let res = self.catalog.search(query);
                if !res.intents.is_empty() {
                    rows.push(Row::heading("Matching Tasks"));
                    tags.push(RowTag::Heading);
                    for ri in res.intents.iter().take(4) {
                        let intent = &self.catalog.intents[ri.intent_idx];
                        rows.push(
                            Row::new(&intent.title)
                                .detail(&intent.blurb)
                                .glyph(intent.ui_glyph())
                                .value(format!("{} apps", intent.apps.len())),
                        );
                        tags.push(RowTag::Intent(ri.intent_idx));
                    }
                }
                if !res.apps.is_empty() {
                    rows.push(Row::heading("In Curated Catalog"));
                    tags.push(RowTag::Heading);
                    for ra in &res.apps {
                        let app = &self.catalog.apps[ra.app_idx];
                        let is_inst = self.is_catalog_installed(app);
                        let val = if app.is_script_app() {
                            if is_inst {
                                "installed".to_string()
                            } else {
                                "script".to_string()
                            }
                        } else {
                            self.update_badge_value(&app.package, Some(app.weight))
                        };
                        rows.push(
                            Row::new(&app.name)
                                .detail(&app.summary)
                                .glyph(if is_inst { Glyph::Check } else { Glyph::Box })
                                .value(val),
                        );
                        tags.push(RowTag::App(AppRef::Catalog(ra.app_idx)));
                    }
                }
                if self.searching_debian {
                    rows.push(Row::heading(format!(
                        "{} Searching Debian APT…",
                        self.spinner_frame()
                    )));
                    tags.push(RowTag::Heading);
                } else if !self.debian_results.is_empty() {
                    rows.push(Row::heading("More from Debian APT"));
                    tags.push(RowTag::Heading);
                    for dm in &self.debian_results {
                        if self.catalog.app_by_package(&dm.package).is_some() {
                            continue;
                        }
                        let is_inst = self.installed.contains_key(&dm.package);
                        rows.push(
                            Row::new(&dm.package)
                                .detail(&dm.summary)
                                .glyph(if is_inst { Glyph::Check } else { Glyph::Debian })
                                .value(if is_inst { "installed" } else { "Debian" }),
                        );
                        tags.push(RowTag::App(AppRef::Debian {
                            package: dm.package.clone(),
                            summary: dm.summary.clone(),
                        }));
                    }
                }
            }
            Phase::Tab(Tab::Installed) => {
                // Curated apps first, then remaining manually-installed packages.
                let mut added_pkgs = HashSet::new();
                rows.push(Row::heading("Installed Applications"));
                tags.push(RowTag::Heading);
                for (app_idx, app) in self.catalog.apps.iter().enumerate() {
                    if app.is_script_app() {
                        if self.script_installed.contains(&app.id) {
                            rows.push(
                                Row::new(&app.name)
                                    .detail(&app.summary)
                                    .glyph(Glyph::Check)
                                    .value("~/.local/bin"),
                            );
                            tags.push(RowTag::App(AppRef::Catalog(app_idx)));
                        }
                    } else if let Some(inst) = self.installed.get(&app.package) {
                        added_pkgs.insert(app.package.clone());
                        let val = format!("{} · {}", inst.version, format_kb(inst.installed_kb));
                        rows.push(
                            Row::new(&app.name)
                                .detail(&app.summary)
                                .glyph(Glyph::Check)
                                .value(val),
                        );
                        tags.push(RowTag::App(AppRef::Catalog(app_idx)));
                    }
                }
                let mut manual_rest: Vec<&InstalledPkg> = self
                    .installed
                    .values()
                    .filter(|p| {
                        self.manual.contains(&p.name)
                            && !added_pkgs.contains(&p.name)
                            && !pkg_guard::is_kernel_or_boot(&p.name)
                    })
                    .collect();
                manual_rest.sort_by(|a, b| a.name.cmp(&b.name));
                if !manual_rest.is_empty() {
                    rows.push(Row::heading("Manual System Packages"));
                    tags.push(RowTag::Heading);
                    for p in manual_rest.into_iter().take(120) {
                        let val = format!("{} · {}", p.version, format_kb(p.installed_kb));
                        rows.push(
                            Row::new(&p.name)
                                .detail("Debian manual package")
                                .glyph(Glyph::Box)
                                .value(val),
                        );
                        tags.push(RowTag::App(AppRef::Debian {
                            package: p.name.clone(),
                            summary: format!("Installed version {}", p.version),
                        }));
                    }
                }
            }
            Phase::Tab(Tab::Updates) => {
                if self.loading_updates && self.updates.is_empty() {
                    rows.push(
                        Row::new(format!(
                            "{} Checking for upgradable packages…",
                            self.spinner_frame()
                        ))
                        .detail("Querying APT cache & security status")
                        .glyph(Glyph::Sync),
                    );
                    tags.push(RowTag::Heading);
                }
                for (i, u) in self.updates.iter().enumerate() {
                    let glyph = if u.held_for_safety {
                        Glyph::Lock
                    } else if u.is_security {
                        Glyph::Shield
                    } else {
                        Glyph::Sync
                    };
                    let val = if u.held_for_safety {
                        "held (hayato update)".to_string()
                    } else if u.is_security {
                        "security".to_string()
                    } else {
                        u.suite.clone()
                    };
                    rows.push(
                        Row::new(&u.package)
                            .detail(format!("{} \u{2192} {}", u.old_version, u.new_version))
                            .glyph(glyph)
                            .value(val),
                    );
                    tags.push(RowTag::UpdatePkg(i));
                }
            }
            Phase::Tab(Tab::Cleanup) => {
                if let Some(snap) = &self.cleanup {
                    let box_mark = |on: bool| if on { "[x]" } else { "[ ]" };
                    rows.push(
                        Row::new(format!(
                            "{} Unused dependencies (autoremove)",
                            box_mark(self.clean_sel[0])
                        ))
                        .detail(format!(
                            "{} packages no longer needed",
                            snap.autoremove_pkgs.len()
                        ))
                        .glyph(Glyph::Box)
                        .value(format_kb(snap.autoremove_kb)),
                    );
                    tags.push(RowTag::CleanItem(CleanKind::Autoremove));

                    rows.push(
                        Row::new(format!(
                            "{} Downloaded .deb cache",
                            box_mark(self.clean_sel[1])
                        ))
                        .detail("/var/cache/apt/archives")
                        .glyph(Glyph::Disk)
                        .value(format_bytes(snap.reclaimable.apt_bytes)),
                    );
                    tags.push(RowTag::CleanItem(CleanKind::AptCache));

                    rows.push(
                        Row::new(format!(
                            "{} Orphaned configs (rc state)",
                            box_mark(self.clean_sel[2])
                        ))
                        .detail(format!(
                            "{} removed package configs left on disk",
                            snap.residual_configs.len()
                        ))
                        .glyph(Glyph::Trash)
                        .value(format!("{} pkgs", snap.residual_configs.len())),
                    );
                    tags.push(RowTag::CleanItem(CleanKind::Residual));

                    let tt_bytes = snap
                        .reclaimable
                        .trash_bytes
                        .saturating_add(snap.reclaimable.thumb_bytes);
                    rows.push(
                        Row::new(format!(
                            "{} Trash & thumbnail caches",
                            box_mark(self.clean_sel[3])
                        ))
                        .detail("~/.local/share/Trash + ~/.cache/thumbnails")
                        .glyph(Glyph::Image)
                        .value(format_bytes(tt_bytes)),
                    );
                    tags.push(RowTag::CleanItem(CleanKind::TrashThumbs));

                    if snap.old_kernel_count > 0 {
                        rows.push(
                            Row::new(format!(
                                "! Old kernels: {} extra image(s)",
                                snap.old_kernel_count
                            ))
                            .detail("Protected in Software — manage via `hayato update`")
                            .glyph(Glyph::Warning)
                            .value("info only"),
                        );
                        tags.push(RowTag::CleanItem(CleanKind::OldKernelsNote));
                    }

                    rows.push(
                        Row::new("Clean selected items")
                            .detail("Runs autoremove, apt clean, or config purge safely")
                            .glyph(Glyph::Sparkles)
                            .value("Enter / c"),
                    );
                    tags.push(RowTag::CleanRun);
                } else {
                    rows.push(
                        Row::new(format!(
                            "{} Measuring reclaimable space…",
                            self.spinner_frame()
                        ))
                        .detail("Scanning apt cache, autoremove, trash & thumbnails")
                        .glyph(Glyph::Sync),
                    );
                    tags.push(RowTag::Heading);
                }
            }
            Phase::Tab(Tab::Packages)
            | Phase::Search { .. }
            | Phase::Detail { .. }
            | Phase::Simulating { .. }
            | Phase::Confirm(_)
            | Phase::Running { .. } => {
                self.sync_chrome();
                return;
            }
        }

        self.row_tags = tags;
        self.list.set_rows(rows);
        self.sync_chrome();
    }

    fn sync_chrome(&mut self) {
        let sec_count = self.updates.iter().filter(|u| u.is_security).count();
        let sp = self.spinner_frame();
        let status = match self.base_phase() {
            Phase::Tab(Tab::Discover) => {
                if self.loading_updates {
                    format!(
                        "{} packages installed · {sp} Checking updates…",
                        self.installed.len()
                    )
                } else if !self.updates.is_empty() {
                    format!(
                        "{} installed · {} updates ({sec_count} security)",
                        self.installed.len(),
                        self.updates.len()
                    )
                } else {
                    format!(
                        "{} packages installed · Source: Debian",
                        self.installed.len()
                    )
                }
            }
            Phase::Category { intent_idx } => self.catalog.intents[*intent_idx].title.clone(),
            Phase::Results { query } => {
                if self.searching_debian {
                    format!("{sp} Searching Debian APT for \"{query}\"…")
                } else {
                    format!("Search: \"{query}\"")
                }
            }
            Phase::Detail { app, .. } => {
                let pkg = app.package_name(&self.catalog);
                if self.loading_detail.as_deref() == Some(pkg) {
                    format!(
                        "{} · {sp} Loading details…",
                        app.display_name(&self.catalog)
                    )
                } else {
                    app.display_name(&self.catalog).to_string()
                }
            }
            Phase::Tab(Tab::Installed) => format!("{} installed", self.installed.len()),
            Phase::Tab(Tab::Updates) => {
                if self.loading_updates && self.updates.is_empty() {
                    format!("{sp} Checking for updates…")
                } else {
                    format!("{} upgradable ({sec_count} security)", self.updates.len())
                }
            }
            Phase::Tab(Tab::Cleanup) => self
                .cleanup
                .as_ref()
                .map(|c| format!("{} reclaimable", format_bytes(c.total_reclaimable_bytes())))
                .unwrap_or_else(|| format!("{sp} Scanning…")),
            Phase::Tab(Tab::Packages) => self
                .pkg
                .as_ref()
                .and_then(|p| p.header())
                .and_then(|h| h.status.clone())
                .unwrap_or_else(|| "APT package search & upgrade".to_string()),
            Phase::Search { .. } => "Search".to_string(),
            Phase::Simulating { title, .. } => format!("{sp} {title}…"),
            Phase::Confirm(k) => match &**k {
                ConfirmKind::Ask { .. } => "Confirm".to_string(),
                ConfirmKind::Blocked { .. } => "Blocked for safety".to_string(),
            },
            Phase::Running { .. } => "Running…".to_string(),
        };

        self.header = Header::new("Hayato").subtitle("Software").status(status);
        self.keybar = match self.base_phase() {
            Phase::Tab(Tab::Discover)
            | Phase::Category { .. }
            | Phase::Results { .. }
            | Phase::Search { .. } => vec![
                KeyHint::new("Enter", "open"),
                KeyHint::new("/", "search"),
                KeyHint::new("^1-5", "tab"),
                KeyHint::new("?", "keys"),
                KeyHint::new("Esc", "back"),
            ],
            Phase::Tab(Tab::Installed) => vec![
                KeyHint::new("Enter", "detail"),
                KeyHint::new("o", "open"),
                KeyHint::new("r", "remove"),
                KeyHint::new("^1-5", "tab"),
                KeyHint::new("?", "keys"),
                KeyHint::new("Esc", "back"),
            ],
            Phase::Tab(Tab::Updates) => vec![
                KeyHint::new("u", "update one"),
                KeyHint::new("U", "update all"),
                KeyHint::new("^U", "refresh lists"),
                KeyHint::new("^1-5", "tab"),
                KeyHint::new("?", "keys"),
                KeyHint::new("Esc", "back"),
            ],
            Phase::Tab(Tab::Cleanup) => vec![
                KeyHint::new("Space", "toggle"),
                KeyHint::new("c/Enter", "clean"),
                KeyHint::new("^1-5", "tab"),
                KeyHint::new("?", "keys"),
                KeyHint::new("Esc", "back"),
            ],
            Phase::Tab(Tab::Packages) => {
                let mut hints: Vec<KeyHint> = self
                    .pkg
                    .as_ref()
                    .and_then(|p| p.keybar())
                    .map(|s| s.to_vec())
                    .unwrap_or_default();
                if !hints.iter().any(|h| h.key == "^1-5") {
                    hints.push(KeyHint::new("^1-5", "tab"));
                }
                hints
            }
            Phase::Detail { app, .. } => {
                let pkg = app.package_name(&self.catalog);
                let is_script = self.catalog_app(app).is_some_and(|a| a.is_script_app());
                let is_inst = self.is_app_ref_installed(app);
                let has_upd = !is_script && self.updates.iter().any(|u| u.package == pkg);
                let mut hints = Vec::new();
                if !is_inst {
                    hints.push(KeyHint::new("i", "install"));
                }
                if has_upd {
                    hints.push(KeyHint::new("u", "update"));
                }
                if is_inst {
                    hints.push(KeyHint::new("o", "open"));
                    hints.push(KeyHint::new("r", "remove"));
                }
                hints.push(KeyHint::new("Esc", "back"));
                hints
            }
            Phase::Simulating { .. } => vec![KeyHint::new("Esc", "cancel")],
            Phase::Confirm(k) => match &**k {
                ConfirmKind::Ask { .. } => vec![
                    KeyHint::new("\u{2190}/\u{2192}", "choose"),
                    KeyHint::new("Enter", "confirm"),
                    KeyHint::new("Esc", "cancel"),
                ],
                ConfirmKind::Blocked { .. } => vec![KeyHint::new("Esc", "back")],
            },
            Phase::Running { .. } => vec![KeyHint::new("Esc", "back when done")],
        };
    }

    fn propose_safe_updates(&mut self) {
        let safe_pkgs: Vec<String> = self
            .updates
            .iter()
            .filter(|u| !u.held_for_safety)
            .map(|u| u.package.clone())
            .collect();
        self.propose_transaction(PendingAction::UpdatePackages(safe_pkgs));
    }

    fn set_phase(&mut self, next: Phase) {
        self.phase = next;
    }

    fn take_phase(&mut self) -> Phase {
        std::mem::replace(&mut self.phase, Phase::Tab(Tab::Discover))
    }

    fn base_phase(&self) -> &Phase {
        let mut cur = &self.phase;
        while let Phase::Search { return_to } = cur {
            cur = return_to;
        }
        cur
    }

    fn is_search_focused(&self) -> bool {
        matches!(self.phase, Phase::Search { .. })
    }

    fn enter_search(&mut self) {
        if !self.is_search_focused() {
            let return_to = Box::new(self.take_phase());
            self.set_phase(Phase::Search { return_to });
        }
    }

    fn leave_search(&mut self) {
        if self.is_search_focused()
            && let Phase::Search { return_to } = self.take_phase()
        {
            self.set_phase(*return_to);
        }
    }

    fn selected_tag(&self) -> Option<&RowTag> {
        self.list
            .selected_index()
            .and_then(|i| self.row_tags.get(i))
    }

    fn open_category(&mut self, intent_idx: usize) {
        self.set_phase(Phase::Category { intent_idx });
        let pkgs: Vec<String> = self
            .catalog
            .apps_for_intent(intent_idx)
            .into_iter()
            .filter(|(_, a)| !self.meta.contains_key(&a.package))
            .map(|(_, a)| a.package.clone())
            .collect();
        self.spawn_batch_meta(pkgs);
        self.rebuild_list();
    }

    fn trigger_search(&mut self, query: &str) {
        let q = query.trim().to_string();
        if q.is_empty() {
            self.set_phase(Phase::Tab(Tab::Discover));
            self.debian_results.clear();
            self.rebuild_list();
            return;
        }
        let res = self.catalog.search(&q);
        self.debian_results.clear();
        self.set_phase(Phase::Results { query: q.clone() });
        if res.apps.len() < 3 {
            self.spawn_debian_search(q);
        }
        self.rebuild_list();
    }

    fn open_detail(&mut self, app: AppRef) {
        let is_script = self.catalog_app(&app).is_some_and(|a| a.is_script_app());
        let pkg = app.package_name(&self.catalog).to_string();
        let is_inst = self.is_app_ref_installed(&app);
        self.leave_search();
        let return_to = self.take_phase();
        if is_script {
            self.loading_detail = None;
            self.set_phase(Phase::Detail {
                app,
                from: Box::new(return_to),
            });
        } else {
            self.loading_detail = Some(pkg.clone());
            self.set_phase(Phase::Detail {
                app,
                from: Box::new(return_to),
            });
            self.spawn_detail_probe(pkg, is_inst, !is_inst);
        }
        self.sync_chrome();
    }

    fn switch_tab(&mut self, tab: Tab) {
        self.loading_detail = None;
        self.set_phase(Phase::Tab(tab));
        if tab == Tab::Cleanup && self.cleanup.is_none() {
            self.spawn_cleanup_scan();
        }
        if tab == Tab::Packages && self.pkg.is_none() {
            self.pkg = Some(super::pkg::PkgScreen::new());
        }
        self.rebuild_list();
    }

    fn cycle_tab(&mut self, forward: bool) {
        let tabs = Tab::ALL;
        let cur = match self.base_phase() {
            Phase::Tab(t) => *t,
            Phase::Category { .. } | Phase::Results { .. } => Tab::Discover,
            _ => return,
        };
        let i = tabs.iter().position(|t| *t == cur).unwrap_or(0);
        let next = if forward {
            tabs[(i + 1) % tabs.len()]
        } else {
            tabs[(i + tabs.len() - 1) % tabs.len()]
        };
        self.switch_tab(next);
    }

    fn next_sim_seq(&mut self) -> u64 {
        self.sim_seq = self.sim_seq.wrapping_add(1);
        self.sim_seq
    }

    fn propose_transaction(&mut self, action: PendingAction) {
        self.leave_search();
        let return_to = Box::new(self.take_phase());
        match action {
            PendingAction::Install(pkg) => {
                let seq = self.next_sim_seq();
                self.set_phase(Phase::Simulating {
                    seq,
                    title: format!("Checking install plan for {pkg}"),
                    detail: "Running apt-get -s --no-install-recommends & safety guard…"
                        .to_string(),
                    return_to,
                    started_at: Instant::now(),
                });
                let tx = self.bg_tx.clone();
                std::thread::spawn(move || {
                    let preview = apt::simulate_transaction(&pkg, false);
                    let _ = tx.send(BgMsg::SimulationReady {
                        seq,
                        outcome: Box::new(SimOutcome::Install { pkg, preview }),
                    });
                });
            }
            PendingAction::Remove(pkg) => {
                let seq = self.next_sim_seq();
                self.set_phase(Phase::Simulating {
                    seq,
                    title: format!("Checking removal safety for {pkg}"),
                    detail: "Verifying kernel, boot & desktop session dependencies…".to_string(),
                    return_to,
                    started_at: Instant::now(),
                });
                let tx = self.bg_tx.clone();
                std::thread::spawn(move || {
                    let preview = apt::simulate_transaction(&pkg, true);
                    let _ = tx.send(BgMsg::SimulationReady {
                        seq,
                        outcome: Box::new(SimOutcome::Remove { pkg, preview }),
                    });
                });
            }
            PendingAction::InstallScript(idx) => {
                let app = &self.catalog.apps[idx];
                let script_name = app.install_script.as_deref().unwrap_or("installer.sh");
                let bin = app.bin_name();
                let msg = format!(
                    "Run {script_name} to install `{bin}` into ~/.local/bin (official release, no root required)?"
                );
                self.set_phase(Phase::Confirm(Box::new(ConfirmKind::Ask {
                    confirm: Confirm::new(format!("Install {}?", app.name), msg)
                        .with_options(&["Cancel", "Install"]),
                    action: PendingAction::InstallScript(idx),
                    return_to,
                })));
            }
            PendingAction::RemoveScript(idx) => {
                let app = &self.catalog.apps[idx];
                let bin = app.bin_name();
                let msg = format!("Remove `{bin}` from ~/.local/bin?");
                self.set_phase(Phase::Confirm(Box::new(ConfirmKind::Ask {
                    confirm: Confirm::new(format!("Remove {}?", app.name), msg)
                        .with_options(&["Cancel", "Remove"])
                        .destructive(true),
                    action: PendingAction::RemoveScript(idx),
                    return_to,
                })));
            }
            PendingAction::UpdatePackages(pkgs) => {
                if pkgs.is_empty() {
                    self.set_phase(*return_to);
                    self.banner = Some("No upgradable non-kernel packages selected".to_string());
                    self.sync_chrome();
                    return;
                }
                let seq = self.next_sim_seq();
                let title = if pkgs.len() == 1 {
                    format!("Checking update safety for {}", pkgs[0])
                } else {
                    format!("Checking update safety for {} packages", pkgs.len())
                };
                self.set_phase(Phase::Simulating {
                    seq,
                    title,
                    detail: "Simulating upgrade to protect kernel, boot & desktop session…"
                        .to_string(),
                    return_to,
                    started_at: Instant::now(),
                });
                let tx = self.bg_tx.clone();
                std::thread::spawn(move || {
                    let refs: Vec<&str> = pkgs.iter().map(String::as_str).collect();
                    let verdict = pkg_guard::check_install(&refs);
                    let _ = tx.send(BgMsg::SimulationReady {
                        seq,
                        outcome: Box::new(SimOutcome::UpdateGuard { pkgs, verdict }),
                    });
                });
            }
            PendingAction::UpdatePackageLists => {
                self.set_phase(*return_to);
                self.execute_pending(PendingAction::UpdatePackageLists);
                return;
            }
            PendingAction::RunCleanup {
                autoremove,
                apt_cache,
                residual,
                trash_thumbs,
            } => {
                let (purge, keep) = pkg_guard::split_residual(&residual);
                let mut desc: Vec<String> = Vec::new();
                if autoremove {
                    desc.push("apt autoremove".to_string());
                }
                if apt_cache {
                    desc.push("apt clean".to_string());
                }
                if trash_thumbs {
                    desc.push("trash & thumbnails".to_string());
                }
                if !purge.is_empty() {
                    desc.push("purge rc configs".to_string());
                }
                if !keep.is_empty() {
                    desc.push(format!("keep {} (the session needs it)", keep.join(", ")));
                }
                if desc.is_empty() {
                    self.set_phase(*return_to);
                    self.banner = Some("Select at least one cleanup item first".to_string());
                    self.sync_chrome();
                    return;
                }
                self.set_phase(Phase::Confirm(Box::new(ConfirmKind::Ask {
                    confirm: Confirm::new("Clean selected items?", desc.join(" · "))
                        .with_options(&["Cancel", "Clean"]),
                    action: PendingAction::RunCleanup {
                        autoremove,
                        apt_cache,
                        residual,
                        trash_thumbs,
                    },
                    return_to,
                })));
            }
        }
        self.sync_chrome();
    }

    fn finish_simulation(&mut self, seq: u64, outcome: SimOutcome) {
        let matches_active = matches!(self.phase, Phase::Simulating { seq: cur, .. } if cur == seq);
        if !matches_active {
            return;
        }
        let Phase::Simulating { return_to, .. } = self.take_phase() else {
            unreachable!();
        };
        match outcome {
            SimOutcome::Install { pkg, preview } => match preview.verdict {
                Verdict::Block(lines) => {
                    self.set_phase(Phase::Confirm(Box::new(ConfirmKind::Blocked {
                        title: format!("Install {pkg}: blocked for safety"),
                        lines,
                        return_to,
                    })));
                }
                Verdict::Warn(lines) => {
                    let detail = format!(
                        "{}\nAdds {} package(s) · {}",
                        lines.join("\n"),
                        preview.plan.installs.len(),
                        format_kb(preview.net_disk_kb.max(0) as u64)
                    );
                    self.set_phase(Phase::Confirm(Box::new(ConfirmKind::Ask {
                        confirm: Confirm::new(format!("Install {pkg}?"), detail)
                            .with_options(&["Cancel", "Install"]),
                        action: PendingAction::Install(pkg),
                        return_to,
                    })));
                }
                Verdict::Allow => {
                    let summary = if let Some(err) = preview.blocked_or_err {
                        format!("Simulation note: {err}")
                    } else {
                        format!(
                            "Adds {} package(s) · ~{} disk · --no-install-recommends",
                            preview.plan.installs.len(),
                            format_kb(preview.net_disk_kb.max(0) as u64)
                        )
                    };
                    self.set_phase(Phase::Confirm(Box::new(ConfirmKind::Ask {
                        confirm: Confirm::new(format!("Install {pkg}?"), summary)
                            .with_options(&["Cancel", "Install"]),
                        action: PendingAction::Install(pkg),
                        return_to,
                    })));
                }
            },
            SimOutcome::Remove { pkg, preview } => match preview.verdict {
                Verdict::Block(lines) => {
                    self.set_phase(Phase::Confirm(Box::new(ConfirmKind::Blocked {
                        title: format!("Remove {pkg}: blocked for safety"),
                        lines,
                        return_to,
                    })));
                }
                Verdict::Warn(lines) => {
                    self.set_phase(Phase::Confirm(Box::new(ConfirmKind::Ask {
                        confirm: Confirm::new(format!("Remove {pkg}?"), lines.join("\n"))
                            .with_options(&["Cancel", "Remove"])
                            .destructive(true),
                        action: PendingAction::Remove(pkg),
                        return_to,
                    })));
                }
                Verdict::Allow => {
                    self.set_phase(Phase::Confirm(Box::new(ConfirmKind::Ask {
                        confirm: Confirm::new(
                            format!("Remove {pkg}?"),
                            format!(
                                "Removes {} package(s) safely",
                                preview.plan.removes.len().max(1)
                            ),
                        )
                        .with_options(&["Cancel", "Remove"])
                        .destructive(true),
                        action: PendingAction::Remove(pkg),
                        return_to,
                    })));
                }
            },
            SimOutcome::UpdateGuard { pkgs, verdict } => match verdict {
                Ok(Verdict::Block(lines)) => {
                    self.set_phase(Phase::Confirm(Box::new(ConfirmKind::Blocked {
                        title: "Upgrade blocked for safety".to_string(),
                        lines,
                        return_to,
                    })));
                }
                Ok(Verdict::Warn(lines)) => {
                    let msg = format!("Update {} package(s)?\n{}", pkgs.len(), lines.join("\n"));
                    self.set_phase(Phase::Confirm(Box::new(ConfirmKind::Ask {
                        confirm: Confirm::new("Apply updates?", msg)
                            .with_options(&["Cancel", "Update"])
                            .destructive(true),
                        action: PendingAction::UpdatePackages(pkgs),
                        return_to,
                    })));
                }
                Err(err) => {
                    let msg = format!(
                        "Could not simulate update ({err}). Proceed with {} package(s)?",
                        pkgs.len()
                    );
                    self.set_phase(Phase::Confirm(Box::new(ConfirmKind::Ask {
                        confirm: Confirm::new("Apply updates (unverified)?", msg)
                            .with_options(&["Cancel", "Update"])
                            .destructive(true),
                        action: PendingAction::UpdatePackages(pkgs),
                        return_to,
                    })));
                }
                Ok(Verdict::Allow) => {
                    let msg = if pkgs.len() == 1 {
                        format!("Update {} (--no-install-recommends)?", pkgs[0])
                    } else {
                        format!("Update {} packages (--no-install-recommends)?", pkgs.len())
                    };
                    self.set_phase(Phase::Confirm(Box::new(ConfirmKind::Ask {
                        confirm: Confirm::new("Apply updates?", msg)
                            .with_options(&["Cancel", "Update"]),
                        action: PendingAction::UpdatePackages(pkgs),
                        return_to,
                    })));
                }
            },
            SimOutcome::CleanupAutoremove {
                apt_cache,
                residual,
                trash_thumbs,
                verdict,
            } => {
                self.launch_cleanup_task(
                    return_to,
                    Some(verdict),
                    apt_cache,
                    residual,
                    trash_thumbs,
                );
                return;
            }
        }
        self.sync_chrome();
    }

    fn clone_nav_phase(phase: &Phase) -> Phase {
        match phase {
            Phase::Tab(t) => Phase::Tab(*t),
            Phase::Category { intent_idx } => Phase::Category {
                intent_idx: *intent_idx,
            },
            Phase::Results { query } => Phase::Results {
                query: query.clone(),
            },
            Phase::Search { return_to } => Self::clone_nav_phase(return_to),
            Phase::Detail { app, from } => Phase::Detail {
                app: app.clone(),
                from: Box::new(Self::clone_nav_phase(from)),
            },
            _ => Phase::Tab(Tab::Discover),
        }
    }

    fn execute_pending(&mut self, action: PendingAction) {
        let return_to = match &self.phase {
            Phase::Confirm(k) => match &**k {
                ConfirmKind::Ask { return_to, .. } | ConfirmKind::Blocked { return_to, .. } => {
                    Box::new(Self::clone_nav_phase(return_to))
                }
            },
            other => Box::new(Self::clone_nav_phase(other)),
        };
        *self.hits.borrow_mut() = HitBoxes::default();

        let (tag, title, labels, steps): (String, String, Vec<String>, Vec<Vec<String>>) =
            match action {
                PendingAction::InstallScript(idx) => {
                    let app = &self.catalog.apps[idx];
                    let script = app
                        .resolve_install_script()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default();
                    let tag = format!("sw-script-install-{}", std::process::id());
                    let title = format!("Install {} (~/.local/bin)", app.name);
                    let labels = vec![format!(
                        "Download & install {} into ~/.local/bin",
                        app.bin_name()
                    )];
                    let steps = vec![vec!["bash".into(), script]];
                    if let Ok(task) = hayato_ui::Task::start_steps(tag, title, labels, true, steps)
                    {
                        self.set_phase(Phase::Running {
                            task: Box::new(TaskView::new(task)),
                            return_to,
                        });
                        self.sync_chrome();
                    }
                    return;
                }
                PendingAction::RemoveScript(idx) => {
                    let app = &self.catalog.apps[idx];
                    let script = app
                        .resolve_install_script()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default();
                    let tag = format!("sw-script-remove-{}", std::process::id());
                    let title = format!("Remove {} (~/.local/bin)", app.name);
                    let labels = vec![format!("Remove ~/.local/bin/{}", app.bin_name())];
                    let steps = vec![vec!["bash".into(), script, "--remove".into()]];
                    if let Ok(task) = hayato_ui::Task::start_steps(tag, title, labels, false, steps)
                    {
                        self.set_phase(Phase::Running {
                            task: Box::new(TaskView::new(task)),
                            return_to,
                        });
                        self.sync_chrome();
                    }
                    return;
                }
                PendingAction::Install(pkg) => (
                    format!("sw-install-{}", std::process::id()),
                    format!("Install {pkg}"),
                    vec![format!("apt-get install --no-install-recommends {pkg}")],
                    vec![pkg_guard::install_argv(&pkg)],
                ),
                PendingAction::Remove(pkg) => (
                    format!("sw-remove-{}", std::process::id()),
                    format!("Remove {pkg}"),
                    vec![format!("apt-get remove -y {pkg}")],
                    vec![vec![
                        "sudo".into(),
                        "-n".into(),
                        "DEBIAN_FRONTEND=noninteractive".into(),
                        "apt-get".into(),
                        "remove".into(),
                        "-y".into(),
                        "--".into(),
                        pkg,
                    ]],
                ),
                PendingAction::UpdatePackages(pkgs) => {
                    let mut cmd = vec![
                        "sudo".into(),
                        "-n".into(),
                        "DEBIAN_FRONTEND=noninteractive".into(),
                        "apt-get".into(),
                        "install".into(),
                        "-y".into(),
                        "--only-upgrade".into(),
                        "--no-install-recommends".into(),
                        "-o".into(),
                        "Dpkg::Options::=--force-confdef".into(),
                        "-o".into(),
                        "Dpkg::Options::=--force-confold".into(),
                        "--".into(),
                    ];
                    cmd.extend(pkgs.clone());
                    (
                        format!("sw-upd-{}", std::process::id()),
                        format!("Update {} package(s)", pkgs.len()),
                        vec![format!("Upgrading {}", pkgs.join(", "))],
                        vec![cmd],
                    )
                }
                PendingAction::UpdatePackageLists => (
                    format!("sw-lists-{}", std::process::id()),
                    "Refresh package lists".to_string(),
                    vec!["apt-get update".to_string()],
                    vec![vec![
                        "sudo".into(),
                        "-n".into(),
                        "apt-get".into(),
                        "update".into(),
                    ]],
                ),
                PendingAction::RunCleanup {
                    autoremove,
                    apt_cache,
                    residual,
                    trash_thumbs,
                } => {
                    if autoremove {
                        let seq = self.next_sim_seq();
                        self.set_phase(Phase::Simulating {
                            seq,
                            title: "Checking autoremove safety".to_string(),
                            detail: "Simulating apt-get autoremove to protect desktop session…"
                                .to_string(),
                            return_to,
                            started_at: Instant::now(),
                        });
                        let tx = self.bg_tx.clone();
                        std::thread::spawn(move || {
                            let verdict = pkg_guard::check_autoremove();
                            let _ = tx.send(BgMsg::SimulationReady {
                                seq,
                                outcome: Box::new(SimOutcome::CleanupAutoremove {
                                    apt_cache,
                                    residual,
                                    trash_thumbs,
                                    verdict,
                                }),
                            });
                        });
                        self.sync_chrome();
                        return;
                    }
                    self.launch_cleanup_task(return_to, None, apt_cache, residual, trash_thumbs);
                    return;
                }
            };

        let req = hayato_ui::privileged::PrivRequest::new(
            "Software",
            title.clone(),
            "Installing, updating or removing software changes the system for every user.",
        )
        .runs(labels.clone());
        if let Ok(view) = hayato_ui::privileged::start_task(&req, &tag, title, labels, false, steps)
        {
            self.set_phase(Phase::Running {
                task: Box::new(view),
                return_to,
            });
            self.sync_chrome();
        }
    }

    fn launch_cleanup_task(
        &mut self,
        return_to: Box<Phase>,
        autoremove_verdict: Option<Result<Verdict, String>>,
        apt_cache: bool,
        residual: Vec<String>,
        trash_thumbs: bool,
    ) {
        let mut lbls = Vec::new();
        let mut cmds = Vec::new();
        // A step whose command is `true` is a line of the log: the
        // guard skipped the work and the label says why. Labels and
        // commands stay one for one, so the running step is always
        // the one named (`Task::spawn_steps` advances both by index).
        if let Some(verdict) = autoremove_verdict {
            // The same rule as an explicit removal (AGENTS.md 12d):
            // autoremove decides on its own what is "unused", and
            // on this image that has included the compositor's
            // package. Simulate first, and keep it if the plan is
            // one the UI would block.
            match verdict {
                Ok(Verdict::Block(lines)) => {
                    lbls.push(format!(
                        "Skip autoremove: it would remove the session's packages ({})",
                        lines.join(", ")
                    ));
                    cmds.push(vec!["true".into()]);
                }
                Err(error) => {
                    lbls.push(format!("Skip autoremove: not simulated ({error})"));
                    cmds.push(vec!["true".into()]);
                }
                _ => {
                    lbls.push("Remove unused dependencies (apt autoremove)".to_string());
                    cmds.push(vec![
                        "sudo".into(),
                        "-n".into(),
                        "DEBIAN_FRONTEND=noninteractive".into(),
                        "apt-get".into(),
                        "autoremove".into(),
                        "-y".into(),
                    ]);
                }
            }
        }
        if apt_cache {
            lbls.push("Clean downloaded .deb cache".to_string());
            cmds.push(vec![
                "sudo".into(),
                "-n".into(),
                "apt-get".into(),
                "clean".into(),
            ]);
        }
        let (purge, keep) = pkg_guard::split_residual(&residual);
        if !keep.is_empty() {
            // A residual `sway` is Debian's conffile state after apt
            // swapped it for swayfx; purging it would delete
            // /etc/sway/config, so the bar and every keybind go.
            lbls.push(format!(
                "Keep {} (the session needs its config)",
                keep.join(", ")
            ));
            cmds.push(vec!["true".into()]);
        }
        if !purge.is_empty() {
            lbls.push(format!("Purge {} residual config(s)", purge.len()));
            let mut cmd = vec![
                "sudo".into(),
                "-n".into(),
                "dpkg".into(),
                "--purge".into(),
                "--".into(),
            ];
            cmd.extend(purge);
            cmds.push(cmd);
        }
        if trash_thumbs {
            lbls.push("Empty user trash & thumbnail cache".to_string());
            cmds.push(vec![
                "sh".into(),
                "-c".into(),
                "home=${HOME:?HOME not set}; rm -rf \"$home/.local/share/Trash/files\" \"$home/.local/share/Trash/info\" \"$home/.cache/thumbnails\"".into(),
            ]);
        }
        // `Task::spawn_steps` refuses an empty sequence: if the
        // guard kept every selected item, the task still opens and
        // says what it kept instead of doing nothing.
        if cmds.is_empty() {
            if lbls.is_empty() {
                lbls.push("Nothing to clean".to_string());
            }
            cmds.push(vec!["true".into()]);
        }
        let tag = format!("sw-clean-{}", std::process::id());
        let title = "Software Cleanup".to_string();
        let req = hayato_ui::privileged::PrivRequest::new(
            "Software",
            title.clone(),
            "Installing, updating or removing software changes the system for every user.",
        )
        .runs(lbls.clone());
        if let Ok(view) = hayato_ui::privileged::start_task(&req, &tag, title, lbls, false, cmds) {
            self.set_phase(Phase::Running {
                task: Box::new(view),
                return_to,
            });
            self.sync_chrome();
        }
    }

    fn open_app(&mut self, app: &AppRef) {
        let pkg = app.package_name(&self.catalog);
        if !self.installed.contains_key(pkg) {
            self.banner = Some(format!("{pkg} is not installed yet"));
            return;
        }
        let launch_cmd = match app {
            AppRef::Catalog(i) => self.catalog.apps[*i].launch.as_deref().unwrap_or(pkg),
            AppRef::Debian { package, .. } => package.as_str(),
        };
        let parts: Vec<&str> = launch_cmd.split_whitespace().collect();
        let Some((prog, args)) = parts.split_first() else {
            return;
        };
        if have_cmd(prog) {
            match spawn_detached_argv(prog, args) {
                Ok(()) => self.banner = Some(format!("Launched {launch_cmd}")),
                Err(e) => self.banner = Some(format!("Failed to launch {prog}: {e}")),
            }
        } else if have_cmd("gtk-launch") {
            match spawn_detached_argv("gtk-launch", &["--", launch_cmd]) {
                Ok(()) => self.banner = Some(format!("Launched {launch_cmd}")),
                Err(e) => self.banner = Some(format!("Failed to launch {launch_cmd}: {e}")),
            }
        } else {
            self.banner = Some(format!(
                "{pkg} is a CLI/library package (open a terminal to run it)"
            ));
        }
    }

    // ─── Rendering Helpers ───────────────────────────────────────────────────

    fn draw_top_bar(&self, buf: &mut Buffer, area: Rect, design: &Design) -> HitBoxes {
        let mut hb = HitBoxes::default();
        let active_tab = match self.base_phase() {
            Phase::Tab(t) => Some(*t),
            Phase::Category { .. } | Phase::Results { .. } => Some(Tab::Discover),
            _ => None,
        };
        let active_style = Style::default()
            .fg(design.color(ColorRole::Accent))
            .add_modifier(Modifier::BOLD);
        let idle_style = design.style(TextStyle::Dim);

        let upd_lbl = if self.updates.is_empty() {
            "Updates".to_string()
        } else {
            format!("Updates({})", self.updates.len())
        };
        let tabs: [(Tab, &str); 5] = [
            (Tab::Discover, "Discover"),
            (Tab::Installed, "Installed"),
            (Tab::Updates, upd_lbl.as_str()),
            (Tab::Cleanup, "Cleanup"),
            (Tab::Packages, "Packages"),
        ];

        let mut x = area.x.saturating_add(1);
        for (i, (tab, lbl)) in tabs.iter().enumerate() {
            let text = if active_tab == Some(*tab) {
                format!("[ {lbl} ]")
            } else {
                format!("  {lbl}  ")
            };
            let w = text.chars().count() as u16;
            if x + w > area.right() {
                break;
            }
            let st = if active_tab == Some(*tab) {
                active_style
            } else {
                idle_style
            };
            put(buf, x, area.y, &text, w, st);
            hb.tabs[i] = (*tab, Rect::new(x, area.y, w, 1));
            x += w + 1;
        }

        // Right-aligned `^1 … ^5` hint (matching the other 5 hubs) + inline Search field
        let hint = "^1 \u{2026} ^5";
        let hint_w = hint.chars().count() as u16;
        let hint_x = area.right().saturating_sub(hint_w + 1);
        if hint_x > x + 4 {
            put(buf, hint_x, area.y, hint, hint_w, idle_style);
            let search_w = hint_x.saturating_sub(x + 2).min(28);
            if search_w >= 12 {
                let sx = hint_x.saturating_sub(search_w + 2);
                let srect = Rect::new(sx, area.y, search_w, 1);
                let blink = self.cursor_blink_on || design.reduced_motion();
                self.search_input.render_field(
                    srect,
                    buf,
                    design,
                    "/ search apps…",
                    self.is_search_focused(),
                    blink,
                    ColorRole::Bg,
                    TextStyle::Body,
                );
                hb.search_box = srect;
            }
        }
        hb
    }

    fn split_panes(area: Rect) -> (Rect, Option<Rect>) {
        hayato_ui::split_panes(area, 52, 42)
    }

    fn draw_inspector(&self, buf: &mut Buffer, area: Rect, design: &Design) {
        let inner = draw_card_with(
            buf,
            area,
            design,
            Some("Preview"),
            ColorRole::Surface,
            design.style(TextStyle::Title),
        );
        if inner.width < 18 || inner.height < 6 {
            return;
        }
        let x = inner.x + 1;
        let w = inner.width.saturating_sub(2);
        let max_y = inner.bottom();
        let mut y = inner.y;
        let accent = Style::default()
            .fg(design.color(ColorRole::Accent))
            .add_modifier(Modifier::BOLD);
        let body = design.style(TextStyle::Body);
        let dim = design.style(TextStyle::Dim);
        let ok = Style::default()
            .fg(design.color(ColorRole::Ok))
            .add_modifier(Modifier::BOLD);

        match self.selected_tag() {
            Some(RowTag::Intent(idx)) => {
                let intent = &self.catalog.intents[*idx];
                put_trunc(buf, x, y, &intent.title.to_uppercase(), w, accent);
                y += 1;
                y = put_wrapped(buf, x, y, max_y, &intent.blurb, w, body);
                y += 1;
                let apps = self.catalog.apps_for_intent(*idx);
                let total_apps = apps.len();
                let mut shown = 0usize;
                for (_, app) in apps {
                    let remaining = total_apps - shown;
                    // Reserve the final row for a "+N more…" hint if there are more apps left.
                    let reserve = u16::from(remaining > 1);
                    if y + 1 >= max_y.saturating_sub(reserve) {
                        break;
                    }
                    let is_inst = self.is_catalog_installed(app);
                    let mark = if is_inst { "\u{25cf}" } else { "\u{25cb}" };
                    let mst = if is_inst { ok } else { dim };
                    put(buf, x, y, mark, 1, mst);
                    let tag_str = if app.is_script_app() {
                        "script"
                    } else {
                        app.weight.short()
                    };
                    let tag_w = tag_str.chars().count() as u16;
                    let name_max = w.saturating_sub(tag_w + 4).max(16);
                    put_trunc(buf, x + 2, y, &app.name, name_max, body);
                    let name_used = (app.name.chars().count() as u16).min(name_max);
                    let tag_col = (name_used + 2).max(21);
                    if tag_col + tag_w <= w {
                        put_trunc(
                            buf,
                            x + 2 + tag_col,
                            y,
                            tag_str,
                            w.saturating_sub(2 + tag_col),
                            dim,
                        );
                    }
                    y += 1;
                    let sum_limit = (y + 3).min(max_y.saturating_sub(reserve));
                    y = put_wrapped(
                        buf,
                        x + 2,
                        y,
                        sum_limit,
                        &app.summary,
                        w.saturating_sub(2),
                        dim,
                    );
                    shown += 1;
                }
                if shown < total_apps && y < max_y {
                    let more = total_apps - shown;
                    put_trunc(
                        buf,
                        x,
                        y,
                        &format!("+{more} more · Enter to browse all {total_apps}"),
                        w,
                        dim,
                    );
                }
            }
            Some(RowTag::App(app_ref)) => {
                let pkg = app_ref.package_name(&self.catalog);
                let name = app_ref.display_name(&self.catalog);
                put_trunc(buf, x, y, name, w, accent);
                y += 2;
                if let AppRef::Catalog(i) = app_ref
                    && self.catalog.apps[*i].is_script_app()
                {
                    let bin = self.catalog.apps[*i].bin_name();
                    y = put_wrapped(
                        buf,
                        x,
                        y,
                        max_y,
                        &format!("~/.local/bin/{bin} · zero-root script installer"),
                        w,
                        dim,
                    );
                    y += 1;
                } else if let Some(m) = self.meta.get(pkg) {
                    y = put_wrapped(
                        buf,
                        x,
                        y,
                        max_y,
                        &format!(
                            "Version {} · Download {}",
                            m.candidate,
                            format_bytes(m.download_bytes)
                        ),
                        w,
                        dim,
                    );
                    y = put_wrapped(
                        buf,
                        x,
                        y,
                        max_y,
                        &format!(
                            "On disk {} · {}",
                            format_kb(m.installed_kb),
                            m.source_badge().0
                        ),
                        w,
                        dim,
                    );
                    y += 1;
                }
                let pitch = match app_ref {
                    AppRef::Catalog(i) => self.catalog.apps[*i].summary.as_str(),
                    AppRef::Debian { summary, .. } => summary.as_str(),
                };
                y = put_wrapped(buf, x, y, max_y.saturating_sub(2), pitch, w, body);
                y += 1;
                if y < max_y {
                    put_wrapped(
                        buf,
                        x,
                        y,
                        max_y,
                        "Enter for details, sizes & permissions.",
                        w,
                        dim,
                    );
                }
            }
            Some(RowTag::UpdatePkg(i)) => {
                let u = &self.updates[*i];
                put_trunc(buf, x, y, &u.package, w, accent);
                y += 2;
                y = put_wrapped(
                    buf,
                    x,
                    y,
                    max_y,
                    &format!("{} \u{2192} {}", u.old_version, u.new_version),
                    w,
                    body,
                );
                y = put_wrapped(buf, x, y, max_y, &format!("Suite: {}", u.suite), w, dim);
                y += 1;
                if u.held_for_safety {
                    put_wrapped(
                        buf,
                        x,
                        y,
                        max_y,
                        "Protected kernel/boot package. Upgrade via `hayato update`.",
                        w,
                        Style::default().fg(design.color(ColorRole::Warn)),
                    );
                } else {
                    put_wrapped(
                        buf,
                        x,
                        y,
                        max_y,
                        "Press [u] to update or [U] to update all safe.",
                        w,
                        dim,
                    );
                }
            }
            _ => {
                put_trunc(buf, x, y, "HAYATO SOFTWARE", w, accent);
                y += 2;
                y = put_wrapped(
                    buf,
                    x,
                    y,
                    max_y,
                    "Native Debian APT catalog with kernel/boot guard.",
                    w,
                    body,
                );
                y += 1;
                put_wrapped(
                    buf,
                    x,
                    y,
                    max_y,
                    "All installs use --no-install-recommends after simulation.",
                    w,
                    dim,
                );
            }
        }
    }

    fn draw_detail(
        &self,
        buf: &mut Buffer,
        area: Rect,
        design: &Design,
        app: &AppRef,
        hb: &mut HitBoxes,
    ) {
        let pkg = app.package_name(&self.catalog);
        let name = app.display_name(&self.catalog);
        let script_app = self.catalog_app(app).filter(|a| a.is_script_app());
        let is_inst = self.is_app_ref_installed(app);
        let has_upd = script_app.is_none() && self.updates.iter().any(|u| u.package == pkg);

        let inner = draw_card_with(
            buf,
            area,
            design,
            Some(name),
            ColorRole::Surface,
            design.style(TextStyle::Title),
        );
        if inner.width < 28 || inner.height < 10 {
            return;
        }
        let x = inner.x + 1;
        let w = inner.width.saturating_sub(2);
        let mut y = inner.y;
        let dim = design.style(TextStyle::Dim);
        let body = design.style(TextStyle::Body);
        let accent = Style::default()
            .fg(design.color(ColorRole::Accent))
            .add_modifier(Modifier::BOLD);

        let (badge_txt, badge_role) = if has_upd {
            ("UPDATE AVAILABLE", ColorRole::Warn)
        } else if is_inst {
            ("INSTALLED", ColorRole::Ok)
        } else {
            ("AVAILABLE", ColorRole::Accent)
        };
        let bx = draw_badge(buf, x, y, design, badge_txt, badge_role);
        let pitch = match app {
            AppRef::Catalog(i) => self.catalog.apps[*i].summary.as_str(),
            AppRef::Debian { summary, .. } => summary.as_str(),
        };
        let detail_max_y = inner.bottom().saturating_sub(3);
        let inline_w = inner.right().saturating_sub(bx + 3);
        if (pitch.chars().count() as u16) <= inline_w {
            put(buf, bx + 2, y, pitch, inline_w, body);
            y += 2;
        } else {
            y += 2;
            y = put_wrapped(buf, x, y, detail_max_y, pitch, w, body);
            y += 1;
        }

        // Metadata lines
        if let Some(sa) = script_app {
            let script_name = sa.install_script.as_deref().unwrap_or("installer.sh");
            let bin = sa.bin_name();
            put_trunc(buf, x, y, "Binary", 12, dim);
            put_trunc(
                buf,
                x + 12,
                y,
                &format!("~/.local/bin/{bin} (no root required)"),
                w.saturating_sub(12),
                body,
            );
            y += 1;
            put_trunc(buf, x, y, "Installer", 12, dim);
            put_trunc(
                buf,
                x + 12,
                y,
                &format!("/usr/share/hayato/software/installers/{script_name}"),
                w.saturating_sub(12),
                dim,
            );
            y += 2;
            put_trunc(buf, x, y, "ACCESS & TRUST (USER-LOCAL SCRIPT)", w, accent);
            y += 1;
            y = put_wrapped(
                buf,
                x,
                y,
                detail_max_y,
                "Downloads the official arm64 upstream release, verifies SHA-256 when published, and installs to ~/.local/bin.",
                w,
                body,
            );
            put_wrapped(
                buf,
                x,
                y,
                detail_max_y,
                "Zero sudo required · Remove deletes ~/.local/bin/<tool> cleanly.",
                w,
                dim,
            );
        } else {
            let detail_loading = self.loading_detail.as_deref() == Some(pkg);
            let sp = self.spinner_frame();
            if detail_loading {
                put_trunc(
                    buf,
                    x,
                    y,
                    &format!("{sp} Loading package metadata & install preview…"),
                    w,
                    accent,
                );
                y += 1;
            }
            let inst_ver = self
                .installed
                .get(pkg)
                .map(|i| i.version.as_str())
                .unwrap_or("—");
            let cand_ver = self
                .meta
                .get(pkg)
                .map(|m| m.candidate.as_str())
                .unwrap_or(if detail_loading { "loading…" } else { "—" });
            put_trunc(buf, x, y, "Package", 12, dim);
            put_trunc(
                buf,
                x + 12,
                y,
                &format!("{pkg} · installed: {inst_ver} · candidate: {cand_ver}"),
                w.saturating_sub(12),
                body,
            );
            y += 1;

            let (dl, disk) = self
                .meta
                .get(pkg)
                .map(|m| (format_bytes(m.download_bytes), format_kb(m.installed_kb)))
                .unwrap_or_else(|| ("…".to_string(), "…".to_string()));
            let delta = self
                .detail_preview
                .get(pkg)
                .map(|p| {
                    format!(
                        " · +{} deps (+{})",
                        p.plan.installs.len(),
                        format_kb(p.net_disk_kb.max(0) as u64)
                    )
                })
                .unwrap_or_default();
            put_trunc(buf, x, y, "Size", 12, dim);
            put_trunc(
                buf,
                x + 12,
                y,
                &format!("Download {dl} · On disk {disk}{delta}"),
                w.saturating_sub(12),
                body,
            );
            y += 1;

            if let Some(m) = self.meta.get(pkg) {
                let (badge, reason) = m.source_badge();
                put_trunc(buf, x, y, "Source", 12, dim);
                put_trunc(
                    buf,
                    x + 12,
                    y,
                    &format!("{badge} ({reason})"),
                    w.saturating_sub(12),
                    body,
                );
                y += 1;
                if !m.homepage.is_empty() {
                    put_trunc(buf, x, y, "Home", 12, dim);
                    put_trunc(buf, x + 12, y, &m.homepage, w.saturating_sub(12), dim);
                    y += 1;
                }
            }
            y += 1;

            // Honest APT Permissions / System Impact section
            put_trunc(buf, x, y, "ACCESS & TRUST (APT)", w, accent);
            y += 1;
            put_trunc(
                buf,
                x,
                y,
                "! Runs with your full user permissions (system package · no sandbox)",
                w,
                Style::default().fg(design.color(ColorRole::Warn)),
            );
            y += 1;
            let facts_line = match self.detail_access.get(pkg) {
                Some(f) if f.installed => format!(
                    "services: {} · setuid: {} · conffiles: {}",
                    if f.services.is_empty() {
                        "none".to_string()
                    } else {
                        f.services.join(", ")
                    },
                    if f.has_setuid { "yes" } else { "no" },
                    f.conffiles_count
                ),
                _ => "services / setuid / /etc files: unknown until installed (no AppStream)"
                    .to_string(),
            };
            put_trunc(buf, x, y, &facts_line, w, dim);
            y += 2;

            // Description lines wrapped cleanly while space allows
            if let Some(m) = self.meta.get(pkg) {
                for para in m.description.iter().take(4) {
                    if y >= detail_max_y {
                        break;
                    }
                    if para.is_empty() {
                        continue;
                    }
                    y = put_wrapped(buf, x, y, detail_max_y, para, w, body);
                }
            }
        }

        // Action buttons row at bottom of detail card
        let by = inner.bottom().saturating_sub(2);
        let mut bx_cur = x;
        let primary_pill = Style::default()
            .fg(design.color(ColorRole::SelectionText))
            .bg(design.color(ColorRole::Accent))
            .add_modifier(Modifier::BOLD);
        let sec_pill = Style::default()
            .fg(design.color(ColorRole::Text))
            .bg(design.color(ColorRole::Bg));
        let danger_pill = Style::default()
            .fg(design.color(ColorRole::Danger))
            .bg(design.color(ColorRole::Bg));

        let mut push_btn = |kind: DetailBtn, label: &str, style: Style| {
            let bw = label.len() as u16;
            if bx_cur + bw <= inner.right() {
                put(buf, bx_cur, by, label, bw, style);
                hb.detail_buttons.push((kind, Rect::new(bx_cur, by, bw, 1)));
                bx_cur += bw + 2;
            }
        };
        if has_upd {
            push_btn(DetailBtn::Update, " Update (u) ", primary_pill);
        }
        if !is_inst {
            push_btn(DetailBtn::Install, " Install (i) ", primary_pill);
        } else {
            push_btn(DetailBtn::Open, " Open (o) ", primary_pill);
            push_btn(DetailBtn::Remove, " Remove (r) ", danger_pill);
        }
        push_btn(DetailBtn::Back, " Back (Esc) ", sec_pill);
    }

    fn draw_simulating(
        &self,
        buf: &mut Buffer,
        area: Rect,
        design: &Design,
        title: &str,
        detail: &str,
        started_at: Instant,
    ) {
        let inner = draw_card_with(
            buf,
            area,
            design,
            Some("Checking safety and dependencies"),
            ColorRole::Surface,
            design.style(TextStyle::Title),
        );
        if inner.width < 20 || inner.height < 5 {
            return;
        }
        let x = inner.x + 1;
        let w = inner.width.saturating_sub(2);
        let sp = self.spinner_frame();
        let elapsed = started_at.elapsed().as_secs();
        let heading = if elapsed > 0 {
            format!("{sp} {title} ({elapsed}s)")
        } else {
            format!("{sp} {title}…")
        };
        let accent = Style::default()
            .fg(design.color(ColorRole::Accent))
            .add_modifier(Modifier::BOLD);
        put_trunc(buf, x, inner.y + 1, &heading, w, accent);
        if inner.height >= 4 {
            put_trunc(buf, x, inner.y + 3, detail, w, design.style(TextStyle::Dim));
        }
        if inner.height >= 6 {
            put_trunc(
                buf,
                x,
                inner.y + 5,
                "Press Esc to cancel.",
                w,
                design.style(TextStyle::Dim),
            );
        }
    }
}

impl Screen for SoftwareScreen {
    fn header(&self) -> Option<&Header> {
        if let Phase::Running { task, .. } = &self.phase {
            return task.header();
        }
        Some(&self.header)
    }

    fn keybar(&self) -> Option<&[KeyHint]> {
        if let Phase::Running { task, .. } = &self.phase {
            return task.keybar();
        }
        Some(&self.keybar)
    }

    fn phase(&self) -> Option<&'static str> {
        Some(match &self.phase {
            Phase::Tab(Tab::Discover) => "discover",
            Phase::Tab(Tab::Installed) => "installed",
            Phase::Tab(Tab::Updates) => "updates",
            Phase::Tab(Tab::Cleanup) => "cleanup",
            Phase::Tab(Tab::Packages) => "packages",
            Phase::Category { .. } => "category",
            Phase::Results { .. } => "results",
            Phase::Search { .. } => "search",
            Phase::Detail { .. } => "detail",
            Phase::Simulating { .. } => "simulating",
            Phase::Confirm(_) => "confirm",
            Phase::Running { .. } => "running",
        })
    }

    fn needs_tick(&self) -> Option<Duration> {
        if let Phase::Running { task, .. } = &self.phase {
            return task.needs_tick();
        }
        if matches!(self.phase, Phase::Tab(Tab::Packages))
            && let Some(d) = self.pkg.as_ref().and_then(|p| p.needs_tick())
        {
            return Some(d);
        }
        if self.is_working() {
            return Some(Duration::from_millis(80));
        }
        if self.is_search_focused() {
            return Some(Duration::from_millis(250));
        }
        None
    }

    fn tick(&mut self) -> Outcome {
        if let Phase::Running { task, .. } = &mut self.phase {
            let res = task.tick();
            if matches!(res, Outcome::Done(_)) {
                let Phase::Running { return_to, .. } = self.take_phase() else {
                    unreachable!();
                };
                self.set_phase(*return_to);
                self.reload_local_packages();
                return Outcome::Consumed;
            }
            return res;
        }
        let mut changed = self.poll_bg();
        if matches!(self.phase, Phase::Tab(Tab::Packages))
            && let Some(pkg) = self.pkg.as_mut()
        {
            let res = pkg.tick();
            if !matches!(res, Outcome::Continue) {
                self.sync_chrome();
                changed = true;
            }
        }
        if self.is_working() {
            self.spinner_tick = (self.spinner_tick + 1) % BRAILLE_SPINNER.len();
            let list_has_spinner = matches!(
                self.base_phase(),
                Phase::Tab(Tab::Updates) if self.loading_updates && self.updates.is_empty()
            ) || matches!(
                self.base_phase(),
                Phase::Tab(Tab::Cleanup) if self.cleanup.is_none()
            ) || matches!(
                self.base_phase(),
                Phase::Results { .. } if self.searching_debian
            );
            if list_has_spinner {
                self.rebuild_list();
            } else {
                self.sync_chrome();
            }
            changed = true;
        }
        if self.is_search_focused() && self.last_blink.elapsed().as_millis() >= 500 {
            self.cursor_blink_on = !self.cursor_blink_on;
            self.last_blink = Instant::now();
            changed = true;
        }
        if changed {
            Outcome::Consumed
        } else {
            Outcome::Continue
        }
    }

    fn draw(&mut self, ctx: &mut BodyCtx) {
        if let Phase::Running { task, .. } = &mut self.phase {
            task.draw(ctx);
            return;
        }

        if let Phase::Simulating {
            title,
            detail,
            started_at,
            ..
        } = &self.phase
        {
            *self.hits.borrow_mut() = HitBoxes::default();
            self.draw_simulating(ctx.buf, ctx.area, ctx.design, title, detail, *started_at);
            return;
        }

        if let Phase::Confirm(kind) = &mut self.phase {
            *self.hits.borrow_mut() = HitBoxes {
                confirm_area: ctx.area,
                ..Default::default()
            };
            match &mut **kind {
                ConfirmKind::Ask { confirm, .. } => {
                    confirm.render(ctx.area, ctx.buf, ctx.design);
                }
                ConfirmKind::Blocked { title, lines, .. } => {
                    let inner = draw_card_with(
                        ctx.buf,
                        ctx.area,
                        ctx.design,
                        Some(title),
                        ColorRole::Surface,
                        Style::default()
                            .fg(ctx.design.color(ColorRole::Danger))
                            .add_modifier(Modifier::BOLD),
                    );
                    let danger = Style::default()
                        .fg(ctx.design.color(ColorRole::Danger))
                        .add_modifier(Modifier::BOLD);
                    let body = ctx.design.style(TextStyle::Body);
                    for (y, line) in (inner.y + 1..).zip(lines) {
                        if y >= inner.bottom() {
                            break;
                        }
                        let st = if line.starts_with("would ") {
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
                            st,
                        );
                    }
                }
            }
            return;
        }

        let area = ctx.area;
        if area.width < 40 || area.height < 10 {
            return;
        }
        let top_rect = Rect::new(area.x, area.y, area.width, 1);
        let mut hb = self.draw_top_bar(ctx.buf, top_rect, ctx.design);
        let body_area = Rect::new(
            area.x,
            area.y + 1,
            area.width,
            area.height.saturating_sub(1),
        );

        if matches!(self.phase, Phase::Tab(Tab::Packages)) {
            if self.pkg.is_none() {
                self.pkg = Some(super::pkg::PkgScreen::new());
            }
            hb.list_area = body_area;
            *self.hits.borrow_mut() = hb;
            if let Some(pkg) = self.pkg.as_mut() {
                let mut child_ctx = BodyCtx {
                    area: body_area,
                    buf: ctx.buf,
                    design: ctx.design,
                };
                pkg.draw(&mut child_ctx);
            }
            return;
        }

        if let Phase::Detail { app, .. } = &self.phase {
            self.draw_detail(ctx.buf, body_area, ctx.design, app, &mut hb);
            *self.hits.borrow_mut() = hb;
            return;
        }

        let (left, right) = Self::split_panes(body_area);
        let title = match &self.phase {
            Phase::Tab(Tab::Discover) => "What do you want to do?",
            Phase::Tab(Tab::Installed) => "Installed Software",
            Phase::Tab(Tab::Updates) => "Available Updates",
            Phase::Tab(Tab::Cleanup) => "Cleanup & Reclaim Space",
            Phase::Tab(Tab::Packages) => "Packages (APT)",
            Phase::Category { intent_idx } => self.catalog.intents[*intent_idx].title.as_str(),
            Phase::Results { .. } => "Search Results",
            _ => "Software",
        };
        let card = draw_card_with(
            ctx.buf,
            left,
            ctx.design,
            Some(title),
            ColorRole::Surface,
            ctx.design.style(TextStyle::Title),
        );

        let mut y = card.y;
        if let Some(msg) = &self.banner {
            put_trunc(
                ctx.buf,
                card.x + 1,
                y,
                msg,
                card.width.saturating_sub(2),
                Style::default()
                    .fg(ctx.design.color(ColorRole::Accent))
                    .add_modifier(Modifier::BOLD),
            );
            y += 1;
        }
        if matches!(self.phase, Phase::Tab(Tab::Updates)) && y + 1 < card.bottom() {
            let btn_style = Style::default()
                .fg(ctx.design.color(ColorRole::SelectionText))
                .bg(ctx.design.color(ColorRole::Accent))
                .add_modifier(Modifier::BOLD);
            let sec_style = Style::default()
                .fg(ctx.design.color(ColorRole::Text))
                .bg(ctx.design.color(ColorRole::Bg));
            let compact = card.width < 50;
            let u_lbl = if compact {
                " Update all (U) "
            } else {
                " Update all safe (U) "
            };
            let r_lbl = if compact {
                " Refresh (^U) "
            } else {
                " Refresh lists (Ctrl+U) "
            };
            let uw = u_lbl.len() as u16;
            put(ctx.buf, card.x + 1, y, u_lbl, uw, btn_style);
            hb.update_all_btn = Rect::new(card.x + 1, y, uw, 1);
            let rw = r_lbl.len() as u16;
            let rx = card.x + 1 + uw + 2;
            if rx + rw <= card.right() {
                put(ctx.buf, rx, y, r_lbl, rw, sec_style);
                hb.refresh_btn = Rect::new(rx, y, rw, 1);
            }
            y += 2;
        }

        let list_rect = Rect::new(card.x, y, card.width, card.bottom().saturating_sub(y));
        self.rows_height.set(list_rect.height);
        hb.list_area = list_rect;
        *self.hits.borrow_mut() = hb;
        self.list
            .render(list_rect, ctx.buf, ctx.design, !self.is_search_focused());

        if let Some(right_area) = right {
            self.draw_inspector(ctx.buf, right_area, ctx.design);
        }
    }

    fn key(&mut self, key: KeyEvent, design: &Design) -> Outcome {
        if key.kind != KeyEventKind::Press {
            return Outcome::Continue;
        }
        self.cursor_blink_on = true;
        self.last_blink = Instant::now();

        if let Phase::Running { task, .. } = &mut self.phase {
            let res = task.key(key, design);
            if matches!(res, Outcome::Done(_)) {
                let Phase::Running { return_to, .. } = self.take_phase() else {
                    unreachable!();
                };
                self.set_phase(*return_to);
                self.reload_local_packages();
                return Outcome::Consumed;
            }
            return res;
        }

        if let Phase::Simulating { .. } = &self.phase {
            if key.modifiers.contains(KeyModifiers::CONTROL)
                && matches!(key.code, KeyCode::Char('c' | 'C'))
            {
                return Outcome::Continue;
            }
            if matches!(key.code, KeyCode::Esc | KeyCode::Backspace) {
                let Phase::Simulating { return_to, .. } = self.take_phase() else {
                    unreachable!();
                };
                self.next_sim_seq();
                self.set_phase(*return_to);
                self.rebuild_list();
            }
            return Outcome::Consumed;
        }

        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('c' | 'C'))
        {
            return Outcome::Continue;
        }

        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('1') => {
                    self.switch_tab(Tab::Discover);
                    return Outcome::Consumed;
                }
                KeyCode::Char('2') => {
                    self.switch_tab(Tab::Installed);
                    return Outcome::Consumed;
                }
                KeyCode::Char('3') => {
                    self.switch_tab(Tab::Updates);
                    return Outcome::Consumed;
                }
                KeyCode::Char('4') => {
                    self.switch_tab(Tab::Cleanup);
                    return Outcome::Consumed;
                }
                KeyCode::Char('5') => {
                    self.switch_tab(Tab::Packages);
                    return Outcome::Consumed;
                }
                KeyCode::PageDown => {
                    self.cycle_tab(true);
                    return Outcome::Consumed;
                }
                KeyCode::PageUp => {
                    self.cycle_tab(false);
                    return Outcome::Consumed;
                }
                KeyCode::Tab => {
                    self.cycle_tab(!key.modifiers.contains(KeyModifiers::SHIFT));
                    return Outcome::Consumed;
                }
                KeyCode::BackTab => {
                    self.cycle_tab(false);
                    return Outcome::Consumed;
                }
                _ => {}
            }
        }
        if key.code == KeyCode::F(23) {
            self.cycle_tab(true);
            return Outcome::Consumed;
        }

        if matches!(self.phase, Phase::Tab(Tab::Packages)) {
            if self.pkg.is_none() {
                self.pkg = Some(super::pkg::PkgScreen::new());
            }
            if let Some(pkg) = self.pkg.as_mut() {
                if !pkg.is_modal()
                    && !key.modifiers.contains(KeyModifiers::ALT)
                    && matches!(key.code, KeyCode::Tab | KeyCode::BackTab)
                {
                    let forward =
                        key.code == KeyCode::Tab && !key.modifiers.contains(KeyModifiers::SHIFT);
                    self.cycle_tab(forward);
                    return Outcome::Consumed;
                }
                let res = pkg.key(key, design);
                self.sync_chrome();
                return res;
            }
        }

        if let Phase::Confirm(kind) = &mut self.phase {
            match &mut **kind {
                ConfirmKind::Blocked { .. } => {
                    if matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Backspace) {
                        let Phase::Confirm(boxed) = self.take_phase() else {
                            unreachable!();
                        };
                        if let ConfirmKind::Blocked { return_to, .. } = *boxed {
                            self.set_phase(*return_to);
                        }
                        self.rebuild_list();
                    }
                    return Outcome::Consumed;
                }
                ConfirmKind::Ask {
                    action, confirm, ..
                } => match confirm.handle(key) {
                    ConfirmAction::Chosen(1) => {
                        let act = action.clone();
                        self.execute_pending(act);
                        return Outcome::Consumed;
                    }
                    ConfirmAction::Chosen(_) | ConfirmAction::Cancelled => {
                        let Phase::Confirm(boxed) = self.take_phase() else {
                            unreachable!();
                        };
                        if let ConfirmKind::Ask { return_to, .. } = *boxed {
                            self.set_phase(*return_to);
                        }
                        self.rebuild_list();
                        return Outcome::Consumed;
                    }
                    ConfirmAction::None => return Outcome::Consumed,
                },
            }
        }

        // Search input focused handling
        if self.is_search_focused() {
            let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
            let alt = key.modifiers.contains(KeyModifiers::ALT);
            match key.code {
                KeyCode::Esc => {
                    self.leave_search();
                    return Outcome::Consumed;
                }
                KeyCode::Enter => {
                    self.leave_search();
                    let q = self.search_input.text().to_string();
                    self.trigger_search(&q);
                    return Outcome::Consumed;
                }
                KeyCode::Tab | KeyCode::BackTab | KeyCode::Up | KeyCode::Down => {
                    self.leave_search();
                }
                KeyCode::Char('p' | 'n') if ctrl && !alt => {
                    self.leave_search();
                }
                _ => match self.search_input.handle(key) {
                    InputAction::Changed => return Outcome::Consumed,
                    InputAction::Submitted => {
                        self.leave_search();
                        let q = self.search_input.text().to_string();
                        self.trigger_search(&q);
                        return Outcome::Consumed;
                    }
                    InputAction::Cancelled => {
                        self.leave_search();
                        return Outcome::Consumed;
                    }
                    InputAction::Ignored => {}
                },
            }
        }

        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('u') | KeyCode::Char('U'))
        {
            self.execute_pending(PendingAction::UpdatePackageLists);
            return Outcome::Consumed;
        }

        if matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
            let forward = key.code == KeyCode::Tab && !key.modifiers.contains(KeyModifiers::SHIFT);
            self.cycle_tab(forward);
            return Outcome::Consumed;
        }

        if key.modifiers.is_empty() {
            match key.code {
                KeyCode::Char('/') => {
                    self.enter_search();
                    return Outcome::Consumed;
                }
                KeyCode::Char('1') => {
                    self.switch_tab(Tab::Discover);
                    return Outcome::Consumed;
                }
                KeyCode::Char('2') => {
                    self.switch_tab(Tab::Installed);
                    return Outcome::Consumed;
                }
                KeyCode::Char('3') => {
                    self.switch_tab(Tab::Updates);
                    return Outcome::Consumed;
                }
                KeyCode::Char('4') => {
                    self.switch_tab(Tab::Cleanup);
                    return Outcome::Consumed;
                }
                KeyCode::Char('5') | KeyCode::Char('a') => {
                    self.switch_tab(Tab::Packages);
                    return Outcome::Consumed;
                }
                KeyCode::Esc | KeyCode::Backspace => {
                    return match &self.phase {
                        Phase::Detail { .. } => {
                            let Phase::Detail { from, .. } = self.take_phase() else {
                                unreachable!();
                            };
                            self.loading_detail = None;
                            self.set_phase(*from);
                            self.rebuild_list();
                            Outcome::Consumed
                        }
                        Phase::Category { .. } | Phase::Results { .. } => {
                            self.switch_tab(Tab::Discover);
                            Outcome::Consumed
                        }
                        Phase::Tab(_) if key.code == KeyCode::Esc => {
                            Outcome::Done(hayato_ui::app::exit::ESCAPE)
                        }
                        _ => Outcome::Consumed,
                    };
                }
                KeyCode::Char('q') => {
                    if matches!(self.phase, Phase::Detail { .. }) {
                        let Phase::Detail { from, .. } = self.take_phase() else {
                            unreachable!();
                        };
                        self.loading_detail = None;
                        self.set_phase(*from);
                        self.rebuild_list();
                        return Outcome::Consumed;
                    }
                    return Outcome::Done(hayato_ui::app::exit::ESCAPE);
                }
                _ => {}
            }
        }

        // Detail page shortcuts
        if let Phase::Detail { app, .. } = &self.phase {
            let pkg = app.package_name(&self.catalog).to_string();
            let app_clone = app.clone();
            if key.modifiers.is_empty() {
                match key.code {
                    KeyCode::Char('i') | KeyCode::Enter => {
                        if !self.is_app_ref_installed(&app_clone) {
                            self.propose_app_install(&app_clone);
                        } else {
                            self.open_app(&app_clone);
                        }
                        return Outcome::Consumed;
                    }
                    KeyCode::Char('u') => {
                        if self.updates.iter().any(|u| u.package == pkg) {
                            self.propose_transaction(PendingAction::UpdatePackages(vec![pkg]));
                        }
                        return Outcome::Consumed;
                    }
                    KeyCode::Char('o') => {
                        self.open_app(&app_clone);
                        return Outcome::Consumed;
                    }
                    KeyCode::Char('r') => {
                        if self.is_app_ref_installed(&app_clone) {
                            self.propose_app_remove(&app_clone);
                        }
                        return Outcome::Consumed;
                    }
                    _ => {}
                }
            }
            return Outcome::Continue;
        }

        // Context-specific keys on lists
        if key.modifiers.is_empty() {
            match key.code {
                KeyCode::Char(' ') if matches!(self.phase, Phase::Tab(Tab::Cleanup)) => {
                    if let Some(RowTag::CleanItem(ck)) = self.selected_tag().cloned() {
                        match ck {
                            CleanKind::Autoremove => self.clean_sel[0] = !self.clean_sel[0],
                            CleanKind::AptCache => self.clean_sel[1] = !self.clean_sel[1],
                            CleanKind::Residual => self.clean_sel[2] = !self.clean_sel[2],
                            CleanKind::TrashThumbs => self.clean_sel[3] = !self.clean_sel[3],
                            CleanKind::OldKernelsNote => {}
                        }
                        self.rebuild_list();
                    }
                    return Outcome::Consumed;
                }
                KeyCode::Char('c') if matches!(self.phase, Phase::Tab(Tab::Cleanup)) => {
                    let residual = self
                        .cleanup
                        .as_ref()
                        .filter(|_| self.clean_sel[2])
                        .map(|c| c.residual_configs.clone())
                        .unwrap_or_default();
                    self.propose_transaction(PendingAction::RunCleanup {
                        autoremove: self.clean_sel[0],
                        apt_cache: self.clean_sel[1],
                        residual,
                        trash_thumbs: self.clean_sel[3],
                    });
                    return Outcome::Consumed;
                }
                KeyCode::Char('U') if matches!(self.phase, Phase::Tab(Tab::Updates)) => {
                    self.propose_safe_updates();
                    return Outcome::Consumed;
                }
                KeyCode::Char('u') if matches!(self.phase, Phase::Tab(Tab::Updates)) => {
                    if let Some(RowTag::UpdatePkg(i)) = self.selected_tag().cloned() {
                        let u = &self.updates[i];
                        if u.held_for_safety {
                            self.banner = Some(format!(
                                "{} is held for safety — run `hayato update`",
                                u.package
                            ));
                        } else {
                            self.propose_transaction(PendingAction::UpdatePackages(vec![
                                u.package.clone(),
                            ]));
                        }
                    }
                    return Outcome::Consumed;
                }
                KeyCode::Char('o') => {
                    if let Some(RowTag::App(app)) = self.selected_tag().cloned() {
                        self.open_app(&app);
                    }
                    return Outcome::Consumed;
                }
                KeyCode::Char('r') => {
                    if let Some(RowTag::App(app)) = self.selected_tag().cloned()
                        && self.is_app_ref_installed(&app)
                    {
                        self.propose_app_remove(&app);
                    }
                    return Outcome::Consumed;
                }
                KeyCode::Char('i') => {
                    if let Some(RowTag::App(app)) = self.selected_tag().cloned() {
                        self.propose_app_install(&app);
                    }
                    return Outcome::Consumed;
                }
                KeyCode::Enter => {
                    return self.activate_selected();
                }
                _ => {}
            }
        }

        if key.modifiers == KeyModifiers::SHIFT
            && key.code == KeyCode::Char('U')
            && matches!(self.phase, Phase::Tab(Tab::Updates))
        {
            self.propose_safe_updates();
            return Outcome::Consumed;
        }

        match self.list.handle(key, self.rows_height.get(), design) {
            ListAction::Activated(_) => self.activate_selected(),
            ListAction::Moved => Outcome::Consumed,
            ListAction::Ignored => Outcome::Continue,
        }
    }

    fn hit(&self, _area: Rect, col: u16, row: u16, design: &Design) -> Option<usize> {
        if matches!(self.phase, Phase::Running { .. } | Phase::Simulating { .. }) {
            return None;
        }
        let in_rect = |r: Rect| {
            r.width > 0
                && r.height > 0
                && col >= r.x
                && col < r.right()
                && row >= r.y
                && row < r.bottom()
        };
        let hb = self.hits.borrow();
        if let Phase::Confirm(k) = &self.phase {
            return match &**k {
                ConfirmKind::Ask { confirm, .. } => confirm.hit(hb.confirm_area, design, col, row),
                ConfirmKind::Blocked { .. } => Some(0),
            };
        }
        for (i, (_, r)) in hb.tabs.iter().enumerate() {
            if in_rect(*r) {
                return Some(HIT_TAB_BASE + i);
            }
        }
        if in_rect(hb.search_box) {
            return Some(HIT_SEARCH);
        }
        if in_rect(hb.advanced_btn) {
            return Some(HIT_ADVANCED);
        }
        if in_rect(hb.update_all_btn) {
            return Some(HIT_UPDATE_ALL);
        }
        if in_rect(hb.refresh_btn) {
            return Some(HIT_REFRESH);
        }
        for (i, (_, r)) in hb.detail_buttons.iter().enumerate() {
            if in_rect(*r) {
                return Some(HIT_DETAIL_BASE + i);
            }
        }
        self.list.hit_row(hb.list_area, col, row, design)
    }

    fn click(&mut self, index: Option<usize>) -> Outcome {
        if matches!(self.phase, Phase::Running { .. } | Phase::Simulating { .. }) {
            return Outcome::Consumed;
        }
        let Some(index) = index else {
            return Outcome::Continue;
        };
        if let Phase::Confirm(k) = &mut self.phase {
            match &mut **k {
                ConfirmKind::Blocked { .. } => {
                    let Phase::Confirm(boxed) = self.take_phase() else {
                        unreachable!();
                    };
                    if let ConfirmKind::Blocked { return_to, .. } = *boxed {
                        self.set_phase(*return_to);
                    }
                    self.rebuild_list();
                }
                ConfirmKind::Ask {
                    action, confirm, ..
                } => match confirm.click(index) {
                    ConfirmAction::Chosen(1) => {
                        let act = action.clone();
                        self.execute_pending(act);
                    }
                    ConfirmAction::Chosen(_) | ConfirmAction::Cancelled => {
                        let Phase::Confirm(boxed) = self.take_phase() else {
                            unreachable!();
                        };
                        if let ConfirmKind::Ask { return_to, .. } = *boxed {
                            self.set_phase(*return_to);
                        }
                        self.rebuild_list();
                    }
                    ConfirmAction::None => {}
                },
            }
            return Outcome::Consumed;
        }

        match index {
            i if i == HIT_TAB_BASE => self.switch_tab(Tab::Discover),
            i if i == HIT_TAB_BASE + 1 => self.switch_tab(Tab::Installed),
            i if i == HIT_TAB_BASE + 2 => self.switch_tab(Tab::Updates),
            i if i == HIT_TAB_BASE + 3 => self.switch_tab(Tab::Cleanup),
            i if i == HIT_TAB_BASE + 4 => self.switch_tab(Tab::Packages),
            HIT_SEARCH => self.enter_search(),
            HIT_ADVANCED => self.switch_tab(Tab::Packages),
            HIT_UPDATE_ALL => {
                let safe_pkgs: Vec<String> = self
                    .updates
                    .iter()
                    .filter(|u| !u.held_for_safety)
                    .map(|u| u.package.clone())
                    .collect();
                self.propose_transaction(PendingAction::UpdatePackages(safe_pkgs));
            }
            HIT_REFRESH => self.execute_pending(PendingAction::UpdatePackageLists),
            i if (HIT_DETAIL_BASE..HIT_DETAIL_END).contains(&i) => {
                let btn = self
                    .hits
                    .borrow()
                    .detail_buttons
                    .get(i - HIT_DETAIL_BASE)
                    .map(|(b, _)| *b);
                if let (Some(btn), Phase::Detail { app, .. }) = (btn, &self.phase) {
                    let app_c = app.clone();
                    let pkg = app_c.package_name(&self.catalog).to_string();
                    match btn {
                        DetailBtn::Install => {
                            self.propose_app_install(&app_c);
                        }
                        DetailBtn::Update => {
                            self.propose_transaction(PendingAction::UpdatePackages(vec![pkg]));
                        }
                        DetailBtn::Open => self.open_app(&app_c),
                        DetailBtn::Remove => {
                            self.propose_app_remove(&app_c);
                        }
                        DetailBtn::Back => {
                            let Phase::Detail { from, .. } = self.take_phase() else {
                                unreachable!();
                            };
                            self.loading_detail = None;
                            self.set_phase(*from);
                            self.rebuild_list();
                        }
                    }
                }
            }
            row_idx => {
                self.leave_search();
                self.list.set_cursor(row_idx);
                return self.activate_selected();
            }
        }
        Outcome::Consumed
    }
}

impl SoftwareScreen {
    fn activate_selected(&mut self) -> Outcome {
        let Some(tag) = self.selected_tag().cloned() else {
            return Outcome::Consumed;
        };
        match tag {
            RowTag::Heading | RowTag::CleanItem(CleanKind::OldKernelsNote) => Outcome::Consumed,
            RowTag::Intent(idx) => {
                self.open_category(idx);
                Outcome::Consumed
            }
            RowTag::App(app) => {
                self.open_detail(app);
                Outcome::Consumed
            }
            RowTag::UpdatePkg(i) => {
                let u = &self.updates[i];
                if u.held_for_safety {
                    self.banner = Some(format!(
                        "{} is held for safety — run `hayato update`",
                        u.package
                    ));
                } else {
                    self.propose_transaction(PendingAction::UpdatePackages(vec![
                        u.package.clone(),
                    ]));
                }
                Outcome::Consumed
            }
            RowTag::CleanItem(ck) => {
                match ck {
                    CleanKind::Autoremove => self.clean_sel[0] = !self.clean_sel[0],
                    CleanKind::AptCache => self.clean_sel[1] = !self.clean_sel[1],
                    CleanKind::Residual => self.clean_sel[2] = !self.clean_sel[2],
                    CleanKind::TrashThumbs => self.clean_sel[3] = !self.clean_sel[3],
                    CleanKind::OldKernelsNote => {}
                }
                self.rebuild_list();
                Outcome::Consumed
            }
            RowTag::CleanRun => {
                let residual = self
                    .cleanup
                    .as_ref()
                    .filter(|_| self.clean_sel[2])
                    .map(|c| c.residual_configs.clone())
                    .unwrap_or_default();
                self.propose_transaction(PendingAction::RunCleanup {
                    autoremove: self.clean_sel[0],
                    apt_cache: self.clean_sel[1],
                    residual,
                    trash_thumbs: self.clean_sel[3],
                });
                Outcome::Consumed
            }
        }
    }
}

// ─── Headless CLI & Entry Point ──────────────────────────────────────────────

pub fn status_summary() -> String {
    let inst = apt::dpkg_installed().len();
    let ups = apt::fetch_upgradable();
    let sec = ups.iter().filter(|u| u.is_security).count();
    let clean = crate::clean::calculate_reclaimable();
    let rec_mb = clean.safe_reclaimable_bytes() / (1024 * 1024);
    format!(
        "installed={inst} updates={} security={sec} reclaimable={rec_mb}MB",
        ups.len()
    )
}

pub fn print_rows() {
    let cat = Catalog::load();
    for intent in &cat.intents {
        println!("{}\t{}\t{}", intent.id, intent.title, intent.apps.join(","));
    }
}

pub fn print_updates() {
    for u in apt::fetch_upgradable() {
        let tag = if u.held_for_safety {
            "held"
        } else if u.is_security {
            "security"
        } else {
            &u.suite
        };
        println!(
            "{}\t{}\t{}\t{}",
            u.package, u.old_version, u.new_version, tag
        );
    }
}

pub fn print_search(query: &str) {
    let cat = Catalog::load();
    let res = cat.search(query);
    for ri in &res.intents {
        let intent = &cat.intents[ri.intent_idx];
        println!("intent\t{}\t{}\t{}", intent.id, intent.title, intent.blurb);
    }
    for ra in &res.apps {
        let app = &cat.apps[ra.app_idx];
        println!("app\t{}\t{}\t{}", app.package, app.name, app.summary);
    }
}

/// Word-wrap `text` into lines fitting within `max_width` display columns,
/// hard-breaking only single tokens longer than `max_width`.
fn wrap_text(text: &str, max_width: u16) -> Vec<String> {
    let width = max_width as usize;
    if width == 0 || text.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut cur_w = 0usize;
    for word in text.split_whitespace() {
        let word_w = word.chars().count();
        if cur_w == 0 {
            if word_w <= width {
                current.push_str(word);
                cur_w = word_w;
            } else {
                let mut chunk = String::new();
                let mut chunk_w = 0usize;
                for ch in word.chars() {
                    if chunk_w == width {
                        lines.push(std::mem::take(&mut chunk));
                        chunk_w = 0;
                    }
                    chunk.push(ch);
                    chunk_w += 1;
                }
                current = chunk;
                cur_w = chunk_w;
            }
        } else if cur_w + 1 + word_w <= width {
            current.push(' ');
            current.push_str(word);
            cur_w += 1 + word_w;
        } else {
            lines.push(std::mem::take(&mut current));
            if word_w <= width {
                current.push_str(word);
                cur_w = word_w;
            } else {
                let mut chunk = String::new();
                let mut chunk_w = 0usize;
                for ch in word.chars() {
                    if chunk_w == width {
                        lines.push(std::mem::take(&mut chunk));
                        chunk_w = 0;
                    }
                    chunk.push(ch);
                    chunk_w += 1;
                }
                current = chunk;
                cur_w = chunk_w;
            }
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// Draw `text` word-wrapped within `width`, stopping before `max_y` (exclusive).
/// Truncates with `…` only if lines genuinely exceed `max_y`.
fn put_wrapped(
    buf: &mut Buffer,
    x: u16,
    mut y: u16,
    max_y: u16,
    text: &str,
    width: u16,
    style: Style,
) -> u16 {
    if y >= max_y || width == 0 {
        return y;
    }
    let lines = wrap_text(text, width);
    let avail = (max_y - y) as usize;
    for (i, line) in lines.iter().take(avail).enumerate() {
        if i + 1 == avail && lines.len() > avail {
            let with_more = format!("{line} \u{2026}");
            put_trunc(buf, x, y, &with_more, width, style);
        } else {
            put(buf, x, y, line, width, style);
        }
        y += 1;
    }
    y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_transitions_from_discover_to_category_and_detail() {
        let mut s = SoftwareScreen::for_snapshot_discover();
        assert_eq!(s.phase(), Some("discover"));
        s.open_category(0);
        assert_eq!(s.phase(), Some("category"));
        s.open_detail(AppRef::Catalog(0));
        assert_eq!(s.phase(), Some("detail"));
    }

    #[test]
    fn switching_tabs_updates_phase_name() {
        let mut s = SoftwareScreen::for_snapshot_discover();
        s.switch_tab(Tab::Installed);
        assert_eq!(s.phase(), Some("installed"));
        s.switch_tab(Tab::Updates);
        assert_eq!(s.phase(), Some("updates"));
        s.switch_tab(Tab::Cleanup);
        assert_eq!(s.phase(), Some("cleanup"));
    }

    #[test]
    fn split_panes_shows_preview_at_pick_window_width() {
        let (_, compact) = SoftwareScreen::split_panes(Rect::new(0, 0, 80, 22));
        assert!(compact.is_none());

        let (left_pick, preview_pick) = SoftwareScreen::split_panes(Rect::new(0, 0, 96, 30));
        assert!(preview_pick.is_some());
        assert!(left_pick.width >= 48);

        let (left_wide, preview_wide) = SoftwareScreen::split_panes(Rect::new(0, 0, 152, 42));
        assert_eq!(left_wide.width, 79);
        assert_eq!(preview_wide.unwrap().width, 72);
    }

    #[test]
    fn search_focus_is_part_of_phase_and_restores_previous_phase() {
        let mut s = SoftwareScreen::for_snapshot_discover();
        let design = Design::solarized().with_reduced_motion(true);
        s.open_category(0);
        assert_eq!(s.phase(), Some("category"));

        assert_eq!(
            s.key(
                KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE),
                &design
            ),
            Outcome::Consumed
        );
        assert_eq!(s.phase(), Some("search"));
        assert!(s.is_search_focused());

        assert_eq!(
            s.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &design),
            Outcome::Consumed
        );
        assert_eq!(s.phase(), Some("category"));
        assert!(!s.is_search_focused());

        // Switching tabs while search is focused leaves search cleanly.
        s.enter_search();
        assert_eq!(s.phase(), Some("search"));
        s.switch_tab(Tab::Updates);
        assert_eq!(s.phase(), Some("updates"));
        assert!(!s.is_search_focused());
    }

    #[test]
    fn simulating_phase_renders_spinner_ticks_and_cancels_on_esc() {
        let mut s = SoftwareScreen::for_snapshot_discover();
        let design = Design::solarized();
        let seq = s.next_sim_seq();
        s.set_phase(Phase::Simulating {
            seq,
            title: "Checking install plan for kdenlive".to_string(),
            detail: "Running apt-get -s --no-install-recommends & safety guard…".to_string(),
            return_to: Box::new(Phase::Tab(Tab::Discover)),
            started_at: Instant::now(),
        });
        s.sync_chrome();

        assert_eq!(s.phase(), Some("simulating"));
        assert_eq!(s.needs_tick(), Some(Duration::from_millis(80)));

        let mut buf = Buffer::empty(Rect::new(0, 0, 80, 20));
        let mut ctx = BodyCtx {
            area: Rect::new(0, 0, 80, 20),
            buf: &mut buf,
            design: &design,
        };
        s.draw(&mut ctx);
        let text: String = (0..20)
            .flat_map(|y| (0..80).map(move |x| (x, y)))
            .map(|(x, y)| buf[(x, y)].symbol())
            .collect();
        assert!(text.contains("Checking safety and dependencies"));
        assert!(text.contains("Checking install plan for kdenlive"));
        assert!(text.contains(BRAILLE_SPINNER[0]));

        assert_eq!(s.tick(), Outcome::Consumed);
        assert_eq!(s.spinner_tick, 1);

        assert_eq!(
            s.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &design),
            Outcome::Consumed
        );
        assert_eq!(s.phase(), Some("discover"));
        assert_eq!(s.needs_tick(), None);

        // Stale simulation result after cancel is ignored.
        s.finish_simulation(
            seq,
            SimOutcome::UpdateGuard {
                pkgs: vec!["openssl".to_string()],
                verdict: Ok(Verdict::Allow),
            },
        );
        assert_eq!(s.phase(), Some("discover"));
    }

    #[test]
    fn loading_updates_shows_spinner_and_clears_when_probe_finishes() {
        let mut s = SoftwareScreen::for_snapshot_discover();
        let (tx, rx) = mpsc::channel();
        s.bg_tx = tx.clone();
        s.bg_rx = Some(rx);
        s.updates.clear();
        s.loading_updates = true;
        s.switch_tab(Tab::Updates);

        assert_eq!(s.needs_tick(), Some(Duration::from_millis(80)));
        assert!(
            s.header()
                .and_then(|h| h.status.as_deref())
                .is_some_and(|st| st.contains("Checking for updates"))
        );

        tx.send(BgMsg::InitialUpdates(Vec::new())).unwrap();
        assert_eq!(s.tick(), Outcome::Consumed);
        assert!(!s.loading_updates);
        assert_eq!(s.needs_tick(), None);
        assert!(
            s.header()
                .and_then(|h| h.status.as_deref())
                .is_some_and(|st| st.contains("0 upgradable"))
        );
    }

    #[test]
    fn tab_and_backtab_cycle_full_loop_through_packages_tab() {
        let mut s = SoftwareScreen::for_snapshot_discover();
        let design = Design::solarized();
        let tab = KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE);
        let backtab = KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT);
        let shift_tab = KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT);
        let ctrl_tab = KeyEvent::new(KeyCode::Tab, KeyModifiers::CONTROL);
        let ctrl_backtab = KeyEvent::new(KeyCode::BackTab, KeyModifiers::CONTROL);

        assert_eq!(s.phase(), Some("discover"));
        for expected in ["installed", "updates", "cleanup", "packages", "discover"] {
            assert_eq!(s.key(tab, &design), Outcome::Consumed);
            assert_eq!(s.phase(), Some(expected));
        }

        // Reverse wraparound from Discover -> Packages -> Cleanup -> ... -> Discover
        for expected in ["packages", "cleanup", "updates", "installed", "discover"] {
            assert_eq!(s.key(backtab, &design), Outcome::Consumed);
            assert_eq!(s.phase(), Some(expected));
        }

        // Shift+Tab encoded as Tab+SHIFT also cycles backward cleanly.
        assert_eq!(s.key(shift_tab, &design), Outcome::Consumed);
        assert_eq!(s.phase(), Some("packages"));

        // Ctrl+Tab wraps Packages -> Discover; Ctrl+BackTab wraps back to Packages.
        assert_eq!(s.key(ctrl_tab, &design), Outcome::Consumed);
        assert_eq!(s.phase(), Some("discover"));
        assert_eq!(s.key(ctrl_backtab, &design), Outcome::Consumed);
        assert_eq!(s.phase(), Some("packages"));
    }

    #[test]
    fn preview_wraps_full_descriptions_without_ellipsis_when_space_allows() {
        let mut s = SoftwareScreen::for_snapshot_discover();
        let design = Design::solarized();
        let mut buf = Buffer::empty(Rect::new(0, 0, 152, 41));
        let mut ctx = BodyCtx {
            area: Rect::new(0, 0, 152, 41),
            buf: &mut buf,
            design: &design,
        };
        s.draw(&mut ctx);
        // Extract right-half preview text (x >= 80).
        let preview: String = (0..41)
            .flat_map(|y| (80..152).map(move |x| (x, y)))
            .map(|(x, y)| buf[(x, y)].symbol())
            .collect();
        // Kdenlive, Shotcut, Pitivi & FFmpeg descriptions must wrap across lines instead of `…`.
        assert!(preview.contains("timeline and"), "{preview}");
        assert!(preview.contains("effects."), "{preview}");
        assert!(preview.contains("good on 4 GB"), "{preview}");
        assert!(preview.contains("RAM."), "{preview}");
        assert!(preview.contains("audio &"), "{preview}");
        assert!(preview.contains("video."), "{preview}");
        assert!(!preview.contains("effe\u{2026}"), "{preview}");
    }

    #[test]
    fn row_indices_100_and_112_do_not_collide_with_chrome_controls() {
        let mut s = SoftwareScreen::for_snapshot_discover();
        s.switch_tab(Tab::Installed);
        assert!(matches!(s.phase, Phase::Tab(Tab::Installed)));
        // Previously 100 switched to Discover and 112 triggered UpdatePackages.
        let _ = s.click(Some(100));
        assert!(!matches!(s.phase, Phase::Tab(Tab::Discover)));
        s.switch_tab(Tab::Installed);
        let _ = s.click(Some(112));
        assert!(!matches!(
            s.phase,
            Phase::Simulating { .. } | Phase::Confirm(_)
        ));
    }
}
