//! cctop as a library, so integration tests (notably `tests/privacy.rs`) can
//! drive the same code paths the binary uses, including rendering a UI frame.

pub mod account;
pub mod config_dir;
pub mod doctor;
pub mod format;
pub mod launch;
pub mod output;
pub mod registry;
pub mod snapshot;
pub mod transcript;
pub mod ui;
pub mod window;
