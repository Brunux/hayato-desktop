//! Managed local `llama-server` lifecycle and zero-dependency HTTP/1.1 SSE
//! streaming client for Qwen3.5-0.8B and Qwen3-1.7B.
//!
//! Binds strictly to `127.0.0.1` on an ephemeral port, pins inference to ARM64
//! big cores (`taskset -c 4-7 -t 4 -fa on -ctk q8_0 -ctv q8_0`), and streams
//! `/v1/chat/completions` chunks over a plain `std::net::TcpStream` so `Esc`
//! can abort generation within <=100 ms with zero async runtime bloat.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::tools::ParsedToolCall;

/// A local GGUF model discovered under `$XDG_DATA_HOME/hayato/models`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalModelSpec {
    pub display_name: String,
    pub quant: String,
    pub path: PathBuf,
    pub size_mb: u64,
    pub ctx_tokens: u32,
}

impl LocalModelSpec {
    pub fn from_path(path: PathBuf) -> Self {
        let file = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("local.gguf");
        let lower = file.to_ascii_lowercase();
        let display_name = if lower.contains("qwen3.5") && lower.contains("0.8b") {
            "Qwen3.5-0.8B".to_string()
        } else if lower.contains("qwen") && lower.contains("1.7b") {
            "Qwen3-1.7B".to_string()
        } else if lower.contains("qwen") && lower.contains("0.6b") {
            "Qwen3-0.6B".to_string()
        } else {
            file.trim_end_matches(".gguf").to_string()
        };
        let quant = if lower.contains("q4_k_m") {
            "Q4_K_M".to_string()
        } else if lower.contains("q8_0") {
            "Q8_0".to_string()
        } else if lower.contains("q5_k_m") {
            "Q5_K_M".to_string()
        } else {
            "GGUF".to_string()
        };
        let size_mb = std::fs::metadata(&path)
            .map(|m| m.len() / (1024 * 1024))
            .unwrap_or(0);
        // Full 4096 context fits on 4 GB ARM64 for both 0.8B (q8_0 KV) and
        // 1.7B (q4_0 KV + -np 1 + -b 256), leaving ~3.6k tokens after the lean
        // base prompt + MCP tool schemas.
        Self {
            display_name,
            quant,
            path,
            size_mb,
            ctx_tokens: 4096,
        }
    }

    pub fn short_label(&self) -> String {
        format!("{} ({})", self.display_name, self.quant)
    }
}

/// Pinned model entry shown in `ModelPicker` (`^M`), whether already downloaded
/// on disk or available to fetch via `hayato-model --fetch <slug>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelCatalogItem {
    pub slug: String,
    pub display_name: String,
    pub quant: String,
    pub approx_mb: u64,
    pub is_default: bool,
    pub installed: Option<LocalModelSpec>,
}

/// Default pinned model slug (`Qwen3.5-0.8B Q4_K_M`, 517 MB).
pub const DEFAULT_MODEL_SLUG: &str = "qwen3.5-0.8b-wsp-Q4_K_M";

const PINNED_MODELS: [(&str, &str, &str, u64, bool); 4] = [
    (DEFAULT_MODEL_SLUG, "Qwen3.5-0.8B", "Q4_K_M", 517, true),
    ("qwen3-1.7b-Q4_K_M", "Qwen3-1.7B", "Q4_K_M", 1100, false),
    ("qwen3-1.7b-Q4_0", "Qwen3-1.7B", "Q4_0", 1020, false),
    ("qwen3.5-0.8b-wsp-Q8_0", "Qwen3.5-0.8B", "Q8_0", 850, false),
];

/// Full model catalog: default `Qwen3.5-0.8B` first, followed by downloadable
/// pinned models and any extra `.gguf` files in `$XDG_DATA_HOME/hayato/models`.
pub fn model_catalog() -> Vec<ModelCatalogItem> {
    let installed = discover_models();
    let mut items = Vec::new();
    for (slug, name, quant, mb, is_default) in PINNED_MODELS {
        let found = installed
            .iter()
            .find(|m| {
                m.path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|stem| stem == slug)
            })
            .cloned();
        items.push(ModelCatalogItem {
            slug: slug.to_string(),
            display_name: name.to_string(),
            quant: quant.to_string(),
            approx_mb: found.as_ref().map_or(mb, |m| m.size_mb),
            is_default,
            installed: found,
        });
    }
    for m in installed {
        let stem = m
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if !items.iter().any(|i| i.slug == stem) {
            items.push(ModelCatalogItem {
                slug: stem,
                display_name: m.display_name.clone(),
                quant: m.quant.clone(),
                approx_mb: m.size_mb,
                is_default: false,
                installed: Some(m),
            });
        }
    }
    items
}

fn validate_model_slug(slug: &str) -> Result<(), String> {
    if slug.is_empty()
        || slug.starts_with('-')
        || slug.contains("..")
        || !slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(format!("invalid model slug `{slug}`"));
    }
    Ok(())
}

/// Download and SHA256-verify a pinned model via `hayato-model --fetch <slug>`.
pub fn fetch_model_blocking(slug: &str) -> Result<LocalModelSpec, String> {
    validate_model_slug(slug)?;
    let home = std::env::var("HOME").unwrap_or_else(|_| "/root".to_string());
    let script = PathBuf::from(&home).join(".config/bin/hayato-model");
    let prog = if script.is_file() {
        script.to_string_lossy().into_owned()
    } else {
        "hayato-model".to_string()
    };
    let out = Command::new(&prog)
        .args(["--fetch", slug])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("failed to run hayato-model --fetch {slug}: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = err.lines().last().unwrap_or("download failed").trim();
        return Err(format!("hayato-model --fetch {slug}: {msg}"));
    }
    discover_models()
        .into_iter()
        .find(|m| {
            m.path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|stem| stem == slug)
        })
        .ok_or_else(|| format!("model {slug}.gguf not found after fetch"))
}

/// Discover all installed local `.gguf` models with `Qwen3.5-0.8B` (`DEFAULT_MODEL_SLUG`) first.
pub fn discover_models() -> Vec<LocalModelSpec> {
    let mut found = Vec::new();
    if let Ok(explicit) = std::env::var("HAYATO_MODEL_PATH") {
        let p = PathBuf::from(explicit);
        if p.is_file() {
            found.push(LocalModelSpec::from_path(p));
        }
    }
    let data_dir = std::env::var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|_| PathBuf::from("/tmp"));
    let models_dir = data_dir.join("hayato/models");
    let default_path = models_dir.join(format!("{DEFAULT_MODEL_SLUG}.gguf"));
    if default_path.is_file() && !found.iter().any(|m| m.path == default_path) {
        found.push(LocalModelSpec::from_path(default_path));
    }
    if let Ok(rd) = std::fs::read_dir(&models_dir) {
        let mut paths: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("gguf"))
            .collect();
        paths.sort();
        for p in paths {
            if !found.iter().any(|m| m.path == p) {
                found.push(LocalModelSpec::from_path(p));
            }
        }
    }
    found
}

/// Managed local `llama-server` process. Dropping stops the process cleanly.
pub struct LlamaServerHandle {
    pub addr: String,
    child: Option<Child>,
    log_path: Option<PathBuf>,
}

impl LlamaServerHandle {
    /// Connect to `HAYATO_LLM_URL` if configured, otherwise spawn a private
    /// `llama-server` on `127.0.0.1:<ephemeral_port>` pinned to big cores 4-7.
    pub fn start(model: &LocalModelSpec, abort: &Arc<AtomicBool>) -> Result<Self, String> {
        if let Ok(url) = std::env::var("HAYATO_LLM_URL") {
            let trimmed = url.trim().trim_end_matches('/');
            let Some(host_port) = trimmed.strip_prefix("http://") else {
                return Err(format!(
                    "HAYATO_LLM_URL must use http://loopback:port (got `{trimmed}`)"
                ));
            };
            if host_port.contains('/') || host_port.contains('?') || host_port.contains('#') {
                return Err(format!(
                    "HAYATO_LLM_URL must not include a path or query (got `{trimmed}`)"
                ));
            }
            let addr = host_port.to_string();
            let host_only = addr
                .rsplit_once(':')
                .map(|(h, _)| h)
                .unwrap_or(&addr)
                .trim_matches(|c| c == '[' || c == ']');
            if !matches!(host_only, "127.0.0.1" | "::1" | "localhost") {
                return Err(format!(
                    "HAYATO_LLM_URL refused non-loopback host `{host_only}`"
                ));
            }
            if check_health(&addr) {
                return Ok(Self {
                    addr,
                    child: None,
                    log_path: None,
                });
            }
            return Err(format!("HAYATO_LLM_URL ({addr}) did not answer /health"));
        }

        if !hayato_ui::launch::have_cmd("llama-server") {
            return Err(
                "llama-server is not installed — run `hayato-model --fetch` or install llama.cpp"
                    .into(),
            );
        }

        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("cannot allocate local port: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("cannot read local port: {e}"))?
            .port();
        drop(listener);

        let port_str = port.to_string();
        let ctx_str = model.ctx_tokens.to_string();
        let model_str = model.path.to_string_lossy().into_owned();
        let low_ram = total_ram_mb().is_some_and(|mb| mb <= 4608);
        let kv_quant = if low_ram && (model.size_mb >= 900 || model.display_name.contains("1.7B")) {
            "q4_0"
        } else {
            "q8_0"
        };
        let panvk_icd = Path::new("/usr/local/share/vulkan/icd.d/panfrost_icd.aarch64.json");
        let use_gpu = gpu_offload_requested()
            && (hayato_ui::launch::have_cmd("llama-vulkan") || panvk_icd.exists());

        let mut server_args: Vec<&str> = vec![
            "-m",
            &model_str,
            "--host",
            "127.0.0.1",
            "--port",
            &port_str,
            "-t",
            "4",
            "-np",
            "1",
            "-c",
            &ctx_str,
            "-ctk",
            kv_quant,
            "-ctv",
            kv_quant,
            "--jinja",
            "--no-webui",
        ];
        if use_gpu {
            server_args.extend([
                "-ngl",
                "99",
                "-fa",
                "off",
                "-b",
                "128",
                "-ub",
                "128",
                "--no-warmup",
            ]);
        } else {
            // Explicitly pass `--device none` so hosts with `libggml1-backend-vulkan`
            // + PanVK installed don't silently drop from ~17.6 t/s (4x A76) to ~1.8-4.2 t/s.
            server_args.extend(["--device", "none", "-fa", "on", "-b", "256", "-ub", "128"]);
        }

        let log_path = hayato_ui::runtime::runtime_dir().join(format!("hayato-llama-{port}.log"));
        let stderr_cfg = std::fs::File::create(&log_path)
            .map(Stdio::from)
            .unwrap_or_else(|_| Stdio::null());

        let mut cmd = if use_gpu && hayato_ui::launch::have_cmd("llama-vulkan") {
            let mut c = Command::new("llama-vulkan");
            c.arg("llama-server");
            c
        } else if hayato_ui::launch::have_cmd("taskset")
            && Path::new("/sys/devices/system/cpu/cpu7").exists()
        {
            let mut c = Command::new("taskset");
            c.args(["-c", "4-7", "llama-server"]);
            c
        } else {
            Command::new("llama-server")
        };
        if use_gpu && panvk_icd.exists() && std::env::var_os("VK_ICD_FILENAMES").is_none() {
            cmd.env("VK_ICD_FILENAMES", panvk_icd);
        }
        let child = cmd
            .args(&server_args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(stderr_cfg)
            .spawn()
            .map_err(|e| format!("failed to start llama-server: {e}"))?;
        // Protect Swayfx on 4 GB hosts: make the kernel OOM killer target
        // llama-server first (equivalent to `choom -n 1000`).
        let _ = std::fs::write(format!("/proc/{}/oom_score_adj", child.id()), "1000\n");

        let mut handle = Self {
            addr: format!("127.0.0.1:{port}"),
            child: Some(child),
            log_path: Some(log_path.clone()),
        };

        let deadline = Instant::now() + Duration::from_secs(25);
        while Instant::now() < deadline {
            if abort.load(Ordering::Relaxed) {
                return Err("startup cancelled".into());
            }
            if let Some(ref mut c) = handle.child
                && let Ok(Some(st)) = c.try_wait()
            {
                let detail = read_last_log_line(&log_path);
                return Err(match detail {
                    Some(line) => format!("llama-server exited early ({st}): {line}"),
                    None => format!("llama-server exited early ({st})"),
                });
            }
            if check_health(&handle.addr) {
                return Ok(handle);
            }
            std::thread::sleep(Duration::from_millis(120));
        }
        Err("llama-server did not become healthy within 25 s".into())
    }
}

impl Drop for LlamaServerHandle {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(path) = self.log_path.take() {
            let _ = std::fs::remove_file(path);
        }
        assert!(validate_model_slug("qwen3.5-0.8b").is_ok());
        assert!(validate_model_slug("../evil").is_err());
        assert!(validate_model_slug("--help").is_err());
        assert!(is_http_200_status("HTTP/1.1 200 OK"));
        assert!(!is_http_200_status("HTTP/1.1 500 error 200"));
    }
}

fn read_last_log_line(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| {
            let mut out: String = line.chars().take(120).collect();
            if line.chars().count() > 120 {
                out.push('…');
            }
            out
        })
}

fn total_ram_mb() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return Some(kb / 1024);
        }
    }
    None
}

fn is_http_200_status(status_line: &str) -> bool {
    status_line.split_whitespace().nth(1) == Some("200")
}

fn check_health(addr: &str) -> bool {
    let Ok(mut stream) = TcpStream::connect(addr) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
    let req = format!("GET /health HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).is_ok() && is_http_200_status(&line)
}

/// Events streamed from the background inference worker to `AgentConsoleScreen`.
#[derive(Debug)]
pub enum StreamEvent {
    Token(String),
    Completed {
        full_text: String,
        tool_calls: Vec<ParsedToolCall>,
        prompt_tokens: u32,
        completion_tokens: u32,
    },
    Error(String),
}

/// Stream a `/v1/chat/completions` request against `addr` (`127.0.0.1:<port>`).
pub fn stream_chat_completion(
    addr: &str,
    messages: &[Value],
    tools: &[Value],
    tx: &Sender<StreamEvent>,
    abort: &Arc<AtomicBool>,
) {
    let body = json!({
        "model": "local",
        "messages": messages,
        "tools": tools,
        "tool_choice": "auto",
        "stream": true,
        "stream_options": { "include_usage": true },
        "temperature": 0.2,
        "max_tokens": 1024,
    })
    .to_string();

    let mut stream = match TcpStream::connect(addr) {
        Ok(s) => s,
        Err(e) => {
            let _ = tx.send(StreamEvent::Error(format!(
                "cannot connect to llama-server ({addr}): {e}"
            )));
            return;
        }
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(120)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let http_req = format!(
        "POST /v1/chat/completions HTTP/1.1\r\n\
         Host: {addr}\r\n\
         Content-Type: application/json\r\n\
         Accept: text/event-stream\r\n\
         Connection: close\r\n\
         Content-Length: {}\r\n\r\n{}",
        body.len(),
        body
    );
    if let Err(e) = stream.write_all(http_req.as_bytes()) {
        let _ = tx.send(StreamEvent::Error(format!(
            "write to llama-server failed: {e}"
        )));
        return;
    }

    let mut reader = BufReader::new(stream);
    // Read HTTP status line + headers.
    let mut status_line = String::new();
    loop {
        if abort.load(Ordering::Relaxed) {
            return;
        }
        match reader.read_line(&mut status_line) {
            Ok(0) => {
                let _ = tx.send(StreamEvent::Error("llama-server closed connection".into()));
                return;
            }
            Ok(_) => break,
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                continue;
            }
            Err(e) => {
                let _ = tx.send(StreamEvent::Error(format!("read failed: {e}")));
                return;
            }
        }
    }
    if !is_http_200_status(&status_line) {
        let _ = tx.send(StreamEvent::Error(format!(
            "llama-server returned {}",
            status_line.trim()
        )));
        return;
    }
    loop {
        let mut hdr = String::new();
        match reader.read_line(&mut hdr) {
            Ok(0) => break,
            Ok(_) if hdr == "\r\n" || hdr == "\n" => break,
            Ok(_) => {}
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                if abort.load(Ordering::Relaxed) {
                    return;
                }
            }
            Err(e) => {
                let _ = tx.send(StreamEvent::Error(format!("header read failed: {e}")));
                return;
            }
        }
    }

    let mut full_text = String::new();
    let mut partial_calls: Vec<(String, String, String)> = Vec::new();
    let mut prompt_tokens = 0u32;
    let mut completion_tokens = 0u32;
    let mut line = String::new();

    loop {
        if abort.load(Ordering::Relaxed) {
            return;
        }
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => {
                let _ = tx.send(StreamEvent::Error(
                    "llama-server closed stream before [DONE]".into(),
                ));
                return;
            }
            Ok(_) => {
                let trimmed = line.trim();
                let Some(payload) = trimmed.strip_prefix("data: ") else {
                    continue;
                };
                if payload == "[DONE]" {
                    break;
                }
                let Ok(chunk) = serde_json::from_str::<Value>(payload) else {
                    continue;
                };
                if let Some(usage) = chunk.get("usage") {
                    if let Some(p) = usage.get("prompt_tokens").and_then(Value::as_u64) {
                        prompt_tokens = p as u32;
                    }
                    if let Some(c) = usage.get("completion_tokens").and_then(Value::as_u64) {
                        completion_tokens = c as u32;
                    }
                }
                if let Some(delta) = chunk
                    .get("choices")
                    .and_then(|c| c.get(0))
                    .and_then(|c| c.get("delta"))
                {
                    if let Some(content) = delta.get("content").and_then(Value::as_str)
                        && !content.is_empty()
                    {
                        full_text.push_str(content);
                        let _ = tx.send(StreamEvent::Token(content.to_string()));
                    }
                    if let Some(tcs) = delta.get("tool_calls").and_then(Value::as_array) {
                        for tc in tcs {
                            let idx = tc.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                            while partial_calls.len() <= idx {
                                partial_calls.push((
                                    format!("call_{}", partial_calls.len() + 1),
                                    String::new(),
                                    String::new(),
                                ));
                            }
                            if let Some(id) = tc.get("id").and_then(Value::as_str)
                                && !id.is_empty()
                            {
                                partial_calls[idx].0 = id.to_string();
                            }
                            if let Some(func) = tc.get("function") {
                                if let Some(name) = func.get("name").and_then(Value::as_str) {
                                    partial_calls[idx].1.push_str(name);
                                }
                                if let Some(args) = func.get("arguments").and_then(Value::as_str) {
                                    partial_calls[idx].2.push_str(args);
                                }
                            }
                        }
                    }
                }
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                continue;
            }
            Err(e) => {
                let _ = tx.send(StreamEvent::Error(format!("stream read error: {e}")));
                return;
            }
        }
    }

    let mut tool_calls: Vec<ParsedToolCall> = partial_calls
        .into_iter()
        .filter(|(_, name, raw)| !name.is_empty() || !raw.is_empty())
        .map(|(id, name, raw_args)| {
            let arguments = if raw_args.trim().is_empty() {
                Value::Object(Map::new())
            } else {
                serde_json::from_str(&raw_args).unwrap_or(Value::Null)
            };
            ParsedToolCall {
                id,
                name,
                arguments,
                raw_args,
            }
        })
        .collect();

    let (cleaned_text, inline_calls) = if tool_calls.is_empty() && full_text.contains("<tool_call>")
    {
        super::tools::parse_qwen_tool_calls(&full_text)
    } else {
        (full_text, Vec::new())
    };
    if tool_calls.is_empty() {
        tool_calls = inline_calls;
    }

    let _ = tx.send(StreamEvent::Completed {
        full_text: cleaned_text,
        tool_calls,
        prompt_tokens,
        completion_tokens,
    });
}

fn gpu_offload_requested() -> bool {
    std::env::var("HAYATO_LLM_GPU")
        .map(|v| parse_gpu_flag(&v))
        .unwrap_or(false)
}

fn parse_gpu_flag(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "on" | "yes" | "vulkan"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_model_is_qwen35_08b_and_first_in_catalog() {
        let catalog = model_catalog();
        assert!(!catalog.is_empty());
        assert_eq!(catalog[0].slug, DEFAULT_MODEL_SLUG);
        assert!(catalog[0].is_default);
        assert!(
            catalog
                .iter()
                .any(|m| m.slug == "qwen3-1.7b-Q4_K_M" && !m.is_default),
            "Qwen3-1.7B should remain available as a downloadable catalog option"
        );
    }

    #[test]
    fn gpu_offload_flag_parses_truthy_values() {
        assert!(parse_gpu_flag("1"));
        assert!(parse_gpu_flag("vulkan"));
        assert!(parse_gpu_flag("TRUE"));
        assert!(!parse_gpu_flag("0"));
        assert!(!parse_gpu_flag(""));
        assert!(validate_model_slug("qwen3.5-0.8b").is_ok());
        assert!(validate_model_slug("../evil").is_err());
        assert!(validate_model_slug("--help").is_err());
        assert!(is_http_200_status("HTTP/1.1 200 OK"));
        assert!(!is_http_200_status("HTTP/1.1 500 error 200"));
    }
}
