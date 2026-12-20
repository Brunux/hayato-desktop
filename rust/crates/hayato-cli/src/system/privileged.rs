//! Re-export of [`hayato_ui::privileged`] (single source of truth shared with
//! extracted tool crates such as `hayato-software`), plus [`ensure_flow`] for
//! `hayato-cli` menu flows returning `crate::Failure`.

pub use hayato_ui::privileged::{
    Access, Denial, EX_NOPERM, NEEDS_ADMIN, Outcome, PrivGate, PrivPhase, PrivRequest, Refusal,
    Secret, Verdict, classify, classify_probe, ensure, gated, groups_allow, headless_message,
    probe, refused_task, run, run_cached, start_task, user, verify, verify_in, wipe,
};

/// [`ensure`] for a menu flow that returns `Result<i32, crate::Failure>`:
/// `Ok(true)` to go on, `Ok(false)` when the person cancelled, and the failure
/// card for every other refusal.
pub fn ensure_flow(req: &PrivRequest) -> Result<bool, crate::Failure> {
    match ensure(req) {
        Ok(()) => Ok(true),
        Err(Refusal::Denied(Denial::Cancelled)) => Ok(false),
        Err(refusal) => Err(crate::Failure::new(req.surface.clone(), refusal.message())),
    }
}
