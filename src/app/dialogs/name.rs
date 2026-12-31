//! Naming a workspace, terminal, group or template.

use eframe::egui::Context;

use super::{Dialog, Outcome, modal, title};
use crate::app::App;
use crate::app::controls::{Button, Field, actions, answer, autofocus};
use crate::model::{Group, Session, Template, Workspace};

pub enum Naming {
    NewWorkspace,
    Workspace(String),
    Session(String),
    Group(String),
    Template,
}

impl Dialog {
    pub fn rename_session(s: &Session) -> Self {
        Self::name("Rename terminal", &s.name, Naming::Session(s.id.clone()))
    }
    pub fn rename_group(g: &Group) -> Self {
        Self::name("Rename group", &g.name, Naming::Group(g.id.clone()))
    }
    /// One that was just made.
    pub fn name_group(g: &Group) -> Self {
        Self::name("Name group", &g.name, Naming::Group(g.id.clone()))
    }
}

impl App {
    pub(in crate::app) fn rename_selected(&mut self) {
        let w = self.doc.current();
        let dialog = match (self.selection.as_slice(), &self.selected_group) {
            ([id], None) => w.session(id).map(Dialog::rename_session),
            ([], Some(id)) => w.group(id).map(Dialog::rename_group),
            _ => None,
        };
        match dialog {
            Some(d) => self.dialog = Some(d),
            None => self.info("Select one terminal or group to rename"),
        }
    }

    /// Nothing changes for the same name, or when none is left without spaces and control characters.
    pub(in crate::app) fn rename_session(&mut self, id: &str, name: &str) {
        let name = clean(name);
        if name.is_empty() || self.doc.locate(id).is_none_or(|(_, s)| s.name == name) {
            return;
        }
        if let Some(h) = &self.hub {
            h.rename(id, &name);
        }
        if let Some(s) = self.doc.session_mut(id) {
            s.name = name;
            self.touch();
        }
    }

    pub(super) fn name_dialog(
        &mut self,
        ctx: &Context,
        heading: &str,
        value: &mut String,
        target: &Naming,
    ) -> Outcome {
        let ((ok, cancel), dismissed) = modal(ctx, 340.0, |ui| {
            title(ui, heading);
            autofocus(ui, Field::new(value).hint("Name"));
            let mut result = (false, false);
            actions(ui, |ui| {
                result.0 = answer(ui, "Save", value.trim().is_empty().then_some("Enter a name"));
                result.1 = Button::new("Cancel").show(ui).clicked();
            });
            result
        });
        let name = clean(value);
        if ok && !name.is_empty() {
            match target {
                Naming::NewWorkspace => {
                    self.doc.workspaces.push(Workspace::new(name));
                    self.switch_workspace(self.doc.workspaces.len() - 1);
                }
                Naming::Workspace(id) => {
                    if let Some(w) = self.doc.workspaces.iter_mut().find(|w| w.id == *id) {
                        w.name = name;
                    }
                }
                Naming::Session(id) => self.rename_session(id, &name),
                Naming::Group(id) => {
                    if let Some(g) = self.doc.current_mut().group_mut(id) {
                        g.name = name;
                    }
                }
                Naming::Template => {
                    let t = Template::capture(name, self.doc.current());
                    self.doc.templates.retain(|o| o.name != t.name);
                    self.doc.templates.push(t);
                    self.info("Template saved");
                }
            }
            self.touch();
            return Outcome::Close;
        }
        if cancel || dismissed { Outcome::Close } else { Outcome::Keep }
    }
}

fn clean(name: &str) -> String {
    name.trim().chars().filter(|c| !c.is_control()).take(80).collect()
}
