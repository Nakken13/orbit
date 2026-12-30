//! Search in a terminal.

use eframe::egui::{self, Align2, Context, Id, Key, RichText, vec2};

use crate::app::App;
use crate::app::controls::{Field, icon_button};
use crate::app::widgets::panel;
use crate::icons::Icon;
use crate::theme::{self, bar, space};

pub struct Find {
    id: String,
    query: String,
    found: bool,
    fresh: bool,
}

impl Find {
    pub fn new(id: String) -> Self {
        Self { id, query: String::new(), found: true, fresh: true }
    }
}

impl App {
    pub(super) fn find_bar(&mut self, ctx: &Context) {
        let Some(mut f) = self.find.take() else { return };
        if self.terminal(&f.id).is_none() || self.dialog.is_some() {
            return;
        }
        let mut step = None;
        let mut close = false;
        egui::Area::new(Id::unique("find"))
            .anchor(Align2::RIGHT_TOP, vec2(-bar::EDGE, bar::EDGE + bar::HEIGHT + space::M))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                panel(ui.ctx()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let r = Field::new(&mut f.query).hint("Find in terminal").width(210.0).show(ui);
                        if std::mem::take(&mut f.fresh) {
                            r.request_focus();
                        }
                        let (enter, shift) = ui.input(|i| (i.key_pressed(Key::Enter), i.modifiers.shift));
                        if r.changed() {
                            step = Some(true);
                        }
                        if r.lost_focus() && enter {
                            step = Some(!shift);
                            r.request_focus();
                        }
                        if !f.found && !f.query.is_empty() {
                            ui.label(RichText::new("No match").color(theme::WAITING));
                        }
                        if icon_button(ui, Icon::ChevronDown, "Next match (Enter)").clicked() {
                            step = Some(true);
                        }
                        close = icon_button(ui, Icon::Close, "Close (Esc)").clicked()
                            || ui.input(|i| i.key_pressed(Key::Escape));
                    });
                });
            });
        if let (Some(forward), Some(t)) = (step, self.live.get_mut(&f.id).and_then(|l| l.term.as_mut())) {
            f.found = t.find(&f.query, forward);
        }
        if close {
            // The next key is for the terminal again.
            ctx.memory_mut(|m| m.stop_text_input());
        } else {
            self.find = Some(f);
        }
    }
}
