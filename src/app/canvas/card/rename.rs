//! Changing the name of a terminal in its header, after a double click on the name.

use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{Event, Id, Key, PointerButton, Pos2, Rect, Ui, UiBuilder, Vec2, pos2, vec2};

use super::{DOUBLE_CLICK, SAME_PLACE};
use crate::app::App;
use crate::app::canvas::input::Hit;
use crate::app::controls::Field;
use crate::model::Session;
use crate::theme::{icon, space};

/// Room for a name in a narrow card. The field may then reach over its edge.
const WIDTH: f32 = 180.0;

#[derive(Default)]
pub(in crate::app::canvas) struct Rename {
    second: Option<Second>,
    edited: Option<Edited>,
}

/// Where the next press is the second one of a double click. The canvas leaves such a press alone, so it
/// does not focus the card, and moves it only once the pointer has left the place.
struct Second {
    id: String,
    place: Rect,
    /// Where the button went down.
    held: Option<Pos2>,
}

struct Edited {
    id: String,
    name: String,
    /// The field has had the keyboard.
    ready: bool,
    /// Drawn in this frame.
    drawn: bool,
}

impl App {
    /// Draws a field over the name while it is changed, and tells whether it did. `name` is where the name
    /// is, `right` where the field may end.
    pub(super) fn rename_here(&mut self, ui: &mut Ui, s: &Session, name: Rect, right: f32) -> bool {
        if self.double_clicked(ui, s, name) {
            let (id, name) = (s.id.clone(), s.name.clone());
            self.canvas.rename.edited = Some(Edited { id, name, ready: false, drawn: false });
        }
        let Some(mut edited) = self.canvas.rename.edited.take_if(|e| e.id == s.id) else { return false };
        let left = name.left() - space::XS;
        let size = vec2((right - left).max(WIDTH), icon::HIT);
        let place = Rect::from_min_size(pos2(left, name.center().y - size.y / 2.0), size);
        let field = ui.scope_builder(UiBuilder::new().scope_id(Id::unique("rename")).max_rect(place), |ui| {
            Field::new(&mut edited.name).width(size.x).show(ui)
        });
        let field = field.inner;
        self.canvas.buttons.push(field.rect);
        if !edited.ready {
            // After the field was drawn: the click that opens it would take the keyboard away again.
            field.request_focus();
            // A new state: the old one could undo to the name of another terminal.
            let mut state = TextEditState::default();
            let all = CCursorRange::two(CCursor::new(0), CCursor::new(edited.name.chars().count()));
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), field.id);
            edited.ready = true;
        } else if !ui.memory(|m| m.has_focus(field.id)) {
            // Enter, a click elsewhere or another control accept. Another window does not, or the rest of
            // the name would go to the program: `Response::has_focus` is also false then.
            if !ui.input(|i| i.key_pressed(Key::Escape)) {
                self.rename_session(&s.id, &edited.name);
            }
            ui.ctx().request_repaint();
            return true;
        }
        edited.drawn = true;
        self.canvas.rename.edited = Some(edited);
        true
    }

    /// Whether a double click on the name ended in this frame. Not when it is pressed: egui takes the
    /// keyboard from a field when a click elsewhere ends.
    fn double_clicked(&mut self, ui: &Ui, s: &Session, name: Rect) -> bool {
        let second = self.canvas.rename.second.take_if(|n| n.id == s.id);
        if let Some(mut n) = second {
            // Where the button went down or up, not where the pointer is at the end of the frame.
            let near = |down: bool| {
                let event = |e: &Event| match e {
                    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers }
                        if *pressed == down =>
                    {
                        Some(Some(*pos).filter(|p| modifiers.is_none() && n.place.contains(*p)))
                    }
                    _ => None,
                };
                ui.input(|i| i.events.iter().rev().find_map(event))
            };
            let (pressed, released) = (near(true).flatten(), near(false));
            n.held = n.held.or(pressed);
            if let Some(from) = n.held {
                if released.is_none() && ui.input(|i| i.pointer.primary_down()) {
                    if ui.input(|i| i.pointer.latest_pos()).is_none_or(|p| n.place.contains(p)) {
                        self.canvas.rename.second = Some(n);
                    } else {
                        self.canvas.clicks = None;
                        self.drag_from(&n.id, from);
                        // The pointer may rest where it is now.
                        self.ctx.request_repaint();
                    }
                    return false;
                }
                self.canvas.clicks = None;
                return released.flatten().is_some();
            }
        }
        if let Some((since, at, 1)) = self.canvas.clicks
            && let Some(rest) = DOUBLE_CLICK.checked_sub(since.elapsed())
            && ui.input(|i| i.modifiers.is_none())
            && name.contains(at)
            && ui.ctx().layer_id_at(at) == Some(ui.layer_id())
            && matches!(self.hit(at), Hit::Header(id) if id == s.id)
        {
            let place = Rect::from_center_size(at, Vec2::splat(2.0 * SAME_PLACE)).intersect(name);
            self.canvas.buttons.push(place);
            self.canvas.rename.second = Some(Second { id: s.id.clone(), place, held: None });
            // Afterwards the name can be dragged again, even if the pointer has not moved.
            ui.ctx().request_repaint_after(rest);
        }
        false
    }

    /// Accepts a name whose card is no longer drawn with a header. Called once all cards are.
    pub(in crate::app::canvas) fn end_hidden_rename(&mut self) {
        if let Some(e) = self.canvas.rename.edited.take_if(|e| !std::mem::take(&mut e.drawn)) {
            self.rename_session(&e.id, &e.name);
        }
    }
}
