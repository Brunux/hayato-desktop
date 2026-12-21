//! The long-lived cast worker used by the Studio screen.
//!
//! One thread owns the [`CastSession`], reports progress and polled TV state
//! over an `mpsc` channel, and runs the single teardown path when told to
//! stop or when the handle is dropped.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::media::{self, ModeChoice, PlayDecision, Probe};
use crate::rqbit_client::{self, RqbitSession};
use crate::session::{CastSession, CastStep, OutputTarget, TransportSnapshot};
use crate::torrent::{Aria2Session, TorrentInput, TorrentMetadata, TorrentSession, TorrentStats};

#[derive(Clone, Debug)]
pub enum CastCommand {
    Pause,
    Resume,
    Seek { seconds: i64, relative: bool },
    Volume(u32),
    Mute(bool),
    SetSubtitle(Option<String>),
    SetSubDelay(i64),
    SelectTorrentFile(usize),
    Refresh,
    Shutdown,
}

#[derive(Clone, Debug)]
pub enum CastEvent {
    Step(CastStep),
    Started {
        title: String,
        source_text: String,
        mode_label: &'static str,
        reason: String,
        probe: Option<Probe>,
        decision: PlayDecision,
        url: String,
        is_local: bool,
        sub_paths: Vec<PathBuf>,
    },
    Snapshot(TransportSnapshot),
    /// ffmpeg stream progress from `-progress pipe:2`.
    Progress {
        fraction: Option<f64>,
        speed: Option<f64>,
        eta_secs: Option<u64>,
    },
    TorrentPick(TorrentMetadata),
    TorrentStats(TorrentStats),
    TorrentWarning(String),
    SubtitleApplied(Result<(), String>),
    /// Non-fatal transport control error (keeps playback alive).
    ControlError(String),
    /// Local `mpv` window closed cleanly (EOF, `q`, or window close).
    LocalClosed {
        torrent_cleaned: bool,
    },
    Failed(String),
    Stopped,
}

pub struct CastWorker {
    tx: Sender<CastCommand>,
    rx: Receiver<CastEvent>,
    cancel: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl CastWorker {
    pub fn start_local(target: OutputTarget, path: PathBuf, choice: ModeChoice) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        Self::spawn(cancel, move |tx, events| {
            let stopped = {
                let flag = Arc::clone(&worker_cancel);
                move || flag.load(Ordering::Relaxed)
            };
            let res = match target {
                OutputTarget::Dlna(device) => CastSession::start_local_while(
                    device,
                    &path,
                    choice,
                    |step| {
                        let _ = tx.send(CastEvent::Step(step));
                    },
                    &stopped,
                ),
                OutputTarget::LocalMpv => CastSession::start_mpv_local_while(
                    &path,
                    |step| {
                        let _ = tx.send(CastEvent::Step(step));
                    },
                    &stopped,
                ),
            };
            let session = match res {
                Ok(session) => session,
                Err(err) => {
                    if stopped() {
                        let _ = tx.send(CastEvent::Stopped);
                    } else {
                        let _ = tx.send(CastEvent::Failed(err));
                    }
                    return;
                }
            };
            run_session(session, tx, events, worker_cancel);
        })
    }

    pub fn start_url(target: OutputTarget, url: String, proxy: bool) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        Self::spawn(cancel, move |tx, events| {
            let stopped = {
                let flag = Arc::clone(&worker_cancel);
                move || flag.load(Ordering::Relaxed)
            };
            let res = match target {
                OutputTarget::Dlna(device) => CastSession::start_url_while(
                    device,
                    &url,
                    proxy,
                    |step| {
                        let _ = tx.send(CastEvent::Step(step));
                    },
                    &stopped,
                ),
                OutputTarget::LocalMpv => CastSession::start_mpv_url_while(
                    &url,
                    |step| {
                        let _ = tx.send(CastEvent::Step(step));
                    },
                    &stopped,
                ),
            };
            let session = match res {
                Ok(session) => session,
                Err(err) => {
                    if stopped() {
                        let _ = tx.send(CastEvent::Stopped);
                    } else {
                        let _ = tx.send(CastEvent::Failed(err));
                    }
                    return;
                }
            };
            run_session(session, tx, events, worker_cancel);
        })
    }

    pub fn start_torrent(target: OutputTarget, input: TorrentInput, choice: ModeChoice) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        Self::spawn(cancel, move |tx, events| {
            let stopped = {
                let flag = Arc::clone(&worker_cancel);
                move || flag.load(Ordering::Relaxed)
            };
            let _ = tx.send(CastEvent::Step(CastStep::FetchingMetadata));

            // Prefer `hayato-torrent` (librqbit sequential streaming + persistent DHT);
            // fall back gracefully to managed `aria2c` if the helper binary is absent.
            let (ready, torrent_session) = if rqbit_client::rqbit_available() {
                let mut rq = match RqbitSession::start(&input) {
                    Ok(s) => s,
                    Err(err) => {
                        let _ = tx.send(if stopped() {
                            CastEvent::Stopped
                        } else {
                            CastEvent::Failed(err)
                        });
                        return;
                    }
                };
                let meta = match rq.wait_metadata(&stopped, |stats, warn| {
                    let _ = tx.send(CastEvent::TorrentStats(stats.clone()));
                    if let Some(msg) = warn {
                        let _ = tx.send(CastEvent::TorrentWarning(msg.to_string()));
                    }
                }) {
                    Ok(m) => m,
                    Err(err) => {
                        rq.stop();
                        let _ = tx.send(if stopped() {
                            CastEvent::Stopped
                        } else {
                            CastEvent::Failed(err)
                        });
                        return;
                    }
                };
                let Some((chosen_idx, skipped_sample)) =
                    pick_torrent_video(&meta, &tx, &events, &stopped)
                else {
                    rq.stop();
                    let _ = tx.send(CastEvent::Stopped);
                    return;
                };
                let entry = &meta.videos[chosen_idx];
                let _ = tx.send(CastEvent::Step(CastStep::Buffering));
                let ready =
                    match rq.select_and_ready(entry, &meta.infohash, skipped_sample, &stopped) {
                        Ok(r) => r,
                        Err(err) => {
                            rq.stop();
                            let _ = tx.send(if stopped() {
                                CastEvent::Stopped
                            } else {
                                CastEvent::Failed(err)
                            });
                            return;
                        }
                    };
                (ready, TorrentSession::Rqbit(rq))
            } else {
                let mut aria2 = match Aria2Session::start() {
                    Ok(a) => a,
                    Err(err) => {
                        let _ = tx.send(if stopped() {
                            CastEvent::Stopped
                        } else {
                            CastEvent::Failed(err)
                        });
                        return;
                    }
                };
                let gid = match aria2.add_input(&input) {
                    Ok(g) => g,
                    Err(err) => {
                        aria2.stop();
                        let _ = tx.send(if stopped() {
                            CastEvent::Stopped
                        } else {
                            CastEvent::Failed(err)
                        });
                        return;
                    }
                };
                let (resolved_gid, meta) =
                    match aria2.wait_metadata(&input, &gid, &stopped, |stats, warn| {
                        let _ = tx.send(CastEvent::TorrentStats(stats.clone()));
                        if let Some(msg) = warn {
                            let _ = tx.send(CastEvent::TorrentWarning(msg.to_string()));
                        }
                    }) {
                        Ok(pair) => pair,
                        Err(err) => {
                            aria2.stop();
                            let _ = tx.send(if stopped() {
                                CastEvent::Stopped
                            } else {
                                CastEvent::Failed(err)
                            });
                            return;
                        }
                    };
                let Some((chosen_idx, skipped_sample)) =
                    pick_torrent_video(&meta, &tx, &events, &stopped)
                else {
                    aria2.stop();
                    let _ = tx.send(CastEvent::Stopped);
                    return;
                };
                let entry = &meta.videos[chosen_idx];
                let _ = tx.send(CastEvent::Step(CastStep::Buffering));
                let ready = match aria2.start_and_buffer(
                    &resolved_gid,
                    entry,
                    &meta.infohash,
                    skipped_sample,
                    &stopped,
                    |stats| {
                        let _ = tx.send(CastEvent::TorrentStats(stats.clone()));
                    },
                ) {
                    Ok(r) => r,
                    Err(err) => {
                        aria2.stop();
                        let _ = tx.send(if stopped() {
                            CastEvent::Stopped
                        } else {
                            CastEvent::Failed(err)
                        });
                        return;
                    }
                };
                (ready, TorrentSession::Aria2(aria2))
            };
            let res = match target {
                OutputTarget::Dlna(device) => CastSession::start_torrent_ready_while(
                    device,
                    ready,
                    torrent_session,
                    choice,
                    |step| {
                        let _ = tx.send(CastEvent::Step(step));
                    },
                    |stats| {
                        let _ = tx.send(CastEvent::TorrentStats(stats));
                    },
                    &stopped,
                ),
                OutputTarget::LocalMpv => CastSession::start_mpv_torrent_ready_while(
                    ready,
                    torrent_session,
                    |step| {
                        let _ = tx.send(CastEvent::Step(step));
                    },
                    |stats| {
                        let _ = tx.send(CastEvent::TorrentStats(stats));
                    },
                    &stopped,
                ),
            };
            let session = match res {
                Ok(s) => s,
                Err(err) => {
                    let _ = tx.send(if stopped() {
                        CastEvent::Stopped
                    } else {
                        CastEvent::Failed(err)
                    });
                    return;
                }
            };
            run_session(session, tx, events, worker_cancel);
        })
    }

    fn spawn(
        cancel: Arc<AtomicBool>,
        run: impl FnOnce(Sender<CastEvent>, Receiver<CastCommand>) + Send + 'static,
    ) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let join = thread::spawn(move || run(event_tx, cmd_rx));
        Self {
            tx: cmd_tx,
            rx: event_rx,
            cancel,
            join: Some(join),
        }
    }

    /// Abort a pending TV connection prompt wait (the worker's HTTP poll
    /// checks the flag every 200 ms) without blocking the caller.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn send(&self, command: CastCommand) -> bool {
        self.tx.send(command).is_ok()
    }

    pub fn try_event(&self) -> Option<CastEvent> {
        match self.rx.try_recv() {
            Ok(event) => Some(event),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(CastEvent::Stopped),
        }
    }

    /// Blocking teardown used by `Drop`: cancel any pending TV wait, request
    /// shutdown and join the worker.
    pub fn shutdown(&mut self) {
        self.cancel();
        let _ = self.tx.send(CastCommand::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for CastWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_session(
    mut session: CastSession,
    tx: Sender<CastEvent>,
    commands: Receiver<CastCommand>,
    cancel: Arc<AtomicBool>,
) {
    let info = session.info().clone();
    let is_local = session.is_local();
    let has_torrent = session.has_torrent();
    let source_text = match &info.source {
        crate::session::Source::Local { path } => path.display().to_string(),
        crate::session::Source::Url { url, .. } => url.clone(),
    };
    let _ = tx.send(CastEvent::Started {
        title: info.title.clone(),
        source_text,
        mode_label: if is_local {
            "mpv"
        } else {
            info.decision.mode.label()
        },
        reason: info.decision.reason.clone(),
        probe: info.probe.clone(),
        decision: info.decision.clone(),
        url: info.url.clone(),
        is_local,
        sub_paths: info.sub_paths.clone(),
    });

    let duration_secs = info.probe.as_ref().and_then(|probe| probe.duration_secs);
    let mut last_progress: Option<media::FfmpegProgress> = None;
    let mut last_snapshot: Option<TransportSnapshot> = None;
    let mut last_refresh = Instant::now();
    let started = Instant::now();
    let poll_interval = if is_local {
        Duration::from_millis(250)
    } else {
        Duration::from_secs(1)
    };
    loop {
        match commands.recv_timeout(Duration::from_millis(150)) {
            Ok(CastCommand::Shutdown) => {
                session.stop();
                let _ = tx.send(CastEvent::Stopped);
                return;
            }
            Ok(CastCommand::Pause) => {
                if let Err(err) = session.pause() {
                    let _ = tx.send(CastEvent::ControlError(err));
                }
                last_refresh = Instant::now();
                push_snapshot(&mut session, &tx);
            }
            Ok(CastCommand::Resume) => {
                if let Err(err) = session.resume() {
                    let _ = tx.send(CastEvent::ControlError(err));
                }
                last_refresh = Instant::now();
                push_snapshot(&mut session, &tx);
            }
            Ok(CastCommand::Seek { seconds, relative }) => {
                if let Err(err) = session.seek(seconds, relative) {
                    let _ = tx.send(CastEvent::ControlError(err));
                }
                last_refresh = Instant::now();
                push_snapshot(&mut session, &tx);
            }
            Ok(CastCommand::Volume(volume)) => {
                if let Err(err) = session.set_volume(volume) {
                    let _ = tx.send(CastEvent::ControlError(err));
                }
                last_refresh = Instant::now();
                push_snapshot(&mut session, &tx);
            }
            Ok(CastCommand::Mute(muted)) => {
                if let Err(err) = session.set_mute(muted) {
                    let _ = tx.send(CastEvent::ControlError(err));
                }
                last_refresh = Instant::now();
                push_snapshot(&mut session, &tx);
            }
            Ok(CastCommand::SetSubtitle(srt_utf8)) => {
                let cancelled = || cancel.load(Ordering::Relaxed);
                let res = session.apply_subtitle(srt_utf8, &cancelled);
                if cancelled() {
                    session.stop();
                    let _ = tx.send(CastEvent::Stopped);
                    return;
                }
                let _ = tx.send(CastEvent::SubtitleApplied(res));
                last_refresh = Instant::now();
                push_snapshot(&mut session, &tx);
            }
            Ok(CastCommand::SetSubDelay(offset_ms)) => {
                if let Err(err) = session.set_sub_delay_ms(offset_ms) {
                    let _ = tx.send(CastEvent::ControlError(err));
                }
            }
            Ok(CastCommand::Refresh) => {
                last_refresh = Instant::now();
                push_snapshot(&mut session, &tx);
            }
            Ok(CastCommand::SelectTorrentFile(_)) => {}
            Err(RecvTimeoutError::Timeout) => {
                if !is_local
                    && !session.has_fetched()
                    && started.elapsed() >= Duration::from_secs(20)
                {
                    fail_and_stop(
                        &mut session,
                        &tx,
                        "TV did not fetch the stream within 20 s".into(),
                    );
                    return;
                }
                if let Some(state) = session.progress() {
                    let changed = last_progress.as_ref() != Some(&state);
                    if changed {
                        let fraction = media::progress_fraction(state.out_time_us, duration_secs);
                        let eta_secs =
                            media::eta_seconds(state.out_time_us, duration_secs, state.speed);
                        last_progress = Some(state.clone());
                        let _ = tx.send(CastEvent::Progress {
                            fraction,
                            speed: state.speed,
                            eta_secs,
                        });
                    }
                }
                if last_refresh.elapsed() >= poll_interval {
                    last_refresh = Instant::now();
                    // A read-only state poll is not a reason to end playback:
                    // LG (and other renderers) can leave SOAP requests
                    // unanswered for a while while a connection prompt is on
                    // screen or the player is starting. Keep the last
                    // snapshot and ask again on the next tick.
                    if let Ok(snapshot) = session.refresh()
                        && (!is_local || last_snapshot.as_ref() != Some(&snapshot))
                    {
                        last_snapshot = Some(snapshot.clone());
                        let _ = tx.send(CastEvent::Snapshot(snapshot));
                    }
                    if is_local && session.is_closed() {
                        let err = session.local_error();
                        session.stop();
                        if let Some(msg) = err
                            && started.elapsed() < Duration::from_secs(2)
                        {
                            let _ = tx.send(CastEvent::Failed(msg));
                        } else {
                            let _ = tx.send(CastEvent::LocalClosed {
                                torrent_cleaned: has_torrent,
                            });
                        }
                        let _ = tx.send(CastEvent::Stopped);
                        return;
                    }
                    if let Some(tstats) = session.torrent_stats() {
                        let _ = tx.send(CastEvent::TorrentStats(tstats));
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                session.stop();
                let _ = tx.send(CastEvent::Stopped);
                return;
            }
        }
    }
}

fn pick_torrent_video(
    meta: &TorrentMetadata,
    tx: &Sender<CastEvent>,
    events: &Receiver<CastCommand>,
    stopped: &dyn Fn() -> bool,
) -> Option<(usize, bool)> {
    let main_videos: Vec<usize> = meta
        .videos
        .iter()
        .enumerate()
        .filter(|(_, v)| !v.is_sample)
        .map(|(i, _)| i)
        .collect();
    if meta.videos.len() == 1 {
        return Some((0, false));
    }
    if main_videos.len() == 1 {
        return Some((main_videos[0], true));
    }
    let _ = tx.send(CastEvent::TorrentPick(meta.clone()));
    loop {
        if stopped() {
            return None;
        }
        match events.recv_timeout(Duration::from_millis(120)) {
            Ok(CastCommand::SelectTorrentFile(idx)) if idx < meta.videos.len() => {
                return Some((idx, false));
            }
            Ok(CastCommand::Shutdown) | Err(RecvTimeoutError::Disconnected) => return None,
            _ => {}
        }
    }
}

fn push_snapshot(session: &mut CastSession, tx: &Sender<CastEvent>) {
    if let Ok(snapshot) = session.refresh() {
        let _ = tx.send(CastEvent::Snapshot(snapshot));
    }
}

fn fail_and_stop(session: &mut CastSession, tx: &Sender<CastEvent>, err: String) {
    session.stop();
    let _ = tx.send(CastEvent::Failed(err));
    let _ = tx.send(CastEvent::Stopped);
}
