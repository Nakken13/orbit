//! Canvas objects on the screen. One file per kind of content.

mod editing;
mod note;
mod unknown;
mod zoomed;

use eframe::egui::{Id, Painter, Rect, Ui};

use crate::objects::Content;
pub(super) use editing::Editing;
pub(super) use note::TOO_LONG;

/// What a kind of object does on the canvas. The frame, the selection, moves and undo are the same
/// for all of them, and are not its concern.
pub(super) trait Face {
    /// Smallest frame, in world units.
    fn min_size(&self) -> (f64, f64) {
        (80.0, 48.0)
    }

    /// Draws the content in `r`, on the screen, over the background of the frame.
    fn paint(&self, p: &Painter, r: Rect, zoom: f32);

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

pub(super) fn face(content: &Content) -> &dyn Face {
    match content {
        Content::Text(note) => note,
        Content::Unknown(raw) => raw,
    }
}
