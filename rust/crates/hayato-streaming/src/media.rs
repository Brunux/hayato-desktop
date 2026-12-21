//! Local media probing, direct-play compatibility decisions, and the ffmpeg
//! fallback command line.

use std::path::Path;
use std::process::{Command, Stdio};

pub type Result<T> = std::result::Result<T, String>;

pub const DIRECT_FEATURES: &str =
    "DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000";
pub const STREAM_FEATURES: &str =
    "DLNA.ORG_OP=00;DLNA.ORG_CI=1;DLNA.ORG_FLAGS=01700000000000000000000000000000";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayMode {
    /// Serve the original file with byte-range support.
    Direct,
    /// Copy the codecs but repackage into MPEG-TS on a pipe.
    Remux,
    /// Re-encode video to H.264 and audio to AAC as MPEG-TS on a pipe.
    Transcode,
}

impl PlayMode {
    pub fn label(&self) -> &'static str {
        match self {
            PlayMode::Direct => "direct",
            PlayMode::Remux => "remux",
            PlayMode::Transcode => "transcode",
        }
    }

    pub fn is_stream(&self) -> bool {
        !matches!(self, PlayMode::Direct)
    }

    pub fn mime(&self, direct_mime: &str) -> String {
        if self.is_stream() {
            "video/mp2t".to_string()
        } else {
            direct_mime.to_string()
        }
    }

    pub fn dlna_features(&self) -> &'static str {
        if self.is_stream() {
            STREAM_FEATURES
        } else {
            DIRECT_FEATURES
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModeChoice {
    #[default]
    Auto,
    Direct,
    Remux,
    Transcode,
}

impl PlayDecision {
    pub fn dlna_features(&self) -> &'static str {
        self.mode.dlna_features()
    }
}

impl ModeChoice {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "auto" => Some(Self::Auto),
            "direct" => Some(Self::Direct),
            "remux" => Some(Self::Remux),
            "transcode" => Some(Self::Transcode),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Probe {
    pub container: String,
    pub video_codec: Option<String>,
    pub audio_codecs: Vec<String>,
    pub duration_secs: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayDecision {
    pub mode: PlayMode,
    pub mime: String,
    pub reason: String,
}

pub fn command_available(name: &str) -> bool {
    Command::new(name)
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

/// Probe with `ffprobe`. Returns `Ok(None)` when ffprobe is not installed so
/// the caller can fall back to extension-based direct play.
pub fn probe(path: &Path) -> Result<Option<Probe>> {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    run_ffprobe(&[], path.as_os_str(), &path.display().to_string(), &|| {
        false
    })
}

/// Probe an HTTP(S) URL (such as the loopback `hayato-torrent` stream) with a
/// bounded 6 s read timeout, restricted protocol whitelist, and cancel polling.
pub fn probe_url(url: &str) -> Result<Option<Probe>> {
    probe_url_while(url, &|| false)
}

pub fn probe_url_while(url: &str, cancelled: &dyn Fn() -> bool) -> Result<Option<Probe>> {
    run_ffprobe(
        &[
            "-protocol_whitelist",
            "http,https,tcp,tls,crypto",
            "-rw_timeout",
            "15000000",
        ],
        std::ffi::OsStr::new(url),
        url,
        cancelled,
    )
}

fn run_ffprobe(
    extra_args: &[&str],
    input: &std::ffi::OsStr,
    label: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<Probe>> {
    let mut cmd = Command::new("ffprobe");
    cmd.args([
        "-v",
        "error",
        "-print_format",
        "json",
        "-show_streams",
        "-show_format",
    ])
    .args(extra_args)
    .arg(input)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("run ffprobe: {err}")),
    };
    let out_reader = child.stdout.take().map(|mut out| {
        std::thread::spawn(move || {
            use std::io::Read as _;
            let mut buf = Vec::new();
            let _ = out.read_to_end(&mut buf);
            buf
        })
    });
    let err_reader = child.stderr.take().map(|mut err| {
        std::thread::spawn(move || {
            use std::io::Read as _;
            let mut buf = Vec::new();
            let _ = err.read_to_end(&mut buf);
            buf
        })
    });
    let status = loop {
        if cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(h) = out_reader {
                let _ = h.join();
            }
            if let Some(h) = err_reader {
                let _ = h.join();
            }
            return Err("cancelled while probing".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                if let Some(h) = out_reader {
                    let _ = h.join();
                }
                if let Some(h) = err_reader {
                    let _ = h.join();
                }
                return Err(format!("wait ffprobe: {err}"));
            }
        }
    };
    let stdout = out_reader.and_then(|h| h.join().ok()).unwrap_or_default();
    let stderr = err_reader.and_then(|h| h.join().ok()).unwrap_or_default();
    if !status.success() {
        let stderr = String::from_utf8_lossy(&stderr);
        return Err(format!(
            "ffprobe could not read {label}: {}",
            stderr.trim().lines().last().unwrap_or("unknown error")
        ));
    }
    let text = String::from_utf8_lossy(&stdout);
    parse_ffprobe_json(&text).map(Some)
}

/// Latest fields parsed from ffmpeg's `-progress` key=value stream.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FfmpegProgress {
    pub frame: Option<u64>,
    pub out_time_us: Option<u64>,
    pub speed: Option<f64>,
    pub total_size: Option<u64>,
    pub ended: bool,
}

/// Parse one `-progress` key=value line into `update`; returns true when the
/// line changed any tracked field. Unknown keys and malformed values are
/// ignored so error lines on the same pipe cannot break a cast.
pub fn parse_progress_line(line: &str, update: &mut FfmpegProgress) -> bool {
    let Some((key, value)) = line.trim().split_once('=') else {
        return false;
    };
    let value = value.trim();
    let before = update.clone();
    match key {
        "frame" => {
            if let Ok(frame) = value.parse::<u64>() {
                update.frame = Some(frame);
            }
        }
        "out_time_us" | "out_time_ms" => {
            if let Ok(us) = value.parse::<u64>() {
                update.out_time_us = Some(us);
            }
        }
        "speed" => {
            let trimmed = value.trim_end_matches('x');
            if trimmed != "N/A"
                && let Ok(speed) = trimmed.parse::<f64>()
                && speed.is_finite()
                && speed > 0.0
            {
                update.speed = Some(speed);
            }
        }
        "total_size" => {
            if let Ok(size) = value.parse::<u64>() {
                update.total_size = Some(size);
            }
        }
        "progress" => {
            update.ended = value == "end";
        }
        _ => {}
    }
    *update != before
}

/// Convert ffmpeg's `out_time_us` into `0.0..=1.0` against the probed
/// duration. Unknown/short output stays indeterminate (`None`).
pub fn progress_fraction(out_time_us: Option<u64>, duration_secs: Option<f64>) -> Option<f64> {
    let duration = duration_secs.filter(|d| d.is_finite() && *d > 0.0)?;
    let out = out_time_us? as f64 / 1_000_000.0;
    Some((out / duration).clamp(0.0, 1.0))
}

/// Remaining wall-clock seconds at ffmpeg's reported speed (null when either
/// side is unknown).
pub fn eta_seconds(
    out_time_us: Option<u64>,
    duration_secs: Option<f64>,
    speed: Option<f64>,
) -> Option<u64> {
    let duration = duration_secs.filter(|d| d.is_finite() && *d > 0.0)?;
    let speed = speed.filter(|s| s.is_finite() && *s > 0.0)?;
    let out = out_time_us? as f64 / 1_000_000.0;
    let remaining = (duration - out).max(0.0);
    Some((remaining / speed).ceil() as u64)
}

pub fn parse_ffprobe_json(text: &str) -> Result<Probe> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("parse ffprobe JSON: {e}"))?;
    let mut video_codec = None;
    let mut audio_codecs = Vec::new();
    if let Some(streams) = value.get("streams").and_then(|s| s.as_array()) {
        for stream in streams {
            let kind = stream
                .get("codec_type")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let codec = stream
                .get("codec_name")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            match kind {
                "video" if video_codec.is_none() => video_codec = codec,
                "audio" => {
                    if let Some(codec) = codec {
                        audio_codecs.push(codec);
                    }
                }
                _ => {}
            }
        }
    }
    let container = value
        .get("format")
        .and_then(|f| f.get("format_name"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let duration_secs = value
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok());
    Ok(Probe {
        container,
        video_codec,
        audio_codecs,
        duration_secs,
    })
}

pub fn extension_lower(name: &str) -> String {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default()
}

pub fn mime_for_name(name: &str) -> String {
    let clean = name.split(['?', '#']).next().unwrap_or(name);
    match extension_lower(clean).as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "ts" | "m2ts" | "mts" => "video/mp2t",
        "mpg" | "mpeg" => "video/mpeg",
        "avi" => "video/x-msvideo",
        _ => "video/mp4",
    }
    .to_string()
}

pub fn is_direct_container(ext: &str) -> bool {
    matches!(
        ext,
        "mp4" | "m4v" | "mov" | "mkv" | "webm" | "ts" | "m2ts" | "mts"
    )
}

pub fn is_supported_video(codec: &str) -> bool {
    matches!(
        codec,
        "h264" | "hevc" | "mpeg2video" | "mpeg4" | "vp8" | "vp9" | "av1"
    )
}

/// Video codecs that can be safely stream-copied (`-c:v copy`) into MPEG-TS
/// for DLNA TVs (LG webOS rejects `mpeg4`/XviD and `vp8`/`vp9`/`av1` in TS,
/// and ffmpeg errors on packed B-frames without PTS/DTS).
pub fn is_mpegts_copy_video(codec: &str) -> bool {
    matches!(codec, "h264" | "hevc" | "mpeg2video")
}

pub fn is_supported_audio(codec: &str) -> bool {
    matches!(
        codec,
        "aac" | "mp3" | "ac3" | "eac3" | "opus" | "vorbis" | "flac" | "dts" | "mp2"
    )
}

pub fn is_direct_container_name(container: &str) -> bool {
    if container.is_empty() {
        return true;
    }
    container.split(',').any(|fmt| {
        matches!(
            fmt.trim().to_ascii_lowercase().as_str(),
            "mov" | "mp4" | "m4a" | "matroska" | "webm" | "mpegts"
        )
    })
}

pub fn safe_input_arg(path: &Path) -> String {
    if let Ok(canon) = std::fs::canonicalize(path) {
        return canon.display().to_string();
    }
    let s = path.display().to_string();
    if path.is_relative() && (s.starts_with('-') || s.contains(':')) {
        format!("./{s}")
    } else {
        s
    }
}

/// Choose how to send a local file: direct when the container and every codec
/// are in the LG DMR's common playback set, remux when only the container is
/// unsupported (or only audio needs AAC transcode), and transcode when video
/// is unsupported or cannot be stream-copied into MPEG-TS.
pub fn decide(name: &str, probe: Option<&Probe>, choice: ModeChoice) -> PlayDecision {
    let ext = extension_lower(name);
    let direct_mime = mime_for_name(name);
    if let Some(forced) = match choice {
        ModeChoice::Auto => None,
        ModeChoice::Direct => Some(PlayMode::Direct),
        ModeChoice::Remux => Some(PlayMode::Remux),
        ModeChoice::Transcode => Some(PlayMode::Transcode),
    } {
        return PlayDecision {
            mime: forced.mime(&direct_mime),
            reason: format!("forced {}", forced.label()),
            mode: forced,
        };
    }
    let Some(probe) = probe else {
        if is_direct_container(&ext) {
            return PlayDecision {
                mode: PlayMode::Direct,
                mime: direct_mime,
                reason: "direct play (ffprobe unavailable; container looks supported)".into(),
            };
        }
        return PlayDecision {
            mode: PlayMode::Transcode,
            mime: "video/mp2t".into(),
            reason: "transcode (ffprobe unavailable and container is not in the direct set)".into(),
        };
    };

    let video_ok = probe.video_codec.as_deref().is_none_or(is_supported_video);
    let first_audio_ok = probe
        .audio_codecs
        .first()
        .is_none_or(|a| is_supported_audio(a));
    let audio_ok = probe.audio_codecs.iter().all(|a| is_supported_audio(a));
    let container_ok = is_direct_container(&ext) && is_direct_container_name(&probe.container);
    let mpegts_copy_ok = probe
        .video_codec
        .as_deref()
        .is_none_or(is_mpegts_copy_video);
    let codec_summary = format!(
        "{} / {}",
        probe.video_codec.as_deref().unwrap_or("no video"),
        if probe.audio_codecs.is_empty() {
            "no audio".to_string()
        } else {
            probe.audio_codecs.join("+")
        }
    );
    if video_ok && audio_ok && container_ok {
        PlayDecision {
            mode: PlayMode::Direct,
            mime: direct_mime,
            reason: format!(
                "direct play ({codec_summary} in {})",
                if ext.is_empty() { "file" } else { &ext }
            ),
        }
    } else if video_ok && mpegts_copy_ok {
        let reason = if !first_audio_ok || !audio_ok {
            format!("remux to MPEG-TS (audio→AAC): {codec_summary}")
        } else if !is_direct_container_name(&probe.container) {
            format!(
                "remux to MPEG-TS: container {} is not direct",
                probe.container
            )
        } else {
            format!("remux to MPEG-TS: {codec_summary} fits, container .{ext} does not")
        };
        PlayDecision {
            mode: PlayMode::Remux,
            mime: "video/mp2t".into(),
            reason,
        }
    } else if video_ok {
        let vc = probe.video_codec.as_deref().unwrap_or("unknown");
        PlayDecision {
            mode: PlayMode::Transcode,
            mime: "video/mp2t".into(),
            reason: format!(
                "transcode to H.264/AAC: {vc} cannot be remuxed into MPEG-TS from .{ext}"
            ),
        }
    } else {
        let bad = format!(
            "video {}",
            probe.video_codec.as_deref().unwrap_or("unknown")
        );
        PlayDecision {
            mode: PlayMode::Transcode,
            mime: "video/mp2t".into(),
            reason: format!("transcode to H.264/AAC: unsupported {bad}"),
        }
    }
}

/// ffmpeg arguments for a streamed MPEG-TS fallback. The output always goes to
/// stdout; the caller connects it to the HTTP response.
pub fn ffmpeg_args(path: &Path, mode: &PlayMode) -> Vec<String> {
    ffmpeg_args_inner(safe_input_arg(path), None, mode)
}

pub fn ffmpeg_args_for_url(url: &str, mode: &PlayMode) -> Vec<String> {
    ffmpeg_args_inner(
        url.to_string(),
        Some(&[
            "-protocol_whitelist",
            "http,https,tcp,tls,crypto",
            "-rw_timeout",
            "15000000",
        ]),
        mode,
    )
}

fn ffmpeg_args_inner(
    input: String,
    extra_input_args: Option<&[&str]>,
    mode: &PlayMode,
) -> Vec<String> {
    let mut args = vec![
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-nostdin".to_string(),
        "-fflags".to_string(),
        "+genpts".to_string(),
        "-progress".to_string(),
        "pipe:2".to_string(),
    ];
    if let Some(extra) = extra_input_args {
        args.extend(extra.iter().map(|s| (*s).to_string()));
    }
    args.extend([
        "-i".to_string(),
        input,
        "-map".to_string(),
        "0:v:0?".to_string(),
        "-map".to_string(),
        "0:a:0?".to_string(),
    ]);
    match mode {
        PlayMode::Remux => {
            args.extend([
                "-c:v".into(),
                "copy".into(),
                "-c:a".into(),
                "aac".into(),
                "-b:a".into(),
                "192k".into(),
                "-ac".into(),
                "2".into(),
            ]);
        }
        PlayMode::Transcode => {
            args.extend([
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "veryfast".into(),
                "-profile:v".into(),
                "high".into(),
                "-level".into(),
                "4.1".into(),
                "-crf".into(),
                "21".into(),
                "-maxrate".into(),
                "12M".into(),
                "-bufsize".into(),
                "24M".into(),
                "-pix_fmt".into(),
                "yuv420p".into(),
                "-g".into(),
                "50".into(),
                "-sc_threshold".into(),
                "0".into(),
                "-c:a".into(),
                "aac".into(),
                "-b:a".into(),
                "192k".into(),
                "-ac".into(),
                "2".into(),
            ]);
        }
        PlayMode::Direct => {}
    }
    args.extend([
        "-mpegts_flags".into(),
        "+resend_headers".into(),
        "-f".into(),
        "mpegts".into(),
        "pipe:1".into(),
    ]);
    args
}

/// Accept only plain http(s) URLs with a host and no control characters.
pub fn validate_url(raw: &str) -> Result<String> {
    let url = raw.trim();
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err("URL must start with http:// or https://".into());
    }
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("URL must not contain spaces or control characters".into());
    }
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or("");
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() {
        return Err("URL has no host".into());
    }
    Ok(url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const H264_AAC: &str = r#"{"streams":[{"codec_type":"video","codec_name":"h264"},{"codec_type":"audio","codec_name":"aac"}],"format":{"format_name":"mov,mp4,m4a,3gp,3g2,mj2","duration":"3723.5"}}"#;

    #[test]
    fn parses_ffprobe_fixture() {
        let probe = parse_ffprobe_json(H264_AAC).unwrap();
        assert_eq!(probe.video_codec.as_deref(), Some("h264"));
        assert_eq!(probe.audio_codecs, vec!["aac"]);
        assert_eq!(probe.duration_secs, Some(3723.5));
        assert!(probe.container.contains("mp4"));
    }

    #[test]
    fn direct_play_for_supported_mp4() {
        let probe = parse_ffprobe_json(H264_AAC).unwrap();
        let decision = decide("movie.mp4", Some(&probe), ModeChoice::Auto);
        assert_eq!(decision.mode, PlayMode::Direct);
        assert_eq!(decision.mime, "video/mp4");
        assert!(decision.reason.contains("direct play"));
    }

    #[test]
    fn remux_for_mkv_with_supported_codecs() {
        let probe = parse_ffprobe_json(H264_AAC).unwrap();
        let decision = decide("movie.mkv", Some(&probe), ModeChoice::Auto);
        assert_eq!(decision.mode, PlayMode::Direct, "mkv is in the direct set");
        let decision = decide("movie.avi", Some(&probe), ModeChoice::Auto);
        assert_eq!(decision.mode, PlayMode::Remux);
        assert_eq!(decision.mime, "video/mp2t");

        // XviD/MPEG-4 Part 2 in AVI must transcode instead of remuxing into MPEG-TS.
        let xvid = r#"{"streams":[{"codec_type":"video","codec_name":"mpeg4"},{"codec_type":"audio","codec_name":"mp3"}],"format":{"format_name":"avi"}}"#;
        let xvid_probe = parse_ffprobe_json(xvid).unwrap();
        let xvid_decision = decide("SaMple.avi", Some(&xvid_probe), ModeChoice::Auto);
        assert_eq!(xvid_decision.mode, PlayMode::Transcode);
        assert_eq!(xvid_decision.mime, "video/mp2t");
        assert!(xvid_decision.reason.contains("mpeg4"));
    }

    #[test]
    fn transcode_for_unsupported_codec() {
        let text = r#"{"streams":[{"codec_type":"video","codec_name":"vp9"},{"codec_type":"audio","codec_name":"opus"}],"format":{"format_name":"matroska,webm"}}"#;
        let probe = parse_ffprobe_json(text).unwrap();
        let decision = decide("movie.mkv", Some(&probe), ModeChoice::Auto);
        assert_eq!(
            decision.mode,
            PlayMode::Direct,
            "vp9/opus in webm is accepted"
        );

        let text = r#"{"streams":[{"codec_type":"video","codec_name":"theora"},{"codec_type":"audio","codec_name":"vorbis"}],"format":{"format_name":"ogg"}}"#;
        let probe = parse_ffprobe_json(text).unwrap();
        let decision = decide("movie.mkv", Some(&probe), ModeChoice::Auto);
        assert_eq!(decision.mode, PlayMode::Transcode);
        assert!(decision.reason.contains("theora"));

        // Non-copy codecs in non-direct containers transcode to H.264/AAC.
        for codec in ["vp8", "vp9", "av1", "mpeg4"] {
            let text = format!(
                r#"{{"streams":[{{"codec_type":"video","codec_name":"{codec}"}},{{"codec_type":"audio","codec_name":"mp3"}}],"format":{{"format_name":"avi"}}}}"#
            );
            let probe = parse_ffprobe_json(&text).unwrap();
            assert_eq!(
                decide("movie.avi", Some(&probe), ModeChoice::Auto).mode,
                PlayMode::Transcode,
                "{codec}"
            );
        }

        // Audio-only unsupported with H.264 video remuxes (copies video, encodes AAC).
        let text = r#"{"streams":[{"codec_type":"video","codec_name":"h264"},{"codec_type":"audio","codec_name":"pcm_s16le"}],"format":{"format_name":"matroska,webm"}}"#;
        let probe = parse_ffprobe_json(text).unwrap();
        assert_eq!(
            decide("movie.mkv", Some(&probe), ModeChoice::Auto).mode,
            PlayMode::Remux
        );

        // Renamed AVI wearing .mkv extension uses probe.container.
        let text = r#"{"streams":[{"codec_type":"video","codec_name":"h264"},{"codec_type":"audio","codec_name":"aac"}],"format":{"format_name":"avi"}}"#;
        let probe = parse_ffprobe_json(text).unwrap();
        assert_eq!(
            decide("fake.mkv", Some(&probe), ModeChoice::Auto).mode,
            PlayMode::Remux
        );

        assert_eq!(
            safe_input_arg(Path::new("-leading-dash.mkv")),
            "./-leading-dash.mkv"
        );
        assert_eq!(
            safe_input_arg(Path::new("Mission:Impossible.mkv")),
            "./Mission:Impossible.mkv"
        );
    }

    #[test]
    fn ffmpeg_commands_use_mpegts_stdout() {
        let remux = ffmpeg_args(Path::new("/movies/a.mkv"), &PlayMode::Remux);
        assert!(remux.windows(2).any(|w| w == ["-c:v", "copy"]));
        assert!(remux.windows(2).any(|w| w == ["-c:a", "aac"]));
        assert_eq!(remux.last().unwrap(), "pipe:1");
        let transcode = ffmpeg_args(Path::new("/movies/a.mkv"), &PlayMode::Transcode);
        assert!(transcode.windows(2).any(|w| w == ["-c:v", "libx264"]));
        assert!(transcode.windows(2).any(|w| w == ["-crf", "21"]));
        assert!(transcode.windows(2).any(|w| w == ["-maxrate", "12M"]));
        assert!(transcode.windows(2).any(|w| w == ["-fflags", "+genpts"]));
        assert!(transcode.windows(2).any(|w| w == ["-profile:v", "high"]));
        assert!(
            transcode
                .windows(2)
                .any(|w| w == ["-mpegts_flags", "+resend_headers"])
        );
        assert!(transcode.contains(&"mpegts".to_string()));
        let url_remux = ffmpeg_args_for_url("http://127.0.0.1:9999/s/tok/a.mkv", &PlayMode::Remux);
        assert!(
            url_remux
                .windows(2)
                .any(|w| w == ["-rw_timeout", "15000000"])
        );
        assert!(url_remux.windows(2).any(|w| w == ["-c:v", "copy"]));
        assert!(url_remux.windows(2).any(|w| w == ["-c:a", "aac"]));
        assert!(url_remux.windows(2).any(|w| w == ["-ac", "2"]));
        let url_tx = ffmpeg_args_for_url("http://127.0.0.1:9999/s/tok/a.avi", &PlayMode::Transcode);
        assert!(url_tx.windows(2).any(|w| w == ["-c:v", "libx264"]));
        assert!(url_tx.windows(2).any(|w| w == ["-c:a", "aac"]));
    }

    #[test]
    fn url_validation_rejects_non_http_and_spaces() {
        assert_eq!(
            validate_url(" https://example.org/a.mp4 ").unwrap(),
            "https://example.org/a.mp4"
        );
        assert!(validate_url("file:///etc/passwd").is_err());
        assert!(validate_url("https://exa mple.org").is_err());
        assert!(validate_url("http://").is_err());
    }

    #[test]
    fn falls_back_to_direct_without_ffprobe_for_known_container() {
        let decision = decide("movie.mp4", None, ModeChoice::Auto);
        assert_eq!(decision.mode, PlayMode::Direct);
        let decision = decide("movie.avi", None, ModeChoice::Auto);
        assert_eq!(decision.mode, PlayMode::Transcode);
    }

    #[test]
    fn parses_ffmpeg_progress_lines_and_computes_fraction_and_eta() {
        let mut progress = FfmpegProgress::default();
        assert!(parse_progress_line(
            "frame=1",
            &mut FfmpegProgress::default()
        ));
        assert!(parse_progress_line("frame=120", &mut progress));
        assert_eq!(progress.frame, Some(120));
        assert!(!parse_progress_line("out_time_us=4_000_000", &mut progress));
        assert!(parse_progress_line("out_time_us=4000000", &mut progress));
        assert_eq!(progress.out_time_us, Some(4_000_000));
        assert!(parse_progress_line("speed=1.25x", &mut progress));
        assert_eq!(progress.speed, Some(1.25));
        assert!(parse_progress_line("total_size=489000000", &mut progress));
        assert_eq!(progress.total_size, Some(489_000_000));
        assert!(!parse_progress_line("progress=continue", &mut progress));
        assert!(!progress.ended);
        assert!(parse_progress_line("progress=end", &mut progress));
        assert!(progress.ended);
        assert!(!parse_progress_line("speed=N/A", &mut progress));

        assert_eq!(progress_fraction(Some(4_000_000), Some(10.0)), Some(0.4));
        assert_eq!(progress_fraction(Some(20_000_000), Some(10.0)), Some(1.0));
        assert_eq!(progress_fraction(Some(4_000_000), None), None);
        assert_eq!(progress_fraction(None, Some(10.0)), None);

        assert_eq!(eta_seconds(Some(4_000_000), Some(10.0), Some(2.0)), Some(3));
        assert_eq!(eta_seconds(Some(4_000_000), Some(10.0), None), None);
        assert_eq!(
            eta_seconds(Some(20_000_000), Some(10.0), Some(2.0)),
            Some(0)
        );
    }
}
