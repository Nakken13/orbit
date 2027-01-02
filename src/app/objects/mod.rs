//! Canvas objects on the screen. One file per kind of content.

mod board;
mod checklist;
mod document;
mod editing;
mod link;
mod note;
mod snippet;
mod unknown;
mod zoomed;

use eframe::egui::{Id, Painter, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use super::App;
use super::controls::Button;
use crate::geometry::Point;
use crate::icons::Icon;
use crate::objects::{Content, Object, TextSize};
use crate::settings::Action;
use crate::theme::space;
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
    /// The edit is over. Returns the content when it has to change once more.
    fn finish(&mut self) -> Option<Content> {
        None
    }

    /// What the last frame asks of the window, beyond its own object: run with the id of that object.
    fn act(&mut self) -> Option<Act> {
        None
    }

    /// Draws in `r`, on the screen, the control that has the keyboard, under the name `id`. Returns
    /// the content when it has changed, or why a change was refused.
    fn show(&mut self, ui: &mut Ui, id: Id, r: Rect, zoom: f32) -> Result<Option<Content>, &'static str>;
}

pub(super) type Act = Box<dyn FnOnce(&mut App, &str)>;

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
    Offer { label: "Kanban board", bar: None, make: App::create_board },
    Offer { label: "Document", bar: None, make: App::create_document },
    Offer { label: "Markdown file…", bar: None, make: App::pick_document },
    Offer { label: "Code snippet", bar: None, make: App::create_snippet },
    Offer { label: "Web link", bar: None, make: App::create_link },
    Offer { label: "File reference…", bar: None, make: App::pick_file_reference },
    Offer { label: "Folder reference…", bar: None, make: App::pick_folder_reference },
    Offer { label: "Empty group", bar: None, make: App::create_group },
];

/// Whether a card of small letters can be read, and has its controls.
fn full(r: Rect, zoom: f32) -> bool {
    note::level(TextSize::Small, r.width(), zoom) == note::Level::Full
}

/// A small button over the top right corner of an object, `place` from the right.
fn corner(ui: &mut Ui, app: &mut App, r: Rect, place: usize, button: Button<'_>) -> bool {
    const SIDE: f32 = 28.0;
    let at = pos2(r.right() - space::XS - (place + 1) as f32 * SIDE, r.top() + space::XS);
    let area = Rect::from_min_size(at, vec2(SIDE, SIDE));
    if !r.contains_rect(area) {
        return false;
    }
    app.canvas.buttons.push(area);
    let mut over = ui.new_child(UiBuilder::new().max_rect(area).sense(Sense::hover()));
    button.show(&mut over).clicked()
}

pub(super) fn face(content: &Content) -> &dyn Face {
    match content {
        Content::Text(note) => note,
        Content::Checklist(list) => list,
        Content::Document(doc) => doc,
        Content::Snippet(snippet) => snippet,
        Content::Link(link) => link,
        Content::Board(board) => board,
        Content::Unknown(raw) => raw,
    }
}

impl App {
    /// The controls that only the object under the pointer shows.
    pub(in crate::app) fn object_pointed(&mut self, ui: &mut Ui, o: &Object, r: Rect, zoom: f32) {
        self.check_pointed(ui, o, r, zoom);
        self.link_pointed(ui, o, r, zoom);
        self.snippet_pointed(ui, o, r, zoom);
        self.link_card_pointed(ui, o, r, zoom);
        self.board_pointed(ui, o, r, zoom);
    }
}
