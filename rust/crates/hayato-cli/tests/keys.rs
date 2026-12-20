//! The key contract, checked from the source (desktop `AGENTS.md`, Navigation).
//!
//! A key bar is a promise: `[^Y]  copy` says Ctrl+Y copies. The QR window once
//! hinted `^C` for copy while Ctrl+C closed the window and lost the code, and
//! four screens used Ctrl+R for restore, reset, reveal and "folder". This test
//! reads every literal `KeyHint::new(key, label)` and `ActionItem::new(id, key,
//! label)` in `hayato-cli/src` and fails when
//!
//! - a hint names Ctrl+C for anything but cancel/close (Ctrl+C never copies),
//! - a copy is hinted on a chord other than Ctrl+Y,
//! - Ctrl+R, Ctrl+Q, Ctrl+S or Ctrl+Y carry another verb than the table's,
//! - a key bar writes `Ctrl+X` instead of `^X` (prose keeps `Ctrl+X`),
//! - a hinted `^X` has no `Char('x')` handler in its module.
//!
//! It also reads every literal `draw_card` title: rule 18 says the title is the
//! context in sentence case, never an ALL CAPS `BRAND // SURFACE` banner.
//!
//! The checks are static, so they see literals only; a hint built from a
//! variable is not checked.

use std::fs;
use std::path::{Path, PathBuf};

fn sources(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(sources(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
    found
}

/// The string literal at the start of `text` (after whitespace), and the rest.
fn literal(text: &str) -> Option<(String, &str)> {
    let text = text.trim_start();
    let body = text.strip_prefix('"')?;
    let mut out = String::new();
    let mut escaped = false;
    for (at, c) in body.char_indices() {
        if escaped {
            out.push(c);
            escaped = false;
        } else if c == '\\' {
            out.push(c);
            escaped = true;
        } else if c == '"' {
            return Some((out, &body[at + 1..]));
        } else {
            out.push(c);
        }
    }
    None
}

/// `count` comma-separated string literals after a call's opening parenthesis.
/// A non-literal argument stops the list (it comes back shorter).
fn literals(mut text: &str, count: usize) -> Vec<String> {
    let mut out = Vec::new();
    for index in 0..count {
        if index > 0 {
            match text.trim_start().strip_prefix(',') {
                Some(rest) => text = rest,
                None => break,
            }
        }
        match literal(text) {
            Some((value, rest)) => {
                out.push(value);
                text = rest;
            }
            None => break,
        }
    }
    out
}

struct Hint {
    file: PathBuf,
    key: String,
    /// The label, plus the action id for an `ActionItem` (its label may be
    /// empty: the greeter's power pills are glyphs).
    words: String,
}

fn hints(files: &[(PathBuf, String)]) -> Vec<Hint> {
    let mut out = Vec::new();
    for (file, text) in files {
        for (at, _) in text.match_indices("KeyHint::new(") {
            let args = literals(&text[at + "KeyHint::new(".len()..], 2);
            if args.len() == 2 {
                out.push(Hint {
                    file: file.clone(),
                    key: args[0].clone(),
                    words: args[1].to_lowercase(),
                });
            }
        }
        for (at, _) in text.match_indices("ActionItem::new(") {
            let args = literals(&text[at + "ActionItem::new(".len()..], 3);
            if args.len() >= 2 {
                let label = args.get(2).cloned().unwrap_or_default();
                out.push(Hint {
                    file: file.clone(),
                    key: args[1].clone(),
                    words: format!("{} {}", label, args[0]).to_lowercase(),
                });
            }
        }
    }
    out
}

/// The Ctrl letters a key names: `^Y`, `Ctrl+Y`, `c/^Y` -> `['y']`.
fn chords(key: &str) -> Vec<char> {
    let mut out = Vec::new();
    let mut rest = key;
    while !rest.is_empty() {
        let after = if let Some(tail) = rest.strip_prefix('^') {
            Some(tail)
        } else {
            rest.strip_prefix("Ctrl+")
        };
        if let Some(tail) = after {
            let mut chars = tail.chars();
            if let Some(letter) = chars.next()
                && letter.is_ascii_alphabetic()
                && !chars.next().is_some_and(|c| c.is_ascii_alphabetic())
            {
                out.push(letter.to_ascii_lowercase());
            }
            rest = tail;
            continue;
        }
        let mut chars = rest.chars();
        chars.next();
        rest = chars.as_str();
    }
    out
}

fn any(words: &str, verbs: &[&str]) -> bool {
    verbs.iter().any(|verb| words.contains(verb))
}

fn cli_sources() -> Vec<(PathBuf, String)> {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut dirs = vec![manifest.join("src")];
    if let Some(crates) = manifest.parent() {
        for name in [
            "hayato-agent",
            "hayato-connect",
            "hayato-share",
            "hayato-software",
            "hayato-steam",
            "hayato-streaming",
        ] {
            let src = crates.join(name).join("src");
            if src.is_dir() {
                dirs.push(src);
            }
        }
    }
    dirs.iter()
        .flat_map(|dir| sources(dir))
        .map(|path| {
            let text = fs::read_to_string(&path).unwrap();
            (path, text)
        })
        .collect()
}

#[test]
fn the_chords_parser_reads_both_notations() {
    assert_eq!(chords("^Y"), vec!['y']);
    assert_eq!(chords("c/^Y"), vec!['y']);
    assert_eq!(chords("Ctrl+R"), vec!['r']);
    assert_eq!(chords("s/^S"), vec!['s']);
    assert!(chords("Esc").is_empty());
    assert!(chords("^Tab").is_empty());
    assert_eq!(
        literals(r#" "^Y" , "copy \"it\"" )"#, 2),
        vec!["^Y".to_string(), "copy \\\"it\\\"".to_string()]
    );
}

#[test]
fn every_hint_keeps_the_verb_table() {
    let files = cli_sources();
    let hints = hints(&files);
    assert!(hints.len() > 200, "the walk found {} hints", hints.len());
    let mut broken = Vec::new();
    for hint in &hints {
        let where_ = format!(
            "{} [{}] {}",
            hint.file
                .strip_prefix(env!("CARGO_MANIFEST_DIR"))
                .unwrap_or(hint.file.as_path())
                .display(),
            hint.key,
            hint.words.trim()
        );
        let keys = chords(&hint.key);
        let words = hint.words.as_str();
        if keys.contains(&'c') && !any(words, &["cancel", "close", "stop", "quit"]) {
            broken.push(format!("{where_}: Ctrl+C is cancel/close, never copy"));
        }
        if words.contains("copy") && !keys.is_empty() && !keys.contains(&'y') {
            broken.push(format!("{where_}: a copy is hinted on Ctrl+Y"));
        }
        if keys.contains(&'y') && !any(words, &["copy", "yank"]) {
            broken.push(format!("{where_}: Ctrl+Y is copy"));
        }
        // The greeter's power pill is behind a confirm and is a login-screen
        // glyph row, not a window's refresh; it is the one listed exception.
        if keys.contains(&'r') && !any(words, &["refresh", "rescan", "reload", "reboot"]) {
            broken.push(format!("{where_}: Ctrl+R is refresh"));
        }
        if keys.contains(&'q') && !any(words, &["quit", "close", "leave"]) {
            broken.push(format!("{where_}: Ctrl+Q is quit"));
        }
        if keys.contains(&'s') && !any(words, &["share", "save", "send", "apply"]) {
            broken.push(format!("{where_}: Ctrl+S is share (save inside a form)"));
        }
        if hint.key.contains("Ctrl+") {
            broken.push(format!(
                "{where_}: a key bar writes ^X, prose writes Ctrl+X"
            ));
        }
    }
    assert!(broken.is_empty(), "key contract:\n{}", broken.join("\n"));
}

#[test]
fn every_hinted_ctrl_chord_has_a_handler_in_its_module() {
    let files = cli_sources();
    let mut broken = Vec::new();
    for hint in hints(&files) {
        let dir = hint.file.parent().unwrap().to_path_buf();
        for letter in chords(&hint.key) {
            let lower = format!("Char('{letter}'");
            let upper = format!("'{}'", letter.to_ascii_uppercase());
            let handled = files.iter().any(|(path, text)| {
                path.parent() == Some(dir.as_path())
                    && (text.contains(&lower) || text.contains(&upper))
            });
            if !handled {
                broken.push(format!(
                    "{} hints [{}] but no module in its folder matches Char('{letter}')",
                    hint.file.display(),
                    hint.key
                ));
            }
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

#[test]
fn a_card_title_is_the_context_not_a_banner() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let mut broken = Vec::new();
    let mut checked = 0;
    for name in [
        "hayato-cli",
        "hayato-cassette",
        "hayato-ui",
        "hayato-streaming",
    ] {
        for file in sources(&crates.join(name).join("src")) {
            let text = fs::read_to_string(&file).unwrap();
            for (at, _) in text.match_indices("draw_card(") {
                let call = &text[at..];
                let call = &call[..call.find(';').unwrap_or(call.len())];
                let Some(open) = call.find("Some(\"") else {
                    continue;
                };
                let Some((title, _)) = literal(&call[open + "Some(".len()..]) else {
                    continue;
                };
                checked += 1;
                let letters: Vec<char> = title.chars().filter(|c| c.is_alphabetic()).collect();
                let shouting = letters.len() > 3 && letters.iter().all(|c| c.is_uppercase());
                if shouting || title.contains(" // ") {
                    broken.push(format!("{}: {title:?}", file.display()));
                }
            }
        }
    }
    assert!(checked > 20, "the walk found {checked} card titles");
    assert!(
        broken.is_empty(),
        "card titles are sentence-case context (rule 18):\n{}",
        broken.join("\n")
    );
}

#[test]
fn empty_states_share_one_vocabulary() {
    // Rule 19: one wording per state, `<What> · <next step>`, and "drives" for
    // hardware. Four spellings of "the clipboard is empty" read as four states.
    let stale = [
        "Clipboard empty",
        "Clipboard is empty —",
        "Clipboard is empty (",
        "removable disks available",
        "Rescanned removable disks",
        "Rescan removable disks",
    ];
    let mut broken = Vec::new();
    for (path, text) in cli_sources() {
        for phrase in stale {
            if text.contains(phrase) {
                broken.push(format!("{}: {phrase:?}", path.display()));
            }
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
