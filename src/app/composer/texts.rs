//! Section of the inspector: what the user wrote for a session, to be inserted by hand.

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{Ui, vec2};

use crate::app::App;
use crate::app::controls::Button;
use crate::app::status::Kind;
use crate::app::widgets::note;
use crate::model::Session;
use crate::theme::{self, icon, size, space};

/// The rest is in the copy.
const LINES: usize = 8;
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
    let mut copied = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::XS;
        eframe::egui::Frame::new().inner_margin(vec2(space::S, space::XS)).show(ui, |ui| {
            if let Some(model) = refused {
                let advice = "Choose another one with /model in this terminal.";
                note(ui, format!("Claude Code did not accept the model {model}. {advice}"), theme::WAITING);
            }
            if let Some(role) = &s.role {
                note(ui, format!("Role: {role}"), theme::TEXT);
            }
            for (title, copy, text) in texts {
                let Some(text) = text else { continue };
                note(ui, title, theme::MUTED);
                let font = theme::ui_font(size::SMALL);
                let width = ui.available_width();
                let mut job = LayoutJob::simple(text.clone(), font, theme::TEXT, width);
                job.wrap = TextWrapping { max_width: width, max_rows: LINES, ..TextWrapping::default() };
                ui.label(job);
                if Button::new(copy).at_least(vec2(0.0, icon::HIT)).show(ui).clicked() {
                    copied = Some(text.clone());
                }
            }
        });
    });
    if let Some(text) = copied {
        app.set_clipboard(text);
        app.info("Copied. Nothing was sent");
    }
}
