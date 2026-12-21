//! Local-first subtitle discovery, embedded track extraction, OpenSubtitles
//! 64 KB movie hashing, release scoring, and online provider models.

pub mod providers;
pub mod srt;
pub mod zip;

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

pub use srt::FpsFix;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SubProvider {
    #[default]
    SubDl,
    Wyzie,
    OpenSubtitles,
}

impl SubProvider {
    pub const ALL: [SubProvider; 3] = [
        SubProvider::SubDl,
        SubProvider::Wyzie,
        SubProvider::OpenSubtitles,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            SubProvider::SubDl => "subdl",
            SubProvider::Wyzie => "wyzie",
            SubProvider::OpenSubtitles => "opensubtitles",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "subdl" => Some(SubProvider::SubDl),
            "wyzie" => Some(SubProvider::Wyzie),
            "opensubtitles" | "opensub" => Some(SubProvider::OpenSubtitles),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SubProvider::SubDl => "SubDL",
            SubProvider::Wyzie => "Wyzie Subs",
            SubProvider::OpenSubtitles => "OpenSubtitles.com",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            SubProvider::SubDl => "Free API key · ZIP archives · fast release match",
            SubProvider::Wyzie => "Free API key · auto IMDb lookup · broad catalog",
            SubProvider::OpenSubtitles => "API key + optional login · 64 KB hash matching",
        }
    }

    pub fn requires_key(self) -> bool {
        true
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrackSource {
    Off,
    Local {
        path: PathBuf,
        is_vtt: bool,
    },
    Embedded {
        stream_index: usize,
        codec: String,
        image_only: bool,
    },
    Downloaded {
        path: PathBuf,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubtitleTrack {
    pub label: String,
    pub language: String,
    pub detail: String,
    pub source: TrackSource,
}

impl SubtitleTrack {
    pub fn off() -> Self {
        Self {
            label: "Off".into(),
            language: String::new(),
            detail: "disable captions".into(),
            source: TrackSource::Off,
        }
    }

    pub fn is_image_only(&self) -> bool {
        matches!(
            &self.source,
            TrackSource::Embedded {
                image_only: true,
                ..
            }
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubtitleResult {
    pub id: String,
    pub release: String,
    pub language: String,
    pub provider: SubProvider,
    pub source_site: String,
    pub format: String,
    pub encoding: String,
    pub hearing_impaired: bool,
    pub forced: bool,
    pub fps: String,
    pub downloads: Option<u64>,
    pub uploader: String,
    pub match_label: &'static str,
    pub matched_tags: Vec<&'static str>,
    pub download_url: String,
    pub file_id: Option<String>,
}

impl SubtitleResult {
    /// Compact metadata line separating otherwise similar releases in search results.
    pub fn meta_line(&self) -> String {
        let mut parts: Vec<String> = Vec::with_capacity(7);
        if !self.language.is_empty() {
            parts.push(self.language.clone());
        }
        if !self.format.is_empty() {
            parts.push(self.format.to_ascii_uppercase());
        }
        if !self.encoding.is_empty() {
            parts.push(self.encoding.clone());
        }
        if self.hearing_impaired {
            parts.push("[HI]".into());
        }
        if self.forced {
            parts.push("[Forced]".into());
        }
        if !self.fps.is_empty() {
            parts.push(format!("{}fps", self.fps));
        }
        if let Some(dl) = self.downloads {
            parts.push(format_downloads(dl));
        }
        let origin = if !self.source_site.is_empty() {
            format!("{}/{}", short_provider(self.provider), self.source_site)
        } else if !self.uploader.is_empty() {
            format!("{} · {}", short_provider(self.provider), self.uploader)
        } else {
            short_provider(self.provider).to_string()
        };
        parts.push(origin);
        parts.join(" · ")
    }
}

fn short_provider(p: SubProvider) -> &'static str {
    match p {
        SubProvider::SubDl => "SubDL",
        SubProvider::Wyzie => "Wyzie",
        SubProvider::OpenSubtitles => "OpenSub",
    }
}

pub fn format_downloads(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M dl", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k dl", n as f64 / 1_000.0)
    } else {
        format!("{n} dl")
    }
}

/// Deterministic identifier for persisting tried / used / out-of-sync state.
pub fn result_fingerprint(provider: SubProvider, key: &str) -> String {
    // FNV-1a 64-bit: stable across runs and platforms, zero extra deps.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in provider
        .slug()
        .bytes()
        .chain(std::iter::once(b':'))
        .chain(key.bytes())
    {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{}-{hash:016x}", provider.slug())
}

/// Parsed display metadata from a filename or title for hero headers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedMedia {
    pub title: String,
    pub year: String,
    pub monogram: String,
    pub badges: Vec<&'static str>,
}

impl ParsedMedia {
    pub fn display_title(&self) -> String {
        if self.year.is_empty() {
            self.title.clone()
        } else {
            format!("{} ({})", self.title, self.year)
        }
    }
}

pub fn is_video_path(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "mkv"
            | "mp4"
            | "mov"
            | "avi"
            | "webm"
            | "m4v"
            | "ts"
            | "m2ts"
            | "mts"
            | "mpg"
            | "mpeg"
            | "wmv"
            | "flv"
    )
}

pub fn parse_media_info(input: &str) -> ParsedMedia {
    let path = Path::new(input);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(input)
        .trim();
    let lower = stem.to_ascii_lowercase();
    let known_badges: [(&str, &str); 10] = [
        ("2160p", "4K"),
        ("4k", "4K"),
        ("1080p", "1080p"),
        ("720p", "720p"),
        ("bluray", "BluRay"),
        ("web-dl", "WEB-DL"),
        ("webrip", "WEBRip"),
        ("h264", "H.264"),
        ("x264", "x264"),
        ("x265", "x265"),
    ];
    let mut badges = Vec::new();
    for (needle, label) in known_badges {
        if lower.contains(needle) && !badges.contains(&label) {
            badges.push(label);
        }
    }
    if lower.contains("hevc") && !badges.contains(&"HEVC") {
        badges.push("HEVC");
    }
    if lower.contains("aac") && !badges.contains(&"AAC") {
        badges.push("AAC");
    } else if lower.contains("ac3") && !badges.contains(&"AC3") {
        badges.push("AC3");
    } else if lower.contains("dts") && !badges.contains(&"DTS") {
        badges.push("DTS");
    }

    let cleaned = query_from_movie(Path::new(stem));
    let mut year = String::new();
    let mut words: Vec<&str> = cleaned.split_whitespace().collect();
    if words.len() >= 2
        && let Some(last) = words.last()
        && last.len() == 4
        && let Ok(y) = last.parse::<u16>()
        && (1920..=2099).contains(&y)
    {
        year = (*last).to_string();
        words.pop();
    }
    let title = if words.is_empty() {
        stem.to_string()
    } else {
        words.join(" ")
    };
    let mut mono = String::new();
    for w in title.split_whitespace().filter(|w| {
        !matches!(
            w.to_ascii_lowercase().as_str(),
            "the" | "a" | "an" | "of" | "and"
        )
    }) {
        if let Some(ch) = w.chars().next() {
            mono.push(ch.to_ascii_uppercase());
        }
        if mono.chars().count() == 2 {
            break;
        }
    }
    if mono.chars().count() < 2 {
        mono.clear();
        for ch in title.chars().filter(|c| c.is_ascii_alphanumeric()).take(2) {
            mono.push(ch.to_ascii_uppercase());
        }
    }
    if mono.is_empty() {
        mono.push_str("TV");
    }
    ParsedMedia {
        title,
        year,
        monogram: mono,
        badges,
    }
}

pub fn matched_release_tags(movie_name: &str, release: &str) -> Vec<&'static str> {
    let m = movie_name.to_ascii_lowercase();
    let r = release.to_ascii_lowercase();
    let tags: [(&str, &str); 10] = [
        ("2160p", "2160p"),
        ("1080p", "1080p"),
        ("720p", "720p"),
        ("web-dl", "WEB-DL"),
        ("webrip", "WEBRip"),
        ("bluray", "BluRay"),
        ("bdrip", "BDRip"),
        ("x264", "x264"),
        ("x265", "x265"),
        ("hevc", "HEVC"),
    ];
    tags.iter()
        .filter(|(needle, _)| m.contains(needle) && r.contains(needle))
        .map(|(_, label)| *label)
        .collect()
}

/// Scan sidecar `.srt` / `.vtt` files beside `movie_path`, prioritizing exact
/// stem matches (`demo.srt`, `demo.en.srt`, `demo.pt-BR.vtt`).
pub fn discover_local(movie_path: &Path) -> Vec<SubtitleTrack> {
    let Some(parent) = movie_path.parent() else {
        return Vec::new();
    };
    let Some(stem) = movie_path.file_stem().and_then(|s| s.to_str()) else {
        return Vec::new();
    };
    let stem_low = stem.to_ascii_lowercase();
    let Ok(read) = fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut tracks = Vec::new();
    for entry in read.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let low = fname.to_ascii_lowercase();
        let is_vtt = low.ends_with(".vtt");
        let is_srt = low.ends_with(".srt");
        if !is_srt && !is_vtt {
            continue;
        }
        let without_ext = &low[..low.len() - 4];
        if without_ext != stem_low && !without_ext.starts_with(&format!("{stem_low}.")) {
            continue;
        }
        let lang = if without_ext == stem_low {
            "default".to_string()
        } else {
            fname[stem.len() + 1..fname.len() - 4].to_string()
        };
        let label = format!("{} · {fname}", lang_display(&lang));
        let detail = if is_vtt {
            "local (.vtt→.srt)".into()
        } else {
            "local sidecar".into()
        };
        tracks.push(SubtitleTrack {
            label,
            language: lang,
            detail,
            source: TrackSource::Local { path, is_vtt },
        });
    }
    tracks.sort_by(|a, b| a.label.cmp(&b.label));
    tracks
}

/// Probe embedded subtitle streams via `ffprobe`. Returns empty cleanly if
/// `ffprobe` is missing or the container has no subtitle tracks.
pub fn discover_embedded(movie_path: &Path) -> Vec<SubtitleTrack> {
    let safe_path = crate::media::safe_input_arg(movie_path);
    let output = match Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "s",
            "-show_entries",
            "stream=index,codec_name:stream_tags=language,title",
            "-of",
            "json",
            &safe_path,
        ])
        .stdin(Stdio::null())
        .output()
    {
        Ok(o) if o.status.success() => o,
        _ => return Vec::new(),
    };
    let Ok(json) = serde_json::from_slice::<serde_json::Value>(&output.stdout) else {
        return Vec::new();
    };
    let Some(streams) = json.get("streams").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut tracks = Vec::new();
    for s in streams {
        let index = s.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        let codec = s
            .get("codec_name")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();
        let tags = s.get("tags");
        let lang = tags
            .and_then(|t| t.get("language"))
            .and_then(|v| v.as_str())
            .unwrap_or("und")
            .to_string();
        let image_only = matches!(
            codec.as_str(),
            "hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle"
        );
        let title_extra = tags
            .and_then(|t| t.get("title"))
            .and_then(|v| v.as_str())
            .filter(|t| !t.is_empty());
        let label = match title_extra {
            Some(t) => format!("{} · {t} (#{index})", lang_display(&lang)),
            None => format!("{} · #{index} ({codec})", lang_display(&lang)),
        };
        let detail = if image_only {
            "embedded (image · burn-in only)".into()
        } else {
            "embedded (extracts .srt)".into()
        };
        tracks.push(SubtitleTrack {
            label,
            language: lang,
            detail,
            source: TrackSource::Embedded {
                stream_index: index,
                codec,
                image_only,
            },
        });
    }
    tracks
}

/// Extract an embedded text subtitle stream to UTF-8 SRT bytes via `ffmpeg`
/// with bounded stdout (5 MiB) and a 15 s timeout.
pub fn extract_embedded_srt(movie_path: &Path, stream_index: usize) -> Result<Vec<u8>, String> {
    const MAX_SUB_BYTES: u64 = 5 * 1024 * 1024;
    const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);
    let safe_path = crate::media::safe_input_arg(movie_path);
    let mut child = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-nostdin",
            "-i",
            &safe_path,
            "-map",
            &format!("0:{stream_index}"),
            "-f",
            "srt",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("ffmpeg extract subtitle: {e}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "ffmpeg extract subtitle: missing stdout".to_string())?;
    let stderr = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.take(MAX_SUB_BYTES + 1).read_to_end(&mut buf);
        buf
    });
    let err_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(err) = stderr {
            let _ = err.take(4096).read_to_end(&mut buf);
        }
        buf
    });
    let started = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if started.elapsed() < TIMEOUT => {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                let _ = err_reader.join();
                return Err("subtitle extraction timed out".into());
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                let _ = err_reader.join();
                return Err(format!("ffmpeg extract subtitle: {e}"));
            }
        }
    };
    let bytes = reader.join().unwrap_or_default();
    let err_bytes = err_reader.join().unwrap_or_default();
    if bytes.len() as u64 > MAX_SUB_BYTES {
        return Err("extracted subtitle exceeded 5 MiB limit".into());
    }
    if !status.success() {
        let msg = String::from_utf8_lossy(&err_bytes);
        return Err(format!("could not extract subtitle: {}", msg.trim()));
    }
    Ok(bytes)
}

/// Compute OpenSubtitles 64 KB head + 64 KB tail movie hash (pure Rust).
pub fn movie_hash(path: &Path) -> Option<String> {
    const CHUNK: usize = 65_536;
    let mut file = File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    if size < CHUNK as u64 {
        return None;
    }
    let mut hash: u64 = size;
    let mut buf = vec![0u8; CHUNK];
    file.read_exact(&mut buf).ok()?;
    for chunk in buf.as_chunks::<8>().0 {
        hash = hash.wrapping_add(u64::from_le_bytes(*chunk));
    }
    file.seek(SeekFrom::End(-(CHUNK as i64))).ok()?;
    file.read_exact(&mut buf).ok()?;
    for chunk in buf.as_chunks::<8>().0 {
        hash = hash.wrapping_add(u64::from_le_bytes(*chunk));
    }
    Some(format!("{hash:016x}"))
}

/// Score a subtitle release string against the movie filename/release.
pub fn score_release(movie_name: &str, release: &str, hash_match: bool) -> &'static str {
    if hash_match {
        return "hash match";
    }
    let m = movie_name.to_ascii_lowercase();
    let r = release.to_ascii_lowercase();
    if !m.is_empty() && r.contains(&m) {
        return "exact match";
    }
    let tags = [
        "1080p", "2160p", "720p", "web-dl", "webrip", "bluray", "bdrip", "x264", "x265", "hevc",
    ];
    let hits = tags
        .iter()
        .filter(|t| m.contains(*t) && r.contains(*t))
        .count();
    if hits >= 2 { "high match" } else { "partial" }
}

/// Save downloaded UTF-8 SRT beside the movie as `<stem>.<lang>.srt` (atomic).
pub fn save_sidecar(movie_path: &Path, lang: &str, srt_text: &str) -> Result<PathBuf, String> {
    let parent = movie_path
        .parent()
        .ok_or_else(|| "movie path has no parent directory".to_string())?;
    let stem = movie_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("movie");
    let safe_lang: String = lang
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let tag = if safe_lang.is_empty() {
        "sub"
    } else {
        &safe_lang
    };
    let dest = parent.join(format!("{stem}.{tag}.srt"));
    hayato_theme::store::write_atomic(&dest, srt_text)?;
    Ok(dest)
}

/// Persistent private directory for subtitles downloaded during magnet/torrent
/// or URL playback so they survive temp torrent cache deletion on exit.
pub fn stream_subtitle_cache_dir() -> PathBuf {
    if let Some(base) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
        PathBuf::from(base).join("hayato/subtitles")
    } else if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        PathBuf::from(home).join(".cache/hayato/subtitles")
    } else {
        PathBuf::from("/tmp/hayato-subtitles")
    }
}

fn sanitize_stream_stem(title: &str) -> String {
    let raw = Path::new(title)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(title);
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = clean.trim().trim_matches('.');
    if trimmed.is_empty() {
        "stream".into()
    } else {
        trimmed.chars().take(120).collect()
    }
}

/// Save a downloaded subtitle for a magnet/torrent/URL stream in the persistent
/// `0700` subtitle cache with mode `0600`.
pub fn save_stream_sidecar(title: &str, lang: &str, srt_text: &str) -> Result<PathBuf, String> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let dir = stream_subtitle_cache_dir();
    if !dir.exists() {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .map_err(|e| format!("create subtitle cache {}: {e}", dir.display()))?;
    }
    let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    let stem = sanitize_stream_stem(title);
    let safe_lang: String = lang
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let tag = if safe_lang.is_empty() {
        "sub"
    } else {
        &safe_lang
    };
    let dest = dir.join(format!("{stem}.{tag}.srt"));
    hayato_theme::store::write_atomic_mode(&dest, srt_text, 0o600)?;
    Ok(dest)
}

/// Find previously downloaded subtitles in `~/.cache/hayato/subtitles/` matching
/// a stream/torrent title.
pub fn discover_cached_stream_subs(title: &str) -> Vec<SubtitleTrack> {
    let dir = stream_subtitle_cache_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let stem_prefix = format!("{}.", sanitize_stream_stem(title)).to_ascii_lowercase();
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let low = fname.to_ascii_lowercase();
        if low.starts_with(&stem_prefix) && low.ends_with(".srt") {
            let lang = fname
                .trim_end_matches(".srt")
                .rsplit('.')
                .next()
                .unwrap_or("sub");
            found.push(SubtitleTrack {
                label: format!("Cached ({lang}) · {fname}"),
                language: lang.to_string(),
                detail: "saved from prior stream".into(),
                source: TrackSource::Downloaded { path },
            });
        }
    }
    found
}

/// Build a [`SubtitleTrack`] list from explicit bundled torrent subtitle files.
pub fn tracks_from_bundled(paths: &[PathBuf]) -> Vec<SubtitleTrack> {
    let mut out = Vec::new();
    for path in paths {
        let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let is_vtt = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("vtt"));
        let lang = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.rsplit('.').next())
            .filter(|s| s.len() <= 5 && s.chars().all(|c| c.is_ascii_alphabetic()))
            .unwrap_or("sub")
            .to_ascii_lowercase();
        out.push(SubtitleTrack {
            label: format!("Torrent ({lang}) · {fname}"),
            language: lang,
            detail: "bundled in torrent".into(),
            source: TrackSource::Local {
                path: path.clone(),
                is_vtt,
            },
        });
    }
    out
}

/// Clean a movie filename into a high-hit-rate online search query while
/// keeping the raw stem in `release_ref` for exact/high release scoring.
///
/// Example: `Inception.2010.1080p.WEB-DL.x264-GRP.mkv` -> `Inception 2010`.
pub fn query_from_movie(movie_path: &Path) -> String {
    let stem = movie_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let stop_tokens = [
        "2160p",
        "1080p",
        "720p",
        "480p",
        "4k",
        "uhd",
        "hdr",
        "hdr10",
        "dv",
        "web-dl",
        "webdl",
        "webrip",
        "web",
        "bluray",
        "bdrip",
        "brrip",
        "hdrip",
        "dvdrip",
        "hdtv",
        "remux",
        "x264",
        "x265",
        "h264",
        "h265",
        "hevc",
        "av1",
        "xvid",
        "aac",
        "ac3",
        "eac3",
        "dts",
        "ddp5",
        "dd5",
        "truehd",
        "atmos",
        "flac",
        "10bit",
        "8bit",
        "proper",
        "repack",
        "extended",
        "unrated",
        "directors",
        "cut",
        "multi",
        "dual",
        "subbed",
        "dubbed",
    ];
    let normalized = stem.replace(['.', '_', '(', ')', '[', ']'], " ");
    let mut kept = Vec::new();
    for raw in normalized.split_whitespace() {
        let raw_trimmed = raw.trim_matches('-');
        if raw_trimmed.is_empty() {
            continue;
        }
        let prefix = raw_trimmed.split('-').next().unwrap_or(raw_trimmed);
        let low = prefix.to_ascii_lowercase();
        let raw_low = raw_trimmed.to_ascii_lowercase();
        if raw_low == "web-dl" || stop_tokens.contains(&low.as_str()) {
            break;
        }
        kept.push(raw_trimmed);
        // Stop right after a plausible release year (1920..=2099) once we have a title.
        if kept.len() >= 2
            && raw_trimmed.len() == 4
            && let Ok(y) = raw_trimmed.parse::<u16>()
            && (1920..=2099).contains(&y)
        {
            break;
        }
    }
    if kept.is_empty() {
        normalized.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        kept.join(" ")
    }
}

pub fn lang_display(code: &str) -> String {
    match code.to_ascii_lowercase().as_str() {
        "en" | "eng" => "English".into(),
        "es" | "spa" => "Spanish".into(),
        "pt" | "por" => "Portuguese".into(),
        "pt-br" => "Portuguese (BR)".into(),
        "fr" | "fra" | "fre" => "French".into(),
        "de" | "deu" | "ger" => "German".into(),
        "it" | "ita" => "Italian".into(),
        "ja" | "jpn" => "Japanese".into(),
        "ko" | "kor" => "Korean".into(),
        "zh" | "zho" | "chi" => "Chinese".into(),
        "default" => "Default".into(),
        "und" => "Track".into(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_local_sidecars_and_ranks_releases() {
        let dir = std::env::temp_dir().join(format!("hayato-sub-disc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let movie = dir.join("demo.mkv");
        fs::write(&movie, b"video").unwrap();
        fs::write(dir.join("demo.en.srt"), b"1").unwrap();
        fs::write(dir.join("demo.pt-BR.vtt"), b"WEBVTT").unwrap();
        fs::write(dir.join("other.en.srt"), b"1").unwrap();

        let found = discover_local(&movie);
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(found.len(), 2);
        assert!(found.iter().any(|t| t.language == "en"));
        assert!(found.iter().any(|t| t.language == "pt-BR"));

        assert_eq!(score_release("movie", "other", true), "hash match");
        assert_eq!(
            score_release(
                "demo.2024.1080p.WEB-DL",
                "demo.2024.1080p.WEB-DL.x264",
                false
            ),
            "exact match"
        );
        assert_eq!(
            score_release("demo 1080p web-dl", "different.1080p.WEB-DL.x264", false),
            "high match"
        );
    }

    #[test]
    fn movie_hash_hashes_head_and_tail_chunks() {
        let p = std::env::temp_dir().join(format!("hayato-sub-hash-{}.bin", std::process::id()));
        let buf = vec![0u8; 131_072];
        fs::write(&p, &buf).unwrap();
        let h = movie_hash(&p).unwrap();
        let _ = fs::remove_file(&p);
        assert_eq!(h, "0000000000020000");
    }

    #[test]
    fn query_from_movie_strips_release_tags_for_auto_search() {
        assert_eq!(
            query_from_movie(Path::new(
                "/home/brunux/Videos/Inception.2010.1080p.WEB-DL.x264-GRP.mkv"
            )),
            "Inception 2010"
        );
        assert_eq!(
            query_from_movie(Path::new("The.Matrix.(1999).BluRay.x265.mkv")),
            "The Matrix 1999"
        );
        assert_eq!(
            query_from_movie(Path::new("demo_movie_1080p_aac.mp4")),
            "demo movie"
        );
    }

    #[test]
    fn parses_media_hero_and_builds_distinct_result_meta() {
        let m = parse_media_info("/home/brunux/Videos/Inception.2010.1080p.WEB-DL.x264.AAC.mkv");
        assert_eq!(m.title, "Inception");
        assert_eq!(m.year, "2010");
        assert_eq!(m.monogram, "IN");
        assert!(m.badges.contains(&"1080p"));
        assert!(m.badges.contains(&"WEB-DL"));
        assert!(is_video_path(Path::new("clip.mkv")));
        assert!(!is_video_path(Path::new("Cargo.toml")));

        let res = SubtitleResult {
            id: result_fingerprint(SubProvider::Wyzie, "https://sub.wyzie.io/c/1"),
            release: "Star.Wars.III.2005.1080p.BluRay.x264".into(),
            language: "es".into(),
            provider: SubProvider::Wyzie,
            source_site: "charlie".into(),
            format: "srt".into(),
            encoding: "UTF-8".into(),
            hearing_impaired: true,
            forced: false,
            fps: "23.976".into(),
            downloads: Some(1420),
            uploader: String::new(),
            match_label: "high match",
            matched_tags: vec!["1080p", "BluRay"],
            download_url: "https://sub.wyzie.io/c/1".into(),
            file_id: None,
        };
        let meta = res.meta_line();
        assert!(meta.contains("SRT"));
        assert!(meta.contains("UTF-8"));
        assert!(meta.contains("[HI]"));
        assert!(meta.contains("23.976fps"));
        assert!(meta.contains("1.4k dl"));
        assert!(meta.contains("Wyzie/charlie"));
    }

    #[test]
    fn sanitizes_stream_stem_and_builds_bundled_torrent_tracks() {
        assert_eq!(
            query_from_movie(Path::new(
                "Spider-Man.Brand.New.Day.2026.1080p.WEBRip.x264.AAC5.1-[YTS.GG - YTS.BZ].mp4"
            )),
            "Spider-Man Brand New Day 2026"
        );
        assert_eq!(
            query_from_movie(Path::new(
                "You.Can.See.Everything.2026.1080p.WEBRip.10Bit.DDP5.1.x265-NeoNoir.mkv"
            )),
            "You Can See Everything 2026"
        );
        assert_eq!(
            sanitize_stream_stem("Spider-Man.Brand.New.Day.2026.1080p.[YTS.GG].mp4"),
            "Spider-Man.Brand.New.Day.2026.1080p._YTS.GG_"
        );
        let tracks = tracks_from_bundled(&[
            PathBuf::from("/tmp/rq-1/Movie.en.srt"),
            PathBuf::from("/tmp/rq-1/Movie.es.vtt"),
        ]);
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].language, "en");
        assert!(tracks[0].label.starts_with("Torrent (en)"));
        assert_eq!(tracks[1].language, "es");
        assert!(matches!(
            tracks[1].source,
            TrackSource::Local { is_vtt: true, .. }
        ));
    }
}
