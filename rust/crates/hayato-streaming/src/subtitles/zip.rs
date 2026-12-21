//! Bounded ZIP extraction guard for subtitle archives (SubDL returns `.zip`).
//!
//! Rejects path traversal (`..`, absolute paths, backslashes), symlinks,
//! non-`.srt`/`.vtt` entries, excessive entry counts (>16), single-file bombs
//! (>5 MiB), and total-archive bombs (>10 MiB).

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

const MAX_ENTRIES: usize = 16;
const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 10 * 1024 * 1024;

/// Extract the best matching `.srt` or `.vtt` file bytes from a ZIP archive on
/// disk. Returns `(filename, bytes)`.
pub fn extract_subtitle_from_zip(zip_path: &Path) -> Result<(String, Vec<u8>), String> {
    let script = format!(
        r#"
import os, sys, zipfile, json, base64
p = sys.argv[1]
max_entries = {MAX_ENTRIES}
max_file = {MAX_FILE_BYTES}
max_total = {MAX_TOTAL_BYTES}
with zipfile.ZipFile(p, 'r') as z:
    infos = z.infolist()
    if len(infos) > max_entries:
        sys.stderr.write("archive has too many entries\n")
        sys.exit(2)
    total = 0
    best = None
    for info in infos:
        name = info.filename
        if info.is_dir():
            continue
        if name.startswith('/') or '\\' in name or '..' in name.split('/'):
            sys.stderr.write("unsafe path in archive\n")
            sys.exit(2)
        mode = (info.external_attr >> 16) & 0o170000
        if mode == 0o120000:
            sys.stderr.write("symlink refused in archive\n")
            sys.exit(2)
        if info.file_size > max_file:
            sys.stderr.write("subtitle entry too large\n")
            sys.exit(2)
        total += info.file_size
        if total > max_total:
            sys.stderr.write("archive expands past limit\n")
            sys.exit(2)
        low = name.lower()
        if low.endswith('.srt') or low.endswith('.vtt'):
            if best is None or (low.endswith('.srt') and not best.filename.lower().endswith('.srt')):
                best = info
    if best is None:
        sys.stderr.write("archive has no .srt or .vtt file\n")
        sys.exit(3)
    with z.open(best, 'r') as f:
        raw = f.read(max_file + 1)
    if len(raw) > max_file:
        sys.stderr.write("subtitle entry exceeded limit\n")
        sys.exit(2)
    out = {{"name": os.path.basename(best.filename), "data": base64.b64encode(raw).decode('ascii')}}
    sys.stdout.write(json.dumps(out))
"#
    );

    let output = Command::new("python3")
        .arg("-c")
        .arg(&script)
        .arg(zip_path)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("run python3 zipfile guard: {e}"))?;

    if !output.status.success() {
        let msg = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if msg.is_empty() {
            "subtitle archive could not be extracted".into()
        } else {
            msg
        });
    }

    let parsed: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|e| format!("decode zip output: {e}"))?;
    let name = parsed
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("subtitle.srt")
        .to_string();
    let b64 = parsed
        .get("data")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "missing subtitle payload".to_string())?;
    let bytes = decode_base64(b64)?;
    Ok((name, bytes))
}

/// Write raw bytes to an unpredictable, exclusively created (`create_new`,
/// `0600`) temp file and run [`extract_subtitle_from_zip`], always removing the
/// temp file afterwards.
pub fn extract_subtitle_from_bytes(zip_bytes: &[u8]) -> Result<(String, Vec<u8>), String> {
    use std::io::{Read, Write};

    if zip_bytes.len() as u64 > MAX_TOTAL_BYTES {
        return Err("subtitle archive exceeds 10 MiB limit".into());
    }
    let mut nonce = [0u8; 8];
    if let Ok(mut f) = fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut nonce);
    } else {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        nonce = (t as u64).to_le_bytes();
    }
    let hex: String = nonce.iter().map(|b| format!("{b:02x}")).collect();
    let tmp = std::env::temp_dir().join(format!("hayato-sub-{}-{hex}.zip", std::process::id()));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(&tmp)
        .map_err(|e| format!("create temp zip: {e}"))?;
    if let Err(e) = file.write_all(zip_bytes).and_then(|()| file.flush()) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("write temp zip: {e}"));
    }
    drop(file);
    let res = extract_subtitle_from_zip(&tmp);
    let _ = fs::remove_file(&tmp);
    res
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return Err("invalid base64 byte in zip output".into()),
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let mut py = String::from("import sys, zipfile\nz = zipfile.ZipFile(sys.argv[1], 'w')\n");
        for (name, body) in entries {
            let text = String::from_utf8_lossy(body);
            py.push_str(&format!("z.writestr({name:?}, {text:?})\n"));
        }
        py.push_str("z.close()\n");
        let st = Command::new("python3")
            .arg("-c")
            .arg(&py)
            .arg(path)
            .status()
            .unwrap();
        assert!(st.success());
    }

    #[test]
    fn extracts_srt_and_rejects_traversal() {
        let good = std::env::temp_dir().join(format!("hayato-zip-good-{}.zip", std::process::id()));
        make_zip(
            &good,
            &[
                ("readme.txt", b"hi"),
                ("movie.en.srt", b"1\n00:00:01,000 --> 00:00:02,000\nHi\n"),
            ],
        );
        let (name, bytes) = extract_subtitle_from_zip(&good).unwrap();
        let _ = fs::remove_file(&good);
        assert_eq!(name, "movie.en.srt");
        assert!(String::from_utf8_lossy(&bytes).contains("Hi"));

        let bad = std::env::temp_dir().join(format!("hayato-zip-bad-{}.zip", std::process::id()));
        make_zip(&bad, &[("../evil.srt", b"nope")]);
        let err = extract_subtitle_from_zip(&bad).unwrap_err();
        let _ = fs::remove_file(&bad);
        assert!(err.contains("unsafe path"), "{err}");
    }

    #[test]
    fn rejects_symlink_and_abs_paths_and_handles_vtt_and_corrupt_bytes() {
        assert!(extract_subtitle_from_bytes(b"not a zip").is_err());

        let dir = std::env::temp_dir().join(format!("hayato-zip-edge-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let abs_zip = dir.join("abs.zip");
        let vtt_zip = dir.join("vtt.zip");
        let sym_zip = dir.join("sym.zip");
        let script = r#"
import sys, zipfile
with zipfile.ZipFile(sys.argv[1], 'w') as z:
    z.writestr('/etc/evil.srt', 'bad')
with zipfile.ZipFile(sys.argv[2], 'w') as z:
    z.writestr('sub folder/movie café.vtt', 'WEBVTT\n\n00:01.000 --> 00:02.000\nHi\n')
with zipfile.ZipFile(sys.argv[3], 'w') as z:
    info = zipfile.ZipInfo('link.srt')
    info.external_attr = (0o120777) << 16
    z.writestr(info, '/etc/passwd')
"#;
        let st = Command::new("python3")
            .args(["-c", script])
            .args([&abs_zip, &vtt_zip, &sym_zip])
            .status()
            .unwrap();
        assert!(st.success());
        assert!(
            extract_subtitle_from_zip(&abs_zip)
                .unwrap_err()
                .contains("unsafe path")
        );
        assert!(
            extract_subtitle_from_zip(&sym_zip)
                .unwrap_err()
                .contains("symlink")
        );
        let (name, bytes) = extract_subtitle_from_zip(&vtt_zip).unwrap();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(name, "movie café.vtt");
        assert!(String::from_utf8_lossy(&bytes).contains("WEBVTT"));
    }
}
