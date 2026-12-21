//! Online subtitle providers: SubDL, Wyzie Subs, and OpenSubtitles.com.
//!
//! Uses `curl` with `-K -` (configuration passed via stdin) so API keys and
//! auth headers never appear in process `argv`, logs, or TV URLs.

use std::process::{Command, Stdio};

use crate::subtitles::{
    SubProvider, SubtitleResult, matched_release_tags, result_fingerprint, score_release,
};

const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const MAX_RESPONSE_BYTES_ARG: &str = "8388608";

fn user_agent() -> String {
    format!("HayatoStreaming/{}", crate::version())
}

#[derive(Clone, Debug)]
pub struct ProviderQuery {
    pub provider: SubProvider,
    pub api_key: String,
    pub language: String,
    pub query: String,
    pub movie_hash: Option<String>,
    pub release_ref: String,
}

/// Test connectivity and credentials for the chosen subtitle provider.
pub fn test_connection(
    provider: SubProvider,
    api_key: &str,
    language: &str,
) -> Result<String, String> {
    let key = api_key.trim();
    if provider.requires_key() && key.is_empty() {
        return Err(format!("{} requires an API key", provider.label()));
    }
    let test_query = match provider {
        // Wyzie expects an IMDb (`tt...`) or TMDB ID directly.
        SubProvider::Wyzie => "tt1375666",
        _ => "Inception 2010",
    };
    let query = ProviderQuery {
        provider,
        api_key: key.to_string(),
        language: if language.trim().is_empty() {
            "en".into()
        } else {
            language.trim().to_string()
        },
        query: test_query.into(),
        movie_hash: None,
        release_ref: String::new(),
    };
    let results = search(&query)?;
    Ok(format!(
        "Connected · {} ({} sample hits)",
        provider.label(),
        results.len()
    ))
}

/// Query the configured online subtitle provider and return scored results.
pub fn search(q: &ProviderQuery) -> Result<Vec<SubtitleResult>, String> {
    match q.provider {
        SubProvider::SubDl => search_subdl(q),
        SubProvider::Wyzie => search_wyzie(q),
        SubProvider::OpenSubtitles => search_opensubtitles(q),
    }
}

/// Download the selected subtitle result, safely extract `.zip` archives, and
/// return `(suggested_ext_is_vtt, raw_bytes)`.
pub fn download(
    result: &SubtitleResult,
    provider: SubProvider,
    api_key: &str,
) -> Result<(bool, Vec<u8>), String> {
    match provider {
        SubProvider::SubDl => {
            let bytes = curl_get_bytes(&result.download_url, &[])?;
            if bytes.starts_with(b"PK") {
                let (name, inner) = crate::subtitles::zip::extract_subtitle_from_bytes(&bytes)?;
                let is_vtt = name.to_ascii_lowercase().ends_with(".vtt");
                Ok((is_vtt, inner))
            } else {
                let is_vtt = result.download_url.to_ascii_lowercase().contains(".vtt");
                Ok((is_vtt, bytes))
            }
        }
        SubProvider::Wyzie => {
            let mut headers = Vec::new();
            if !api_key.trim().is_empty() {
                headers.push(format!("X-API-Key: {}", api_key.trim()));
            }
            let bytes = curl_get_bytes(&result.download_url, &headers)?;
            let is_vtt = result.format.eq_ignore_ascii_case("vtt");
            Ok((is_vtt, bytes))
        }
        SubProvider::OpenSubtitles => {
            let file_id = result
                .file_id
                .as_deref()
                .ok_or_else(|| "OpenSubtitles result is missing file_id".to_string())?;
            let id_num: serde_json::Value = match file_id.parse::<u64>() {
                Ok(n) => serde_json::Value::from(n),
                Err(_) => serde_json::Value::from(file_id),
            };
            let payload = serde_json::json!({ "file_id": id_num }).to_string();
            let headers = vec![
                format!("Api-Key: {}", api_key.trim()),
                format!("User-Agent: {}", user_agent()),
                "Content-Type: application/json".to_string(),
                "Accept: application/json".to_string(),
            ];
            let body = curl_post_json(
                "https://api.opensubtitles.com/api/v1/download",
                &headers,
                &payload,
            )?;
            let parsed: serde_json::Value =
                serde_json::from_str(&body).map_err(|e| format!("parse download reply: {e}"))?;
            let link = parsed.get("link").and_then(|v| v.as_str()).ok_or_else(|| {
                parsed
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("OpenSubtitles returned no download link")
                    .to_string()
            })?;
            let bytes = curl_get_bytes(link, &[])?;
            Ok((false, bytes))
        }
    }
}

fn search_subdl(q: &ProviderQuery) -> Result<Vec<SubtitleResult>, String> {
    if q.api_key.trim().is_empty() {
        return Err("SubDL requires an API key — press w to run Setup".into());
    }
    let encoded_q = url_encode(&q.query);
    let encoded_lang = url_encode(&q.language);
    let url = format!(
        "https://api.subdl.com/api/v1/subtitles?api_key={}&film_name={encoded_q}&languages={encoded_lang}",
        url_encode(q.api_key.trim())
    );
    let bytes = curl_get_bytes(&url, &["Accept: application/json".to_string()])?;
    let body = String::from_utf8_lossy(&bytes);
    let json: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("parse SubDL response: {e}"))?;
    if json.get("status").and_then(|v| v.as_bool()) == Some(false) {
        let msg = json
            .get("error")
            .or_else(|| json.get("message"))
            .and_then(|v| v.as_str())
            .unwrap_or("SubDL rejected the query");
        return Err(msg.to_string());
    }
    let mut out = Vec::new();
    if let Some(subs) = json.get("subtitles").and_then(|v| v.as_array()) {
        for item in subs.iter().take(25) {
            let release = non_empty_str(item, &["release_name", "name", "release"])
                .unwrap_or("subtitle")
                .to_string();
            let lang = non_empty_str(item, &["lang", "language"])
                .unwrap_or(&q.language)
                .to_string();
            let rel_url = item.get("url").and_then(|v| v.as_str()).unwrap_or_default();
            if rel_url.is_empty() {
                continue;
            }
            let download_url = if rel_url.starts_with("http") {
                rel_url.to_string()
            } else {
                format!("https://dl.subdl.com{rel_url}")
            };
            let hearing_impaired = item
                .get("hi")
                .or_else(|| item.get("hearing_impaired"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let forced = item
                .get("forced")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let uploader = non_empty_str(item, &["author", "uploader"])
                .unwrap_or_default()
                .to_string();
            let downloads = item
                .get("downloads")
                .or_else(|| item.get("download_count"))
                .and_then(|v| v.as_u64());
            let fps = format_json_fps(item.get("fps"));
            let match_label = score_release(&q.release_ref, &release, false);
            let matched_tags = matched_release_tags(&q.release_ref, &release);
            out.push(SubtitleResult {
                id: result_fingerprint(SubProvider::SubDl, &download_url),
                release,
                language: lang,
                provider: SubProvider::SubDl,
                source_site: String::new(),
                format: "zip".into(),
                encoding: String::new(),
                hearing_impaired,
                forced,
                fps,
                downloads,
                uploader,
                match_label,
                matched_tags,
                download_url,
                file_id: None,
            });
        }
    }
    sort_results(&mut out);
    Ok(out)
}

fn is_imdb_or_tmdb_id(query: &str) -> bool {
    let q = query.trim();
    (q.starts_with("tt") && q.len() >= 5 && q[2..].chars().all(|c| c.is_ascii_digit()))
        || (!q.is_empty() && q.chars().all(|c| c.is_ascii_digit()))
}

fn parse_imdb_suggest_id(body: &str) -> Option<String> {
    let json: serde_json::Value = serde_json::from_str(body).ok()?;
    let arr = json.get("d")?.as_array()?;
    for item in arr {
        if let Some(id) = item.get("id").and_then(|v| v.as_str())
            && id.starts_with("tt")
        {
            return Some(id.to_string());
        }
    }
    None
}

fn resolve_imdb_id(title: &str) -> Result<String, String> {
    let trimmed = title.trim();
    if is_imdb_or_tmdb_id(trimmed) {
        return Ok(trimmed.to_string());
    }
    let url = format!(
        "https://v3.sg.media-imdb.com/suggestion/x/{}.json",
        url_encode(trimmed)
    );
    let bytes = curl_get_bytes(&url, &["Accept: application/json".to_string()])?;
    let body = String::from_utf8_lossy(&bytes);
    parse_imdb_suggest_id(&body)
        .ok_or_else(|| format!("no IMDb title match for '{trimmed}' (try adding the year)"))
}

fn search_wyzie(q: &ProviderQuery) -> Result<Vec<SubtitleResult>, String> {
    if q.api_key.trim().is_empty() {
        return Err("Wyzie Subs requires an API key — press w to run Setup".into());
    }
    let media_id = resolve_imdb_id(&q.query)?;
    let url = format!(
        "https://sub.wyzie.io/search?id={}&language={}&format=srt&key={}",
        url_encode(&media_id),
        url_encode(&q.language),
        url_encode(q.api_key.trim()),
    );
    let headers = vec!["Accept: application/json".to_string()];
    let bytes = curl_get_bytes(&url, &headers)?;
    let body = String::from_utf8_lossy(&bytes);
    let mut out = parse_wyzie_results(&body, &q.language, &q.release_ref)?;
    sort_results(&mut out);
    Ok(out)
}

fn parse_wyzie_results(
    body: &str,
    default_lang: &str,
    release_ref: &str,
) -> Result<Vec<SubtitleResult>, String> {
    let json: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("parse Wyzie response: {e}"))?;
    let mut out = Vec::new();
    if let Some(arr) = json.as_array() {
        for item in arr.iter().take(25) {
            let download_url = item
                .get("url")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            if download_url.is_empty() {
                continue;
            }
            // Wyzie puts the language name in `display` (e.g. "Spanish"); actual
            // release names live in `release` and `fileName`.
            let release = non_empty_str(item, &["release", "fileName", "media", "display"])
                .unwrap_or("subtitle")
                .trim_end_matches(".srt")
                .trim_end_matches(".vtt")
                .to_string();
            let lang = non_empty_str(item, &["language"])
                .unwrap_or(default_lang)
                .to_string();
            let format = non_empty_str(item, &["format"])
                .unwrap_or("srt")
                .to_string();
            let source_site = non_empty_str(item, &["source"])
                .unwrap_or_default()
                .to_string();
            let encoding = non_empty_str(item, &["encoding"])
                .unwrap_or_default()
                .to_string();
            let hearing_impaired = item
                .get("isHearingImpaired")
                .or_else(|| item.get("hearingImpaired"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let forced = item
                .get("forced")
                .or_else(|| item.get("isForced"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let fps = format_json_fps(item.get("fps"));
            let downloads = item
                .get("downloads")
                .or_else(|| item.get("downloadCount"))
                .and_then(|v| v.as_u64());
            let uploader = non_empty_str(item, &["uploader", "author"])
                .unwrap_or_default()
                .to_string();
            let match_label = score_release(release_ref, &release, false);
            let matched_tags = matched_release_tags(release_ref, &release);
            out.push(SubtitleResult {
                id: result_fingerprint(SubProvider::Wyzie, &download_url),
                release,
                language: lang,
                provider: SubProvider::Wyzie,
                source_site,
                format,
                encoding,
                hearing_impaired,
                forced,
                fps,
                downloads,
                uploader,
                match_label,
                matched_tags,
                download_url,
                file_id: None,
            });
        }
    }
    Ok(out)
}

fn search_opensubtitles(q: &ProviderQuery) -> Result<Vec<SubtitleResult>, String> {
    if q.api_key.trim().is_empty() {
        return Err("OpenSubtitles requires an API key — press w to run Setup".into());
    }
    let mut url = format!(
        "https://api.opensubtitles.com/api/v1/subtitles?query={}&languages={}",
        url_encode(&q.query),
        url_encode(&q.language)
    );
    if let Some(hash) = &q.movie_hash {
        url.push_str("&moviehash=");
        url.push_str(&url_encode(hash));
    }
    let headers = vec![
        format!("Api-Key: {}", q.api_key.trim()),
        format!("User-Agent: {}", user_agent()),
        "Accept: application/json".to_string(),
    ];
    let bytes = curl_get_bytes(&url, &headers)?;
    let body = String::from_utf8_lossy(&bytes);
    let json: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("parse OpenSubtitles response: {e}"))?;
    let mut out = Vec::new();
    if let Some(data) = json.get("data").and_then(|v| v.as_array()) {
        for item in data.iter().take(25) {
            let attrs = item.get("attributes").unwrap_or(item);
            let release = non_empty_str(attrs, &["release"])
                .unwrap_or("subtitle")
                .to_string();
            let lang = non_empty_str(attrs, &["language"])
                .unwrap_or(&q.language)
                .to_string();
            let hash_hit = attrs
                .get("moviehash_match")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let hearing_impaired = attrs
                .get("hearing_impaired")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let forced = attrs
                .get("foreign_parts_only")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let fps = format_json_fps(attrs.get("fps"));
            let downloads = attrs.get("download_count").and_then(|v| v.as_u64());
            let uploader = attrs
                .get("uploader")
                .and_then(|u| u.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let file_id = attrs
                .get("files")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|f| f.get("file_id"))
                .and_then(|v| v.as_i64())
                .map(|id| id.to_string());
            let Some(ref fid) = file_id else {
                continue;
            };
            let match_label = score_release(&q.release_ref, &release, hash_hit);
            let matched_tags = matched_release_tags(&q.release_ref, &release);
            out.push(SubtitleResult {
                id: result_fingerprint(SubProvider::OpenSubtitles, fid),
                release,
                language: lang,
                provider: SubProvider::OpenSubtitles,
                source_site: String::new(),
                format: "srt".into(),
                encoding: String::new(),
                hearing_impaired,
                forced,
                fps,
                downloads,
                uploader,
                match_label,
                matched_tags,
                download_url: String::new(),
                file_id,
            });
        }
    }
    sort_results(&mut out);
    Ok(out)
}

fn non_empty_str<'a>(obj: &'a serde_json::Value, keys: &[&str]) -> Option<&'a str> {
    for k in keys {
        if let Some(s) = obj.get(*k).and_then(|v| v.as_str()) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

fn format_json_fps(val: Option<&serde_json::Value>) -> String {
    let Some(v) = val else {
        return String::new();
    };
    if let Some(n) = v.as_f64() {
        if n <= 0.0 {
            String::new()
        } else if (n - n.round()).abs() < 0.01 {
            format!("{n:.0}")
        } else {
            format!("{n:.3}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
        }
    } else if let Some(s) = v.as_str() {
        s.trim().to_string()
    } else {
        String::new()
    }
}

/// Single canonical match-quality ordering shared by provider sorting and UI.
pub fn match_rank(label: &str) -> u8 {
    match label {
        "hash match" => 0,
        "exact match" => 1,
        "high match" => 2,
        _ => 3,
    }
}

fn sort_results(results: &mut [SubtitleResult]) {
    results.sort_by(|a, b| {
        match_rank(a.match_label)
            .cmp(&match_rank(b.match_label))
            .then_with(|| b.downloads.unwrap_or(0).cmp(&a.downloads.unwrap_or(0)))
            .then_with(|| a.release.cmp(&b.release))
    });
}

fn redact_query_secrets(text: &str) -> String {
    let mut cur = text.to_string();
    for marker in ["api_key=", "key="] {
        let mut rebuilt = String::with_capacity(cur.len());
        let mut slice = cur.as_str();
        while let Some(pos) = slice.find(marker) {
            let val_start = pos + marker.len();
            rebuilt.push_str(&slice[..val_start]);
            rebuilt.push_str("***");
            let after = &slice[val_start..];
            let end = after
                .find(['&', ' ', '\t', '\n', '\r', '"', '\''])
                .unwrap_or(after.len());
            slice = &after[end..];
        }
        rebuilt.push_str(slice);
        cur = rebuilt;
    }
    cur
}

fn is_disallowed_download_host(url: &str) -> bool {
    let Some(after_scheme) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return true;
    };
    let authority = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let host = if let Some(rest) = host_port.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    let low = host.to_ascii_lowercase();
    if low == "localhost" || low.ends_with(".localhost") {
        return true;
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v4) => {
                v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified()
            }
            std::net::IpAddr::V6(v6) => {
                v6.is_loopback() || v6.is_unspecified() || v6.is_unique_local()
            }
        };
    }
    false
}

fn validate_http_url(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("refusing non-HTTP subtitle URL".into());
    }
    if url.contains(['\r', '\n']) {
        return Err("refusing subtitle URL containing control characters".into());
    }
    if is_disallowed_download_host(url) {
        return Err("refusing loopback or private subtitle URL".into());
    }
    Ok(())
}

fn curl_get_bytes(url: &str, headers: &[String]) -> Result<Vec<u8>, String> {
    validate_http_url(url)?;
    let mut cfg = String::new();
    cfg.push_str(&format!("url = \"{}\"\n", escape_curl_cfg(url)));
    for h in headers {
        cfg.push_str(&format!("header = \"{}\"\n", escape_curl_cfg(h)));
    }
    run_curl(&cfg)
}

fn curl_post_json(url: &str, headers: &[String], json_body: &str) -> Result<String, String> {
    validate_http_url(url)?;
    let mut cfg = String::new();
    cfg.push_str("request = \"POST\"\n");
    cfg.push_str(&format!("url = \"{}\"\n", escape_curl_cfg(url)));
    for h in headers {
        cfg.push_str(&format!("header = \"{}\"\n", escape_curl_cfg(h)));
    }
    cfg.push_str(&format!("data = \"{}\"\n", escape_curl_cfg(json_body)));
    let bytes = run_curl(&cfg)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn run_curl(config: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut child = Command::new("curl")
        .args([
            "-q",
            "-sS",
            "-L",
            "--proto",
            "=http,https",
            "--proto-redir",
            "=http,https",
            "--max-redirs",
            "5",
            "--max-time",
            "12",
            "--max-filesize",
            MAX_RESPONSE_BYTES_ARG,
            "-w",
            "\n%{http_code}",
            "-K",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl unavailable: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        let _ = stdin.write_all(config.as_bytes());
    }

    let mut raw = Vec::new();
    let mut too_large = false;
    if let Some(stdout) = child.stdout.take() {
        let limit = (MAX_RESPONSE_BYTES as u64) + 1;
        let _ = stdout.take(limit).read_to_end(&mut raw);
        if raw.len() > MAX_RESPONSE_BYTES {
            too_large = true;
            let _ = child.kill();
        }
    }
    let mut err_buf = Vec::new();
    if let Some(stderr) = child.stderr.take() {
        let _ = stderr.take(4096).read_to_end(&mut err_buf);
    }
    let status = child.wait().map_err(|e| format!("wait for curl: {e}"))?;

    if too_large {
        return Err("subtitle response exceeded 8 MiB limit".into());
    }
    if !status.success() {
        let err = String::from_utf8_lossy(&err_buf);
        if err.contains("Could not resolve") || err.contains("Failed to connect") {
            return Err("Offline · using local tracks only".into());
        }
        return Err(format!(
            "request failed: {}",
            redact_query_secrets(err.trim())
        ));
    }

    if raw.len() > MAX_RESPONSE_BYTES {
        return Err("subtitle response exceeded 8 MiB limit".into());
    }
    let Some(split) = raw.iter().rposition(|&b| b == b'\n') else {
        return Err("malformed HTTP response".into());
    };
    let status_str = String::from_utf8_lossy(&raw[split + 1..]);
    let status: u16 = status_str.trim().parse().unwrap_or(0);
    let body = raw[..split].to_vec();
    match status {
        200..=299 => Ok(body),
        401 | 403 => Err(format!("{status} Unauthorized · check API key (press w)")),
        404 => Err("404 Not found · try a simpler query".into()),
        429 => Err("429 Rate limited · retry in 60s".into()),
        other => Err(format!("HTTP {other} from subtitle service")),
    }
}

fn escape_curl_cfg(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], "")
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_imdb_and_tmdb_ids() {
        assert!(is_imdb_or_tmdb_id("tt1375666"));
        assert!(is_imdb_or_tmdb_id("27205"));
        assert!(!is_imdb_or_tmdb_id("Inception 2010"));
        assert!(!is_imdb_or_tmdb_id("ttabc"));
    }

    #[test]
    fn parses_first_title_id_from_imdb_suggest_json() {
        let sample = r#"{"d":[{"id":"tt1375666","l":"Inception","y":2010},{"id":"nm0000138","l":"Leonardo DiCaprio"}]}"#;
        assert_eq!(parse_imdb_suggest_id(sample).as_deref(), Some("tt1375666"));
        assert_eq!(parse_imdb_suggest_id(r#"{"d":[]}"#), None);
    }

    #[test]
    fn wyzie_prefers_release_and_filename_over_display_language() {
        let sample = r#"[
          {
            "media": "Star Wars: Episode III",
            "display": "Spanish",
            "language": "es",
            "format": "srt",
            "encoding": "UTF-8",
            "isHearingImpaired": true,
            "release": "Star.Wars.III.2005.1080p.BluRay.x264-GROUP",
            "fileName": "sw3.srt",
            "source": "charlie",
            "url": "https://sub.wyzie.io/c/123"
          },
          {
            "media": "Star Wars: Episode III",
            "display": "Spanish",
            "language": "es",
            "format": "srt",
            "encoding": "CP1252",
            "isHearingImpaired": false,
            "fileName": "Star.Wars.III.720p.WEBRip.srt",
            "source": "oscar",
            "url": "https://sub.wyzie.io/c/456"
          }
        ]"#;
        let out = parse_wyzie_results(sample, "es", "Star.Wars.III.2005.1080p.BluRay.mkv").unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].release, "Star.Wars.III.2005.1080p.BluRay.x264-GROUP");
        assert_eq!(out[0].source_site, "charlie");
        assert_eq!(out[0].encoding, "UTF-8");
        assert!(out[0].hearing_impaired);
        assert_eq!(out[0].match_label, "high match");
        assert_eq!(out[1].release, "Star.Wars.III.720p.WEBRip");
        assert_eq!(out[1].source_site, "oscar");
        assert_ne!(out[0].id, out[1].id);
    }

    #[test]
    fn wyzie_falls_back_cleanly_and_skips_items_without_url() {
        let sample = r#"[
          { "release": "NoUrl", "language": "es" },
          { "media": "Fallback Movie", "display": "Spanish", "language": "es", "url": "https://sub.wyzie.io/c/1" },
          { "display": "Spanish", "language": "es", "url": "https://sub.wyzie.io/c/2" }
        ]"#;
        let out = parse_wyzie_results(sample, "es", "").unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].release, "Fallback Movie");
        assert_eq!(out[1].release, "Spanish");
        assert!(parse_wyzie_results("{not json", "es", "").is_err());
        assert_eq!(parse_wyzie_results("[]", "es", "").unwrap().len(), 0);
    }

    #[test]
    fn curl_escape_and_scheme_validation_block_injection() {
        assert_eq!(
            escape_curl_cfg("ab\"c\\d\r\ninjected"),
            "ab\\\"c\\\\dinjected"
        );
        assert!(validate_http_url("https://sub.wyzie.io/search").is_ok());
        assert!(validate_http_url("file:///etc/passwd").is_err());
        assert!(validate_http_url("https://x\noutput = /tmp/pwn").is_err());
        assert!(validate_http_url("http://127.0.0.1/sub.srt").is_err());
        assert!(validate_http_url("https://localhost/sub.srt").is_err());
        assert!(validate_http_url("http://192.168.1.10/sub.srt").is_err());
        assert!(validate_http_url("http://[::1]/sub.srt").is_err());
        assert_eq!(
            redact_query_secrets(
                "curl failed for https://api.subdl.com/x?api_key=SECRET123&film=a&key=XYZ"
            ),
            "curl failed for https://api.subdl.com/x?api_key=***&film=a&key=***"
        );
        assert_eq!(url_encode("a b&c"), "a%20b%26c");
    }
}
