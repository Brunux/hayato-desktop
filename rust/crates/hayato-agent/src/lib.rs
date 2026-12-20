//! **Hayato Agent Console** (`hayato agent-console`, drop-down `hayato-quake`):
//! managed `127.0.0.1` `llama-server`, SSE streaming, gated local workspace ops,
//! read-only web tools, and host-bridged desktop/MCP actions via [`AgentHost`].

pub mod console;
pub mod engine;
pub mod extra_tools;
pub mod tools;

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

pub use console::AgentConsoleScreen;

/// Narrow host bridge implemented by `hayato-cli` so `hayato-agent` never
/// duplicates `calc`, `tz`, `night_light`, `notes`, `dictate`, `quake`, or
/// `crate::mcp::Desk` and never depends on `hayato-cli`.
pub trait AgentHost: Send + Sync {
    fn call_mcp(&self, _name: &str, _args: &Value) -> Result<String, String> {
        Err("MCP host unavailable".to_string())
    }
    fn eval_calc(&self, expr: &str) -> Result<String, String> {
        Err(format!("calculator unavailable for `{expr}`"))
    }
    fn timezone_status(&self) -> String {
        "UTC".to_string()
    }
    fn night_light_status(&self) -> String {
        "unknown".to_string()
    }
    fn set_night_light(&self, mode: &str) -> Result<String, String> {
        Err(format!("night light unavailable ({mode})"))
    }
    fn notes_dir(&self) -> PathBuf {
        std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join("Documents/Notes"))
            .unwrap_or_else(|| PathBuf::from("Notes"))
    }
    fn note_title(&self, body: &str, fallback: &str) -> String {
        body.lines()
            .find(|l| !l.trim().is_empty())
            .map(|l| l.trim().trim_start_matches('#').trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback.to_string())
    }
    fn new_note_path(&self, dir: &Path, title: &str, _now: SystemTime) -> PathBuf {
        let slug: String = title
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        let trimmed = slug.trim_matches('-');
        let name = if trimmed.is_empty() { "note" } else { trimmed };
        dir.join(format!("{name}.md"))
    }
    fn dictate_model_path(&self) -> PathBuf {
        PathBuf::new()
    }
    fn quake_is_tall(&self) -> bool {
        false
    }
    fn quake_heights(&self) -> (u16, u16) {
        (60, 88)
    }
    fn quake_apply_height(&self, _tall: bool) {}
    fn quake_hide(&self) {}
}

/// Default no-op host used by snapshot and unit tests.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopHost;

impl AgentHost for NoopHost {}
