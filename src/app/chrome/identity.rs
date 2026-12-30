//! Workspace selector.

use eframe::egui::{Align2, Context, Ui, vec2};

use super::floating;
use crate::app::App;
use crate::app::controls::{Entry, icon_label_button, menu, submenu};
use crate::app::dialogs::{Dialog, Naming};
use crate::app::widgets::panel;
use crate::icons::Icon;
use crate::theme::{self, bar, space};

impl App {
    pub(super) fn identity(&mut self, ctx: &Context) {
        floating("identity", Align2::LEFT_TOP, vec2(bar::EDGE, bar::EDGE)).show(ctx, |ui| {
            panel(ui.ctx()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::XS;
                    let name = self.doc.current().name.clone();
                    let r = icon_label_button(ui, Icon::Orbit, theme::TEXT, &name, "Switch workspace");
                    menu(&r, |ui| self.workspace_menu(ui));
                });
            });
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
                        self.doc.templates.remove(i);
                        self.touch();
                        break;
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
        self.info("Terminals from a template start when you click them");
    }
}
