//! The dialog that prepares several terminals: entries at the left, the current one at the right.

use eframe::egui::{
    Align, Context, FocusDirection, Key, Label, Layout, Modifiers, Popup, RichText, Ui, vec2,
};

use super::draft::{Draft, Now, Said};
use crate::app::App;
use crate::app::controls::Button;
use crate::app::dialogs::{Outcome, modal};
use crate::app::status::count;
use crate::theme::{self, icon, size, space};

const WIDEST: f32 = 920.0;
const TALLEST: f32 = 560.0;
/// Title, footer, margins, and a little of the canvas around the dialog.
const AROUND: f32 = 152.0;
pub(super) const FOOTER: f32 = 32.0;

/// What fits in the window. Nothing is left out of a small one, only arranged in another way.
#[derive(Clone, Copy)]
pub(super) struct Room {
    pub(super) body: f32,
    pub(super) list: f32,
    /// The entries and their places take turns.
    pub(super) low: bool,
    pub(super) narrow: bool,
}

impl Room {
    /// With the width of the dialog.
    pub(super) fn of(screen: eframe::egui::Vec2) -> (f32, Self) {
        let list = match screen.x {
            ..800.0 => 200.0,
            ..1100.0 => 240.0,
            _ => 280.0,
        };
        let body = (screen.y - AROUND).clamp(150.0, TALLEST);
        let room = Self { body, list, low: screen.y < 600.0, narrow: screen.x < 800.0 };
        ((screen.x - 64.0).min(WIDEST), room)
    }
}

/// A key that works wherever the keyboard is in the dialog.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Press {
    Launch,
    Add,
}

impl App {
    pub(in crate::app) fn composer_dialog(&mut self, ctx: &Context) -> Outcome {
        let Some(mut d) = self.launch.draft.take() else { return Outcome::Close };
        let focused = ctx.input(|i| i.focused);
        if focused && !d.focused {
            d.look_again();
        }
        d.focused = focused;
        let press = keys(ctx, &mut d);
        d.drop_undo();
        let mut now = self.look(&d);
        let mut late = false;
        let screen = ctx.content_rect().size();
        let (width, room) = Room::of(screen);
        let ((launch, close), dismissed) = modal(ctx, width, |ui| {
            self.composer_title(ui, &mut d);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = space::L;
                column(ui, vec2(room.list, room.body), |ui| {
                    self.composer_board(ui, &mut d, &mut now, room, press == Some(Press::Add));
                });
                column(ui, vec2(ui.available_width(), room.body), |ui| {
                    self.composer_form(ui, &mut d, &now, room);
                });
            });
            late = self.keep_up(&d, &mut now);
            ui.add_space(space::XS);
            footer(ui, &d, &now, room)
        });
        d.sweep();
        if late {
            // The left side was drawn before the change.
            ctx.request_repaint();
        }
        if std::mem::take(&mut d.board.save) {
            let w = self.entries_workspace(&d, &now);
            self.launch.draft = Some(d);
            self.save_entries(w);
            return Outcome::Close;
        }
        if (launch || press == Some(Press::Launch)) && self.launch_entries(&mut d, &now) {
            return Outcome::Close;
        }
        if close || dismissed {
            self.leave(d);
            return Outcome::Close;
        }
        self.launch.draft = Some(d);
        Outcome::Keep
    }

    fn composer_title(&self, ui: &mut Ui, d: &mut Draft) {
        let line = vec2(ui.available_width(), icon::HIT);
        ui.allocate_ui_with_layout(line, Layout::left_to_right(Align::Center), |ui| {
            let words = RichText::new("Prepare several terminals");
            ui.label(words.font(theme::semibold(size::TITLE)).color(theme::TEXT));
            let rest = vec2(ui.available_width(), icon::HIT);
            ui.allocate_ui_with_layout(rest, Layout::right_to_left(Align::Center), |ui| {
                let (words, button) = match &d.said {
                    None => return,
                    Some(Said::Told(words)) => (words.as_str(), None),
                    Some(Said::Done { words, .. }) => (words.as_str(), Some("Undo")),
                    Some(Said::Kept) => ("Your last draft", Some("Start over")),
                };
                let words = small(words);
                let pressed = button.is_some_and(|b| Button::quiet(b).show(ui).clicked());
                ui.add(Label::new(words).truncate());
                if pressed {
                    match d.said.take() {
                        Some(Said::Done { before, .. }) => d.take_back(before),
                        _ => d.start_over(self.first_entry()),
                    }
                    d.name_next = true;
                }
            });
        });
    }
}

pub(super) fn small(words: impl Into<String>) -> RichText {
    RichText::new(words).font(theme::ui_font(size::SMALL)).color(theme::SECONDARY)
}

pub(super) fn column(ui: &mut Ui, size: eframe::egui::Vec2, content: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
        ui.set_min_size(size);
        ui.set_max_width(size.x);
        ui.spacing_mut().item_spacing = vec2(space::S, space::S);
        content(ui);
    });
}

/// Returns whether Launch and Close were pressed.
fn footer(ui: &mut Ui, d: &Draft, now: &Now, room: Room) -> (bool, bool) {
    let all = d.list.entries.len();
    let ready = (0..all).filter(|i| now.ready(*i)).count();
    let what = count(all, "terminal");
    let label = if ready == all || ready == 0 {
        format!("Launch {what}")
    } else {
        format!("Launch {ready} of {what}")
    };
    let line = vec2(ui.available_width(), FOOTER);
    let buttons = |ui: &mut Ui| {
        let blocked = (ready == 0).then_some("Fix the marked entries first");
        // Not the answer to Enter: a name that was just typed would start every program.
        let launch = Button::main(&label).tip("Ctrl+Enter").blocked(blocked).show(ui).clicked();
        let close = Button::new("Close").tip("Keeps these entries until Orbit closes").show(ui).clicked();
        let rest = vec2(ui.available_width(), FOOTER);
        ui.allocate_ui_with_layout(rest, Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let words = if room.narrow {
                "Nothing is sent."
            } else {
                "Nothing is sent. Instructions and prompts stay with each session, for you to insert."
            };
            ui.add(Label::new(small(words)).truncate());
            if let Some(words) = d.estimate() {
                ui.add(Label::new(small(words)).truncate());
            }
        });
        (launch, close)
    };
    ui.allocate_ui_with_layout(line, Layout::right_to_left(Align::Center), buttons).inner
}

fn keys(ctx: &Context, d: &mut Draft) -> Option<Press> {
    if Popup::is_any_open(ctx) {
        return None;
    }
    let pressed = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
    if pressed(Modifiers::CTRL, Key::Enter) {
        return Some(Press::Launch);
    }
    if pressed(Modifiers::CTRL, Key::N) {
        return Some(Press::Add);
    }
    if pressed(Modifiers::CTRL, Key::D) {
        d.list.duplicate();
        d.name_next = true;
    }
    for (key, by) in [(Key::ArrowUp, -1), (Key::ArrowDown, 1)] {
        if pressed(Modifiers::ALT, key) {
            d.list.shift(by);
        }
        if d.board.on_row && pressed(Modifiers::NONE, key) {
            d.list.select(by);
            d.board.row_next = true;
            // egui has already read the arrow, and would go to another control after this frame.
            ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
        }
    }
    if d.board.on_row && pressed(Modifiers::NONE, Key::Delete) {
        remove(d);
        d.board.row_next = true;
    }
    None
}

pub(super) fn remove(d: &mut Draft) {
    if d.list.entries.len() > 1 {
        let name = d.list.current().shown_name();
        d.change(|list| {
            list.remove();
            format!("{name} removed")
        });
    }
}
