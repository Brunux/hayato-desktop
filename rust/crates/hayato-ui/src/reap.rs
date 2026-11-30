//! Spawning from a long-lived process without leaving zombies.
//!
//! Rust never reaps a dropped [`std::process::Child`]: `let _ = cmd.spawn();`
//! in a resident process (Cassette, `hayato-notify`, Filer) leaves one
//! `<defunct>` entry per spawn until the parent exits. [`spawn_reaped`] hands
//! the child to a short-lived thread that waits for it, so the kernel can free
//! the entry as soon as the child ends.

use std::process::{Child, Command};

/// Waits for `child` on its own thread, so it is reaped when it exits.
pub fn reap(mut child: Child) {
    let _ = std::thread::Builder::new()
        .name("hayato-reap".into())
        .spawn(move || {
            let _ = child.wait();
        });
}

/// `cmd.spawn()` whose child is reaped when it exits. Returns the child's pid.
pub fn spawn_reaped(cmd: &mut Command) -> std::io::Result<u32> {
    let child = cmd.spawn()?;
    let pid = child.id();
    reap(child);
    Ok(pid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// A zombie keeps its `/proc/<pid>` entry (state `Z`) until it is waited
    /// for; a reaped child loses it.
    fn is_zombie_or_alive(pid: u32) -> bool {
        std::fs::metadata(format!("/proc/{pid}")).is_ok()
    }

    #[test]
    fn a_spawned_child_does_not_stay_defunct() {
        let pid = spawn_reaped(&mut Command::new("true")).expect("spawn true");
        let deadline = Instant::now() + Duration::from_secs(5);
        while is_zombie_or_alive(pid) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!is_zombie_or_alive(pid), "child {pid} was never reaped");
    }
}
