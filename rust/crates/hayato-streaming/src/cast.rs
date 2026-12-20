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
use crate::session::{CastSession, CastStep, TransportSnapshot};
use crate::ssdp::Device;

#[derive(Clone, Debug)]
pub enum CastCommand {
    Pause,
    Resume,
    Seek { seconds: i64, relative: bool },
    Volume(u32),
    Mute(bool),
    SetSubtitle(Option<String>),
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
    },
    Snapshot(TransportSnapshot),
    /// ffmpeg stream progress from `-progress pipe:2`.
    Progress {
        fraction: Option<f64>,
        speed: Option<f64>,
        eta_secs: Option<u64>,
    },
    SubtitleApplied(Result<(), String>),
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
    pub fn start_local(device: Device, path: PathBuf, choice: ModeChoice) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        Self::spawn(cancel, move |tx, events| {
            let stopped = {
                let flag = Arc::clone(&worker_cancel);
                move || flag.load(Ordering::Relaxed)
            };
            let session = match CastSession::start_local_while(
                device,
                &path,
                choice,
                |step| {
                    let _ = tx.send(CastEvent::Step(step));
                },
                &stopped,
            ) {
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
            run_session(session, tx, events);
        })
    }

    pub fn start_url(device: Device, url: String, proxy: bool) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        Self::spawn(cancel, move |tx, events| {
            let stopped = {
                let flag = Arc::clone(&worker_cancel);
                move || flag.load(Ordering::Relaxed)
            };
            let session = match CastSession::start_url_while(
                device,
                &url,
                proxy,
                |step| {
                    let _ = tx.send(CastEvent::Step(step));
                },
                &stopped,
            ) {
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
            run_session(session, tx, events);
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

fn run_session(mut session: CastSession, tx: Sender<CastEvent>, commands: Receiver<CastCommand>) {
    let info = session.info().clone();
    let source_text = match &info.source {
        crate::session::Source::Local { path } => path.display().to_string(),
        crate::session::Source::Url { url, .. } => url.clone(),
    };
    let _ = tx.send(CastEvent::Started {
        title: info.title.clone(),
        source_text,
        mode_label: info.decision.mode.label(),
        reason: info.decision.reason.clone(),
        probe: info.probe.clone(),
        decision: info.decision.clone(),
        url: info.url.clone(),
    });

    let duration_secs = info.probe.as_ref().and_then(|probe| probe.duration_secs);
    let mut last_progress: Option<media::FfmpegProgress> = None;
    let mut last_refresh = Instant::now();
    let started = Instant::now();
    loop {
        match commands.recv_timeout(Duration::from_millis(150)) {
            Ok(CastCommand::Shutdown) => {
                session.stop();
                let _ = tx.send(CastEvent::Stopped);
                return;
            }
            Ok(CastCommand::Pause) => {
                if let Err(err) = session.pause() {
                    fail_and_stop(&mut session, &tx, err);
                    return;
                }
                last_refresh = Instant::now();
                push_snapshot(&session, &tx);
            }
            Ok(CastCommand::Resume) => {
                if let Err(err) = session.resume() {
                    fail_and_stop(&mut session, &tx, err);
                    return;
                }
                last_refresh = Instant::now();
                push_snapshot(&session, &tx);
            }
            Ok(CastCommand::Seek { seconds, relative }) => {
                if let Err(err) = session.seek(seconds, relative) {
                    fail_and_stop(&mut session, &tx, err);
                    return;
                }
                last_refresh = Instant::now();
                push_snapshot(&session, &tx);
            }
            Ok(CastCommand::Volume(volume)) => {
                if let Err(err) = session.set_volume(volume) {
                    fail_and_stop(&mut session, &tx, err);
                    return;
                }
                last_refresh = Instant::now();
                push_snapshot(&session, &tx);
            }
            Ok(CastCommand::Mute(muted)) => {
                if let Err(err) = session.set_mute(muted) {
                    fail_and_stop(&mut session, &tx, err);
                    return;
                }
                last_refresh = Instant::now();
                push_snapshot(&session, &tx);
            }
            Ok(CastCommand::SetSubtitle(srt_utf8)) => {
                let res = session.apply_subtitle(srt_utf8, &|| false);
                let _ = tx.send(CastEvent::SubtitleApplied(res));
                last_refresh = Instant::now();
                push_snapshot(&session, &tx);
            }
            Ok(CastCommand::Refresh) => {
                last_refresh = Instant::now();
                push_snapshot(&session, &tx);
            }
            Err(RecvTimeoutError::Timeout) => {
                if !session.has_fetched() && started.elapsed() >= Duration::from_secs(20) {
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
                if last_refresh.elapsed() >= Duration::from_secs(1) {
                    last_refresh = Instant::now();
                    // A read-only state poll is not a reason to end playback:
                    // LG (and other renderers) can leave SOAP requests
                    // unanswered for a while while a connection prompt is on
                    // screen or the player is starting. Keep the last
                    // snapshot and ask again on the next tick.
                    if let Ok(snapshot) = session.refresh() {
                        let _ = tx.send(CastEvent::Snapshot(snapshot));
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

fn push_snapshot(session: &CastSession, tx: &Sender<CastEvent>) {
    if let Ok(snapshot) = session.refresh() {
        let _ = tx.send(CastEvent::Snapshot(snapshot));
    }
}

fn fail_and_stop(session: &mut CastSession, tx: &Sender<CastEvent>, err: String) {
    session.stop();
    let _ = tx.send(CastEvent::Failed(err));
    let _ = tx.send(CastEvent::Stopped);
}
