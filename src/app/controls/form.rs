//! Parts of a form, with the common rules for the keyboard.

use eframe::egui::{
    Align, Context, Event, Id, InputState, Key, Layout, Popup, Response, RichText, Ui, Vec2, vec2,
};

use super::{Blocked, Button, DIALOG_BUTTON, Field, checkbox};
use crate::app::widgets::hint;
use crate::theme::{self, icon, space};

/// Column of the labels before the fields.
pub const LABEL: Vec2 = vec2(96.0, icon::HIT);

pub fn field(ui: &mut Ui, label: &str, content: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(LABEL, Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(LABEL.x);
            ui.label(RichText::new(label).color(theme::SECONDARY));
        });
        content(ui);
    });
}

/// Checkbox with its explanation, as one row of a list.
pub fn option(ui: &mut Ui, value: &mut bool, label: &str, why: &str, blocked: Blocked<'_>) -> Response {
    ui.scope(|ui| {
        let r = checkbox(ui, value, label, blocked);
        if !why.is_empty() {
            hint(ui, why);
        }
        r
    })
    .inner
}

/// Buttons at the end, from right to left.
pub fn actions(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    ui.add_space(space::M);
    // With a height of its own: egui would center the buttons in the height that the dialog had in the
    // last frame, and the dialog would never get lower.
    let room = vec2(ui.available_width(), DIALOG_BUTTON.y);
    ui.allocate_ui_with_layout(room, Layout::right_to_left(Align::Center), content);
}

fn taken() -> Id {
    Id::unique("autofocus")
}

/// Text field that takes the keyboard when its dialog opens.
pub fn autofocus(ui: &mut Ui, field: Field<'_>) -> Response {
    let r = field.show(ui);
    if ui.data(|d| d.get_temp::<bool>(taken())).is_none() {
        r.request_focus();
        ui.data_mut(|d| d.insert_temp(taken(), true));
    }
    r
}

/// Lets the field of `autofocus` take the keyboard again.
pub fn refocus(ctx: &Context) {
    ctx.data_mut(|d| d.remove::<bool>(taken()));
}

/// For a dialog that starts or ends: no control of the one before keeps the keyboard. The next one may
/// have another control in the same place, which egui would take for the same.
pub fn let_go(ctx: &Context) {
    refocus(ctx);
    ctx.memory_mut(|m| m.stop_text_input());
}

/// Whether Enter was pressed. A key that is only still down does not count: it was pressed for what
/// was there before.
pub fn was_enter(input: &InputState) -> bool {
    input.events.iter().any(is_enter)
}

pub fn is_enter(e: &Event) -> bool {
    matches!(e, Event::Key { key: Key::Enter, pressed: true, repeat: false, modifiers, .. }
        if modifiers.is_none())
}

/// Main button, which Enter also presses unless a control has the keyboard or a list is open. A field
/// of one line lets go of the keyboard at Enter.
pub fn answer(ui: &mut Ui, label: &str, blocked: Blocked<'_>) -> bool {
    let clicked = Button::main(label).blocked(blocked).show(ui).clicked();
    let free = ui.memory(|m| m.focused().is_none()) && !Popup::is_any_open(ui.ctx());
    let (any, new) = ui.input(|i| (i.key_pressed(Key::Enter), was_enter(i)));
    if clicked || (free && any) {
        // For a dialog that stays open, because the answer was refused or takes time.
        refocus(ui.ctx());
    }
    clicked || (free && new && blocked.is_none())
}

/// Answer that loses nothing. It has the keyboard until the user moves it, so that Enter never
/// confirms by accident.
pub fn safe(ui: &mut Ui, label: &str) -> bool {
    let r = Button::new(label).show(ui);
    if ui.memory(|m| m.focused().is_none()) {
        r.request_focus();
    }
    r.clicked()
}
