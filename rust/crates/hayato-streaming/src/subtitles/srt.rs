//! Pure-Rust subtitle decoding, WebVTT-to-SRT conversion, timestamp shifting,
//! and frame-rate drift scaling.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FpsFix {
    #[default]
    None,
    /// Convert 23.976 fps cues to 25 fps (`* 25.0 / 23.976`).
    NtscToPal,
    /// Convert 25 fps cues to 23.976 fps (`* 23.976 / 25.0`).
    PalToNtsc,
}

impl FpsFix {
    pub fn next(self) -> Self {
        match self {
            FpsFix::None => FpsFix::NtscToPal,
            FpsFix::NtscToPal => FpsFix::PalToNtsc,
            FpsFix::PalToNtsc => FpsFix::None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FpsFix::None => "Normal",
            FpsFix::NtscToPal => "23.976→25",
            FpsFix::PalToNtsc => "25→23.976",
        }
    }

    pub fn scale(self) -> f64 {
        match self {
            FpsFix::None => 1.0,
            FpsFix::NtscToPal => 25.0 / 23.976,
            FpsFix::PalToNtsc => 23.976 / 25.0,
        }
    }
}

/// Decode raw subtitle bytes to UTF-8 text: strips UTF-8 BOM if present,
/// otherwise falls back cleanly to Windows-1252 / Latin-1.
pub fn decode_to_utf8(bytes: &[u8]) -> String {
    let stripped = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if let Ok(text) = std::str::from_utf8(stripped) {
        return normalize_newlines(text);
    }
    let mut out = String::with_capacity(stripped.len());
    for &b in stripped {
        let ch = match b {
            0x80 => '\u{20AC}',
            0x82 => '\u{201A}',
            0x83 => '\u{0192}',
            0x84 => '\u{201E}',
            0x85 => '\u{2026}',
            0x86 => '\u{2020}',
            0x87 => '\u{2021}',
            0x88 => '\u{02C6}',
            0x89 => '\u{2030}',
            0x8A => '\u{0160}',
            0x8B => '\u{2039}',
            0x8C => '\u{0152}',
            0x8E => '\u{017D}',
            0x91 => '\u{2018}',
            0x92 => '\u{2019}',
            0x93 => '\u{201C}',
            0x94 => '\u{201D}',
            0x95 => '\u{2022}',
            0x96 => '\u{2013}',
            0x97 => '\u{2014}',
            0x98 => '\u{02DC}',
            0x99 => '\u{2122}',
            0x9A => '\u{0161}',
            0x9B => '\u{203A}',
            0x9C => '\u{0153}',
            0x9E => '\u{017E}',
            0x9F => '\u{0178}',
            other => other as char,
        };
        out.push(ch);
    }
    normalize_newlines(&out)
}

fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Convert WebVTT text to SRT (strips `WEBVTT` header/NOTE blocks, removes cue
/// positioning settings, converts `.` millisecond separator to `,`, numbers cues).
pub fn vtt_to_srt(vtt: &str) -> String {
    let text = normalize_newlines(vtt);
    let mut out = String::with_capacity(text.len());
    let mut cue_num: u64 = 1;
    let mut lines = text.lines().peekable();

    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("WEBVTT")
            || trimmed.starts_with("Kind:")
            || trimmed.starts_with("Language:")
        {
            continue;
        }
        if trimmed.starts_with("NOTE") || trimmed.starts_with("STYLE") {
            for skip in lines.by_ref() {
                if skip.trim().is_empty() {
                    break;
                }
            }
            continue;
        }
        let timing_line = if trimmed.contains("-->") {
            trimmed
        } else if let Some(&next) = lines.peek()
            && next.contains("-->")
        {
            lines.next().unwrap().trim()
        } else {
            continue;
        };
        let Some((start, end)) = parse_timing_line(timing_line) else {
            continue;
        };
        let mut body = Vec::new();
        for b in lines.by_ref() {
            if b.trim().is_empty() {
                break;
            }
            body.push(b);
        }
        if body.is_empty() {
            continue;
        }
        out.push_str(&format!(
            "{cue_num}\n{} --> {}\n{}\n\n",
            format_ms(start),
            format_ms(end),
            body.join("\n")
        ));
        cue_num += 1;
    }
    out
}

/// Normalize raw subtitle bytes (`.srt` or `.vtt`) to UTF-8 SRT and apply
/// optional frame-rate scaling followed by an exact millisecond offset shift.
pub fn normalize_and_shift(bytes: &[u8], is_vtt: bool, offset_ms: i64, fps_fix: FpsFix) -> String {
    let decoded = decode_to_utf8(bytes);
    let srt = if is_vtt || decoded.trim_start().starts_with("WEBVTT") {
        vtt_to_srt(&decoded)
    } else {
        decoded
    };
    if offset_ms == 0 && fps_fix == FpsFix::None {
        return srt;
    }
    let scale = fps_fix.scale();
    let mut out = String::with_capacity(srt.len());
    for line in srt.lines() {
        if let Some((start, end)) = parse_timing_line(line) {
            let ns = apply_timing(start, scale, offset_ms);
            let ne = apply_timing(end, scale, offset_ms).max(ns);
            out.push_str(&format!("{} --> {}\n", format_ms(ns), format_ms(ne)));
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn apply_timing(ms: i64, scale: f64, offset_ms: i64) -> i64 {
    let scaled = if (scale - 1.0).abs() > f64::EPSILON {
        (ms as f64 * scale).round() as i64
    } else {
        ms
    };
    scaled.saturating_add(offset_ms).max(0)
}

fn parse_timing_line(line: &str) -> Option<(i64, i64)> {
    let (lhs, rhs) = line.split_once("-->")?;
    let start = parse_timestamp(lhs.trim())?;
    let end_token = rhs.split_whitespace().next()?;
    let end = parse_timestamp(end_token)?;
    Some((start, end))
}

fn parse_timestamp(s: &str) -> Option<i64> {
    let normalized = s.replace(',', ".");
    let parts: Vec<&str> = normalized.split(':').collect();
    let (h, m, sec_ms) = match parts.as_slice() {
        [h, m, sec_ms] => (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?, *sec_ms),
        [m, sec_ms] => (0, m.parse::<i64>().ok()?, *sec_ms),
        _ => return None,
    };
    let (sec_str, ms_str) = match sec_ms.split_once('.') {
        Some((a, b)) => (a, b),
        None => (sec_ms, "0"),
    };
    let sec = sec_str.parse::<i64>().ok()?;
    let ms = match ms_str.len() {
        0 => 0,
        1 => ms_str.parse::<i64>().ok()?.checked_mul(100)?,
        2 => ms_str.parse::<i64>().ok()?.checked_mul(10)?,
        _ => ms_str.get(..3)?.parse::<i64>().ok()?,
    };
    h.checked_mul(60)?
        .checked_add(m)?
        .checked_mul(60)?
        .checked_add(sec)?
        .checked_mul(1000)?
        .checked_add(ms)
}

pub fn format_ms(ms: i64) -> String {
    let clamped = ms.max(0);
    let h = clamped / 3_600_000;
    let m = (clamped / 60_000) % 60;
    let s = (clamped / 1_000) % 60;
    let rem = clamped % 1_000;
    format!("{h:02}:{m:02}:{s:02},{rem:03}")
}

/// Human-readable offset label such as `+0.5s`, `-2.0s`, `+0.0s`.
pub fn format_offset(offset_ms: i64) -> String {
    let secs = offset_ms as f64 / 1000.0;
    if offset_ms >= 0 {
        format!("+{secs:.1}s")
    } else {
        format!("{secs:.1}s")
    }
}

/// Parsed single subtitle cue for instant live timing preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubtitleCue {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

/// Parse SRT text into sorted cues (strips simple HTML/ASS formatting tags).
pub fn parse_cues(srt: &str) -> Vec<SubtitleCue> {
    let normalized = normalize_newlines(srt);
    let mut cues = Vec::new();
    let mut lines = normalized.lines();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        let Some((start_ms, end_ms)) = parse_timing_line(trimmed) else {
            continue;
        };
        let mut text_parts = Vec::new();
        for body in lines.by_ref() {
            if body.trim().is_empty() {
                break;
            }
            let cleaned = strip_inline_tags(body.trim());
            if !cleaned.is_empty() {
                text_parts.push(cleaned);
            }
        }
        if !text_parts.is_empty() {
            cues.push(SubtitleCue {
                start_ms,
                end_ms,
                text: text_parts.join(" "),
            });
        }
    }
    cues.sort_by_key(|c| c.start_ms);
    cues
}

/// Binary-search the cue active at `pos_ms` (zero allocations).
pub fn cue_at_ms(cues: &[SubtitleCue], pos_ms: i64) -> Option<&str> {
    if cues.is_empty() || pos_ms < 0 {
        return None;
    }
    let idx = cues.partition_point(|c| c.start_ms <= pos_ms);
    if idx == 0 {
        return None;
    }
    let candidate = &cues[idx - 1];
    if pos_ms <= candidate.end_ms {
        Some(&candidate.text)
    } else {
        None
    }
}

fn strip_inline_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_angle = false;
    let mut in_brace = false;
    for ch in s.chars() {
        match ch {
            '<' => in_angle = true,
            '>' if in_angle => in_angle = false,
            '{' => in_brace = true,
            '}' if in_brace => in_brace = false,
            _ if !in_angle && !in_brace => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf8_bom_and_win1252_cleanly() {
        let with_bom = b"\xEF\xBB\xBF1\r\n00:00:01,000 --> 00:00:02,000\r\nCaf\xC3\xA9\r\n";
        let out = decode_to_utf8(with_bom);
        assert!(out.starts_with("1\n"));
        assert!(out.contains("Café"));

        let win1252 = b"1\n00:00:01,000 --> 00:00:02,000\n\x93Caf\xE9\x94\n";
        let out2 = decode_to_utf8(win1252);
        assert!(out2.contains("\u{201C}Café\u{201D}"));
    }

    #[test]
    fn converts_vtt_to_srt_and_strips_headers() {
        let vtt =
            "WEBVTT\n\nNOTE comment line\n\n00:01.500 --> 00:04.250 align:start\nHello world\n";
        let srt = vtt_to_srt(vtt);
        assert!(srt.contains("1\n00:00:01,500 --> 00:00:04,250\nHello world\n"));
        assert!(!srt.contains("WEBVTT"));
        assert!(!srt.contains("align:start"));
    }

    #[test]
    fn shifts_and_scales_timestamps_without_going_negative() {
        let srt = "1\n00:00:01,000 --> 00:00:03,000\nHi\n\n2\n00:10:00,000 --> 00:10:02,000\nTen\n";
        let shifted = normalize_and_shift(srt.as_bytes(), false, -1500, FpsFix::None);
        assert!(shifted.contains("00:00:00,000 --> 00:00:01,500"));
        assert!(shifted.contains("00:09:58,500 --> 00:10:00,500"));

        let scaled = normalize_and_shift(srt.as_bytes(), false, 0, FpsFix::NtscToPal);
        assert!(scaled.contains("00:10:25,626 --> 00:10:27,711"), "{scaled}");

        // Malformed UTF-8 fractional part and overflow timestamps must not panic.
        assert_eq!(parse_timestamp("00:00:01,00é"), None);
        assert_eq!(parse_timestamp("9999999999999999:00:00,000"), None);
    }

    #[test]
    fn parses_cues_and_binary_searches_live_dialogue() {
        let srt = "1\n00:00:02,000 --> 00:00:05,000\n<i>First</i> line\nsecond\n\n2\n00:00:10,000 --> 00:00:14,000\n{\\an8}Your mind is the scene.\n";
        let cues = parse_cues(srt);
        assert_eq!(cues.len(), 2);
        assert_eq!(cue_at_ms(&cues, 1_500), None);
        assert_eq!(cue_at_ms(&cues, 3_000), Some("First line second"));
        assert_eq!(cue_at_ms(&cues, 7_000), None);
        assert_eq!(cue_at_ms(&cues, 12_000), Some("Your mind is the scene."));
    }
}
