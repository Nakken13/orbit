//! Empty workspace.

use eframe::egui::{Align2, Context, RichText, Sense, Vec2};

use super::floating;
use crate::app::controls::Button;
use crate::app::widgets::hint;
use crate::app::{App, CliState};
use crate::icons::{self, Icon};
use crate::settings::Action;
use crate::theme::{self, size, space};

impl App {
    pub(super) fn empty_state(&mut self, ctx: &Context) {
        floating("empty", Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.set_width(420.0);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                icons::draw(ui.painter(), Icon::Orbit, r, theme::SECONDARY);
                ui.add_space(space::S);
                ui.label(RichText::new("Open your first terminal").font(theme::semibold(size::TITLE)).color(theme::TEXT));
                ui.label(RichText::new("Place Claude Code sessions and shells side by side, then zoom out to see which ones need you.").color(theme::SECONDARY));
                ui.add_space(space::M);
                if Button::main("New terminal").show(ui).clicked() {
                    self.actions.push(Action::NewTerminal);
                }
                if let Some(s) = self.settings.shortcut(Action::NewTerminal) {
                    hint(ui, s.to_string());
                }
                if Button::quiet("Prepare several").tip(&self.tip(Action::Compose)).show(ui).clicked() {
                    self.actions.push(Action::Compose);
                }
                if matches!(self.cli, CliState::Missing) {
                    ui.add_space(space::S);
                    ui.label(RichText::new("Claude Code was not found on this computer. Shells still work.").color(theme::WAITING));
                }
            });
        });
    }
}
