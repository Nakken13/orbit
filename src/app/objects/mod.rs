//! Canvas objects on the screen. One file per kind of content.

mod checklist;
mod document;
mod editing;
mod note;
mod unknown;
mod zoomed;

use eframe::egui::{Id, Painter, Rect, Ui};

use super::App;
use crate::geometry::Point;
use crate::icons::Icon;
use crate::objects::Content;
use crate::settings::Action;
pub(super) use editing::Editing;

/// What a kind of object does on the canvas. The frame, the selection, moves and undo are the same
/// for all of them, and are not its concern.
pub(super) trait Face {
    /// Smallest frame, in world units.
    fn min_size(&self) -> (f64, f64) {
        (80.0, 48.0)
    }

    /// Draws the content in `r`, on the screen, over the background of the frame.
    fn paint(&self, p: &Painter, r: Rect, zoom: f32);

    /// Whether `editor` gives one. Asked in every frame, and an editor copies the text.
    fn editable(&self) -> bool {
        false
    }

    /// Starts an edit in place. `None` when there is nothing to edit.
    fn editor(&self) -> Option<Box<dyn Editor>> {
        None
    }
}

/// An edit in place. It lives as long as its object has the keyboard, and all it returns between its
/// first and its last frame is one step to undo.
pub(super) trait Editor {
    /// Draws in `r`, on the screen, the control that has the keyboard, under the name `id`. Returns
    /// the content when it has changed, or why a change was refused.
    fn show(&mut self, ui: &mut Ui, id: Id, r: Rect, zoom: f32) -> Result<Option<Content>, &'static str>;
}

/// Something that the user can make on the canvas beside terminals. A kind adds its line to `OFFERS`, and
/// the toolbar and the menu of a double click show it.
pub(super) struct Offer {
    pub label: &'static str,
    /// Its place in the toolbar itself. The others are in the menu at the end of it.
    pub bar: Option<(Icon, Action)>,
    pub make: fn(&mut App, Point),
}

pub(super) const OFFERS: &[Offer] = &[
    Offer { label: "Note", bar: Some((Icon::Note, Action::NewNote)), make: App::create_note },
    Offer { label: "Text", bar: None, make: App::create_text },
    Offer { label: "Checklist", bar: None, make: App::create_checklist },
    Offer { label: "Document", bar: None, make: App::create_document },
    Offer { label: "Markdown file…", bar: None, make: App::pick_document },
    Offer { label: "Empty group", bar: None, make: App::create_group },
];

pub(super) fn face(content: &Content) -> &dyn Face {
    match content {
        Content::Text(note) => note,
        Content::Checklist(list) => list,
        Content::Document(doc) => doc,
        Content::Unknown(raw) => raw,
    }
}
