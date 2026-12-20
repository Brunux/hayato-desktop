//! Background Steam work: QR sign-in, PICS metadata resolution, and depot
//! downloads. Each job runs on its own thread with a current-thread Tokio
//! runtime and reports back over a std channel; cancellation is one atomic
//! flag that the async job races against.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use steamroom::cdn::{CdnClient, CdnServerPool};
use steamroom::client::{LoggedIn, SteamClient};
use steamroom::depot::{AppId, CellId, DepotId, ManifestId};
use steamroom_client::download::{CdnChunkFetcher, DepotJob};
use steamroom_client::event::DownloadEvent;
use steamroom_client::login::LoginBuilder;

use super::parse::{self, InstallMarker, Platform, SelectedDepot};
use super::store::{self, SteamAccount};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Resolve,
    LoginQr,
    Download,
    Internal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolution {
    pub app_id: u32,
    pub name: String,
    pub platform: Platform,
    pub depots: Vec<SelectedDepot>,
    pub total_size: u64,
    pub total_download: u64,
    pub account: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadProgress {
    pub downloaded: u64,
    pub total: u64,
    pub files_done: u64,
    pub files_total: u64,
    pub depot_index: usize,
    pub depot_count: usize,
    pub current_file: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadSummary {
    pub files_completed: u64,
    pub files_skipped: u64,
    pub bytes_downloaded: u64,
    pub destination: PathBuf,
}

#[derive(Clone, Debug)]
pub enum UiEvent {
    QrReady { url: String },
    LoginDone { account: String },
    Resolved(Box<Resolution>),
    DownloadStatus(String),
    DownloadProgress(DownloadProgress),
    DownloadDone(DownloadSummary),
    Failed { stage: Stage, message: String },
    Cancelled,
}

/// The receiving end of one worker and its cancellation switch.
pub struct JobHandle {
    pub rx: Receiver<UiEvent>,
    pub cancel: Arc<AtomicBool>,
}

fn spawn<F, Fut>(f: F) -> JobHandle
where
    F: FnOnce(Sender<UiEvent>, Arc<AtomicBool>) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + 'static,
{
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_thread = cancel.clone();
    let tx_error = tx.clone();
    let spawned = std::thread::Builder::new()
        .name("hayato-steam".to_string())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    let _ = tx.send(UiEvent::Failed {
                        stage: Stage::Internal,
                        message: format!("Could not start the Steam worker runtime: {error}"),
                    });
                    return;
                }
            };
            runtime.block_on(f(tx, cancel_thread));
        });
    if let Err(error) = spawned {
        let _ = tx_error.send(UiEvent::Failed {
            stage: Stage::Internal,
            message: format!("Could not start the Steam worker thread: {error}"),
        });
    }
    JobHandle { rx, cancel }
}

async fn wait_cancel(cancel: Arc<AtomicBool>) {
    loop {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Sign in with the saved token if there is one, otherwise anonymously. A
/// saved token that no longer works is an error that names the next step
/// (`Ctrl+L` opens QR sign-in) instead of silently falling back.
async fn connect_steam(
    token_path: Option<&Path>,
) -> Result<(SteamClient<LoggedIn>, Option<String>), String> {
    if let Some(path) = token_path {
        if let Some(account) = store::load_from(path)? {
            match LoginBuilder::new()
                .device_name("Hayato Steam")
                .with_refresh_token(&account.account, &account.refresh_token)
                .login()
                .await
            {
                Ok(client) => return Ok((client, Some(account.account))),
                Err(error) => {
                    return Err(format!(
                        "Saved Steam sign-in for {} failed ({error}). Press Ctrl+L to sign in again with QR.",
                        account.account
                    ));
                }
            }
        }
    }
    let client = LoginBuilder::new()
        .device_name("Hayato Steam")
        .anonymous()
        .login()
        .await
        .map_err(|error| format!("Could not reach Steam: {error}"))?;
    Ok((client, None))
}

pub fn spawn_resolve(app_id: u32, platform: Platform, token_path: Option<PathBuf>) -> JobHandle {
    spawn(move |tx, cancel| async move {
        let cancel_fut = cancel.clone();
        let fut = resolve_job(app_id, platform, token_path);
        tokio::pin!(fut);
        let result = tokio::select! {
            result = &mut fut => result,
            _ = wait_cancel(cancel_fut) => {
                let _ = tx.send(UiEvent::Cancelled);
                return;
            }
        };
        match result {
            Ok(resolution) => {
                let _ = tx.send(UiEvent::Resolved(Box::new(resolution)));
            }
            Err(message) => {
                let _ = tx.send(UiEvent::Failed {
                    stage: Stage::Resolve,
                    message,
                });
            }
        }
    })
}

async fn resolve_job(
    app_id: u32,
    platform: Platform,
    token_path: Option<PathBuf>,
) -> Result<Resolution, String> {
    let (client, account) = connect_steam(token_path.as_deref()).await?;
    let app = AppId(app_id);
    let tokens = client
        .pics_get_access_tokens(&[app])
        .await
        .map_err(|error| format!("Could not ask Steam about app {app_id}: {error}"))?;
    let infos = client
        .pics_get_product_info(&tokens)
        .await
        .map_err(|error| format!("Could not read Steam metadata for app {app_id}: {error}"))?;
    let buffer = infos
        .into_iter()
        .next()
        .and_then(|info| info.kv_data)
        .ok_or_else(|| format!("Steam returned no metadata for app {app_id}"))?;
    let text = String::from_utf8_lossy(&buffer);
    let meta = parse::select_depots(app_id, &text, platform)?;
    Ok(Resolution {
        app_id: meta.app_id,
        name: meta.name,
        platform,
        depots: meta.depots,
        total_size: meta.total_size,
        total_download: meta.total_download,
        account,
    })
}

pub fn spawn_qr(token_path: PathBuf) -> JobHandle {
    spawn(move |tx, cancel| async move {
        let tx_cancel = tx.clone();
        let fut = qr_job(token_path, tx);
        tokio::pin!(fut);
        tokio::select! {
            _ = &mut fut => {}
            _ = wait_cancel(cancel) => {
                let _ = tx_cancel.send(UiEvent::Cancelled);
            }
        }
    })
}

async fn qr_job(token_path: PathBuf, tx: Sender<UiEvent>) {
    let flow = match LoginBuilder::new()
        .device_name("Hayato Steam")
        .with_qr()
        .begin()
        .await
    {
        Ok(flow) => flow,
        Err(error) => {
            let _ = tx.send(UiEvent::Failed {
                stage: Stage::LoginQr,
                message: format!("Could not start Steam QR sign-in: {error}"),
            });
            return;
        }
    };
    let url = flow.challenge_url().to_string();
    if tx.send(UiEvent::QrReady { url }).is_err() {
        return;
    }
    let approved = match flow.wait_for_scan().await {
        Ok(approved) => approved,
        Err(error) => {
            let _ = tx.send(UiEvent::Failed {
                stage: Stage::LoginQr,
                message: format!("Steam QR sign-in failed: {error}"),
            });
            return;
        }
    };
    let tokens = approved.tokens().clone();
    let Some(account_name) = tokens
        .account_name
        .clone()
        .filter(|name| !name.trim().is_empty())
    else {
        let _ = tx.send(UiEvent::Failed {
            stage: Stage::LoginQr,
            message: "Steam approved the QR code but did not return an account name".into(),
        });
        return;
    };
    if let Err(error) = approved.finish().await {
        let _ = tx.send(UiEvent::Failed {
            stage: Stage::LoginQr,
            message: format!("Steam approved the QR code, but the client logon failed: {error}"),
        });
        return;
    }
    let account = SteamAccount::new(account_name.clone(), tokens.refresh_token);
    if let Err(message) = store::save_to(&token_path, &account) {
        let _ = tx.send(UiEvent::Failed {
            stage: Stage::LoginQr,
            message: format!(
                "Signed in as {account_name}, but could not save the token: {message}"
            ),
        });
        return;
    }
    let _ = tx.send(UiEvent::LoginDone {
        account: account_name,
    });
}

pub fn spawn_download(
    resolution: Resolution,
    destination: PathBuf,
    token_path: Option<PathBuf>,
) -> JobHandle {
    spawn(move |tx, cancel| async move {
        let marker = resolution.clone();
        let marker_dir = destination.clone();
        let tx_cancel = tx.clone();
        let cancel_fut = cancel.clone();
        let fut = download_job(resolution, destination, token_path, tx.clone());
        tokio::pin!(fut);
        let result = tokio::select! {
            result = &mut fut => result,
            _ = wait_cancel(cancel_fut) => {
                parse::set_marker_status(
                    &marker_dir,
                    marker.app_id,
                    &marker.name,
                    marker.platform,
                    "partial",
                    Some(marker.depots.clone()),
                );
                let _ = tx_cancel.send(UiEvent::Cancelled);
                return;
            }
        };
        match result {
            Ok(summary) => {
                let _ = tx.send(UiEvent::DownloadDone(summary));
            }
            Err(message) => {
                parse::set_marker_status(
                    &marker_dir,
                    marker.app_id,
                    &marker.name,
                    marker.platform,
                    "partial",
                    Some(marker.depots.clone()),
                );
                let _ = tx.send(UiEvent::Failed {
                    stage: Stage::Download,
                    message,
                });
            }
        }
    })
}

#[allow(clippy::too_many_arguments)]
fn send_progress(
    tx: &Sender<UiEvent>,
    resolution: &Resolution,
    depot_index: usize,
    depot_count: usize,
    completed_before: u64,
    depot_total: u64,
    local_completed: u64,
    files_done: u64,
    files_total: u64,
    current_file: &str,
    status: &str,
) {
    let downloaded = completed_before.saturating_add(local_completed);
    let total = resolution
        .total_size
        .max(completed_before.saturating_add(depot_total))
        .max(downloaded)
        .max(1);
    let _ = tx.send(UiEvent::DownloadProgress(DownloadProgress {
        downloaded,
        total,
        files_done,
        files_total: files_total.max(files_done),
        depot_index,
        depot_count,
        current_file: current_file.to_string(),
        status: status.to_string(),
    }));
}

async fn download_job(
    resolution: Resolution,
    destination: PathBuf,
    token_path: Option<PathBuf>,
    tx: Sender<UiEvent>,
) -> Result<DownloadSummary, String> {
    let (client, _account) = connect_steam(token_path.as_deref()).await?;
    let app = AppId(resolution.app_id);
    let cdn_servers = client
        .get_cdn_servers(CellId(0), Some(20))
        .await
        .map_err(|error| format!("Could not get Steam CDN servers: {error}"))?;
    if cdn_servers.is_empty() {
        return Err("Steam returned no CDN servers".into());
    }
    std::fs::create_dir_all(&destination)
        .map_err(|error| format!("Could not create {}: {error}", destination.display()))?;
    let marker = InstallMarker::new(
        resolution.app_id,
        &resolution.name,
        resolution.platform,
        "downloading",
    )
    .with_depots(resolution.depots.clone());
    parse::write_marker(&destination, &marker)?;

    let depot_count = resolution.depots.len();
    let mut completed_before = 0u64;
    let mut files_done = 0u64;
    let mut files_planned = 0u64;
    let mut files_completed = 0u64;
    let mut files_skipped = 0u64;
    let mut bytes_downloaded = 0u64;

    for (index, depot) in resolution.depots.iter().enumerate() {
        let status = format!(
            "Fetching depot {} ({}/{depot_count})",
            depot.depot_id,
            index + 1
        );
        let _ = tx.send(UiEvent::DownloadStatus(status.clone()));
        send_progress(
            &tx,
            &resolution,
            index,
            depot_count,
            completed_before,
            0,
            0,
            files_done,
            files_planned,
            "",
            &status,
        );

        let depot_id = DepotId(depot.depot_id);
        let manifest_id = ManifestId(depot.manifest_id);
        let cdn = CdnClient::new()
            .map_err(|error| format!("Could not create the CDN client: {error}"))?;
        let pool = CdnServerPool::new(cdn_servers.clone());
        let key = client
            .get_depot_decryption_key(depot_id, app)
            .await
            .map_err(|error| {
                format!(
                    "Depot {}: could not get the decryption key ({error})",
                    depot.depot_id
                )
            })?;
        let request_code = match client
            .get_manifest_request_code(app, depot_id, manifest_id, Some("public"), None)
            .await
        {
            Ok(Some(code)) => code,
            _ => 0,
        };
        let server = &cdn_servers[0];
        let auth = match client.get_cdn_auth_token(app, depot_id, &server.host).await {
            Ok(token) => token.token,
            Err(_) => None,
        };
        let raw = cdn
            .download_manifest_pooled(&pool, depot_id, manifest_id, request_code, auth.as_deref())
            .await
            .map_err(|error| {
                format!(
                    "Depot {}: could not download the manifest ({error})",
                    depot.depot_id
                )
            })?;
        let mut manifest = steamroom_client::manifest::parse_cdn_manifest(&raw)
            .map_err(|error| format!("Depot {}: unreadable manifest ({error})", depot.depot_id))?;
        if manifest.filenames_encrypted {
            manifest.decrypt_filenames(&key).map_err(|error| {
                format!(
                    "Depot {}: could not decrypt filenames ({error})",
                    depot.depot_id
                )
            })?;
        }

        let status = format!(
            "Downloading depot {} ({}/{depot_count})",
            depot.depot_id,
            index + 1
        );
        let _ = tx.send(UiEvent::DownloadStatus(status.clone()));
        let (event_tx, mut event_rx) = tokio::sync::mpsc::unbounded_channel::<DownloadEvent>();
        let job = DepotJob::builder()
            .depot_id(depot_id)
            .depot_key(key)
            .install_dir(destination.clone())
            .verify(true)
            .event_sender(event_tx)
            .build()
            .map_err(|error| {
                format!(
                    "Depot {}: could not build the download job: {error}",
                    depot.depot_id
                )
            })?;
        let fetcher = CdnChunkFetcher::new(cdn, pool, auth);

        let mut depot_total = 0u64;
        let mut depot_completed = 0u64;
        let mut chunk_live = 0u64;
        let mut files_total = files_planned;
        let mut current_file = String::new();
        let mut events_open = true;

        let outcome = {
            let download_fut = job.download(&manifest, Arc::new(fetcher));
            tokio::pin!(download_fut);
            loop {
                tokio::select! {
                    event = event_rx.recv(), if events_open => {
                        match event {
                            Some(DownloadEvent::DownloadStarted { total_bytes, total_files }) => {
                                depot_total = total_bytes;
                                depot_completed = 0;
                                chunk_live = 0;
                                files_total = files_done.saturating_add(total_files);
                                files_planned = files_total;
                                send_progress(
                                    &tx,
                                    &resolution,
                                    index,
                                    depot_count,
                                    completed_before,
                                    depot_total,
                                    0,
                                    files_done,
                                    files_planned,
                                    &current_file,
                                    &status,
                                );
                            }
                            Some(DownloadEvent::FileStarted { filename }) => {
                                current_file = filename;
                                send_progress(
                                    &tx,
                                    &resolution,
                                    index,
                                    depot_count,
                                    completed_before,
                                    depot_total,
                                    depot_completed.max(chunk_live),
                                    files_done,
                                    files_planned.max(files_total),
                                    &current_file,
                                    &status,
                                );
                            }
                            Some(DownloadEvent::FileCompleted { .. })
                            | Some(DownloadEvent::FileSkipped { .. }) => {
                                files_done = files_done.saturating_add(1);
                                send_progress(
                                    &tx,
                                    &resolution,
                                    index,
                                    depot_count,
                                    completed_before,
                                    depot_total,
                                    depot_completed.max(chunk_live),
                                    files_done,
                                    files_planned.max(files_total),
                                    &current_file,
                                    &status,
                                );
                            }
                            Some(DownloadEvent::ChunkCompleted { bytes }) => {
                                chunk_live = chunk_live.saturating_add(bytes);
                                send_progress(
                                    &tx,
                                    &resolution,
                                    index,
                                    depot_count,
                                    completed_before,
                                    depot_total,
                                    depot_completed.max(chunk_live),
                                    files_done,
                                    files_planned.max(files_total),
                                    &current_file,
                                    &status,
                                );
                            }
                            Some(DownloadEvent::DepotProgress {
                                completed_bytes,
                                total_bytes,
                            }) => {
                                depot_completed = depot_completed.max(completed_bytes);
                                chunk_live = chunk_live.max(depot_completed);
                                if total_bytes > 0 {
                                    depot_total = depot_total.max(total_bytes);
                                }
                                send_progress(
                                    &tx,
                                    &resolution,
                                    index,
                                    depot_count,
                                    completed_before,
                                    depot_total,
                                    depot_completed.max(chunk_live),
                                    files_done,
                                    files_planned.max(files_total),
                                    &current_file,
                                    &status,
                                );
                            }
                            Some(DownloadEvent::ChunkFailed { .. }) => {}
                            Some(_) => {}
                            None => {
                                events_open = false;
                            }
                        }
                    }
                    outcome = &mut download_fut => {
                        break outcome;
                    }
                }
            }
        };

        let stats = outcome.map_err(|error| format!("Depot {} failed: {error}", depot.depot_id))?;
        files_completed = files_completed.saturating_add(stats.files_completed);
        files_skipped = files_skipped.saturating_add(stats.files_skipped);
        bytes_downloaded = bytes_downloaded.saturating_add(stats.bytes_downloaded);
        let local_done = depot_completed.max(chunk_live).max(depot_total);
        completed_before = completed_before.saturating_add(local_done);
        send_progress(
            &tx,
            &resolution,
            index,
            depot_count,
            completed_before,
            0,
            0,
            files_done,
            files_planned.max(files_total),
            &current_file,
            &status,
        );
    }

    let done_marker = InstallMarker::new(
        resolution.app_id,
        &resolution.name,
        resolution.platform,
        "complete",
    )
    .with_depots(resolution.depots.clone());
    parse::write_marker(&destination, &done_marker)?;
    Ok(DownloadSummary {
        files_completed,
        files_skipped,
        bytes_downloaded,
        destination,
    })
}
