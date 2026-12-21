//! `hayato-torrent` — standalone sequential BitTorrent/magnet streaming helper
//! powered by `librqbit` v9 (pure Rust TLS + `sha1-ring`, zero seeding).
//!
//! Communicates with `hayato-streaming` via JSON lines on stdin/stdout so raw
//! magnet URIs (and tracker passkeys) never appear in `argv` or process lists.
//! Serves the chosen video strictly on `127.0.0.1:0` behind a single-session
//! random token, with native HTTP `Range` seeking backed by `librqbit`'s
//! sequential piece scheduler. Deletes its private `0700` cache directory on
//! `stop`, stdin EOF, `SIGINT`/`SIGTERM`/`SIGHUP`, or exit.

mod http_range;

use std::fs;
use std::io::Read;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use librqbit::dht::DhtPersistenceConfig;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, DhtSessionConfig, ManagedTorrent, Session,
    SessionOptions,
};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::Mutex;

use crate::http_range::StreamServer;

pub const VERSION: &str = include_str!("../../../../VERSION");

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum InCmd {
    Start {
        input: String,
    },
    Select {
        file_id: usize,
        #[serde(default)]
        sub_ids: Vec<usize>,
    },
    Stop,
}

#[derive(Serialize)]
struct FileMeta {
    index: usize,
    rel_path: String,
    length: u64,
}

#[derive(Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum OutEvent {
    Metadata {
        name: String,
        infohash: String,
        total_length: u64,
        files: Vec<FileMeta>,
    },
    Ready {
        url: String,
        video_path: String,
        title: String,
        length: u64,
        sub_paths: Vec<String>,
    },
    Stats {
        download_speed: u64,
        peers: u32,
        seeders: u32,
        completed_length: u64,
        total_length: u64,
        buffer_fraction: Option<u32>,
        status: String,
    },
    Error {
        message: String,
    },
}

struct CliArgs {
    cache_dir: Option<PathBuf>,
    dht_dir: Option<PathBuf>,
    self_test: bool,
    version: bool,
    help: bool,
}

fn parse_args(args: &[String]) -> CliArgs {
    let mut out = CliArgs {
        cache_dir: None,
        dht_dir: None,
        self_test: false,
        version: false,
        help: false,
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--self-test" => out.self_test = true,
            "-V" | "--version" => out.version = true,
            "-h" | "--help" => out.help = true,
            "--cache-dir" => {
                if let Some(v) = it.next() {
                    out.cache_dir = Some(PathBuf::from(v));
                }
            }
            "--dht-dir" => {
                if let Some(v) = it.next() {
                    out.dht_dir = Some(PathBuf::from(v));
                }
            }
            _ => {}
        }
    }
    out
}

fn ensure_private_dir(path: &Path) -> anyhow::Result<()> {
    if !path.exists() {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)?;
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

fn random_hex(bytes: usize) -> anyhow::Result<String> {
    let mut buf = vec![0u8; bytes];
    let mut file = fs::File::open("/dev/urandom")?;
    file.read_exact(&mut buf)?;
    let mut out = String::with_capacity(bytes * 2);
    for b in buf {
        out.push_str(&format!("{b:02x}"));
    }
    Ok(out)
}

async fn emit(stdout: &Arc<Mutex<tokio::io::Stdout>>, event: &OutEvent) {
    if let Ok(mut line) = serde_json::to_string(event) {
        line.push('\n');
        let mut out = stdout.lock().await;
        let _ = out.write_all(line.as_bytes()).await;
        let _ = out.flush().await;
    }
}

fn is_magnet(raw: &str) -> bool {
    raw.trim().to_ascii_lowercase().starts_with("magnet:?")
}

fn clean_cache(dir: &Path) {
    let _ = fs::remove_dir_all(dir);
}

#[tokio::main]
async fn main() {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let args = parse_args(&raw_args);
    if args.version {
        println!("{}", VERSION.trim());
        return;
    }
    if args.help {
        println!(
            "hayato-torrent {} — sequential torrent/magnet helper (librqbit)",
            VERSION.trim()
        );
        println!("usage: hayato-torrent --cache-dir DIR [--dht-dir DIR]");
        println!("       hayato-torrent --self-test | --version | --help");
        return;
    }
    if args.self_test {
        let ok = http_range::parse_range_header("bytes=0-9", 100)
            == http_range::ByteRange::Partial { start: 0, end: 9 }
            && http_range::constant_time_eq(b"tok", b"tok");
        if ok {
            println!("ok");
            return;
        }
        eprintln!("hayato-torrent: self-test failed");
        std::process::exit(1);
    }

    let cache_dir = match args.cache_dir {
        Some(d) => d,
        None => {
            eprintln!("hayato-torrent: --cache-dir is required");
            std::process::exit(2);
        }
    };
    if let Err(err) = ensure_private_dir(&cache_dir) {
        eprintln!("hayato-torrent: cannot prepare cache dir: {err}");
        std::process::exit(1);
    }
    let dht_dir = args.dht_dir.clone();
    if let Some(ref d) = dht_dir {
        let _ = ensure_private_dir(d);
    }

    let stdout = Arc::new(Mutex::new(tokio::io::stdout()));
    let res = run_session(&cache_dir, dht_dir.as_deref(), &stdout).await;
    clean_cache(&cache_dir);
    if let Err(err) = res {
        emit(
            &stdout,
            &OutEvent::Error {
                message: err.to_string(),
            },
        )
        .await;
        std::process::exit(1);
    }
}

async fn wait_shutdown_signal() {
    #[cfg(unix)]
    {
        let mut term =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
        let mut hup = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup()).ok();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = async {
                if let Some(ref mut s) = term {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
            _ = async {
                if let Some(ref mut s) = hup {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

async fn run_session(
    cache_dir: &Path,
    dht_dir: Option<&Path>,
    stdout: &Arc<Mutex<tokio::io::Stdout>>,
) -> anyhow::Result<()> {
    let mut stdin = BufReader::new(tokio::io::stdin()).lines();
    let start_line = tokio::select! {
        line = stdin.next_line() => line?.ok_or_else(|| anyhow::anyhow!("stdin closed before start"))?,
        _ = wait_shutdown_signal() => return Ok(()),
    };
    let start_cmd: InCmd = serde_json::from_str(&start_line)?;
    let input = match start_cmd {
        InCmd::Start { input } => input,
        InCmd::Stop => return Ok(()),
        InCmd::Select { .. } => anyhow::bail!("expected start command first"),
    };

    let dht_cfg = DhtSessionConfig {
        bootstrap_addrs: None,
        port: None,
        persistence: dht_dir.map(|d| DhtPersistenceConfig {
            config_filename: Some(d.join("dht.json")),
            ..Default::default()
        }),
    };
    let session = Session::new_with_opts(
        cache_dir.to_path_buf(),
        SessionOptions {
            dht: Some(dht_cfg),
            disable_upload: true,
            disable_local_service_discovery: true,
            persistence: None,
            fastresume: false,
            peer_limit: Some(80),
            ..Default::default()
        },
    )
    .await?;

    let add_source = if is_magnet(&input) {
        AddTorrent::from_url(input.trim())
    } else {
        let bytes = fs::read(input.trim())?;
        AddTorrent::from_bytes(bytes)
    };

    // Resolve metadata first (without writing any payload bytes).
    let list_res = tokio::select! {
        res = session.add_torrent(
            add_source,
            Some(AddTorrentOptions {
                list_only: true,
                overwrite: true,
                ..Default::default()
            }),
        ) => res?,
        line = stdin.next_line() => {
            let _ = line;
            return Ok(());
        }
        _ = wait_shutdown_signal() => return Ok(()),
    };

    let info = match list_res {
        AddTorrentResponse::ListOnly(l) => l,
        _ => anyhow::bail!("unexpected response from librqbit list_only"),
    };
    let infohash = info.info_hash.as_string();
    let name = info
        .info
        .name()
        .map(|s| s.to_string())
        .unwrap_or_else(|| infohash.clone());
    let mut files = Vec::new();
    let mut total_length = 0u64;
    for (index, details) in info.info.iter_file_details().enumerate() {
        let rel_path = details.filename.to_string();
        let length = details.len;
        total_length = total_length.saturating_add(length);
        files.push(FileMeta {
            index,
            rel_path,
            length,
        });
    }
    emit(
        stdout,
        &OutEvent::Metadata {
            name: name.clone(),
            infohash: infohash.clone(),
            total_length,
            files,
        },
    )
    .await;

    // Wait for `select` command (or `stop` / stdin EOF / Ctrl+C).
    let (file_id, sub_ids) = loop {
        tokio::select! {
            line = stdin.next_line() => {
                let Some(line) = line? else {
                    return Ok(());
                };
                if let Ok(cmd) = serde_json::from_str::<InCmd>(&line) {
                    match cmd {
                        InCmd::Select { file_id, sub_ids } => break (file_id, sub_ids),
                        InCmd::Stop => return Ok(()),
                        InCmd::Start { .. } => {}
                    }
                }
            }
            _ = wait_shutdown_signal() => return Ok(()),
        }
    };

    let mut only_files = vec![file_id];
    for sid in &sub_ids {
        if *sid != file_id {
            only_files.push(*sid);
        }
    }
    let add_res = session
        .add_torrent(
            AddTorrent::from_bytes(info.torrent_bytes),
            Some(AddTorrentOptions {
                only_files: Some(only_files),
                overwrite: true,
                output_folder: Some(cache_dir.display().to_string()),
                ..Default::default()
            }),
        )
        .await?;
    let handle: Arc<ManagedTorrent> = add_res
        .into_handle()
        .ok_or_else(|| anyhow::anyhow!("librqbit returned no torrent handle"))?;

    let (title, file_len, video_path, sub_paths) = {
        let meta = handle
            .metadata
            .load_full()
            .ok_or_else(|| anyhow::anyhow!("torrent metadata missing"))?;
        let f = meta
            .file_infos
            .get(file_id)
            .ok_or_else(|| anyhow::anyhow!("file index {file_id} out of range"))?;
        let vpath = cache_dir.join(&f.relative_filename);
        let t = f
            .relative_filename
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| name.clone());
        let subs: Vec<String> = sub_ids
            .iter()
            .filter_map(|sid| meta.file_infos.get(*sid))
            .map(|sf| cache_dir.join(&sf.relative_filename).display().to_string())
            .collect();
        (t, f.len, vpath, subs)
    };

    let token = random_hex(24)?;
    let server = StreamServer::start(handle.clone(), file_id, &title, file_len, token).await?;
    emit(
        stdout,
        &OutEvent::Ready {
            url: server.url.clone(),
            video_path: video_path.display().to_string(),
            title,
            length: file_len,
            sub_paths,
        },
    )
    .await;

    // Emit live stats every second until stop, stdin EOF, or Ctrl+C.
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            _ = tick.tick() => {
                let st = handle.stats();
                let (speed_bps, peers, seeders) = match st.live.as_ref() {
                    Some(live) => {
                        let bps = (live.download_speed.mbps * 1_000_000.0 / 8.0).max(0.0) as u64;
                        let ps = &live.snapshot.peer_stats;
                        (bps, ps.live, ps.live_seeders)
                    }
                    None => (0, 0, 0),
                };
                let done = st
                    .file_progress
                    .get(file_id)
                    .copied()
                    .unwrap_or(st.progress_bytes);
                let pct = (done.min(file_len) * 100)
                    .checked_div(file_len)
                    .map(|v| v as u32);
                let status = if st.finished {
                    "done"
                } else if peers == 0 {
                    "searching"
                } else {
                    "streaming"
                };
                emit(
                    stdout,
                    &OutEvent::Stats {
                        download_speed: speed_bps,
                        peers,
                        seeders,
                        completed_length: st.file_progress.get(file_id).copied().unwrap_or(st.progress_bytes),
                        total_length: file_len,
                        buffer_fraction: pct,
                        status: status.to_string(),
                    },
                )
                .await;
            }
            line = stdin.next_line() => {
                match line {
                    Ok(Some(text)) => {
                        if matches!(serde_json::from_str::<InCmd>(&text), Ok(InCmd::Stop)) {
                            break;
                        }
                    }
                    _ => break,
                }
            }
            _ = wait_shutdown_signal() => break,
        }
    }

    server.stop();
    let _ = tokio::time::timeout(Duration::from_secs(1), session.stop()).await;
    Ok(())
}
