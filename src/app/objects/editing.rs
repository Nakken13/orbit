//! The object that is edited in place. There is one at most, and never beside an active terminal.

use eframe::egui::text_edit::TextEditState;
use eframe::egui::{Id, InputState, Rect, Ui};

use super::{Editor, TOO_LONG, face};
use crate::app::App;
use crate::geometry::Point;
use crate::objects::{Content, Note, Object, Text};

/// World size of a new note.
const NOTE: (f64, f64) = (240.0, 160.0);
/// Color of the paper of a new note.
const PAPER: u8 = 2;

pub(in crate::app) struct Editing {
    pub(in crate::app) id: String,
    editor: Box<dyn Editor>,
    /// To go back to in one step, whatever is typed.
    before: Object,
    /// Until the button of the click that began the edit is up: egui takes that click for one beside
    /// the control, which would lose the keyboard.
    starting: bool,
}

/// The control that has the keyboard during an edit.
fn field() -> Id {
    Id::unique("edited object")
}

impl App {
    pub(in crate::app) fn can_edit(&self, id: &str) -> bool {
        self.doc.current().object(id).is_some_and(|o| face(&o.content).editor().is_some())
    }

    /// An empty note at a free place near `at`, ready to be written.
    pub(in crate::app) fn create_note(&mut self, at: Point) {
        self.write_new(Some(PAPER), at);
    }

    /// The same without paper.
    pub(in crate::app) fn create_text(&mut self, at: Point) {
        self.write_new(None, at);
    }

    fn write_new(&mut self, accent: Option<u8>, at: Point) {
        let Some(id) = self.place_text("", accent, at) else { return };
        self.begin_edit(&id);
    }

    /// `None` when the text is too long for one object.
    fn place_text(&mut self, text: &str, accent: Option<u8>, at: Point) -> Option<String> {
        let note = Note { accent, ..Text::new(text)?.into() };
        let o = Object::new(Content::Text(note), self.doc.current().free_slot(NOTE, at));
        let id = o.id.clone();
        self.add_objects(vec![o]);
        Some(id)
    }

    /// Makes a note of a text from the clipboard, near `at`. It is selected and not edited: a shortcut
    /// that is pressed next is for the canvas.
    pub(in crate::app) fn paste_note(&mut self, text: &str, at: Point) {
        let text = text.replace("\r\n", "\n");
        let Some(id) = self.place_text(&text, Some(PAPER), at) else {
            self.error(TOO_LONG);
            return;
        };
        self.reveal(&id);
        self.select_copies(vec![id]);
    }

    /// Where something new goes that was not asked for at a place.
    pub(in crate::app) fn view_middle(&self) -> Point {
        self.heading().visible(self.view.w, self.view.h).center()
    }

    /// Gives the keyboard to an object. Nothing happens when its kind has nothing to edit.
    pub(in crate::app) fn begin_edit(&mut self, id: &str) {
        if self.editing.as_ref().is_some_and(|e| e.id == id) {
            return;
        }
        self.end_edit();
        let Some(before) = self.doc.current().object(id).cloned() else { return };
        let Some(editor) = face(&before.content).editor() else { return };
        self.active = None;
        self.select_only(id);
        self.raise(id);
        self.reveal(id);
        self.ctx.memory_mut(|m| m.request_focus(field()));
        self.editing = Some(Editing { id: id.to_owned(), editor, before, starting: true });
    }

    /// Takes the keyboard back from the edited object, and records what was typed as one step.
    pub(in crate::app) fn end_edit(&mut self) {
        let Some(e) = self.editing.take() else { return };
        self.ctx.memory_mut(|m| m.surrender_focus(field()));
        // The next object must not undo into the text of this one.
        self.ctx.data_mut(|d| d.remove::<TextEditState>(field()));
        let w = self.doc.current_mut();
        let Some(o) = w.object_mut(&e.id).filter(|o| o.content != e.before.content) else { return };
        // Only the content: its frame may have changed meanwhile, in a step of its own.
        let now = (std::mem::replace(&mut o.content, e.before.content), o.changed);
        o.changed = e.before.changed;
        let before = w.layout();
        if let Some(o) = w.object_mut(&e.id) {
            (o.content, o.changed) = now;
        }
        self.record(before);
    }

    /// Draws the edited object. The edit is over once its control has lost the keyboard.
    pub(in crate::app) fn show_editor(&mut self, ui: &mut Ui, r: Rect, zoom: f32) {
        let Some(e) = &mut self.editing else { return };
        let starting = e.starting;
        let pointer = |i: &InputState| i.pointer.any_down() || i.pointer.any_released();
        e.starting &= ui.input(pointer);
        match e.editor.show(ui, field(), r, zoom) {
            Ok(None) => {}
            Ok(Some(content)) => {
                if let Some(o) = self.doc.current_mut().object_mut(&e.id) {
                    o.set_content(content);
                }
                self.touch();
            }
            Err(why) => self.error(why),
        }
        if starting {
            ui.memory_mut(|m| m.request_focus(field()));
        } else if !ui.memory(|m| m.has_focus(field())) {
            self.end_edit();
        }
    }
}
