//! The admin password travels over one pipe and nowhere else (invariant 31).
//!
//! A fake `sudo` on `PATH` records its argv, its environment and its stdin.
//! The marker must be in the stdin record only. The second test is the argv
//! guard: a `sudo` argv in `hayato-cli/src` starts with `-n` (the primed
//! timestamp, never a prompt), and only `privileged.rs` may pass `-S`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use hayato_cli::system::privileged::{Secret, Verdict, verify_in};

const MARKER: &str = "hunter2-xyz";

#[test]
fn the_password_is_only_on_sudos_stdin() {
    let dir = tempfile::tempdir().unwrap();
    let rec = dir.path().join("rec");
    fs::create_dir_all(&rec).unwrap();
    let bin = dir.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{r}/argv'\nenv > '{r}/env'\ncat > '{r}/stdin'\nexit 0\n",
        r = rec.display()
    );
    let sudo = bin.join("sudo");
    fs::write(&sudo, script).unwrap();
    fs::set_permissions(&sudo, fs::Permissions::from_mode(0o755)).unwrap();

    let path = format!("{}:/usr/bin:/bin", bin.display());
    assert_eq!(verify_in(Secret::from(MARKER), &path), Verdict::Granted);

    let argv = fs::read_to_string(rec.join("argv")).unwrap();
    let env = fs::read_to_string(rec.join("env")).unwrap();
    let stdin = fs::read_to_string(rec.join("stdin")).unwrap();
    assert_eq!(stdin, format!("{MARKER}\n"), "one line, then EOF");
    assert!(!argv.contains(MARKER), "argv: {argv}");
    assert_eq!(argv.lines().collect::<Vec<_>>(), ["-S", "-p", "", "-v"]);
    assert!(!env.contains(MARKER), "env: {env}");
    assert!(!env.contains("SUDO_ASKPASS"), "the environment is cleared");
    assert!(env.contains("LC_ALL=C"));

    // Nothing else the window writes carries it.
    for leftover in walk(dir.path()) {
        if leftover.ends_with("stdin") || leftover.ends_with("sudo") {
            continue;
        }
        let text = fs::read_to_string(&leftover).unwrap_or_default();
        assert!(
            !text.contains(MARKER),
            "{} has the password",
            leftover.display()
        );
    }
}

#[test]
fn a_refused_verify_is_classified_not_logged() {
    let dir = tempfile::tempdir().unwrap();
    let sudo = dir.path().join("sudo");
    fs::write(
        &sudo,
        "#!/bin/sh\ncat >/dev/null\necho 'Sorry, try again.' >&2\necho 'sudo: 1 incorrect password attempt' >&2\nexit 1\n",
    )
    .unwrap();
    fs::set_permissions(&sudo, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:/usr/bin:/bin", dir.path().display());
    assert_eq!(
        verify_in(Secret::from(MARKER), &path),
        Verdict::WrongPassword
    );
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                found.extend(walk(&path));
            } else {
                found.push(path);
            }
        }
    }
    found
}

/// Every `.rs` file under `dir`.
fn sources(dir: &Path) -> Vec<PathBuf> {
    walk(dir)
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "rs"))
        .collect()
}

/// The next string literal after byte `from`, if any.
fn next_literal(text: &str, from: usize) -> Option<&str> {
    let rest = &text[from..];
    let start = rest.find('"')? + 1;
    let end = rest[start..].find('"')?;
    Some(&rest[start..start + end])
}

#[test]
fn a_sudo_argv_starts_with_dash_n_outside_the_gate() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut bad = Vec::new();
    let mut seen = 0;
    for file in sources(&src) {
        let name = file.display().to_string();
        if name.ends_with("system/privileged.rs") {
            continue;
        }
        let text = fs::read_to_string(&file).unwrap();
        // Comments and doc lines are prose, not argv.
        let code: String = text
            .lines()
            .map(|line| {
                if line.trim_start().starts_with("//") {
                    ""
                } else {
                    line
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let mut at = 0;
        while let Some(pos) = code[at..].find("\"sudo\"") {
            let start = at + pos;
            let end = start + "\"sudo\"".len();
            at = end;
            // The first word of an argv follows `[` or `(`; a `,` before it
            // means a list of package or tool names.
            let before = code[..start].trim_end();
            if !(before.ends_with('[') || before.ends_with('(')) {
                continue;
            }
            // `for name in ["sudo", "audio"]` is a list of names, not argv.
            if before.ends_with(" in [") {
                continue;
            }
            seen += 1;
            if next_literal(&code, end) != Some("-n") {
                let line = code[..start].lines().count();
                bad.push(format!("{name}:{line}"));
            }
        }
        if code.contains("\"-S\", \"-p\"") {
            bad.push(format!("{name}: sudo -S belongs to system/privileged.rs"));
        }
    }
    assert!(seen > 5, "the scan found the sudo argv builders ({seen})");
    assert!(
        bad.is_empty(),
        "sudo without -n (it would prompt over the frame); use system::privileged: {bad:?}"
    );
}
