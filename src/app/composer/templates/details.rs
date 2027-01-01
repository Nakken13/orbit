//! The chosen template: its name, the folder to open it in, and what it holds.

use std::collections::BTreeSet;
use std::path::PathBuf;

use eframe::egui::{Context, Key, Label, Rangef, RichText, Ui, vec2};

use super::super::dialog::Room;
use super::browse::Browse;
use super::parts::{place, places, terminal};
use crate::app::App;
use crate::app::controls::{Button, Field, autofocus, field, menu, scroll};
use crate::app::status::count;
use crate::app::widgets::{hint, note};
use crate::icons::Icon;
use crate::model::{Folders, Template};
use crate::theme::{self, icon, size, space};

const PLACES: f32 = 148.0;

/// What follows from the folder.
pub(super) struct Now {
    pub(super) base: PathBuf,
    /// Nothing can be opened, for this reason.
    pub(super) blocked: Option<&'static str>,
    /// Nobody knows yet whether the folder exists.
    pub(super) unknown: bool,
    /// Folders below it that do not exist.
    pub(super) missing: BTreeSet<PathBuf>,
    pub(super) fixed: bool,
}

impl Browse {
    pub(super) fn look(&self, ctx: &Context, t: &Template) -> Now {
        let base = PathBuf::from(self.base.trim().trim_matches('"'));
        let fixed = t.folders() == Folders::Fixed;
        let gone = |dir: &PathBuf| self.folders.get(ctx, dir.clone()) == Some(false);
        let blocked = if fixed {
            None
        } else if base.as_os_str().is_empty() {
            Some("Choose a folder")
        } else if !base.is_absolute() {
            Some(r"Enter a whole path, such as C:\projects")
        } else {
            gone(&base).then_some("This folder does not exist")
        };
        let mut missing = if blocked.is_none() { t.used_in(&base) } else { BTreeSet::new() };
        missing.retain(|dir| *dir != base && gone(dir));
        let unknown = !fixed && blocked.is_none() && self.folders.get(ctx, base.clone()).is_none();
        Now { base, blocked, unknown, missing, fixed }
    }
}

impl App {
    pub(super) fn template_details(
        &mut self,
        ui: &mut Ui,
        b: &mut Browse,
        t: &Template,
        now: &Now,
        name: &str,
        room: Room,
    ) {
        self.template_heading(ui, b, t);
        field(ui, "Base folder", |ui| {
            let blocked = now.fixed.then_some(if t.folders_in(&now.base).iter().any(Option::is_some) {
                "Its folders have nothing in common"
            } else {
                "No terminal has a folder"
            });
            let before = b.base.clone();
            let width = ui.available_width() - 2.0 * (icon::HIT + space::S);
            let base = Field::new(&mut b.base).path().width(width).blocked(blocked);
            let r = if b.rename.is_some() { base.show(ui) } else { autofocus(ui, base) };
            if std::mem::take(&mut b.base_next) {
                r.request_focus();
            }
            if b.base != before {
                b.set_base(b.base.clone());
            }
            if Button::icon(Icon::Folder, "Browse").blocked(blocked).show(ui).clicked() {
                self.pick_folder();
            }
            let r = Button::icon(Icon::ChevronDown, "Known folders").blocked(blocked).show(ui);
            menu(&r, |ui| {
                if let Some(dir) = self.known_folders(ui) {
                    b.set_base(dir);
                }
            });
        });
        field(ui, "Workspace", |ui| {
            Field::new(&mut b.workspace).hint(name).show(ui);
        });
        let left = ui.available_height();
        scroll(ui, "template", Rangef::new(left, left), |ui| {
            if let Some(why) = now.blocked {
                note(ui, why, theme::ERROR);
            }
            if !now.missing.is_empty() {
                ui.scope(|ui| missing(ui, b, now));
            }
            if !room.low {
                places(ui, t, PLACES);
            }
            for (s, dir) in t.sessions.iter().zip(t.folders_in(&now.base)) {
                let dir = dir.map(|d| if b.flat && now.missing.contains(&d) { now.base.clone() } else { d });
                let words = place(dir.as_ref());
                ui.scope(|ui| terminal(ui, s, &words, false));
            }
            if room.low {
                places(ui, t, PLACES);
            }
            if self.doc.templates.is_empty() {
                hint(ui, "Save a workspace as a template to see it here.");
            }
        });
    }

    fn template_heading(&mut self, ui: &mut Ui, b: &mut Browse, t: &Template) {
        let Some(rename) = &mut b.rename else {
            let words = RichText::new(&t.name).font(theme::semibold(size::STRONG)).color(theme::TEXT);
            ui.add(Label::new(words).truncate());
            return;
        };
        let r = Field::new(&mut rename.typed).hint("Name").show(ui);
        if !std::mem::replace(&mut rename.begun, true) {
            r.request_focus();
        }
        let refused = self.name_refused(b);
        if let Some(why) = refused {
            note(ui, why, theme::ERROR);
        }
        // The field gives up the keyboard at Escape too.
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            b.rename = None;
            b.base_next = true;
        } else if r.lost_focus() {
            if refused.is_some() {
                r.request_focus();
            } else {
                self.end_rename(b);
                b.base_next = true;
            }
        }
    }
}

fn missing(ui: &mut Ui, b: &mut Browse, now: &Now) {
    let n = now.missing.len();
    if b.flat {
        note(ui, format!("{} will be the base folder", count(n, "missing folder")), theme::SECONDARY);
        return;
    }
    let verb = if n == 1 { "does" } else { "do" };
    let place = if now.fixed { "" } else { " here" };
    let words = format!("{} {verb} not exist{place}. Terminals there cannot start.", count(n, "folder"));
    note(ui, words, theme::WAITING);
    if !now.fixed && Button::new("Use the base folder").at_least(vec2(0.0, icon::HIT)).show(ui).clicked() {
        b.flat = true;
    }
}
