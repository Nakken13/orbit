//! Canvas objects beside terminals. One file per kind of content.

pub mod clip;
mod store;

pub use store::{Content, MAX_TEXT, Object, Raw, Text};
