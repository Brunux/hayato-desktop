//! Re-exported shared terminal lifecycle from [`hayato_ui::term`].
//!
//! Single source of truth across `hayato-cli`, `hayato-streaming`, and all
//! future extracted TUI binaries.

pub use hayato_ui::term::{RESTORE, Session, active, restore};
