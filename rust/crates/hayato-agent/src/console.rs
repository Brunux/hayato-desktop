//! Local-Model Agent Console (`hayato agent-console`, drop-down `hayato-quake`).
//!
//! Editorial command deck + live telemetry rail for local Qwen models
//! (`Qwen3.5-0.8B` and `Qwen3-1.7B` via managed `llama-server` on `127.0.0.1`)
//! with in-process `hayato-mcp` desktop tools and gated local workspace ops.

use crate::{AgentHost, NoopHost};

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use hayato_ui::widgets::{
    BRAILLE_SPINNER, draw_card, draw_card_with, draw_gauge, draw_scrollbar, put, put_trunc,
};
use hayato_ui::{
    BodyCtx, ColorRole, Design, Glyph, Header, Input, KeyHint, ListState, Outcome, Row, Screen,
    TextStyle,
};
use ratatui::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEventKind,
};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use serde_json::{Value, json};

use crate::engine::{
    DEFAULT_MODEL_SLUG, LlamaServerHandle, LocalModelSpec, ModelCatalogItem, StreamEvent,
    discover_models, fetch_model_blocking, model_catalog, stream_chat_completion,
};
use crate::tools::{
    ParsedToolCall, ToolCatalogEntry, ToolExecResult, ToolOrigin, ToolTier, catalog, classify,
    estimate_base_tokens, execute_tool, format_args_preview, is_destructive_call, mcp_tier_counts,
    openai_tools_for_prompt,
};
use hayato_ui::DUAL_PANE_MIN_WIDTH;
use hayato_ui::launch::have_cmd as have;

const HIT_TOOL_CARD_BASE: usize = 10_000;
const HIT_APPROVE_BASE: usize = 20_000;
const HIT_STARTER_BASE: usize = 25_000;
const HIT_UNAVAIL_BASE: usize = 26_000;
const HIT_MODEL_BADGE: usize = 30_001;
const HIT_TOOLS_BADGE: usize = 30_002;
const HIT_COMPOSER: usize = 30_003;
const HIT_HEIGHT_TOGGLE: usize = 30_004;
const HIT_SCROLL_LATEST: usize = 30_005;

const STARTER_PROMPTS: [(&str, &str); 4] = [
    (
        "Check RAM, battery, and active theme",
        "desktop_status · read · mcp",
    ),
    (
        "Summarize files in this workspace",
        "list_dir · read · local",
    ),
    ("List available desktop themes", "theme_list · read · mcp"),
    (
        "Check disk usage in workspace",
        "shell_exec · confirm · local",
    ),
];

const SLASH_COMMANDS: [(&str, &str); 8] = [
    ("/model", "switch or fetch model"),
    ("/tools", "inspect MCP & workspace tools"),
    ("/clear", "new session"),
    ("/cwd", "change directory"),
    ("/copy", "copy last reply"),
    ("/tall", "expand sheet to 88%"),
    ("/peek", "return sheet to 60%"),
    ("/quit", "stop engine & exit"),
];

const MAX_TOOL_RETRIES: u8 = 2;

const SYSTEM_PROMPT: &str = "\
You are Hayato's local on-device desktop assistant running inside the Quake console. \
Be concise, accurate, and direct. You have access to Hayato desktop MCP tools (read/act/propose), \
workspace tools (read_file, list_dir, grep_files, shell_exec, write_file), \
and public internet tools (web_search, web_fetch). \
Use tools when needed to answer with real facts instead of guessing.";

/// Focus inside `Phase::Ready`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadyFocus {
    Composer,
    Transcript,
}

/// Decision choice inside `Phase::ApproveTool` (`Deny` is always default!).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalChoice {
    Deny = 0,
    AllowOnce = 1,
    AllowSession = 2,
}

impl ApprovalChoice {
    fn next(self) -> Self {
        match self {
            Self::Deny => Self::AllowOnce,
            Self::AllowOnce => Self::AllowSession,
            Self::AllowSession => Self::Deny,
        }
    }

    fn prev(self) -> Self {
        match self {
            Self::Deny => Self::AllowSession,
            Self::AllowOnce => Self::Deny,
            Self::AllowSession => Self::AllowOnce,
        }
    }
}

/// Visual state of an inline tool-call card in the transcript.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolCardState {
    Running { attempt: u8 },
    AwaitingApproval,
    Succeeded { elapsed_ms: u64 },
    Failed { elapsed_ms: u64 },
    Denied,
}

/// One inline tool-call entry rendered in the transcript.
#[derive(Clone, Debug)]
pub struct ToolCard {
    pub id: String,
    pub name: String,
    pub origin: ToolOrigin,
    pub tier: ToolTier,
    pub args_preview: String,
    pub summary: String,
    pub output: String,
    pub state: ToolCardState,
    pub expanded: bool,
}

/// One item in the editorial transcript stream.
#[derive(Clone, Debug)]
pub enum TranscriptItem {
    User(String),
    Assistant(String),
    Tool(ToolCard),
    Notice(String),
}

/// Pre-wrapped visual line for zero-alloc rendering in `draw()`.
#[derive(Clone, Debug)]
struct CachedLine {
    text: String,
    /// Optional byte length of a leading speaker tag (`you `, `qwen`) styled
    /// in bold accent while the remainder renders uniformly in `TextStyle::Body`.
    prefix_len: u8,
    kind: LineKind,
    /// Optional tool card index for mouse click expand/collapse.
    tool_idx: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LineKind {
    UserHeader,
    AssistantHeader,
    Body,
    Muted,
    ToolRunning,
    ToolOk,
    ToolWarn,
    ToolDanger,
    ToolBody,
}

/// Single source of truth for the Agent Console UI & execution state.
pub enum Phase {
    Booting {
        detail: String,
        started_at: Instant,
    },
    FetchingModel {
        slug: String,
        display_name: String,
        approx_mb: u64,
        started_at: Instant,
    },
    Unavailable {
        summary: String,
        detail: String,
        can_fetch: bool,
        selected_action: usize,
    },
    Ready {
        focus: ReadyFocus,
    },
    Streaming {
        assistant_idx: usize,
        started_at: Instant,
        first_token_ms: Option<u32>,
        tokens_generated: u32,
        abort: Arc<AtomicBool>,
    },
    RunningTool {
        tool_idx: usize,
        call: ParsedToolCall,
        attempt: u8,
        started_at: Instant,
        abort: Arc<AtomicBool>,
    },
    ApproveTool {
        tool_idx: usize,
        call: ParsedToolCall,
        destructive: bool,
        selected: ApprovalChoice,
    },
    ModelPicker {
        list: ListState,
        models: Vec<ModelCatalogItem>,
    },
    ToolsDrawer {
        list: ListState,
        entries: Vec<ToolCatalogEntry>,
    },
    Dictating {
        started_at: Instant,
        wav_path: PathBuf,
        child: std::process::Child,
    },
    Transcribing {
        started_at: Instant,
    },
}

impl Phase {
    pub const fn slug(&self) -> &'static str {
        match self {
            Self::Booting { .. } => "booting",
            Self::FetchingModel { .. } => "fetching_model",
            Self::Unavailable { .. } => "unavailable",
            Self::Ready { .. } => "ready",
            Self::Streaming { .. } => "streaming",
            Self::RunningTool { .. } => "running_tool",
            Self::ApproveTool { .. } => "approve_tool",
            Self::ModelPicker { .. } => "model_picker",
            Self::ToolsDrawer { .. } => "tools_drawer",
            Self::Dictating { .. } => "dictating",
            Self::Transcribing { .. } => "transcribing",
        }
    }
}

struct LayoutBoxes {
    wide: bool,
    transcript: Rect,
    rail: Option<Rect>,
    telemetry_strip: Option<Rect>,
    bottom: Rect,
}

/// The local-model agent harness screen.
pub struct AgentConsoleScreen {
    host: Arc<dyn AgentHost>,
    quake_mode: bool,
    cwd: PathBuf,
    models: Vec<LocalModelSpec>,
    active_model: Option<LocalModelSpec>,
    server: Option<LlamaServerHandle>,
    boot_rx: Option<Receiver<Result<LlamaServerHandle, String>>>,
    boot_abort: Option<Arc<AtomicBool>>,
    fetch_rx: Option<Receiver<Result<LocalModelSpec, String>>>,
    dictate_rx: Option<Receiver<Result<String, String>>>,
    stream_rx: Option<Receiver<StreamEvent>>,
    tool_rx: Option<Receiver<ToolExecResult>>,
    pending_calls: VecDeque<ParsedToolCall>,
    session_grants: BTreeSet<String>,
    messages: Vec<Value>,
    transcript: Vec<TranscriptItem>,
    cached_lines: Vec<CachedLine>,
    cached_width: u16,
    cache_dirty: bool,
    scroll: usize,
    auto_follow: bool,
    selected_tool: Option<usize>,
    input: Input,
    prompt_history: Vec<String>,
    history_cursor: Option<usize>,
    show_rail: bool,
    sheet_tall: bool,
    wide_keybar: bool,
    last_tok_per_sec: f32,
    last_ttft_ms: Option<u32>,
    used_tokens: u32,
    ctx_tokens: u32,
    tool_retries_used: u8,
    spinner_tick: usize,
    status_toast: Option<String>,
    phase: Phase,
    header: Header,
    keybar: Vec<KeyHint>,
    hit_rects: RefCell<Vec<(usize, Rect)>>,
    transcript_height: Cell<u16>,
    snapshot_mode: bool,
}

impl Drop for AgentConsoleScreen {
    fn drop(&mut self) {
        if let Some(abort) = self.boot_abort.take() {
            abort.store(true, Ordering::Relaxed);
        }
        if let Phase::Dictating {
            wav_path,
            mut child,
            ..
        } = std::mem::replace(
            &mut self.phase,
            Phase::Ready {
                focus: ReadyFocus::Composer,
            },
        ) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&wav_path);
        }
    }
}

impl AgentConsoleScreen {
    /// Interactive console screen backed by local GGUF models and `llama-server`.
    pub fn new(quake_mode: bool, host: Arc<dyn AgentHost>) -> Self {
        let cwd = std::env::current_dir().unwrap_or_else(|_| {
            std::env::var("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("/"))
        });
        let models = discover_models();
        let active_model = models.first().cloned();
        let ctx_tokens = active_model.as_ref().map_or(4096, |m| m.ctx_tokens);
        let base_tokens = estimate_base_tokens(SYSTEM_PROMPT, &openai_tools_for_prompt(""));
        let sheet_tall = quake_mode && host.quake_is_tall();
        let mut screen = Self {
            host,
            quake_mode,
            cwd,
            models,
            active_model,
            server: None,
            boot_rx: None,
            boot_abort: None,
            fetch_rx: None,
            dictate_rx: None,
            stream_rx: None,
            tool_rx: None,
            pending_calls: VecDeque::new(),
            session_grants: BTreeSet::new(),
            messages: vec![json!({"role": "system", "content": SYSTEM_PROMPT})],
            transcript: Vec::new(),
            cached_lines: Vec::new(),
            cached_width: 0,
            cache_dirty: true,
            scroll: 0,
            auto_follow: true,
            selected_tool: None,
            input: Input::new(),
            prompt_history: Vec::new(),
            history_cursor: None,
            show_rail: true,
            sheet_tall,
            wide_keybar: true,
            last_tok_per_sec: 0.0,
            last_ttft_ms: None,
            used_tokens: base_tokens,
            ctx_tokens,
            tool_retries_used: 0,
            spinner_tick: 0,
            status_toast: None,
            phase: Phase::Booting {
                detail: "Starting local inference engine…".into(),
                started_at: Instant::now(),
            },
            header: Header::new("Hayato").subtitle("Agent Console"),
            keybar: Vec::new(),
            hit_rects: RefCell::new(Vec::new()),
            transcript_height: Cell::new(14),
            snapshot_mode: false,
        };
        screen.start_boot();
        screen.sync_chrome();
        screen
    }

    /// Deterministic fixture for golden snapshot tests (never spawns `llama-server`).
    pub fn for_snapshot() -> Self {
        let model = LocalModelSpec {
            display_name: "Qwen3.5-0.8B".into(),
            quant: "Q4_K_M".into(),
            path: PathBuf::from("/home/brunux/.local/share/hayato/models/qwen3.5-0.8b-Q4_K_M.gguf"),
            size_mb: 517,
            ctx_tokens: 4096,
        };
        let mut screen = Self {
            host: Arc::new(NoopHost),
            quake_mode: true,
            cwd: PathBuf::from("/home/brunux/Work"),
            models: vec![model.clone()],
            active_model: Some(model),
            server: None,
            boot_rx: None,
            boot_abort: None,
            fetch_rx: None,
            dictate_rx: None,
            stream_rx: None,
            tool_rx: None,
            pending_calls: VecDeque::new(),
            session_grants: BTreeSet::new(),
            messages: vec![json!({"role": "system", "content": SYSTEM_PROMPT})],
            transcript: vec![
                TranscriptItem::User("check memory and tell me which theme is active".into()),
                TranscriptItem::Tool(ToolCard {
                    id: "call_1".into(),
                    name: "desktop_status".into(),
                    origin: ToolOrigin::Mcp,
                    tier: ToolTier::Read,
                    args_preview: "no arguments".into(),
                    summary: "ram 1.4 / 3.8 GiB (37%) · swap 0% · bat 82% · theme: obsidian".into(),
                    output: "ram 1.4 / 3.8 GiB (37%)\ntheme: obsidian".into(),
                    state: ToolCardState::Succeeded { elapsed_ms: 12 },
                    expanded: false,
                }),
                TranscriptItem::Assistant(
                    "Memory is healthy at 1.4 / 3.8 GiB (37%) with 0% swap. Battery is 82% and the active theme is Obsidian."
                        .into(),
                ),
            ],
            cached_lines: Vec::new(),
            cached_width: 0,
            cache_dirty: true,
            scroll: 0,
            auto_follow: true,
            selected_tool: None,
            input: Input::new(),
            prompt_history: Vec::new(),
            history_cursor: None,
            show_rail: true,
            sheet_tall: false,
            wide_keybar: true,
            last_tok_per_sec: 18.4,
            last_ttft_ms: Some(310),
            used_tokens: 1180,
            ctx_tokens: 4096,
            tool_retries_used: 0,
            spinner_tick: 0,
            status_toast: None,
            phase: Phase::Ready {
                focus: ReadyFocus::Composer,
            },
            header: Header::new("Hayato").subtitle("Agent Console"),
            keybar: Vec::new(),
            hit_rects: RefCell::new(Vec::new()),
            transcript_height: Cell::new(14),
            snapshot_mode: true,
        };
        screen.sync_chrome();
        screen
    }

    fn start_boot(&mut self) {
        if self.snapshot_mode {
            return;
        }
        if let Some(abort) = self.boot_abort.take() {
            abort.store(true, Ordering::Relaxed);
        }
        self.server = None;
        self.models = discover_models();
        if self.active_model.is_none() {
            self.active_model = self.models.first().cloned();
        }
        let Some(model) = self.active_model.clone() else {
            self.phase = Phase::Unavailable {
                summary: "Qwen3.5-0.8B (default model) is not downloaded yet".into(),
                detail: "Press Enter to download Qwen3.5-0.8B Q4_K_M (517 MB, SHA256 verified), or press ^M to choose another model (e.g. Qwen3-1.7B).".into(),
                can_fetch: true,
                selected_action: 0,
            };
            self.sync_chrome();
            return;
        };
        self.ctx_tokens = model.ctx_tokens;
        let abort = Arc::new(AtomicBool::new(false));
        let abort_bg = Arc::clone(&abort);
        let (tx, rx) = mpsc::channel();
        let label = model.short_label();
        let _ = std::thread::Builder::new()
            .name("hayato-llm-boot".into())
            .spawn(move || {
                let res = LlamaServerHandle::start(&model, &abort_bg);
                let _ = tx.send(res);
            });
        self.boot_rx = Some(rx);
        self.boot_abort = Some(abort);
        self.phase = Phase::Booting {
            detail: format!("Starting llama-server ({label}) on 4 big cores…"),
            started_at: Instant::now(),
        };
        self.sync_chrome();
    }

    fn display_cwd(&self) -> String {
        let s = self.cwd.to_string_lossy().into_owned();
        if let Ok(home) = std::env::var("HOME")
            && let Some(rest) = s.strip_prefix(&home)
        {
            return if rest.is_empty() {
                "~".to_string()
            } else {
                format!("~{rest}")
            };
        }
        s
    }

    fn model_label(&self) -> String {
        self.active_model
            .as_ref()
            .map(|m| m.display_name.clone())
            .unwrap_or_else(|| "no model".into())
    }

    fn sheet_pct(&self) -> u32 {
        let (peek, tall) = self.host.quake_heights();
        u32::from(if self.sheet_tall { tall } else { peek })
    }

    fn toggle_sheet_height(&mut self, target_tall: Option<bool>) {
        if !self.quake_mode {
            return;
        }
        let next_tall = target_tall.unwrap_or(!self.sheet_tall);
        self.sheet_tall = next_tall;
        if !self.snapshot_mode {
            self.host.quake_apply_height(next_tall);
        }
        self.status_toast = Some(format!(
            "Quake sheet: {}",
            if next_tall { "tall" } else { "peek" }
        ));
        self.sync_chrome();
    }

    fn sync_keybar(&mut self) {
        let way_out = if self.quake_mode { "hide" } else { "close" };
        let sheet_verb = if self.sheet_tall { "peek" } else { "tall" };
        self.keybar = match &self.phase {
            Phase::Booting { .. } => vec![KeyHint::new("^C", "stop"), KeyHint::new("Esc", way_out)],
            Phase::FetchingModel { .. } => {
                vec![KeyHint::new("^C", "cancel"), KeyHint::new("Esc", way_out)]
            }
            Phase::Unavailable { can_fetch, .. } => {
                let mut hints = Vec::new();
                if *can_fetch {
                    hints.push(KeyHint::new("Enter", "download 0.8B"));
                } else {
                    hints.push(KeyHint::new("Enter", "run"));
                }
                hints.push(KeyHint::new("^M", "model"));
                hints.push(KeyHint::new("^R", "reload"));
                hints.push(KeyHint::new("^Q", "quit"));
                hints.push(KeyHint::new("Esc", way_out));
                hints
            }
            Phase::Ready { .. } => {
                let mut hints = vec![
                    KeyHint::new("^D", "dictate"),
                    KeyHint::new("^M", "model"),
                    KeyHint::new("^T", "tools"),
                ];
                if self.quake_mode {
                    hints.push(KeyHint::new("^X", sheet_verb));
                }
                if self.wide_keybar {
                    hints.push(KeyHint::new("^B", "rail"));
                }
                hints.extend([
                    KeyHint::new("^Y", "copy"),
                    KeyHint::new("^L", "clear"),
                    KeyHint::new("^R", "reload"),
                    KeyHint::new("^Q", "quit"),
                    KeyHint::new("Esc", way_out),
                ]);
                hints
            }
            Phase::Streaming { .. } | Phase::RunningTool { .. } => {
                let mut hints = vec![KeyHint::new("^C", "stop")];
                if self.quake_mode {
                    hints.push(KeyHint::new("^X", sheet_verb));
                }
                if self.wide_keybar {
                    hints.push(KeyHint::new("^B", "rail"));
                }
                hints.extend([KeyHint::new("↑↓", "scroll"), KeyHint::new("Esc", "stop")]);
                hints
            }
            Phase::Dictating { .. } => vec![
                KeyHint::new("Enter", "transcribe"),
                KeyHint::new("^D", "transcribe"),
                KeyHint::new("Esc", "cancel"),
            ],
            Phase::Transcribing { .. } => vec![KeyHint::new("Esc", "cancel")],
            Phase::ApproveTool { .. } => vec![
                KeyHint::new("n", "deny"),
                KeyHint::new("y", "allow once"),
                KeyHint::new("a", "allow session"),
                KeyHint::new("←/→", "choose"),
                KeyHint::new("Esc", "deny"),
            ],
            Phase::ModelPicker { .. } => vec![
                KeyHint::new("Enter", "use / fetch"),
                KeyHint::new("↑↓", "select"),
                KeyHint::new("Esc", "back"),
            ],
            Phase::ToolsDrawer { .. } => {
                vec![KeyHint::new("↑↓", "browse"), KeyHint::new("Esc", "back")]
            }
        };
    }

    fn sync_chrome(&mut self) {
        let model = self.model_label();
        let cwd = self.display_cwd();
        let pct = self.sheet_pct();
        let status = match &self.phase {
            Phase::Booting { started_at, .. } => {
                let spin = BRAILLE_SPINNER[self.spinner_tick % BRAILLE_SPINNER.len()];
                format!(
                    "{spin} starting · {model} ({}s)",
                    started_at.elapsed().as_secs()
                )
            }
            Phase::FetchingModel {
                display_name,
                started_at,
                ..
            } => {
                let spin = BRAILLE_SPINNER[self.spinner_tick % BRAILLE_SPINNER.len()];
                format!(
                    "{spin} downloading {display_name} ({}s)",
                    started_at.elapsed().as_secs()
                )
            }
            Phase::Unavailable { .. } => "local model setup".into(),
            Phase::Ready { .. } => {
                if self.quake_mode {
                    format!("\u{25cf} ready · {pct}% · {cwd}")
                } else {
                    format!("\u{25cf} ready · {cwd}")
                }
            }
            Phase::Streaming { .. } => {
                let spin = BRAILLE_SPINNER[self.spinner_tick % BRAILLE_SPINNER.len()];
                if self.last_tok_per_sec > 0.1 {
                    format!("{spin} streaming · {:.1} t/s", self.last_tok_per_sec)
                } else {
                    format!("{spin} streaming · {model}")
                }
            }
            Phase::RunningTool { call, attempt, .. } => {
                let spin = BRAILLE_SPINNER[self.spinner_tick % BRAILLE_SPINNER.len()];
                if *attempt > 1 {
                    format!(
                        "{spin} retrying {attempt}/{MAX_TOOL_RETRIES} · {}",
                        call.name
                    )
                } else {
                    format!("{spin} running {}", call.name)
                }
            }
            Phase::ApproveTool { .. } => format!("approval required · {cwd}"),
            Phase::ModelPicker { .. } => "select or download local model".into(),
            Phase::ToolsDrawer { .. } => "MCP & workspace tools".into(),
            Phase::Dictating { started_at, .. } => {
                format!(
                    "\u{25cf} recording voice ({:.1} s)",
                    started_at.elapsed().as_secs_f32()
                )
            }
            Phase::Transcribing { .. } => {
                let spin = BRAILLE_SPINNER[self.spinner_tick % BRAILLE_SPINNER.len()];
                format!("{spin} transcribing speech…")
            }
        };
        self.header = Header::new("Hayato")
            .subtitle("Agent Console")
            .status(status);
        self.sync_keybar();
    }

    fn compute_layout(&self, area: Rect) -> LayoutBoxes {
        let wide = area.width >= DUAL_PANE_MIN_WIDTH && self.show_rail;
        let slash_active =
            matches!(self.phase, Phase::Ready { .. }) && self.input.text().starts_with('/');
        let bottom_h: u16 = match &self.phase {
            Phase::ApproveTool { .. } => 5.min(area.height),
            _ => 3.min(area.height),
        };
        let strip_h: u16 = if matches!(self.phase, Phase::ApproveTool { .. }) {
            0
        } else if !wide || slash_active {
            1
        } else {
            0
        };
        let top_h = area.height.saturating_sub(bottom_h + strip_h);
        let (transcript, rail) = if wide {
            let rail_w = ((area.width as usize * 30) / 100).clamp(28, 44) as u16;
            let left_w = area.width.saturating_sub(rail_w + 1);
            (
                Rect::new(area.x, area.y, left_w, top_h),
                Some(Rect::new(area.x + left_w + 1, area.y, rail_w, top_h)),
            )
        } else {
            (Rect::new(area.x, area.y, area.width, top_h), None)
        };
        let telemetry_strip = if strip_h > 0 {
            Some(Rect::new(area.x, area.y + top_h, area.width, 1))
        } else {
            None
        };
        let bottom = Rect::new(area.x, area.y + top_h + strip_h, area.width, bottom_h);
        LayoutBoxes {
            wide,
            transcript,
            rail,
            telemetry_strip,
            bottom,
        }
    }

    fn rebuild_line_cache(&mut self, inner_w: u16) {
        let w = inner_w.max(20) as usize;
        self.cached_lines.clear();
        self.cached_width = inner_w;
        self.cache_dirty = false;

        if self.transcript.is_empty() {
            // Empty-state Launchpad is drawn directly in `draw()` so clickable
            // starter prompt chips scale with `design.row_stride()` and register
            // exact mouse/touch hit rects.
            return;
        }

        for (idx, item) in self.transcript.iter().enumerate() {
            match item {
                TranscriptItem::User(text) => {
                    for (li, line) in wrap_text(text, w.saturating_sub(6)).into_iter().enumerate() {
                        if li == 0 {
                            self.cached_lines.push(CachedLine {
                                text: format!("you   {line}"),
                                prefix_len: 6,
                                kind: LineKind::UserHeader,
                                tool_idx: None,
                            });
                        } else {
                            self.cached_lines.push(CachedLine {
                                text: format!("      {line}"),
                                prefix_len: 0,
                                kind: LineKind::Body,
                                tool_idx: None,
                            });
                        }
                    }
                    self.cached_lines.push(CachedLine {
                        text: String::new(),
                        prefix_len: 0,
                        kind: LineKind::Body,
                        tool_idx: None,
                    });
                }
                TranscriptItem::Assistant(text) => {
                    let body = if text.is_empty() {
                        "…"
                    } else {
                        text.as_str()
                    };
                    for (li, line) in wrap_text(body, w.saturating_sub(6)).into_iter().enumerate() {
                        if li == 0 {
                            self.cached_lines.push(CachedLine {
                                text: format!("qwen  {line}"),
                                prefix_len: 6,
                                kind: LineKind::AssistantHeader,
                                tool_idx: None,
                            });
                        } else {
                            self.cached_lines.push(CachedLine {
                                text: format!("      {line}"),
                                prefix_len: 0,
                                kind: LineKind::Body,
                                tool_idx: None,
                            });
                        }
                    }
                    self.cached_lines.push(CachedLine {
                        text: String::new(),
                        prefix_len: 0,
                        kind: LineKind::Body,
                        tool_idx: None,
                    });
                }
                TranscriptItem::Tool(card) => {
                    let (glyph, status, kind) = match card.state {
                        ToolCardState::Running { attempt } => {
                            let sp = BRAILLE_SPINNER[self.spinner_tick % BRAILLE_SPINNER.len()];
                            let st = if attempt > 1 {
                                format!("retrying {attempt}/{MAX_TOOL_RETRIES}")
                            } else {
                                "running".into()
                            };
                            (sp, st, LineKind::ToolRunning)
                        }
                        ToolCardState::AwaitingApproval => {
                            ("⚠", "awaiting approval".into(), LineKind::ToolWarn)
                        }
                        ToolCardState::Succeeded { elapsed_ms } => {
                            ("✓", format!("{elapsed_ms} ms"), LineKind::ToolOk)
                        }
                        ToolCardState::Failed { elapsed_ms } => (
                            "✗",
                            format!("failed · {elapsed_ms} ms"),
                            LineKind::ToolDanger,
                        ),
                        ToolCardState::Denied => ("✗", "denied".into(), LineKind::ToolDanger),
                    };
                    let toggle = if card.expanded { "[▾]" } else { "[▸]" };
                    let sel = if self.selected_tool == Some(idx) {
                        "▍ "
                    } else {
                        "  "
                    };
                    self.cached_lines.push(CachedLine {
                        text: format!(
                            "{sel}{glyph} {}  {} · {} · {}  {toggle}",
                            card.name,
                            card.tier.label(),
                            card.origin.label(),
                            status
                        ),
                        prefix_len: 0,
                        kind,
                        tool_idx: Some(idx),
                    });
                    let summary_line = if card.summary.is_empty() {
                        card.args_preview.as_str()
                    } else {
                        card.summary.as_str()
                    };
                    self.cached_lines.push(CachedLine {
                        text: format!("    {summary_line}"),
                        prefix_len: 0,
                        kind: LineKind::ToolBody,
                        tool_idx: Some(idx),
                    });
                    if card.expanded && !card.output.is_empty() {
                        for out_line in card.output.lines().take(24) {
                            for wrapped in wrap_text(out_line, w.saturating_sub(6)) {
                                self.cached_lines.push(CachedLine {
                                    text: format!("    │ {wrapped}"),
                                    prefix_len: 0,
                                    kind: LineKind::Muted,
                                    tool_idx: Some(idx),
                                });
                            }
                        }
                    }
                    self.cached_lines.push(CachedLine {
                        text: String::new(),
                        prefix_len: 0,
                        kind: LineKind::Body,
                        tool_idx: None,
                    });
                }
                TranscriptItem::Notice(msg) => {
                    self.cached_lines.push(CachedLine {
                        text: format!("  · {msg}"),
                        prefix_len: 0,
                        kind: LineKind::Muted,
                        tool_idx: None,
                    });
                }
            }
        }
    }

    fn start_streaming(&mut self) {
        let Some(server) = &self.server else {
            self.status_toast = Some("llama-server is not running — press ^R to reload".into());
            return;
        };
        let addr = server.addr.clone();
        let messages = self.messages.clone();
        let last_user_prompt = self
            .transcript
            .iter()
            .rev()
            .find_map(|i| match i {
                TranscriptItem::User(u) => Some(u.as_str()),
                _ => None,
            })
            .unwrap_or("");
        let tools_json = openai_tools_for_prompt(last_user_prompt);
        let abort = Arc::new(AtomicBool::new(false));
        let abort_bg = Arc::clone(&abort);
        let (tx, rx) = mpsc::channel();

        let _ = std::thread::Builder::new()
            .name("hayato-llm-stream".into())
            .spawn(move || {
                stream_chat_completion(&addr, &messages, &tools_json, &tx, &abort_bg);
            });

        self.transcript
            .push(TranscriptItem::Assistant(String::new()));
        let assistant_idx = self.transcript.len() - 1;
        self.cache_dirty = true;
        self.auto_follow = true;
        self.stream_rx = Some(rx);
        self.phase = Phase::Streaming {
            assistant_idx,
            started_at: Instant::now(),
            first_token_ms: None,
            tokens_generated: 0,
            abort,
        };
        self.sync_chrome();
    }

    fn dispatch_next_tool_or_resume(&mut self) {
        let Some(call) = self.pending_calls.pop_front() else {
            self.start_streaming();
            return;
        };
        let (origin, tier) = classify(&call.name).unwrap_or((ToolOrigin::Local, ToolTier::Read));
        let args_preview = format_args_preview(&call.name, &call.arguments);
        let destructive = is_destructive_call(&call.name, &call.arguments);

        if tier.requires_approval() && !self.session_grants.contains(&call.name) {
            self.transcript.push(TranscriptItem::Tool(ToolCard {
                id: call.id.clone(),
                name: call.name.clone(),
                origin,
                tier,
                args_preview: args_preview.clone(),
                summary: args_preview,
                output: String::new(),
                state: ToolCardState::AwaitingApproval,
                expanded: false,
            }));
            let tool_idx = self.transcript.len() - 1;
            self.cache_dirty = true;
            self.auto_follow = true;
            self.phase = Phase::ApproveTool {
                tool_idx,
                call,
                destructive,
                selected: ApprovalChoice::Deny,
            };
            self.sync_chrome();
            return;
        }

        let attempt = self
            .tool_retries_used
            .saturating_add(1)
            .min(MAX_TOOL_RETRIES);
        self.transcript.push(TranscriptItem::Tool(ToolCard {
            id: call.id.clone(),
            name: call.name.clone(),
            origin,
            tier,
            args_preview: args_preview.clone(),
            summary: args_preview,
            output: String::new(),
            state: ToolCardState::Running { attempt },
            expanded: false,
        }));
        let tool_idx = self.transcript.len() - 1;
        self.cache_dirty = true;
        self.auto_follow = true;
        self.spawn_tool_execution(tool_idx, call, attempt);
    }

    fn spawn_tool_execution(&mut self, tool_idx: usize, call: ParsedToolCall, attempt: u8) {
        let abort = Arc::new(AtomicBool::new(false));
        let abort_bg = Arc::clone(&abort);
        let cwd = self.cwd.clone();
        let call_bg = call.clone();
        let (tx, rx) = mpsc::channel();
        let host_bg = Arc::clone(&self.host);
        let _ = std::thread::Builder::new()
            .name("hayato-tool-run".into())
            .spawn(move || {
                let res = execute_tool(&call_bg, &cwd, &abort_bg, host_bg.as_ref());
                let _ = tx.send(res);
            });
        self.tool_rx = Some(rx);
        self.phase = Phase::RunningTool {
            tool_idx,
            call,
            attempt,
            started_at: Instant::now(),
            abort,
        };
        self.sync_chrome();
    }

    fn submit_text(&mut self, text: String) -> Outcome {
        let text = text.trim().to_string();
        if text.is_empty() {
            return Outcome::Consumed;
        }
        self.input.clear();
        self.history_cursor = None;
        self.prompt_history.push(text.clone());

        if let Some(cmd) = text.strip_prefix('/') {
            return self.handle_slash_command(cmd.trim());
        }

        self.tool_retries_used = 0;
        self.transcript.push(TranscriptItem::User(text.clone()));
        self.messages.push(json!({"role": "user", "content": text}));
        self.used_tokens = self
            .used_tokens
            .saturating_add((text.len() as u32 / 4).max(1));
        self.cache_dirty = true;
        self.auto_follow = true;
        self.start_streaming();
        Outcome::Consumed
    }

    fn submit_prompt(&mut self) -> Outcome {
        let text = self.input.text().to_string();
        self.submit_text(text)
    }

    fn handle_slash_command(&mut self, cmd: &str) -> Outcome {
        let mut parts = cmd.splitn(2, char::is_whitespace);
        let verb = parts.next().unwrap_or("");
        let rest = parts.next().unwrap_or("").trim();
        match verb {
            "clear" | "new" => self.clear_session(),
            "model" => self.open_model_picker(),
            "tools" => self.open_tools_drawer(),
            "copy" => self.copy_last_reply(),
            "tall" => self.toggle_sheet_height(Some(true)),
            "peek" => self.toggle_sheet_height(Some(false)),
            "cwd" => {
                if rest.is_empty() {
                    self.transcript.push(TranscriptItem::Notice(format!(
                        "cwd: {}",
                        self.display_cwd()
                    )));
                } else {
                    let expanded = if let Some(tail) = rest.strip_prefix("~/") {
                        std::env::var("HOME")
                            .map(|h| PathBuf::from(h).join(tail))
                            .unwrap_or_else(|_| PathBuf::from(rest))
                    } else {
                        PathBuf::from(rest)
                    };
                    if expanded.is_dir() {
                        self.cwd = expanded;
                        self.transcript.push(TranscriptItem::Notice(format!(
                            "workspace changed to {}",
                            self.display_cwd()
                        )));
                        self.sync_chrome();
                    } else {
                        self.transcript.push(TranscriptItem::Notice(format!(
                            "not a directory: {}",
                            expanded.display()
                        )));
                    }
                }
                self.cache_dirty = true;
            }
            "quit" | "exit" => {
                self.server = None;
                return Outcome::Done(hayato_ui::app::exit::OK);
            }
            _ => {
                self.transcript.push(TranscriptItem::Notice(format!(
                    "Unknown command `/{verb}`. Available: /model /tools /clear /cwd /copy /tall /peek /quit"
                )));
                self.cache_dirty = true;
            }
        }
        Outcome::Consumed
    }

    fn autocomplete_slash(&mut self) -> bool {
        let raw = self.input.text().trim();
        if !raw.starts_with('/') || raw.contains(' ') {
            return false;
        }
        let needle = raw.to_ascii_lowercase();
        if let Some((cmd, _)) = SLASH_COMMANDS
            .iter()
            .find(|(c, _)| c.starts_with(&needle) && *c != needle)
        {
            let completed = if *cmd == "/cwd" {
                format!("{cmd} ")
            } else {
                (*cmd).to_string()
            };
            self.input = Input::with_text(completed);
            return true;
        }
        false
    }

    fn clear_session(&mut self) {
        self.messages = vec![json!({"role": "system", "content": SYSTEM_PROMPT})];
        self.transcript.clear();
        self.pending_calls.clear();
        self.used_tokens = estimate_base_tokens(SYSTEM_PROMPT, &openai_tools_for_prompt(""));
        self.tool_retries_used = 0;
        self.scroll = 0;
        self.auto_follow = true;
        self.selected_tool = None;
        self.cache_dirty = true;
        self.status_toast = Some("Started fresh session".into());
    }

    fn copy_last_reply(&mut self) {
        let content = self
            .selected_tool
            .and_then(|idx| match self.transcript.get(idx) {
                Some(TranscriptItem::Tool(c)) => Some(c.output.clone()),
                _ => None,
            })
            .or_else(|| {
                self.transcript.iter().rev().find_map(|item| match item {
                    TranscriptItem::Assistant(s) if !s.trim().is_empty() => Some(s.clone()),
                    _ => None,
                })
            });
        let Some(text) = content else {
            self.status_toast = Some("Nothing to copy yet".into());
            return;
        };
        let mut cmd = std::process::Command::new("wl-copy");
        cmd.stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        match cmd.spawn() {
            Ok(mut child) => {
                use std::io::Write;
                let wrote = child
                    .stdin
                    .take()
                    .is_some_and(|mut s| s.write_all(text.as_bytes()).is_ok());
                let ok = wrote && child.wait().is_ok_and(|st| st.success());
                self.status_toast = Some(if ok {
                    "Copied to clipboard".into()
                } else {
                    "Clipboard copy failed".into()
                });
            }
            Err(e) => {
                self.status_toast = Some(format!("wl-copy failed: {e}"));
            }
        }
    }

    fn start_fetch_model(&mut self, slug: String, display_name: String, approx_mb: u64) {
        if self.snapshot_mode {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let slug_bg = slug.clone();
        let _ = std::thread::Builder::new()
            .name("hayato-model-fetch".into())
            .spawn(move || {
                let _ = tx.send(fetch_model_blocking(&slug_bg));
            });
        self.fetch_rx = Some(rx);
        self.phase = Phase::FetchingModel {
            slug,
            display_name,
            approx_mb,
            started_at: Instant::now(),
        };
        self.sync_chrome();
    }

    fn start_dictation(&mut self) {
        if self.snapshot_mode {
            return;
        }
        let model = self.host.dictate_model_path();
        if !model.is_file() {
            self.status_toast =
                Some("Whisper model missing — run `dictate-model` (78 MB) once".into());
            return;
        }
        if !have("parecord") || !have("whisper-cli") {
            self.status_toast = Some("Dictation requires `parecord` and `whisper-cli`".into());
            return;
        }
        let base = hayato_ui::runtime::runtime_dir();
        let wav_path = base.join("hayato-agent-dictate.wav");
        let _ = std::fs::remove_file(&wav_path);
        match std::process::Command::new("parecord")
            .args([
                "--rate=16000",
                "--channels=1",
                "--format=s16le",
                "--file-format=wav",
                wav_path.to_str().unwrap_or(""),
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            Ok(child) => {
                self.phase = Phase::Dictating {
                    started_at: Instant::now(),
                    wav_path,
                    child,
                };
                self.sync_chrome();
            }
            Err(e) => {
                self.status_toast = Some(format!("Could not start mic recorder: {e}"));
            }
        }
    }

    fn finish_dictation(&mut self, cancel: bool) {
        let Phase::Dictating {
            wav_path,
            mut child,
            ..
        } = std::mem::replace(
            &mut self.phase,
            Phase::Ready {
                focus: ReadyFocus::Composer,
            },
        )
        else {
            return;
        };

        let pid = child.id() as libc::pid_t;
        if cancel {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&wav_path);
            self.status_toast = Some("Dictation cancelled".into());
            self.sync_chrome();
            return;
        }

        // SIGINT lets parecord flush the WAV header cleanly before whisper-cli reads it.
        unsafe {
            libc::kill(pid, libc::SIGINT);
        }
        let _ = child.wait();

        let (tx, rx) = mpsc::channel();
        let model = self.host.dictate_model_path();
        let _ = std::thread::Builder::new()
            .name("hayato-agent-whisper".into())
            .spawn(move || {
                let res = transcribe_wav(&wav_path, &model);
                let _ = std::fs::remove_file(&wav_path);
                let _ = tx.send(res);
            });
        self.dictate_rx = Some(rx);
        self.phase = Phase::Transcribing {
            started_at: Instant::now(),
        };
        self.sync_chrome();
    }

    fn open_model_picker(&mut self) {
        let models = if self.snapshot_mode {
            vec![
                ModelCatalogItem {
                    slug: DEFAULT_MODEL_SLUG.into(),
                    display_name: "Qwen3.5-0.8B".into(),
                    quant: "Q4_K_M".into(),
                    approx_mb: 517,
                    is_default: true,
                    installed: self.active_model.clone(),
                },
                ModelCatalogItem {
                    slug: "qwen3-1.7b-Q4_K_M".into(),
                    display_name: "Qwen3-1.7B".into(),
                    quant: "Q4_K_M".into(),
                    approx_mb: 1100,
                    is_default: false,
                    installed: None,
                },
            ]
        } else {
            model_catalog()
        };
        let rows: Vec<Row> = models
            .iter()
            .map(|m| {
                let is_active = self
                    .active_model
                    .as_ref()
                    .is_some_and(|a| m.installed.as_ref().is_some_and(|inst| inst.path == a.path));
                let (mark, state_txt) = if is_active {
                    ("● ", "active")
                } else if m.installed.is_some() {
                    ("○ ", "installed")
                } else {
                    ("↓ ", "download")
                };
                let default_tag = if m.is_default { " · default" } else { "" };
                Row::new(format!("{mark}{}", m.display_name))
                    .glyph(Glyph::Sparkles)
                    .detail(format!(
                        "{} · {} MB · {}{}",
                        m.quant, m.approx_mb, state_txt, default_tag
                    ))
            })
            .collect();
        let mut list = ListState::new().with_empty("no pinned models found");
        list.set_rows(rows);
        self.phase = Phase::ModelPicker { list, models };
        self.sync_chrome();
    }

    fn open_tools_drawer(&mut self) {
        let entries = catalog();
        let rows: Vec<Row> = entries
            .iter()
            .map(|e| {
                let grant = if self.session_grants.contains(&e.name) {
                    " · granted"
                } else {
                    ""
                };
                Row::new(&e.name)
                    .glyph(match e.origin {
                        ToolOrigin::Mcp => Glyph::Gear,
                        ToolOrigin::Web => Glyph::Globe,
                        ToolOrigin::Local => Glyph::Terminal,
                    })
                    .detail(format!(
                        "[{} · {}{}] {}",
                        e.tier.label(),
                        e.origin.label(),
                        grant,
                        e.description
                    ))
            })
            .collect();
        let mut list = ListState::new().with_empty("no tools available");
        list.set_rows(rows);
        self.phase = Phase::ToolsDrawer { list, entries };
        self.sync_chrome();
    }

    fn resolve_approval(&mut self, choice: ApprovalChoice) {
        let Phase::ApproveTool { tool_idx, call, .. } = std::mem::replace(
            &mut self.phase,
            Phase::Ready {
                focus: ReadyFocus::Composer,
            },
        ) else {
            return;
        };

        match choice {
            ApprovalChoice::Deny => {
                if let Some(TranscriptItem::Tool(card)) = self.transcript.get_mut(tool_idx) {
                    card.state = ToolCardState::Denied;
                    card.summary = "denied by user".into();
                    card.output = "User declined this action.".into();
                }
                self.messages.push(json!({
                    "role": "tool",
                    "tool_call_id": call.id,
                    "content": "User declined execution of this tool. Acknowledge briefly and ask how they want to proceed."
                }));
                self.cache_dirty = true;
                self.dispatch_next_tool_or_resume();
            }
            ApprovalChoice::AllowOnce | ApprovalChoice::AllowSession => {
                if choice == ApprovalChoice::AllowSession {
                    self.session_grants.insert(call.name.clone());
                }
                if let Some(TranscriptItem::Tool(card)) = self.transcript.get_mut(tool_idx) {
                    card.state = ToolCardState::Running { attempt: 1 };
                }
                self.cache_dirty = true;
                self.spawn_tool_execution(tool_idx, call, 1);
            }
        }
    }

    fn poll_background(&mut self) -> bool {
        let mut changed = false;

        if let Some(rx) = &self.fetch_rx {
            match rx.try_recv() {
                Ok(Ok(spec)) => {
                    self.fetch_rx = None;
                    self.active_model = Some(spec);
                    self.start_boot();
                    changed = true;
                }
                Ok(Err(err)) => {
                    self.fetch_rx = None;
                    self.phase = Phase::Unavailable {
                        summary: "Model download failed".into(),
                        detail: err,
                        can_fetch: true,
                        selected_action: 0,
                    };
                    self.sync_chrome();
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.fetch_rx = None;
                    changed = true;
                }
            }
        }

        if let Some(rx) = &self.dictate_rx {
            match rx.try_recv() {
                Ok(Ok(text)) => {
                    self.dictate_rx = None;
                    if !text.is_empty() {
                        let cur = self.input.text().trim_end().to_string();
                        let next = if cur.is_empty() {
                            text
                        } else {
                            format!("{cur} {text}")
                        };
                        self.input = Input::with_text(next);
                        self.status_toast = Some("Dictation inserted — press Enter to send".into());
                    } else {
                        self.status_toast = Some("No speech detected".into());
                    }
                    self.phase = Phase::Ready {
                        focus: ReadyFocus::Composer,
                    };
                    self.sync_chrome();
                    changed = true;
                }
                Ok(Err(err)) => {
                    self.dictate_rx = None;
                    self.status_toast = Some(err);
                    self.phase = Phase::Ready {
                        focus: ReadyFocus::Composer,
                    };
                    self.sync_chrome();
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.dictate_rx = None;
                    self.phase = Phase::Ready {
                        focus: ReadyFocus::Composer,
                    };
                    self.sync_chrome();
                    changed = true;
                }
            }
        }

        if let Some(rx) = &self.boot_rx {
            match rx.try_recv() {
                Ok(Ok(handle)) => {
                    self.server = Some(handle);
                    self.boot_rx = None;
                    self.boot_abort = None;
                    self.phase = Phase::Ready {
                        focus: ReadyFocus::Composer,
                    };
                    self.sync_chrome();
                    changed = true;
                }
                Ok(Err(err)) => {
                    self.boot_rx = None;
                    self.boot_abort = None;
                    self.phase = Phase::Unavailable {
                        summary: "Local inference engine could not start".into(),
                        detail: err,
                        can_fetch: have("hayato-model"),
                        selected_action: 0,
                    };
                    self.sync_chrome();
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.boot_rx = None;
                    self.boot_abort = None;
                    changed = true;
                }
            }
        }

        let mut finished_stream: Option<StreamEvent> = None;
        if let Some(rx) = &self.stream_rx {
            loop {
                match rx.try_recv() {
                    Ok(StreamEvent::Token(tok)) => {
                        changed = true;
                        if let Phase::Streaming {
                            assistant_idx,
                            started_at,
                            first_token_ms,
                            tokens_generated,
                            ..
                        } = &mut self.phase
                        {
                            if first_token_ms.is_none() {
                                let ttft = started_at.elapsed().as_millis() as u32;
                                *first_token_ms = Some(ttft);
                                self.last_ttft_ms = Some(ttft);
                            }
                            *tokens_generated = tokens_generated.saturating_add(1);
                            let secs = started_at.elapsed().as_secs_f32().max(0.05);
                            self.last_tok_per_sec = *tokens_generated as f32 / secs;
                            if let Some(TranscriptItem::Assistant(buf)) =
                                self.transcript.get_mut(*assistant_idx)
                            {
                                buf.push_str(&tok);
                            }
                            self.cache_dirty = true;
                        }
                    }
                    Ok(ev @ (StreamEvent::Completed { .. } | StreamEvent::Error(_))) => {
                        finished_stream = Some(ev);
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.stream_rx = None;
                        break;
                    }
                }
            }
        }

        if let Some(ev) = finished_stream {
            self.stream_rx = None;
            changed = true;
            let assistant_idx = match &self.phase {
                Phase::Streaming { assistant_idx, .. } => Some(*assistant_idx),
                _ => None,
            };
            match ev {
                StreamEvent::Completed {
                    full_text,
                    tool_calls,
                    prompt_tokens,
                    completion_tokens,
                } => {
                    if prompt_tokens > 0 || completion_tokens > 0 {
                        self.used_tokens = prompt_tokens.saturating_add(completion_tokens);
                    }
                    if let Some(idx) = assistant_idx
                        && let Some(TranscriptItem::Assistant(buf)) = self.transcript.get_mut(idx)
                    {
                        if full_text.is_empty() && !tool_calls.is_empty() {
                            self.transcript.remove(idx);
                        } else {
                            *buf = full_text.clone();
                        }
                    }
                    if tool_calls.is_empty() {
                        if !full_text.is_empty() {
                            self.messages
                                .push(json!({"role": "assistant", "content": full_text}));
                        }
                        self.phase = Phase::Ready {
                            focus: ReadyFocus::Composer,
                        };
                        self.sync_chrome();
                    } else {
                        let tc_json: Vec<Value> = tool_calls
                            .iter()
                            .map(|c| {
                                json!({
                                    "id": c.id,
                                    "type": "function",
                                    "function": {
                                        "name": c.name,
                                        "arguments": c.raw_args,
                                    }
                                })
                            })
                            .collect();
                        self.messages.push(json!({
                            "role": "assistant",
                            "content": if full_text.is_empty() { Value::Null } else { Value::String(full_text) },
                            "tool_calls": tc_json,
                        }));
                        self.pending_calls.extend(tool_calls);
                        self.dispatch_next_tool_or_resume();
                    }
                    self.cache_dirty = true;
                }
                StreamEvent::Error(err) => {
                    if let Some(idx) = assistant_idx
                        && let Some(TranscriptItem::Assistant(buf)) = self.transcript.get_mut(idx)
                        && buf.is_empty()
                    {
                        self.transcript.remove(idx);
                    }
                    self.transcript.push(TranscriptItem::Notice(format!(
                        "Error: {err} (press ^R to reload)"
                    )));
                    self.cache_dirty = true;
                    self.phase = Phase::Ready {
                        focus: ReadyFocus::Composer,
                    };
                    self.sync_chrome();
                }
                StreamEvent::Token(_) => {}
            }
        }

        let finished_tool = self.tool_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(res) = finished_tool {
            self.tool_rx = None;
            changed = true;
            if let Phase::RunningTool { tool_idx, call, .. } = &self.phase {
                let tool_idx = *tool_idx;
                let call_id = call.id.clone();
                if let Some(TranscriptItem::Tool(card)) = self.transcript.get_mut(tool_idx) {
                    card.summary = res.summary.clone();
                    card.output = res.output.clone();
                    card.state = if res.ok {
                        ToolCardState::Succeeded {
                            elapsed_ms: res.elapsed_ms,
                        }
                    } else {
                        ToolCardState::Failed {
                            elapsed_ms: res.elapsed_ms,
                        }
                    };
                }
                if res.retryable_schema_error && self.tool_retries_used < MAX_TOOL_RETRIES {
                    self.tool_retries_used += 1;
                }
                self.messages.push(json!({
                    "role": "tool",
                    "tool_call_id": call_id,
                    "content": res.output,
                }));
                self.cache_dirty = true;
                self.dispatch_next_tool_or_resume();
            }
        }

        if matches!(
            self.phase,
            Phase::Booting { .. }
                | Phase::FetchingModel { .. }
                | Phase::Streaming { .. }
                | Phase::RunningTool { .. }
                | Phase::Dictating { .. }
                | Phase::Transcribing { .. }
        ) {
            self.spinner_tick = self.spinner_tick.wrapping_add(1);
            self.sync_chrome();
            changed = true;
        }
        changed
    }

    fn hide_or_close(&self) -> Outcome {
        if self.quake_mode && !self.snapshot_mode {
            self.host.quake_hide();
            Outcome::Consumed
        } else {
            Outcome::Done(hayato_ui::app::exit::OK)
        }
    }

    fn toggle_tool_card(&mut self, idx: usize) {
        if let Some(TranscriptItem::Tool(card)) = self.transcript.get_mut(idx) {
            card.expanded = !card.expanded;
            self.selected_tool = Some(idx);
            self.cache_dirty = true;
        }
    }
    fn step_selected_tool(&mut self, delta: isize) {
        let indices: Vec<usize> = self
            .transcript
            .iter()
            .enumerate()
            .filter_map(|(i, item)| matches!(item, TranscriptItem::Tool(_)).then_some(i))
            .collect();
        if indices.is_empty() {
            self.selected_tool = None;
            return;
        }
        let next = match self
            .selected_tool
            .and_then(|cur| indices.iter().position(|&i| i == cur))
        {
            Some(pos) => {
                let len = indices.len() as isize;
                let idx = (pos as isize + delta).rem_euclid(len) as usize;
                indices[idx]
            }
            None => {
                if delta < 0 {
                    *indices.last().unwrap()
                } else {
                    indices[0]
                }
            }
        };
        self.selected_tool = Some(next);
        self.cache_dirty = true;
    }

    fn activate_unavailable_action(&mut self, action: usize) {
        match action {
            0 => {
                self.start_fetch_model(
                    DEFAULT_MODEL_SLUG.to_string(),
                    "Qwen3.5-0.8B".to_string(),
                    517,
                );
            }
            1 => self.open_model_picker(),
            _ => self.start_boot(),
        }
    }
}

impl Screen for AgentConsoleScreen {
    fn header(&self) -> Option<&Header> {
        Some(&self.header)
    }

    fn keybar(&self) -> Option<&[KeyHint]> {
        Some(&self.keybar)
    }

    fn phase(&self) -> Option<&'static str> {
        Some(self.phase.slug())
    }

    fn allows_help_key(&self) -> bool {
        !matches!(
            self.phase,
            Phase::Ready {
                focus: ReadyFocus::Composer
            }
        )
    }

    fn needs_tick(&self) -> Option<Duration> {
        match self.phase {
            Phase::Booting { .. }
            | Phase::FetchingModel { .. }
            | Phase::Streaming { .. }
            | Phase::RunningTool { .. }
            | Phase::Dictating { .. }
            | Phase::Transcribing { .. } => Some(Duration::from_millis(80)),
            _ => None,
        }
    }

    fn tick(&mut self) -> Outcome {
        if self.poll_background() {
            Outcome::Consumed
        } else {
            Outcome::Continue
        }
    }

    fn draw(&mut self, ctx: &mut BodyCtx) {
        self.poll_background();
        self.hit_rects.borrow_mut().clear();

        // Keep keybar responsive to grid width (omit `^B rail` when below 84 cols).
        let wide_capable = ctx.area.width >= DUAL_PANE_MIN_WIDTH;
        if wide_capable != self.wide_keybar {
            self.wide_keybar = wide_capable;
            self.sync_keybar();
        }

        // Body-replacing phases (Invariant 11: never float modals over transcript).
        match &mut self.phase {
            Phase::ModelPicker { list, .. } => {
                let inner = draw_card(ctx.buf, ctx.area, ctx.design, Some("Local models"), true);
                list.render(inner, ctx.buf, ctx.design, true);
                return;
            }
            Phase::ToolsDrawer { list, .. } => {
                let inner = draw_card(
                    ctx.buf,
                    ctx.area,
                    ctx.design,
                    Some("MCP and workspace tools"),
                    true,
                );
                list.render(inner, ctx.buf, ctx.design, true);
                return;
            }
            Phase::FetchingModel {
                display_name,
                approx_mb,
                started_at,
                ..
            } => {
                let inner = draw_card(
                    ctx.buf,
                    ctx.area,
                    ctx.design,
                    Some("Downloading model"),
                    true,
                );
                let sp = BRAILLE_SPINNER[self.spinner_tick % BRAILLE_SPINNER.len()];
                let secs = started_at.elapsed().as_secs();
                let x = inner.x + 1;
                let w = inner.width.saturating_sub(2);
                if inner.height >= 2 {
                    put_trunc(
                        ctx.buf,
                        x,
                        inner.y + 1,
                        &format!("{sp} Downloading {display_name} (~{approx_mb} MB) · {secs}s"),
                        w,
                        Style::default()
                            .fg(ctx.design.color(ColorRole::Accent))
                            .add_modifier(Modifier::BOLD),
                    );
                }
                if inner.height >= 4 {
                    put_trunc(
                        ctx.buf,
                        x,
                        inner.y + 3,
                        "Verifying SHA-256 checksum into ~/.local/share/hayato/models/",
                        w,
                        ctx.design.style(TextStyle::Body),
                    );
                }
                if inner.height >= 6 {
                    let tip = if self.quake_mode {
                        "Tip: Press Esc to hide in the scratchpad while downloading, or Ctrl+C to cancel."
                    } else {
                        "Press Ctrl+C to cancel."
                    };
                    put_trunc(
                        ctx.buf,
                        x,
                        inner.y + 5,
                        tip,
                        w,
                        ctx.design.style(TextStyle::Dim),
                    );
                }
                return;
            }
            Phase::Unavailable {
                summary,
                detail,
                can_fetch,
                selected_action,
            } => {
                let mut hits = Vec::new();
                let inner = draw_card_with(
                    ctx.buf,
                    ctx.area,
                    ctx.design,
                    Some("Local model setup"),
                    ColorRole::Warn,
                    ctx.design.style(TextStyle::Title),
                );
                let x = inner.x + 1;
                let w = inner.width.saturating_sub(2);
                let mut y = inner.y + 1;
                if y < inner.bottom() {
                    put_trunc(
                        ctx.buf,
                        x,
                        y,
                        summary,
                        w,
                        Style::default()
                            .fg(ctx.design.color(ColorRole::Warn))
                            .add_modifier(Modifier::BOLD),
                    );
                    y += 2;
                }
                if *can_fetch && y + 3 < inner.bottom() {
                    let meta = [
                        ("Model", "Qwen3.5-0.8B · Q4_K_M · 517 MB · SHA-256 verified"),
                        ("Runtime", "llama-server · 4 big cores (~18 tok/s, offline)"),
                        ("Path", "~/.local/share/hayato/models/"),
                    ];
                    for (k, v) in meta {
                        if y >= inner.bottom() {
                            break;
                        }
                        put_trunc(ctx.buf, x + 2, y, k, 9, ctx.design.style(TextStyle::Dim));
                        put_trunc(
                            ctx.buf,
                            x + 12,
                            y,
                            v,
                            w.saturating_sub(12),
                            ctx.design.style(TextStyle::Body),
                        );
                        y += 1;
                    }
                    y += 1;
                } else {
                    for line in wrap_text(detail, w as usize) {
                        if y + 2 >= inner.bottom() {
                            break;
                        }
                        put_trunc(ctx.buf, x, y, &line, w, ctx.design.style(TextStyle::Body));
                        y += 1;
                    }
                    y += 1;
                }
                if y < inner.bottom() {
                    let actions: &[(usize, &str)] = if *can_fetch {
                        &[
                            (0, "Download Qwen3.5-0.8B (517 MB)"),
                            (1, "Choose model (^M)"),
                            (2, "Retry (^R)"),
                        ]
                    } else {
                        &[(1, "Choose model (^M)"), (2, "Retry (^R)")]
                    };
                    let mut cx = x + 2;
                    for &(act_id, label) in actions {
                        let is_sel = *selected_action == act_id;
                        let text = if is_sel {
                            format!("[ {label} ]")
                        } else {
                            format!("  {label}  ")
                        };
                        let aw = text.chars().count() as u16;
                        if cx + aw > inner.right() {
                            break;
                        }
                        let st = if is_sel {
                            ctx.design.style(TextStyle::Key)
                        } else {
                            ctx.design.style(TextStyle::Dim)
                        };
                        put(ctx.buf, cx, y, &text, aw, st);
                        hits.push((HIT_UNAVAIL_BASE + act_id, Rect::new(cx, y, aw, 1)));
                        cx = cx.saturating_add(aw + 2);
                    }
                    y += 2;
                }
                if y < inner.bottom() && self.quake_mode {
                    put_trunc(
                        ctx.buf,
                        x + 2,
                        y,
                        "Tip: Press Esc while downloading to hide in the scratchpad.",
                        w.saturating_sub(2),
                        ctx.design.style(TextStyle::Dim),
                    );
                }
                *self.hit_rects.borrow_mut() = hits;
                return;
            }
            _ => {}
        }

        let mut hits = Vec::new();
        let layout = self.compute_layout(ctx.area);

        // ── Transcript card ────────────────────────────────────────────────
        let transcript_focused = matches!(
            self.phase,
            Phase::Ready {
                focus: ReadyFocus::Transcript
            }
        );
        let t_inner = draw_card(
            ctx.buf,
            layout.transcript,
            ctx.design,
            Some("Transcript"),
            transcript_focused,
        );
        self.transcript_height.set(t_inner.height.max(1));

        let (r_cnt, a_cnt, p_cnt) = mcp_tier_counts();
        let mcp_total = r_cnt + a_cnt + p_cnt;

        if self.transcript.is_empty() && matches!(self.phase, Phase::Ready { .. }) {
            // Editorial Empty-State Launchpad with clickable/tappable starter chips.
            let stride = ctx.design.row_stride().max(1);
            let pad_x = t_inner.x.saturating_add(1);
            let inner_w = t_inner.width.saturating_sub(2);
            let mut ly = t_inner.y;
            if ly < t_inner.bottom() {
                let intro = if layout.wide {
                    format!(
                        "On-device local assistant · {mcp_total} desktop MCP + 5 workspace tools · zero cloud, zero account"
                    )
                } else {
                    format!(
                        "On-device assistant · {mcp_total} desktop MCP + 5 workspace tools · offline"
                    )
                };
                put_trunc(
                    ctx.buf,
                    pad_x,
                    ly,
                    &intro,
                    inner_w,
                    ctx.design.style(TextStyle::Dim),
                );
                ly += 2;
            }
            if ly < t_inner.bottom() {
                put_trunc(
                    ctx.buf,
                    pad_x,
                    ly,
                    "Try a prompt (click or Ctrl+1..4):",
                    inner_w,
                    ctx.design.style(TextStyle::Title),
                );
                ly += 1;
            }
            for (i, (prompt, hint)) in STARTER_PROMPTS.iter().enumerate() {
                if ly >= t_inner.bottom() {
                    break;
                }
                let tag = format!("  [^{}]  ", i + 1);
                let tw = tag.chars().count() as u16;
                put(
                    ctx.buf,
                    pad_x,
                    ly,
                    &tag,
                    tw,
                    ctx.design.style(TextStyle::Key),
                );
                let rem_x = pad_x.saturating_add(tw);
                let rem_w = inner_w.saturating_sub(tw);
                if layout.wide && rem_w > 48 {
                    let hint_w = hint.chars().count() as u16;
                    let prompt_w = rem_w.saturating_sub(hint_w + 3);
                    put_trunc(
                        ctx.buf,
                        rem_x,
                        ly,
                        prompt,
                        prompt_w,
                        ctx.design.style(TextStyle::Body),
                    );
                    let hx = pad_x + inner_w.saturating_sub(hint_w);
                    put_trunc(
                        ctx.buf,
                        hx,
                        ly,
                        hint,
                        hint_w,
                        ctx.design.style(TextStyle::Dim),
                    );
                } else {
                    put_trunc(
                        ctx.buf,
                        rem_x,
                        ly,
                        prompt,
                        rem_w,
                        ctx.design.style(TextStyle::Body),
                    );
                }
                let hit_h = stride.min(t_inner.bottom().saturating_sub(ly));
                hits.push((
                    HIT_STARTER_BASE + i,
                    Rect::new(t_inner.x, ly, t_inner.width, hit_h.max(1)),
                ));
                ly = ly.saturating_add(stride);
            }
            ly += 1;
            if ly < t_inner.bottom() {
                if layout.wide && ly + 3 < t_inner.bottom() {
                    put_trunc(
                        ctx.buf,
                        pad_x,
                        ly,
                        "Slash commands:",
                        inner_w,
                        ctx.design.style(TextStyle::Title),
                    );
                    ly += 1;
                    let rows = [
                        (
                            "/model   switch or fetch local GGUF model",
                            "/cwd <path>  change workspace directory",
                        ),
                        (
                            "/tools   inspect MCP & workspace tools",
                            "/tall        toggle 60% peek / 88% tall sheet",
                        ),
                        (
                            "/clear   start a fresh conversation",
                            "/copy        copy last reply or tool output",
                        ),
                    ];
                    let col_w = inner_w / 2;
                    for (left, right) in rows {
                        if ly >= t_inner.bottom() {
                            break;
                        }
                        put_trunc(
                            ctx.buf,
                            pad_x + 2,
                            ly,
                            left,
                            col_w.saturating_sub(3),
                            ctx.design.style(TextStyle::Dim),
                        );
                        put_trunc(
                            ctx.buf,
                            pad_x + col_w,
                            ly,
                            right,
                            col_w,
                            ctx.design.style(TextStyle::Dim),
                        );
                        ly += 1;
                    }
                } else {
                    put_trunc(
                        ctx.buf,
                        pad_x,
                        ly,
                        "Commands: /model  /tools  /clear  /cwd <path>  /copy  /tall  /quit",
                        inner_w,
                        ctx.design.style(TextStyle::Dim),
                    );
                }
            }
        } else {
            let content_w = t_inner.width.saturating_sub(1).max(16);
            if self.cache_dirty || self.cached_width != content_w {
                self.rebuild_line_cache(content_w);
            }
            let visible_h = t_inner.height as usize;
            let total = self.cached_lines.len();
            let max_scroll = total.saturating_sub(visible_h);
            if self.auto_follow || self.scroll > max_scroll {
                self.scroll = max_scroll;
            }
            let draw_w = if total > visible_h {
                content_w
            } else {
                t_inner.width
            };

            for (row_i, line) in self
                .cached_lines
                .iter()
                .skip(self.scroll)
                .take(visible_h)
                .enumerate()
            {
                let y = t_inner.y + row_i as u16;
                let style = match line.kind {
                    LineKind::UserHeader => Style::default()
                        .fg(ctx.design.color(ColorRole::AccentAlt))
                        .add_modifier(Modifier::BOLD),
                    LineKind::AssistantHeader => Style::default()
                        .fg(ctx.design.color(ColorRole::Accent))
                        .add_modifier(Modifier::BOLD),
                    LineKind::Body => ctx.design.style(TextStyle::Body),
                    LineKind::Muted => ctx.design.style(TextStyle::Dim),
                    LineKind::ToolRunning => Style::default()
                        .fg(ctx.design.color(ColorRole::Accent))
                        .add_modifier(Modifier::BOLD),
                    LineKind::ToolOk => Style::default().fg(ctx.design.color(ColorRole::Ok)),
                    LineKind::ToolWarn => Style::default().fg(ctx.design.color(ColorRole::Warn)),
                    LineKind::ToolDanger => {
                        Style::default().fg(ctx.design.color(ColorRole::Danger))
                    }
                    LineKind::ToolBody => ctx.design.style(TextStyle::Body),
                };
                if line.prefix_len > 0 && line.text.len() >= line.prefix_len as usize {
                    let split = line.prefix_len as usize;
                    let (prefix, rest) = line.text.split_at(split);
                    let pw = prefix.chars().count() as u16;
                    put(ctx.buf, t_inner.x, y, prefix, pw.min(draw_w), style);
                    if draw_w > pw {
                        put_trunc(
                            ctx.buf,
                            t_inner.x + pw,
                            y,
                            rest,
                            draw_w - pw,
                            ctx.design.style(TextStyle::Body),
                        );
                    }
                } else {
                    put_trunc(ctx.buf, t_inner.x, y, &line.text, draw_w, style);
                }
                if let Some(tidx) = line.tool_idx {
                    hits.push((
                        HIT_TOOL_CARD_BASE + tidx,
                        Rect::new(t_inner.x, y, draw_w, 1),
                    ));
                }
            }

            if total > visible_h {
                draw_scrollbar(
                    ctx.buf,
                    t_inner,
                    ctx.design,
                    self.scroll,
                    visible_h,
                    total,
                    transcript_focused,
                );
            }
            if !self.auto_follow && max_scroll > 0 && t_inner.width > 16 {
                let pill = " [↓ latest] ";
                let pw = pill.chars().count() as u16;
                let px = t_inner.right().saturating_sub(pw + 1);
                let py = t_inner.bottom().saturating_sub(1);
                put(ctx.buf, px, py, pill, pw, ctx.design.style(TextStyle::Key));
                hits.push((HIT_SCROLL_LATEST, Rect::new(px, py, pw, 1)));
            }
        }

        // ── Right Session Telemetry & Tool Inspector Rail (wide) ───────────
        let pct = if self.ctx_tokens > 0 {
            ((self.used_tokens as f64 / self.ctx_tokens as f64) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };

        if let Some(rail_rect) = layout.rail {
            let r_in = draw_card(ctx.buf, rail_rect, ctx.design, Some("Session"), false);
            let mut ry = r_in.y;
            let rw = r_in.width;

            let model_str = self
                .active_model
                .as_ref()
                .map(|m| m.short_label())
                .unwrap_or_else(|| "none".into());
            let model_y = ry;
            draw_rail_row(
                ctx,
                r_in,
                &mut ry,
                "Model",
                &model_str,
                Some(ColorRole::Accent),
            );
            if rw > 28 {
                let mh = "[^M]";
                put(
                    ctx.buf,
                    r_in.right().saturating_sub(mh.len() as u16),
                    model_y,
                    mh,
                    mh.len() as u16,
                    ctx.design.style(TextStyle::Dim),
                );
            }
            hits.push((HIT_MODEL_BADGE, Rect::new(r_in.x, model_y, rw, 1)));

            let eng = match &self.phase {
                Phase::Booting { .. } => "starting…",
                Phase::FetchingModel { .. } => "downloading",
                Phase::Streaming { .. } => "streaming",
                Phase::RunningTool { .. } => "tool call",
                Phase::ApproveTool { .. } => "paused",
                _ => "llama-server · 4 cores",
            };
            draw_rail_row(ctx, r_in, &mut ry, "Engine", eng, None);
            let spd = match self.last_ttft_ms {
                Some(ms) if self.last_tok_per_sec > 0.1 => {
                    format!("{:.1} tok/s · {ms} ms", self.last_tok_per_sec)
                }
                _ => "idle".into(),
            };
            draw_rail_row(ctx, r_in, &mut ry, "Speed", &spd, None);
            ry += 1;

            if ry + 1 < r_in.bottom() {
                put_trunc(
                    ctx.buf,
                    r_in.x,
                    ry,
                    "Context",
                    rw,
                    ctx.design.style(TextStyle::Dim),
                );
                ry += 1;
                // `draw_gauge` already renders `{pct}%`; pass only token counts.
                let ctx_txt = format!(
                    "{:.1}k/{:.0}k",
                    self.used_tokens as f32 / 1000.0,
                    self.ctx_tokens as f32 / 1000.0
                );
                draw_gauge(
                    ctx.buf,
                    Rect::new(r_in.x, ry, rw, 1),
                    ctx.design,
                    pct / 100.0,
                    &ctx_txt,
                );
                ry += 2;
            }

            if ry < r_in.bottom() {
                let tools_y = ry;
                put_trunc(
                    ctx.buf,
                    r_in.x,
                    ry,
                    "Tools [^T]",
                    rw,
                    ctx.design.style(TextStyle::Dim),
                );
                hits.push((HIT_TOOLS_BADGE, Rect::new(r_in.x, tools_y, rw, 1)));
                ry += 1;
            }
            let mcp_line = format!("{mcp_total} ({r_cnt}R · {a_cnt}A · {p_cnt}P)");
            draw_rail_row(ctx, r_in, &mut ry, "mcp", &mcp_line, None);
            draw_rail_row(ctx, r_in, &mut ry, "local", "fs read · shell gated", None);
            let grants = format!("{} session grant(s)", self.session_grants.len());
            draw_rail_row(ctx, r_in, &mut ry, "grants", &grants, None);
            ry += 1;

            if self.quake_mode && ry + 1 < r_in.bottom() {
                let sheet_y = ry;
                put_trunc(
                    ctx.buf,
                    r_in.x,
                    ry,
                    "Sheet [^X]",
                    rw,
                    ctx.design.style(TextStyle::Dim),
                );
                ry += 1;
                let sheet_val = if self.sheet_tall {
                    "Tall 88% · [Peek 60%]"
                } else {
                    "Peek 60% · [Expand 88%]"
                };
                draw_rail_row(
                    ctx,
                    r_in,
                    &mut ry,
                    "height",
                    sheet_val,
                    Some(ColorRole::Accent),
                );
                hits.push((HIT_HEIGHT_TOGGLE, Rect::new(r_in.x, sheet_y, rw, 2)));
                ry += 1;
            }

            let cwd_s = self.display_cwd();
            draw_rail_row(ctx, r_in, &mut ry, "cwd", &cwd_s, None);
        }

        // ── Compact 1-line Telemetry Strip OR Inline Slash-Command Bar ─────
        if let Some(strip) = layout.telemetry_strip {
            let input_txt = self.input.text().trim();
            if matches!(self.phase, Phase::Ready { .. }) && input_txt.starts_with('/') {
                let needle = input_txt
                    .split_whitespace()
                    .next()
                    .unwrap_or("/")
                    .to_ascii_lowercase();
                let matches: Vec<&str> = SLASH_COMMANDS
                    .iter()
                    .filter(|(c, _)| c.starts_with(&needle))
                    .map(|(c, desc)| if needle.len() > 1 { *desc } else { *c })
                    .collect();
                let mut bar = String::from(" ");
                let mut shown = 0usize;
                for (c, desc) in SLASH_COMMANDS {
                    if !c.starts_with(&needle) {
                        continue;
                    }
                    if shown > 0 {
                        bar.push_str("  ·  ");
                    }
                    bar.push_str(c);
                    if needle.len() > 1 || matches.len() <= 3 {
                        bar.push(' ');
                        bar.push_str(desc);
                    }
                    shown += 1;
                    if shown >= 5 {
                        break;
                    }
                }
                if shown == 0 {
                    bar.push_str("No matching command (try /model, /tools, /clear, /cwd, /tall)");
                } else {
                    bar.push_str("   [Tab complete]");
                }
                put_trunc(
                    ctx.buf,
                    strip.x,
                    strip.y,
                    &bar,
                    strip.width,
                    Style::default().fg(ctx.design.color(ColorRole::Accent)),
                );
            } else {
                let spd = if self.last_tok_per_sec > 0.1 {
                    format!("{:.1} t/s", self.last_tok_per_sec)
                } else {
                    "idle".into()
                };
                let model_pill = format!(" {} ▾", self.model_label());
                let mid = format!(
                    " │ {spd} · ctx {:.0}% ({:.1}k/{:.0}k) │ ",
                    pct,
                    self.used_tokens as f32 / 1000.0,
                    self.ctx_tokens as f32 / 1000.0,
                );
                let tools_pill = format!("tools:{}", mcp_total + 5);
                let height_pill = if self.quake_mode {
                    format!(" │ [{}%]", self.sheet_pct())
                } else {
                    String::new()
                };

                let mut sx = strip.x;
                let mw = model_pill.chars().count() as u16;
                put_trunc(
                    ctx.buf,
                    sx,
                    strip.y,
                    &model_pill,
                    strip.right().saturating_sub(sx),
                    Style::default().fg(ctx.design.color(ColorRole::Accent)),
                );
                hits.push((
                    HIT_MODEL_BADGE,
                    Rect::new(sx, strip.y, mw.min(strip.width), 1),
                ));
                sx = sx.saturating_add(mw);

                let mid_w = mid.chars().count() as u16;
                if sx < strip.right() {
                    put_trunc(
                        ctx.buf,
                        sx,
                        strip.y,
                        &mid,
                        strip.right().saturating_sub(sx),
                        ctx.design.style(TextStyle::Dim),
                    );
                    sx = sx.saturating_add(mid_w);
                }

                let tw = tools_pill.chars().count() as u16;
                if sx + tw <= strip.right() {
                    put(
                        ctx.buf,
                        sx,
                        strip.y,
                        &tools_pill,
                        tw,
                        ctx.design.style(TextStyle::Dim),
                    );
                    hits.push((HIT_TOOLS_BADGE, Rect::new(sx, strip.y, tw, 1)));
                    sx = sx.saturating_add(tw);
                }

                if !height_pill.is_empty() {
                    let hw = height_pill.chars().count() as u16;
                    if sx + hw <= strip.right() {
                        put(
                            ctx.buf,
                            sx,
                            strip.y,
                            &height_pill,
                            hw,
                            ctx.design.style(TextStyle::Key),
                        );
                        hits.push((HIT_HEIGHT_TOGGLE, Rect::new(sx, strip.y, hw, 1)));
                    }
                }
            }
        }

        // ── Bottom Anchored Deck (Composer OR Inline Approval Gate) ─────────
        match &self.phase {
            Phase::ApproveTool {
                call,
                destructive,
                selected,
                ..
            } => {
                let border = if *destructive {
                    ColorRole::Danger
                } else {
                    ColorRole::Warn
                };
                let title = format!("Approve local command? · {} (Confirm)", call.name);
                let b_in = draw_card_with(
                    ctx.buf,
                    layout.bottom,
                    ctx.design,
                    Some(&title),
                    border,
                    ctx.design.style(TextStyle::Title),
                );
                let cwd_line = format!("cwd: {}", self.display_cwd());
                put_trunc(
                    ctx.buf,
                    b_in.x,
                    b_in.y,
                    &cwd_line,
                    b_in.width,
                    ctx.design.style(TextStyle::Dim),
                );
                if b_in.height >= 2 {
                    let cmd_preview = format_args_preview(&call.name, &call.arguments);
                    put_trunc(
                        ctx.buf,
                        b_in.x,
                        b_in.y + 1,
                        &cmd_preview,
                        b_in.width,
                        ctx.design.style(TextStyle::Body),
                    );
                }
                if b_in.height >= 3 {
                    let chip_y = b_in.y + 2;
                    let choices = [
                        (ApprovalChoice::Deny, "Deny (n)"),
                        (ApprovalChoice::AllowOnce, "Allow once (y)"),
                        (ApprovalChoice::AllowSession, "Allow session (a)"),
                    ];
                    let mut cx = b_in.x;
                    for (choice, label) in choices {
                        let is_sel = *selected == choice;
                        let text = if is_sel {
                            format!("[ {label} ]")
                        } else {
                            format!("  {label}  ")
                        };
                        let w = text.chars().count() as u16;
                        let style = if is_sel {
                            ctx.design.style(TextStyle::Key)
                        } else {
                            ctx.design.style(TextStyle::Dim)
                        };
                        if cx + w <= b_in.right() {
                            put(ctx.buf, cx, chip_y, &text, w, style);
                            hits.push((
                                HIT_APPROVE_BASE + choice as usize,
                                Rect::new(cx, chip_y, w, 1),
                            ));
                            cx = cx.saturating_add(w + 2);
                        }
                    }
                }
            }
            Phase::Booting { detail, .. } => {
                let b_in = draw_card(ctx.buf, layout.bottom, ctx.design, Some("Starting…"), false);
                let sp = BRAILLE_SPINNER[self.spinner_tick % BRAILLE_SPINNER.len()];
                put_trunc(
                    ctx.buf,
                    b_in.x,
                    b_in.y,
                    &format!("{sp} {detail}"),
                    b_in.width,
                    Style::default().fg(ctx.design.color(ColorRole::Accent)),
                );
            }
            Phase::Dictating { started_at, .. } => {
                let b_in = draw_card_with(
                    ctx.buf,
                    layout.bottom,
                    ctx.design,
                    Some("Dictating…"),
                    ColorRole::Danger,
                    ctx.design.style(TextStyle::Title),
                );
                let secs = started_at.elapsed().as_secs_f32();
                put_trunc(
                    ctx.buf,
                    b_in.x,
                    b_in.y,
                    &format!(
                        "● Listening ({secs:.1} s) · press Enter or ^D to transcribe · Esc cancel"
                    ),
                    b_in.width,
                    Style::default()
                        .fg(ctx.design.color(ColorRole::Danger))
                        .add_modifier(Modifier::BOLD),
                );
            }
            Phase::Transcribing { .. } => {
                let b_in = draw_card(
                    ctx.buf,
                    layout.bottom,
                    ctx.design,
                    Some("Transcribing speech…"),
                    false,
                );
                let sp = BRAILLE_SPINNER[self.spinner_tick % BRAILLE_SPINNER.len()];
                put_trunc(
                    ctx.buf,
                    b_in.x,
                    b_in.y,
                    &format!("{sp} Whisper is transcribing into the composer…"),
                    b_in.width,
                    Style::default().fg(ctx.design.color(ColorRole::Accent)),
                );
            }
            Phase::Streaming { .. } | Phase::RunningTool { .. } => {
                let b_in = draw_card(
                    ctx.buf,
                    layout.bottom,
                    ctx.design,
                    Some("Generating response…"),
                    false,
                );
                let sp = BRAILLE_SPINNER[self.spinner_tick % BRAILLE_SPINNER.len()];
                put_trunc(
                    ctx.buf,
                    b_in.x,
                    b_in.y,
                    &format!(
                        "{sp} {} is working · press Esc or Ctrl+C to stop",
                        self.model_label()
                    ),
                    b_in.width,
                    ctx.design.style(TextStyle::Dim),
                );
            }
            _ => {
                let comp_focused = matches!(
                    self.phase,
                    Phase::Ready {
                        focus: ReadyFocus::Composer
                    }
                );
                let title = self
                    .status_toast
                    .as_deref()
                    .unwrap_or("Ask or command (/ for commands)");
                let b_in = draw_card(
                    ctx.buf,
                    layout.bottom,
                    ctx.design,
                    Some(title),
                    comp_focused,
                );
                hits.push((HIT_COMPOSER, layout.bottom));
                let placeholder = format!(
                    "Ask {} anything, or run a desktop tool…",
                    self.model_label()
                );
                self.input.render_field(
                    b_in,
                    ctx.buf,
                    ctx.design,
                    &placeholder,
                    comp_focused,
                    true,
                    ColorRole::Bg,
                    TextStyle::Body,
                );
            }
        }
        *self.hit_rects.borrow_mut() = hits;
    }

    fn hit(&self, _area: Rect, x: u16, y: u16, _design: &Design) -> Option<usize> {
        let hits = self.hit_rects.borrow();
        for &(id, rect) in hits.iter().rev() {
            if x >= rect.x && x < rect.right() && y >= rect.y && y < rect.bottom() {
                return Some(id);
            }
        }
        None
    }

    fn click(&mut self, row: Option<usize>) -> Outcome {
        let Some(id) = row else {
            return Outcome::Continue;
        };
        if (HIT_APPROVE_BASE..HIT_APPROVE_BASE + 3).contains(&id)
            && matches!(self.phase, Phase::ApproveTool { .. })
        {
            let choice = match id - HIT_APPROVE_BASE {
                1 => ApprovalChoice::AllowOnce,
                2 => ApprovalChoice::AllowSession,
                _ => ApprovalChoice::Deny,
            };
            self.resolve_approval(choice);
            return Outcome::Consumed;
        }
        if (HIT_STARTER_BASE..HIT_STARTER_BASE + STARTER_PROMPTS.len()).contains(&id)
            && matches!(self.phase, Phase::Ready { .. })
        {
            let prompt = STARTER_PROMPTS[id - HIT_STARTER_BASE].0.to_string();
            return self.submit_text(prompt);
        }
        if (HIT_UNAVAIL_BASE..HIT_UNAVAIL_BASE + 3).contains(&id)
            && matches!(self.phase, Phase::Unavailable { .. })
        {
            self.activate_unavailable_action(id - HIT_UNAVAIL_BASE);
            return Outcome::Consumed;
        }
        if id == HIT_MODEL_BADGE
            && matches!(self.phase, Phase::Ready { .. } | Phase::Unavailable { .. })
        {
            self.open_model_picker();
            return Outcome::Consumed;
        }
        if id == HIT_TOOLS_BADGE && matches!(self.phase, Phase::Ready { .. }) {
            self.open_tools_drawer();
            return Outcome::Consumed;
        }
        if id == HIT_HEIGHT_TOGGLE
            && self.quake_mode
            && matches!(
                self.phase,
                Phase::Ready { .. } | Phase::Streaming { .. } | Phase::RunningTool { .. }
            )
        {
            self.toggle_sheet_height(None);
            return Outcome::Consumed;
        }
        if id == HIT_SCROLL_LATEST
            && matches!(self.phase, Phase::Ready { .. } | Phase::Streaming { .. })
        {
            self.auto_follow = true;
            return Outcome::Consumed;
        }
        if id == HIT_COMPOSER && matches!(self.phase, Phase::Ready { .. }) {
            self.phase = Phase::Ready {
                focus: ReadyFocus::Composer,
            };
            return Outcome::Consumed;
        }
        if (HIT_TOOL_CARD_BASE..HIT_APPROVE_BASE).contains(&id) {
            self.toggle_tool_card(id - HIT_TOOL_CARD_BASE);
            return Outcome::Consumed;
        }
        Outcome::Continue
    }

    fn event(&mut self, event: &Event, _design: &Design) -> Outcome {
        if let Event::Mouse(m) = event {
            match m.kind {
                MouseEventKind::ScrollUp => {
                    self.auto_follow = false;
                    self.scroll = self.scroll.saturating_sub(3);
                    return Outcome::Consumed;
                }
                MouseEventKind::ScrollDown => {
                    self.scroll = self.scroll.saturating_add(3);
                    return Outcome::Consumed;
                }
                _ => {}
            }
        }
        Outcome::Continue
    }

    fn key(&mut self, key: KeyEvent, design: &Design) -> Outcome {
        if key.kind != KeyEventKind::Press {
            return Outcome::Continue;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        self.status_toast = None;

        // Global Ctrl+Q: quit & drop managed llama-server to free ARM64 RAM.
        if ctrl && !alt && matches!(key.code, KeyCode::Char('q' | 'Q')) {
            self.server = None;
            return Outcome::Done(hayato_ui::app::exit::OK);
        }

        // Ctrl+X or F11: toggle Quake sheet height (Peek 60% <-> Tall 88%).
        if self.quake_mode
            && ((ctrl && !alt && matches!(key.code, KeyCode::Char('x' | 'X')))
                || (!ctrl && !alt && key.code == KeyCode::F(11)))
            && matches!(
                self.phase,
                Phase::Ready { .. } | Phase::Streaming { .. } | Phase::RunningTool { .. }
            )
        {
            self.toggle_sheet_height(None);
            return Outcome::Consumed;
        }

        // Ctrl+B: toggle Inspector Rail on wide screens.
        if ctrl && !alt && matches!(key.code, KeyCode::Char('b' | 'B')) {
            self.show_rail = !self.show_rail;
            self.cache_dirty = true;
            return Outcome::Consumed;
        }

        // Phase-specific handling.
        match &mut self.phase {
            Phase::ModelPicker { list, models } => {
                if ctrl && !alt && matches!(key.code, KeyCode::Char('c' | 'C')) {
                    return Outcome::Continue;
                }
                match key.code {
                    KeyCode::Esc => {
                        self.phase = Phase::Ready {
                            focus: ReadyFocus::Composer,
                        };
                        self.sync_chrome();
                        Outcome::Consumed
                    }
                    KeyCode::Enter => {
                        if let Some(idx) = list.selected_index()
                            && let Some(chosen) = models.get(idx).cloned()
                        {
                            if let Some(spec) = chosen.installed {
                                self.active_model = Some(spec);
                                self.start_boot();
                            } else {
                                self.start_fetch_model(
                                    chosen.slug,
                                    chosen.display_name,
                                    chosen.approx_mb,
                                );
                            }
                            return Outcome::Consumed;
                        }
                        self.phase = Phase::Ready {
                            focus: ReadyFocus::Composer,
                        };
                        self.sync_chrome();
                        Outcome::Consumed
                    }
                    _ => {
                        let _ = list.handle(key, 12, design);
                        Outcome::Consumed
                    }
                }
            }
            Phase::ToolsDrawer { list, .. } => {
                if ctrl && !alt && matches!(key.code, KeyCode::Char('c' | 'C')) {
                    return Outcome::Continue;
                }
                if key.code == KeyCode::Esc {
                    self.phase = Phase::Ready {
                        focus: ReadyFocus::Composer,
                    };
                    self.sync_chrome();
                    return Outcome::Consumed;
                }
                let _ = list.handle(key, 12, design);
                Outcome::Consumed
            }
            Phase::ApproveTool { selected, .. } => {
                if ctrl && !alt && matches!(key.code, KeyCode::Char('c' | 'C')) {
                    self.resolve_approval(ApprovalChoice::Deny);
                    return Outcome::Continue;
                }
                match key.code {
                    KeyCode::Esc | KeyCode::Char('n' | 'N') if !ctrl && !alt => {
                        self.resolve_approval(ApprovalChoice::Deny);
                        Outcome::Consumed
                    }
                    KeyCode::Char('y' | 'Y') if !ctrl && !alt => {
                        self.resolve_approval(ApprovalChoice::AllowOnce);
                        Outcome::Consumed
                    }
                    KeyCode::Char('a' | 'A') if !ctrl && !alt => {
                        self.resolve_approval(ApprovalChoice::AllowSession);
                        Outcome::Consumed
                    }
                    KeyCode::Tab if key.modifiers.contains(KeyModifiers::SHIFT) => {
                        *selected = selected.prev();
                        Outcome::Consumed
                    }
                    KeyCode::Right | KeyCode::Tab => {
                        *selected = selected.next();
                        Outcome::Consumed
                    }
                    KeyCode::Left | KeyCode::BackTab => {
                        *selected = selected.prev();
                        Outcome::Consumed
                    }
                    KeyCode::Enter => {
                        let chosen = *selected;
                        self.resolve_approval(chosen);
                        Outcome::Consumed
                    }
                    _ => Outcome::Consumed,
                }
            }
            Phase::Streaming { abort, .. } => {
                if key.code == KeyCode::Esc
                    || (ctrl && matches!(key.code, KeyCode::Char('c' | 'C')))
                {
                    abort.store(true, Ordering::Relaxed);
                    self.stream_rx = None;
                    self.transcript
                        .push(TranscriptItem::Notice("[stopped by user]".into()));
                    self.cache_dirty = true;
                    self.phase = Phase::Ready {
                        focus: ReadyFocus::Composer,
                    };
                    self.sync_chrome();
                    return Outcome::Consumed;
                }
                match key.code {
                    KeyCode::Up | KeyCode::PageUp => {
                        self.auto_follow = false;
                        self.scroll = self.scroll.saturating_sub(3);
                        Outcome::Consumed
                    }
                    KeyCode::Down | KeyCode::PageDown => {
                        self.scroll = self.scroll.saturating_add(3);
                        Outcome::Consumed
                    }
                    _ => Outcome::Consumed,
                }
            }
            Phase::RunningTool { abort, .. } => {
                if key.code == KeyCode::Esc
                    || (ctrl && matches!(key.code, KeyCode::Char('c' | 'C')))
                {
                    abort.store(true, Ordering::Relaxed);
                    self.tool_rx = None;
                    self.pending_calls.clear();
                    self.transcript
                        .push(TranscriptItem::Notice("[tool cancelled by user]".into()));
                    self.cache_dirty = true;
                    self.phase = Phase::Ready {
                        focus: ReadyFocus::Composer,
                    };
                    self.sync_chrome();
                    return Outcome::Consumed;
                }
                Outcome::Consumed
            }
            Phase::Booting { .. } => {
                if ctrl && !alt && matches!(key.code, KeyCode::Char('c' | 'C')) {
                    if let Some(a) = self.boot_abort.take() {
                        a.store(true, Ordering::Relaxed);
                    }
                    return Outcome::Continue;
                }
                if key.code == KeyCode::Esc {
                    // In quake mode, hide to scratchpad and let llama-server finish
                    // warming up silently so the next Alt+` is instant.
                    if !self.quake_mode
                        && let Some(a) = self.boot_abort.take()
                    {
                        a.store(true, Ordering::Relaxed);
                    }
                    return self.hide_or_close();
                }
                Outcome::Continue
            }
            Phase::FetchingModel { .. } => {
                if ctrl && !alt && matches!(key.code, KeyCode::Char('c' | 'C')) {
                    self.fetch_rx = None;
                    self.phase = Phase::Unavailable {
                        summary: "Model download cancelled".into(),
                        detail: "Press Enter to retry downloading Qwen3.5-0.8B (517 MB), or press ^M to choose another model.".into(),
                        can_fetch: true,
                        selected_action: 0,
                    };
                    self.sync_chrome();
                    return Outcome::Consumed;
                }
                if key.code == KeyCode::Esc {
                    return self.hide_or_close();
                }
                Outcome::Consumed
            }
            Phase::Dictating { .. } => {
                if key.code == KeyCode::Esc
                    || (ctrl && !alt && matches!(key.code, KeyCode::Char('c' | 'C')))
                {
                    self.finish_dictation(true);
                    return Outcome::Consumed;
                }
                if key.code == KeyCode::Enter
                    || (ctrl && !alt && matches!(key.code, KeyCode::Char('d' | 'D')))
                {
                    self.finish_dictation(false);
                    return Outcome::Consumed;
                }
                Outcome::Consumed
            }
            Phase::Transcribing { .. } => {
                if key.code == KeyCode::Esc
                    || (ctrl && !alt && matches!(key.code, KeyCode::Char('c' | 'C')))
                {
                    self.dictate_rx = None;
                    self.phase = Phase::Ready {
                        focus: ReadyFocus::Composer,
                    };
                    self.sync_chrome();
                    return Outcome::Consumed;
                }
                Outcome::Consumed
            }
            Phase::Unavailable {
                can_fetch,
                selected_action,
                ..
            } => {
                if ctrl && !alt && matches!(key.code, KeyCode::Char('c' | 'C')) {
                    return Outcome::Continue;
                }
                let can_fetch_val = *can_fetch;
                let min_act = if can_fetch_val { 0 } else { 1 };
                if *selected_action < min_act {
                    *selected_action = min_act;
                }
                match key.code {
                    KeyCode::Tab
                        if !ctrl && !alt && key.modifiers.contains(KeyModifiers::SHIFT) =>
                    {
                        *selected_action = if *selected_action <= min_act {
                            2
                        } else {
                            *selected_action - 1
                        };
                        Outcome::Consumed
                    }
                    KeyCode::Right | KeyCode::Tab if !ctrl && !alt => {
                        *selected_action = if *selected_action >= 2 {
                            min_act
                        } else {
                            *selected_action + 1
                        };
                        Outcome::Consumed
                    }
                    KeyCode::Left | KeyCode::BackTab if !ctrl && !alt => {
                        *selected_action = if *selected_action <= min_act {
                            2
                        } else {
                            *selected_action - 1
                        };
                        Outcome::Consumed
                    }
                    KeyCode::Enter if !ctrl && !alt => {
                        let chosen = *selected_action;
                        self.activate_unavailable_action(chosen);
                        Outcome::Consumed
                    }
                    KeyCode::Char('r' | 'R') if ctrl && !alt => {
                        self.start_boot();
                        Outcome::Consumed
                    }
                    KeyCode::Char('m' | 'M') if ctrl && !alt => {
                        self.open_model_picker();
                        Outcome::Consumed
                    }
                    KeyCode::Esc => self.hide_or_close(),
                    _ => Outcome::Continue,
                }
            }
            Phase::Ready { focus } => {
                let cur_focus = *focus;
                if ctrl && !alt {
                    match key.code {
                        KeyCode::Char('d' | 'D') => {
                            self.start_dictation();
                            return Outcome::Consumed;
                        }
                        KeyCode::Char('m' | 'M') => {
                            self.open_model_picker();
                            return Outcome::Consumed;
                        }
                        KeyCode::Char('t' | 'T') => {
                            self.open_tools_drawer();
                            return Outcome::Consumed;
                        }
                        KeyCode::Char('l' | 'L') => {
                            self.clear_session();
                            return Outcome::Consumed;
                        }
                        KeyCode::Char('y' | 'Y') => {
                            self.copy_last_reply();
                            return Outcome::Consumed;
                        }
                        KeyCode::Char('r' | 'R') => {
                            self.start_boot();
                            return Outcome::Consumed;
                        }
                        KeyCode::Char(d @ '1'..='4')
                            if self.transcript.is_empty() && self.input.text().is_empty() =>
                        {
                            let idx = (d as u8 - b'1') as usize;
                            let prompt = STARTER_PROMPTS[idx].0.to_string();
                            return self.submit_text(prompt);
                        }
                        KeyCode::Char('p' | 'P') if cur_focus == ReadyFocus::Composer => {
                            if !self.prompt_history.is_empty() {
                                let next = match self.history_cursor {
                                    None => self.prompt_history.len() - 1,
                                    Some(i) => i.saturating_sub(1),
                                };
                                self.history_cursor = Some(next);
                                self.input = Input::with_text(self.prompt_history[next].clone());
                            }
                            return Outcome::Consumed;
                        }
                        KeyCode::Char('n' | 'N') if cur_focus == ReadyFocus::Composer => {
                            if let Some(i) = self.history_cursor {
                                if i + 1 < self.prompt_history.len() {
                                    self.history_cursor = Some(i + 1);
                                    self.input =
                                        Input::with_text(self.prompt_history[i + 1].clone());
                                } else {
                                    self.history_cursor = None;
                                    self.input.clear();
                                }
                            }
                            return Outcome::Consumed;
                        }
                        KeyCode::Char('c' | 'C') => {
                            return Outcome::Continue;
                        }
                        _ => {}
                    }
                }

                if matches!(key.code, KeyCode::Tab | KeyCode::BackTab) && !ctrl && !alt {
                    if key.code == KeyCode::Tab
                        && !key.modifiers.contains(KeyModifiers::SHIFT)
                        && cur_focus == ReadyFocus::Composer
                        && self.autocomplete_slash()
                    {
                        return Outcome::Consumed;
                    }
                    let next = match cur_focus {
                        ReadyFocus::Composer => ReadyFocus::Transcript,
                        ReadyFocus::Transcript => ReadyFocus::Composer,
                    };
                    self.phase = Phase::Ready { focus: next };
                    return Outcome::Consumed;
                }

                if key.code == KeyCode::Esc {
                    if cur_focus == ReadyFocus::Transcript {
                        self.phase = Phase::Ready {
                            focus: ReadyFocus::Composer,
                        };
                        return Outcome::Consumed;
                    }
                    if !self.input.text().is_empty() {
                        self.input.clear();
                        return Outcome::Consumed;
                    }
                    return self.hide_or_close();
                }

                match cur_focus {
                    ReadyFocus::Transcript => match key.code {
                        KeyCode::Up | KeyCode::Char('k') if !ctrl && !alt => {
                            self.auto_follow = false;
                            self.scroll = self.scroll.saturating_sub(2);
                            Outcome::Consumed
                        }
                        KeyCode::Down | KeyCode::Char('j') if !ctrl && !alt => {
                            self.scroll = self.scroll.saturating_add(2);
                            Outcome::Consumed
                        }
                        KeyCode::Char('[') if !ctrl && !alt => {
                            self.step_selected_tool(-1);
                            Outcome::Consumed
                        }
                        KeyCode::Char(']') if !ctrl && !alt => {
                            self.step_selected_tool(1);
                            Outcome::Consumed
                        }
                        KeyCode::PageUp => {
                            self.auto_follow = false;
                            let step = self.transcript_height.get().max(4) as usize;
                            self.scroll = self.scroll.saturating_sub(step);
                            Outcome::Consumed
                        }
                        KeyCode::PageDown => {
                            let step = self.transcript_height.get().max(4) as usize;
                            self.scroll = self.scroll.saturating_add(step);
                            Outcome::Consumed
                        }
                        KeyCode::End => {
                            self.auto_follow = true;
                            Outcome::Consumed
                        }
                        KeyCode::Enter | KeyCode::Char(' ') => {
                            if let Some(idx) = self.selected_tool.or_else(|| {
                                self.transcript
                                    .iter()
                                    .rposition(|i| matches!(i, TranscriptItem::Tool(_)))
                            }) {
                                self.toggle_tool_card(idx);
                            }
                            Outcome::Consumed
                        }
                        _ => Outcome::Consumed,
                    },
                    ReadyFocus::Composer => match key.code {
                        KeyCode::Enter if !ctrl && !alt => self.submit_prompt(),
                        KeyCode::Up if !ctrl && !alt => {
                            if !self.prompt_history.is_empty() {
                                let next = match self.history_cursor {
                                    None => self.prompt_history.len() - 1,
                                    Some(i) => i.saturating_sub(1),
                                };
                                self.history_cursor = Some(next);
                                self.input = Input::with_text(self.prompt_history[next].clone());
                            }
                            Outcome::Consumed
                        }
                        KeyCode::Down if !ctrl && !alt => {
                            if let Some(i) = self.history_cursor {
                                if i + 1 < self.prompt_history.len() {
                                    self.history_cursor = Some(i + 1);
                                    self.input =
                                        Input::with_text(self.prompt_history[i + 1].clone());
                                } else {
                                    self.history_cursor = None;
                                    self.input.clear();
                                }
                            }
                            Outcome::Consumed
                        }
                        _ => {
                            self.input.handle(key);
                            Outcome::Consumed
                        }
                    },
                }
            }
        }
    }
}

fn transcribe_wav(wav_path: &std::path::Path, model: &std::path::Path) -> Result<String, String> {
    if !wav_path.is_file() || std::fs::metadata(wav_path).map(|m| m.len()).unwrap_or(0) <= 44 {
        return Err("Nothing was recorded".into());
    }
    let args = [
        "-t",
        "4",
        "-m",
        model.to_str().unwrap_or(""),
        "-f",
        wav_path.to_str().unwrap_or(""),
        "-l",
        "en",
        "-nt",
        "-np",
    ];
    let out = if have("taskset") && std::path::Path::new("/sys/devices/system/cpu/cpu7").exists() {
        std::process::Command::new("taskset")
            .args(["-c", "4-7", "whisper-cli"])
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
    } else {
        std::process::Command::new("whisper-cli")
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
    }
    .map_err(|e| format!("whisper-cli failed: {e}"))?;
    if !out.status.success() {
        return Err("Whisper transcription failed".into());
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    let cleaned = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('[') && !l.starts_with('('))
        .collect::<Vec<_>>()
        .join(" ");
    Ok(cleaned)
}

fn draw_rail_row(
    ctx: &mut BodyCtx,
    r_in: Rect,
    ry: &mut u16,
    label: &str,
    val: &str,
    role: Option<ColorRole>,
) {
    if *ry >= r_in.bottom() {
        return;
    }
    let rw = r_in.width;
    put_trunc(
        ctx.buf,
        r_in.x,
        *ry,
        label,
        9.min(rw),
        ctx.design.style(TextStyle::Dim),
    );
    let st = role
        .map(|r| Style::default().fg(ctx.design.color(r)))
        .unwrap_or_else(|| ctx.design.style(TextStyle::Body));
    put_trunc(
        ctx.buf,
        r_in.x + 9.min(rw),
        *ry,
        val,
        rw.saturating_sub(9),
        st,
    );
    *ry += 1;
}

fn wrap_text(text: &str, max_w: usize) -> Vec<String> {
    let w = max_w.max(12);
    let mut out = Vec::new();
    for raw_line in text.lines() {
        if raw_line.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in raw_line.split_whitespace() {
            if current.is_empty() {
                current.push_str(word);
            } else if current.chars().count() + 1 + word.chars().count() <= w {
                current.push(' ');
                current.push_str(word);
            } else {
                out.push(std::mem::take(&mut current));
                current.push_str(word);
            }
        }
        if !current.is_empty() {
            out.push(current);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    #[test]
    fn approval_gate_defaults_to_deny_and_esc_denies() {
        let design = Design::solarized();
        let mut s = AgentConsoleScreen::for_snapshot();
        s.phase = Phase::ApproveTool {
            tool_idx: 1,
            call: ParsedToolCall {
                id: "call_9".into(),
                name: "shell_exec".into(),
                arguments: json!({"command": "rm -rf /tmp/test"}),
                raw_args: "{\"command\":\"rm -rf /tmp/test\"}".into(),
            },
            destructive: true,
            selected: ApprovalChoice::Deny,
        };
        s.sync_chrome();
        assert_eq!(s.phase(), Some("approve_tool"));

        // Esc denies immediately (never executes).
        assert_eq!(s.key(press(KeyCode::Esc), &design), Outcome::Consumed);
        assert!(s.session_grants.is_empty());
    }

    #[test]
    fn ctrl_m_and_ctrl_t_open_and_close_drawers_cleanly() {
        let design = Design::solarized();
        let mut s = AgentConsoleScreen::for_snapshot();
        assert_eq!(s.phase(), Some("ready"));

        assert_eq!(s.key(ctrl('m'), &design), Outcome::Consumed);
        assert_eq!(s.phase(), Some("model_picker"));
        assert_eq!(s.key(press(KeyCode::Esc), &design), Outcome::Consumed);
        assert_eq!(s.phase(), Some("ready"));

        assert_eq!(s.key(ctrl('t'), &design), Outcome::Consumed);
        assert_eq!(s.phase(), Some("tools_drawer"));
        assert_eq!(s.key(press(KeyCode::Esc), &design), Outcome::Consumed);
        assert_eq!(s.phase(), Some("ready"));
    }

    #[test]
    fn ctrl_b_toggles_inspector_rail_and_ctrl_l_clears_session() {
        let design = Design::solarized();
        let mut s = AgentConsoleScreen::for_snapshot();
        assert!(s.show_rail);
        assert_eq!(s.key(ctrl('b'), &design), Outcome::Consumed);
        assert!(!s.show_rail);

        assert!(!s.transcript.is_empty());
        assert_eq!(s.key(ctrl('l'), &design), Outcome::Consumed);
        assert!(s.transcript.is_empty());
        assert!(s.used_tokens > 0 && s.used_tokens < 800);
    }

    #[test]
    fn ctrl_x_toggles_sheet_height_and_slash_commands_work() {
        let design = Design::solarized();
        let mut s = AgentConsoleScreen::for_snapshot();
        assert!(!s.sheet_tall);
        assert_eq!(s.key(ctrl('x'), &design), Outcome::Consumed);
        assert!(s.sheet_tall);
        assert_eq!(s.key(press(KeyCode::F(11)), &design), Outcome::Consumed);
        assert!(!s.sheet_tall);

        // Slash autocomplete completes `/m` -> `/model`.
        s.input = Input::with_text("/m");
        assert_eq!(s.key(press(KeyCode::Tab), &design), Outcome::Consumed);
        assert_eq!(s.input.text(), "/model");

        // `/quit` cleanly exits with OK.
        s.input = Input::with_text("/quit");
        assert_eq!(
            s.key(press(KeyCode::Enter), &design),
            Outcome::Done(hayato_ui::app::exit::OK)
        );
    }

    #[test]
    fn ctrl_1_triggers_starter_prompt_when_empty() {
        let design = Design::solarized();
        let mut s = AgentConsoleScreen::for_snapshot();
        s.clear_session();
        assert!(s.transcript.is_empty());
        assert_eq!(s.key(ctrl('1'), &design), Outcome::Consumed);
        assert!(matches!(
            s.transcript.first(),
            Some(TranscriptItem::User(t)) if t == STARTER_PROMPTS[0].0
        ));
    }

    #[test]
    fn unavailable_phase_supports_action_navigation_and_click() {
        let design = Design::solarized();
        let mut s = AgentConsoleScreen::for_snapshot();
        s.phase = Phase::Unavailable {
            summary: "Not fetched".into(),
            detail: "Details".into(),
            can_fetch: true,
            selected_action: 0,
        };
        assert_eq!(s.key(press(KeyCode::Right), &design), Outcome::Consumed);
        assert!(matches!(
            s.phase,
            Phase::Unavailable {
                selected_action: 1,
                ..
            }
        ));
        // Clicking action 1 opens ModelPicker.
        assert_eq!(s.click(Some(HIT_UNAVAIL_BASE + 1)), Outcome::Consumed);
        assert_eq!(s.phase(), Some("model_picker"));
    }
}
