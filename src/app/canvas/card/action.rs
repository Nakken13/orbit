//! What a card offers: buttons of a terminal that does not run, and the one action of a preview.

use std::time::Instant;

use alacritty_terminal::grid::Scroll;
use eframe::egui::{Align, Area, Id, Order, Pos2, Rect, Response, Sense, Ui, Vec2, pos2, vec2};

use super::{DOUBLE_CLICK, SAME_PLACE};
use crate::app::canvas::input::Gesture;
use crate::app::controls::{Button, DIALOG_BUTTON};
use crate::app::status::{Kind, Status};
use crate::app::{App, Start};
use crate::model::Session;
use crate::settings::Action;
use crate::theme::space;

/// Press of an action that brings the user to a terminal. It may be the first of a double click.
pub struct Pressed {
    id: String,
    at: Pos2,
    when: Instant,
    /// Number of the frame. The camera leaves in the next one.
    frame: u64,
}

/// Whether a new start can go on with its conversation.
pub(super) fn resumes(s: &Session) -> bool {
    s.kind.is_claude() && s.conversation.is_some()
}

/// The one thing to do about a preview.
pub(super) fn offer(s: &Session, status: &Status) -> Option<&'static str> {
    match status.kind {
        Kind::Launching => None,
        Kind::Failed => Some("Try again"),
        Kind::Stopped | Kind::Exited if resumes(s) => Some("Resume"),
        Kind::Stopped => Some("Start"),
        Kind::Exited => Some("Restart"),
        _ if status.asks() => Some("Answer"),
        _ => Some("Focus"),
    }
}

impl App {
    /// Action of the preview under the pointer. It covers the ends of the last rows and moves none.
    pub(super) fn paint_action(&mut self, ui: &mut Ui, s: &Session, r: Rect, status: &Status) {
        let still = !self.camera_flying() && matches!(self.canvas.gesture, Gesture::None);
        let Some(label) = offer(s, status).filter(|_| still && self.terminal(&s.id).is_some()) else {
            return;
        };
        let button =
            if status.asks() && status.alerting() { Button::main(label) } else { Button::new(label) };
        let button = button.at_least(vec2(0.0, DIALOG_BUTTON.y));
        let room = super::preview::body(r).shrink(space::S);
        let size = button.measure(ui.painter());
        let place = Rect::from_min_size(room.max - size, size);
        if !room.contains_rect(place) {
            return;
        }
        let resp = self.text_button(ui, s, place, &button, label);
        if label == "Answer" {
            resp.on_hover_text("Goes to the terminal, where you answer. Orbit sends nothing.");
        }
    }

    /// Draws a button and does what it says when it is clicked.
    fn text_button(
        &mut self,
        ui: &mut Ui,
        s: &Session,
        r: Rect,
        button: &Button<'_>,
        label: &str,
    ) -> Response {
        let resp = self.frame_button(ui, r, &s.id, label);
        button.paint(ui, &resp);
        if resp.clicked() {
            // Pressed with the keyboard, it has no place of its own.
            self.act(s, label, resp.interact_pointer_pos().unwrap_or(r.center()));
        }
        resp
    }

    /// Row of text buttons inside a frame, centred on `at` or ending there. The first can be the `main` one.
    pub(super) fn button_row(
        &mut self,
        ui: &mut Ui,
        s: &Session,
        at: Pos2,
        align: Align,
        main: bool,
        labels: &[&'static str],
    ) {
        let high = DIALOG_BUTTON.y;
        let buttons: Vec<Button<'_>> = labels
            .iter()
            .enumerate()
            .map(|(i, l)| if i == 0 && main { Button::main(l) } else { Button::new(l) })
            .map(|b| b.at_least(vec2(0.0, high)))
            .collect();
        let widths: Vec<f32> = buttons.iter().map(|b| b.measure(ui.painter()).x + 2.0 * space::XS).collect();
        let total: f32 = widths.iter().sum::<f32>() + space::S * (labels.len() as f32 - 1.0);
        let mut x = at.x - if align == Align::Max { total } else { total / 2.0 };
        let row = Rect::from_min_size(pos2(x, at.y - high / 2.0), vec2(total, high));
        if self.holds_level(s) && !self.screen_rect(s.rect).contains_rect(row) {
            return;
        }
        for ((label, button), w) in labels.iter().zip(buttons).zip(widths) {
            let r = Rect::from_min_size(pos2(x, at.y - high / 2.0), vec2(w, high));
            x += w + space::S;
            self.text_button(ui, s, r, &button, label);
        }
    }

    fn act(&mut self, s: &Session, label: &str, at: Pos2) {
        self.give_keyboard(&s.id);
        match label {
            "Focus" | "Answer" => {
                self.select_only(&s.id);
                let (id, when, frame) = (s.id.clone(), Instant::now(), self.frames);
                self.canvas.pressed = Some(Pressed { id, at, when, frame });
            }
            // Through the queue, which refuses a conversation that another session has open.
            "Resume conversation" | "Resume" => self.start_several(vec![s.id.clone()]),
            "Settings" => self.actions.push(Action::Settings),
            super::content::BELOW => {
                if let Some(t) = self.terminal(&s.id) {
                    t.scroll_by(Scroll::Bottom);
                }
            }
            "Try again" => {
                if s.kind.is_claude() {
                    self.find_cli();
                }
                self.start_several(vec![s.id.clone()]);
            }
            "Start" | "Start new" | "Restart" => self.start(&s.id, Start::Fresh),
            // Never a new session in place of a conversation because of a label that changed.
            _ => debug_assert!(false, "no action for {label}"),
        }
        self.ctx.request_repaint();
    }

    /// Leaves for the terminal. The second press of a double click would stop the flight, or press something in
    /// the program that is by then under the pointer, so an area above the canvas takes it. egui lets no area
    /// be pressed in its first frame: until then the canvas ignores the place, and the camera waits.
    pub(in crate::app::canvas) fn go_where_pressed(&mut self, ui: &Ui, shown: &[String]) {
        self.canvas.pressed.take_if(|f| !shown.contains(&f.id));
        let Some(first) = &self.canvas.pressed else { return };
        let since = self.frames - first.frame;
        if since == 1 {
            // Not now: the rest of this frame would be drawn by another camera.
            self.actions.push(Action::FocusTerminal);
            self.ctx.request_repaint();
        }
        let left = DOUBLE_CLICK.saturating_sub(first.when.elapsed());
        if left.is_zero() && since > 0 {
            self.canvas.pressed = None;
            return;
        }
        let near = Rect::from_center_size(first.at, Vec2::splat(2.0 * SAME_PLACE));
        self.canvas.buttons.push(near);
        Area::new(Id::unique("second press"))
            .fixed_pos(near.min)
            .order(Order::Middle)
            .constrain(false)
            .fade_in(false)
            .show(ui.ctx(), |ui| ui.allocate_response(near.size(), Sense::CLICK));
        // Without a frame at the end, the place would stay closed to a later click.
        ui.ctx().request_repaint_after(left);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Rect as World;
    use crate::model::Kind as Program;

    #[test]
    fn each_state_offers_one_action() {
        let session = |kind, conversation: Option<&str>| {
            let mut s = Session::new("a", kind, None, World::new(0.0, 0.0, 1.0, 1.0));
            s.conversation = conversation.map(Into::into);
            s
        };
        let agent = session(Program::Claude, Some("c"));
        let new = session(Program::Claude, None);
        let shell = session(Program::Custom { program: "p".into(), args: vec![] }, None);
        for (s, kind, want) in [
            (&agent, Kind::Permission, Some("Answer")),
            (&agent, Kind::Question, Some("Answer")),
            (&agent, Kind::Error, Some("Focus")),
            (&agent, Kind::Limited, Some("Focus")),
            (&agent, Kind::Finished, Some("Focus")),
            (&agent, Kind::Working, Some("Focus")),
            (&shell, Kind::Shell, Some("Focus")),
            (&agent, Kind::Exited, Some("Resume")),
            (&new, Kind::Exited, Some("Restart")),
            (&shell, Kind::Exited, Some("Restart")),
            (&agent, Kind::Stopped, Some("Resume")),
            (&new, Kind::Stopped, Some("Start")),
            (&agent, Kind::Failed, Some("Try again")),
            (&agent, Kind::Launching, None),
        ] {
            assert_eq!(offer(s, &Status::plain(kind, "")), want, "{kind:?}");
        }
    }
}
