//! Saving a workspace, or the entries of the composer, as a template.

use eframe::egui::Context;

use super::browse::Browse;
use super::{Next, View, cleaned, holds, same_name};
use crate::app::App;
use crate::app::controls::{Button, Field, actions, answer, autofocus, option, safe};
use crate::app::dialogs::{Dialog, confirm, modal, title};
use crate::app::widgets::{hint, note};
use crate::model::{Folders, Keep, Template, Workspace};
use crate::theme;

pub(super) struct Save {
    name: String,
    keep: Keep,
    from: Workspace,
    /// The template that takes the content, whose name stays.
    update: Option<usize>,
    /// The entries of the composer, which has no objects and comes back.
    composer: bool,
    folders: String,
}

impl Save {
    pub(super) fn new(name: String, from: Workspace, composer: bool) -> Self {
        let folders = match Template::capture("", &from).folders() {
            Folders::Under(root) => format!("Kept relative to {}", root.display()),
            _ => "Kept as they are".into(),
        };
        Self { name, keep: Keep::default(), from, update: None, composer, folders }
    }

    pub(super) fn update(i: usize, t: &Template, from: Workspace) -> Self {
        Self { keep: t.keep, update: Some(i), ..Self::new(t.name.clone(), from, false) }
    }
}

impl App {
    pub(super) fn save_template(&mut self, ctx: &Context, list: &mut Browse, s: &mut Save) -> Next {
        let used = self.doc.templates.iter().position(|t| same_name(&t.name, &s.name));
        let old = s.update.or(used).and_then(|i| self.doc.templates.get(i));
        let ((ok, cancel), dismissed) = modal(ctx, 400.0, |ui| {
            if s.update.is_some() {
                title(ui, &format!("Update {}", s.name));
            } else {
                title(ui, "Save as template");
                autofocus(ui, Field::new(&mut s.name).hint("Name"));
            }
            let none = s.from.objects.is_empty().then_some("This workspace has none");
            if !s.composer {
                option(ui, &mut s.keep.objects, "Notes and objects", "", none);
            }
            option(ui, &mut s.keep.folders, "Folders", &s.folders, None);
            option(ui, &mut s.keep.models, "Models and effort", "", None);
            let why = "Texts that you insert by hand";
            option(ui, &mut s.keep.instructions, "Instructions and prompts", why, None);
            hint(
                ui,
                "Arguments and first commands are always saved. Conversations and environment values never are.",
            );
            if let Some(old) = old {
                let words = if s.update.is_some() {
                    let objects = if s.keep.objects { s.from.objects.len() } else { 0 };
                    let new = confirm::contents(s.from.sessions.len(), objects);
                    let one = old.sessions.len() == 1 && old.objects.is_empty();
                    let become_ = if one { "becomes" } else { "become" };
                    format!("{} {become_} {new}", holds(old))
                } else {
                    format!("A template has this name. Saving replaces its {}", holds(old))
                };
                note(ui, words, theme::WAITING);
            }
            let mut result = (false, false);
            actions(ui, |ui| {
                let blocked = s.name.trim().is_empty().then_some("Enter a name");
                // Enter never takes the place of something that exists.
                result = if s.update.is_some() {
                    (Button::main("Update template").show(ui).clicked(), safe(ui, "Cancel"))
                } else if old.is_some() {
                    let replace = Button::main("Replace template").show(ui).clicked();
                    (replace, Button::new("Cancel").show(ui).clicked())
                } else {
                    let save = answer(ui, "Save template", blocked);
                    (save, Button::new("Cancel").show(ui).clicked())
                };
            });
            result
        });
        if ok {
            let name = cleaned(&s.name, "Template");
            let t = Template::capture_only(name, &s.from, s.keep);
            let all = &mut self.doc.templates;
            match s.update.or(used).filter(|i| *i < all.len()) {
                Some(i) => all[i] = t,
                None => all.push(t),
            }
            self.touch();
        }
        if !(ok || cancel || dismissed) {
            return Next::Stay;
        }
        if s.composer {
            self.draft_says(ok.then_some("Template saved"));
            self.dialog = Some(Dialog::Compose);
            return Next::Close;
        }
        if s.update.is_some() {
            if ok {
                list.changed();
            }
            list.said = ok.then(|| ("Template updated".to_owned(), None));
            return Next::Go(View::List);
        }
        if ok {
            self.info("Template saved");
        }
        Next::Close
    }
}
