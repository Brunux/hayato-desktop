//! `hayato theme` - the palette's only writer.
//!
//! A direct command (no window): `theme set` renders every surface, writes it
//! atomically, records what it wrote and asks the session to reload. The cycle
//! keys run exactly this with `next`, which is why they raise no card of their
//! own.
//!
//! Two of the exits are load-bearing, because `check-system.sh` and the key
//! bindings read them (spec 001): **0** did something, **1** nothing happened
//! (nothing to change, or a hand edit was not confirmed), **2** usage, **3**
//! failed and the reason is already on stderr.

use std::path::PathBuf;

use hayato_theme::store::{self, Outcome, Paths};
use hayato_theme::{SURFACES, Theme, builtin, wallpaper};

use crate::command::Resolved;

/// `println!` panics when the reader closes the pipe (`hayato theme list | head`),
/// which is a normal way to read a list. A write that fails is not worth a
/// panic in a command whose job is to print a few lines.
macro_rules! say {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stdout(), $($arg)*);
    }};
}

const EXIT_OK: i32 = 0;
const EXIT_NOTHING: i32 = 1;
const EXIT_USAGE: i32 = 2;
const EXIT_FAILED: i32 = 3;

/// The paths this command owns: `$HOME`, and the state directory the XDG spec
/// names (`$XDG_STATE_HOME/hayato/theme`).
pub fn paths() -> Paths {
    Paths::from_env()
}

pub fn run(resolved: &Resolved) -> i32 {
    let paths = paths();
    let args: Vec<&str> = resolved.args.iter().map(String::as_str).collect();
    match args.split_first() {
        None => list(&paths),
        Some((&"list" | &"ls", [])) => list(&paths),
        Some((&"current", [])) => current(&paths),
        Some((&"validate", rest)) => validate(rest),
        Some((&"preview", rest)) => preview(&paths, rest),
        Some((&"next", rest)) => next(&paths, rest),
        Some((&"wallpaper", rest)) if *rest == ["next"] => wallpaper_next(&paths),
        Some((&"diff", rest)) => diff(&paths, rest),
        Some((&"render", rest)) => render_into(rest),
        Some((&"set", rest)) => set(&paths, rest),
        Some((&"help" | &"--help" | &"-h", _)) => usage(),
        Some((other, _)) => {
            eprintln!("hayato theme: '{other}' is not a subcommand");
            usage()
        }
    }
}

fn usage() -> i32 {
    eprintln!(
        "usage: hayato theme [list | set NAME [--force] [--headless] | next | current | validate [NAME...]]"
    );
    eprintln!();
    eprintln!("  list       every theme, with the active one marked");
    eprintln!("  set NAME   generate every surface from NAME and reload the session");
    eprintln!("  next       the next theme in the cycle (Alt+Ctrl+Shift+T)");
    eprintln!("  current    the active theme, as `slug<TAB>name`");
    eprintln!("  validate   parse and check the built-ins (or the names given)");
    eprintln!("  preview [NAME]  the palette as a card: roles, the 16 ANSI swatches, the ratios");
    eprintln!("  wallpaper next  the next wallpaper of the active theme (Alt+Shift+W)");
    eprintln!(
        "  diff [--quiet]  compare every surface with a fresh render (the idempotence witness)"
    );
    eprintln!("  render --to DIR [--home PATH] [--theme NAME]  render every surface into DIR");
    eprintln!();
    eprintln!("  --force    replace a file a person edited");
    eprintln!("  --headless write the files only (no swaymsg/waybar/mako reload)");
    EXIT_USAGE
}

pub fn theme(slug: &str) -> Result<Theme, String> {
    let text = builtin::get(slug).ok_or_else(|| {
        format!(
            "'{slug}' is not a theme: {}",
            builtin::slugs().collect::<Vec<_>>().join(", ")
        )
    })?;
    Theme::parse(text)
}

fn list(paths: &Paths) -> i32 {
    let active = store::active(paths);
    for (slug, text) in builtin::ALL {
        let name = Theme::parse(text)
            .map(|theme| theme.name)
            .unwrap_or_else(|_| slug.to_string());
        let mark = if active.as_deref() == Some(slug) {
            "*"
        } else {
            " "
        };
        say!("{mark} {slug:<12} {name}");
    }
    EXIT_OK
}

fn current(paths: &Paths) -> i32 {
    match store::active(paths) {
        Some(slug) => {
            let name = theme(&slug).map(|theme| theme.name).unwrap_or_default();
            say!("{slug}\t{name}");
            EXIT_OK
        }
        None => {
            eprintln!("hayato theme: no theme is active (run `hayato theme set tokyo-night`)");
            EXIT_NOTHING
        }
    }
}

fn validate(names: &[&str]) -> i32 {
    let names: Vec<&str> = if names.is_empty() {
        builtin::slugs().collect()
    } else {
        names.to_vec()
    };
    let mut failed = 0;
    for slug in names {
        match theme(slug) {
            Ok(theme) => say!("ok\t{slug}\t{}", theme.name),
            Err(error) => {
                failed += 1;
                say!("fail\t{slug}\t{error}");
            }
        }
    }
    if failed == 0 { EXIT_OK } else { EXIT_FAILED }
}

/// The palette as a card, in the terminal it is printed in.
///
/// A preview, not a window: truecolour blocks are what the theme will look like,
/// they work over ssh, and nothing has to be installed to see them. The ratios
/// are the same function `validate` refuses a theme with, so the card explains
/// the refusal it would get.
fn preview(paths: &Paths, rest: &[&str]) -> i32 {
    let slug = match rest.iter().find(|arg| !arg.starts_with("--")) {
        Some(slug) => (*slug).to_string(),
        None => match store::active(paths) {
            Some(slug) => slug,
            None => "tokyo-night".to_string(),
        },
    };
    let theme = match theme(&slug) {
        Ok(theme) => theme,
        Err(error) => {
            eprintln!("hayato theme preview: {error}");
            return EXIT_USAGE;
        }
    };
    let swatch = |colour: hayato_theme::Hex| {
        let c = colour.0;
        format!("\x1b[48;2;{};{};{}m    \x1b[0m", c.r, c.g, c.b)
    };
    say!("{} ({})", theme.name, slug);
    if !theme.author.is_empty() {
        say!("by {}", theme.author);
    }
    if !theme.source.is_empty() {
        say!("{}", theme.source);
    }
    say!();
    say!("roles");
    for (name, colour) in theme.roles().table() {
        say!("  {} {name:<14} {}", swatch(colour), colour.hashed());
    }
    say!();
    say!("the sixteen");
    let c = theme.colors;
    let ansi = [
        ("background", c.background),
        ("regular0", c.regular0),
        ("regular1", c.regular1),
        ("regular2", c.regular2),
        ("regular3", c.regular3),
        ("regular4", c.regular4),
        ("regular5", c.regular5),
        ("regular6", c.regular6),
        ("regular7", c.regular7),
        ("bright0", c.bright0),
        ("bright1", c.bright1),
        ("bright2", c.bright2),
        ("bright3", c.bright3),
        ("bright4", c.bright4),
        ("bright5", c.bright5),
        ("bright6", c.bright6),
        ("bright7", c.bright7),
    ];
    for row in ansi.chunks(8) {
        let cells: Vec<String> = row
            .iter()
            .map(|(_, colour)| format!("{} {}", swatch(*colour), colour.bare()))
            .collect();
        say!("  {}", cells.join("  "));
        let names: Vec<String> = row.iter().map(|(name, _)| format!("{name:<12}")).collect();
        say!("  {}", names.join("  "));
    }
    say!();
    say!("contrast against the background");
    let roles = theme.roles();
    for (name, floor) in [
        ("text", 4.5),
        ("accent", 3.0),
        ("danger", 3.0),
        ("warn", 3.0),
        ("ok", 3.0),
        ("info", 3.0),
    ] {
        let colour = match name {
            "text" => roles.text,
            "accent" => roles.accent,
            "danger" => roles.danger,
            "warn" => roles.warn,
            "ok" => roles.ok,
            _ => roles.info,
        };
        let ratio = hayato_theme::contrast::ratio(colour.0, c.background.0);
        let verdict = if ratio >= floor { "ok" } else { "BELOW FLOOR" };
        say!("  {name:<8} {ratio:>5.1}:1  (floor {floor:.1})  {verdict}");
    }
    EXIT_OK
}

fn next(paths: &Paths, rest: &[&str]) -> i32 {
    let slug = store::active(paths).unwrap_or_else(|| "tokyo-night".to_string());
    let slugs: Vec<&str> = builtin::slugs().collect();
    let at = slugs
        .iter()
        .position(|candidate| *candidate == slug)
        .unwrap_or(0);
    let target = slugs[(at + 1) % slugs.len()];
    let mut args = vec![target];
    args.extend_from_slice(rest);
    set(paths, &args)
}

pub fn apply_theme(
    paths: &Paths,
    slug: &str,
    force: bool,
    headless: bool,
) -> Result<(Theme, usize, usize), String> {
    let mut theme = theme(slug)?;

    // Keep active wallpaper if it belongs to this theme, or record the theme's default.
    let state = paths.state.join("wallpaper");
    let current_wp = std::fs::read_to_string(&state).unwrap_or_default();
    let current_wp = current_wp.trim();
    if let Some(pos) = theme.wallpapers.iter().position(|w| w == current_wp) {
        theme.wallpapers.rotate_left(pos);
    } else if let Some(wp) = theme.wallpapers.first() {
        let _ = std::fs::write(&state, wp);
    }

    // Ensure the procedural wallpaper exists on disk (spec 013) without reading
    // cached PNG bytes into RAM or rendering a discarded thumbnail.
    let wp_cached = wallpaper::cached_path(
        slug,
        hayato_theme::wallpaper::DEFAULT_WIDTH,
        hayato_theme::wallpaper::DEFAULT_HEIGHT,
    )
    .is_ok_and(|p| p.exists());
    if !wp_cached {
        let _ = wallpaper::get_or_generate(
            &theme,
            slug,
            hayato_theme::wallpaper::DEFAULT_WIDTH,
            hayato_theme::wallpaper::DEFAULT_HEIGHT,
        );
    }

    let mut written = 0;
    let mut unchanged = 0;
    let mut edited: Vec<&str> = Vec::new();
    let mut failed = 0;
    for surface in &SURFACES {
        match store::install(paths, surface, &theme, slug, force) {
            Ok(Outcome::Written) => written += 1,
            Ok(Outcome::Unchanged) => unchanged += 1,
            Ok(Outcome::Edited) => {
                edited.push(surface.name);
                let target = paths.target(surface);
                let body =
                    store::render_surface(surface, &theme, slug, &paths.home.to_string_lossy())
                        .unwrap_or_default();
                let current = std::fs::read_to_string(&target).unwrap_or_default();
                eprintln!(
                    "hayato theme: {} was edited since it was generated:\n{}",
                    target.display(),
                    store::diff_summary(&current, &body)
                );
            }
            Err(error) => {
                failed += 1;
                eprintln!("hayato theme: {error}");
            }
        }
    }
    if failed > 0 {
        return Err("one or more surfaces failed to install".to_string());
    }
    if !edited.is_empty() {
        return Err(format!(
            "{} file(s) left alone: {}. Re-run with --force to replace them.",
            edited.len(),
            edited.join(", ")
        ));
    }
    if let Err(error) = store::set_active(paths, slug) {
        return Err(error);
    }
    if !headless {
        reload();
        reload_terminals(&theme);
    }
    Ok((theme, written, unchanged))
}

fn set(paths: &Paths, args: &[&str]) -> i32 {
    let force = args.contains(&"--force");
    let headless = args.contains(&"--headless");
    let Some(slug) = args.iter().find(|arg| !arg.starts_with("--")) else {
        eprintln!("hayato theme set: which theme?");
        return usage();
    };
    let slug = *slug;
    match apply_theme(paths, slug, force, headless) {
        Ok((theme, written, unchanged)) => {
            say!(
                "{slug}\t{}\t{written} written, {unchanged} unchanged",
                theme.name
            );
            EXIT_OK
        }
        Err(error) => {
            if error.contains("file(s) left alone") {
                eprintln!("hayato theme: {error}");
                EXIT_NOTHING
            } else {
                eprintln!("hayato theme set: {error}");
                EXIT_FAILED
            }
        }
    }
}

/// Asks the session to pick the new files up.
///
/// None of this is a daemon: `swaymsg reload` re-reads the configuration (which
/// re-runs the `exec` lines that read a palette), waybar re-reads its stylesheet
/// on SIGUSR2 and `hayato-notify`/`hayato-cassette`/`hayato-filer` reload their
/// palette on SIGUSR1. Optional apps that are not currently running exit 1 from
/// `pkill`, which is normal and stays silent so TUI callers are never garbled.
pub fn reload() {
    if std::env::var("WAYLAND_DISPLAY").is_err() {
        return;
    }
    for (program, args) in [
        ("swaymsg", vec!["reload"]),
        ("pkill", vec!["-USR2", "-x", "waybar"]),
        ("pkill", vec!["-USR1", "-x", "hayato-notify"]),
        ("pkill", vec!["-USR1", "-x", "hayato-cassette"]),
        ("pkill", vec!["-USR1", "-x", "hayato-filer"]),
    ] {
        let _ = std::process::Command::new(program)
            .args(&args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// Broadcasts the theme's colors to all active foot terminal windows via PTY OSC sequences.
pub fn reload_terminals(theme: &Theme) {
    let osc = theme.osc_sequences();
    let ptys = discover_foot_ptys();
    for pty in ptys {
        if let Ok(mut file) = std::fs::OpenOptions::new().write(true).open(&pty) {
            use std::io::Write as _;
            let _ = file.write_all(osc.as_bytes());
            let _ = file.flush();
        }
    }
}

/// Discovers the PTY paths of all currently active foot terminal emulator windows.
fn discover_foot_ptys() -> std::collections::BTreeSet<PathBuf> {
    let mut ptys = std::collections::BTreeSet::new();
    let Ok(proc_dir) = std::fs::read_dir("/proc") else {
        return ptys;
    };

    let mut foot_pids = std::collections::HashSet::new();
    for entry in proc_dir.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        let Ok(pid) = name_str.parse::<u32>() else {
            continue;
        };

        let comm_path = entry.path().join("comm");
        if let Ok(comm) = std::fs::read_to_string(&comm_path) {
            let comm = comm.trim();
            if comm == "foot" || comm == "footclient" || comm == "foot-server" {
                foot_pids.insert(pid);
            }
        }
    }

    if foot_pids.is_empty() {
        return ptys;
    }

    let Ok(proc_dir) = std::fs::read_dir("/proc") else {
        return ptys;
    };

    for entry in proc_dir.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        let Ok(pid) = name_str.parse::<u32>() else {
            continue;
        };

        let stat_path = entry.path().join("stat");
        let is_foot_child = if let Ok(stat) = std::fs::read_to_string(&stat_path) {
            if let Some(idx) = stat.rfind(')') {
                let rest = &stat[idx + 1..];
                let mut parts = rest.split_whitespace();
                let _state = parts.next();
                let ppid = parts.next().and_then(|p| p.parse::<u32>().ok());
                ppid.is_some_and(|p| foot_pids.contains(&p))
            } else {
                false
            }
        } else {
            false
        };

        if is_foot_child || foot_pids.contains(&pid) {
            let fd_dir = entry.path().join("fd");
            if let Ok(fds) = std::fs::read_dir(fd_dir) {
                for fd in fds.flatten() {
                    if let Ok(target) = std::fs::read_link(fd.path()) {
                        let target_str = target.to_string_lossy();
                        if target_str.starts_with("/dev/pts/")
                            && target_str
                                .trim_start_matches("/dev/pts/")
                                .chars()
                                .all(|c| c.is_ascii_digit())
                        {
                            ptys.insert(target);
                        }
                    }
                }
            }
        }
    }

    ptys
}

/// The idempotence witness: render every surface again and compare it with what
/// is installed. A non-empty list is exit 1, because a generated file that does
/// not match its template means either a hand edit or a stale image - and both
/// are worth a line in the system report.
fn diff(paths: &Paths, args: &[&str]) -> i32 {
    let quiet = args.contains(&"--quiet");
    let Some(slug) = store::active(paths) else {
        eprintln!("hayato theme: no theme is active");
        return EXIT_NOTHING;
    };
    let Ok(theme) = theme(&slug) else {
        eprintln!("hayato theme: the active theme `{slug}` is not built in");
        return EXIT_FAILED;
    };
    let mut theme = theme;
    let state = paths.state.join("wallpaper");
    let current_wp = std::fs::read_to_string(&state).unwrap_or_default();
    let current_wp = current_wp.trim();
    if let Some(pos) = theme.wallpapers.iter().position(|w| w == current_wp) {
        theme.wallpapers.rotate_left(pos);
    }
    let home = paths.home.to_string_lossy().to_string();
    let mut differing = Vec::new();
    for surface in &SURFACES {
        let Ok(body) = store::render_surface(surface, &theme, &slug, &home) else {
            differing.push(surface.name);
            continue;
        };
        let installed = std::fs::read_to_string(paths.target(surface)).unwrap_or_default();
        if installed != body {
            differing.push(surface.name);
            if !quiet {
                say!(
                    "differs\t{}\n{}",
                    surface.name,
                    store::diff_summary(&installed, &body)
                );
            }
        }
    }
    if differing.is_empty() {
        if !quiet {
            say!("ok\t{slug}\t{} surfaces", SURFACES.len());
        }
        EXIT_OK
    } else {
        if quiet {
            say!("{}", differing.join(" "));
        }
        EXIT_NOTHING
    }
}

/// Renders every surface into a directory, for the host tool that commits the
/// solarized output (`scripts/make-theme.sh`) and for nothing else: no state, no
/// active theme, no reload.
fn render_into(args: &[&str]) -> i32 {
    let value = |flag: &str| {
        args.iter()
            .position(|arg| *arg == flag)
            .and_then(|at| args.get(at + 1))
            .copied()
    };
    let (Some(to), Some(home)) = (value("--to"), value("--home")) else {
        eprintln!("hayato theme render: --to DIR and --home PATH are required");
        return EXIT_USAGE;
    };
    let slug = value("--theme").unwrap_or("tokyo-night");
    let theme = match theme(slug) {
        Ok(theme) => theme,
        Err(error) => {
            eprintln!("hayato theme render: {error}");
            return EXIT_USAGE;
        }
    };
    for surface in &SURFACES {
        let body = match store::render_surface(surface, &theme, slug, home) {
            Ok(body) => body,
            Err(error) => {
                eprintln!("hayato theme render: {error}");
                return EXIT_FAILED;
            }
        };
        let target = PathBuf::from(to).join(surface.target);
        if let Err(error) = store::write_atomic(&target, &body) {
            eprintln!("hayato theme render: {error}");
            return EXIT_FAILED;
        }
    }
    say!("{slug}\t{}\t{} surfaces", theme.name, SURFACES.len());
    EXIT_OK
}

/// Cycle the wallpaper for `for_slug` (or active theme if None).
///
/// Always clears any custom wallpaper drop-in (`36-custom-wallpaper.conf`) so
/// cycling presets via `Alt+Shift+W`, Settings, or Theme Picker never gets
/// stuck behind a previously selected custom image.
pub fn cycle_wallpaper_for(
    paths: &Paths,
    for_slug: Option<&str>,
) -> Result<(String, &'static str), String> {
    let slug = match for_slug {
        Some(s) => s.to_string(),
        None => store::active(paths).ok_or_else(|| "no theme is active".to_string())?,
    };
    let theme = theme(&slug)?;
    if theme.wallpapers.len() < 2 {
        return Err(format!(
            "{} names one wallpaper, so there is nothing to cycle",
            theme.name
        ));
    }
    let state = paths.state.join("wallpaper");
    let current = std::fs::read_to_string(&state).unwrap_or_default();
    let current = current.trim();
    let at = theme
        .wallpapers
        .iter()
        .position(|name| name == current)
        .unwrap_or(usize::MAX);
    let next = if at == usize::MAX {
        0
    } else {
        (at + 1) % theme.wallpapers.len()
    };
    let mut theme = theme;
    theme.wallpapers.rotate_left(next);
    // Drop any custom wallpaper override so 36-custom-wallpaper.conf does not
    // shadow 35-theme.conf on reload.
    crate::system::appearance::clear_custom_wallpaper_files();
    let surface = SURFACES
        .iter()
        .find(|surface| surface.name == "sway")
        .expect("the wallpaper surface is in the table");
    store::install(paths, surface, &theme, &slug, true)?;
    if let Some(parent) = state.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&state, &theme.wallpapers[0]);
    if std::env::var("WAYLAND_DISPLAY").is_ok() {
        let wp_path = paths
            .home
            .join("Pictures/Wallpapers")
            .join(&theme.wallpapers[0]);
        if wp_path.is_file() {
            let _ = std::process::Command::new("swaymsg")
                .arg(format!("output * bg \"{}\" fill", wp_path.display()))
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }
    reload();
    Ok((theme.wallpapers[0].clone(), surface.name))
}

/// The wallpaper half of `Alt+Shift+W`: the next name in the active theme's
/// list, written through the same surface so it is regenerated and recorded.
pub fn wallpaper_next(paths: &Paths) -> i32 {
    match cycle_wallpaper_for(paths, None) {
        Ok((wp, surf)) => {
            say!("{wp}\t{surf}");
            EXIT_OK
        }
        Err(error) => {
            eprintln!("hayato theme: {error}");
            if error.contains("no theme is active") || error.contains("names one wallpaper") {
                EXIT_NOTHING
            } else {
                EXIT_FAILED
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_slug_parses_into_a_named_theme() {
        let mut count = 0;
        for slug in builtin::slugs() {
            let theme = theme(slug).unwrap_or_else(|error| panic!("{slug}: {error}"));
            assert!(!theme.name.is_empty(), "{slug} has no display name");
            assert!(!theme.wallpapers.is_empty(), "{slug} names no wallpaper");
            count += 1;
        }
        assert_eq!(count, builtin::ALL.len());
    }

    #[test]
    fn solarized_is_the_default_named_theme() {
        assert_eq!(theme("solarized").unwrap().name, "Solarized Dark");
    }

    #[test]
    fn an_unknown_slug_lists_the_builtin_names() {
        let error = theme("no-such-theme").unwrap_err();
        assert!(error.contains("'no-such-theme' is not a theme"), "{error}");
        assert!(error.contains("solarized"), "{error}");
    }
}
