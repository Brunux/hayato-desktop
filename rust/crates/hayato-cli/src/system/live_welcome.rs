//! Showoff, hacky, tactile Live Welcome cockpit (`hayato menu welcome --live`).
//!
//! Launched automatically by `hayato-welcome` when booting from live SD/USB
//! media (no `/etc/hayato/installation`). Continues the visual arc from the
//! Plymouth boot splash and `hayato-greeter`:
//!
//! - `5×8` half-block `Hayato_` wordmark with cyber-decode intro (`0 1 # / = +`)
//!   and blinking orange `_` cursor
//! - Quadrant-block Golden Eagle coalescing beside it via `tachyonfx`
//! - Instant 17-theme live morph (`t` / `T` / `F21`) with a `180ms` horizontal
//!   palette sweep
//! - Zero-alloc live Cyber-HUD (`[u8; 16]` CPU sparkline, RAM gauge, board,
//!   kernel, `Qwen3.5-0.8B` status, internal storage detection)
//! - 5-item Mission Dock (`[Enter]` Install Hayato, `[c]` Local AI Quake
//!   Console, `[g]` Games Shelf, `[s]` Setup Live Session, `[h]` Help & Manual)
//!   plus `[x]` / clicking the Golden Eagle to replay the cyber-decode pulse

use std::cell::RefCell;
use std::fs;
use std::time::{Duration, Instant};

use hayato_ui::app::{BodyCtx, Outcome, Screen};
use hayato_ui::design::{ColorRole, Design, TextStyle};
use hayato_ui::widgets::{
    ActionItem, ActionStrip, KeyHint, draw_badge, draw_card_with, draw_gauge_with, put, put_trunc,
};
use hayato_ui::{Glyph, Header};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use tachyonfx::{Effect, EffectTimer, Interpolation, Motion as Sweep, fx};

use crate::system::DUAL_PANE_MIN_WIDTH;
use crate::theme::{apply_theme, paths as theme_paths};

/// 5x8 pixel-art bitmaps matching Plymouth and `hayato-greeter` (`H a y a t o`).
const PIXEL_LETTERS: [[u8; 8]; 6] = [
    [
        0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001, 0b00000,
    ],
    [
        0b00000, 0b00000, 0b01110, 0b00001, 0b01111, 0b10001, 0b01111, 0b00000,
    ],
    [
        0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b01111, 0b00001, 0b01110,
    ],
    [
        0b00000, 0b00000, 0b01110, 0b00001, 0b01111, 0b10001, 0b01111, 0b00000,
    ],
    [
        0b00000, 0b00100, 0b11111, 0b00100, 0b00100, 0b00100, 0b00011, 0b00000,
    ],
    [
        0b00000, 0b00000, 0b01110, 0b10001, 0b10001, 0b10001, 0b01110, 0b00000,
    ],
];

/// 5x8 decode/glitch glyphs (`0 1 # / = +`).
const PIXEL_GLITCHES: [[u8; 8]; 6] = [
    [
        0b00000, 0b01110, 0b10011, 0b10101, 0b11001, 0b01110, 0b00000, 0b00000,
    ],
    [
        0b00000, 0b00100, 0b01100, 0b00100, 0b00100, 0b01110, 0b00000, 0b00000,
    ],
    [
        0b00000, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b00000, 0b00000,
    ],
    [
        0b00000, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b00000, 0b00000,
    ],
    [
        0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000,
    ],
    [
        0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000, 0b00000,
    ],
];

/// 16x8 quadrant-block Golden Eagle crest for wide layouts (`>= 84` cols).
const EAGLE_WIDE: [&str; 8] = [
    "     ▗▟██▙▖     ",
    "  ▗▟███▛▀▀███▙▖ ",
    " ▟██▛▀      ▀██▙",
    "▜██▙▄  ▟██▙  ▄██▛",
    " ▀███▙██████▟██▀",
    "   ▀▀████████▀▀ ",
    "     ▟█▛▜█▙     ",
    "    ▝▀   ▀▘     ",
];

/// Compact 6x2 Golden Eagle crest for `80×24` layouts.
const EAGLE_COMPACT: [&str; 2] = [" ▝▜█▛▘", " ▗▄█▄▖"];

const SPARK_CHARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveAction {
    Install,
    AiConsole,
    Games,
    SetupLive,
    HelpManual,
    Desktop,
}

#[derive(Clone, Copy)]
struct DockEntry {
    action: LiveAction,
    glyph: Glyph,
    label: &'static str,
    detail: &'static str,
    hotkey: &'static str,
}

const DOCK_ENTRIES: [DockEntry; 5] = [
    DockEntry {
        action: LiveAction::Install,
        glyph: Glyph::Disk,
        label: "Install Hayato to internal storage",
        detail: "Guided install to eMMC/NVMe (sets account, locale & boot)",
        hotkey: "[Enter]",
    },
    DockEntry {
        action: LiveAction::AiConsole,
        glyph: Glyph::Terminal,
        label: "Try local AI console (Qwen3.5-0.8B)",
        detail: "Drop into the offline Quake agent terminal with voice dictation",
        hotkey: "[c]",
    },
    DockEntry {
        action: LiveAction::Games,
        glyph: Glyph::Play,
        label: "Play built-in games shelf",
        detail: "HTML5 & retro arcade shelf — prove \"light. fast. fun.\" now",
        hotkey: "[g]",
    },
    DockEntry {
        action: LiveAction::SetupLive,
        glyph: Glyph::Gear,
        label: "Configure this live session",
        detail: "Running off SD/USB? Set password, Wi-Fi, theme & firewall",
        hotkey: "[s]",
    },
    DockEntry {
        action: LiveAction::HelpManual,
        glyph: Glyph::Book,
        label: "Quick tour, keys & manual",
        detail: "Browse all 12 manual chapters, studios & live keybindings",
        hotkey: "[h]",
    },
];

/// Hit target IDs returned by [`Screen::hit`] and consumed by [`Screen::click`].
const HIT_DOCK_BASE: usize = 0; // 0..5
const HIT_EAGLE: usize = 100;
const HIT_THEME_PILL: usize = 101;
const HIT_STRIP_BASE: usize = 200; // 200..206

/// Mutually exclusive lifecycle state for `LiveWelcomeScreen` (inv. 12).
pub enum LiveWelcomePhase {
    /// 0..600ms cyber-decode + Golden Eagle coalesce + dock sweep.
    Intro {
        started: Instant,
        last_tick: Instant,
        eagle_fx: Effect,
        dock_fx: Effect,
    },
    /// Steady-state interactive cockpit (500ms cursor/sparkline tick, or None if reduced_motion).
    Ready,
    /// 180ms horizontal palette sweep after pressing `t` / `T` to live-cycle themes.
    ThemeSweep {
        started: Instant,
        last_tick: Instant,
        sweep_fx: Effect,
    },
    /// Terminal state: hand off to the chosen target on exit.
    Launching(LiveAction),
}

#[derive(Clone, Debug)]
struct LiveFacts {
    board: String,
    kernel: String,
    mem_ratio: f64,
    ram_text: String,
    target_text: String,
    ai_ready: bool,
    version: String,
}

impl LiveFacts {
    fn probe() -> Self {
        let board = read_board_name();
        let kernel = fs::read_to_string("/proc/sys/kernel/osrelease")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "linux-arm64".to_string());
        let (used, total) = read_mem_gib();
        let ratio = if total > 0.0 {
            (used / total).clamp(0.0, 1.0) as f64
        } else {
            0.0
        };
        let ram_text = format!("{used:.1} / {total:.1} GiB + zram");
        let target_text = probe_internal_storage();
        let ai_ready = crate::ask::local_model_path().is_some_and(|p| p.is_file());
        let version = crate::version::VERSION_FILE.trim().to_string();
        Self {
            board,
            kernel,
            mem_ratio: ratio,
            ram_text,
            target_text,
            ai_ready,
            version,
        }
    }

    fn for_snapshot() -> Self {
        Self {
            board: "Google Hayato (google-asurada)".to_string(),
            kernel: "7.2.7-mt81".to_string(),
            mem_ratio: 0.16,
            ram_text: "0.6 / 3.8 GiB + zram".to_string(),
            target_text: "/dev/mmcblk0 (58.2 GiB eMMC)".to_string(),
            ai_ready: true,
            version: "0.8.0".to_string(),
        }
    }
}

#[derive(Default, Clone, Copy)]
struct CpuSample {
    idle: u64,
    total: u64,
}

#[derive(Default)]
struct HitMap {
    dock_rows: Vec<(Rect, usize)>,
    eagle_rect: Option<Rect>,
    theme_pill: Option<Rect>,
    strip_rect: Option<Rect>,
    compact_strip: bool,
}

pub struct LiveWelcomeScreen {
    phase: LiveWelcomePhase,
    selected: usize,
    facts: LiveFacts,
    reduced_motion: bool,
    tick: u32,
    seed: u64,
    cpu_ring: [u8; 16],
    cpu_pct: u8,
    prev_cpu: Option<CpuSample>,
    spark_buf: String,
    themes: Vec<(&'static str, String)>,
    theme_idx: usize,
    theme_pill: String,
    status_line: Option<String>,
    live_design: Option<Design>,
    apply_live_theme_to_session: bool,
    header: Header,
    keybar: Vec<KeyHint>,
    wide_strip: ActionStrip,
    compact_strip: ActionStrip,
    hits: RefCell<HitMap>,
}

impl LiveWelcomeScreen {
    pub fn new(design: &Design) -> Self {
        let reduced_motion = design.reduced_motion();
        let facts = LiveFacts::probe();
        let themes = builtin_theme_list();
        let active_slug = crate::system::appearance::theme_name();
        let theme_idx = themes
            .iter()
            .position(|(slug, name)| {
                slug.eq_ignore_ascii_case(&active_slug) || name.eq_ignore_ascii_case(&active_slug)
            })
            .unwrap_or(0);
        let theme_pill = format_theme_pill(&themes, theme_idx);
        let prev_cpu = read_cpu_sample();
        let seed = 0x4841_5941_544f_0001u64 ^ (std::process::id() as u64);

        let phase = if reduced_motion {
            LiveWelcomePhase::Ready
        } else {
            let now = Instant::now();
            LiveWelcomePhase::Intro {
                started: now,
                last_tick: now,
                eagle_fx: fx::coalesce(EffectTimer::from_ms(360, Interpolation::QuadOut)),
                dock_fx: fx::sweep_in(
                    Sweep::LeftToRight,
                    8,
                    0,
                    design.color(ColorRole::Bg),
                    EffectTimer::from_ms(260, Interpolation::QuadOut),
                ),
            }
        };

        let header = Header::new("Hayato")
            .subtitle("Welcome")
            .status(format!("LIVE · v{}", facts.version));

        let mut s = Self {
            phase,
            selected: 0,
            facts,
            reduced_motion,
            tick: if reduced_motion { 24 } else { 0 },
            seed,
            cpu_ring: [1, 2, 1, 2, 3, 2, 1, 2, 1, 2, 2, 3, 2, 1, 2, 1],
            cpu_pct: 12,
            prev_cpu,
            spark_buf: String::with_capacity(16 * 3),
            themes,
            theme_idx,
            theme_pill,
            status_line: None,
            live_design: None,
            apply_live_theme_to_session: true,
            header,
            keybar: Self::default_keybar(),
            wide_strip: Self::build_wide_strip(),
            compact_strip: Self::build_compact_strip(),
            hits: RefCell::new(HitMap::default()),
        };
        s.rebuild_spark_buf();
        s
    }

    /// Deterministic constructor for golden snapshots and unit tests.
    pub fn for_snapshot() -> Self {
        let themes = builtin_theme_list();
        let theme_idx = 0;
        let theme_pill = format_theme_pill(&themes, theme_idx);
        let facts = LiveFacts::for_snapshot();
        let header = Header::new("Hayato")
            .subtitle("Welcome")
            .status(format!("LIVE · v{}", facts.version));
        let mut s = Self {
            phase: LiveWelcomePhase::Ready,
            selected: 0,
            facts,
            reduced_motion: true,
            tick: 24,
            seed: 0x4841_5941_544f_0001,
            cpu_ring: [1, 2, 3, 2, 5, 4, 3, 2, 1, 2, 3, 4, 2, 1, 2, 3],
            cpu_pct: 14,
            prev_cpu: None,
            spark_buf: String::with_capacity(16 * 3),
            themes,
            theme_idx,
            theme_pill,
            status_line: None,
            live_design: None,
            apply_live_theme_to_session: false,
            header,
            keybar: Self::default_keybar(),
            wide_strip: Self::build_wide_strip(),
            compact_strip: Self::build_compact_strip(),
            hits: RefCell::new(HitMap::default()),
        };
        s.rebuild_spark_buf();
        s
    }

    fn default_keybar() -> Vec<KeyHint> {
        vec![
            KeyHint::new("↑↓", "select"),
            KeyHint::new("Enter", "open"),
            KeyHint::new("t", "theme"),
            KeyHint::new("c", "AI"),
            KeyHint::new("g", "games"),
            KeyHint::new("x", "glitch"),
            KeyHint::new("?", "keys"),
            KeyHint::new("Esc", "desktop"),
        ]
    }

    fn build_wide_strip() -> ActionStrip {
        ActionStrip::new(vec![
            ActionItem::new("install", "Enter", "Install Hayato"),
            ActionItem::new("theme", "t", "Next theme"),
            ActionItem::new("ai", "c", "AI console"),
            ActionItem::new("games", "g", "Games"),
            ActionItem::new("setup", "s", "Setup live"),
            ActionItem::new("desk", "Esc", "Desktop"),
        ])
    }

    fn build_compact_strip() -> ActionStrip {
        ActionStrip::new(vec![
            ActionItem::new("install", "", "Install"),
            ActionItem::new("theme", "t", "Theme"),
            ActionItem::new("ai", "c", "AI"),
            ActionItem::new("games", "g", "Games"),
            ActionItem::new("desk", "Esc", "Desk"),
        ])
    }

    pub fn chosen_action(&self) -> Option<LiveAction> {
        match self.phase {
            LiveWelcomePhase::Launching(a) => Some(a),
            _ => None,
        }
    }

    pub fn selected_index(&self) -> usize {
        self.selected
    }

    pub fn active_theme_slug(&self) -> &'static str {
        self.themes
            .get(self.theme_idx)
            .map(|(slug, _)| *slug)
            .unwrap_or("tokyo-night")
    }

    fn rebuild_spark_buf(&mut self) {
        self.spark_buf.clear();
        for &v in &self.cpu_ring {
            self.spark_buf.push(SPARK_CHARS[(v as usize).min(7)]);
        }
    }

    fn sample_telemetry(&mut self) {
        if let Some(cur) = read_cpu_sample() {
            if let Some(prev) = self.prev_cpu {
                let d_total = cur.total.saturating_sub(prev.total);
                let d_idle = cur.idle.saturating_sub(prev.idle);
                if d_total > 0 {
                    let busy = d_total.saturating_sub(d_idle);
                    let pct = ((busy * 100) / d_total).min(100) as u8;
                    self.cpu_pct = pct;
                    self.cpu_ring.rotate_left(1);
                    self.cpu_ring[15] = ((pct as usize * 7) / 100).min(7) as u8;
                    self.rebuild_spark_buf();
                }
            }
            self.prev_cpu = Some(cur);
        }
        let (used, total) = read_mem_gib();
        if total > 0.0 {
            self.facts.mem_ratio = (used / total).clamp(0.0, 1.0) as f64;
            self.facts.ram_text = format!("{used:.1} / {total:.1} GiB + zram");
        }
    }

    fn cycle_theme(&mut self, delta: isize) {
        if self.themes.is_empty() {
            return;
        }
        let len = self.themes.len() as isize;
        let next = (self.theme_idx as isize + delta).rem_euclid(len) as usize;
        self.theme_idx = next;
        self.theme_pill = format_theme_pill(&self.themes, self.theme_idx);
        let (slug, name) = (
            self.themes[self.theme_idx].0,
            self.themes[self.theme_idx].1.clone(),
        );

        if self.apply_live_theme_to_session {
            let p = theme_paths();
            let _ = apply_theme(&p, slug, true, false);
            self.live_design = Some(Design::for_session(None));
        }
        self.status_line = Some(format!("Theme morphed → {name} ({}/{})", next + 1, len));

        if !self.reduced_motion {
            let bg = self
                .live_design
                .as_ref()
                .map(|d| d.color(ColorRole::Bg))
                .unwrap_or(ratatui::style::Color::Black);
            let now = Instant::now();
            self.phase = LiveWelcomePhase::ThemeSweep {
                started: now,
                last_tick: now,
                sweep_fx: fx::sweep_in(
                    Sweep::LeftToRight,
                    8,
                    0,
                    bg,
                    EffectTimer::from_ms(180, Interpolation::QuadOut),
                ),
            };
        }
    }

    fn trigger_glitch(&mut self) {
        if self.reduced_motion {
            self.status_line = Some("Cyber-decode pulse skipped (reduced motion)".to_string());
            return;
        }
        let bg = self
            .live_design
            .as_ref()
            .map(|d| d.color(ColorRole::Bg))
            .unwrap_or(ratatui::style::Color::Black);
        let now = Instant::now();
        self.tick = 0;
        self.seed = mix64(self.seed ^ 0x517c_c1b7_2722_0a95);
        self.status_line = Some("Cyber-decode cascade re-fired!".to_string());
        self.phase = LiveWelcomePhase::Intro {
            started: now,
            last_tick: now,
            eagle_fx: fx::coalesce(EffectTimer::from_ms(360, Interpolation::QuadOut)),
            dock_fx: fx::sweep_in(
                Sweep::LeftToRight,
                8,
                0,
                bg,
                EffectTimer::from_ms(260, Interpolation::QuadOut),
            ),
        };
    }

    fn launch(&mut self, action: LiveAction) -> Outcome {
        self.phase = LiveWelcomePhase::Launching(action);
        Outcome::Done(hayato_ui::app::exit::OK)
    }

    fn handle_strip_idx(&mut self, idx: usize, compact: bool) -> Outcome {
        let action = if compact {
            match idx {
                0 => Some(LiveAction::Install),
                1 => {
                    self.cycle_theme(1);
                    return Outcome::Consumed;
                }
                2 => Some(LiveAction::AiConsole),
                3 => Some(LiveAction::Games),
                4 => Some(LiveAction::Desktop),
                _ => None,
            }
        } else {
            match idx {
                0 => Some(LiveAction::Install),
                1 => {
                    self.cycle_theme(1);
                    return Outcome::Consumed;
                }
                2 => Some(LiveAction::AiConsole),
                3 => Some(LiveAction::Games),
                4 => Some(LiveAction::SetupLive),
                5 => Some(LiveAction::Desktop),
                _ => None,
            }
        };
        if let Some(a) = action {
            self.launch(a)
        } else {
            Outcome::Continue
        }
    }
}

impl Screen for LiveWelcomeScreen {
    fn header(&self) -> Option<&Header> {
        Some(&self.header)
    }

    fn keybar(&self) -> Option<&[KeyHint]> {
        Some(&self.keybar)
    }

    fn design(&self) -> Option<Design> {
        self.live_design.clone()
    }

    fn phase(&self) -> Option<&'static str> {
        Some(match self.phase {
            LiveWelcomePhase::Intro { .. } => "intro",
            LiveWelcomePhase::Ready => "ready",
            LiveWelcomePhase::ThemeSweep { .. } => "theme-sweep",
            LiveWelcomePhase::Launching(_) => "launching",
        })
    }

    fn help_session_keys(&self) -> &[(&'static str, &'static str)] {
        &[
            ("Alt+Space", "Root menu (search everything)"),
            ("Alt+`", "Drop-down local AI console"),
            ("Alt+Return", "Terminal (foot)"),
            ("Alt+/", "Live searchable keybindings"),
        ]
    }

    fn needs_tick(&self) -> Option<Duration> {
        if self.reduced_motion {
            return None;
        }
        match self.phase {
            LiveWelcomePhase::Intro { .. } | LiveWelcomePhase::ThemeSweep { .. } => {
                Some(Duration::from_millis(60))
            }
            LiveWelcomePhase::Ready => Some(Duration::from_millis(500)),
            LiveWelcomePhase::Launching(_) => None,
        }
    }

    fn tick(&mut self) -> Outcome {
        if self.reduced_motion {
            return Outcome::Continue;
        }
        self.tick = self.tick.wrapping_add(1);
        match &self.phase {
            LiveWelcomePhase::Intro { started, .. } => {
                if started.elapsed() >= Duration::from_millis(620) {
                    self.phase = LiveWelcomePhase::Ready;
                }
            }
            LiveWelcomePhase::ThemeSweep { started, .. } => {
                if started.elapsed() >= Duration::from_millis(200) {
                    self.phase = LiveWelcomePhase::Ready;
                }
            }
            LiveWelcomePhase::Ready => {
                self.sample_telemetry();
            }
            LiveWelcomePhase::Launching(_) => {}
        }
        Outcome::Consumed
    }

    fn key(&mut self, key: KeyEvent, _design: &Design) -> Outcome {
        if key.kind != KeyEventKind::Press || key.modifiers.contains(KeyModifiers::ALT) {
            return Outcome::Continue;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => self.launch(LiveAction::Desktop),
            KeyCode::Char('c') if ctrl => self.launch(LiveAction::Desktop),
            KeyCode::Up | KeyCode::Char('k') => {
                self.selected = if self.selected == 0 {
                    DOCK_ENTRIES.len() - 1
                } else {
                    self.selected - 1
                };
                Outcome::Consumed
            }
            KeyCode::Down | KeyCode::Char('j') | KeyCode::F(23) => {
                self.selected = (self.selected + 1) % DOCK_ENTRIES.len();
                Outcome::Consumed
            }
            KeyCode::Char('p') if ctrl => {
                self.selected = if self.selected == 0 {
                    DOCK_ENTRIES.len() - 1
                } else {
                    self.selected - 1
                };
                Outcome::Consumed
            }
            KeyCode::Char('n') if ctrl => {
                self.selected = (self.selected + 1) % DOCK_ENTRIES.len();
                Outcome::Consumed
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                let action = DOCK_ENTRIES[self.selected].action;
                self.launch(action)
            }
            KeyCode::Char('t') | KeyCode::F(21) if !ctrl => {
                self.cycle_theme(1);
                Outcome::Consumed
            }
            KeyCode::Char('T') if !ctrl => {
                self.cycle_theme(-1);
                Outcome::Consumed
            }
            KeyCode::Char('c') if !ctrl => self.launch(LiveAction::AiConsole),
            KeyCode::Char('g') if !ctrl => self.launch(LiveAction::Games),
            KeyCode::Char('s') if !ctrl => self.launch(LiveAction::SetupLive),
            KeyCode::Char('h') if !ctrl => self.launch(LiveAction::HelpManual),
            KeyCode::Char('x') if !ctrl => {
                self.trigger_glitch();
                Outcome::Consumed
            }
            _ => Outcome::Continue,
        }
    }

    fn hit(&self, _area: Rect, x: u16, y: u16, _design: &Design) -> Option<usize> {
        let hits = self.hits.borrow();
        if let Some(sr) = hits.strip_rect {
            let strip = if hits.compact_strip {
                &self.compact_strip
            } else {
                &self.wide_strip
            };
            if let Some(idx) = strip.hit_index(sr, x, y) {
                return Some(HIT_STRIP_BASE + idx);
            }
        }
        if hits.theme_pill.is_some_and(|r| contains(r, x, y)) {
            return Some(HIT_THEME_PILL);
        }
        if hits.eagle_rect.is_some_and(|r| contains(r, x, y)) {
            return Some(HIT_EAGLE);
        }
        hits.dock_rows
            .iter()
            .find(|(r, _)| contains(*r, x, y))
            .map(|(_, idx)| HIT_DOCK_BASE + *idx)
    }

    fn click(&mut self, row: Option<usize>) -> Outcome {
        let Some(id) = row else {
            return Outcome::Continue;
        };
        if id == HIT_THEME_PILL {
            self.cycle_theme(1);
            return Outcome::Consumed;
        }
        if id == HIT_EAGLE {
            self.trigger_glitch();
            return Outcome::Consumed;
        }
        if id >= HIT_STRIP_BASE {
            let compact = self.hits.borrow().compact_strip;
            return self.handle_strip_idx(id - HIT_STRIP_BASE, compact);
        }
        if id < DOCK_ENTRIES.len() {
            self.selected = id;
            let action = DOCK_ENTRIES[id].action;
            return self.launch(action);
        }
        Outcome::Continue
    }

    fn draw(&mut self, ctx: &mut BodyCtx) {
        let design = ctx.design;
        let area = ctx.area;
        if area.width < 20 || area.height < 10 {
            return;
        }

        let wide = area.width >= DUAL_PANE_MIN_WIDTH && area.height >= 26;
        let outer_title = if wide {
            "Welcome to Hayato"
        } else {
            "> Hayato _  :: light. fast. fun. ::"
        };
        let inner = draw_card_with(
            ctx.buf,
            area,
            design,
            Some(outer_title),
            ColorRole::Accent,
            design.style(TextStyle::Title),
        );

        let pill_w = (self.theme_pill.chars().count() as u16).saturating_add(2);
        let pill_rect = if area.width > pill_w + 22 {
            let px = area.x + area.width.saturating_sub(pill_w + 2);
            draw_badge(
                ctx.buf,
                px,
                area.y,
                design,
                &self.theme_pill,
                ColorRole::AccentAlt,
            );
            Some(Rect::new(px, area.y, pill_w, 1))
        } else {
            None
        };

        let mut dock_hits = Vec::new();
        let (eagle_rect, dock_fx_area) = if wide {
            self.draw_wide(ctx.buf, inner, design, &mut dock_hits)
        } else {
            let er = self.draw_compact(ctx.buf, inner, design, &mut dock_hits);
            (er, inner)
        };

        let strip_rect = if inner.height >= 4 {
            let sr = Rect::new(
                inner.x + 1,
                inner.y + inner.height.saturating_sub(1),
                inner.width.saturating_sub(2),
                1,
            );
            if wide {
                self.wide_strip.render(sr, ctx.buf, design);
            } else {
                self.compact_strip.render(sr, ctx.buf, design);
            }
            Some(sr)
        } else {
            None
        };

        match &mut self.phase {
            LiveWelcomePhase::Intro {
                last_tick,
                eagle_fx,
                dock_fx,
                ..
            } => {
                let dt = last_tick.elapsed();
                *last_tick = Instant::now();
                let fx_dt = tachyonfx::Duration::from_millis(dt.as_millis().min(100) as u32);
                eagle_fx.process(fx_dt, ctx.buf, eagle_rect);
                dock_fx.process(fx_dt, ctx.buf, dock_fx_area);
            }
            LiveWelcomePhase::ThemeSweep {
                last_tick,
                sweep_fx,
                ..
            } => {
                let dt = last_tick.elapsed();
                *last_tick = Instant::now();
                let fx_dt = tachyonfx::Duration::from_millis(dt.as_millis().min(100) as u32);
                sweep_fx.process(fx_dt, ctx.buf, inner);
            }
            LiveWelcomePhase::Ready | LiveWelcomePhase::Launching(_) => {}
        }

        let mut hits = self.hits.borrow_mut();
        hits.dock_rows = dock_hits;
        hits.eagle_rect = Some(eagle_rect);
        hits.theme_pill = pill_rect;
        hits.strip_rect = strip_rect;
        hits.compact_strip = !wide;
    }
}

impl LiveWelcomeScreen {
    fn draw_wide(
        &self,
        buf: &mut Buffer,
        inner: Rect,
        design: &Design,
        dock_hits: &mut Vec<(Rect, usize)>,
    ) -> (Rect, Rect) {
        let accent = Style::default().fg(design.color(ColorRole::Accent));
        let accent_alt = Style::default().fg(design.color(ColorRole::AccentAlt));
        let text = Style::default().fg(design.color(ColorRole::Text));
        let muted = Style::default().fg(design.color(ColorRole::Muted));
        let ok = Style::default()
            .fg(design.color(ColorRole::Ok))
            .add_modifier(Modifier::BOLD);

        let hero_y = inner.y + 1;
        let hero_w: u16 = 18 + 3 + 46;
        let hero_x = inner.x + inner.width.saturating_sub(hero_w) / 2;
        let eagle_rect = Rect::new(hero_x, hero_y, 17, 8);
        for (i, line) in EAGLE_WIDE.iter().enumerate() {
            let y = hero_y + i as u16;
            if y >= inner.y + inner.height {
                break;
            }
            let st = if i <= 2 { accent_alt } else { accent };
            put(buf, hero_x, y, line, 18, st);
        }

        let word_x = hero_x + 21;
        self.draw_pixel_wordmark(buf, word_x, hero_y, design);
        put(
            buf,
            word_x + 4,
            hero_y + 4,
            ":: light. fast. fun. ::",
            44,
            accent_alt.add_modifier(Modifier::BOLD),
        );
        put(
            buf,
            word_x,
            hero_y + 5,
            "Keyboard-first · Zero bloat · Local AI · Yours",
            48,
            muted,
        );

        let boot_y = hero_y + 6;
        if boot_y + 2 < inner.y + inner.height {
            put(buf, word_x, boot_y, "[ OK ]", 6, ok);
            put_trunc(
                buf,
                word_x + 7,
                boot_y,
                "SwayFX compositor & statusline online",
                46,
                text,
            );
            put(buf, word_x, boot_y + 1, "[ OK ]", 6, ok);
            let target_line = format!("Internal storage: {}", self.facts.target_text);
            put_trunc(buf, word_x + 7, boot_y + 1, &target_line, 46, text);
            put(buf, word_x, boot_y + 2, "[ OK ]", 6, ok);
            let ai_line = if self.facts.ai_ready {
                "Local AI (Qwen3.5-0.8B) ready · Games armed"
            } else {
                "Local AI ready to fetch · Games shelf armed"
            };
            put_trunc(buf, word_x + 7, boot_y + 2, ai_line, 46, text);
        }

        let cards_y = (hero_y + 10).min(inner.y + inner.height.saturating_sub(4));
        let cards_h = (inner.y + inner.height.saturating_sub(2)).saturating_sub(cards_y);
        let dock_area = Rect::new(inner.x + 1, cards_y, inner.width.saturating_sub(2), cards_h);
        if cards_h >= 10 && dock_area.width >= 60 {
            let left_w = (dock_area.width * 54) / 100;
            let gap = 2;
            let right_w = dock_area.width.saturating_sub(left_w + gap);
            let left_rect = Rect::new(dock_area.x, dock_area.y, left_w, cards_h);
            let right_rect = Rect::new(dock_area.x + left_w + gap, dock_area.y, right_w, cards_h);

            let left_in = draw_card_with(
                buf,
                left_rect,
                design,
                Some("Mission dock"),
                ColorRole::Accent,
                design.style(TextStyle::Title),
            );
            let mut ry = left_in.y + 1;
            for (idx, entry) in DOCK_ENTRIES.iter().enumerate() {
                if ry + 1 >= left_in.y + left_in.height {
                    break;
                }
                let selected = idx == self.selected;
                let row_h = if left_in.height >= 16 { 3 } else { 2 };
                let row_rect = Rect::new(left_in.x, ry, left_in.width, row_h.min(2));
                if selected {
                    let sel_bg = Style::default().bg(design.color(ColorRole::Selection));
                    for dy in 0..row_rect.height {
                        for dx in 0..row_rect.width {
                            if let Some(cell) = buf.cell_mut((row_rect.x + dx, row_rect.y + dy)) {
                                cell.set_style(sel_bg);
                            }
                        }
                    }
                    put(
                        buf,
                        row_rect.x + 1,
                        row_rect.y,
                        "▍",
                        1,
                        Style::default()
                            .fg(design.color(ColorRole::Accent))
                            .bg(design.color(ColorRole::Selection)),
                    );
                }
                let lbl_style = if selected {
                    Style::default()
                        .fg(design.color(ColorRole::SelectionText))
                        .bg(design.color(ColorRole::Selection))
                        .add_modifier(Modifier::BOLD)
                } else {
                    text
                };
                let det_style = if selected {
                    Style::default()
                        .fg(design.color(ColorRole::SelectionDim))
                        .bg(design.color(ColorRole::Selection))
                } else {
                    muted
                };
                put(
                    buf,
                    row_rect.x + 3,
                    row_rect.y,
                    entry.glyph.cell(),
                    2,
                    lbl_style,
                );
                put_trunc(
                    buf,
                    row_rect.x + 6,
                    row_rect.y,
                    entry.label,
                    row_rect.width.saturating_sub(15),
                    lbl_style,
                );
                let hk_x =
                    row_rect.x + row_rect.width.saturating_sub(entry.hotkey.len() as u16 + 2);
                put(buf, hk_x, row_rect.y, entry.hotkey, 8, det_style);
                if row_rect.height >= 2 {
                    put_trunc(
                        buf,
                        row_rect.x + 6,
                        row_rect.y + 1,
                        entry.detail,
                        row_rect.width.saturating_sub(8),
                        det_style,
                    );
                }
                dock_hits.push((row_rect, idx));
                ry += row_h;
            }

            let right_in = draw_card_with(
                buf,
                right_rect,
                design,
                Some("Live cyber-HUD"),
                ColorRole::SurfaceAlt,
                design.style(TextStyle::Title),
            );
            let mut hy = right_in.y + 1;
            let k_style = accent.add_modifier(Modifier::BOLD);
            let val_w = right_in.width.saturating_sub(11);
            let kv = [
                ("BOARD", self.facts.board.as_str()),
                ("KERNEL", self.facts.kernel.as_str()),
                ("THEME", self.theme_pill.as_str()),
                ("SESSION", "Live SD/USB · user brunux (Enter)"),
            ];
            for (k, v) in kv {
                if hy >= right_in.y + right_in.height {
                    break;
                }
                put(buf, right_in.x + 1, hy, k, 8, k_style);
                put_trunc(buf, right_in.x + 10, hy, v, val_w, text);
                hy += 1;
            }
            if hy + 1 < right_in.y + right_in.height {
                put(buf, right_in.x + 1, hy, "CPU", 8, k_style);
                put(buf, right_in.x + 10, hy, &self.spark_buf, 16, accent_alt);
                let pct_str = format!(" {:>2}%", self.cpu_pct);
                put(buf, right_in.x + 27, hy, &pct_str, 6, muted);
                hy += 1;

                put(buf, right_in.x + 1, hy, "MEMORY", 8, k_style);
                let gauge_w = right_in.width.saturating_sub(12).min(38);
                draw_gauge_with(
                    buf,
                    Rect::new(right_in.x + 10, hy, gauge_w, 1),
                    design,
                    self.facts.mem_ratio,
                    &self.facts.ram_text,
                    ColorRole::Accent,
                );
                hy += 2;
            }
            if hy + 4 < right_in.y + right_in.height {
                let rule_w = right_in.width.saturating_sub(2);
                let border_st = Style::default().fg(design.color(ColorRole::Border));
                for dx in 0..rule_w {
                    put(buf, right_in.x + 1 + dx, hy, "─", 1, border_st);
                }
                put(buf, right_in.x + 2, hy, " 4 magic keys ", 16, accent_alt);
                hy += 1;
                let magic = [
                    ("Alt+Space ", "Root menu (search everything)"),
                    ("Alt+`     ", "Drop-down AI console (Quake)"),
                    ("Alt+Return", "Terminal (foot) · Alt+Q close"),
                    ("Alt+/     ", "Searchable keys · Alt+I scan"),
                ];
                for (k, d) in magic {
                    if hy >= right_in.y + right_in.height {
                        break;
                    }
                    put(buf, right_in.x + 1, hy, k, 11, k_style);
                    put_trunc(
                        buf,
                        right_in.x + 12,
                        hy,
                        d,
                        right_in.width.saturating_sub(13),
                        muted,
                    );
                    hy += 1;
                }
            }
            if right_in.height >= 2 {
                let tip_y = right_in.y + right_in.height - 1;
                if let Some(status) = &self.status_line {
                    put_trunc(
                        buf,
                        right_in.x + 1,
                        tip_y,
                        status,
                        right_in.width.saturating_sub(2),
                        accent_alt,
                    );
                } else {
                    put_trunc(
                        buf,
                        right_in.x + 1,
                        tip_y,
                        "Tip: click the Golden Eagle or press [x] to replay decode.",
                        right_in.width.saturating_sub(2),
                        muted,
                    );
                }
            }
        }

        (eagle_rect, dock_area)
    }

    fn draw_compact(
        &self,
        buf: &mut Buffer,
        inner: Rect,
        design: &Design,
        dock_hits: &mut Vec<(Rect, usize)>,
    ) -> Rect {
        let accent = Style::default().fg(design.color(ColorRole::Accent));
        let accent_alt = Style::default().fg(design.color(ColorRole::AccentAlt));
        let text = Style::default().fg(design.color(ColorRole::Text));
        let muted = Style::default().fg(design.color(ColorRole::Muted));

        let eagle_rect = Rect::new(inner.x + 1, inner.y, 7, 2);
        put(buf, inner.x + 1, inner.y, EAGLE_COMPACT[0], 7, accent_alt);
        put(buf, inner.x + 1, inner.y + 1, EAGLE_COMPACT[1], 7, accent);

        let info_x = inner.x + 9;
        let info_w = inner.width.saturating_sub(10);
        let spark8: String = self.spark_buf.chars().take(8).collect();
        let top_line = format!(
            "{} · {} · CPU {} {}%",
            self.facts.board, self.facts.kernel, spark8, self.cpu_pct
        );
        put_trunc(buf, info_x, inner.y, &top_line, info_w, text);
        let sub_line = format!(
            "Live SD/USB (brunux · Enter) · RAM {} · {}",
            self.facts.ram_text, self.facts.target_text
        );
        put_trunc(buf, info_x, inner.y + 1, &sub_line, info_w, muted);

        let mut ry = inner.y + 3;
        for (idx, entry) in DOCK_ENTRIES.iter().enumerate() {
            if ry >= inner.y + inner.height.saturating_sub(3) {
                break;
            }
            let selected = idx == self.selected;
            let row_rect = Rect::new(inner.x + 1, ry, inner.width.saturating_sub(2), 1);
            if selected {
                let sel_bg = Style::default().bg(design.color(ColorRole::Selection));
                for dx in 0..row_rect.width {
                    if let Some(cell) = buf.cell_mut((row_rect.x + dx, row_rect.y)) {
                        cell.set_style(sel_bg);
                    }
                }
                put(
                    buf,
                    row_rect.x,
                    row_rect.y,
                    "▍",
                    1,
                    Style::default()
                        .fg(design.color(ColorRole::Accent))
                        .bg(design.color(ColorRole::Selection)),
                );
            }
            let lbl_style = if selected {
                Style::default()
                    .fg(design.color(ColorRole::SelectionText))
                    .bg(design.color(ColorRole::Selection))
                    .add_modifier(Modifier::BOLD)
            } else {
                text
            };
            let hk_style = if selected {
                Style::default()
                    .fg(design.color(ColorRole::SelectionDim))
                    .bg(design.color(ColorRole::Selection))
            } else {
                muted
            };
            put(
                buf,
                row_rect.x + 2,
                row_rect.y,
                entry.glyph.cell(),
                2,
                lbl_style,
            );
            put_trunc(
                buf,
                row_rect.x + 5,
                row_rect.y,
                entry.label,
                row_rect.width.saturating_sub(14),
                lbl_style,
            );
            let hk_x = row_rect.x + row_rect.width.saturating_sub(entry.hotkey.len() as u16 + 1);
            put(buf, hk_x, row_rect.y, entry.hotkey, 8, hk_style);
            dock_hits.push((row_rect, idx));
            ry += 1;
        }

        let footer_y = inner.y + inner.height.saturating_sub(2);
        if footer_y > ry {
            let line = self
                .status_line
                .as_deref()
                .unwrap_or("Keys: Alt+Space Menu · Alt+` AI · Alt+Return Term · Alt+/ Keys");
            put_trunc(
                buf,
                inner.x + 1,
                footer_y,
                line,
                inner.width.saturating_sub(2),
                if self.status_line.is_some() {
                    accent_alt
                } else {
                    muted
                },
            );
        }

        eagle_rect
    }

    fn draw_pixel_wordmark(&self, buf: &mut Buffer, x: u16, y: u16, design: &Design) {
        let locked_style = Style::default().fg(design.color(ColorRole::Text));
        let glitch_style = Style::default().fg(design.color(ColorRole::AccentAlt));
        let cursor_style = Style::default().fg(design.color(ColorRole::Warn));
        let cursor_dim = Style::default().fg(design.color(ColorRole::Border));

        let intro_ms = match &self.phase {
            LiveWelcomePhase::Intro { started, .. } => Some(started.elapsed().as_millis() as u64),
            _ => None,
        };

        for (i, bitmap) in PIXEL_LETTERS.iter().enumerate() {
            let lx = x + (i as u16) * 6;
            let is_glitch = if self.reduced_motion {
                false
            } else if let Some(ms) = intro_ms {
                ms < ((i as u64 + 1) * 60)
            } else {
                let cycle = self.tick % 7;
                let bucket = (self.tick / 7) as u64;
                let h = mix64(self.seed ^ bucket.wrapping_mul(0x9e37_79b9_7f4a_7c15));
                cycle == 0 && (h as usize) % PIXEL_LETTERS.len() == i
            };
            if is_glitch {
                let g = (mix64(self.seed ^ (self.tick as u64) ^ (i as u64)) as usize)
                    % PIXEL_GLITCHES.len();
                draw_pixel_glyph(buf, lx, y, &PIXEL_GLITCHES[g], glitch_style);
            } else {
                draw_pixel_glyph(buf, lx, y, bitmap, locked_style);
            }
        }

        let cursor_on = self.reduced_motion || self.tick.is_multiple_of(2);
        let cstyle = if cursor_on { cursor_style } else { cursor_dim };
        let cursor_x = x + 36;
        for dx in 0..4u16 {
            if let Some(cell) = buf.cell_mut((cursor_x + dx, y + 3)) {
                cell.set_symbol("\u{2580}").set_style(cstyle);
            }
        }
    }
}

fn draw_pixel_glyph(buf: &mut Buffer, x: u16, y: u16, bitmap: &[u8; 8], style: Style) {
    for row in 0..4u16 {
        let top_bits = bitmap[(row * 2) as usize];
        let bot_bits = bitmap[(row * 2 + 1) as usize];
        for col in 0..5u16 {
            let mask = 1u8 << (4 - col);
            let top = (top_bits & mask) != 0;
            let bot = (bot_bits & mask) != 0;
            let ch = match (top, bot) {
                (true, true) => "\u{2588}",
                (true, false) => "\u{2580}",
                (false, true) => "\u{2584}",
                (false, false) => continue,
            };
            if let Some(cell) = buf.cell_mut((x + col, y + row)) {
                cell.set_symbol(ch).set_style(style);
            }
        }
    }
}

fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn contains(r: Rect, col: u16, row: u16) -> bool {
    col >= r.x
        && col < r.x.saturating_add(r.width)
        && row >= r.y
        && row < r.y.saturating_add(r.height)
}

fn builtin_theme_list() -> Vec<(&'static str, String)> {
    hayato_theme::builtin::ALL
        .iter()
        .map(|(slug, toml)| {
            let name = hayato_theme::Theme::parse(toml)
                .map(|t| t.name)
                .unwrap_or_else(|_| (*slug).to_string());
            (*slug, name)
        })
        .collect()
}

fn format_theme_pill(themes: &[(&'static str, String)], idx: usize) -> String {
    let name = themes
        .get(idx)
        .map(|(_, n)| n.as_str())
        .unwrap_or("Tokyo Night");
    format!("Theme: {name} ({}/{}) [t]", idx + 1, themes.len().max(1))
}

fn read_board_name() -> String {
    if let Ok(text) = fs::read_to_string("/etc/hayato/deviceinfo") {
        let mut name = None;
        let mut code = None;
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("deviceinfo_name=") {
                name = Some(v.trim().trim_matches('"').to_string());
            } else if let Some(v) = line.strip_prefix("deviceinfo_codename=") {
                code = Some(v.trim().trim_matches('"').to_string());
            }
        }
        match (name, code) {
            (Some(n), Some(c)) => return format!("{n} ({c})"),
            (Some(n), None) => return n,
            _ => {}
        }
    }
    fs::read_to_string("/sys/firmware/devicetree/base/model")
        .ok()
        .map(|s| s.trim_matches('\0').trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ARM64 Workstation".to_string())
}

fn read_mem_gib() -> (f32, f32) {
    let Ok(text) = fs::read_to_string("/proc/meminfo") else {
        return (0.0, 0.0);
    };
    let mut total_kb = 0u64;
    let mut avail_kb = 0u64;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
        }
    }
    let used_kb = total_kb.saturating_sub(avail_kb);
    let div = 1024.0 * 1024.0;
    (used_kb as f32 / div, total_kb as f32 / div)
}

fn read_cpu_sample() -> Option<CpuSample> {
    let text = fs::read_to_string("/proc/stat").ok()?;
    let first = text.lines().next()?.strip_prefix("cpu ")?;
    let nums: Vec<u64> = first
        .split_whitespace()
        .filter_map(|n| n.parse().ok())
        .collect();
    if nums.len() < 4 {
        return None;
    }
    let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
    let total: u64 = nums.iter().sum();
    Some(CpuSample { idle, total })
}

fn probe_internal_storage() -> String {
    let candidates = ["mmcblk0", "nvme0n1", "sda", "vda"];
    for dev in candidates {
        let size_path = format!("/sys/block/{dev}/size");
        if let Ok(raw) = fs::read_to_string(&size_path)
            && let Ok(sectors) = raw.trim().parse::<u64>()
            && sectors > 0
        {
            let gib = (sectors as f64 * 512.0) / (1024.0 * 1024.0 * 1024.0);
            if gib >= 8.0 {
                let kind = if dev.starts_with("mmcblk") {
                    "eMMC"
                } else if dev.starts_with("nvme") {
                    "NVMe"
                } else {
                    "Disk"
                };
                return format!("/dev/{dev} ({gib:.1} GiB {kind})");
            }
        }
    }
    "ready for installer".to_string()
}

/// Entrypoint for `hayato menu welcome --live`.
pub fn menu(
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    design: &Design,
) -> Result<i32, crate::Failure> {
    let mut screen = LiveWelcomeScreen::new(design);
    let code = crate::run_screen(terminal, design, "Welcome", &mut screen)?;
    let active_design = screen.live_design.clone().unwrap_or_else(|| design.clone());
    match screen.chosen_action() {
        Some(LiveAction::Install) => crate::installer::menu(terminal, &active_design, false),
        Some(LiveAction::AiConsole) => {
            crate::system::agent_console::menu(&[], terminal, &active_design)
        }
        Some(LiveAction::Games) => crate::system::games::menu(terminal, &active_design),
        Some(LiveAction::SetupLive) => crate::system::setup::menu(&[], terminal, &active_design),
        Some(LiveAction::HelpManual) => crate::system::help::menu_tab(
            crate::system::help::HelpTab::Manual,
            terminal,
            &active_design,
        ),
        Some(LiveAction::Desktop) | None => Ok(code),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_welcome_cycles_themes_and_launches_dock_actions() {
        let design = Design::solarized();
        let mut screen = LiveWelcomeScreen::for_snapshot();
        let initial = screen.active_theme_slug();
        screen.key(
            KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE),
            &design,
        );
        assert_ne!(screen.active_theme_slug(), initial);

        screen.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), &design);
        assert_eq!(screen.selected_index(), 1);
        let out = screen.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &design);
        assert_eq!(out, Outcome::Done(hayato_ui::app::exit::OK));
        assert_eq!(screen.chosen_action(), Some(LiveAction::AiConsole));
    }

    #[test]
    fn live_welcome_hotkeys_route_directly() {
        let design = Design::solarized();
        let mut screen = LiveWelcomeScreen::for_snapshot();
        assert_eq!(
            screen.key(
                KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE),
                &design
            ),
            Outcome::Done(hayato_ui::app::exit::OK)
        );
        assert_eq!(screen.chosen_action(), Some(LiveAction::Games));

        let mut screen = LiveWelcomeScreen::for_snapshot();
        assert_eq!(
            screen.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &design),
            Outcome::Done(hayato_ui::app::exit::OK)
        );
        assert_eq!(screen.chosen_action(), Some(LiveAction::Desktop));
    }
}
