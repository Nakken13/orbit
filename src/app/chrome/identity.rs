//! Workspace selector, and the views before and after this one.

use eframe::egui::{Align2, Context, Ui, vec2};

use super::{compact, divider, strip};
use crate::app::App;
use crate::app::camera::Way;
use crate::app::composer::nothing_in;
use crate::app::controls::{Button, Entry, menu};
use crate::app::dialogs::{Dialog, Naming};
use crate::icons::Icon;
use crate::settings::Action;
use crate::theme::{self, bar};

impl App {
    pub(super) fn identity(&mut self, ctx: &Context) {
        let widest = match ctx.content_rect().width() {
            // Only the logo: the counts need the room.
            ..760.0 => 0.0,
            ..960.0 => 64.0,
            _ if compact(ctx) => 120.0,
            _ => 140.0,
        };
        let opacity = self.opacity(ctx, "identity");
        strip(ctx, "identity", Align2::LEFT_TOP, vec2(bar::EDGE, bar::EDGE), opacity, |ui| {
            let name = self.doc.current().name.clone();
            let tip = format!("{name}. Switch workspace");
            let button = Button::labeled(Icon::Orbit, theme::TEXT, &name, &tip);
            let r = button.label_within(widest).opens().show(ui);
            menu(&r, |ui| self.workspace_menu(ui));
            divider(ui);
            for (way, icon, action, none) in [
                (Way::Back, Icon::Back, Action::Back, "There is no earlier view"),
                (Way::Forward, Icon::Forward, Action::Forward, "There is no later view"),
            ] {
                let blocked = (!self.can_travel(way)).then_some(none);
                if Button::icon(icon, &self.tip(action)).blocked(blocked).show(ui).clicked() {
                    self.travel(way);
                }
            }
        });
    }

    fn workspace_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(220.0);
        let queue = self.queue();
        for i in 0..self.doc.workspaces.len() {
            let w = &self.doc.workspaces[i];
            let alerts = queue.iter().filter(|a| a.workspace == i && a.status.alerting()).count();
            let mut label = format!("{}   {}", w.name, w.sessions.len());
            if alerts > 0 {
                label.push_str(&format!("   {alerts} waiting"));
            }
            if Entry::new(&label).chosen(i == self.doc.active).show(ui).clicked() {
                self.switch_workspace(i);
            }
        }
        ui.separator();
        if Entry::new("New workspace").show(ui).clicked() {
            self.dialog = Some(Dialog::name("New workspace", "", Naming::NewWorkspace));
        }
        if Entry::new("Templates").show(ui).clicked() {
            self.open_templates(0);
        }
        let (id, name) = (self.doc.current().id.clone(), self.doc.current().name.clone());
        if Entry::new("Rename workspace").show(ui).clicked() {
            self.dialog = Some(Dialog::name("Rename workspace", &name, Naming::Workspace(id)));
        }
        let empty = nothing_in(self.doc.current());
        if Entry::new("Save as template").blocked(empty).show(ui).clicked() {
            self.save_as_template();
        }
        if self.doc.workspaces.len() > 1 && Entry::new("Delete workspace").show(ui).clicked() {
            self.dialog = Some(Dialog::DeleteWorkspace);
        }
    }
}
