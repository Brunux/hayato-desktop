//! Tool registry, in-process `hayato-mcp` dispatch, and bounded local workspace ops.
//!
//! Two tool origins share one catalog and one JSON-Schema OpenAI function-calling
//! representation:
//! - **MCP (`hayato-mcp`)**: all `Read`, `Act`, and `Propose` tools from
//!   `hayato_mcp::manifest::TOOLS`, executed in-process through
//!   `hayato_mcp::Server<crate::mcp::Desk>` so every schema check, rate limit,
//!   and `mcp.log` audit entry applies identically to external MCP clients.
//! - **Local workspace ops**: bounded read-only helpers (`read_file`, `list_dir`,
//!   `grep_files`) that auto-run, plus gated `Confirm`-tier ops (`shell_exec`,
//!   `write_file`) that always pause for explicit human approval (`ApproveTool`).

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use hayato_mcp::{CallLog, Server, Tier, manifest};
use serde_json::{Map, Value, json};

use crate::mcp::Desk;
use crate::version;

const MAX_READ_BYTES: usize = 16 * 1024;
const MAX_READ_LINES: usize = 200;
const MAX_LIST_ENTRIES: usize = 100;
const MAX_GREP_MATCHES: usize = 40;
const MAX_SHELL_BYTES: usize = 16 * 1024;
const SHELL_TIMEOUT: Duration = Duration::from_secs(30);

/// Permission tier shown on tool cards and in the Tools drawer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolTier {
    Read,
    Act,
    Propose,
    Confirm,
}

impl ToolTier {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Act => "act",
            Self::Propose => "propose",
            Self::Confirm => "confirm",
        }
    }

    pub const fn requires_approval(self) -> bool {
        matches!(self, Self::Confirm)
    }
}

/// Where a tool lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolOrigin {
    Mcp,
    Local,
}

impl ToolOrigin {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Mcp => "mcp",
            Self::Local => "local",
        }
    }
}

/// One row in the `ToolsDrawer` (`^T`) catalog.
#[derive(Clone, Debug)]
pub struct ToolCatalogEntry {
    pub name: String,
    pub tier: ToolTier,
    pub origin: ToolOrigin,
    pub description: String,
}

/// A parsed tool invocation emitted by the local model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
    pub raw_args: String,
}

/// Outcome of executing a tool call.
#[derive(Clone, Debug)]
pub struct ToolExecResult {
    pub ok: bool,
    pub summary: String,
    pub output: String,
    pub elapsed_ms: u64,
    /// True when the failure was a schema/unknown-tool mistake the small model
    /// can self-correct on an automatic retry.
    pub retryable_schema_error: bool,
}

/// Build the unified tool catalog (`hayato-mcp` + 5 local workspace ops).
pub fn catalog() -> Vec<ToolCatalogEntry> {
    let mut entries = Vec::new();
    for spec in manifest::TOOLS {
        let tier = match spec.tier {
            Tier::Read => ToolTier::Read,
            Tier::Act => ToolTier::Act,
            Tier::Propose => ToolTier::Propose,
            Tier::Refuse => continue,
        };
        entries.push(ToolCatalogEntry {
            name: spec.name.to_string(),
            tier,
            origin: ToolOrigin::Mcp,
            description: spec.description.to_string(),
        });
    }
    entries.extend([
        ToolCatalogEntry {
            name: "read_file".into(),
            tier: ToolTier::Read,
            origin: ToolOrigin::Local,
            description: "Read a UTF-8 file in the workspace (max 200 lines / 16 KiB)".into(),
        },
        ToolCatalogEntry {
            name: "list_dir".into(),
            tier: ToolTier::Read,
            origin: ToolOrigin::Local,
            description: "List files and directories inside a workspace path (max 100)".into(),
        },
        ToolCatalogEntry {
            name: "grep_files".into(),
            tier: ToolTier::Read,
            origin: ToolOrigin::Local,
            description: "Search for a text pattern inside the workspace (max 40 matches)".into(),
        },
        ToolCatalogEntry {
            name: "shell_exec".into(),
            tier: ToolTier::Confirm,
            origin: ToolOrigin::Local,
            description: "Run a shell command in the workspace (requires explicit approval)".into(),
        },
        ToolCatalogEntry {
            name: "write_file".into(),
            tier: ToolTier::Confirm,
            origin: ToolOrigin::Local,
            description: "Write text to a file in the workspace (requires explicit approval)"
                .into(),
        },
    ]);
    entries
}

/// Count `(read, act, propose)` tools from `hayato-mcp`.
pub fn mcp_tier_counts() -> (usize, usize, usize) {
    let mut r = 0;
    let mut a = 0;
    let mut p = 0;
    for spec in manifest::TOOLS {
        match spec.tier {
            Tier::Read => r += 1,
            Tier::Act => a += 1,
            Tier::Propose => p += 1,
            Tier::Refuse => {}
        }
    }
    (r, a, p)
}

/// Lookup `(origin, tier)` for a tool name.
pub fn classify(name: &str) -> Option<(ToolOrigin, ToolTier)> {
    match name {
        "read_file" | "list_dir" | "grep_files" => Some((ToolOrigin::Local, ToolTier::Read)),
        "shell_exec" | "write_file" => Some((ToolOrigin::Local, ToolTier::Confirm)),
        _ => manifest::find(name).and_then(|spec| {
            let tier = match spec.tier {
                Tier::Read => ToolTier::Read,
                Tier::Act => ToolTier::Act,
                Tier::Propose => ToolTier::Propose,
                Tier::Refuse => return None,
            };
            Some((ToolOrigin::Mcp, tier))
        }),
    }
}

/// Build a lean, intent-routed OpenAI-compatible `tools` JSON array for
/// `/v1/chat/completions`.
///
/// Sending all 23 schemas unconditionally costs ~1,800 tokens (almost half of a
/// 4k local context window). Instead we always include the 8 core tools (~400
/// tokens: `desktop_status`, `theme_set`, `notify_send`, plus the 5 local
/// workspace ops) and dynamically attach only the matching `hayato-mcp` tools
/// when the user's latest prompt mentions relevant keywords.
pub fn openai_tools_for_prompt(prompt: &str) -> Vec<Value> {
    let lower = prompt.to_ascii_lowercase();
    let mut selected_mcp: Vec<&'static str> = vec!["desktop_status", "theme_set", "notify_send"];

    let keyword_groups: &[(&[&str], &[&str])] = &[
        (
            &["screenshot", "screen", "capture", "image", "look", "see"],
            &["screenshot"],
        ),
        (
            &["window", "workspace", "sway", "focus", "layout", "open"],
            &["windows_list", "open_path"],
        ),
        (&["clipboard", "paste", "copy", "clip"], &["clipboard_read"]),
        (
            &[
                "package", "apt", "dpkg", "install", "software", "check", "health", "audit",
            ],
            &["packages_list", "system_check"],
        ),
        (
            &["task", "background", "stop", "running", "attach"],
            &["tasks_list", "task_stop", "task_attach"],
        ),
        (&["menu", "launcher", "settings"], &["menu_open"]),
        (
            &[
                "power",
                "reboot",
                "shutdown",
                "suspend",
                "hibernate",
                "lock",
                "logout",
            ],
            &["propose_power"],
        ),
        (
            &["format", "disk", "usb", "sd", "swap", "installer", "emmc"],
            &["propose_format", "propose_swap", "propose_installer"],
        ),
    ];

    for (keywords, tool_names) in keyword_groups {
        if keywords.iter().any(|kw| lower.contains(kw)) {
            for &name in *tool_names {
                if !selected_mcp.contains(&name) {
                    selected_mcp.push(name);
                }
            }
        }
    }

    let mut tools = Vec::new();
    for spec in manifest::TOOLS {
        if matches!(spec.tier, Tier::Refuse) || !selected_mcp.contains(&spec.name) {
            continue;
        }
        let params: Value =
            serde_json::from_str(spec.schema).unwrap_or_else(|_| json!({"type": "object"}));
        tools.push(json!({
            "type": "function",
            "function": {
                "name": spec.name,
                "description": spec.description,
                "parameters": params,
            }
        }));
    }
    tools.extend(local_tools_json());
    tools
}

/// Estimate the token cost of a system prompt + active tool schemas (~4 chars/token).
pub fn estimate_base_tokens(system_prompt: &str, tools: &[Value]) -> u32 {
    let tools_chars: usize = tools.iter().map(|t| t.to_string().len()).sum();
    ((system_prompt.len() + tools_chars) / 4).max(64) as u32
}

/// Build the full OpenAI-compatible `tools` JSON array (all MCP + local ops).
pub fn openai_tools_json() -> Vec<Value> {
    let mut tools = Vec::new();
    for spec in manifest::TOOLS {
        if matches!(spec.tier, Tier::Refuse) {
            continue;
        }
        let params: Value =
            serde_json::from_str(spec.schema).unwrap_or_else(|_| json!({"type": "object"}));
        tools.push(json!({
            "type": "function",
            "function": {
                "name": spec.name,
                "description": spec.description,
                "parameters": params,
            }
        }));
    }
    tools.extend(local_tools_json());
    tools
}

fn local_tools_json() -> Vec<Value> {
    let mut tools = Vec::new();
    tools.push(json!({
        "type": "function",
        "function": {
            "name": "read_file",
            "description": "Read up to 200 lines of a text file relative to cwd.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path" },
                    "start_line": { "type": "integer", "description": "1-based start line" }
                },
                "required": ["path"],
                "additionalProperties": false
            }
        }
    }));
    tools.push(json!({
        "type": "function",
        "function": {
            "name": "list_dir",
            "description": "List entries in a directory relative to cwd.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Directory path (default .)" }
                },
                "additionalProperties": false
            }
        }
    }));
    tools.push(json!({
        "type": "function",
        "function": {
            "name": "grep_files",
            "description": "Search text pattern across files in cwd.",
            "parameters": {
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Text or regex pattern" },
                    "path": { "type": "string", "description": "Subpath to search (default .)" }
                },
                "required": ["pattern"],
                "additionalProperties": false
            }
        }
    }));
    tools.push(json!({
        "type": "function",
        "function": {
            "name": "shell_exec",
            "description": "Run a shell command in cwd (user approval required).",
            "parameters": {
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "Shell command to run" }
                },
                "required": ["command"],
                "additionalProperties": false
            }
        }
    }));
    tools.push(json!({
        "type": "function",
        "function": {
            "name": "write_file",
            "description": "Write UTF-8 text to a file in cwd (user approval required).",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Target file path" },
                    "content": { "type": "string", "description": "Full UTF-8 file content" }
                },
                "required": ["path", "content"],
                "additionalProperties": false
            }
        }
    }));
    tools
}

/// Heuristic for highlighting destructive local commands in `ColorRole::Danger`.
pub fn is_destructive_call(name: &str, args: &Value) -> bool {
    if name == "write_file" {
        return true;
    }
    if name != "shell_exec" {
        return false;
    }
    let cmd = args
        .get("command")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    for needle in [
        "rm ", "rm -", "sudo ", "dd ", "mkfs", "chmod ", "chown ", "reboot", "poweroff",
        "shutdown", "> /",
    ] {
        if cmd.contains(needle) {
            return true;
        }
    }
    false
}

/// One-line human summary of a tool's arguments for inline cards & approval gates.
pub fn format_args_preview(name: &str, args: &Value) -> String {
    match name {
        "shell_exec" => args
            .get("command")
            .and_then(Value::as_str)
            .map(|c| format!("$ {c}"))
            .unwrap_or_else(|| args.to_string()),
        "read_file" | "list_dir" => args
            .get("path")
            .and_then(Value::as_str)
            .map(|p| format!("path=\"{p}\""))
            .unwrap_or_else(|| "path=\".\"".to_string()),
        "grep_files" => {
            let pat = args.get("pattern").and_then(Value::as_str).unwrap_or("");
            let path = args.get("path").and_then(Value::as_str).unwrap_or(".");
            format!("pattern=\"{pat}\" path=\"{path}\"")
        }
        "write_file" => {
            let path = args.get("path").and_then(Value::as_str).unwrap_or("");
            let bytes = args
                .get("content")
                .and_then(Value::as_str)
                .map(str::len)
                .unwrap_or(0);
            format!("path=\"{path}\" ({bytes} bytes)")
        }
        _ => {
            if let Some(obj) = args.as_object() {
                if obj.is_empty() {
                    return "no arguments".to_string();
                }
                obj.iter()
                    .map(|(k, v)| match v {
                        Value::String(s) => format!("{k}=\"{s}\""),
                        other => format!("{k}={other}"),
                    })
                    .collect::<Vec<_>>()
                    .join(" · ")
            } else {
                args.to_string()
            }
        }
    }
}

/// Parse Qwen `<tool_call>{"name": "...", "arguments": {...}}</tool_call>` blocks
/// from assistant text when `llama-server` returns inline tool markup instead of
/// structured `delta.tool_calls`.
pub fn parse_qwen_tool_calls(text: &str) -> (String, Vec<ParsedToolCall>) {
    let mut cleaned = String::new();
    let mut calls = Vec::new();
    let mut rest = text;
    let mut idx = 0usize;

    while let Some(start) = rest.find("<tool_call>") {
        cleaned.push_str(&rest[..start]);
        let after_start = &rest[start + "<tool_call>".len()..];
        let Some(end) = after_start.find("</tool_call>") else {
            // Unclosed tag: leave remainder in prose.
            cleaned.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let body = after_start[..end].trim();
        idx += 1;
        if let Ok(val) = serde_json::from_str::<Value>(body)
            && let Some(name) = val.get("name").and_then(Value::as_str)
        {
            let arguments = val
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| Value::Object(Map::new()));
            let arguments = match arguments {
                Value::String(s) => {
                    serde_json::from_str(&s).unwrap_or_else(|_| Value::Object(Map::new()))
                }
                other => other,
            };
            calls.push(ParsedToolCall {
                id: format!("qwen_call_{idx}"),
                name: name.to_string(),
                raw_args: arguments.to_string(),
                arguments,
            });
        } else {
            calls.push(ParsedToolCall {
                id: format!("qwen_call_{idx}"),
                name: String::new(),
                raw_args: body.to_string(),
                arguments: Value::Null,
            });
        }
        rest = &after_start[end + "</tool_call>".len()..];
    }
    cleaned.push_str(rest);
    (cleaned.trim().to_string(), calls)
}

/// Paths that local workspace file tools must never read or overwrite.
fn is_sensitive_path(path: &Path) -> bool {
    let s = path.to_string_lossy();
    s.contains("/.ssh/")
        || s.ends_with("/.ssh")
        || s.contains("/.gnupg/")
        || s.ends_with("/.gnupg")
        || s.starts_with("/etc/shadow")
        || s.starts_with("/etc/sudoers")
        || s.ends_with(".nmconnection")
}

fn resolve_workspace_path(cwd: &Path, raw: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(raw);
    let joined = if p.is_absolute() { p } else { cwd.join(p) };
    if is_sensitive_path(&joined) {
        return Err(format!("refused sensitive path: {}", joined.display()));
    }
    Ok(joined)
}

/// Execute one tool call (either in-process `hayato-mcp` or a local workspace op).
pub fn execute_tool(call: &ParsedToolCall, cwd: &Path, abort: &Arc<AtomicBool>) -> ToolExecResult {
    let start = Instant::now();
    if call.name.is_empty() {
        return ToolExecResult {
            ok: false,
            summary: "malformed tool call JSON".into(),
            output: format!(
                "Invalid tool_call JSON: {}. Return valid JSON with \"name\" and \"arguments\".",
                call.raw_args
            ),
            elapsed_ms: start.elapsed().as_millis() as u64,
            retryable_schema_error: true,
        };
    }

    let Some((origin, _tier)) = classify(&call.name) else {
        return ToolExecResult {
            ok: false,
            summary: format!("unknown tool `{}`", call.name),
            output: format!(
                "Unknown tool `{}`. Only call tools declared in the tool list.",
                call.name
            ),
            elapsed_ms: start.elapsed().as_millis() as u64,
            retryable_schema_error: true,
        };
    };

    match origin {
        ToolOrigin::Mcp => execute_mcp_tool(call, start),
        ToolOrigin::Local => execute_local_tool(call, cwd, abort, start),
    }
}

fn execute_mcp_tool(call: &ParsedToolCall, start: Instant) -> ToolExecResult {
    let vars: BTreeMap<String, String> = std::env::vars().collect();
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "hayato".to_string());
    let desk = match Desk::new(vars, exe) {
        Ok(d) => d,
        Err(err) => {
            return ToolExecResult {
                ok: false,
                summary: "MCP desk init failed".into(),
                output: err,
                elapsed_ms: start.elapsed().as_millis() as u64,
                retryable_schema_error: false,
            };
        }
    };
    let state_dir = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .map(|base| base.join("hayato/mcp.log"));
    let log = CallLog::new(state_dir);
    let mut server = Server::new(desk, log, version::version());

    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": call.name,
            "arguments": call.arguments,
        }
    });
    let reply_line = server.handle(&req.to_string()).unwrap_or_default();
    server.finish();
    let elapsed_ms = start.elapsed().as_millis() as u64;

    let Ok(resp) = serde_json::from_str::<Value>(&reply_line) else {
        return ToolExecResult {
            ok: false,
            summary: "invalid MCP reply".into(),
            output: reply_line,
            elapsed_ms,
            retryable_schema_error: false,
        };
    };

    if let Some(err) = resp.get("error") {
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("MCP error")
            .to_string();
        let retryable = msg.contains("unknown argument")
            || msg.contains("missing required")
            || msg.contains("expected");
        return ToolExecResult {
            ok: false,
            summary: first_line(&msg, 96),
            output: msg,
            elapsed_ms,
            retryable_schema_error: retryable,
        };
    }

    let result = resp.get("result").cloned().unwrap_or(Value::Null);
    let is_error = result
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let text = result
        .get("content")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|i| i.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_else(|| result.to_string());

    let retryable = is_error
        && (text.contains("unknown argument")
            || text.contains("missing required")
            || text.contains("must be"));
    ToolExecResult {
        ok: !is_error,
        summary: first_line(&text, 96),
        output: text,
        elapsed_ms,
        retryable_schema_error: retryable,
    }
}

fn execute_local_tool(
    call: &ParsedToolCall,
    cwd: &Path,
    abort: &Arc<AtomicBool>,
    start: Instant,
) -> ToolExecResult {
    let args = call.arguments.as_object();
    let elapsed = || start.elapsed().as_millis() as u64;

    match call.name.as_str() {
        "read_file" => {
            let Some(raw_path) = args.and_then(|m| m.get("path")).and_then(Value::as_str) else {
                return ToolExecResult {
                    ok: false,
                    summary: "missing required `path`".into(),
                    output: "read_file requires argument `path` (string).".into(),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: true,
                };
            };
            let start_line = args
                .and_then(|m| m.get("start_line"))
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .max(1) as usize;
            let path = match resolve_workspace_path(cwd, raw_path) {
                Ok(p) => p,
                Err(e) => {
                    return ToolExecResult {
                        ok: false,
                        summary: first_line(&e, 96),
                        output: e,
                        elapsed_ms: elapsed(),
                        retryable_schema_error: false,
                    };
                }
            };
            match fs::read_to_string(&path) {
                Ok(text) => {
                    let mut out = String::new();
                    let mut count = 0usize;
                    for (idx, line) in text.lines().enumerate().skip(start_line - 1) {
                        if count >= MAX_READ_LINES || out.len() >= MAX_READ_BYTES {
                            out.push_str("\n… (truncated)");
                            break;
                        }
                        out.push_str(&format!("{:>4} | {line}\n", idx + 1));
                        count += 1;
                    }
                    ToolExecResult {
                        ok: true,
                        summary: format!("{raw_path} · {count} lines"),
                        output: out,
                        elapsed_ms: elapsed(),
                        retryable_schema_error: false,
                    }
                }
                Err(err) => ToolExecResult {
                    ok: false,
                    summary: format!("{raw_path}: {err}"),
                    output: format!("Failed to read {}: {err}", path.display()),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: false,
                },
            }
        }
        "list_dir" => {
            let raw_path = args
                .and_then(|m| m.get("path"))
                .and_then(Value::as_str)
                .unwrap_or(".");
            let path = match resolve_workspace_path(cwd, raw_path) {
                Ok(p) => p,
                Err(e) => {
                    return ToolExecResult {
                        ok: false,
                        summary: first_line(&e, 96),
                        output: e,
                        elapsed_ms: elapsed(),
                        retryable_schema_error: false,
                    };
                }
            };
            match fs::read_dir(&path) {
                Ok(rd) => {
                    let mut items: Vec<String> = rd
                        .flatten()
                        .map(|e| {
                            let name = e.file_name().to_string_lossy().into_owned();
                            if e.file_type().is_ok_and(|t| t.is_dir()) {
                                format!("{name}/")
                            } else {
                                name
                            }
                        })
                        .collect();
                    items.sort();
                    let total = items.len();
                    items.truncate(MAX_LIST_ENTRIES);
                    let mut out = items.join("\n");
                    if total > MAX_LIST_ENTRIES {
                        out.push_str(&format!("\n… (+{} more)", total - MAX_LIST_ENTRIES));
                    }
                    ToolExecResult {
                        ok: true,
                        summary: format!("{raw_path} · {total} entries"),
                        output: out,
                        elapsed_ms: elapsed(),
                        retryable_schema_error: false,
                    }
                }
                Err(err) => ToolExecResult {
                    ok: false,
                    summary: format!("{raw_path}: {err}"),
                    output: format!("Failed to list {}: {err}", path.display()),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: false,
                },
            }
        }
        "grep_files" => {
            let Some(pattern) = args
                .and_then(|m| m.get("pattern"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            else {
                return ToolExecResult {
                    ok: false,
                    summary: "missing required `pattern`".into(),
                    output: "grep_files requires non-empty `pattern` (string).".into(),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: true,
                };
            };
            let raw_path = args
                .and_then(|m| m.get("path"))
                .and_then(Value::as_str)
                .unwrap_or(".");
            let target = match resolve_workspace_path(cwd, raw_path) {
                Ok(p) => p,
                Err(e) => {
                    return ToolExecResult {
                        ok: false,
                        summary: first_line(&e, 96),
                        output: e,
                        elapsed_ms: elapsed(),
                        retryable_schema_error: false,
                    };
                }
            };
            let out = Command::new("rg")
                .args([
                    "--no-heading",
                    "--line-number",
                    "--max-count",
                    "10",
                    "--",
                    pattern,
                ])
                .arg(&target)
                .current_dir(cwd)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .output();
            match out {
                Ok(o) => {
                    let stdout = String::from_utf8_lossy(&o.stdout);
                    let lines: Vec<&str> = stdout.lines().take(MAX_GREP_MATCHES).collect();
                    let count = lines.len();
                    let body = if lines.is_empty() {
                        format!("No matches for \"{pattern}\" in {raw_path}.")
                    } else {
                        lines.join("\n")
                    };
                    ToolExecResult {
                        ok: true,
                        summary: format!("pattern=\"{pattern}\" → {count} match(es)"),
                        output: body,
                        elapsed_ms: elapsed(),
                        retryable_schema_error: false,
                    }
                }
                Err(err) => ToolExecResult {
                    ok: false,
                    summary: format!("rg failed: {err}"),
                    output: format!("Failed to run rg: {err}"),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: false,
                },
            }
        }
        "write_file" => {
            let Some(raw_path) = args.and_then(|m| m.get("path")).and_then(Value::as_str) else {
                return ToolExecResult {
                    ok: false,
                    summary: "missing required `path`".into(),
                    output: "write_file requires `path` and `content`.".into(),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: true,
                };
            };
            let Some(content) = args.and_then(|m| m.get("content")).and_then(Value::as_str) else {
                return ToolExecResult {
                    ok: false,
                    summary: "missing required `content`".into(),
                    output: "write_file requires `path` and `content`.".into(),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: true,
                };
            };
            let path = match resolve_workspace_path(cwd, raw_path) {
                Ok(p) => p,
                Err(e) => {
                    return ToolExecResult {
                        ok: false,
                        summary: first_line(&e, 96),
                        output: e,
                        elapsed_ms: elapsed(),
                        retryable_schema_error: false,
                    };
                }
            };
            if path.starts_with("/etc") || path.starts_with("/usr") || path.starts_with("/boot") {
                return ToolExecResult {
                    ok: false,
                    summary: "refused system path".into(),
                    output: format!("Refused writing system path: {}", path.display()),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: false,
                };
            }
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            match fs::write(&path, content) {
                Ok(()) => ToolExecResult {
                    ok: true,
                    summary: format!("wrote {} bytes to {raw_path}", content.len()),
                    output: format!("Wrote {} bytes to {}", content.len(), path.display()),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: false,
                },
                Err(err) => ToolExecResult {
                    ok: false,
                    summary: format!("write failed: {err}"),
                    output: format!("Failed to write {}: {err}", path.display()),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: false,
                },
            }
        }
        "shell_exec" => {
            let Some(command) = args
                .and_then(|m| m.get("command"))
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            else {
                return ToolExecResult {
                    ok: false,
                    summary: "missing required `command`".into(),
                    output: "shell_exec requires non-empty `command` (string).".into(),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: true,
                };
            };
            run_shell_bounded(command, cwd, abort, start)
        }
        other => ToolExecResult {
            ok: false,
            summary: format!("unknown local tool `{other}`"),
            output: format!("Unknown local tool `{other}`."),
            elapsed_ms: elapsed(),
            retryable_schema_error: true,
        },
    }
}

fn run_shell_bounded(
    command: &str,
    cwd: &Path,
    abort: &Arc<AtomicBool>,
    start: Instant,
) -> ToolExecResult {
    let mut cmd = Command::new("sh");
    cmd.args(["-c", command])
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            return ToolExecResult {
                ok: false,
                summary: format!("spawn failed: {err}"),
                output: format!("Failed to spawn shell: {err}"),
                elapsed_ms: start.elapsed().as_millis() as u64,
                retryable_schema_error: false,
            };
        }
    };

    let pid = child.id() as libc::pid_t;
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();

    let h_out = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = stdout {
            let _ = r.take(MAX_SHELL_BYTES as u64).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let h_err = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = stderr {
            let _ = r.take(MAX_SHELL_BYTES as u64).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let deadline = Instant::now() + SHELL_TIMEOUT;
    let status = loop {
        if abort.load(Ordering::Relaxed) {
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
            let _ = child.wait();
            let _ = h_out.join();
            let _ = h_err.join();
            return ToolExecResult {
                ok: false,
                summary: "cancelled by user".into(),
                output: "[cancelled by user]".into(),
                elapsed_ms: start.elapsed().as_millis() as u64,
                retryable_schema_error: false,
            };
        }
        if Instant::now() >= deadline {
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
            let _ = child.wait();
            let _ = h_out.join();
            let _ = h_err.join();
            return ToolExecResult {
                ok: false,
                summary: "timed out after 30 s".into(),
                output: "[command timed out after 30 s]".into(),
                elapsed_ms: start.elapsed().as_millis() as u64,
                retryable_schema_error: false,
            };
        }
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(_) => break std::process::ExitStatus::default(),
        }
    };

    let out_s = h_out.join().unwrap_or_default();
    let err_s = h_err.join().unwrap_or_default();
    let mut combined = out_s;
    if !err_s.trim().is_empty() {
        if !combined.is_empty() && !combined.ends_with('\n') {
            combined.push('\n');
        }
        combined.push_str(&err_s);
    }
    if combined.trim().is_empty() {
        combined = format!("(exit {})", status.code().unwrap_or(-1));
    }
    let ok = status.success();
    let summary = if ok {
        first_line(&combined, 96)
    } else {
        format!(
            "exit {} · {}",
            status.code().unwrap_or(-1),
            first_line(&combined, 72)
        )
    };
    ToolExecResult {
        ok,
        summary,
        output: combined,
        elapsed_ms: start.elapsed().as_millis() as u64,
        retryable_schema_error: false,
    }
}

fn first_line(text: &str, max_chars: usize) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("done");
    if line.chars().count() > max_chars {
        let mut s: String = line.chars().take(max_chars.saturating_sub(1)).collect();
        s.push('\u{2026}');
        s
    } else {
        line.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_qwen_inline_tool_call_blocks_cleanly() {
        let raw = "Checking status now.\n<tool_call>\n{\"name\": \"desktop_status\", \"arguments\": {}}\n</tool_call>";
        let (prose, calls) = parse_qwen_tool_calls(raw);
        assert_eq!(prose, "Checking status now.");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "desktop_status");
        assert_eq!(calls[0].arguments, json!({}));
    }

    #[test]
    fn destructive_command_heuristic_catches_rm_and_sudo() {
        assert!(is_destructive_call(
            "shell_exec",
            &json!({"command": "rm -rf /tmp/foo"})
        ));
        assert!(is_destructive_call(
            "shell_exec",
            &json!({"command": "sudo apt update"})
        ));
        assert!(is_destructive_call(
            "write_file",
            &json!({"path": "a.txt", "content": "hi"})
        ));
        assert!(!is_destructive_call(
            "shell_exec",
            &json!({"command": "cargo test -p hayato-mcp"})
        ));
    }

    #[test]
    fn catalog_includes_mcp_and_local_ops_without_refuse_tier() {
        let entries = catalog();
        assert!(entries.iter().any(|e| e.name == "desktop_status"));
        assert!(
            entries
                .iter()
                .any(|e| e.name == "shell_exec" && e.tier == ToolTier::Confirm)
        );
        assert!(
            entries
                .iter()
                .any(|e| e.name == "read_file" && e.tier == ToolTier::Read)
        );
        assert!(openai_tools_json().len() == entries.len());
    }
}
