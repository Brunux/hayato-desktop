//! **Hayato Software** (`hayato software` / `hayato-software`): curated app
//! catalog, apt/dpkg package manager, [`pkg_guard`] safety gate, and disk
//! cleanup (`clean`).

pub mod clean;
pub mod pkg;
pub mod pkg_guard;
pub mod software;

pub use software::{SoftwareScreen, Tab};
