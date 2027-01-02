//! Canvas objects beside terminals. One file per kind of content.

mod checklist;
pub mod clip;
mod document;
pub mod link;
mod note;
mod snippet;
mod store;

pub use checklist::{Checklist, item};
pub use document::{Document, MAX_FILE, read};
pub use link::Link;
pub use note::{Note, TextSize};
pub use snippet::Snippet;
pub use store::{Content, MAX_TEXT, Object, Raw, Text};
