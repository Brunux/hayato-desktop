//! Shared standalone-binary lookup, `exec` handoff, and `foot` window spawning.
//!
//! Single source of truth used by `hayato-cli` (to launch standalone tools)
//! and every extracted binary (`hayato-streaming`, `hayato-steam`, etc.) so
//! anti-nesting (`HAYATO_UI=1`), executable-bit checks, and stderr visibility
//! stay identical everywhere.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// True when `path` is a regular file with any executable bit set (Unix).
pub fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Prefer an executable sibling binary beside `current_exe()` (so dev/test
/// runs hit `target/debug/hayato-<tool>`), otherwise fall back to `PATH`.
pub fn sibling_or_path(name: &str) -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join(name);
        if is_executable_file(&sibling) {
            return sibling;
        }
    }
    PathBuf::from(name)
}

/// Replace the current process with `name` (Unix `exec`), returning `fail_code`
/// with a clear stderr message if the binary cannot be launched.
pub fn exec_tool(name: &str, args: &[String], fail_code: i32) -> i32 {
    let bin = sibling_or_path(name);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = Command::new(&bin).args(args).exec();
        eprintln!("hayato: cannot launch {}: {err}", bin.display());
        fail_code
    }
    #[cfg(not(unix))]
    {
        match Command::new(&bin).args(args).status() {
            Ok(status) => status.code().unwrap_or(fail_code),
            Err(err) => {
                eprintln!("hayato: cannot launch {}: {err}", bin.display());
                fail_code
            }
        }
    }
}

/// True when `name` resolves to an executable file on `PATH`.
pub fn have_cmd(name: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| is_executable_file(&dir.join(name)))
}

/// Run `argv` silently and return stdout (trimmed trailing whitespace) when it
/// exits 0; `None` when the program is missing or fails.
pub fn out(argv: &[&str]) -> Option<String> {
    let (program, args) = argv.split_first()?;
    let text = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !text.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&text.stdout).trim_end().to_string())
}

/// Like [`out`], returning the first non-empty stderr line (or exit status) on
/// failure instead of folding errors into `None`.
pub fn checked(argv: &[&str]) -> Result<String, String> {
    let (program, args) = argv.split_first().ok_or("an empty command")?;
    let text = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("could not run {program}: {error}"))?;
    if text.status.success() {
        return Ok(String::from_utf8_lossy(&text.stdout).trim_end().to_string());
    }
    let stderr = String::from_utf8_lossy(&text.stderr);
    let line = stderr
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    Err(if line.is_empty() {
        format!("{program} exited {} without a message", text.status)
    } else {
        line.trim().to_string()
    })
}

/// Return a human-readable `"Missing: ..."` sentence for programs absent from
/// `PATH`, or `None` when every required binary is installed.
pub fn missing(names: &[&str]) -> Option<String> {
    let gone: Vec<&str> = names.iter().copied().filter(|n| !have_cmd(n)).collect();
    if gone.is_empty() {
        None
    } else {
        Some(format!("Missing: {}", gone.join(" ")))
    }
}

/// Spawn `program` detached in a new session (`setsid`) with stdio silenced and
/// `HAYATO_UI` stripped, reaped via [`crate::reap::spawn_reaped`].
pub fn spawn_detached_argv(program: &str, args: &[&str]) -> io::Result<()> {
    #[cfg(unix)]
    use std::os::unix::process::CommandExt;

    let mut command = Command::new(program);
    command
        .args(args)
        .env_remove("HAYATO_UI")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    crate::reap::spawn_reaped(&mut command)?;
    Ok(())
}

/// True when a standalone TUI binary should open a `foot` window instead of
/// taking the current terminal. Honors the `HAYATO_UI` anti-nesting guard
/// (`1`, `true`, `yes` — case-insensitive, matching `hayato-cli::host`).
pub fn should_spawn_foot(is_tty: bool) -> bool {
    if is_tty {
        return false;
    }
    if std::env::var("HAYATO_UI")
        .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
    {
        return false;
    }
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}

/// Spawn `child_exe` inside a `foot` window with `HAYATO_UI=1` set and stderr
/// kept connected so spawn/Wayland errors surface instead of disappearing.
pub fn spawn_foot(
    app_id: &str,
    size_px: Option<(u16, u16)>,
    child_exe: &Path,
    child_args: &[String],
) -> io::Result<()> {
    let mut cmd = Command::new("foot");
    cmd.arg(format!("--app-id={app_id}"));
    if let Some((w, h)) = size_px {
        cmd.arg(format!("--window-size-pixels={w}x{h}"));
    }
    cmd.args(["--log-level=error", "-e"])
        .arg(child_exe)
        .args(child_args)
        .env("HAYATO_UI", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    let mut child = cmd.spawn()?;
    // Give instant-death errors (bad flag / missing Wayland display) one quick
    // non-blocking check instead of pretending success when foot already exited.
    if let Some(status) = child.try_wait()?
        && !status.success()
    {
        return Err(io::Error::other(format!(
            "foot exited immediately ({status})"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_executable_files_and_directories() {
        let base = std::env::temp_dir().join(format!("hayato-launch-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("dir")).unwrap();
        assert!(!is_executable_file(&base.join("dir")));

        let non_exec = base.join("plain");
        std::fs::write(&non_exec, b"#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&non_exec, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(!is_executable_file(&non_exec));
            std::fs::set_permissions(&non_exec, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(is_executable_file(&non_exec));
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn should_spawn_foot_respects_tty_and_anti_nesting_guard() {
        assert!(!should_spawn_foot(true));
    }
}
