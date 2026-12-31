//! Workspace selector, and the views before and after this one.

use eframe::egui::{Align2, Context, Ui, vec2};

use super::{compact, divider, strip};
use crate::app::App;
use crate::app::camera::Way;
use crate::app::controls::{Button, Entry, menu, submenu};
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
        let (id, name) = (self.doc.current().id.clone(), self.doc.current().name.clone());
        if Entry::new("Rename workspace").show(ui).clicked() {
            self.dialog = Some(Dialog::name("Rename workspace", &name, Naming::Workspace(id)));
        }
        if Entry::new("Save as template").show(ui).clicked() {
            self.dialog = Some(Dialog::name("Save as template", &name, Naming::Template));
        }
        if !self.doc.templates.is_empty() {
            submenu(ui, "New from template", |ui| {
                for i in 0..self.doc.templates.len() {
                    if Entry::new(&self.doc.templates[i].name).show(ui).clicked() {
                        self.open_template(i);
                    }
                }
            });
            submenu(ui, "Delete template", |ui| {
                for i in 0..self.doc.templates.len() {
                    if Entry::new(&self.doc.templates[i].name).show(ui).clicked() {
                        self.dialog = Some(Dialog::DeleteTemplate(i));
                    }
                }
            });
        }
        if self.doc.workspaces.len() > 1 && Entry::new("Delete workspace").show(ui).clicked() {
            self.dialog = Some(Dialog::DeleteWorkspace);
        }
    }

    pub(in crate::app) fn open_template(&mut self, i: usize) {
        self.doc.workspaces.push(self.doc.templates[i].instantiate());
        self.switch_workspace(self.doc.workspaces.len() - 1);
        self.fit_all();
        self.offer_launch(self.doc.current().sessions.iter().map(|s| s.id.clone()).collect());
    }
}
