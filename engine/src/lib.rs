//! Updates apps that are released on GitHub, as zips or as single programs.
//!
//! The order of an update: [`release`] finds it, [`download`] fetches and checks it, [`archive`] unpacks it beside the app,
//! or [`executable`] puts it there when it's a single program,
//! or [`installer`] runs it when it's an installer, which ends the update,
//! [`plan`] lists every file that will move, [`processes`] closes the app, and [`apply`] moves the files, undoing
//! everything if one of them can't be moved.

pub mod apply;
pub mod archive;
pub mod download;
pub mod error;
pub mod executable;
pub mod installer;
pub mod paths;
pub mod plan;
pub mod processes;
pub mod release;
pub mod version;
pub mod workspace;

pub use error::{EngineError, Result};
