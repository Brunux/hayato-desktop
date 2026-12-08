//! Language and locale (`localectl`), Settings → System.
//!
//! The session's locale is system-wide (`LANG` in `/etc/locale.conf`), so a
//! change applies at the next login. The picker lists `localectl list-locales`
//! and writes the chosen value with `localectl set-locale`; the locale is also
//! generated when `locale-gen` is present, because a name that is set but not
//! generated gives every program a warning instead of a translated UI.

use super::{out, privileged::run_cached};

pub fn current() -> String {
    parse_status(&out(&["localectl", "status"]).unwrap_or_default())
}

fn parse_status(text: &str) -> String {
    text.lines()
        .find_map(|line| {
            let line = line.trim();
            let value = line.strip_prefix("System Locale:")?.trim();
            value
                .split_whitespace()
                .find_map(|item| item.strip_prefix("LANG="))
                .map(|locale| locale.to_string())
        })
        .unwrap_or_else(|| "C.UTF-8".to_string())
}

pub fn list() -> Vec<String> {
    let mut locales: Vec<String> = out(&["localectl", "list-locales"])
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect();
    if locales.is_empty() {
        locales = out(&["locale", "-a"])
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
    }
    locales.sort();
    locales.dedup();
    locales
}

pub fn set(locale: &str) -> Result<(), String> {
    if locale.is_empty() || locale.contains(char::is_whitespace) {
        return Err("that is not a locale name".to_string());
    }
    let req = locale_request(locale);
    super::privileged::ensure(&req)?;
    run_cached(&["localectl", "set-locale", &format!("LANG={locale}")])?;
    // Debian keeps locale generation separate. A missing helper is not fatal:
    // the locale is still selected, and a later login can generate it.
    if std::path::Path::new("/usr/sbin/locale-gen").is_file() {
        let _ = run_cached(&["/usr/sbin/locale-gen", locale]);
    }
    Ok(())
}

/// Interactive `TaskView` wrapper for setting and generating a locale so the
/// multi-second `locale-gen` step streams live progress instead of freezing the UI.
pub fn set_task(locale: &str) -> Result<hayato_ui::TaskView, String> {
    if locale.is_empty() || locale.contains(char::is_whitespace) {
        return Err("that is not a locale name".to_string());
    }
    let req = locale_request(locale);
    let mut labels = vec![format!("Set system locale to {locale}")];
    let mut cmds = vec![vec![
        "sudo".into(),
        "-n".into(),
        "localectl".into(),
        "set-locale".into(),
        format!("LANG={locale}"),
    ]];
    if std::path::Path::new("/usr/sbin/locale-gen").is_file() {
        labels.push(format!("Generate {locale} locale data"));
        cmds.push(vec![
            "sudo".into(),
            "-n".into(),
            "/usr/sbin/locale-gen".into(),
            locale.to_string(),
        ]);
    }
    super::privileged::start_task(
        &req,
        "locale-set",
        format!("Language & region \u{00b7} {locale}"),
        labels,
        false,
        cmds,
    )
    .map_err(|e| format!("could not start locale task: {e}"))
}

fn locale_request(locale: &str) -> super::privileged::PrivRequest {
    super::privileged::PrivRequest::new(
        "Settings",
        format!("Set the language to {locale}"),
        "The system language is shared by every user (it applies at the next login).",
    )
    .run(format!("localectl set-locale LANG={locale}"))
    .run(format!("locale-gen {locale}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_reads_the_lang_value() {
        let text = "   System Locale: LANG=en_US.UTF-8\n       VC Keymap: (unset)\n";
        assert_eq!(parse_status(text), "en_US.UTF-8");
    }

    #[test]
    fn a_status_without_lang_falls_back_to_c_utf8() {
        assert_eq!(parse_status("System Locale: (unset)"), "C.UTF-8");
        assert_eq!(parse_status(""), "C.UTF-8");
    }
}
