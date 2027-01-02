//! Orbit: a spatial workspace for many concurrent terminal sessions.

#[cfg(not(windows))]
compile_error!("Orbit currently targets Windows only.");

pub mod app;
pub mod claude;
pub mod files;
pub mod geometry;
pub mod git;
pub mod icons;
pub mod launch;
pub mod letters;
pub mod markdown;
pub mod model;
pub mod objects;
pub mod persist;
pub mod platform;
pub mod prompts;
pub mod pty;
pub mod recovery;
pub mod settings;
pub mod terminal;
pub mod theme;
pub mod timeline;
pub mod usage;
