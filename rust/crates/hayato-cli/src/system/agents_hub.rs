//! **Agents hub** (`hayato menu agents [--tab agents|console|local]`):
//! one tabbed window unifying Agents (`AgentsScreen`), Console (drop-down
//! `hayato-quake` session), and Local model (`hayato-model`, Qwen3.5-0.8B on
//! big cores with zero network/account).

use std::cell::{Cell, RefCell};
use std::time::Duration;

use hayato_ui::widgets::put;
use hayato_ui::{
    BodyCtx, Design, Glyph, Header, KeyHint, ListAction, ListState, Outcome, Row, Screen,
    TextStyle, draw_card,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

use super::agents::{AgentsScreen, get_default_agent};
use super::quake::{self, ConsoleState};
use crate::Failure;

const HIT_TAB_BASE: usize = 92_000;

/// The three tabs of the Agents hub (R29).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentsTab {
    Agents,
    Console,
    Local,
}

impl AgentsTab {
    pub const ALL: [AgentsTab; 3] = [AgentsTab::Agents, AgentsTab::Console, AgentsTab::Local];

    pub const fn slug(self) -> &'static str {
        match self {
            AgentsTab::Agents => "agents",
            AgentsTab::Console => "console",
            AgentsTab::Local => "local",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            AgentsTab::Agents => "Coding",
            AgentsTab::Console => "Console",
            AgentsTab::Local => "Local model",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "agents" | "agent" | "coding" => Some(AgentsTab::Agents),
            "console" | "quake" => Some(AgentsTab::Console),
            "local" | "model" | "local-model" => Some(AgentsTab::Local),
            _ => None,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            AgentsTab::Agents => AgentsTab::Console,
            AgentsTab::Console => AgentsTab::Local,
            AgentsTab::Local => AgentsTab::Agents,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            AgentsTab::Agents => AgentsTab::Local,
            AgentsTab::Console => AgentsTab::Agents,
            AgentsTab::Local => AgentsTab::Console,
        }
    }

    pub const fn from_digit(n: u8) -> Option<Self> {
        match n {
            1 => Some(AgentsTab::Agents),
            2 => Some(AgentsTab::Console),
            3 => Some(AgentsTab::Local),
            _ => None,
        }
    }
}

/// Static headless row summary for `hayato menu agents [--tab <slug>] --rows`.
pub fn rows(tab: AgentsTab) -> Vec<&'static str> {
    match tab {
        AgentsTab::Agents => vec![
            "Claude Code",
            "Codex",
            "OpenCode",
            "Gemini CLI",
            "GitHub Copilot",
        ],
        AgentsTab::Console => vec![
            "Toggle Agent Console (Alt+`)",
            "Open default agent in terminal",
            "Close console session",
        ],
        AgentsTab::Local => vec![
            "Open Local model chat",
            "Verify model pin",
            "Download / fetch model (517 MB)",
        ],
    }
}

/// Parse `--tab <slug>` or `--tab=<slug>` from CLI arguments.
pub fn parse_tab_arg(args: &[String]) -> Option<AgentsTab> {
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--tab" {
            if let Some(val) = args.get(i + 1) {
                return AgentsTab::from_slug(val);
            }
        } else if let Some(val) = a.strip_prefix("--tab=") {
            return AgentsTab::from_slug(val);
        }
        i += 1;
    }
    None
}

struct SimpleActionTab {
    list: ListState,
    actions: Vec<&'static str>,
    title: &'static str,
    header: Header,
    keybar: Vec<KeyHint>,
    rows_height: Cell<u16>,
    chosen: Option<&'static str>,
}

impl SimpleActionTab {
    fn console(for_test: bool) -> Self {
        let state_label = if for_test {
            ConsoleState::Absent.label()
        } else {
            quake::state().unwrap_or(ConsoleState::Absent).label()
        };
        let cfg = if for_test {
            quake::QuakeConfig::default()
        } else {
            quake::QuakeConfig::load()
        };
        let default_name = if for_test {
            "Claude Code"
        } else {
            get_default_agent().map_or("not set", |a| a.name)
        };
        let mut list = ListState::new();
        list.set_rows(vec![
            Row::new("Toggle Agent Console")
                .glyph(Glyph::Terminal)
                .detail(format!(
                    "Alt+` · {} · {}",
                    cfg.backend.display_label(),
                    state_label
                )),
            Row::new("Toggle sheet height")
                .glyph(Glyph::Display)
                .detail(format!(
                    "Currently {} (or ^X inside console)",
                    cfg.height.label()
                )),
            Row::new("Switch console backend")
                .glyph(Glyph::Sliders)
                .detail(format!(
                    "Active: {} · Enter cycles local / {} / shell",
                    cfg.backend.display_label(),
                    default_name
                )),
            Row::new("Launch default coding CLI")
                .glyph(Glyph::People)
                .detail(format!("Opens {default_name} in a terminal in ~/Work")),
            Row::new("Close console session")
                .glyph(Glyph::Power)
                .detail("Ends the scratchpad hayato-quake window"),
        ]);
        Self {
            list,
            actions: vec![
                "console:toggle",
                "console:height",
                "console:backend",
                "console:default",
                "console:close",
            ],
            title: "Agent Console",
            header: Header::new("Hayato")
                .subtitle("Agents \u{00b7} Console")
                .status(format!("Console: {state_label} · {}", cfg.height.label())),
            keybar: vec![KeyHint::new("Enter", "run"), KeyHint::new("Esc", "close")],
            rows_height: Cell::new(10),
            chosen: None,
        }
    }

    fn local_model(for_test: bool) -> Self {
        let has_llama = if for_test {
            true
        } else {
            super::have("llama-cli")
        };
        let status = if has_llama {
            "Qwen3.5-0.8B · 4 big cores · offline"
        } else {
            "llama-cli not installed"
        };
        let mut list = ListState::new();
        list.set_rows(vec![
            Row::new("Open Local model chat")
                .glyph(Glyph::Terminal)
                .detail("Qwen3.5-0.8B · no network, no account"),
            Row::new("Verify model pin")
                .glyph(Glyph::Check)
                .detail("Check SHA-256 against ~/.config/hayato/models.sha256"),
            Row::new("Download / fetch model")
                .glyph(Glyph::Download)
                .detail("Downloads pinned Qwen3.5-0.8B (517 MB)"),
        ]);
        Self {
            list,
            actions: vec!["local:chat", "local:verify", "local:fetch"],
            title: "Local Model (Offline)",
            header: Header::new("Hayato")
                .subtitle("Agents \u{00b7} Local model")
                .status(status),
            keybar: vec![KeyHint::new("Enter", "run"), KeyHint::new("Esc", "close")],
            rows_height: Cell::new(10),
            chosen: None,
        }
    }
}

impl Screen for SimpleActionTab {
    fn header(&self) -> Option<&Header> {
        Some(&self.header)
    }

    fn keybar(&self) -> Option<&[KeyHint]> {
        Some(&self.keybar)
    }

    fn draw(&mut self, ctx: &mut BodyCtx) {
        let inner = draw_card(ctx.buf, ctx.area, ctx.design, Some(self.title), false);
        self.rows_height.set(inner.height);
        self.list.render(inner, ctx.buf, ctx.design, true);
    }

    fn key(&mut self, key: KeyEvent, design: &Design) -> Outcome {
        if key.kind != KeyEventKind::Press {
            return Outcome::Continue;
        }
        match self.list.handle(key, self.rows_height.get(), design) {
            ListAction::Activated(idx) => {
                if let Some(&act) = self.actions.get(idx) {
                    self.chosen = Some(act);
                    return Outcome::Done(0);
                }
                Outcome::Consumed
            }
            ListAction::Moved => Outcome::Consumed,
            ListAction::Ignored => Outcome::Continue,
        }
    }

    fn hit(&self, area: Rect, x: u16, y: u16, design: &Design) -> Option<usize> {
        let inner = Rect {
            x: area.x.saturating_add(1),
            y: area.y.saturating_add(1),
            width: area.width.saturating_sub(2),
            height: area.height.saturating_sub(2),
        };
        self.list.hit_row(inner, x, y, design)
    }

    fn click(&mut self, row: Option<usize>) -> Outcome {
        if let Some(idx) = row
            && let Some(&act) = self.actions.get(idx)
        {
            self.chosen = Some(act);
            return Outcome::Done(0);
        }
        Outcome::Continue
    }
}

/// Tabbed Agents hub (`hayato menu agents [--tab agents|console|local]`).
pub struct AgentsHubScreen {
    active: AgentsTab,
    agents: Option<AgentsScreen>,
    console: Option<SimpleActionTab>,
    local: Option<SimpleActionTab>,
    banner: Option<String>,
    for_test: bool,
    header: Header,
    keybar: Vec<KeyHint>,
    tab_hits: RefCell<Vec<(Rect, AgentsTab)>>,
}

impl AgentsHubScreen {
    pub fn new(initial: AgentsTab, banner: Option<String>) -> Self {
        let mut s = Self {
            active: initial,
            agents: None,
            console: None,
            local: None,
            banner,
            for_test: false,
            header: Header::new("Hayato").subtitle("Agents"),
            keybar: Vec::new(),
            tab_hits: RefCell::new(Vec::new()),
        };
        s.ensure_active();
        s.sync_chrome();
        s
    }

    #[doc(hidden)]
    pub fn for_test(initial: AgentsTab) -> Self {
        let mut s = Self {
            active: initial,
            agents: None,
            console: None,
            local: None,
            banner: None,
            for_test: true,
            header: Header::new("Hayato").subtitle("Agents"),
            keybar: Vec::new(),
            tab_hits: RefCell::new(Vec::new()),
        };
        s.ensure_active();
        s.sync_chrome();
        s
    }

    pub fn active_tab(&self) -> AgentsTab {
        self.active
    }

    pub fn take_agents_choice(&mut self) -> Option<String> {
        if self.active == AgentsTab::Agents {
            self.agents.as_mut().and_then(|s| s.chosen.take())
        } else {
            None
        }
    }

    pub fn take_tab_action(&mut self) -> Option<&'static str> {
        match self.active {
            AgentsTab::Console => self.console.as_mut().and_then(|s| s.chosen.take()),
            AgentsTab::Local => self.local.as_mut().and_then(|s| s.chosen.take()),
            AgentsTab::Agents => None,
        }
    }

    fn ensure_active(&mut self) {
        match self.active {
            AgentsTab::Agents => {
                if self.agents.is_none() {
                    self.agents = Some(AgentsScreen::new_embedded(self.banner.take()));
                }
            }
            AgentsTab::Console => {
                if self.console.is_none() {
                    self.console = Some(SimpleActionTab::console(self.for_test));
                }
            }
            AgentsTab::Local => {
                if self.local.is_none() {
                    self.local = Some(SimpleActionTab::local_model(self.for_test));
                }
            }
        }
    }

    fn active_ref(&self) -> Option<&dyn Screen> {
        match self.active {
            AgentsTab::Agents => self.agents.as_ref().map(|s| s as &dyn Screen),
            AgentsTab::Console => self.console.as_ref().map(|s| s as &dyn Screen),
            AgentsTab::Local => self.local.as_ref().map(|s| s as &dyn Screen),
        }
    }

    fn active_mut(&mut self) -> Option<&mut dyn Screen> {
        match self.active {
            AgentsTab::Agents => self.agents.as_mut().map(|s| s as &mut dyn Screen),
            AgentsTab::Console => self.console.as_mut().map(|s| s as &mut dyn Screen),
            AgentsTab::Local => self.local.as_mut().map(|s| s as &mut dyn Screen),
        }
    }

    fn switch_tab(&mut self, tab: AgentsTab) {
        if self.active != tab {
            self.active = tab;
            self.ensure_active();
            self.sync_chrome();
        }
    }

    fn sync_chrome(&mut self) {
        let subtitle = format!("Agents \u{00b7} {}", self.active.label());
        let raw_status = self
            .active_ref()
            .and_then(|s| s.header())
            .and_then(|h| h.status.clone())
            .unwrap_or_else(|| "ready".to_string());
        let status = if raw_status.chars().count() > 40 {
            let mut s: String = raw_status.chars().take(39).collect();
            s.push('\u{2026}');
            s
        } else {
            raw_status
        };
        self.header = Header::new("Hayato").subtitle(subtitle).status(status);

        let mut hints: Vec<KeyHint> = self
            .active_ref()
            .and_then(|s| s.keybar())
            .map(|slice| slice.to_vec())
            .unwrap_or_default();
        let esc = hints
            .last()
            .is_some_and(|h| h.key == "Esc")
            .then(|| hints.pop().unwrap());
        if !hints.iter().any(|h| h.key == "^1-3") {
            hints.push(KeyHint::new("^1-3", "tab"));
        }
        if !hints.iter().any(|h| h.key == "?") {
            hints.push(KeyHint::new("?", "keys"));
        }
        if let Some(esc_hint) = esc {
            hints.push(esc_hint);
        } else {
            hints.push(KeyHint::new("Esc", "close"));
        }
        self.keybar = hints;
    }

    fn split_area(area: Rect, design: &Design) -> (Rect, Rect) {
        let strip_h = design.row_stride().max(1).min(area.height);
        let strip = Rect {
            x: area.x,
            y: area.y,
            width: area.width,
            height: strip_h,
        };
        let content = Rect {
            x: area.x,
            y: area.y.saturating_add(strip_h),
            width: area.width,
            height: area.height.saturating_sub(strip_h),
        };
        (strip, content)
    }

    fn draw_tab_strip(&self, ctx: &mut BodyCtx, strip: Rect) {
        let mut hits = self.tab_hits.borrow_mut();
        hits.clear();
        let mut x = strip.x.saturating_add(1);
        let y = strip.y;
        for tab in AgentsTab::ALL {
            let active = tab == self.active;
            let text = if active {
                format!("[ {} ]", tab.label())
            } else {
                format!("  {}  ", tab.label())
            };
            let w = UnicodeWidthStr::width(text.as_str()) as u16;
            if x >= strip.right() {
                break;
            }
            let style = if active {
                ctx.design.style(TextStyle::Title)
            } else {
                ctx.design.style(TextStyle::Dim)
            };
            let end_x = put(ctx.buf, x, y, &text, strip.right().saturating_sub(x), style);
            hits.push((
                Rect {
                    x,
                    y,
                    width: end_x
                        .saturating_sub(x)
                        .max(w.min(strip.right().saturating_sub(x))),
                    height: strip.height,
                },
                tab,
            ));
            x = end_x.saturating_add(1);
        }
        let hint = "^1 \u{2026} ^3";
        let hint_w = UnicodeWidthStr::width(hint) as u16;
        if strip.right().saturating_sub(x) > hint_w + 1 {
            let hx = strip.right().saturating_sub(hint_w + 1);
            put(
                ctx.buf,
                hx,
                y,
                hint,
                hint_w,
                ctx.design.style(TextStyle::Dim),
            );
        }
    }
}

impl Screen for AgentsHubScreen {
    fn header(&self) -> Option<&Header> {
        Some(&self.header)
    }

    fn keybar(&self) -> Option<&[KeyHint]> {
        Some(&self.keybar)
    }

    fn phase(&self) -> Option<&'static str> {
        Some(self.active.slug())
    }

    fn allows_help_key(&self) -> bool {
        self.active_ref().is_none_or(Screen::allows_help_key)
    }

    fn help_session_keys(&self) -> &[(&'static str, &'static str)] {
        &[
            ("Alt+Shift+A", "open Agents"),
            ("Alt+`", "toggle Agent Console"),
        ]
    }

    fn needs_tick(&self) -> Option<Duration> {
        self.active_ref().and_then(Screen::needs_tick)
    }

    fn draw(&mut self, ctx: &mut BodyCtx) {
        let (strip, content) = Self::split_area(ctx.area, ctx.design);
        self.draw_tab_strip(ctx, strip);
        self.ensure_active();
        if let Some(child) = self.active_mut() {
            let mut child_ctx = BodyCtx {
                buf: ctx.buf,
                area: content,
                design: ctx.design,
            };
            child.draw(&mut child_ctx);
        }
    }

    fn key(&mut self, key: KeyEvent, design: &Design) -> Outcome {
        if key.kind != KeyEventKind::Press {
            return Outcome::Continue;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char(c @ '1'..='3') => {
                    if let Some(tab) = AgentsTab::from_digit((c as u8) - b'0') {
                        self.switch_tab(tab);
                        return Outcome::Consumed;
                    }
                }
                KeyCode::PageDown => {
                    self.switch_tab(self.active.next());
                    return Outcome::Consumed;
                }
                KeyCode::PageUp => {
                    self.switch_tab(self.active.prev());
                    return Outcome::Consumed;
                }
                KeyCode::Tab => {
                    let next = if key.modifiers.contains(KeyModifiers::SHIFT) {
                        self.active.prev()
                    } else {
                        self.active.next()
                    };
                    self.switch_tab(next);
                    return Outcome::Consumed;
                }
                KeyCode::BackTab => {
                    self.switch_tab(self.active.prev());
                    return Outcome::Consumed;
                }
                _ => {}
            }
        }
        if key.code == KeyCode::F(23) {
            self.switch_tab(self.active.next());
            return Outcome::Consumed;
        }

        self.ensure_active();
        let outcome = self
            .active_mut()
            .map_or(Outcome::Continue, |child| child.key(key, design));
        if matches!(outcome, Outcome::Continue)
            && !key.modifiers.contains(KeyModifiers::ALT)
            && matches!(key.code, KeyCode::Tab | KeyCode::BackTab)
        {
            let forward = key.code == KeyCode::Tab && !key.modifiers.contains(KeyModifiers::SHIFT);
            self.switch_tab(if forward {
                self.active.next()
            } else {
                self.active.prev()
            });
            return Outcome::Consumed;
        }
        self.sync_chrome();
        outcome
    }

    fn hit(&self, area: Rect, x: u16, y: u16, design: &Design) -> Option<usize> {
        for (idx, (rect, _)) in self.tab_hits.borrow().iter().enumerate() {
            if x >= rect.x && x < rect.right() && y >= rect.y && y < rect.bottom() {
                return Some(HIT_TAB_BASE + idx);
            }
        }
        let (_, content) = Self::split_area(area, design);
        self.active_ref()
            .and_then(|child| child.hit(content, x, y, design))
    }

    fn click(&mut self, row: Option<usize>) -> Outcome {
        if let Some(idx) = row
            && idx >= HIT_TAB_BASE
            && let Some(&tab) = AgentsTab::ALL.get(idx - HIT_TAB_BASE)
        {
            self.switch_tab(tab);
            return Outcome::Consumed;
        }
        let outcome = self
            .active_mut()
            .map_or(Outcome::Continue, |child| child.click(row));
        self.sync_chrome();
        outcome
    }

    fn event(&mut self, event: &Event, design: &Design) -> Outcome {
        let outcome = self
            .active_mut()
            .map_or(Outcome::Continue, |child| child.event(event, design));
        self.sync_chrome();
        outcome
    }

    fn tick(&mut self) -> Outcome {
        let outcome = self.active_mut().map_or(Outcome::Continue, Screen::tick);
        self.sync_chrome();
        outcome
    }

    fn desired_size(&self) -> Option<(u16, u16)> {
        self.active_ref()
            .and_then(Screen::desired_size)
            .or(Some(crate::command::Shape::Studio.px()))
    }
}

/// Entrypoint for `hayato menu agents [--tab agents|console|local]`.
pub fn menu(
    args: &[String],
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    design: &Design,
) -> Result<i32, Failure> {
    let mut initial = parse_tab_arg(args).unwrap_or(AgentsTab::Agents);
    let mut banner: Option<String> = None;
    loop {
        let mut screen = AgentsHubScreen::new(initial, banner.take());
        let code = crate::run_screen(terminal, design, "Agents", &mut screen)?;
        if code != 0 {
            return Ok(code);
        }

        if let Some(act) = screen.take_tab_action() {
            match act {
                "console:toggle" => {
                    let _ = quake::toggle();
                    return Ok(0);
                }
                "console:height" => {
                    initial = AgentsTab::Console;
                    banner = match quake::apply_height(None) {
                        Ok(h) => Some(format!("Quake sheet height set to {}", h.label())),
                        Err(e) => Some(format!("Failed to update height: {e}")),
                    };
                    continue;
                }
                "console:backend" => {
                    initial = AgentsTab::Console;
                    let mut cfg = quake::QuakeConfig::load();
                    cfg.backend = match &cfg.backend {
                        quake::QuakeBackend::Local => get_default_agent()
                            .map(|a| quake::QuakeBackend::Agent(a.binary.to_string()))
                            .unwrap_or(quake::QuakeBackend::Shell),
                        quake::QuakeBackend::Agent(_) => quake::QuakeBackend::Shell,
                        quake::QuakeBackend::Shell => quake::QuakeBackend::Local,
                    };
                    banner = match cfg.save() {
                        Ok(()) => Some(format!(
                            "Quake backend set to {} (close session to apply)",
                            cfg.backend.display_label()
                        )),
                        Err(e) => Some(format!("Failed to save backend: {e}")),
                    };
                    continue;
                }
                "console:default" => {
                    if let Some(agent) = get_default_agent() {
                        super::agents::launch(agent, None);
                    }
                    return Ok(0);
                }
                "console:close" => {
                    let _ = super::out(&["swaymsg", r#"[app_id="hayato-quake"] kill"#]);
                    return Ok(0);
                }
                "local:chat" => {
                    return super::agent_console::menu(&[], terminal, design);
                }
                "local:verify" => {
                    super::spawn_detached(
                        "exec foot --app-id=popup --window-size-pixels=940x620 -e sh -c '$HOME/.config/bin/hayato-model --verify; printf \"\\nPress Enter to close...\"; read -r _'",
                    );
                    return Ok(0);
                }
                "local:fetch" => {
                    super::spawn_detached(
                        "exec foot --app-id=popup --window-size-pixels=940x620 -e sh -c '$HOME/.config/bin/hayato-model --fetch; printf \"\\nPress Enter to close...\"; read -r _'",
                    );
                    return Ok(0);
                }
                _ => return Ok(0),
            }
        }

        if let Some(choice) = screen.take_agents_choice() {
            match super::agents::dispatch_choice(&choice, terminal, design)? {
                Some(note) => {
                    initial = AgentsTab::Agents;
                    banner = (!note.is_empty()).then_some(note);
                    continue;
                }
                None => return Ok(0),
            }
        }
        return Ok(0);
    }
}
