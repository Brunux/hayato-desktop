//! The menu window: the list, the power confirm, and the Ask strip, as modes
//! of one [`Screen`] so the window never closes into another program halfway
//! through a choice.
//!
//! ```text
//! List ──Enter──▶ (a program)                       the window closes, then it runs
//!   │ ──Enter on Power──▶ Power ──Enter──▶ Confirm   Cancel first; Esc goes back
//!   │ ──Enter on Ask────▶ Ask prompt ──Enter──▶ Answer (a task: spec 005)
//! ```
//!
//! A chosen program is not started from inside the window: the screen records
//! it ([`MenuScreen::chosen`]) and the caller runs it once the terminal is
//! restored, which is the order `bar-menu`'s `exec` had.

use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use hayato_ui::app::exit::{ESCAPE, OK};
use hayato_ui::widgets::{put, put_trunc};
use hayato_ui::{
    BodyCtx, ColorRole, Confirm, ConfirmAction, Design, Glyph, Header, Input, InputAction, KeyHint,
    ListAction, ListState, Outcome, Row, Screen, Task, TaskState, TaskView, TextStyle, draw_card,
};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

use super::frecency::Frecency;
use super::{
    Action, Choice, Context, Entry, SearchItem, SearchTier, SessionAction, Surface, table,
};
use crate::ask::{self, Agent};

/// What the window decided, for the caller to do once it is gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picked {
    /// Start this program detached.
    Run { key: String, argv: Vec<String> },
    /// A new password onto the clipboard, through the secret card.
    Password { key: String },
    /// Log out, reboot or shut down - only ever set by the confirm's second
    /// answer - or lock, suspend or hibernate, which the Power list sets
    /// directly.
    Session(SessionAction),
}

/// Where the window is.
enum Mode {
    List,
    AllTools,
    Power,
    Confirm(SessionAction, Confirm),
    Ask(Input),
    Answer(Box<Answer>),
}

/// Everything the window reads from the session, injected so a test can drive
/// it without one.
pub struct Setup {
    pub surface: Surface,
    pub context: Context,
    pub vars: BTreeMap<String, String>,
    /// This binary, for the Ask task's child and the palette's `hayato` rows.
    pub exe: String,
    /// `~/.local/state/hayato`: the frecency file and the task records.
    pub state: PathBuf,
    /// The agent that would answer a question, resolved once when the window
    /// opens. `None` when neither wired agent is installed.
    pub agent: Option<ask::Choice>,
    /// Open on the Ask prompt (`hayato ask`), with this text in it.
    pub ask: Option<String>,
    /// Open with this already typed in the filter (`hayato menu --filter`,
    /// what `menu_open` asks for): the row meant is the first one, and the
    /// person still presses Enter.
    pub filter: Option<String>,
    /// Open on the Power list (`--power`), or straight on one action's confirm
    /// with Cancel selected (`--power reboot`, what `power_propose` opens).
    pub power: Option<Option<SessionAction>>,
    /// Why this machine cannot hibernate, from [`crate::system::power`] when
    /// the window opened. The Hibernate row carries the reason and Enter
    /// explains it instead of trying; `None` is a machine that can.
    pub hibernate_gate: Option<String>,
}

/// The question that ends the session, Cancel first: the one gate the Power
/// rows have, whoever opened it.
fn confirm_for(action: SessionAction) -> Confirm {
    Confirm::new("Confirm", action.question())
        .with_options(&["Cancel", action.verb()])
        .destructive(true)
}

#[derive(Clone, Debug)]
enum RowTarget {
    Item { key: String, action: Choice },
    AskFallback(String),
}

pub struct MenuScreen {
    setup: Setup,
    frecency: Frecency,
    now: u64,
    entries: Vec<Entry>,
    all_entries: Vec<Entry>,
    indexed: Vec<SearchItem>,
    desktop_apps: Vec<SearchItem>,
    apps_rx: Option<Receiver<Vec<crate::system::apps::DesktopEntry>>>,
    filter: String,
    /// Last row-capacity for which the curated root layout (compact gutter vs
    /// wide headings + Recent slot count) was built.
    built_root_capacity: Option<usize>,
    /// For each row the list draws, the target it acts on (`None` for a section
    /// heading or tip): the list index includes headings, the entry index does not.
    row_targets: Vec<Option<RowTarget>>,
    list: ListState,
    power: ListState,
    mode: Mode,
    header: Header,
    keybar: Vec<KeyHint>,
    /// The rows' height as last drawn: `Screen::key` has no area, and a page
    /// key needs to know how far a page is.
    rows_height: Cell<u16>,
    power_error: Option<String>,
    /// Set when the window ends on a choice; the caller acts on it.
    pub chosen: Option<Picked>,
}

fn is_subsequence(haystack: &str, needle: &str) -> bool {
    let mut chars = haystack.chars();
    for want in needle.chars() {
        if !chars.any(|ch| ch == want) {
            return false;
        }
    }
    true
}

fn match_band(score: u8) -> u8 {
    match score {
        7..=10 => 0,
        4..=6 => 1,
        _ => 2,
    }
}

fn score_search_item(item: &SearchItem, needle: &str) -> Option<u8> {
    let label = item.label.to_lowercase();
    if label == needle {
        return Some(10);
    }
    let mut best = if label.starts_with(needle) {
        9
    } else if label
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| !word.is_empty() && word.starts_with(needle))
    {
        7
    } else if label.contains(needle) {
        5
    } else if is_subsequence(&label, needle) {
        3
    } else {
        0
    };

    if item.key.eq_ignore_ascii_case(needle) {
        best = best.max(8);
    }
    for kw in &item.keywords {
        let kw_lower = kw.to_lowercase();
        if kw_lower == needle {
            best = best.max(8);
        } else if kw_lower.starts_with(needle) {
            best = best.max(6);
        } else if kw_lower.contains(needle) {
            best = best.max(4);
        }
    }
    if best == 0
        && (item.home.to_lowercase().contains(needle)
            || item.detail.to_lowercase().contains(needle)
            || item.group_label.to_lowercase().contains(needle))
    {
        best = 1;
    }
    (best > 0).then_some(best)
}

impl MenuScreen {
    pub fn new(setup: Setup) -> Self {
        let entries = super::entries(Surface::Root, &setup.context);
        let all_entries = super::entries(Surface::All, &setup.context);
        let indexed = super::indexed_entries(&setup.context);
        let frecency = Frecency::load(super::frecency_path(&setup.state));
        let now = super::now();
        let filter = setup.filter.clone().unwrap_or_default();

        let (apps_tx, apps_rx) = mpsc::channel();
        let vars_for_apps = setup.vars.clone();
        std::thread::spawn(move || {
            let scanned = crate::system::apps::scan_desktop_entries(&vars_for_apps);
            let _ = apps_tx.send(scanned);
        });

        let list = ListState::new().with_empty("nothing matches - Backspace widens it");
        let mut power = ListState::new();
        let gate = setup.hibernate_gate.clone();
        power.set_rows(
            table::POWER
                .iter()
                .map(|item| {
                    let detail = match (item.action, &gate) {
                        (Action::Session(SessionAction::Hibernate), Some(reason)) => reason.clone(),
                        _ => item.detail.to_string(),
                    };
                    Row::new(item.label).glyph(item.glyph).detail(detail)
                })
                .collect(),
        );
        // Behind a confirm opened straight on one action, the list points at
        // that action - not at Log out above a question about rebooting.
        if let Some(Some(action)) = setup.power
            && let Some(index) = table::POWER
                .iter()
                .position(|item| item.action == Action::Session(action))
        {
            power.set_cursor(index);
        }
        let mode = match (&setup.ask, setup.power, setup.surface) {
            (Some(text), _, _) => Mode::Ask(Input::with_text(text.clone())),
            (None, Some(Some(action)), _) => Mode::Confirm(action, confirm_for(action)),
            (None, Some(None), _) => Mode::Power,
            (None, None, Surface::All) => Mode::AllTools,
            (None, None, Surface::Root) => Mode::List,
        };
        let mut screen = Self {
            setup,
            frecency,
            now,
            entries,
            all_entries,
            indexed,
            desktop_apps: Vec::new(),
            apps_rx: Some(apps_rx),
            filter,
            built_root_capacity: None,
            row_targets: Vec::new(),
            list,
            power,
            mode,
            header: Header::new("Hayato"),
            keybar: Vec::new(),
            rows_height: Cell::new(20),
            power_error: None,
            chosen: None,
        };
        screen.rebuild_list();
        screen.refresh();
        screen
    }

    pub fn clear_filter(&mut self) {
        if !self.filter.is_empty() {
            self.filter.clear();
            self.rebuild_list();
            self.refresh();
        }
    }

    fn ask_fallback_name(&self) -> &str {
        self.setup
            .agent
            .as_ref()
            .map(|c| c.agent.name())
            .or(self.setup.context.agent.as_deref())
            .unwrap_or("Claude")
    }

    fn poll_apps(&mut self) -> bool {
        let Some(rx) = &self.apps_rx else {
            return false;
        };
        match rx.try_recv() {
            Ok(scanned) => {
                let tool_names: HashSet<String> = self
                    .indexed
                    .iter()
                    .filter(|item| item.tier == SearchTier::Tools)
                    .map(|item| item.label.to_lowercase())
                    .collect();
                self.desktop_apps = scanned
                    .iter()
                    .filter(|entry| !tool_names.contains(&entry.name.to_lowercase()))
                    .filter_map(super::desktop_search_item)
                    .collect();
                self.apps_rx = None;
                true
            }
            Err(TryRecvError::Disconnected) => {
                self.apps_rx = None;
                false
            }
            Err(TryRecvError::Empty) => false,
        }
    }

    /// Build the curated root list for `capacity` visible row lines:
    /// - Wide (`fixed + six group headings <= capacity`): section heading lines first, then as
    ///   many Recent slots as still fit (up to 5).
    /// - Compact (e.g. 80×24): muted left gutter labels on each group's first row; the 20
    ///   curated rows overflow by three and scroll.
    fn rebuild_root(&mut self, capacity: usize) {
        let fixed_count = self.entries.len();
        let recent_cap = capacity.saturating_sub(fixed_count).min(5);
        let group_headings = 6;

        let mut root_keys: HashSet<String> = HashSet::new();
        for entry in &self.entries {
            root_keys.insert(entry.key.clone());
            root_keys.insert(crate::tools::canonical_key(&entry.key).to_string());
        }

        // Adaptive rows (highest priority first): live installer, active recording,
        // then promoted frecency entries not already in the fixed root. A tool that
        // owns a curated row carries its live state there (`Dictation` becomes
        // `Stop dictation` through `apply_context_details`), so it never appears twice.
        let mut adaptive: Vec<(String, String, String, Glyph, Choice)> = Vec::new();
        let mut seen_adaptive: HashSet<String> = HashSet::new();
        let mut push_indexed =
            |key: &str, label_override: Option<&str>, detail_override: Option<&str>| {
                if let Some(item) = self.indexed.iter().find(|i| i.key == key)
                    && !root_keys.contains(item.key.as_str())
                    && seen_adaptive.insert(item.key.clone())
                {
                    adaptive.push((
                        item.key.clone(),
                        label_override.unwrap_or(&item.label).to_string(),
                        detail_override.unwrap_or(&item.home).to_string(),
                        item.glyph,
                        item.action.clone(),
                    ));
                }
            };

        if self.setup.context.live_media {
            push_indexed("install", None, Some("live image"));
        }
        if self.setup.context.dictate_recording {
            push_indexed("dictate", Some("Stop dictation"), Some("recording"));
        }
        if self.setup.context.recording_active {
            push_indexed("studio", Some("Stop recording"), Some("recording"));
        }

        let remaining = recent_cap.saturating_sub(adaptive.len());
        if remaining > 0 {
            let promoted = self.frecency.top_promoted(self.now, remaining, |k| {
                root_keys.contains(k) || seen_adaptive.contains(k)
            });
            for key in promoted {
                if let Some(item) = self
                    .indexed
                    .iter()
                    .find(|i| i.key == key || crate::tools::canonical_key(&i.key) == key)
                    && seen_adaptive.insert(item.key.clone())
                {
                    adaptive.push((
                        item.key.clone(),
                        item.label.clone(),
                        item.home.clone(),
                        item.glyph,
                        item.action.clone(),
                    ));
                }
            }
        }

        // Keep the section headings on a wide grid instead of collapsing back to
        // the compact gutter when Recent pushes the list one line over. Only the
        // Recent rows beyond the remaining budget are dropped: the default
        // Studio grid (125×36, 29 row lines) fits 20 fixed rows, 6 group
        // headings, the Recent heading and 2 adaptive rows with no blank rows.
        let wide_layout = fixed_count + group_headings <= capacity;
        let recent_budget = if wide_layout {
            capacity.saturating_sub(fixed_count + group_headings + 1)
        } else {
            recent_cap
        };
        if wide_layout {
            adaptive.truncate(recent_budget);
        }

        let show_tip = adaptive.is_empty() && recent_budget >= 1;
        let recent_lines = if show_tip { 1 } else { adaptive.len() };
        // 6 fixed groups (Work, Capture & Share, Play, AI, System, Session) + optional Recent.
        let heading_count = group_headings + usize::from(recent_lines > 0);
        let wide = fixed_count + recent_lines + heading_count <= capacity;

        let mut rows = Vec::with_capacity(fixed_count + recent_lines + heading_count);
        let mut targets = Vec::with_capacity(fixed_count + recent_lines + heading_count);

        if show_tip {
            if wide {
                rows.push(Row::heading("Recent"));
                targets.push(None);
                rows.push(Row::tip(
                    "Tip: type anything. Tools, settings, apps, or ask a question.",
                ));
                targets.push(None);
            } else {
                rows.push(
                    Row::tip("Tip: type anything. Tools, settings, apps, or ask a question.")
                        .gutter("recent"),
                );
                targets.push(None);
            }
        } else if !adaptive.is_empty() {
            if wide {
                rows.push(Row::heading("Recent"));
                targets.push(None);
            }
            for (idx, (key, label, detail, glyph, action)) in adaptive.into_iter().enumerate() {
                let mut row = Row::new(label).glyph(glyph).detail(detail);
                if wide {
                    row = row.value("recent");
                } else if idx == 0 {
                    row = row.gutter("recent");
                }
                rows.push(row);
                targets.push(Some(RowTarget::Item { key, action }));
            }
        }

        let mut group = None;
        for entry in &self.entries {
            let is_all_tools = entry.action == Choice::Table(Action::AllTools);
            if is_all_tools {
                let row = Row::new(entry.label.clone())
                    .glyph(entry.glyph)
                    .detail(entry.detail.clone());
                rows.push(row);
                targets.push(Some(RowTarget::Item {
                    key: entry.key.clone(),
                    action: entry.action.clone(),
                }));
                continue;
            }
            let new_group = group != Some(entry.group);
            if new_group {
                group = Some(entry.group);
                if wide {
                    rows.push(Row::heading(entry.group.heading()));
                    targets.push(None);
                }
            }
            let row = if wide {
                entry.row(0)
            } else {
                let r = Row::new(entry.label.clone())
                    .glyph(entry.glyph)
                    .detail(entry.detail.clone());
                if new_group {
                    r.gutter(entry.group.label())
                } else {
                    r
                }
            };
            rows.push(row);
            targets.push(Some(RowTarget::Item {
                key: entry.key.clone(),
                action: entry.action.clone(),
            }));
        }

        self.row_targets = targets;
        self.list.set_rows(rows);
        self.list.set_cursor(0);
    }

    fn rebuild_list(&mut self) {
        let trimmed = self.filter.trim();
        if trimmed.is_empty() {
            if matches!(self.mode, Mode::List) {
                let cap = self.built_root_capacity.unwrap_or(17);
                self.rebuild_root(cap);
                return;
            }
            let mut rows = Vec::with_capacity(self.all_entries.len() + 7);
            let mut targets = Vec::with_capacity(self.all_entries.len() + 7);
            let mut group = None;
            for entry in &self.all_entries {
                if group != Some(entry.group) {
                    group = Some(entry.group);
                    rows.push(Row::heading(entry.group.heading()));
                    targets.push(None);
                }
                rows.push(entry.row(self.frecency.boost(&entry.key, self.now)));
                targets.push(Some(RowTarget::Item {
                    key: entry.key.clone(),
                    action: entry.action.clone(),
                }));
            }
            self.row_targets = targets;
            self.list.set_rows(rows);
            self.list.set_cursor(0);
            return;
        }

        type RankedHit<'a> = (
            u8,
            SearchTier,
            Reverse<u8>,
            Reverse<u32>,
            usize,
            &'a SearchItem,
        );
        let needle = trimmed.to_lowercase();
        let mut hits: Vec<RankedHit<'_>> = self
            .indexed
            .iter()
            .chain(self.desktop_apps.iter())
            .enumerate()
            .filter_map(|(idx, item)| {
                let score = score_search_item(item, &needle)?;
                let boost = self.frecency.boost(&item.key, self.now);
                Some((
                    match_band(score),
                    item.tier,
                    Reverse(score),
                    Reverse(boost),
                    idx,
                    item,
                ))
            })
            .collect();
        hits.sort_by_key(|&(band, tier, score, boost, idx, _)| (band, tier, score, boost, idx));

        let mut rows = Vec::with_capacity(hits.len() + 1);
        let mut targets = Vec::with_capacity(hits.len() + 1);
        let mut seen_canonical: HashSet<&str> = HashSet::with_capacity(hits.len());
        for (_, _, _, _, _, item) in hits {
            if !seen_canonical.insert(item.canonical.as_str()) {
                continue;
            }
            rows.push(
                Row::new(item.label.clone())
                    .glyph(item.glyph)
                    .detail(item.home.clone())
                    .value(item.group_label.clone()),
            );
            targets.push(Some(RowTarget::Item {
                key: item.key.clone(),
                action: item.action.clone(),
            }));
        }

        if trimmed.chars().count() >= 3 {
            let question = trimmed.to_string();
            let agent = self.ask_fallback_name();
            rows.push(
                Row::new(format!("Ask {agent}: \"{question}\""))
                    .glyph(Glyph::Lightbulb)
                    .detail("AI \u{00b7} one question")
                    .value("ask"),
            );
            targets.push(Some(RowTarget::AskFallback(question)));
        }

        self.row_targets = targets;
        self.list.set_rows(rows);
        self.list.set_cursor(0);
    }

    /// The header and the key bar for the current mode.
    fn refresh(&mut self) {
        let (subtitle, status, keys): (&str, String, Vec<(&str, &str)>) = match &self.mode {
            Mode::List => (
                "Menu",
                if !self.filter.is_empty() {
                    match self.list.visible_len() {
                        1 => "1 match".to_string(),
                        n => format!("{n} matches"),
                    }
                } else {
                    format!("{} tools", self.entries.len())
                },
                vec![
                    ("Enter", "open"),
                    ("type", "filter"),
                    ("\u{2191}\u{2193}", "move"),
                    ("Esc", "close"),
                ],
            ),
            Mode::AllTools => (
                "All tools",
                if !self.filter.is_empty() {
                    match self.list.visible_len() {
                        1 => "1 match".to_string(),
                        n => format!("{n} matches"),
                    }
                } else {
                    format!("{} entries", self.all_entries.len())
                },
                vec![
                    ("Enter", "open"),
                    ("type", "filter"),
                    ("\u{2191}\u{2193}", "move"),
                    (
                        "Esc",
                        if self.setup.surface == Surface::Root {
                            "back"
                        } else {
                            "close"
                        },
                    ),
                ],
            ),
            Mode::Power => (
                "Power",
                "the last three ask first".to_string(),
                vec![("Enter", "choose"), ("Esc", "back")],
            ),
            Mode::Confirm(..) => (
                "Power",
                "Cancel is selected".to_string(),
                vec![
                    ("\u{2190}\u{2192}", "choose"),
                    ("Enter", "answer"),
                    ("Esc", "cancel"),
                ],
            ),
            Mode::Ask(_) => (
                "AI \u{00b7} Ask",
                self.agent_name().to_string(),
                if self.setup.agent.is_none() {
                    // There is nobody to ask: the one useful key is the menu
                    // that installs an agent.
                    vec![("Enter", "open Agents"), ("Esc", "back")]
                } else {
                    vec![("Enter", "ask"), ("Esc", "back")]
                },
            ),
            Mode::Answer(answer) => ("AI \u{00b7} Ask", answer.status(), answer.keys()),
        };
        self.header = Header::new("Hayato").subtitle(subtitle).status(status);
        self.keybar = keys
            .into_iter()
            .map(|(key, label)| KeyHint::new(key, label))
            .collect();
    }

    fn agent_name(&self) -> &'static str {
        self.setup
            .agent
            .as_ref()
            .map_or("no agent", |choice| choice.agent.name())
    }

    /// The list's two areas: the filter line and the rows. `draw` and `hit`
    /// both call this, so a click lands on the row that was drawn under it.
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

    fn activate(&mut self, index: usize) -> Outcome {
        let Some(target) = self.row_targets.get(index).cloned().flatten() else {
            return Outcome::Continue;
        };
        let (key, action) = match target {
            RowTarget::AskFallback(question) => {
                super::remember(&self.setup.state, "ask");
                if self.setup.agent.is_some() {
                    return self.ask(question);
                }
                self.mode = Mode::Ask(Input::with_text(question));
                return Outcome::Continue;
            }
            RowTarget::Item { key, action } => (key, action),
        };
        match action {
            Choice::Table(Action::Power) => {
                self.power.set_cursor(0);
                self.mode = Mode::Power;
                Outcome::Continue
            }
            Choice::Table(Action::AllTools) => {
                self.filter.clear();
                self.mode = Mode::AllTools;
                self.built_root_capacity = None;
                self.rebuild_list();
                Outcome::Continue
            }
            Choice::Table(Action::Ask) => {
                super::remember(&self.setup.state, &key);
                self.mode = Mode::Ask(Input::new());
                Outcome::Continue
            }
            Choice::Table(Action::Password) => {
                self.chosen = Some(Picked::Password { key });
                Outcome::Done(OK)
            }
            Choice::Table(Action::Session(_)) => Outcome::Continue,
            choice => match super::argv(choice, &self.setup.vars, &self.setup.exe) {
                Some(argv) => {
                    self.chosen = Some(Picked::Run { key, argv });
                    Outcome::Done(OK)
                }
                None => Outcome::Continue,
            },
        }
    }

    /// Start the question as a task: the record first (with the child's argv),
    /// then the detached runner, then the view that watches it.
    fn ask(&mut self, question: String) -> Outcome {
        let Some(choice) = self.setup.agent.clone() else {
            self.mode = Mode::Answer(Box::new(Answer::refused(
                "No agent that can answer one question is installed: the Agents menu installs Claude Code or OpenCode",
            )));
            return Outcome::Continue;
        };
        static ASK_SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = ASK_SEQ.fetch_add(1, Ordering::Relaxed);
        let id = format!("ask-{}-{}-{seq}", super::now(), std::process::id());
        let title = format!("Asking {}", choice.agent.name());
        // The window's own pid goes with the question: `--ask-run` ends the
        // agent's group when this process is gone, however it went (Escape,
        // Alt+Q on the window, a killed foot), not only when it asks nicely.
        let viewer = std::process::id().to_string();
        let mut task = Task::new(&id, &title, &self.setup.state).with_command(&[
            &self.setup.exe,
            "--ask-run",
            &id,
            choice.agent.bin(),
            &viewer,
            &question,
        ]);
        task.set_stoppable(true);
        // The checklist's one line is the question itself, so the window says
        // what is being answered while the title says who is answering.
        task.add_step(format!("\u{203a} {question}"));
        let env = self.runner_env();
        let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let started = task
            .write_state()
            .and_then(|_| crate::task_cmd::spawn_runner(&id, &self.setup.exe, &env));
        self.mode = Mode::Answer(Box::new(match started {
            Ok(()) => Answer::new(task, choice.agent, question),
            Err(error) => Answer::refused(&format!("could not start the question: {error}")),
        }));
        Outcome::Continue
    }

    /// The environment the runner (and so the agent) gets: the window's own
    /// view of the session, so the record it reads is the one this window
    /// wrote and the agent is looked up where this window looked for it. In the
    /// session these are the process's own values; a test injects others.
    fn runner_env(&self) -> Vec<(&'static str, String)> {
        let mut env = Vec::new();
        if let Some(state_home) = self.setup.state.parent() {
            env.push(("XDG_STATE_HOME", state_home.display().to_string()));
        }
        for key in [
            "HOME",
            "PATH",
            "XDG_RUNTIME_DIR",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
        ] {
            if let Some(value) = self.setup.vars.get(key) {
                env.push((key, value.clone()));
            }
        }
        env
    }

    fn draw_list(&self, ctx: &mut BodyCtx) {
        let title = match self.mode {
            Mode::AllTools => "All tools",
            _ => "Commands",
        };
        draw_card(ctx.buf, ctx.area, ctx.design, Some(title), true);
        let (filter, rows) = Self::list_layout(ctx.area);
        let x = put(
            ctx.buf,
            filter.x,
            filter.y,
            Glyph::Search.cell(),
            filter.width,
            ctx.design.style(TextStyle::Title),
        );
        let x = put(
            ctx.buf,
            x,
            filter.y,
            " ",
            1,
            ctx.design.style(TextStyle::Body),
        );
        let room = filter.right().saturating_sub(x);
        if self.filter.is_empty() {
            put_trunc(
                ctx.buf,
                x,
                filter.y,
                match self.mode {
                    Mode::AllTools => "type a tool, setting, tab, app or theme",
                    _ => "Type a tool, a setting, an app or a question",
                },
                room,
                ctx.design.style(TextStyle::Dim),
            );
        } else {
            let end = put_trunc(
                ctx.buf,
                x,
                filter.y,
                &self.filter,
                room.saturating_sub(1),
                ctx.design.style(TextStyle::Body),
            );
            put(
                ctx.buf,
                end,
                filter.y,
                " ",
                1,
                ctx.design.style(TextStyle::Key),
            );
        }
        self.rows_height.set(rows.height);
        self.list.render(rows, ctx.buf, ctx.design, true);
    }

    fn draw_power(&self, ctx: &mut BodyCtx) {
        draw_card(ctx.buf, ctx.area, ctx.design, Some("Session"), true);
        let (filter, rows) = Self::list_layout(ctx.area);
        if let Some(err) = &self.power_error {
            put_trunc(
                ctx.buf,
                filter.x,
                filter.y,
                err,
                filter.width,
                ctx.design.style(TextStyle::Danger),
            );
        } else {
            put_trunc(
                ctx.buf,
                filter.x,
                filter.y,
                "Lock and sleep act at once; the last three ask once more first.",
                filter.width,
                ctx.design.style(TextStyle::Dim),
            );
        }
        self.power.render(rows, ctx.buf, ctx.design, true);
    }

    fn draw_ask(&self, ctx: &mut BodyCtx, input: &Input) {
        // No agent: the card is the answer, and the field is not drawn at all.
        // A question typed into a box nobody can read is worse than a sentence
        // that says where to install the reader.
        let Some(choice) = &self.setup.agent else {
            let card = hayato_ui::centered(ctx.area, 88, 7);
            let inner = draw_card(ctx.buf, card, ctx.design, Some("No agent"), true);
            let line = |buf: &mut ratatui::buffer::Buffer, y: u16, text: &str, style| {
                put_trunc(buf, inner.x, y, text, inner.width, style);
            };
            line(
                ctx.buf,
                inner.y,
                "No agent can answer one question yet.",
                ctx.design.style(TextStyle::Danger),
            );
            line(
                ctx.buf,
                inner.y + 1,
                "The Agents menu installs OpenCode or Claude Code.",
                ctx.design.style(TextStyle::Body),
            );
            line(
                ctx.buf,
                inner.y + 3,
                "Enter opens it \u{00b7} Esc goes back",
                ctx.design.style(TextStyle::Dim),
            );
            return;
        };
        let card = hayato_ui::centered(ctx.area, 88, 11);
        let inner = draw_card(ctx.buf, card, ctx.design, Some("Your question"), true);
        let width = inner.width;
        let mut y = inner.y;
        let line = |buf: &mut ratatui::buffer::Buffer, y: u16, text: &str, style| {
            put_trunc(buf, inner.x, y, text, width, style);
        };
        line(
            ctx.buf,
            y,
            &format!(
                "One question to {}; the answer appears here.",
                choice.agent.name()
            ),
            ctx.design.style(TextStyle::Body),
        );
        y += 1;
        let sent = match choice.agent {
            // What leaves the machine, said before Enter, and short
            // enough to be whole in the smallest window (80 columns).
            Agent::Claude => "Sends the question only: no files, no tools, no saved session.",
            Agent::OpenCode => "Sends the question only, from an empty private directory.",
            Agent::Local => "Runs offline on your local model — nothing leaves this device.",
        };
        line(ctx.buf, y, sent, ctx.design.style(TextStyle::Dim));
        y += 1;
        if let Some(note) = &choice.note {
            line(
                ctx.buf,
                y,
                note,
                ctx.design
                    .style(TextStyle::Body)
                    .fg(ctx.design.color(ColorRole::Warn)),
            );
        }
        let field = Rect {
            x: inner.x,
            y: inner.y + 4,
            width,
            height: 1,
        };
        input.render(field, ctx.buf, ctx.design, "What do you want to know?");
        line(
            ctx.buf,
            inner.y + 6,
            "Enter asks \u{00b7} Esc goes back \u{00b7} it uses the agent's own account",
            ctx.design.style(TextStyle::Dim),
        );
    }
}

impl Screen for MenuScreen {
    fn draw(&mut self, ctx: &mut BodyCtx) {
        if let Mode::Answer(answer) = &mut self.mode {
            answer.draw(ctx);
            return;
        }
        if matches!(self.mode, Mode::List) && self.filter.trim().is_empty() {
            let (_, rows_area) = Self::list_layout(ctx.area);
            let cap = self.list.capacity(rows_area.height, ctx.design) as usize;
            if self.built_root_capacity != Some(cap) {
                self.built_root_capacity = Some(cap);
                self.rebuild_root(cap);
            }
        }
        match &self.mode {
            Mode::List | Mode::AllTools => self.draw_list(ctx),
            Mode::Power => self.draw_power(ctx),
            Mode::Confirm(_, confirm) => {
                // A confirmation is its own screen, like the Ask strip. At
                // 80x24 the 70x11 card would sit on top of the power list and
                // cut rows in half ("Hiber╭", "Log o│t"), so the list is not
                // drawn behind it; the header still says which list it was.
                confirm.render(ctx.area, ctx.buf, ctx.design);
            }
            Mode::Ask(input) => self.draw_ask(ctx, input),
            Mode::Answer(_) => {}
        }
    }

    fn key(&mut self, key: KeyEvent, design: &Design) -> Outcome {
        if key.kind != KeyEventKind::Press {
            return Outcome::Continue;
        }
        let rows_height = self.rows_height.get();
        let outcome = match &mut self.mode {
            Mode::List | Mode::AllTools => {
                if self.poll_apps() && !self.filter.is_empty() {
                    self.rebuild_list();
                }
                if key.code == KeyCode::Esc && !self.filter.is_empty() {
                    self.filter.clear();
                    self.rebuild_list();
                    Outcome::Consumed
                } else if key.code == KeyCode::Esc && matches!(self.mode, Mode::AllTools) {
                    if self.setup.surface == Surface::Root {
                        self.mode = Mode::List;
                        self.built_root_capacity = None;
                        self.rebuild_list();
                        Outcome::Consumed
                    } else {
                        Outcome::Done(ESCAPE)
                    }
                } else {
                    let typed = matches!(key.code, KeyCode::Char(_) | KeyCode::Backspace)
                        && !key.modifiers.contains(KeyModifiers::CONTROL)
                        && !key.modifiers.contains(KeyModifiers::ALT);
                    if typed {
                        match key.code {
                            KeyCode::Char(c) => self.filter.push(c),
                            KeyCode::Backspace => {
                                self.filter.pop();
                            }
                            _ => {}
                        }
                        self.rebuild_list();
                        Outcome::Continue
                    } else {
                        match self.list.handle(key, rows_height, design) {
                            ListAction::Activated(index) => self.activate(index),
                            _ => Outcome::Continue,
                        }
                    }
                }
            }
            // Escape steps back one level, and only from the list does it
            // close the window: a person backing out of a confirm has not
            // asked for the menu to vanish.
            Mode::Power => match key.code {
                // Opened on the Power list, there is no menu behind it.
                KeyCode::Esc if self.setup.power.is_some() => Outcome::Done(ESCAPE),
                KeyCode::Esc => {
                    self.mode = Mode::List;
                    if !self.filter.is_empty() {
                        self.filter.clear();
                        self.rebuild_list();
                    }
                    Outcome::Consumed
                }
                _ => match self.power.handle(key, 10, design) {
                    ListAction::Activated(index) => {
                        let mut outcome = Outcome::Continue;
                        if let Some(item) = table::POWER.get(index)
                            && let Action::Session(action) = item.action
                        {
                            if action.ends_session() {
                                self.mode = Mode::Confirm(action, confirm_for(action));
                            } else if action == SessionAction::Hibernate
                                && let Some(reason) = self.setup.hibernate_gate.clone()
                            {
                                // The row already says why; Enter says it
                                // whole in the top banner, and the list stays open.
                                self.power_error = Some(reason);
                            } else {
                                self.chosen = Some(Picked::Session(action));
                                outcome = Outcome::Done(OK);
                            }
                        }
                        outcome
                    }
                    _ => Outcome::Continue,
                },
            },
            Mode::Confirm(action, confirm) => {
                let action = *action;
                match confirm.handle(key) {
                    ConfirmAction::Chosen(1) => {
                        self.chosen = Some(Picked::Session(action));
                        Outcome::Done(OK)
                    }
                    // Opened straight on this question (power_propose), a
                    // Cancel is the end: nothing happened, and the window says
                    // so by closing.
                    ConfirmAction::Chosen(_) | ConfirmAction::Cancelled
                        if matches!(self.setup.power, Some(Some(_))) =>
                    {
                        Outcome::Done(ESCAPE)
                    }
                    ConfirmAction::Chosen(_) | ConfirmAction::Cancelled => {
                        self.mode = Mode::Power;
                        Outcome::Consumed
                    }
                    ConfirmAction::None => Outcome::Continue,
                }
            }
            Mode::Ask(input) => {
                // With no agent, Enter is the Agents menu: the only thing this
                // window can do that changes the answer.
                if self.setup.agent.is_none() {
                    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
                    if ctrl && matches!(key.code, KeyCode::Char('c' | 'C')) {
                        return Outcome::Continue;
                    }
                    match key.code {
                        KeyCode::Enter => {
                            self.chosen = Some(Picked::Run {
                                key: "agents".to_string(),
                                argv: vec![
                                    self.setup.exe.clone(),
                                    "menu".to_string(),
                                    "agents".to_string(),
                                ],
                            });
                            Outcome::Done(OK)
                        }
                        KeyCode::Esc if self.setup.ask.is_some() => Outcome::Done(ESCAPE),
                        KeyCode::Esc => {
                            self.mode = Mode::List;
                            Outcome::Consumed
                        }
                        _ => Outcome::Consumed,
                    }
                } else {
                    match input.handle(key) {
                        InputAction::Submitted => {
                            let question = input.text().trim().to_string();
                            self.ask(question)
                        }
                        InputAction::Cancelled => {
                            if self.setup.ask.is_some() {
                                // Opened as `hayato ask`: there is no menu to go back to.
                                Outcome::Done(ESCAPE)
                            } else {
                                self.mode = Mode::List;
                                Outcome::Consumed
                            }
                        }
                        _ => Outcome::Continue,
                    }
                }
            }
            Mode::Answer(answer) => answer.key(key, design),
        };
        self.refresh();
        outcome
    }

    fn click(&mut self, row: Option<usize>) -> Outcome {
        let outcome = match (&mut self.mode, row) {
            (Mode::List | Mode::AllTools, Some(visible)) => {
                self.list.set_cursor(visible);
                match self.list.selected_index() {
                    Some(index) => self.activate(index),
                    None => Outcome::Continue,
                }
            }
            (Mode::Confirm(action, confirm), Some(index)) => {
                let action = *action;
                match confirm.click(index) {
                    ConfirmAction::Chosen(1) => {
                        self.chosen = Some(Picked::Session(action));
                        Outcome::Done(OK)
                    }
                    ConfirmAction::Chosen(_) | ConfirmAction::Cancelled
                        if matches!(self.setup.power, Some(Some(_))) =>
                    {
                        Outcome::Done(ESCAPE)
                    }
                    ConfirmAction::Chosen(_) | ConfirmAction::Cancelled => {
                        self.mode = Mode::Power;
                        Outcome::Consumed
                    }
                    ConfirmAction::None => Outcome::Continue,
                }
            }
            _ => Outcome::Continue,
        };
        self.refresh();
        outcome
    }

    fn hit(&self, area: Rect, x: u16, y: u16, design: &Design) -> Option<usize> {
        match &self.mode {
            Mode::List | Mode::AllTools => {
                let (_, rows) = Self::list_layout(area);
                self.list.hit_row(rows, x, y, design)
            }
            Mode::Confirm(_, confirm) => confirm.hit(area, design, x, y),
            _ => None,
        }
    }

    fn keybar(&self) -> Option<&[KeyHint]> {
        Some(&self.keybar)
    }

    fn header(&self) -> Option<&Header> {
        Some(&self.header)
    }

    fn phase(&self) -> Option<&'static str> {
        Some(match &self.mode {
            Mode::List => "list",
            Mode::AllTools => "all",
            Mode::Power => "power",
            Mode::Confirm(..) => "confirm",
            Mode::Ask(_) => "ask",
            Mode::Answer(answer) => answer.phase(),
        })
    }

    fn allows_help_key(&self) -> bool {
        matches!(self.mode, Mode::List | Mode::AllTools) && self.filter.is_empty()
    }

    fn help_session_keys(&self) -> &[(&'static str, &'static str)] {
        &[
            ("Alt+Space", "open Hayato Menu"),
            ("Alt+/", "Help \u{00b7} Keys"),
            ("Alt+Shift+/", "Help \u{00b7} Manual"),
            ("Alt+O", "Settings"),
            ("Alt+Esc", "Power"),
        ]
    }

    fn needs_tick(&self) -> Option<Duration> {
        match &self.mode {
            Mode::Answer(answer) => answer.needs_tick(),
            Mode::List | Mode::AllTools if self.apps_rx.is_some() => {
                Some(Duration::from_millis(50))
            }
            _ => None,
        }
    }

    fn tick(&mut self) -> Outcome {
        let outcome = match &mut self.mode {
            Mode::Answer(answer) => answer.tick(),
            Mode::List | Mode::AllTools => {
                if self.poll_apps() && !self.filter.is_empty() {
                    self.rebuild_list();
                }
                Outcome::Continue
            }
            _ => Outcome::Continue,
        };
        self.refresh();
        outcome
    }
}

// ---------------------------------------------------------------------------
// The answer: a task while the agent works, a card when it has answered
// ---------------------------------------------------------------------------

/// What the answer window is showing: one running task, or the refusal that
/// replaced it. The agent and the question live in the task variant, so a
/// refusal cannot carry a task view or a question that belongs to one.
enum AnswerBody {
    Task {
        view: Box<TaskView>,
        agent: Agent,
        question: String,
    },
    Refused(String),
}

pub struct Answer {
    body: AnswerBody,
    /// The answer wrapped to the width it was last drawn at, and that width:
    /// rebuilt only when either changes, never per frame.
    wrapped: Vec<String>,
    wrapped_for: (u16, usize),
    scroll: usize,
    /// A transient line under the answer ("Copied to the clipboard"), not part
    /// of the body: it can appear while the task view is still on screen.
    message: Option<String>,
}

impl Answer {
    fn new(task: Task, agent: Agent, question: String) -> Self {
        Self {
            body: AnswerBody::Task {
                view: Box::new(TaskView::new(task)),
                agent,
                question,
            },
            wrapped: Vec::new(),
            wrapped_for: (0, 0),
            scroll: 0,
            message: None,
        }
    }

    fn refused(reason: &str) -> Self {
        Self {
            body: AnswerBody::Refused(reason.to_string()),
            wrapped: Vec::new(),
            wrapped_for: (0, 0),
            scroll: 0,
            message: None,
        }
    }

    fn task(&self) -> Option<&TaskView> {
        match &self.body {
            AnswerBody::Task { view, .. } => Some(view.as_ref()),
            AnswerBody::Refused(_) => None,
        }
    }

    fn task_mut(&mut self) -> Option<&mut TaskView> {
        match &mut self.body {
            AnswerBody::Task { view, .. } => Some(view.as_mut()),
            AnswerBody::Refused(_) => None,
        }
    }

    fn state(&self) -> Option<TaskState> {
        self.task().map(|view| view.task().state)
    }

    fn running(&self) -> bool {
        matches!(self.state(), Some(TaskState::Queued | TaskState::Running))
    }

    /// The answer's text: the task's log, which is what `hayato --ask-run`
    /// printed - the answer, one line per line.
    fn text(&self) -> String {
        self.task()
            .map(|view| view.task().log.lines().join("\n"))
            .unwrap_or_default()
    }

    /// The agent's own error line, without the task protocol's `ERROR:` mark.
    fn error(&self) -> String {
        let task = self.task().map(|view| view.task());
        task.and_then(|t| t.error_line.clone())
            .map(|line| line.trim_start_matches("ERROR:").trim().to_string())
            .or_else(|| task.and_then(|t| t.result.clone()))
            .unwrap_or_else(|| "the question did not get an answer".to_string())
    }

    fn status(&self) -> String {
        match &self.body {
            AnswerBody::Refused(_) => "refused".to_string(),
            AnswerBody::Task { agent, .. } => match self.state() {
                Some(TaskState::Done) => "answered".to_string(),
                Some(TaskState::Failed | TaskState::DidNotFinish) => "failed".to_string(),
                Some(TaskState::Stopped) => "stopped".to_string(),
                _ => format!("{} is answering", agent.name()),
            },
        }
    }

    fn phase(&self) -> &'static str {
        match &self.body {
            AnswerBody::Refused(_) => "answer-refused",
            AnswerBody::Task { .. } => match self.state() {
                Some(TaskState::Queued | TaskState::Running) => "answer-running",
                Some(TaskState::Done) => "answer-done",
                Some(TaskState::Failed | TaskState::DidNotFinish) => "answer-failed",
                Some(TaskState::Stopped) => "answer-stopped",
                None => "answer",
            },
        }
    }

    fn keys(&self) -> Vec<(&'static str, &'static str)> {
        if self.running() {
            vec![("s", "stop"), ("Esc", "stop and close")]
        } else if self.state() == Some(TaskState::Done) {
            vec![
                ("c/^Y", "copy"),
                ("\u{2191}\u{2193}", "scroll"),
                ("Esc", "close"),
            ]
        } else {
            vec![("Esc", "close")]
        }
    }

    fn needs_tick(&self) -> Option<Duration> {
        self.running().then_some(Duration::from_millis(100))
    }

    /// The viewer polls the runner's record: the task may still be `Queued`
    /// when the window draws first, which `TaskView` alone would never poll.
    fn tick(&mut self) -> Outcome {
        if let Some(view) = self.task_mut() {
            match view.task().state {
                TaskState::Queued => {
                    let _ = view.task_mut().reload();
                }
                TaskState::Running => {
                    let _ = view.tick();
                }
                _ => {}
            }
        }
        Outcome::Continue
    }

    fn key(&mut self, key: KeyEvent, design: &Design) -> Outcome {
        if self.running() {
            return match key.code {
                // Closing the window while the agent works stops it: the runner
                // forwards the stop, and `--ask-run` kills the agent's group.
                KeyCode::Esc | KeyCode::Char('q') => {
                    if let Some(view) = self.task() {
                        view.task().request_stop();
                    }
                    Outcome::Done(ESCAPE)
                }
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    if let Some(view) = self.task() {
                        view.task().request_stop();
                    }
                    Outcome::Done(ESCAPE)
                }
                _ => match self.task_mut() {
                    Some(view) => view.key(key, design),
                    None => Outcome::Continue,
                },
            };
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let plain = !ctrl && !alt;
        match key.code {
            KeyCode::Esc => Outcome::Done(if self.state() == Some(TaskState::Done) {
                OK
            } else {
                ESCAPE
            }),
            KeyCode::Char('q') if plain => {
                Outcome::Done(if self.state() == Some(TaskState::Done) {
                    OK
                } else {
                    ESCAPE
                })
            }
            KeyCode::Char('c' | 'y')
                if ((plain && key.code == KeyCode::Char('c'))
                    || (ctrl && !alt && key.code == KeyCode::Char('y')))
                    && self.state() == Some(TaskState::Done) =>
            {
                self.message = Some(match hayato_ui::card::copy_to_clipboard(&self.text()) {
                    Ok(()) => "Copied to the clipboard".to_string(),
                    Err(_) => "Could not copy: wl-copy did not take it".to_string(),
                });
                Outcome::Continue
            }
            KeyCode::Up => {
                self.scroll = self.scroll.saturating_sub(1);
                Outcome::Continue
            }
            KeyCode::Char('k') if plain => {
                self.scroll = self.scroll.saturating_sub(1);
                Outcome::Continue
            }
            KeyCode::Char('p') if ctrl && !alt => {
                self.scroll = self.scroll.saturating_sub(1);
                Outcome::Continue
            }
            KeyCode::Down => {
                self.scroll = (self.scroll + 1).min(self.wrapped.len().saturating_sub(1));
                Outcome::Continue
            }
            KeyCode::Char('j') if plain => {
                self.scroll = (self.scroll + 1).min(self.wrapped.len().saturating_sub(1));
                Outcome::Continue
            }
            KeyCode::Char('n') if ctrl && !alt => {
                self.scroll = (self.scroll + 1).min(self.wrapped.len().saturating_sub(1));
                Outcome::Continue
            }
            KeyCode::PageUp => {
                self.scroll = self.scroll.saturating_sub(10);
                Outcome::Continue
            }
            KeyCode::PageDown => {
                self.scroll = (self.scroll + 10).min(self.wrapped.len().saturating_sub(1));
                Outcome::Continue
            }
            KeyCode::Home => {
                self.scroll = 0;
                Outcome::Continue
            }
            _ => Outcome::Continue,
        }
    }

    fn draw(&mut self, ctx: &mut BodyCtx) {
        if let AnswerBody::Refused(reason) = &self.body {
            hayato_ui::draw_failure(ctx.buf, ctx.area, ctx.design, "Nothing was asked", reason);
            return;
        }
        if self.running() {
            if let Some(view) = self.task_mut() {
                view.draw(ctx);
            }
            return;
        }
        let failed = self.state() != Some(TaskState::Done);
        let (agent, question) = match &self.body {
            AnswerBody::Task {
                agent, question, ..
            } => (agent, question),
            AnswerBody::Refused(_) => return,
        };
        let title = agent.name();
        let inner = draw_card(ctx.buf, ctx.area, ctx.design, Some(title), true);
        let width = inner.width;
        if inner.height < 3 || width < 4 {
            return;
        }
        let mut y = inner.y;
        let question = format!("\u{203a} {question}");
        put_trunc(
            ctx.buf,
            inner.x,
            y,
            &question,
            width,
            ctx.design.style(TextStyle::Dim),
        );
        y += 2;
        if failed {
            let headline = match self.state() {
                Some(TaskState::Stopped) => "Stopped before it answered",
                _ => "No answer",
            };
            put_trunc(
                ctx.buf,
                inner.x,
                y,
                headline,
                width,
                ctx.design.style(TextStyle::Danger),
            );
            put_trunc(
                ctx.buf,
                inner.x,
                y + 1,
                &self.error(),
                width,
                ctx.design.style(TextStyle::Body),
            );
            return;
        }
        let text = self.text();
        if self.wrapped_for != (width, text.len()) {
            self.wrapped = wrap(&text, width as usize);
            self.wrapped_for = (width, text.len());
            self.scroll = self.scroll.min(self.wrapped.len().saturating_sub(1));
        }
        let bottom = inner
            .bottom()
            .saturating_sub(u16::from(self.message.is_some()));
        for line in self.wrapped.iter().skip(self.scroll) {
            if y >= bottom {
                break;
            }
            put(
                ctx.buf,
                inner.x,
                y,
                line,
                width,
                ctx.design.style(TextStyle::Body),
            );
            y += 1;
        }
        if let Some(message) = &self.message {
            put_trunc(
                ctx.buf,
                inner.x,
                inner.bottom().saturating_sub(1),
                message,
                width,
                ctx.design
                    .style(TextStyle::Body)
                    .fg(ctx.design.color(ColorRole::Ok)),
            );
        }
    }
}

/// Wrap `text` to `width` cells at spaces, keeping its own line breaks; a word
/// longer than the line is cut, never left to run off the card.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        let mut line_width = 0usize;
        for word in paragraph.split(' ') {
            let mut word = word.to_string();
            let mut word_width = UnicodeWidthStr::width(word.as_str());
            if line_width > 0 && line_width + 1 + word_width > width {
                out.push(std::mem::take(&mut line));
                line_width = 0;
            }
            while word_width > width {
                // Cut at the last character that fits.
                let mut cut = 0;
                let mut cells = 0;
                for (index, ch) in word.char_indices() {
                    let w = UnicodeWidthStr::width(ch.encode_utf8(&mut [0; 4]) as &str);
                    if cells + w > width {
                        break;
                    }
                    cells += w;
                    cut = index + ch.len_utf8();
                }
                // A character wider than the whole line (a CJK glyph or an
                // emoji at width 1) still has to leave, or the loop never ends.
                if cut == 0 {
                    cut = word.chars().next().map_or(word.len(), char::len_utf8);
                }
                if !line.is_empty() {
                    out.push(std::mem::take(&mut line));
                    line_width = 0;
                }
                out.push(word[..cut].to_string());
                word = word[cut..].to_string();
                word_width = UnicodeWidthStr::width(word.as_str());
            }
            if line_width > 0 {
                line.push(' ');
                line_width += 1;
            }
            line.push_str(&word);
            line_width += word_width;
        }
        out.push(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_ends_on_a_wide_character_narrower_than_the_line_allows() {
        assert_eq!(
            wrap("\u{4e2d}\u{6587}", 1),
            vec!["\u{4e2d}", "\u{6587}", ""]
        );
        assert_eq!(wrap("a\u{1f600}b", 1), vec!["a", "\u{1f600}", "b"]);
    }

    #[test]
    fn wrap_breaks_at_spaces_and_keeps_paragraphs() {
        assert_eq!(
            wrap("one two three four\n\nfive", 9),
            vec!["one two", "three", "four", "", "five"]
        );
        assert_eq!(wrap("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
        for line in wrap(&"word ".repeat(200), 37) {
            assert!(UnicodeWidthStr::width(line.as_str()) <= 37, "{line:?}");
        }
    }
}
