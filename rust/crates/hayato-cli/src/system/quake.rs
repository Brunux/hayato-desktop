//! The Quake console (`hayato quake`, `Alt+\``).
//!
//! A floating editorial drop sheet that slides in below Waybar on the focused
//! monitor and hides back into Sway's scratchpad on the same key, preserving
//! the live agent session and scrollback in between.
//!
//! By default (`~/.config/hayato/quake.conf` absent or `backend=local`), the
//! Quake console always launches Hayato's native on-device Qwen + MCP harness
//! (`hayato agent-console --quake`), even when external coding CLIs like
//! `opencode` or `claude` are installed. Users can explicitly opt in to an
//! external coding CLI (`backend=agent:<binary>`) or a login shell
//! (`backend=shell`) from `Agents · Console` or `hayato quake backend`.
//!
//! Geometry is computed from the focused workspace's `rect` in `get_tree`
//! (which already excludes Waybar's top exclusive zone and supports multi-head
//! setups): 12 px side inset matching Waybar and tiled gaps, 8 px gap below
//! Waybar, `border pixel 2` (inheriting the active theme's focused accent), and
//! switchable `Peek` (60%) / `Tall` (88%) heights applied in a single atomic
//! `swaymsg` command.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{agents, have, out, spawn_detached_argv};

/// The app-id in `config.d/34-agent-console.conf` and in every `swaymsg`
/// criteria below. One string, so the rule and the toggle cannot disagree.
pub const APP_ID: &str = "hayato-quake";

/// Default ("Peek") sheet height percentage of the focused workspace height,
/// leaving the bottom 40% of the underlying workspace visible and clickable.
pub const HEIGHT_PERCENT: u32 = 60;

/// Expanded ("Tall") sheet height percentage of the focused workspace height.
pub const TALL_HEIGHT_PERCENT: u32 = 88;

/// Horizontal margin from workspace edges (matches Waybar & Sway outer+inner 12 px rail).
pub const SIDE_INSET_PX: i32 = 12;

/// Vertical breathing room below Waybar's exclusive zone (matches Sway `gaps inner 8`).
pub const TOP_INSET_PX: i32 = 8;

/// Bottom safety margin in `Tall` mode so the sheet still reads as a floating overlay.
pub const BOTTOM_MARGIN_PX: i32 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsoleState {
    /// No console window in the tree: the next toggle starts one.
    Absent,
    /// The window is in the scratchpad.
    Hidden,
    /// The window is on a workspace and can be typed into.
    Visible,
}

impl ConsoleState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::Hidden => "hidden",
            Self::Visible => "visible",
        }
    }
}

/// Internal multi-monitor location read from `swaymsg -t get_tree -r`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConsoleLocation {
    Absent,
    Hidden,
    VisibleOnFocused,
    VisibleOtherOutput,
}

impl ConsoleLocation {
    fn state(self) -> ConsoleState {
        match self {
            Self::Absent => ConsoleState::Absent,
            Self::Hidden => ConsoleState::Hidden,
            Self::VisibleOnFocused | Self::VisibleOtherOutput => ConsoleState::Visible,
        }
    }
}

/// Sheet height preset persisted in `~/.config/hayato/quake.conf`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SheetHeight {
    #[default]
    Peek,
    Tall,
}

impl SheetHeight {
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Peek => "peek",
            Self::Tall => "tall",
        }
    }

    pub const fn percent(self) -> u32 {
        match self {
            Self::Peek => HEIGHT_PERCENT,
            Self::Tall => TALL_HEIGHT_PERCENT,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Peek => "Peek 60%",
            Self::Tall => "Tall 88%",
        }
    }

    pub const fn toggled(self) -> Self {
        match self {
            Self::Peek => Self::Tall,
            Self::Tall => Self::Peek,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "peek" | "compact" | "60" | "60%" => Some(Self::Peek),
            "tall" | "expanded" | "full" | "88" | "88%" => Some(Self::Tall),
            _ => None,
        }
    }
}

/// Which session runs inside `hayato-quake` (`~/.config/hayato/quake.conf`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum QuakeBackend {
    /// Hayato's native local Qwen + MCP harness (`hayato agent-console --quake`).
    #[default]
    Local,
    /// Explicitly selected external coding CLI (`opencode`, `claude`, `codex`, etc.).
    Agent(String),
    /// Plain login shell in `~/Work`.
    Shell,
}

impl QuakeBackend {
    pub fn slug(&self) -> String {
        match self {
            Self::Local => "local".to_string(),
            Self::Agent(bin) => format!("agent:{bin}"),
            Self::Shell => "shell".to_string(),
        }
    }

    pub fn display_label(&self) -> String {
        match self {
            Self::Local => "Hayato Agent Console (local)".to_string(),
            Self::Agent(bin) => agents::AGENTS
                .iter()
                .find(|a| a.binary == bin)
                .map(|a| format!("{} (external CLI)", a.name))
                .unwrap_or_else(|| format!("{bin} (external CLI)")),
            Self::Shell => "Login shell (~/Work)".to_string(),
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim();
        if s.eq_ignore_ascii_case("local") || s.eq_ignore_ascii_case("hayato") {
            return Some(Self::Local);
        }
        if s.eq_ignore_ascii_case("shell") {
            return Some(Self::Shell);
        }
        if let Some(bin) = s.strip_prefix("agent:") {
            let bin = bin.trim();
            if !bin.is_empty() && agents::AGENTS.iter().any(|a| a.binary == bin) {
                return Some(Self::Agent(bin.to_string()));
            }
            return None;
        }
        if agents::AGENTS.iter().any(|a| a.binary == s) {
            return Some(Self::Agent(s.to_string()));
        }
        None
    }
}

/// Persistent Quake sheet configuration (`~/.config/hayato/quake.conf`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuakeConfig {
    pub backend: QuakeBackend,
    pub height: SheetHeight,
}

impl QuakeConfig {
    pub fn path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/root".into()))
                    .join(".config")
            });
        base.join("hayato/quake.conf")
    }

    pub fn parse(text: &str) -> Self {
        let mut cfg = Self::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k.trim() {
                "backend" => {
                    if let Some(b) = QuakeBackend::parse(v) {
                        cfg.backend = b;
                    }
                }
                "height" => {
                    if let Some(h) = SheetHeight::parse(v) {
                        cfg.height = h;
                    }
                }
                _ => {}
            }
        }
        cfg
    }

    pub fn format(&self) -> String {
        format!(
            "# Hayato Quake console settings (managed by hayato quake)\nbackend={}\nheight={}\n",
            self.backend.slug(),
            self.height.slug(),
        )
    }

    pub fn load() -> Self {
        fs::read_to_string(Self::path())
            .map(|s| Self::parse(&s))
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path();
        hayato_theme::store::write_atomic(&path, &self.format())
            .map_err(|e| format!("failed to save {}: {e}", path.display()))
    }
}

/// Focused workspace rectangle (plus its parent output origin when known)
/// extracted from `swaymsg -t get_tree -r`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// Horizontal gap Sway already applied between the output edge and `x`.
    pub already_inset_x: i32,
    /// Vertical clearance Sway already applied below the top bar (`>= 8` means
    /// Waybar + top outer/inner gaps are already accounted for).
    pub already_inset_y: i32,
}

impl Default for WorkRect {
    fn default() -> Self {
        Self {
            x: 0,
            y: 40,
            width: 1366,
            height: 872,
            already_inset_x: 0,
            already_inset_y: 0,
        }
    }
}

/// Pixel geometry for the floating Quake drop sheet on the focused output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SheetRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Compute the 12 px rail-aligned floating editorial drop-sheet geometry below
/// Waybar without double-applying Sway's existing workspace gaps.
pub fn sheet_rect_for(ws: WorkRect, preset: SheetHeight) -> SheetRect {
    let inset_x = if ws.width > 120 {
        (SIDE_INSET_PX - ws.already_inset_x).max(0)
    } else {
        0
    };
    let inset_y = if ws.height > 120 {
        (TOP_INSET_PX - ws.already_inset_y).max(0)
    } else {
        0
    };
    let width = (ws.width - inset_x * 2).max(320);
    let raw_h = ((ws.height as i64) * (preset.percent() as i64) / 100) as i32;
    let max_h = (ws.height - BOTTOM_MARGIN_PX).max(240);
    let height = match preset {
        SheetHeight::Peek => raw_h.min(max_h).max(240),
        SheetHeight::Tall => raw_h.min(max_h).max(280),
    };
    SheetRect {
        x: ws.x + inset_x,
        y: ws.y + inset_y,
        width,
        height,
    }
}

fn tree() -> Option<String> {
    out(&["swaymsg", "-t", "get_tree", "-r"])
}

fn read_raw_rect(node: &Value) -> Option<(i32, i32, i32, i32)> {
    let r = node.get("rect")?;
    let width = r.get("width")?.as_i64()? as i32;
    let height = r.get("height")?.as_i64()? as i32;
    if width <= 0 || height <= 0 {
        return None;
    }
    Some((
        r.get("x").and_then(Value::as_i64).unwrap_or(0) as i32,
        r.get("y").and_then(Value::as_i64).unwrap_or(0) as i32,
        width,
        height,
    ))
}

fn subtree_focused(node: &Value) -> bool {
    if node
        .get("focused")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return true;
    }
    for key in ["nodes", "floating_nodes"] {
        if let Some(children) = node.get(key).and_then(Value::as_array)
            && children.iter().any(subtree_focused)
        {
            return true;
        }
    }
    false
}

fn find_focused_workspace_rect(node: &Value) -> Option<WorkRect> {
    let mut fallback: Option<WorkRect> = None;
    fn walk(
        node: &Value,
        out_rect: Option<(i32, i32, i32, i32)>,
        fallback: &mut Option<WorkRect>,
    ) -> Option<WorkRect> {
        let cur_out = if node.get("type").and_then(Value::as_str) == Some("output") {
            read_raw_rect(node).or(out_rect)
        } else {
            out_rect
        };
        let is_ws = node.get("type").and_then(Value::as_str) == Some("workspace");
        let name = node.get("name").and_then(Value::as_str).unwrap_or("");
        if is_ws
            && name != "__i3_scratch"
            && let Some((x, y, width, height)) = read_raw_rect(node)
        {
            let already_inset_x = cur_out.map_or(0, |(ox, _, _, _)| (x - ox).max(0));
            // Sway's workspace `y` includes Waybar's ~40 px exclusive zone plus
            // top outer+inner gaps; if `y - oy` exceeds 44 px, the top breathing
            // gap below Waybar is already present.
            let already_inset_y = cur_out.map_or(0, |(_, oy, _, _)| (y - oy - 40).max(0));
            let rect = WorkRect {
                x,
                y,
                width,
                height,
                already_inset_x,
                already_inset_y,
            };
            if fallback.is_none() {
                *fallback = Some(rect);
            }
            if subtree_focused(node) {
                return Some(rect);
            }
        }
        for key in ["nodes", "floating_nodes"] {
            if let Some(children) = node.get(key).and_then(Value::as_array) {
                for child in children {
                    if let Some(found) = walk(child, cur_out, fallback) {
                        return Some(found);
                    }
                }
            }
        }
        None
    }
    walk(node, None, &mut fallback).or(fallback)
}

fn find_console_location(node: &Value, in_focused_ws: bool) -> Option<ConsoleLocation> {
    let is_ws = node.get("type").and_then(Value::as_str) == Some("workspace");
    let ws_name = node.get("name").and_then(Value::as_str).unwrap_or("");
    let next_focused_ws = if is_ws {
        ws_name != "__i3_scratch" && subtree_focused(node)
    } else {
        in_focused_ws
    };

    if node.get("app_id").and_then(Value::as_str) == Some(APP_ID) {
        let visible = node
            .get("visible")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        return Some(if !visible {
            ConsoleLocation::Hidden
        } else if next_focused_ws {
            ConsoleLocation::VisibleOnFocused
        } else {
            ConsoleLocation::VisibleOtherOutput
        });
    }
    for key in ["nodes", "floating_nodes"] {
        let Some(children) = node.get(key).and_then(Value::as_array) else {
            continue;
        };
        for child in children {
            if let Some(loc) = find_console_location(child, next_focused_ws) {
                return Some(loc);
            }
        }
    }
    None
}

fn inspect_tree(text: &str) -> (ConsoleLocation, WorkRect) {
    let Ok(root) = serde_json::from_str::<Value>(text) else {
        return (ConsoleLocation::Absent, WorkRect::default());
    };
    let ws = find_focused_workspace_rect(&root).unwrap_or_default();
    let has_focused_ws = root.get("nodes").is_some()
        && find_focused_workspace_rect(&root).is_some()
        && subtree_focused(&root);
    // When test fixtures omit `focused: true` on workspaces, treat a visible console
    // as on the focused output so simple tree fixtures keep reporting `Visible`.
    let loc = match find_console_location(&root, !has_focused_ws) {
        None => ConsoleLocation::Absent,
        Some(ConsoleLocation::VisibleOtherOutput) if !has_focused_ws => {
            ConsoleLocation::VisibleOnFocused
        }
        Some(other) => other,
    };
    (loc, ws)
}

/// Where the console is, read from a `swaymsg -t get_tree -r` document. Pure,
/// so the toggle's one interesting question is a test instead of a click.
pub fn state_from_tree(text: &str) -> ConsoleState {
    inspect_tree(text).0.state()
}

pub fn state() -> Option<ConsoleState> {
    tree().map(|text| state_from_tree(&text))
}

fn sway(command: &str) -> Result<(), String> {
    super::checked(&["swaymsg", command]).map(|_| ())
}

fn criteria() -> String {
    format!("[app_id=\"{APP_ID}\"]")
}

fn hide() -> Result<(), String> {
    sway(&format!("{} move scratchpad", criteria()))
}

/// Atomic single-IPC show + floating drop-sheet placement below Waybar.
///
/// When `from_scratchpad` is true, the window is already hidden in the
/// scratchpad, so a single `scratchpad show, floating enable, border pixel 2,
/// resize set ..., move absolute position ...` eliminates the old 3-command
/// center-flash flicker. When `from_scratchpad` is false (initial spawn or
/// pulling from another output), `move scratchpad` precedes `scratchpad show`
/// inside the same atomic command.
fn show_cmd(rect: SheetRect, from_scratchpad: bool) -> String {
    let c = criteria();
    let prefix = if from_scratchpad {
        "scratchpad show"
    } else {
        "move scratchpad, scratchpad show"
    };
    format!(
        "{c} {prefix}, floating enable, border pixel 2, resize set width {} px height {} px, move absolute position {} {}",
        rect.width, rect.height, rect.x, rect.y
    )
}

fn resize_cmd(rect: SheetRect) -> String {
    let c = criteria();
    format!(
        "{c} resize set width {} px height {} px, move absolute position {} {}",
        rect.width, rect.height, rect.x, rect.y
    )
}

fn show_at(rect: SheetRect, from_scratchpad: bool) -> Result<(), String> {
    sway(&show_cmd(rect, from_scratchpad))
}

fn work_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/root".to_string());
    let work = PathBuf::from(&home).join("Work");
    if work.is_dir() {
        work
    } else {
        PathBuf::from(home)
    }
}

fn shell_line_for(shell: &str) -> String {
    format!("exec '{}' -l", shell.replace('\'', "'\\''"))
}

/// The title and the `bash -lc` line the console runs for a given `QuakeBackend`.
///
/// Default (`QuakeBackend::Local`) ALWAYS runs Hayato's native local agent
/// harness (`hayato agent-console --quake`), never silently hijacked by
/// preinstalled external CLIs like `opencode`.
pub fn console_session_for(backend: &QuakeBackend, dir: &Path) -> (String, String) {
    let local_console = || {
        (
            "Hayato Agent Console".to_string(),
            "exec env HAYATO_UI=1 hayato agent-console --quake".to_string(),
        )
    };
    match backend {
        QuakeBackend::Local => local_console(),
        QuakeBackend::Shell => {
            let shell = std::env::var("SHELL")
                .ok()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "/bin/bash".to_string());
            ("Hayato Quake Shell".to_string(), shell_line_for(&shell))
        }
        QuakeBackend::Agent(binary) => {
            let Some(agent) = agents::AGENTS
                .iter()
                .find(|a| a.binary == binary && agents::is_installed(a.binary))
            else {
                return local_console();
            };
            let account = agents::default_account(agent);
            agents::console_session(agent, account.as_deref(), dir).unwrap_or_else(local_console)
        }
    }
}

fn spawn_console(cfg: &QuakeConfig, rect: SheetRect) -> Result<(), String> {
    if !have("foot") {
        return Err("foot is missing - install foot".to_string());
    }
    let workdir = work_dir();
    let (title, line) = console_session_for(&cfg.backend, &workdir);
    let dir = workdir.display().to_string();
    let title = format!("--title={title}");
    let app_id = format!("--app-id={APP_ID}");
    let size_arg = format!("--window-size-pixels={}x{}", rect.width, rect.height);
    spawn_detached_argv(
        "foot",
        &[
            &app_id,
            &size_arg,
            &title,
            "--working-directory",
            &dir,
            "-e",
            "bash",
            "-lc",
            &line,
        ],
    );
    Ok(())
}

fn wait_for_window(timeout: Duration) -> Option<ConsoleState> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(state) = state()
            && state != ConsoleState::Absent
        {
            return Some(state);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

/// Show, hide, pull to focused output, or start the console. Returns the line
/// the caller prints, so a keybinding and `hayato quake` say the same thing.
pub fn toggle() -> Result<String, String> {
    let raw = tree().ok_or("swaymsg cannot read the window tree - is this a Sway session?")?;
    let (loc, ws) = inspect_tree(&raw);
    let cfg = QuakeConfig::load();
    let rect = sheet_rect_for(ws, cfg.height);
    match loc {
        ConsoleLocation::VisibleOnFocused => {
            hide()?;
            Ok("Agent console hidden".to_string())
        }
        ConsoleLocation::VisibleOtherOutput => {
            show_at(rect, false)?;
            Ok("Agent console moved to focused monitor".to_string())
        }
        ConsoleLocation::Hidden => {
            show_at(rect, true)?;
            Ok("Agent console shown".to_string())
        }
        ConsoleLocation::Absent => {
            spawn_console(&cfg, rect)?;
            if wait_for_window(Duration::from_secs(3)).is_none() {
                return Err("the console window did not appear".to_string());
            }
            show_at(rect, false)?;
            Ok("Agent console opened".to_string())
        }
    }
}

/// Persist and live-apply a sheet height preset (`Peek` 60% or `Tall` 88%).
pub fn apply_height(target: Option<SheetHeight>) -> Result<SheetHeight, String> {
    let mut cfg = QuakeConfig::load();
    let next = target.unwrap_or_else(|| cfg.height.toggled());
    cfg.height = next;
    cfg.save()?;
    if let Some(raw) = tree() {
        let (loc, ws) = inspect_tree(&raw);
        if loc != ConsoleLocation::Absent && loc != ConsoleLocation::Hidden {
            let rect = sheet_rect_for(ws, next);
            let _ = sway(&resize_cmd(rect));
        }
    }
    Ok(next)
}

const USAGE: &str = "\
usage: hayato quake [toggle|show|hide|status|height|backend]

  toggle                 show, hide, pull to focused monitor, or start (default)
  show                   show or start the console on the focused monitor
  hide                   send the console to the scratchpad
  status                 print absent, hidden or visible
  height [toggle|peek|tall]
                         switch or query sheet height (Peek 60% / Tall 88%)
  backend [local|shell|agent:<name>]
                         set or query the Quake console backend (default: local)
";

pub fn run(args: &[String]) -> i32 {
    let action = args.first().map(String::as_str).unwrap_or("toggle");
    let result = match action {
        "toggle" => toggle(),
        "show" => match tree() {
            Some(raw) => {
                let (loc, ws) = inspect_tree(&raw);
                let cfg = QuakeConfig::load();
                let rect = sheet_rect_for(ws, cfg.height);
                match loc {
                    ConsoleLocation::VisibleOnFocused => Ok("Agent console shown".to_string()),
                    ConsoleLocation::VisibleOtherOutput => {
                        show_at(rect, false).map(|()| "Agent console shown".to_string())
                    }
                    ConsoleLocation::Hidden => {
                        show_at(rect, true).map(|()| "Agent console shown".to_string())
                    }
                    ConsoleLocation::Absent => spawn_console(&cfg, rect)
                        .and_then(|()| {
                            wait_for_window(Duration::from_secs(3))
                                .ok_or_else(|| "the console window did not appear".to_string())
                        })
                        .and_then(|_| show_at(rect, false))
                        .map(|()| "Agent console opened".to_string()),
                }
            }
            None => Err("swaymsg cannot read the window tree".to_string()),
        },
        "hide" => match state() {
            Some(ConsoleState::Absent) => Ok("Agent console hidden".to_string()),
            Some(_) => hide().map(|()| "Agent console hidden".to_string()),
            None => Err("swaymsg cannot read the window tree".to_string()),
        },
        "status" | "--status" => match state() {
            Some(state) => Ok(state.label().to_string()),
            None => Err("swaymsg cannot read the window tree".to_string()),
        },
        "height" => match args.get(1).map(String::as_str) {
            None => Ok(QuakeConfig::load().height.slug().to_string()),
            Some("toggle") => apply_height(None).map(|h| h.slug().to_string()),
            Some(raw) => match SheetHeight::parse(raw) {
                Some(preset) => apply_height(Some(preset)).map(|h| h.slug().to_string()),
                None => Err(format!(
                    "unknown height `{raw}` (expected toggle, peek, or tall)"
                )),
            },
        },
        "backend" => match args.get(1).map(String::as_str) {
            None => Ok(QuakeConfig::load().backend.slug()),
            Some(raw) => match QuakeBackend::parse(raw) {
                Some(backend) => {
                    let mut cfg = QuakeConfig::load();
                    cfg.backend = backend;
                    cfg.save().map(|()| cfg.backend.slug())
                }
                None => Err(format!(
                    "unknown backend `{raw}` (expected local, shell, or agent:<name>)"
                )),
            },
        },
        "-h" | "--help" | "help" => {
            print!("{USAGE}");
            return crate::EXIT_OK;
        }
        other => {
            eprintln!("hayato quake: unknown action `{other}`");
            eprint!("{USAGE}");
            return crate::EXIT_USAGE;
        }
    };
    match result {
        Ok(line) => {
            println!("{line}");
            crate::EXIT_OK
        }
        Err(reason) => {
            eprintln!("hayato quake: {reason}");
            crate::EXIT_FAILED
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree_with(app_id: &str, visible: bool) -> String {
        format!(
            r#"{{"name":"root","visible":true,"nodes":[
                {{"name":"eDP-1","visible":true,"nodes":[
                    {{"type":"workspace","name":"1","visible":true,"rect":{{"x":0,"y":40,"width":1366,"height":872}},"nodes":[],"floating_nodes":[
                        {{"app_id":"{app_id}","visible":{visible},"nodes":[]}}
                    ]}}
                ]}}
            ]}}"#
        )
    }

    #[test]
    fn a_missing_console_is_absent() {
        assert_eq!(
            state_from_tree(&tree_with("foot", true)),
            ConsoleState::Absent
        );
        assert_eq!(state_from_tree("not json"), ConsoleState::Absent);
    }

    #[test]
    fn a_visible_console_is_on_a_workspace() {
        assert_eq!(
            state_from_tree(&tree_with(APP_ID, true)),
            ConsoleState::Visible
        );
    }

    #[test]
    fn a_scratchpad_console_is_hidden() {
        assert_eq!(
            state_from_tree(&tree_with(APP_ID, false)),
            ConsoleState::Hidden
        );
    }

    #[test]
    fn the_console_is_found_inside_floating_nodes() {
        let text = format!(
            r#"{{"nodes":[],"floating_nodes":[
                {{"app_id":"hayato-pick","visible":true}},
                {{"app_id":"{APP_ID}","visible":true}}
            ]}}"#
        );
        assert_eq!(state_from_tree(&text), ConsoleState::Visible);
    }

    #[test]
    fn multi_monitor_detects_other_output_and_focused_workspace_rect() {
        let tree = format!(
            r#"{{"type":"root","nodes":[
                {{"type":"output","name":"eDP-1","nodes":[
                    {{"type":"workspace","name":"1","focused":false,"rect":{{"x":0,"y":40,"width":1366,"height":872}},"nodes":[],"floating_nodes":[
                        {{"app_id":"{APP_ID}","visible":true,"focused":false,"nodes":[]}}
                    ]}}
                ]}},
                {{"type":"output","name":"DP-1","nodes":[
                    {{"type":"workspace","name":"2","focused":true,"rect":{{"x":1366,"y":40,"width":1920,"height":1160}},"nodes":[
                        {{"app_id":"foot","focused":true,"nodes":[]}}
                    ],"floating_nodes":[]}}
                ]}}
            ]}}"#
        );
        let (loc, ws) = inspect_tree(&tree);
        assert_eq!(loc, ConsoleLocation::VisibleOtherOutput);
        assert_eq!(
            ws,
            WorkRect {
                x: 1366,
                y: 40,
                width: 1920,
                height: 1160,
                already_inset_x: 0,
                already_inset_y: 0,
            }
        );
        let peek = sheet_rect_for(ws, SheetHeight::Peek);
        assert_eq!(peek.x, 1366 + SIDE_INSET_PX);
        assert_eq!(peek.y, 40 + TOP_INSET_PX);
        assert_eq!(peek.width, 1920 - SIDE_INSET_PX * 2);
        assert_eq!(peek.height, (1160 * 60) / 100);

        // When Sway already applies outer+inner gaps (e.g. x=12, y=52 on a 1366x912
        // output), sheet_rect_for aligns flush with Waybar instead of double-insetting.
        let gapped = WorkRect {
            x: 12,
            y: 52,
            width: 1342,
            height: 848,
            already_inset_x: 12,
            already_inset_y: 12,
        };
        let gapped_peek = sheet_rect_for(gapped, SheetHeight::Peek);
        assert_eq!(gapped_peek.x, 12);
        assert_eq!(gapped_peek.y, 52);
        assert_eq!(gapped_peek.width, 1342);

        let tall = sheet_rect_for(ws, SheetHeight::Tall);
        assert_eq!(tall.x, peek.x);
        assert_eq!(tall.y, peek.y);
        assert_eq!(tall.width, peek.width);
        assert_eq!(tall.height, (1160 * 88) / 100);
    }

    #[test]
    fn default_config_always_selects_hayato_agent_console() {
        let cfg = QuakeConfig::default();
        assert_eq!(cfg.backend, QuakeBackend::Local);
        assert_eq!(cfg.height, SheetHeight::Peek);
        let (title, cmd) = console_session_for(&cfg.backend, Path::new("/tmp"));
        assert_eq!(title, "Hayato Agent Console");
        assert!(
            cmd.contains("hayato agent-console --quake"),
            "default Quake backend must launch hayato agent-console --quake, got {cmd}"
        );
    }

    #[test]
    fn quake_config_round_trips_backend_and_height() {
        let cfg = QuakeConfig {
            backend: QuakeBackend::Agent("opencode".into()),
            height: SheetHeight::Tall,
        };
        let parsed = QuakeConfig::parse(&cfg.format());
        assert_eq!(parsed, cfg);
    }

    #[test]
    fn atomic_show_command_places_sheet_below_waybar_with_border() {
        let rect = sheet_rect_for(WorkRect::default(), SheetHeight::Peek);
        let from_hidden = show_cmd(rect, true);
        assert!(from_hidden.starts_with(r#"[app_id="hayato-quake"] scratchpad show,"#));
        assert!(from_hidden.contains("border pixel 2"));
        assert!(from_hidden.contains("move absolute position 12 48"));

        let from_spawn = show_cmd(rect, false);
        assert!(from_spawn.contains("move scratchpad, scratchpad show"));
    }

    #[test]
    fn the_fallback_shell_is_a_login_shell() {
        assert_eq!(shell_line_for("/bin/bash"), "exec '/bin/bash' -l");
        assert_eq!(shell_line_for("/opt/my shell"), "exec '/opt/my shell' -l");
    }

    #[test]
    fn the_console_takes_the_top_sixty_percent() {
        assert_eq!(HEIGHT_PERCENT, 60);
        assert_eq!(TALL_HEIGHT_PERCENT, 88);
        assert_eq!(APP_ID, "hayato-quake");
    }
}
