//! Canvas objects beside terminals. One file per kind of content.

mod checklist;
pub mod clip;
mod note;
mod store;

pub use checklist::{Checklist, item};
pub use note::{Note, TextSize};
pub use store::{Content, MAX_TEXT, Object, Raw, Text};
