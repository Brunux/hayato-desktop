//! The long-lived cast worker used by the Studio screen.
//!
//! One thread owns the [`CastSession`], reports progress and polled TV state
//! over an `mpsc` channel, and runs the single teardown path when told to
//! stop or when the handle is dropped.

use std::path::PathBuf;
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
    Failed(String),
    Stopped,
}

pub struct CastWorker {
    tx: Sender<CastCommand>,
    rx: Receiver<CastEvent>,
    join: Option<JoinHandle<()>>,
}

impl CastWorker {
    pub fn start_local(device: Device, path: PathBuf, choice: ModeChoice) -> Self {
        Self::spawn(move |tx, events| {
            let session = match CastSession::start_local(device, &path, choice, |step| {
                let _ = tx.send(CastEvent::Step(step));
            }) {
                Ok(session) => session,
                Err(err) => {
                    let _ = tx.send(CastEvent::Failed(err));
                    return;
                }
            };
            run_session(session, tx, events);
        })
    }

    pub fn start_url(device: Device, url: String, proxy: bool) -> Self {
        Self::spawn(move |tx, events| {
            let session = match CastSession::start_url(device, &url, proxy, |step| {
                let _ = tx.send(CastEvent::Step(step));
            }) {
                Ok(session) => session,
                Err(err) => {
                    let _ = tx.send(CastEvent::Failed(err));
                    return;
                }
            };
            run_session(session, tx, events);
        })
    }

    fn spawn(run: impl FnOnce(Sender<CastEvent>, Receiver<CastCommand>) + Send + 'static) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let join = thread::spawn(move || run(event_tx, cmd_rx));
        Self {
            tx: cmd_tx,
            rx: event_rx,
            join: Some(join),
        }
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

    /// Blocking teardown used by `Drop`: request shutdown and join the worker.
    pub fn shutdown(&mut self) {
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
    let mut failures = 0u32;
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
                    match session.refresh() {
                        Ok(snapshot) => {
                            failures = 0;
                            let _ = tx.send(CastEvent::Snapshot(snapshot));
                        }
                        Err(err) => {
                            failures += 1;
                            if failures >= 3 {
                                fail_and_stop(&mut session, &tx, err);
                                return;
                            }
                        }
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
