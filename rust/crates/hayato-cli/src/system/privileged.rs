//! Root goes through one gate (AGENTS.md invariant 31).
//!
//! Installed systems need a password for sudo; the live image keeps
//! `NOPASSWD` (`/etc/sudoers.d/90-hayato-live`). Suspend, hibernate, reboot and
//! poweroff use logind and never come here. Every other root action:
//!
//! 1. [`probe`]s with `sudo -n true`, which never prompts;
//! 2. when sudo needs a password and a Hayato window owns the terminal, shows
//!    the shared [`PrivGate`] card in place of the body ([`ensure`]). The card
//!    hands the password to [`verify`], which runs `sudo -S -p '' -v` with the
//!    password on stdin and then EOF. That primes sudo's timestamp for this
//!    terminal (sudo's default `timestamp_type=tty`), and nothing else ever sees
//!    the password;
//! 3. runs the command itself unchanged as `sudo -n …` ([`run_cached`], or a
//!    Task whose argv starts with `sudo -n`). A timestamp that expires during a
//!    long task fails with a message instead of hanging.
//!
//! A new `foot` window is a new terminal, so it asks once again; that is
//! sudo's own cache scope, kept on purpose (owner decision Q2).
//!
//! Probes and background polls never prompt: they call [`run_cached`] (or
//! `sudo -n` directly) and show `needs admin` when it fails. A headless run
//! (no window) with a terminal lets sudo ask in its own way; with no terminal
//! it is refused with [`headless_message`] and exit code [`EX_NOPERM`].

use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use hayato_ui::{App, Header, StepState, Task, TaskView};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

pub use hayato_ui::privilege::{
    Access, Denial, PrivGate, PrivPhase, PrivRequest, Secret, Verdict, wipe,
};

/// `EX_NOPERM` from sysexits.h: a headless run that needs root and cannot ask.
pub const EX_NOPERM: i32 = 77;

/// The label a probe or a poll shows beside a value it could not read.
pub const NEEDS_ADMIN: &str = "needs admin";

/// The groups whose members Debian's sudoers lets run commands.
const ADMIN_GROUPS: &[&str] = &["sudo", "admin", "wheel"];

const DEFAULT_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// What a privileged run ended as (headless / CLI entry).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Ran(String),
    /// No window and no terminal: nothing can ask.
    NeedsAdmin,
    Denied(Denial),
    Failed(String),
}

/// Why [`ensure`] did not grant root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Denied(Denial),
    /// The headless sentence, ready for stderr.
    Headless(String),
    Failed(String),
}

impl Refusal {
    /// One sentence for a banner, a status line or a task's result.
    pub fn message(&self) -> String {
        match self {
            Refusal::Denied(why) => why.message(),
            Refusal::Headless(text) => text.clone(),
            Refusal::Failed(text) => format!("{text}. Nothing was changed."),
        }
    }
}

/// So a caller that returns `Result<_, String>` can write `ensure(&req)?`.
impl From<Refusal> for String {
    fn from(refusal: Refusal) -> Self {
        refusal.message()
    }
}

/// The user sudo asks about: the login name, for the card's "Password for".
pub fn user() -> String {
    std::env::var("USER")
        .ok()
        .filter(|u| !u.is_empty())
        .or_else(|| super::out(&["id", "-un"]))
        .unwrap_or_else(|| "this account".to_string())
}

/// Whether `id -Gn` names an admin group. Unknown counts as yes: the check is
/// only a fast path, sudo itself is the authority.
fn in_admin_group() -> bool {
    match super::out(&["id", "-Gn"]) {
        Some(groups) => groups_allow(&groups),
        None => true,
    }
}

/// `id -Gn` output → is any group one that sudoers trusts?
pub fn groups_allow(groups: &str) -> bool {
    groups.split_whitespace().any(|g| ADMIN_GROUPS.contains(&g))
}

/// Can anything ask for a password here: a Hayato window, or a terminal on
/// stdin where sudo can prompt in its own way?
fn can_ask() -> bool {
    crate::term::active() || io::stdin().is_terminal()
}

/// `sudo -n true`: is root available right now, without asking anything?
pub fn probe() -> Access {
    let output = Command::new("sudo")
        .args(["-n", "true"])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output();
    match output {
        Err(_) => Access::NotAllowed,
        Ok(out) if out.status.success() => Access::Ready,
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            match classify_probe(&stderr, in_admin_group()) {
                Access::NeedsPassword if !can_ask() => Access::Headless,
                access => access,
            }
        }
    }
}

/// What `sudo -n true`'s refusal means. Pure, for the fixtures.
pub fn classify_probe(stderr: &str, admin: bool) -> Access {
    if !admin || matches!(classify(stderr), Verdict::NotAllowed) {
        Access::NotAllowed
    } else {
        Access::NeedsPassword
    }
}

/// What sudo's stderr (with `LC_ALL=C`) says about a refused verify.
pub fn classify(stderr: &str) -> Verdict {
    let lower = stderr.to_lowercase();
    if lower.contains("not in the sudoers")
        || lower.contains("may not run sudo")
        || lower.contains("is not allowed to")
    {
        return Verdict::NotAllowed;
    }
    // A locked account also prints "Sorry, try again", so this comes first.
    if lower.contains("account is locked")
        || lower.contains("account locked")
        || lower.contains("faillock")
    {
        return Verdict::Locked;
    }
    if lower.contains("incorrect password")
        || lower.contains("sorry, try again")
        || lower.contains("no password was provided")
    {
        return Verdict::WrongPassword;
    }
    let last = stderr
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("sudo exited without a message");
    Verdict::Failed(last.trim_start_matches("sudo: ").to_string())
}

/// Prime sudo's timestamp with `password`: the one place the password leaves
/// the process, over the stdin pipe of `sudo -S -p '' -v`. The fast path
/// refuses a user in no admin group without running sudo at all.
pub fn verify(secret: Secret) -> Verdict {
    if !in_admin_group() {
        return Verdict::NotAllowed;
    }
    let path = std::env::var("PATH")
        .ok()
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| DEFAULT_PATH.to_string());
    verify_in(secret, &path)
}

/// [`verify`] with an explicit `PATH` and no group check, for the leak test.
///
/// The child's environment is cleared except `PATH` and `LC_ALL=C`, so no
/// `SUDO_ASKPASS` can redirect the prompt; the argv is fixed (no `-A`); stderr
/// is read into memory, classified and dropped, never logged.
pub fn verify_in(secret: Secret, path: &str) -> Verdict {
    let child = Command::new("sudo")
        .args(["-S", "-p", "", "-v"])
        .env_clear()
        .env("PATH", path)
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(error) => return Verdict::Failed(format!("could not run sudo: {error}")),
    };
    if let Some(mut stdin) = child.stdin.take() {
        // One line, then EOF (the drop): sudo never asks a second time.
        let _ = stdin.write_all(secret.expose());
        let _ = stdin.write_all(b"\n");
        let _ = stdin.flush();
    }
    drop(secret);
    match child.wait_with_output() {
        Ok(out) if out.status.success() => Verdict::Granted,
        Ok(out) => classify(&String::from_utf8_lossy(&out.stderr)),
        Err(error) => Verdict::Failed(format!("sudo did not finish: {error}")),
    }
}

/// A step that needs root, through the primed timestamp: `sudo -n` + `argv`.
/// It never prompts. Without a timestamp the error says how to get one.
pub fn run_cached(argv: &[&str]) -> Result<String, String> {
    let mut line = vec!["sudo", "-n"];
    line.extend_from_slice(argv);
    super::checked(&line).map_err(|error| {
        if error.contains("a password is required") {
            "administrator rights are needed: confirm the admin password in a Hayato window, or run it with sudo in a terminal".to_string()
        } else {
            error
        }
    })
}

/// The stderr sentence for a headless run that cannot ask.
pub fn headless_message(action: &str) -> String {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args = if args.is_empty() {
        "…".to_string()
    } else {
        args.join(" ")
    };
    format!(
        "hayato: {action} needs administrator rights. Run it in a terminal, or: sudo hayato {args}"
    )
}

/// Make sure root is available for `req`, asking at most once.
///
/// Call it on the UI thread, before the action starts (never from an
/// `ActionRunner` closure): in a window it shows the shared card on this
/// terminal; in a plain terminal it lets `sudo -v` ask there; with neither it
/// refuses with the headless sentence.
pub fn ensure(req: &PrivRequest) -> Result<(), Refusal> {
    match probe() {
        Access::Ready => Ok(()),
        Access::Headless => Err(Refusal::Headless(headless_message(&req.action))),
        Access::NotAllowed => {
            if crate::term::active() {
                let gate = PrivGate::denied(req.clone(), user(), Denial::NotAllowed, verify);
                let _ = run_gate(gate);
            }
            Err(Refusal::Denied(Denial::NotAllowed))
        }
        Access::NeedsPassword => {
            if crate::term::active() {
                run_gate(PrivGate::ask(req.clone(), user(), verify))
            } else {
                // A plain shell: sudo asks on the terminal in its own way.
                let status = Command::new("sudo").arg("-v").status();
                match status {
                    Ok(status) if status.success() => Ok(()),
                    Ok(_) => Err(Refusal::Failed("sudo did not accept the password".into())),
                    Err(error) => Err(Refusal::Failed(format!("could not run sudo: {error}"))),
                }
            }
        }
    }
}

/// Show the card on the window's terminal until it is granted or refused.
///
/// The host screen is paused inside its own key handler or between two
/// screens, so the card runs its own [`App`] on the same tty and the same
/// crossterm event queue; afterwards the host repaints every cell
/// ([`hayato_ui::request_full_redraw`]). Ctrl+C on the card closes the window,
/// as it does everywhere (Navigation §4).
fn run_gate(mut gate: PrivGate) -> Result<(), Refusal> {
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))
        .map_err(|e| Refusal::Failed(format!("the terminal stopped answering: {e}")))?;
    let _ = terminal.clear();
    let result = App::new(Header::new("Hayato"))
        .screen(&mut gate)
        .run(&mut terminal);
    hayato_ui::request_full_redraw();
    if let Err(error) = result {
        return Err(Refusal::Failed(format!(
            "the terminal stopped answering: {error}"
        )));
    }
    if gate.is_granted() {
        return Ok(());
    }
    if let Some(why) = gate.denial() {
        return Err(Refusal::Denied(why.clone()));
    }
    // Neither granted nor refused: the card was closed with Ctrl+C.
    drop(gate);
    crate::term::restore();
    std::process::exit(hayato_ui::app::exit::ESCAPE);
}

/// [`ensure`], then [`run_cached`]: the one-call form for a blocking site on
/// the UI thread. A refusal becomes its sentence.
pub fn gated(req: &PrivRequest, argv: &[&str]) -> Result<String, String> {
    ensure(req)?;
    run_cached(argv)
}

/// [`ensure`] for a menu flow that returns `Result<i32, Failure>`: `Ok(true)`
/// to go on, `Ok(false)` when the person cancelled (the flow just returns),
/// and the failure card for every other refusal.
pub fn ensure_flow(req: &PrivRequest) -> Result<bool, crate::Failure> {
    match ensure(req) {
        Ok(()) => Ok(true),
        Err(Refusal::Denied(Denial::Cancelled)) => Ok(false),
        Err(refusal) => Err(crate::Failure::new(req.surface.clone(), refusal.message())),
    }
}

/// Headless / CLI entry: ensure root for `req`, then run `argv` through the
/// primed timestamp.
pub fn run(argv: &[&str], req: &PrivRequest) -> Outcome {
    match ensure(req) {
        Ok(()) => match run_cached(argv) {
            Ok(out) => Outcome::Ran(out),
            Err(error) => Outcome::Failed(error),
        },
        Err(Refusal::Denied(why)) => Outcome::Denied(why),
        Err(Refusal::Headless(text)) => {
            eprintln!("{text}");
            Outcome::NeedsAdmin
        }
        Err(Refusal::Failed(text)) => Outcome::Failed(text),
    }
}

/// Start a TaskView whose steps run as `sudo -n …`, after the gate.
///
/// The same arguments as [`Task::start_steps`]. When the gate refuses, the
/// view shows an amber outcome card (every step skipped, the refusal as its
/// result) instead of running anything, so the host's own "back" path is
/// unchanged.
pub fn start_task(
    req: &PrivRequest,
    id: impl Into<String>,
    title: impl Into<String>,
    step_labels: Vec<String>,
    stoppable: bool,
    commands: Vec<Vec<String>>,
) -> io::Result<TaskView> {
    let id = id.into();
    let title = title.into();
    match ensure(req) {
        Ok(()) => Task::start_steps(id, title, step_labels, stoppable, commands).map(TaskView::new),
        Err(refusal) => Ok(TaskView::new(refused_task(
            id,
            title,
            step_labels,
            &refusal.message(),
        ))),
    }
}

/// A task that never started: every step skipped, `Stopped`, and the reason.
/// Nothing is written to disk.
pub fn refused_task(id: String, title: String, step_labels: Vec<String>, why: &str) -> Task {
    let state_dir: PathBuf = hayato_ui::runtime::runtime_dir().join("hayato");
    let mut task = Task::new(id, title, state_dir);
    for label in step_labels {
        let index = task.add_step(label);
        task.set_step_state(index, StepState::Skipped);
    }
    task.state = hayato_ui::TaskState::Stopped;
    task.result = Some(why.to_string());
    task
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_reads_real_sudo_and_faillock_lines() {
        // sudo 1.9 with one line on stdin and then EOF.
        let wrong = "Sorry, try again.\nsudo: no password was provided\nsudo: 1 incorrect password attempt\n";
        assert_eq!(classify(wrong), Verdict::WrongPassword);
        // pam_faillock deny=3.
        let locked = "The account is locked due to 3 failed logins.\n(1 minute left to unlock)\nSorry, try again.\nsudo: 1 incorrect password attempt\n";
        assert_eq!(classify(locked), Verdict::Locked);
        let faillock = "sudo: pam_faillock(sudo:auth): Consecutive login failures for user bob account temporarily locked\n";
        assert_eq!(classify(faillock), Verdict::Locked);
        assert_eq!(
            classify("bob is not in the sudoers file.\n"),
            Verdict::NotAllowed
        );
        assert_eq!(
            classify("Sorry, user bob may not run sudo on hayato.\n"),
            Verdict::NotAllowed
        );
        assert_eq!(
            classify("sudo: unable to open audit system: Permission denied\n"),
            Verdict::Failed("unable to open audit system: Permission denied".into())
        );
    }

    #[test]
    fn the_probe_never_offers_a_prompt_to_a_non_admin() {
        let required = "sudo: a password is required\n";
        assert_eq!(classify_probe(required, true), Access::NeedsPassword);
        assert_eq!(classify_probe(required, false), Access::NotAllowed);
        assert!(groups_allow("brunux sudo video audio"));
        assert!(groups_allow("wheel"));
        assert!(!groups_allow("brunux video sudoers"));
    }

    #[test]
    fn a_refusal_reads_as_one_sentence() {
        assert_eq!(
            Refusal::Denied(Denial::Cancelled).message(),
            "Cancelled. Nothing was changed."
        );
        let text: String = Refusal::Failed("sudo did not accept the password".into()).into();
        assert_eq!(
            text,
            "sudo did not accept the password. Nothing was changed."
        );
    }

    #[test]
    fn a_refused_task_runs_nothing_and_says_why() {
        let task = refused_task(
            "t".into(),
            "Install vlc".into(),
            vec!["apt-get install vlc".into()],
            "Cancelled. Nothing was changed.",
        );
        assert_eq!(task.state, hayato_ui::TaskState::Stopped);
        assert_eq!(task.steps[0].state, StepState::Skipped);
        assert!(!task.owns_child());
        assert_eq!(
            task.result.as_deref(),
            Some("Cancelled. Nothing was changed.")
        );
    }
}
