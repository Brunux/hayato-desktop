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

use std::fs;
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use hayato_mcp::{Tier, manifest};
use serde_json::{Map, Value, json};

use crate::AgentHost;

use crate::extra_tools::{
    EXTRA_KEYWORD_GROUPS, all_extra_schemas, classify_extra, extra_catalog_entries,
    extra_tool_schema, format_extra_preview, try_execute_extra,
};

const MAX_READ_BYTES: usize = 16 * 1024;
const MAX_READ_LINES: usize = 200;
const MAX_LIST_ENTRIES: usize = 100;
const MAX_GREP_MATCHES: usize = 40;
const MAX_SHELL_BYTES: usize = 16 * 1024;
const SHELL_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_WEB_DOWNLOAD_BYTES: usize = 256 * 1024;
const MAX_WEB_OUTPUT_CHARS: usize = 8 * 1024;
const WEB_TIMEOUT: Duration = Duration::from_secs(15);
const WEB_USER_AGENT: &str = "Hayato-Agent/1.0 (+https://github.com/Brunux/Hayato)";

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
    Web,
}

impl ToolOrigin {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Mcp => "mcp",
            Self::Local => "local",
            Self::Web => "web",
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
        ToolCatalogEntry {
            name: "web_search".into(),
            tier: ToolTier::Read,
            origin: ToolOrigin::Web,
            description: "Search the public web for up-to-date facts, docs, and URLs".into(),
        },
        ToolCatalogEntry {
            name: "web_fetch".into(),
            tier: ToolTier::Read,
            origin: ToolOrigin::Web,
            description: "Fetch a public http/https URL as plain text (blocks LAN/loopback)".into(),
        },
    ]);
    entries.extend(extra_catalog_entries());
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
    if let Some(found) = classify_extra(name) {
        return Some(found);
    }
    match name {
        "read_file" | "list_dir" | "grep_files" => Some((ToolOrigin::Local, ToolTier::Read)),
        "shell_exec" | "write_file" => Some((ToolOrigin::Local, ToolTier::Confirm)),
        "web_search" | "web_fetch" => Some((ToolOrigin::Web, ToolTier::Read)),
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

/// Keyword-to-MCP-tool routing table verified against `hayato_mcp::manifest::TOOLS`.
const MCP_KEYWORD_GROUPS: &[(&[&str], &[&str])] = &[
    (
        &["screenshot", "screen", "capture", "image", "look", "see"],
        &["desktop_screenshot"],
    ),
    (
        &[
            "window",
            "workspace",
            "sway",
            "focus",
            "layout",
            "open",
            "view",
        ],
        &["desktop_windows", "view_open"],
    ),
    (
        &[
            "theme",
            "palette",
            "color",
            "colour",
            "wallpaper",
            "dark",
            "light",
        ],
        &["theme_current", "theme_set"],
    ),
    (&["clipboard", "paste", "copy", "clip"], &["clipboard_read"]),
    (
        &[
            "package", "apt", "dpkg", "install", "software", "check", "health", "audit", "report",
        ],
        &["packages_installed", "system_report"],
    ),
    (
        &["task", "background", "stop", "running", "attach"],
        &["task_list", "task_open", "task_stop"],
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
        &["power_propose"],
    ),
    (
        &["format", "disk", "usb", "sd", "swap", "installer", "emmc"],
        &["format_propose", "swap_propose", "install_propose"],
    ),
];

/// Build a lean, intent-routed OpenAI-compatible `tools` JSON array for
/// `/v1/chat/completions`.
///
/// Sending every schema unconditionally wastes a large chunk of a 4k local
/// context window. Instead we keep the empty-prompt base lean (`desktop_status`,
/// `theme_set`, `notify_send`, plus the 5 workspace ops) and dynamically attach
/// `web_search`/`web_fetch`, matching `hayato-mcp` tools, and matching compact
/// desktop/productivity tools (`calc_eval`, `now_time`, `audio_control`, etc.)
/// only when the user's latest prompt mentions relevant keywords.
pub fn openai_tools_for_prompt(prompt: &str) -> Vec<Value> {
    let lower = prompt.to_ascii_lowercase();
    let mut selected_mcp: Vec<&'static str> = vec!["desktop_status", "theme_set", "notify_send"];

    for (keywords, tool_names) in MCP_KEYWORD_GROUPS {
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
    if !prompt.trim().is_empty() {
        tools.extend(web_tools_json());
        let mut selected_extra: Vec<&'static str> = Vec::new();
        for (keywords, tool_names) in EXTRA_KEYWORD_GROUPS {
            if keywords.iter().any(|kw| lower.contains(kw)) {
                for &name in *tool_names {
                    if !selected_extra.contains(&name) {
                        selected_extra.push(name);
                    }
                }
            }
        }
        for name in selected_extra {
            if let Some(schema) = extra_tool_schema(name) {
                tools.push(schema);
            }
        }
    }
    tools
}

/// Estimate the token cost of a system prompt + active tool schemas (~4 chars/token).
pub fn estimate_base_tokens(system_prompt: &str, tools: &[Value]) -> u32 {
    let tools_chars: usize = tools.iter().map(|t| t.to_string().len()).sum();
    ((system_prompt.len() + tools_chars) / 4).max(64) as u32
}

/// Build the full OpenAI-compatible `tools` JSON array (all MCP + local + web + extra ops).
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
    tools.extend(web_tools_json());
    tools.extend(all_extra_schemas());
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

fn web_tools_json() -> Vec<Value> {
    vec![
        json!({
            "type": "function",
            "function": {
                "name": "web_search",
                "description": "Search the public web for facts, docs, and URLs.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "max_results": { "type": "integer" }
                    },
                    "required": ["query"],
                    "additionalProperties": false
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "web_fetch",
                "description": "Fetch a public http/https URL as plain text.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "url": { "type": "string" },
                        "max_chars": { "type": "integer" }
                    },
                    "required": ["url"],
                    "additionalProperties": false
                }
            }
        }),
    ]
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
    if let Some(preview) = format_extra_preview(name, args) {
        return preview;
    }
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
        "web_search" => args
            .get("query")
            .and_then(Value::as_str)
            .map(|q| format!("query=\"{q}\""))
            .unwrap_or_else(|| args.to_string()),
        "web_fetch" => args
            .get("url")
            .and_then(Value::as_str)
            .map(|u| format!("url=\"{u}\""))
            .unwrap_or_else(|| args.to_string()),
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
        || s.contains("/.aws/")
        || s.ends_with("/.aws")
        || s.contains("/.config/gh/")
        || s.starts_with("/etc/shadow")
        || s.starts_with("/etc/passwd")
        || s.starts_with("/etc/sudoers")
        || s.ends_with(".nmconnection")
}

fn canonicalize_best_effort(path: &Path) -> PathBuf {
    if let Ok(real) = fs::canonicalize(path) {
        return real;
    }
    let mut suffix = Vec::new();
    let mut cur = path;
    while let Some(name) = cur.file_name() {
        suffix.push(name.to_os_string());
        let Some(parent) = cur.parent() else {
            break;
        };
        cur = parent;
        if let Ok(mut real) = fs::canonicalize(cur) {
            for part in suffix.into_iter().rev() {
                real.push(part);
            }
            return real;
        }
    }
    path.to_path_buf()
}

fn resolve_workspace_path(cwd: &Path, raw: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(raw);
    let joined = if p.is_absolute() { p } else { cwd.join(p) };
    let resolved = canonicalize_best_effort(&joined);
    if is_sensitive_path(&joined) || is_sensitive_path(&resolved) {
        return Err(format!("refused sensitive path: {}", joined.display()));
    }
    Ok(resolved)
}

/// Execute one tool call (either in-process `hayato-mcp` or a local workspace op).
pub fn execute_tool(
    call: &ParsedToolCall,
    cwd: &Path,
    abort: &Arc<AtomicBool>,
    host: &dyn AgentHost,
) -> ToolExecResult {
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

    if let Some(res) = try_execute_extra(call, start, host) {
        return res;
    }

    match origin {
        ToolOrigin::Mcp => execute_mcp_tool(call, start, host),
        ToolOrigin::Local => execute_local_tool(call, cwd, abort, start),
        ToolOrigin::Web => execute_web_tool(call, abort, start),
    }
}

fn execute_mcp_tool(call: &ParsedToolCall, start: Instant, host: &dyn AgentHost) -> ToolExecResult {
    let reply_line = match host.call_mcp(&call.name, &call.arguments) {
        Ok(line) => line,
        Err(err) => {
            return ToolExecResult {
                ok: false,
                summary: "MCP host unavailable".into(),
                output: err,
                elapsed_ms: start.elapsed().as_millis() as u64,
                retryable_schema_error: false,
            };
        }
    };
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

pub(super) fn first_line(text: &str, max_chars: usize) -> String {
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

fn execute_web_tool(
    call: &ParsedToolCall,
    abort: &Arc<AtomicBool>,
    start: Instant,
) -> ToolExecResult {
    let args = call.arguments.as_object();
    let elapsed = || start.elapsed().as_millis() as u64;

    match call.name.as_str() {
        "web_search" => {
            let Some(query) = args
                .and_then(|m| m.get("query"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return ToolExecResult {
                    ok: false,
                    summary: "missing required `query`".into(),
                    output: "web_search requires a non-empty `query` (string).".into(),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: true,
                };
            };
            let max_results = args
                .and_then(|m| m.get("max_results"))
                .and_then(Value::as_u64)
                .unwrap_or(5)
                .clamp(1, 8) as usize;

            run_web_search(query, max_results, abort, start)
        }
        "web_fetch" => {
            let Some(url) = args
                .and_then(|m| m.get("url"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return ToolExecResult {
                    ok: false,
                    summary: "missing required `url`".into(),
                    output: "web_fetch requires a non-empty `url` (string).".into(),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: true,
                };
            };
            let max_chars = args
                .and_then(|m| m.get("max_chars"))
                .and_then(Value::as_u64)
                .unwrap_or(6000)
                .clamp(500, 12_000) as usize;

            run_web_fetch(url, max_chars, abort, start)
        }
        other => ToolExecResult {
            ok: false,
            summary: format!("unknown web tool `{other}`"),
            output: format!("Unknown web tool `{other}`."),
            elapsed_ms: elapsed(),
            retryable_schema_error: true,
        },
    }
}

/// Validate that `raw` is a public `http://` or `https://` URL (syntactic SSRF guard).
pub fn validate_public_http_url(raw: &str) -> Result<(String, u16), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("URL must not be empty or contain whitespace/control characters".into());
    }
    let (default_port, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (443u16, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (80u16, r)
    } else {
        return Err("only http:// and https:// URLs are allowed".into());
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err("URL is missing a host".into());
    }
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let (host, port) = if let Some(after_open) = host_port.strip_prefix('[') {
        let Some((ipv6, tail)) = after_open.split_once(']') else {
            return Err("malformed IPv6 host in URL".into());
        };
        let port = if let Some(p) = tail.strip_prefix(':') {
            p.parse::<u16>()
                .map_err(|_| "invalid port number in URL".to_string())?
        } else if tail.is_empty() {
            default_port
        } else {
            return Err("unexpected characters after IPv6 host".into());
        };
        (ipv6.to_ascii_lowercase(), port)
    } else if let Some((h, p)) = host_port.rsplit_once(':') {
        let port = p
            .parse::<u16>()
            .map_err(|_| "invalid port number in URL".to_string())?;
        (h.to_ascii_lowercase(), port)
    } else {
        (host_port.to_ascii_lowercase(), default_port)
    };

    if host.is_empty() {
        return Err("URL is missing a host".into());
    }
    let host_check = host.trim_end_matches('.');
    if host_check == "localhost"
        || host_check.ends_with(".localhost")
        || host_check.ends_with(".local")
        || host_check.ends_with(".internal")
        || host_check.ends_with(".home.arpa")
    {
        return Err(format!("refused local/private host `{host}`"));
    }
    // Reject non-canonical IPv4 literals (hex 0x..., single decimal, octal 0177.0.0.1)
    if host_check.starts_with("0x")
        || host_check.bytes().all(|b| b.is_ascii_digit())
        || host_check.split('.').all(|part| {
            !part.is_empty()
                && (part.starts_with("0x")
                    || part.starts_with("0X")
                    || (part.len() > 1 && part.starts_with('0'))
                    || part.bytes().all(|b| b.is_ascii_digit()))
        })
    {
        match host_check.parse::<IpAddr>() {
            Ok(ip) if is_public_ip(ip) => {}
            _ => return Err(format!("refused non-public or non-canonical IP `{host}`")),
        }
    }
    if let Ok(ip) = host_check.parse::<IpAddr>()
        && !is_public_ip(ip)
    {
        return Err(format!("refused non-public IP `{ip}`"));
    }
    Ok((host_check.to_string(), port))
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => is_public_ipv6(v6),
    }
}

fn is_public_ipv4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    let cgnat = o[0] == 100 && (64..=127).contains(&o[1]);
    !v4.is_loopback()
        && !v4.is_private()
        && !v4.is_link_local()
        && !v4.is_unspecified()
        && !v4.is_broadcast()
        && !v4.is_multicast()
        && !v4.is_documentation()
        && o[0] != 0
        && !cgnat
}

fn is_public_ipv6(v6: Ipv6Addr) -> bool {
    if let Some(mapped) = v6.to_ipv4_mapped() {
        return is_public_ipv4(mapped);
    }
    let seg0 = v6.segments()[0];
    let unique_local = (seg0 & 0xfe00) == 0xfc00;
    let link_local = (seg0 & 0xffc0) == 0xfe80;
    !v6.is_loopback() && !v6.is_unspecified() && !v6.is_multicast() && !unique_local && !link_local
}

fn verify_dns_public(host: &str, port: u16) -> Result<IpAddr, String> {
    let addrs = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("DNS lookup failed for `{host}`: {e}"))?;
    let mut first_ip = None;
    for addr in addrs {
        if !is_public_ip(addr.ip()) {
            return Err(format!(
                "refused `{host}` (resolves to non-public IP {})",
                addr.ip()
            ));
        }
        if first_ip.is_none() {
            first_ip = Some(addr.ip());
        }
    }
    first_ip.ok_or_else(|| format!("DNS returned no addresses for `{host}`"))
}

fn url_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() * 2);
    for b in raw.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn url_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
                out.push(b'%');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn run_curl_bounded(args: &[&str], abort: &Arc<AtomicBool>) -> Result<String, String> {
    let mut cmd = Command::new("curl");
    cmd.arg("-q")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to run curl: {e}"))?;
    let pid = child.id() as libc::pid_t;
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();

    let h_out = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = stdout {
            let _ = r.take(MAX_WEB_DOWNLOAD_BYTES as u64).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let h_err = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = stderr {
            let _ = r.take(4096).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let deadline = Instant::now() + WEB_TIMEOUT;
    let status = loop {
        if abort.load(Ordering::Relaxed) {
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
            let _ = child.wait();
            let _ = h_out.join();
            let _ = h_err.join();
            return Err("cancelled by user".into());
        }
        if Instant::now() >= deadline {
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
            let _ = child.wait();
            let _ = h_out.join();
            let _ = h_err.join();
            return Err("timed out after 15 s".into());
        }
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => std::thread::sleep(Duration::from_millis(30)),
            Err(e) => return Err(format!("wait failed: {e}")),
        }
    };

    let out_s = h_out.join().unwrap_or_default();
    let err_s = h_err.join().unwrap_or_default();
    if !status.success() {
        let detail = err_s.trim();
        return Err(if detail.is_empty() {
            format!("curl exited with status {}", status.code().unwrap_or(-1))
        } else {
            detail.to_string()
        });
    }
    Ok(out_s)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SearchHit {
    title: String,
    url: String,
    snippet: String,
}

fn run_web_search(
    query: &str,
    max_results: usize,
    abort: &Arc<AtomicBool>,
    start: Instant,
) -> ToolExecResult {
    let elapsed = || start.elapsed().as_millis() as u64;
    let encoded = url_encode(query);
    let ddg_url = format!("https://html.duckduckgo.com/html/?q={encoded}");
    let args = [
        "-sS",
        "-L",
        "--max-redirs",
        "3",
        "--max-time",
        "12",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "-A",
        WEB_USER_AGENT,
        ddg_url.as_str(),
    ];

    let mut hits = match run_curl_bounded(&args, abort) {
        Ok(html) => parse_ddg_html_results(&html, max_results),
        Err(err) => {
            if abort.load(Ordering::Relaxed) {
                return ToolExecResult {
                    ok: false,
                    summary: "cancelled by user".into(),
                    output: "[cancelled by user]".into(),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: false,
                };
            }
            return ToolExecResult {
                ok: false,
                summary: first_line(&err, 96),
                output: format!("web_search failed: {err}"),
                elapsed_ms: elapsed(),
                retryable_schema_error: false,
            };
        }
    };

    let mut source = "DuckDuckGo";
    if hits.is_empty() && !abort.load(Ordering::Relaxed) {
        let wiki_url = format!(
            "https://en.wikipedia.org/w/api.php?action=opensearch&limit={max_results}&namespace=0&format=json&search={encoded}"
        );
        let wiki_args = [
            "-sS",
            "--max-time",
            "10",
            "--proto",
            "=https",
            "-A",
            WEB_USER_AGENT,
            wiki_url.as_str(),
        ];
        if let Ok(json_text) = run_curl_bounded(&wiki_args, abort) {
            hits = parse_wikipedia_opensearch(&json_text, max_results);
            if !hits.is_empty() {
                source = "Wikipedia";
            }
        }
    }

    if hits.is_empty() {
        return ToolExecResult {
            ok: true,
            summary: format!("0 results for \"{query}\""),
            output: format!(
                "No web search results returned for \"{query}\" (network may be offline or search provider returned no matches)."
            ),
            elapsed_ms: elapsed(),
            retryable_schema_error: false,
        };
    }

    let mut out = format!("Web search results ({source}) for \"{query}\":\n\n");
    for (i, hit) in hits.iter().enumerate() {
        out.push_str(&format!("{}. {}\n   {}\n", i + 1, hit.title, hit.url));
        if !hit.snippet.is_empty() {
            out.push_str(&format!("   {}\n", hit.snippet));
        }
        out.push('\n');
    }
    let out = truncate_chars(&out, MAX_WEB_OUTPUT_CHARS);
    ToolExecResult {
        ok: true,
        summary: format!("{} result(s) via {source}", hits.len()),
        output: out,
        elapsed_ms: elapsed(),
        retryable_schema_error: false,
    }
}

fn run_web_fetch(
    url: &str,
    max_chars: usize,
    abort: &Arc<AtomicBool>,
    start: Instant,
) -> ToolExecResult {
    let elapsed = || start.elapsed().as_millis() as u64;
    let mut current = url.to_string();
    let mut final_host = String::new();
    let mut body = String::new();

    for hop in 0..=5 {
        let (host, port) = match validate_public_http_url(&current) {
            Ok(hp) => hp,
            Err(reason) => {
                return ToolExecResult {
                    ok: false,
                    summary: first_line(&reason, 96),
                    output: format!("web_fetch refused `{current}`: {reason}"),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: false,
                };
            }
        };
        let pinned_ip = match verify_dns_public(&host, port) {
            Ok(ip) => ip,
            Err(reason) => {
                return ToolExecResult {
                    ok: false,
                    summary: first_line(&reason, 96),
                    output: format!("web_fetch refused `{current}`: {reason}"),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: false,
                };
            }
        };
        let resolve = format!("{host}:{port}:{pinned_ip}");
        let args = [
            "-sS",
            "-i",
            "--max-time",
            "14",
            "--max-filesize",
            "2097152",
            "--proto",
            "=http,https",
            "--resolve",
            resolve.as_str(),
            "-A",
            WEB_USER_AGENT,
            "--",
            current.as_str(),
        ];
        let raw = match run_curl_bounded(&args, abort) {
            Ok(r) => r,
            Err(err) => {
                return ToolExecResult {
                    ok: false,
                    summary: first_line(&err, 96),
                    output: format!("Failed to fetch {current}: {err}"),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: false,
                };
            }
        };
        let (headers, resp_body) = raw
            .split_once("\r\n\r\n")
            .or_else(|| raw.split_once("\n\n"))
            .unwrap_or(("", raw.as_str()));
        let status = headers
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(200);
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop == 5 {
                return ToolExecResult {
                    ok: false,
                    summary: "too many redirects".into(),
                    output: format!("web_fetch stopped after 5 redirects from `{url}`"),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: false,
                };
            }
            let Some(loc) = headers
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.trim().eq_ignore_ascii_case("location").then(|| v.trim())
                })
                .filter(|s| !s.is_empty())
            else {
                return ToolExecResult {
                    ok: false,
                    summary: "redirect without Location".into(),
                    output: format!("HTTP {status} redirect missing Location header"),
                    elapsed_ms: elapsed(),
                    retryable_schema_error: false,
                };
            };
            current = if loc.starts_with("http://") || loc.starts_with("https://") {
                loc.to_string()
            } else {
                let scheme = if current.starts_with("https://") {
                    "https"
                } else {
                    "http"
                };
                if loc.starts_with('/') {
                    format!("{scheme}://{host}{loc}")
                } else {
                    format!("{scheme}://{host}/{loc}")
                }
            };
            continue;
        }
        final_host = host;
        body = resp_body.to_string();
        break;
    }

    let trimmed = body.trim_start();
    let looks_html = trimmed.starts_with("<!")
        || trimmed.starts_with("<html")
        || trimmed.starts_with("<HTML")
        || trimmed.contains("<body")
        || trimmed.contains("<BODY")
        || trimmed.contains("</p>");
    let text = if looks_html {
        html_to_text(&body)
    } else {
        body.trim().to_string()
    };
    let final_text = truncate_chars(&text, max_chars);
    let char_count = final_text.chars().count();
    ToolExecResult {
        ok: true,
        summary: format!("{final_host} · {char_count} chars"),
        output: if final_text.is_empty() {
            format!("Fetched {url}, but the response contained no readable text.")
        } else {
            final_text
        },
        elapsed_ms: elapsed(),
        retryable_schema_error: false,
    }
}

fn parse_ddg_html_results(html: &str, max_results: usize) -> Vec<SearchHit> {
    let mut hits = Vec::new();
    let mut rest = html;

    while hits.len() < max_results {
        let Some(pos) = rest.find("result__a") else {
            break;
        };
        let tag_start = rest[..pos].rfind('<').unwrap_or(pos);
        let after_tag_start = &rest[tag_start..];
        let Some(tag_end) = after_tag_start.find('>') else {
            break;
        };
        let open_tag = &after_tag_start[..tag_end];
        let after_open = &after_tag_start[tag_end + 1..];
        let Some(close_a) = after_open.find("</a>") else {
            rest = after_open;
            continue;
        };

        let raw_href = extract_html_attr(open_tag, "href").unwrap_or_default();
        let url = unwrap_ddg_url(&decode_html_entities(&raw_href));
        let title = normalize_inline(&html_to_text(&after_open[..close_a]));

        let after_title = &after_open[close_a + 4..];
        let next_result_at = after_title.find("result__a").unwrap_or(after_title.len());
        let block = &after_title[..next_result_at];
        let snippet = if let Some(sp) = block.find("result__snippet") {
            let s_after = &block[sp..];
            if let Some(gt) = s_after.find('>') {
                let s_body = &s_after[gt + 1..];
                let s_end = s_body
                    .find("</a>")
                    .or_else(|| s_body.find("</div>"))
                    .or_else(|| s_body.find("</td>"))
                    .unwrap_or(s_body.len().min(600));
                normalize_inline(&html_to_text(&s_body[..s_end]))
            } else {
                String::new()
            }
        } else {
            String::new()
        };

        if !title.is_empty() && (url.starts_with("http://") || url.starts_with("https://")) {
            hits.push(SearchHit {
                title,
                url,
                snippet,
            });
        }
        rest = after_title;
    }
    hits
}

fn parse_wikipedia_opensearch(json_text: &str, max_results: usize) -> Vec<SearchHit> {
    let Ok(val) = serde_json::from_str::<Value>(json_text) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    let titles = arr.get(1).and_then(Value::as_array);
    let descs = arr.get(2).and_then(Value::as_array);
    let urls = arr.get(3).and_then(Value::as_array);
    let (Some(titles), Some(urls)) = (titles, urls) else {
        return Vec::new();
    };
    let mut hits = Vec::new();
    for i in 0..titles.len().min(urls.len()).min(max_results) {
        let title = titles[i].as_str().unwrap_or("").trim().to_string();
        let url = urls[i].as_str().unwrap_or("").trim().to_string();
        let snippet = descs
            .and_then(|d| d.get(i))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if !title.is_empty() && !url.is_empty() {
            hits.push(SearchHit {
                title,
                url,
                snippet,
            });
        }
    }
    hits
}

fn extract_html_attr(tag: &str, attr: &str) -> Option<String> {
    let needle = format!("{attr}=\"");
    if let Some(i) = tag.find(&needle) {
        let after = &tag[i + needle.len()..];
        let end = after.find('"')?;
        return Some(after[..end].to_string());
    }
    let needle_sq = format!("{attr}='");
    if let Some(i) = tag.find(&needle_sq) {
        let after = &tag[i + needle_sq.len()..];
        let end = after.find('\'')?;
        return Some(after[..end].to_string());
    }
    None
}

fn unwrap_ddg_url(href: &str) -> String {
    if let Some(idx) = href.find("uddg=") {
        let after = &href[idx + 5..];
        let raw = after.split('&').next().unwrap_or(after);
        return url_decode(raw);
    }
    if let Some(rest) = href.strip_prefix("//") {
        return format!("https://{rest}");
    }
    href.to_string()
}

/// Convert HTML into compact readable plain text suitable for small local LLM context.
pub fn html_to_text(html: &str) -> String {
    let stripped = strip_tag_blocks(html, &["script", "style", "noscript", "svg"]);
    let mut out = String::with_capacity(stripped.len().min(32 * 1024));
    let mut in_tag = false;
    let mut tag_buf = String::new();

    for ch in stripped.chars() {
        if in_tag {
            if ch == '>' {
                in_tag = false;
                let tag = tag_buf.trim().to_ascii_lowercase();
                let name = tag
                    .trim_start_matches('/')
                    .split_whitespace()
                    .next()
                    .unwrap_or("");
                if matches!(
                    name,
                    "p" | "br"
                        | "div"
                        | "li"
                        | "tr"
                        | "h1"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "h5"
                        | "h6"
                        | "section"
                        | "article"
                        | "blockquote"
                        | "pre"
                ) {
                    out.push('\n');
                } else {
                    out.push(' ');
                }
                tag_buf.clear();
            } else if tag_buf.len() < 48 {
                tag_buf.push(ch);
            }
        } else if ch == '<' {
            in_tag = true;
            tag_buf.clear();
        } else {
            out.push(ch);
        }
    }

    let decoded = decode_html_entities(&out);
    let mut lines = Vec::new();
    let mut prev_blank = true;
    for raw_line in decoded.lines() {
        let clean = normalize_inline(raw_line);
        if clean.is_empty() {
            if !prev_blank {
                lines.push(String::new());
                prev_blank = true;
            }
        } else {
            lines.push(clean);
            prev_blank = false;
        }
    }
    lines.join("\n").trim().to_string()
}

fn strip_tag_blocks(input: &str, tags: &[&str]) -> String {
    let mut current = input.to_string();
    for tag in tags {
        let open_pat = format!("<{tag}");
        let close_pat = format!("</{tag}>");
        loop {
            let lower = current.to_ascii_lowercase();
            let Some(start) = lower.find(&open_pat) else {
                break;
            };
            let end = lower[start..]
                .find(&close_pat)
                .map(|rel| start + rel + close_pat.len())
                .unwrap_or(current.len());
            current.replace_range(start..end, " ");
        }
    }
    current
}

fn decode_html_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';').filter(|&n| n > 0 && n <= 10) {
            let ent = &after[..semi];
            let replaced = match ent {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = replaced {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn normalize_inline(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars).collect();
    out.push_str("\n… (truncated)");
    out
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
        assert!(entries.iter().any(|e| e.name == "web_search"
            && e.origin == ToolOrigin::Web
            && e.tier == ToolTier::Read));
        assert!(entries.iter().any(|e| e.name == "web_fetch"
            && e.origin == ToolOrigin::Web
            && e.tier == ToolTier::Read));
        assert!(openai_tools_json().len() == entries.len());
        let active = openai_tools_for_prompt("what is the latest Rust release?");
        assert!(active.iter().any(|t| t["function"]["name"] == "web_search"));
        assert!(active.iter().any(|t| t["function"]["name"] == "web_fetch"));
    }

    #[test]
    fn public_http_url_validator_blocks_loopback_private_and_non_http() {
        assert_eq!(
            validate_public_http_url("https://example.com/docs?a=1"),
            Ok(("example.com".into(), 443))
        );
        assert_eq!(
            validate_public_http_url("http://93.184.216.34:8080/page"),
            Ok(("93.184.216.34".into(), 8080))
        );
        for bad in [
            "file:///etc/passwd",
            "ftp://example.com/file",
            "http://localhost:8080/v1/models",
            "http://127.0.0.1:8898/callback",
            "http://192.168.1.1/admin",
            "http://10.0.0.1/",
            "http://172.16.0.5/",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::1]:8080/",
            "http://printer.local/",
            "https://example.com/bad url",
        ] {
            assert!(
                validate_public_http_url(bad).is_err(),
                "must reject `{bad}`"
            );
        }
    }

    #[test]
    fn html_to_text_strips_scripts_styles_and_decodes_entities() {
        let html = "<html><head><style>body{color:red}</style><script>alert(1)</script></head>\
            <body><h1>Hayato &amp; SwayFX</h1><p>Fast &quot;Wayland&quot; desktop &#39;OS&#39;.</p></body></html>";
        let text = html_to_text(html);
        assert!(text.contains("Hayato & SwayFX"), "{text}");
        assert!(text.contains("Fast \"Wayland\" desktop 'OS'."), "{text}");
        assert!(!text.contains("alert(1)"), "{text}");
        assert!(!text.contains("color:red"), "{text}");
    }

    #[test]
    fn parses_duckduckgo_html_results_and_unwraps_uddg_links() {
        let html = r#"
            <div class="result">
                <a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fdocs.rs%2Fratatui&amp;rut=abc">Ratatui &amp; Docs</a>
                <a class="result__snippet">Build rich <b>terminal</b> UIs in Rust.</a>
            </div>
        "#;
        let hits = parse_ddg_html_results(html, 5);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Ratatui & Docs");
        assert_eq!(hits[0].url, "https://docs.rs/ratatui");
        assert_eq!(hits[0].snippet, "Build rich terminal UIs in Rust.");
    }

    #[test]
    fn mcp_keyword_groups_only_reference_real_manifest_tools() {
        for (_, names) in MCP_KEYWORD_GROUPS {
            for &name in *names {
                assert!(
                    manifest::find(name).is_some(),
                    "MCP keyword router references unknown tool `{name}`"
                );
            }
        }
    }

    #[test]
    fn intent_routing_attaches_only_matching_extra_tools_with_zero_idle_overhead() {
        let idle = openai_tools_for_prompt("");
        assert!(
            !idle.iter().any(|t| t["function"]["name"] == "calc_eval"),
            "idle prompt should not attach extra tools"
        );
        let math = openai_tools_for_prompt("what is 18% of 349?");
        assert!(math.iter().any(|t| t["function"]["name"] == "calc_eval"));
        assert!(
            !math
                .iter()
                .any(|t| t["function"]["name"] == "audio_control")
        );

        let audio = openai_tools_for_prompt("mute my speakers");
        assert!(
            audio
                .iter()
                .any(|t| t["function"]["name"] == "audio_control")
        );
        assert!(!audio.iter().any(|t| t["function"]["name"] == "notes_tool"));

        let win = openai_tools_for_prompt("list open sway windows");
        assert!(
            win.iter()
                .any(|t| t["function"]["name"] == "desktop_windows")
        );
    }

    #[test]
    fn ssrf_and_symlink_guards_block_bypass_variants() {
        for bad in [
            "http://localhost./",
            "http://0x7f000001/",
            "http://2130706433/",
            "http://0177.0.0.1/",
        ] {
            assert!(validate_public_http_url(bad).is_err(), "should block {bad}");
        }
        let dir = tempfile::tempdir().unwrap();
        assert!(resolve_workspace_path(dir.path(), "../../../etc/passwd").is_err());
        #[cfg(unix)]
        {
            let link = dir.path().join("sneaky.txt");
            let _ = std::os::unix::fs::symlink("/etc/passwd", &link);
            assert!(resolve_workspace_path(dir.path(), "sneaky.txt").is_err());
        }
    }
}
