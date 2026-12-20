//! Where a surface is generated, and how it is written without surprises.
//!
//! Three rules, and each has a failure it prevents:
//!
//! - **Atomic**: the new content goes to `<target>.new` in the *same directory*
//!   and is renamed over the target, so an interrupted `theme set` leaves the
//!   old file whole. A rename across filesystems is not atomic, which is why the
//!   temp file is a sibling and not `/tmp`.
//! - **Idempotent**: the last generated body is kept in the state directory; if
//!   the target already holds exactly that, nothing is written and the mtime
//!   does not move. A second `theme set` is a no-op, byte for byte.
//! - **A hand edit is not overwritten in silence**: if the target is not what
//!   the engine last wrote, the difference is shown and the write waits for
//!   `--force`. A target with no generated header at all is never ours, so it
//!   waits too.

use std::fs;
use std::path::{Path, PathBuf};

use crate::theme::Theme;

/// One generated file: the embedded template and where it lands, relative to
/// `$HOME`. The order is the order `theme set` writes them, which is the order a
/// failure is reported in.
pub struct Surface {
    pub name: &'static str,
    pub template: &'static str,
    pub target: &'static str,
}

/// The session's surfaces. A new one is one line here and one template file -
/// and a golden test, because the test renders whatever is in this table.
pub const SURFACES: [Surface; 15] = [
    Surface {
        name: "foot",
        template: include_str!("../templates/foot.ini.tpl"),
        target: ".config/foot/foot.ini",
    },
    Surface {
        name: "waybar",
        template: include_str!("../templates/waybar-style.css.tpl"),
        target: ".config/waybar/style.css",
    },
    Surface {
        name: "mako",
        template: include_str!("../templates/mako-config.tpl"),
        target: ".config/mako/config",
    },
    Surface {
        name: "starship",
        template: include_str!("../templates/starship.toml.tpl"),
        target: ".config/starship.toml",
    },
    Surface {
        name: "btop",
        template: include_str!("../templates/btop.theme.tpl"),
        target: ".config/btop/themes/hayato.theme",
    },
    Surface {
        name: "lazygit",
        template: include_str!("../templates/lazygit.yml.tpl"),
        target: ".config/lazygit/config.yml",
    },
    Surface {
        name: "nvim",
        template: include_str!("../templates/nvim.vim.tpl"),
        target: ".config/nvim/colors/hayato.vim",
    },
    Surface {
        name: "fzf",
        template: include_str!("../templates/fzf.env.tpl"),
        target: ".config/hayato/fzf.env",
    },
    Surface {
        name: "swaylock",
        template: include_str!("../templates/swaylock.tpl"),
        target: ".config/swaylock/config",
    },
    Surface {
        name: "sway",
        template: include_str!("../templates/sway-theme.conf.tpl"),
        target: ".config/sway/config.d/35-theme.conf",
    },
    Surface {
        name: "greeter",
        template: include_str!("../templates/greeter.tpl"),
        target: ".config/hayato/greeter",
    },
    Surface {
        name: "gtk3",
        template: include_str!("../templates/gtk3.css.tpl"),
        target: ".config/gtk-3.0/gtk.css",
    },
    Surface {
        name: "gtk4",
        template: include_str!("../templates/gtk4.css.tpl"),
        target: ".config/gtk-4.0/gtk.css",
    },
    Surface {
        name: "games",
        template: include_str!("../templates/games.css.tpl"),
        target: ".config/hayato/games.css",
    },
    Surface {
        name: "filer",
        template: include_str!("../templates/filer.css.tpl"),
        target: ".config/hayato/filer.css",
    },
];

/// What one surface did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The file already held exactly this - nothing was written.
    Unchanged,
    /// Written (first time, a theme switch, or `--force` over a hand edit).
    Written,
    /// The file is not what the engine last wrote and `--force` was not given.
    Edited,
}

/// The paths the engine owns under one home directory. Tests build them from a
/// temp directory; the CLI builds them from `$HOME` and `$XDG_*`.
pub struct Paths {
    pub home: PathBuf,
    pub state: PathBuf,
}

impl Paths {
    pub fn new(home: impl Into<PathBuf>, state: impl Into<PathBuf>) -> Self {
        Self {
            home: home.into(),
            state: state.into(),
        }
    }

    pub fn from_env() -> Self {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        let state = match std::env::var("XDG_STATE_HOME") {
            Ok(dir) if !dir.is_empty() => PathBuf::from(dir).join("hayato/theme"),
            _ => PathBuf::from(&home).join(".local/state/hayato/theme"),
        };
        Self::new(home, state)
    }

    pub fn target(&self, surface: &Surface) -> PathBuf {
        self.home.join(surface.target)
    }

    /// The last body the engine generated for this surface. Its presence is
    /// what distinguishes "the template moved on" from "a person edited this".
    pub fn record(&self, surface: &Surface) -> PathBuf {
        self.state.join("generated").join(surface.name)
    }

    /// The active theme slug, one line. `theme current` is the only reader.
    pub fn active(&self) -> PathBuf {
        self.state.join("theme")
    }
}

/// Writes `body` to `target` atomically, creating its directory. The temp file
/// is a sibling so the rename cannot cross a filesystem.
///
/// This is the one atomic writer for persisted state and config across the
/// workspace (`AGENTS.md`: every store uses temp + fsync + rename): the temp is
/// flushed with `sync_all` before the rename, and the directory is synced after
/// it, so a power loss leaves either the old file or the new one, never a
/// zero-length file.
pub fn write_atomic(target: &Path, body: &str) -> Result<(), String> {
    write_atomic_bytes(target, body.as_bytes())
}

/// [`write_atomic`] for a body that is not text.
pub fn write_atomic_bytes(target: &Path, body: &[u8]) -> Result<(), String> {
    write_atomic_bytes_mode(target, body, None)
}

/// [`write_atomic`] with explicit Unix file permissions applied at creation
/// time (`OpenOptionsExt::mode`) so secrets never have a `0644 -> 0600` TOCTOU
/// window on disk.
pub fn write_atomic_mode(target: &Path, body: &str, mode: u32) -> Result<(), String> {
    write_atomic_bytes_mode(target, body.as_bytes(), Some(mode))
}

/// [`write_atomic_bytes`] with explicit Unix file permissions applied at
/// creation time.
pub fn write_atomic_bytes_mode(
    target: &Path,
    body: &[u8],
    mode: Option<u32>,
) -> Result<(), String> {
    use std::io::Write;

    let parent = match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => return Err(format!("{} has no directory", target.display())),
    };
    fs::create_dir_all(parent)
        .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    let temp = sibling(target, "new");
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if let Some(m) = mode {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(m);
    }
    let written = opts.open(&temp).and_then(|mut file| {
        #[cfg(unix)]
        if let Some(m) = mode {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(m))?;
        }
        file.write_all(body)?;
        file.sync_all()
    });
    if let Err(error) = written {
        if temp.is_file() {
            let _ = fs::remove_file(&temp);
        }
        return Err(format!("cannot write {}: {error}", temp.display()));
    }
    fs::rename(&temp, target).map_err(|error| {
        let _ = fs::remove_file(&temp);
        format!("cannot replace {}: {error}", target.display())
    })?;
    // The rename is durable only once the directory entry is on disk. A
    // filesystem that cannot sync a directory (some FUSE mounts) still has the
    // new file, so this is best effort.
    if let Ok(dir) = fs::File::open(parent) {
        let _ = dir.sync_all();
    }
    Ok(())
}

/// Moves a store that exists but cannot be parsed to `<name>.bad`, so the
/// caller can fall back to defaults without the next save overwriting the only
/// copy of the person's choices. Returns where the file went, or `None` when
/// there was nothing to move (or the move failed, in which case the caller must
/// not overwrite either; see [`may_overwrite`]).
pub fn keep_unparseable(target: &Path) -> Option<PathBuf> {
    if !target.is_file() {
        return None;
    }
    let bad = sibling(target, "bad");
    fs::rename(target, &bad).ok().map(|()| bad)
}

/// Whether a save may replace `target`: true when it is absent or holds a body
/// `parses` accepts. A store whose loader fell back to defaults because the file
/// was unreadable calls [`keep_unparseable`] first; this is the guard for the
/// writers that did not load through such a loader.
pub fn may_overwrite(target: &Path, parses: impl Fn(&str) -> bool) -> bool {
    match fs::read_to_string(target) {
        Ok(text) => text.trim().is_empty() || parses(&text),
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

fn sibling(target: &Path, extension: &str) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(extension);
    target.with_file_name(name)
}

/// Generates one surface from the embedded template.
/// The wallpaper the sway surface should name.
///
/// The theme lists three; on an installed machine the first is normally there.
/// When the directory exists but that picture does not (an image upgrade that
/// renamed the files, or a half-copied home), naming a missing file is not a
/// cosmetic problem: `output * bg` fails, and sway refuses the whole config on
/// the next login. So the renderer walks the theme's list, then the brand
/// wallpaper, and if none is present it leaves the line out entirely and sway
/// keeps whatever background it had.
fn wallpaper_for(theme: &Theme, home: &str) -> WallpaperChoice {
    let dir = Path::new(home).join("Pictures/Wallpapers");
    if !dir.is_dir() {
        // No home tree at all (a fixture, a build host): the target is not this
        // machine, so the theme's own choice is the answer.
        return WallpaperChoice::Keep;
    }
    let chosen = theme.wallpapers.first().cloned().unwrap_or_default();
    if dir.join(&chosen).exists() {
        return WallpaperChoice::Keep;
    }
    for name in theme
        .wallpapers
        .iter()
        .skip(1)
        .chain(["hayato.png".to_string()].iter())
    {
        if dir.join(name).exists() {
            return WallpaperChoice::Use(name.clone());
        }
    }
    WallpaperChoice::Omit
}

enum WallpaperChoice {
    Keep,
    Use(String),
    Omit,
}

pub fn render_surface(
    surface: &Surface,
    theme: &Theme,
    slug: &str,
    home: &str,
) -> Result<String, String> {
    let body = crate::render::render(
        surface.template,
        &crate::render::Context { theme, slug, home },
    )
    .map_err(|error| format!("{}: {error}", surface.name))?;
    if surface.name != "sway" {
        return Ok(body);
    }
    let chosen = theme.wallpapers.first().cloned().unwrap_or_default();
    Ok(match wallpaper_for(theme, home) {
        WallpaperChoice::Keep => body,
        WallpaperChoice::Use(name) => body.replace(
            &format!("/Pictures/Wallpapers/{chosen} "),
            &format!("/Pictures/Wallpapers/{name} "),
        ),
        WallpaperChoice::Omit => {
            body.lines()
                .map(|line| {
                    if line.starts_with("output * bg ") {
                        format!("# {line} (the theme's wallpapers are not installed)")
                    } else {
                        line.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
                + "\n"
        }
    })
}

/// Writes one surface, honouring the three rules above.
pub fn install(
    paths: &Paths,
    surface: &Surface,
    theme: &Theme,
    slug: &str,
    force: bool,
) -> Result<Outcome, String> {
    let body = render_surface(surface, theme, slug, &paths.home.to_string_lossy())?;
    let target = paths.target(surface);
    let record = paths.record(surface);

    let current = fs::read_to_string(&target).ok();
    let generated = fs::read_to_string(&record).ok();

    let write = match &current {
        None => true,
        Some(text) if *text == body => {
            // Nothing to write - but a card that predates the record still has
            // to leave one, or the next run mistakes it for a hand edit.
            if generated.as_deref() != Some(text.as_str()) {
                write_record(&record, &body)?;
            }
            return Ok(Outcome::Unchanged);
        }
        Some(text) => match &generated {
            // Exactly what we wrote last time, so the template moved on (an
            // image upgrade): regenerate.
            Some(last) if last == text => true,
            // Ours, and changed since: a person edited it.
            Some(_) => force,
            // No record at all: ours only if it carries the header.
            None => force || is_ours(text),
        },
    };
    if !write {
        return Ok(Outcome::Edited);
    }
    write_atomic(&target, &body)?;
    write_record(&record, &body)?;
    Ok(Outcome::Written)
}

fn write_record(record: &Path, body: &str) -> Result<(), String> {
    if let Some(parent) = record.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    fs::write(record, body).map_err(|error| format!("cannot record {}: {error}", record.display()))
}

/// A file this engine generated carries the header; anything else is somebody
/// else's file and is not overwritten without `--force`.
fn is_ours(text: &str) -> bool {
    text.lines()
        .take(2)
        .any(|line| line.contains("Hayato theme:"))
}

/// A short, readable account of how two bodies differ: the first differing
/// lines and the count, because a 190-line stylesheet must not be printed to
/// answer "did anything change".
pub fn diff_summary(old: &str, new: &str) -> String {
    let old: Vec<&str> = old.lines().collect();
    let new: Vec<&str> = new.lines().collect();
    let mut out = String::new();
    let mut differing = 0;
    for index in 0..old.len().max(new.len()) {
        let before = old.get(index).copied().unwrap_or("");
        let after = new.get(index).copied().unwrap_or("");
        if before != after {
            differing += 1;
            if differing <= 6 {
                out.push_str(&format!(
                    "  line {}: -{before}\n            +{after}\n",
                    index + 1
                ));
            }
        }
    }
    if differing > 6 {
        out.push_str(&format!("  ... and {} more lines\n", differing - 6));
    }
    out
}

/// The active theme: one line, written atomically like everything else.
pub fn set_active(paths: &Paths, slug: &str) -> Result<(), String> {
    write_atomic(&paths.active(), &format!("{slug}\n"))
}

pub fn active(paths: &Paths) -> Option<String> {
    let text = fs::read_to_string(paths.active()).ok()?;
    let slug = text.lines().next()?.trim().to_string();
    if slug.is_empty() { None } else { Some(slug) }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);

    impl Temp {
        fn new(tag: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "hayato-theme-test-{tag}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn paths(&self) -> Paths {
            Paths::new(self.0.join("home"), self.0.join("state"))
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn solarized() -> Theme {
        Theme::parse(crate::builtin::SOLARIZED).unwrap()
    }

    fn surface(name: &str) -> &'static Surface {
        SURFACES.iter().find(|s| s.name == name).unwrap()
    }

    #[test]
    fn the_first_write_lands_and_the_second_is_unchanged() {
        let temp = Temp::new("idempotent");
        let paths = temp.paths();
        let foot = surface("foot");
        assert_eq!(
            install(&paths, foot, &solarized(), "solarized", false).unwrap(),
            Outcome::Written
        );
        let target = paths.target(foot);
        let first = fs::read_to_string(&target).unwrap();
        let mtime = fs::metadata(&target).unwrap().modified().unwrap();
        assert_eq!(
            install(&paths, foot, &solarized(), "solarized", false).unwrap(),
            Outcome::Unchanged
        );
        assert_eq!(fs::read_to_string(&target).unwrap(), first);
        assert_eq!(
            fs::metadata(&target).unwrap().modified().unwrap(),
            mtime,
            "an unchanged surface must not be rewritten (a running foot watches the file)"
        );
    }

    #[test]
    fn a_theme_change_moves_the_colours_and_the_header() {
        let temp = Temp::new("switch");
        let paths = temp.paths();
        let mako = surface("mako");
        install(&paths, mako, &solarized(), "solarized", false).unwrap();
        let solarized = fs::read_to_string(paths.target(mako)).unwrap();
        let mocha = Theme::parse(crate::builtin::CATPPUCCIN).unwrap();
        install(&paths, mako, &mocha, "catppuccin", false).unwrap();
        let switched = fs::read_to_string(paths.target(mako)).unwrap();
        assert_ne!(solarized, switched);
        assert!(
            switched.contains("#1e1e2e"),
            "the new background is written"
        );
        assert!(
            switched.contains("Catppuccin Mocha (catppuccin)"),
            "the header names it"
        );
    }

    #[test]
    fn a_hand_edit_is_refused_until_force_and_then_replaced() {
        let temp = Temp::new("edited");
        let paths = temp.paths();
        let mako = surface("mako");
        install(&paths, mako, &solarized(), "solarized", false).unwrap();
        let target = paths.target(mako);
        let mut text = fs::read_to_string(&target).unwrap();
        text.push_str("\n# mine\n");
        fs::write(&target, &text).unwrap();

        assert_eq!(
            install(&paths, mako, &solarized(), "solarized", false).unwrap(),
            Outcome::Edited
        );
        assert!(
            fs::read_to_string(&target).unwrap().contains("# mine"),
            "left alone"
        );

        assert_eq!(
            install(&paths, mako, &solarized(), "solarized", true).unwrap(),
            Outcome::Written
        );
        assert!(!fs::read_to_string(&target).unwrap().contains("# mine"));
    }

    #[test]
    fn a_file_the_engine_never_generated_is_not_overwritten_in_silence() {
        let temp = Temp::new("foreign");
        let paths = temp.paths();
        let foot = surface("foot");
        let target = paths.target(foot);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, "[colors-dark]\nforeground=112233\n").unwrap();
        assert_eq!(
            install(&paths, foot, &solarized(), "solarized", false).unwrap(),
            Outcome::Edited
        );
        assert!(fs::read_to_string(&target).unwrap().contains("112233"));
    }

    #[test]
    fn a_failed_write_leaves_the_old_file_whole_and_no_temp_behind() {
        let temp = Temp::new("atomic");
        let paths = temp.paths();
        let foot = surface("foot");
        install(&paths, foot, &solarized(), "solarized", false).unwrap();
        let target = paths.target(foot);
        let before = fs::read_to_string(&target).unwrap();

        // A directory in place of the temp file is the cheapest way to make the
        // write fail halfway: `write` to it cannot succeed.
        let temp_path = sibling(&target, "new");
        fs::create_dir_all(&temp_path).unwrap();
        let error = write_atomic(&target, "new body").unwrap_err();
        assert!(
            error.contains("can not") || error.contains("cannot"),
            "{error}"
        );
        assert_eq!(
            fs::read_to_string(&target).unwrap(),
            before,
            "the old file survived"
        );
        fs::remove_dir_all(&temp_path).unwrap();
        assert!(!sibling(&target, "new").exists());
    }

    #[test]
    fn write_atomic_replaces_the_file_and_leaves_no_temp() {
        let temp = Temp::new("atomic-bytes");
        let target = temp.paths().home.join("deep/dir/state.json");
        write_atomic(&target, "{\"a\":1}").unwrap();
        write_atomic_bytes(&target, b"{\"a\":2}").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "{\"a\":2}");
        assert!(!sibling(&target, "new").exists());
    }

    #[test]
    fn write_atomic_refuses_a_bare_relative_name() {
        assert!(write_atomic(Path::new("state.json"), "x").is_err());
    }

    #[test]
    fn an_unparseable_store_is_kept_beside_and_not_overwritten() {
        let temp = Temp::new("unparseable");
        let target = temp.paths().home.join("pad.json");
        assert_eq!(keep_unparseable(&target), None, "nothing to keep");
        assert!(may_overwrite(&target, |_| false), "absent may be written");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, "{ typo").unwrap();
        assert!(!may_overwrite(&target, |text| text.starts_with("{\"")));
        let bad = keep_unparseable(&target).unwrap();
        assert_eq!(fs::read_to_string(&bad).unwrap(), "{ typo");
        assert!(!target.exists());
        assert!(may_overwrite(&target, |_| false));
    }

    #[test]
    fn the_active_theme_is_one_line_that_round_trips() {
        let temp = Temp::new("active");
        let paths = temp.paths();
        assert_eq!(active(&paths), None);
        set_active(&paths, "gruvbox").unwrap();
        assert_eq!(active(&paths).as_deref(), Some("gruvbox"));
        assert_eq!(fs::read_to_string(paths.active()).unwrap(), "gruvbox\n");
    }

    #[test]
    fn a_diff_summary_shows_the_change_and_counts_the_rest() {
        let summary = diff_summary("a\nb\nc\n", "a\nB\nc\n");
        assert!(summary.contains("line 2"), "{summary}");
        let long_old: String = (0..20).map(|i| format!("{i}\n")).collect();
        let long_new: String = (0..20)
            .map(|i| {
                if i < 10 {
                    format!("{i}\n")
                } else {
                    format!("changed {i}\n")
                }
            })
            .collect();
        let summary = diff_summary(&long_old, &long_new);
        assert!(summary.contains("4 more"), "{summary}");
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_mode_enforces_mode_on_create_and_overwrite() {
        use std::os::unix::fs::PermissionsExt;

        let temp = Temp::new("atomic-mode");
        let target = temp.paths().home.join("secret.json");
        write_atomic_bytes_mode(&target, b"first", Some(0o600)).unwrap();
        let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(fs::read(&target).unwrap(), b"first");

        // Overwrite an existing world-readable file and verify permissions tighten to 0600.
        fs::set_permissions(&target, fs::Permissions::from_mode(0o644)).unwrap();
        write_atomic_mode(&target, "second", 0o600).unwrap();
        let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(fs::read_to_string(&target).unwrap(), "second");
    }
}
