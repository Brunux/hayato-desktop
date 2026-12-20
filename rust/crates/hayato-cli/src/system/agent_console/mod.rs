//! Re-export shim for [`hayato_agent`] (single source of truth) plus
//! [`CliAgentHost`], which bridges `hayato-agent` to `hayato-cli`'s in-process
//! `hayato-mcp` server (`Desk`) and existing desktop helpers without duplicating
//! code.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use hayato_mcp::{CallLog, Server};
use hayato_ui::{App, Design, Header};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use serde_json::{Value, json};

pub use hayato_agent::{AgentConsoleScreen, AgentHost, NoopHost, engine, extra_tools, tools};

use crate::Failure;
use crate::mcp::Desk;
use crate::system::{calc, dictate, night_light, notes, quake, tz};
use crate::version;

/// Live `hayato-cli` host bridge passed into [`AgentConsoleScreen`].
pub struct CliAgentHost;

impl AgentHost for CliAgentHost {
    fn call_mcp(&self, name: &str, args: &Value) -> Result<String, String> {
        let vars: BTreeMap<String, String> = std::env::vars().collect();
        let exe = std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "hayato".to_string());
        let desk = Desk::new(vars, exe)?;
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
                "name": name,
                "arguments": args,
            }
        });
        let reply_line = server.handle(&req.to_string()).unwrap_or_default();
        server.finish();
        Ok(reply_line)
    }

    fn eval_calc(&self, expr: &str) -> Result<String, String> {
        calc::evaluate_expr(expr)
    }

    fn timezone_status(&self) -> String {
        tz::status()
    }

    fn night_light_status(&self) -> String {
        night_light::status()
    }

    fn set_night_light(&self, mode: &str) -> Result<String, String> {
        let (_, warmth) = night_light::read();
        let parsed = match mode {
            "off" => night_light::Mode::Off,
            "auto" | "sunset" => night_light::Mode::Auto,
            "warm" | "on" => night_light::Mode::Warm,
            other => return Err(format!("invalid mode `{other}` (use off, auto, or warm)")),
        };
        night_light::write(parsed, warmth).map_err(|e| e.to_string())?;
        night_light::apply()?;
        Ok(night_light::status())
    }

    fn notes_dir(&self) -> PathBuf {
        notes::notes_dir()
    }

    fn note_title(&self, body: &str, fallback: &str) -> String {
        notes::title_from(body, fallback)
    }

    fn new_note_path(&self, dir: &Path, title: &str, now: SystemTime) -> PathBuf {
        notes::new_note_path(dir, title, now)
    }

    fn dictate_model_path(&self) -> PathBuf {
        dictate::model_path()
    }

    fn quake_is_tall(&self) -> bool {
        quake::QuakeConfig::load().height == quake::SheetHeight::Tall
    }

    fn quake_heights(&self) -> (u16, u16) {
        (
            quake::HEIGHT_PERCENT as u16,
            quake::TALL_HEIGHT_PERCENT as u16,
        )
    }

    fn quake_apply_height(&self, tall: bool) {
        let next = if tall {
            quake::SheetHeight::Tall
        } else {
            quake::SheetHeight::Peek
        };
        let _ = quake::apply_height(Some(next));
    }

    fn quake_hide(&self) {
        let _ = quake::run(&["hide".into()]);
    }
}

/// Entry point for `hayato agent-console [--quake]`.
pub fn menu(
    args: &[String],
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    design: &Design,
) -> Result<i32, Failure> {
    let quake_mode = args.iter().any(|a| a == "--quake");
    let mut screen = AgentConsoleScreen::new(quake_mode, Arc::new(CliAgentHost));
    let mut app = App::new(Header::new("Hayato").subtitle("Agent Console"))
        .design(design.clone())
        .screen(&mut screen);
    app.run(terminal)
        .map_err(|e| Failure::new("agent console error", e.to_string()))
}
