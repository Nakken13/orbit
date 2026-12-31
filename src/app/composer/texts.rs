//! Section of the inspector: what the user wrote for a session, to be inserted by hand.

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{Frame, Margin, Ui, vec2};

use crate::app::App;
use crate::app::controls::Button;
use crate::app::status::Kind;
use crate::app::widgets::note;
use crate::model::Session;
use crate::theme::{self, icon, size, space};

/// The rest is in the copy.
const LINES: usize = 8;
/// Column of the values in the inspector.
const VALUES: f32 = 92.0;
/// What the state says when the first request was refused because of the model.
const REFUSED: &str = "Model not available";

pub(in crate::app) fn section(app: &mut App, ui: &mut Ui, s: &Session) {
    let status = app.status(s);
    let refused = s.model.as_ref().filter(|_| status.kind == Kind::Error && status.reason == REFUSED);
    let texts =
        [("Instructions", "Copy instructions", &s.instructions), ("Prompt", "Copy prompt", &s.prompt)];
    if refused.is_none() && s.role.is_none() && texts.iter().all(|t| t.2.is_none()) {
        return;
    }
    if let Some(model) = refused {
        let advice = "Choose another one with /model in this terminal.";
        let words = format!("Claude Code did not accept the model {model}. {advice}");
        part(ui, |ui| note(ui, words, theme::WAITING));
    }
    if let Some(role) = &s.role {
        part(ui, |ui| {
            ui.horizontal(|ui| {
                let left = ui.cursor().left();
                note(ui, "Role", theme::SECONDARY);
                ui.add_space((left + VALUES - ui.cursor().left()).max(0.0));
                note(ui, role, theme::TEXT);
            })
        });
    }
    let mut copied = None;
    for (title, copy, text) in texts {
        let Some(text) = text else { continue };
        part(ui, |ui| note(ui, title, theme::MUTED));
        part(ui, |ui| {
            let width = ui.available_width();
            let mut job = LayoutJob::simple(text.clone(), theme::ui_font(size::SMALL), theme::TEXT, width);
            job.wrap = TextWrapping { max_width: width, max_rows: LINES, ..TextWrapping::default() };
            ui.label(job)
        });
        let button = Button::new(copy).at_least(vec2(0.0, icon::HIT));
        if part(ui, |ui| button.show(ui)).clicked() {
            copied = Some(text.clone());
        }
    }
    if let Some(text) = copied {
        app.set_clipboard(text);
        app.info("Copied. Nothing was sent");
    }
}

/// A row of its own, so that a low panel ends between two of them.
fn part<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
    let around = Margin::symmetric(space::S as i8, 2);
    Frame::new().inner_margin(around).show(ui, content).inner
}
