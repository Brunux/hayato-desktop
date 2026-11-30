//! The library: what is on disk, and the small state the library remembers.
//!
//! Two kinds of game live here. A **retro** game is a ROM file found under one
//! of the scan roots; its id is a hash of the path and its platform table row
//! names the core. A **web** game is a directory with a `game.toml` and an
//! `index.html`; its id is the manifest's slug. The public JSON the library
//! page sees carries no filesystem paths at all - the page asks for an id, and
//! the process that can actually launch something resolves it again.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::paths;
use crate::platform;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GameKind {
    Retro,
    Web,
}

/// One game as the library holds it. `rom` and `root` never leave this process.
#[derive(Clone, Debug)]
pub struct Game {
    pub id: String,
    pub kind: GameKind,
    pub title: String,
    pub platform: String,
    pub platform_title: String,
    pub core: Option<String>,
    pub rom: Option<PathBuf>,
    pub root: Option<PathBuf>,
    pub entry: Option<String>,
    pub art: Option<String>,
    pub description: Option<String>,
    pub author: Option<String>,
    pub save: bool,
    pub favorite: bool,
    pub last: i64,
    /// Bytes on disk for a ROM; 0 for a web game (a folder, not a file).
    pub size: u64,
}

/// Create the folder for every platform, `bios/`, and a README that explains
/// them, so a new person only has to drop files in. Idempotent: existing
/// folders are left alone and the README is written only when the table
/// changed it.
///
/// The first scan root is the one prepared; a second root (`HAYATO_GAMES_ROM_DIRS`)
/// is somewhere the person already organised.
pub fn ensure_layout(options: &ScanOptions) -> io::Result<()> {
    let Some(root) = options.roots.first() else {
        return Ok(());
    };
    fs::create_dir_all(root)?;
    for platform in platform::PLATFORMS {
        let folder = platform
            .folders
            .map(|folders| folders[0])
            .unwrap_or(platform.id);
        fs::create_dir_all(root.join(folder))?;
    }
    fs::create_dir_all(root.join("bios"))?;
    let readme = root.join("HAYATO-GAMES.txt");
    let text = layout_readme();
    if fs::read_to_string(&readme).ok().as_deref() != Some(text.as_str()) {
        fs::write(&readme, text)?;
    }
    Ok(())
}

/// The README in the scan root, generated from the platform table so it cannot
/// disagree with the scan.
fn layout_readme() -> String {
    let mut text = String::from(
        "Hayato Games\n\
         ============\n\n\
         Drop a ROM in the folder for its platform; the file extension picks the\n\
         core. A zipped game goes in that folder too and plays the first ROM\n\
         inside it, so keep one game per zip. Arcade romsets stay zipped and\n\
         keep the set's own name (mslug.zip, sf2.zip). Firmware goes in bios/.\n\n",
    );
    for row in platform::PLATFORMS {
        let folder = row.folders.map(|folders| folders[0]).unwrap_or(row.id);
        let extensions = if row.archive {
            format!("{}, zip", row.extensions.join(", "))
        } else {
            row.extensions.join(", ")
        };
        text.push_str(&format!(
            "  {folder:<9} {:<30} {extensions:<22} {}\n",
            row.title, row.core
        ));
    }
    text.push_str("\nFirmware, with the exact name the core expects:\n");
    for row in platform::PLATFORMS.iter().filter(|row| row.bios.is_some()) {
        if let Some(bios) = row.bios {
            text.push_str(&format!("  {:<30} {bios}\n", row.title));
        }
    }
    text.push_str("\nHayato ships no ROMs or BIOS. Only use dumps you are allowed to use.\n");
    text
}

/// What one scan needs. Every directory is passed in so the tests can build a
/// small tree in a temp dir instead of touching the real home.
#[derive(Clone, Debug)]
pub struct ScanOptions {
    pub roots: Vec<PathBuf>,
    pub system_dir: PathBuf,
    pub data_dir: PathBuf,
    pub state_dir: PathBuf,
    pub libretro_dir: PathBuf,
}

impl ScanOptions {
    pub fn from_env() -> Self {
        Self {
            roots: paths::rom_roots(),
            system_dir: paths::system_games(),
            data_dir: paths::data_dir(),
            state_dir: paths::state_dir(),
            libretro_dir: paths::libretro_dir(),
        }
    }

    pub fn state_path(&self) -> PathBuf {
        self.state_dir.join("state.json")
    }
}

/// What the library remembers between runs. It is state, not configuration:
/// deleting it only loses the Recent list and the favourites.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub favorites: BTreeSet<String>,
    /// Id -> Unix seconds of the last launch.
    #[serde(default)]
    pub last: BTreeMap<String, i64>,
    /// The last rail filter and grid position, restored on return from a game.
    #[serde(default)]
    pub filter: String,
    #[serde(default)]
    pub index: usize,
    /// The game itself, so a re-sort or a new favourite keeps the cursor on it.
    #[serde(default)]
    pub selected: String,
    /// The library's own options (`o`), persisted with the rest.
    #[serde(default)]
    pub options: Options,
}

/// How the shelf is ordered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    #[default]
    Title,
    Recent,
    Platform,
}

impl Sort {
    /// The order a person gets by pressing the option again.
    pub fn next(self, step: isize) -> Self {
        let order = [Sort::Title, Sort::Recent, Sort::Platform];
        let at = order.iter().position(|sort| *sort == self).unwrap_or(0) as isize;
        order[(at + step).rem_euclid(order.len() as isize) as usize]
    }

    pub fn apply(self, games: &mut [Game]) {
        match self {
            Sort::Title => games.sort_by_key(|game| game.title.to_lowercase()),
            Sort::Recent => games.sort_by(|a, b| {
                b.last
                    .cmp(&a.last)
                    .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            }),
            Sort::Platform => games.sort_by(|a, b| {
                a.platform_title
                    .cmp(&b.platform_title)
                    .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            }),
        }
    }
}

/// The shape of the shelf: rich cards or the dense list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    #[default]
    Shelf,
    List,
}

impl Layout {
    pub fn next(self) -> Self {
        match self {
            Layout::Shelf => Layout::List,
            Layout::List => Layout::Shelf,
        }
    }
}

/// The four options the library keeps. Deliberately short: everything else is
/// a key, not a setting.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub sort: Sort,
    pub layout: Layout,
    /// The generated cartridge art in the shelf and the hero.
    pub covers: bool,
    /// Hide a retro game whose core is not installed.
    pub hide_missing: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            sort: Sort::Title,
            layout: Layout::Shelf,
            covers: true,
            hide_missing: false,
        }
    }
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// Reads the library state. A file that does not parse is moved to
/// `<name>.bad` so the next save (a favourite, a play) cannot erase it.
pub fn load_state(path: &Path) -> State {
    let Ok(text) = fs::read_to_string(path) else {
        return State::default();
    };
    match serde_json::from_str(&text) {
        Ok(state) => state,
        Err(_) => {
            if !text.trim().is_empty() {
                let mut bad = path.as_os_str().to_os_string();
                bad.push(".bad");
                let _ = fs::rename(path, PathBuf::from(bad));
            }
            State::default()
        }
    }
}

/// Temp + fsync + rename (the workspace's store contract; this crate has no
/// dependency on `hayato_theme::store`).
pub fn save_state(path: &Path, state: &State) -> io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("json.tmp");
    let body = serde_json::to_vec_pretty(state)?;
    let mut file = fs::File::create(&temporary)?;
    file.write_all(&body)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, path)?;
    if let Some(parent) = path.parent()
        && let Ok(dir) = fs::File::open(parent)
    {
        let _ = dir.sync_all();
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct Library {
    pub roots: Vec<PathBuf>,
    pub games: Vec<Game>,
    pub retroarch: bool,
    pub libretro_dir: PathBuf,
}

impl Library {
    pub fn find(&self, id: &str) -> Option<&Game> {
        self.games.iter().find(|game| game.id == id)
    }

    pub fn mark_played(&mut self, id: &str, at: i64) {
        if let Some(game) = self.games.iter_mut().find(|game| game.id == id) {
            game.last = at;
        }
    }

    pub fn set_favorite(&mut self, id: &str, on: bool) {
        if let Some(game) = self.games.iter_mut().find(|game| game.id == id) {
            game.favorite = on;
        }
    }

    pub fn core_present(&self, core: &str) -> bool {
        self.libretro_dir
            .join(format!("{core}_libretro.so"))
            .is_file()
    }

    /// The JSON the library page reads. No path, no command line, no core
    /// filename: an id, what to draw, and whether the machine can run it.
    pub fn public(&self) -> PublicLibrary {
        let mut platforms = Vec::new();
        platforms.push(PublicPlatform {
            id: "all".into(),
            title: "All games".into(),
            count: self.games.len(),
        });
        let recent = self.games.iter().filter(|game| game.last > 0).count();
        platforms.push(PublicPlatform {
            id: "recent".into(),
            title: "Recent".into(),
            count: recent,
        });
        platforms.push(PublicPlatform {
            id: "favorites".into(),
            title: "Favourites".into(),
            count: self.games.iter().filter(|game| game.favorite).count(),
        });
        for platform in platform::PLATFORMS {
            let count = self
                .games
                .iter()
                .filter(|game| game.platform == platform.id)
                .count();
            if count > 0 {
                platforms.push(PublicPlatform {
                    id: platform.id.into(),
                    title: platform.title.into(),
                    count,
                });
            }
        }
        let web = self
            .games
            .iter()
            .filter(|game| game.kind == GameKind::Web)
            .count();
        if web > 0 {
            platforms.push(PublicPlatform {
                id: "web".into(),
                title: "Hayato games".into(),
                count: web,
            });
        }

        PublicLibrary {
            version: 1,
            roots: self
                .roots
                .iter()
                .map(|root| root.display().to_string())
                .collect(),
            retroarch: self.retroarch,
            platforms,
            games: self
                .games
                .iter()
                .map(|game| PublicGame {
                    id: game.id.clone(),
                    kind: game.kind,
                    title: game.title.clone(),
                    platform: game.platform.clone(),
                    platform_title: game.platform_title.clone(),
                    core: game.core.clone(),
                    core_present: game.kind == GameKind::Web
                        || game
                            .core
                            .as_deref()
                            .map(|core| self.core_present(core))
                            .unwrap_or(false),
                    art: game.art.as_ref().and_then(|art| {
                        game.id.strip_prefix("web:").map(|host| {
                            format!("hayato-game://{host}/{}", art.trim_start_matches('/'))
                        })
                    }),
                    save: game.save,
                    favorite: game.favorite,
                    last: game.last,
                    description: game.description.clone(),
                    author: game.author.clone(),
                })
                .collect(),
        }
    }
}

#[derive(Serialize)]
pub struct PublicLibrary {
    pub version: u32,
    pub roots: Vec<String>,
    pub retroarch: bool,
    pub platforms: Vec<PublicPlatform>,
    pub games: Vec<PublicGame>,
}

#[derive(Serialize)]
pub struct PublicPlatform {
    pub id: String,
    pub title: String,
    pub count: usize,
}

#[derive(Serialize)]
pub struct PublicGame {
    pub id: String,
    pub kind: GameKind,
    pub title: String,
    pub platform: String,
    pub platform_title: String,
    pub core: Option<String>,
    pub core_present: bool,
    pub art: Option<String>,
    pub save: bool,
    pub favorite: bool,
    pub last: i64,
    pub description: Option<String>,
    pub author: Option<String>,
}

/// The floor for a zipped game: not zero (an empty file is not a game) and not
/// the platform's ROM floor, because compression is what makes a 40 KB NES ROM
/// a 12 KB file.
const ARCHIVE_MIN_BYTES: u64 = 256;

pub fn scan(options: &ScanOptions, state: &State) -> Library {
    let mut games = Vec::new();
    let mut seen = BTreeSet::new();
    let mut visited = BTreeSet::new();
    for root in &options.roots {
        walk_roms(root, options, state, &mut games, &mut seen, &mut visited);
    }
    scan_web(&options.system_dir.join("web"), state, &mut games);
    scan_web(&options.data_dir.join("web"), state, &mut games);
    games.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    Library {
        roots: options.roots.clone(),
        games,
        retroarch: which("retroarch"),
        libretro_dir: options.libretro_dir.clone(),
    }
}

fn walk_roms(
    dir: &Path,
    options: &ScanOptions,
    state: &State,
    games: &mut Vec<Game>,
    seen: &mut BTreeSet<PathBuf>,
    visited: &mut BTreeSet<PathBuf>,
) {
    // A symlink to a parent would otherwise recurse forever; the canonical
    // directory is the identity, not the path that reached it.
    let canonical_dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    if !visited.insert(canonical_dir) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            if matches!(
                name.as_str(),
                "art" | "bios" | "covers" | "saves" | "states" | "system" | "web"
            ) {
                continue;
            }
            walk_roms(&path, options, state, games, seen, visited);
            continue;
        }
        // `detect`, not `by_extension`: a `.zip` is a Neo Geo romset only
        // inside `neogeo/`, `mvs/`, `aes/` or `fbneo/`.
        let Some(platform) = platform::detect(&path) else {
            continue;
        };
        // `.md` is a Mega Drive extension and a Markdown one; a README is not a
        // ROM. The same floor keeps a `.cue` descriptor (which is allowed to be
        // tiny) on a platform whose floor is zero. An archive is compressed and
        // can never be a README, so it only has to be a real file: a small
        // homebrew ROM zipped would otherwise fall under a console's floor.
        let size = path.metadata().map(|metadata| metadata.len()).unwrap_or(0);
        let floor = if platform.archive {
            ARCHIVE_MIN_BYTES
        } else {
            platform.min_bytes
        };
        if size < floor {
            continue;
        }
        let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
        if !seen.insert(canonical.clone()) {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let id = retro_id(platform.id, &canonical);
        games.push(Game {
            title: platform::pretty_title(stem),
            id: id.clone(),
            kind: GameKind::Retro,
            platform: platform.id.into(),
            platform_title: platform.title.into(),
            core: Some(platform.core.into()),
            save: has_save(options, platform.core, stem),
            favorite: state.favorites.contains(&id),
            last: state.last.get(&id).copied().unwrap_or(0),
            size,
            rom: Some(canonical),
            root: None,
            entry: None,
            art: None,
            description: None,
            author: None,
        });
    }
}

/// A save is a file the emulator wrote next to the content's name: `.srm` for
/// battery-backed RAM, `.state*` for a save state. Both are looked for in the
/// flat and per-core layouts RetroArch uses.
fn has_save(options: &ScanOptions, core: &str, stem: &str) -> bool {
    for directory in [
        options.data_dir.join("saves").join(core),
        options.data_dir.join("saves"),
        options.state_dir.join("states").join(core),
        options.state_dir.join("states"),
    ] {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(stem) && (name.ends_with(".srm") || name.contains(".state")) {
                return true;
            }
        }
    }
    false
}

#[derive(Deserialize)]
struct WebManifest {
    id: String,
    title: String,
    entry: String,
    #[serde(default)]
    art: Option<String>,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

fn scan_web(dir: &Path, state: &State, games: &mut Vec<Game>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let root = entry.path();
        if !root.is_dir() {
            continue;
        }
        let Ok(text) = fs::read_to_string(root.join("game.toml")) else {
            continue;
        };
        let Ok(manifest) = toml::from_str::<WebManifest>(&text) else {
            continue;
        };
        let Some(slug) = valid_slug(&manifest.id) else {
            continue;
        };
        let Some(entry) = safe_relative(&manifest.entry) else {
            continue;
        };
        if !root.join(&entry).is_file() {
            continue;
        }
        let art = manifest
            .art
            .as_deref()
            .and_then(safe_relative)
            .filter(|art| root.join(art).is_file());
        let root = root.canonicalize().unwrap_or(root);
        let id = format!("web:{slug}");
        games.retain(|game| game.id != id);
        games.push(Game {
            id: id.clone(),
            kind: GameKind::Web,
            title: manifest.title,
            platform: "web".into(),
            platform_title: "Hayato".into(),
            core: None,
            rom: None,
            root: Some(root),
            entry: Some(entry),
            art,
            description: manifest.description,
            author: manifest.author,
            save: false,
            favorite: state.favorites.contains(&id),
            last: state.last.get(&id).copied().unwrap_or(0),
            size: 0,
        });
    }
}

/// A manifest id is a slug because it becomes the custom-scheme host
/// (`hayato-game://<id>/…`), and a host cannot hold a slash or a dot.
fn valid_slug(id: &str) -> Option<String> {
    let id = id.trim();
    if id.is_empty() || id.len() > 64 {
        return None;
    }
    id.chars()
        .all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
        })
        .then(|| id.to_string())
}

/// A path from a manifest must stay inside the game directory. `Path::join`
/// alone would happily accept `../../.config`, so the components are checked
/// before anything is joined.
pub fn safe_relative(path: &str) -> Option<String> {
    let path = path.trim();
    if path.is_empty() || path.starts_with('/') || path.contains('\0') || path.contains('\\') {
        return None;
    }
    let parsed = Path::new(path);
    if parsed
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
    {
        Some(path.to_string())
    } else {
        None
    }
}

pub fn retro_id(platform: &str, path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    format!(
        "retro:{platform}:{:016x}",
        fnv1a64(path.as_os_str().as_bytes())
    )
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn which(program: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;

    if program.contains('/') {
        return is_executable(Path::new(program));
    }
    std::env::var_os("PATH")
        .map(|path| {
            std::env::split_paths(&path).any(|directory| {
                let candidate = directory.join(program);
                candidate.is_file()
                    && candidate
                        .metadata()
                        .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
                        .unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.is_file()
        && path
            .metadata()
            .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn options(root: &Path) -> ScanOptions {
        let libretro = root.join("libretro");
        fs::create_dir_all(&libretro).unwrap();
        fs::write(libretro.join("snes9x_libretro.so"), b"").unwrap();
        ScanOptions {
            roots: vec![root.join("roms")],
            system_dir: root.join("system"),
            data_dir: root.join("data"),
            state_dir: root.join("state"),
            libretro_dir: libretro,
        }
    }

    #[test]
    fn a_zip_in_its_platform_folder_is_a_game() {
        let temp = tempfile::tempdir().unwrap();
        let options = options(temp.path());
        for folder in ["nes", "psx", "neogeo"] {
            fs::create_dir_all(options.roots[0].join(folder)).unwrap();
        }
        // The scan never opens an archive: the folder is the platform, so the
        // bytes are never read. 2 KB stands in for a compressed ROM, and it is
        // below the 16 KB NES floor on purpose: an archive only has to be a
        // real file.
        fs::write(
            options.roots[0].join("nes/Mega Man 2 (USA).zip"),
            vec![0u8; 2048],
        )
        .unwrap();
        // Anywhere else a zip claims nothing.
        fs::write(options.roots[0].join("downloads.zip"), vec![0u8; 2048]).unwrap();
        // A disc platform: the cue inside cannot find the bins beside it.
        fs::write(
            options.roots[0].join("psx/Final Fantasy VII.zip"),
            vec![0u8; 2048],
        )
        .unwrap();
        // An arcade romset keeps its own 64 KB floor: a stub is not a set.
        fs::write(options.roots[0].join("neogeo/stub.zip"), vec![0u8; 2048]).unwrap();
        // Not a file at all.
        fs::write(options.roots[0].join("nes/empty.zip"), Vec::new()).unwrap();

        let library = scan(&options, &State::default());
        assert_eq!(library.games.len(), 1, "{:#?}", library.games);
        let game = &library.games[0];
        assert_eq!(game.title, "Mega Man 2");
        assert_eq!(game.platform, "nes");
        assert_eq!(game.platform_title, "Nintendo Entertainment System");
        assert_eq!(game.core.as_deref(), Some("nestopia"));
        assert_eq!(game.size, 2048);
        assert!(
            game.rom
                .as_deref()
                .is_some_and(|rom| rom.ends_with("nes/Mega Man 2 (USA).zip")),
            "{:?}",
            game.rom
        );
    }

    #[test]
    fn a_state_file_without_options_still_loads() {
        // The state written before `o` existed: every new field defaults, so an
        // upgrade does not lose the favourites or the recents.
        let state: State = serde_json::from_str(
            r#"{"favorites":["web:snake"],"last":{},"filter":"all","index":0}"#,
        )
        .unwrap();
        assert_eq!(state.options, Options::default());
        assert_eq!(state.options.sort, Sort::Title);
        assert_eq!(state.options.layout, Layout::Shelf);
        assert!(state.options.covers);
        assert!(!state.options.hide_missing);
        assert_eq!(state.selected, "");
    }

    #[test]
    fn options_round_trip_through_the_state_file() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("state.json");
        let mut state = State::default();
        state.options.sort = Sort::Recent;
        state.options.layout = Layout::List;
        state.options.covers = false;
        state.options.hide_missing = true;
        save_state(&path, &state).unwrap();
        let read = load_state(&path);
        assert_eq!(read.options, state.options);
    }

    #[test]
    fn the_sort_orders_are_the_ones_the_option_names() {
        let mut games = vec![
            game("B", "snes", "Super Nintendo", 10),
            game("A", "nes", "Nintendo Entertainment System", 30),
            game("C", "snes", "Super Nintendo", 0),
        ];
        Sort::Title.apply(&mut games);
        assert_eq!(titles(&games), ["A", "B", "C"]);
        Sort::Recent.apply(&mut games);
        assert_eq!(titles(&games), ["A", "B", "C"]);
        Sort::Platform.apply(&mut games);
        assert_eq!(titles(&games), ["A", "B", "C"]);
        assert_eq!(Sort::Title.next(1), Sort::Recent);
        assert_eq!(Sort::Recent.next(1), Sort::Platform);
        assert_eq!(Sort::Platform.next(1), Sort::Title);
        assert_eq!(Sort::Title.next(-1), Sort::Platform);
        assert_eq!(Layout::Shelf.next(), Layout::List);
        assert_eq!(Layout::List.next(), Layout::Shelf);
    }

    #[test]
    fn recent_puts_the_last_played_first_and_never_played_last() {
        let mut games = vec![
            game("Old", "snes", "Super Nintendo", 10),
            game("New", "snes", "Super Nintendo", 99),
            game("Never", "snes", "Super Nintendo", 0),
        ];
        Sort::Recent.apply(&mut games);
        assert_eq!(titles(&games), ["New", "Old", "Never"]);
    }

    #[test]
    fn the_layout_is_created_once_and_the_readme_comes_from_the_table() {
        let temp = tempfile::tempdir().unwrap();
        let options = options(temp.path());
        ensure_layout(&options).unwrap();
        let root = &options.roots[0];
        for platform in platform::PLATFORMS {
            let folder = platform
                .folders
                .map(|folders| folders[0])
                .unwrap_or(platform.id);
            assert!(root.join(folder).is_dir(), "{folder} was not created");
        }
        assert!(root.join("bios").is_dir());
        let readme = fs::read_to_string(root.join("HAYATO-GAMES.txt")).unwrap();
        assert!(readme.contains("neogeo"));
        assert!(readme.contains("neogeo.zip"));
        assert!(readme.contains("snes9x"));
        // A second call changes nothing.
        ensure_layout(&options).unwrap();
        assert_eq!(
            fs::read_to_string(root.join("HAYATO-GAMES.txt")).unwrap(),
            readme
        );
    }

    fn game(title: &str, platform: &str, platform_title: &str, last: i64) -> Game {
        Game {
            id: format!("retro:{platform}:{title}"),
            kind: GameKind::Retro,
            title: title.into(),
            platform: platform.into(),
            platform_title: platform_title.into(),
            core: Some("core".into()),
            rom: None,
            root: None,
            entry: None,
            art: None,
            description: None,
            author: None,
            save: false,
            favorite: false,
            last,
            size: 0,
        }
    }

    fn titles(games: &[Game]) -> Vec<&str> {
        games.iter().map(|game| game.title.as_str()).collect()
    }

    #[test]
    fn scan_finds_roms_and_skips_the_folders_that_are_not_games() {
        let temp = tempfile::tempdir().unwrap();
        let options = options(temp.path());
        fs::create_dir_all(options.roots[0].join("snes")).unwrap();
        fs::create_dir_all(options.roots[0].join("bios")).unwrap();
        fs::create_dir_all(options.roots[0].join("art")).unwrap();
        fs::write(
            options.roots[0].join("snes/Super Mario World (USA).sfc"),
            vec![0u8; 64 * 1024],
        )
        .unwrap();
        // `.md` is a Mega Drive extension and Markdown's; the size floor is
        // what keeps a README out of the Genesis shelf.
        fs::write(options.roots[0].join("README.md"), b"# not a ROM\n").unwrap();
        fs::write(options.roots[0].join("bios/scph5501.bin"), b"bios").unwrap();
        fs::write(options.roots[0].join("art/cover.png"), b"png").unwrap();

        let web = options.system_dir.join("web/snake");
        fs::create_dir_all(&web).unwrap();
        fs::write(
            web.join("game.toml"),
            "id = \"snake\"\ntitle = \"Snake\"\nentry = \"index.html\"\nart = \"art.svg\"\n",
        )
        .unwrap();
        fs::write(web.join("index.html"), b"<html></html>").unwrap();
        fs::write(web.join("art.svg"), b"<svg/>").unwrap();

        let library = scan(&options, &State::default());
        assert_eq!(library.games.len(), 2, "{:#?}", library.games);
        let retro = library
            .games
            .iter()
            .find(|game| game.kind == GameKind::Retro)
            .unwrap();
        assert_eq!(retro.title, "Super Mario World");
        assert_eq!(retro.platform, "snes");
        assert_eq!(retro.core.as_deref(), Some("snes9x"));
        assert_eq!(
            retro.rom.as_deref(),
            Some(
                options.roots[0]
                    .join("snes/Super Mario World (USA).sfc")
                    .canonicalize()
                    .unwrap()
                    .as_path()
            )
        );
        let web = library
            .games
            .iter()
            .find(|game| game.kind == GameKind::Web)
            .unwrap();
        assert_eq!(web.id, "web:snake");
        assert_eq!(web.entry.as_deref(), Some("index.html"));
        assert_eq!(web.art.as_deref(), Some("art.svg"));

        let public = library.public();
        assert!(public.games.iter().any(|game| game.core_present));
        let json = serde_json::to_string(&public).unwrap();
        assert!(!json.contains("\"rom\""), "the page must not see ROM paths");
        assert!(!json.contains("Super Mario World (USA).sfc"));
        assert!(json.contains("hayato-game://snake/art.svg"));
    }

    #[test]
    fn a_manifest_cannot_escape_its_directory() {
        let temp = tempfile::tempdir().unwrap();
        let options = options(temp.path());
        let web = options.system_dir.join("web/evil");
        fs::create_dir_all(&web).unwrap();
        fs::write(
            web.join("game.toml"),
            "id = \"evil\"\ntitle = \"Evil\"\nentry = \"../../secret.html\"\n",
        )
        .unwrap();
        let library = scan(&options, &State::default());
        assert!(library.games.is_empty(), "{:#?}", library.games);
        assert_eq!(safe_relative("../../secret.html"), None);
        assert_eq!(safe_relative("/etc/passwd"), None);
        assert_eq!(safe_relative("game/../secret"), None);
        assert_eq!(
            safe_relative("game/index.html").as_deref(),
            Some("game/index.html")
        );
    }

    #[test]
    fn state_round_trips_and_survives_a_missing_file() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("state.json");
        assert_eq!(load_state(&path).last.len(), 0);
        let mut state = State::default();
        state.favorites.insert("web:snake".into());
        state.last.insert("web:snake".into(), 42);
        state.filter = "web".into();
        state.index = 3;
        save_state(&path, &state).unwrap();
        let back = load_state(&path);
        assert_eq!(back.favorites, state.favorites);
        assert_eq!(back.last, state.last);
        assert_eq!(back.filter, "web");
        assert_eq!(back.index, 3);
        assert!(!temp.path().join("state.json.tmp").exists());

        fs::write(&path, "{ \"favorites\": [").unwrap();
        assert_eq!(load_state(&path).last.len(), 0);
        assert!(
            temp.path().join("state.json.bad").is_file(),
            "the broken file is kept"
        );
    }

    #[test]
    fn a_game_id_is_stable_across_scans() {
        let path = Path::new("/home/lazy/Games/snes/Game.sfc");
        assert_eq!(retro_id("snes", path), retro_id("snes", path));
        assert_ne!(
            retro_id("snes", path),
            retro_id("snes", Path::new("/other.sfc"))
        );
        assert!(retro_id("snes", path).starts_with("retro:snes:"));
    }
}
