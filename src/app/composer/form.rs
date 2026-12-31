//! Right side of the dialog: every value of the current entry.

use eframe::egui::{Align, FontId, Label, Layout, Rangef, Response, RichText, Ui, vec2};

use super::dialog::Room;
use super::draft::{Draft, Now, Said};
use super::entry::{Part, Spot, Type};
use crate::app::App;
use crate::app::controls::{
    Button, Entry as Choice, Field, LABEL, dropdown, icon_button, menu, scroll, segmented,
};
use crate::app::widgets::{hint, note};
use crate::claude::hooks::{EFFORTS, MODELS};
use crate::icons::Icon;
use crate::theme::{self, icon, size, space};

const TYPES: [(Type, &str); 4] = [
    (Type::Claude, "Claude Code"),
    (Type::PowerShell, "PowerShell"),
    (Type::Cmd, "Command Prompt"),
    (Type::Other, "Other"),
];
/// Room of a button after a field.
const AFTER: f32 = icon::HIT + space::S;

impl Part {
    fn name(self) -> &'static str {
        match self {
            Self::Type => "Type",
            Self::Role => "Role",
            Self::Folder => "Folder",
            Self::Model => "Model and effort",
            Self::Args => "Arguments",
            Self::Startup => "First command",
            Self::Instructions => "Instructions",
            Self::Prompt => "Prompt",
        }
    }
}

impl App {
    pub(super) fn composer_form(&mut self, ui: &mut Ui, d: &mut Draft, now: &Now, room: Room) {
        let name = now.names[d.list.at].clone();
        // A text field remembers what was typed, for its own undo. Each entry has fields of its own.
        ui.push_id(d.list.current().key, |ui| {
            scroll(ui, "entry", Rangef::new(room.body, room.body), |ui| {
                self.composer_fields(ui, d, now, room, &name);
            });
        });
    }

    fn composer_fields(&mut self, ui: &mut Ui, d: &mut Draft, now: &Now, room: Room, name: &str) {
        let problems = &now.problems[d.list.at];
        let say = |ui: &mut Ui, spot: Spot| {
            let mut tree = false;
            for p in problems.iter().filter(|p| p.spot == spot) {
                below(ui, |ui| {
                    note(ui, &p.words, if p.blocks { theme::ERROR } else { theme::WAITING });
                    if p.worktree {
                        tree |=
                            Button::new("Use a worktree").at_least(vec2(0.0, icon::HIT)).show(ui).clicked();
                    }
                });
            }
            tree
        };
        part(ui, d, "Type", Part::Type, |ui, d, width| {
            let kind = &mut d.list.current_mut().kind;
            if room.narrow {
                let label = TYPES.iter().find(|t| t.0 == *kind).map_or("", |t| t.1);
                dropdown(ui, label, width, None, |ui| {
                    for (value, label) in TYPES {
                        if Choice::new(label).chosen(*kind == value).show(ui).clicked() {
                            *kind = value;
                        }
                    }
                });
            } else {
                segmented(ui, kind, &TYPES, None);
            }
        });
        line(ui, "Name", |ui| {
            let r = Field::new(&mut d.list.current_mut().name).hint(name).show(ui);
            if std::mem::take(&mut d.name_next) {
                r.request_focus();
            }
        });
        part(ui, d, "Role", Part::Role, |ui, d, width| {
            Field::new(&mut d.list.current_mut().role).hint("Such as Reviewer").width(width).show(ui);
        });
        let mut tree = false;
        ui.scope(|ui| {
            part(ui, d, "Folder", Part::Folder, |ui, d, width| {
                let key = d.list.current().key;
                let folder = &mut d.list.current_mut().folder;
                Field::new(folder).path().width(width - 3.0 * AFTER).show(ui);
                if icon_button(ui, Icon::Folder, "Browse").clicked() {
                    self.browse(Some(key));
                }
                let known = !self.settings.favorites.is_empty() || !self.recent_folders().is_empty();
                let blocked = (!known).then_some("No terminal has a folder yet");
                let r = Button::icon(Icon::ChevronDown, "Known folders").blocked(blocked).show(ui);
                menu(&r, |ui| {
                    if let Some(dir) = self.known_folders(ui) {
                        *folder = dir;
                    }
                });
                tree = icon_button(ui, Icon::Branch, "Git worktrees").clicked();
            });
            tree |= say(ui, Spot::Folder);
        });
        if tree {
            self.find_worktree(d);
        }
        let kind = d.list.current().kind;
        if kind == Type::Claude {
            ui.scope(|ui| {
                say(ui, Spot::Program);
                part(ui, d, "Model", Part::Model, |ui, d, width| self.model_and_effort(ui, d, width));
                say(ui, Spot::Model);
            });
        }
        if kind == Type::Other {
            ui.scope(|ui| {
                line(ui, "Program", |ui| {
                    let program = &mut d.list.current_mut().program;
                    Field::new(program).hint("python, wsl, C:\\tools\\app.exe").show(ui);
                });
                say(ui, Spot::Program);
            });
        }
        if Part::Args.fits(kind) {
            ui.scope(|ui| {
                part(ui, d, "Arguments", Part::Args, |ui, d, width| {
                    let hint =
                        if kind == Type::Claude { "Such as --add-dir C:\\docs" } else { "Such as run dev" };
                    Field::new(&mut d.list.current_mut().args).hint(hint).width(width).show(ui);
                });
                say(ui, Spot::Args);
            });
        } else {
            ui.scope(|ui| {
                part(ui, d, "First command", Part::Startup, |ui, d, width| {
                    let hint = "Runs every time this terminal starts";
                    Field::new(&mut d.list.current_mut().startup).hint(hint).width(width).show(ui);
                });
                say(ui, Spot::Program);
            });
        }
        part(ui, d, "Instructions", Part::Instructions, |ui, d, width| {
            let text = &mut d.list.current_mut().instructions;
            Field::new(text).hint("Rules for this session").lines(3).width(width).show(ui);
        });
        ui.scope(|ui| {
            part(ui, d, "Prompt", Part::Prompt, |ui, d, width| {
                let text = &mut d.list.current_mut().prompt;
                Field::new(text).hint("First request, for you to insert").lines(3).width(width).show(ui);
            });
            say(ui, Spot::Texts);
        });
        if !d.list.current().env.is_empty() {
            let mut leave = false;
            line(ui, "Environment", |ui| {
                let names: Vec<&str> = d.list.current().env.keys().map(String::as_str).collect();
                ui.vertical(|ui| {
                    ui.add_space(space::S);
                    hint(ui, format!("{}, from the dialog before. Never saved", names.join(", ")));
                    leave = Button::new("Leave out").at_least(vec2(0.0, icon::HIT)).show(ui).clicked();
                });
            });
            if leave {
                d.change(|list| {
                    list.current_mut().env.clear();
                    "Environment left out".into()
                });
            }
        }
        let command = self.command_line(d, d.list.current());
        line(ui, "Command", |ui| match command {
            Some(command) => {
                let words = RichText::new(&command).font(FontId::monospace(size::SMALL.points()));
                let width = ui.available_width() - AFTER;
                ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(width);
                    // Its first line stands level with the label.
                    ui.add_space(space::S);
                    ui.add(Label::new(words.color(theme::SECONDARY)).wrap());
                });
                if icon_button(ui, Icon::Copy, "Copy the command").clicked() {
                    self.set_clipboard(command);
                }
            }
            None if problems.iter().any(|p| p.blocks) => hint(ui, "Shown once the entry is right"),
            None => hint(ui, "Looking for the program"),
        });
    }

    fn model_and_effort(&self, ui: &mut Ui, d: &mut Draft, width: f32) {
        let e = d.list.current_mut();
        let field = (width - AFTER - space::S) * 0.55;
        Field::new(&mut e.model).hint("Default model").width(field).show(ui);
        let r = icon_button(ui, Icon::ChevronDown, "Models");
        menu(&r, |ui| {
            let recent = self.recent_models();
            for (name, words) in
                MODELS.iter().copied().chain(recent.iter().map(|m| (m.as_str(), "used here")))
            {
                if Choice::new(&format!("{name} · {words}")).chosen(e.model.trim() == name).show(ui).clicked()
                {
                    name.clone_into(&mut e.model);
                }
            }
        });
        let any = "Default effort";
        let shown = if e.effort.is_empty() { any } else { &e.effort }.to_owned();
        dropdown(ui, &shown, width - AFTER - space::S - field, None, |ui| {
            for level in std::iter::once("").chain(EFFORTS) {
                let label = if level.is_empty() { any } else { level };
                if Choice::new(label).chosen(e.effort == level).show(ui).clicked() {
                    level.clone_into(&mut e.effort);
                }
            }
        });
    }

    /// Models of other sessions that are not among the documented names, the newest first.
    fn recent_models(&self) -> Vec<String> {
        let mut all: Vec<String> = Vec::new();
        for m in
            self.doc.workspaces.iter().flat_map(|w| w.sessions.iter().rev()).filter_map(|s| s.model.clone())
        {
            if !all.contains(&m) && !MODELS.iter().any(|(name, _)| *name == m) {
                all.push(m);
            }
        }
        all.truncate(5);
        all
    }
}

/// Like `controls::field`, with the label beside the first line of a high field.
fn line(ui: &mut Ui, label: &str, content: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(LABEL, Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_size(LABEL);
            ui.label(RichText::new(label).color(theme::SECONDARY));
        });
        content(ui);
    });
}

/// Under a field, level with it.
fn below(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.add_space(LABEL.x + space::S);
        ui.vertical(content);
    });
}

/// A field whose value can be given to other entries. `content` gets its width.
fn part(ui: &mut Ui, d: &mut Draft, label: &str, part: Part, content: impl FnOnce(&mut Ui, &mut Draft, f32)) {
    line(ui, label, |ui| {
        let width = ui.available_width() - AFTER;
        let right = ui.cursor().left() + width + space::S;
        content(ui, d, width);
        // The buttons stand in one column, whatever the width of the control.
        ui.add_space((right - ui.cursor().left()).max(0.0));
        copy_button(ui, d, part);
    });
}

fn copy_button(ui: &mut Ui, d: &mut Draft, part: Part) -> Response {
    let from = d.list.current().clone();
    let others: Vec<(u64, String, bool)> = d
        .list
        .entries
        .iter()
        .filter(|e| e.key != from.key && e.accepts(part, &from))
        .map(|e| {
            let mut same = (*e).clone();
            same.take(part, &from);
            (e.key, e.shown_name(), same == *e)
        })
        .collect();
    let blocked = if d.list.entries.len() == 1 {
        Some("There is only one entry")
    } else {
        others.is_empty().then_some("No other entry has this value")
    };
    let r = Button::icon(Icon::Rows, "Copy to other entries").blocked(blocked).show(ui);
    let mut to: Option<Vec<u64>> = None;
    menu(&r, |ui| {
        if Choice::new("All other entries").show(ui).clicked() {
            to = Some(others.iter().map(|o| o.0).collect());
        }
        let below = d.list.entries[d.list.at + 1..].iter().map(|e| e.key);
        let below: Vec<u64> = below.filter(|key| others.iter().any(|o| o.0 == *key)).collect();
        let last = below.is_empty().then_some("No entry below has this value");
        if Choice::new("Entries below").blocked(last).show(ui).clicked() {
            to = Some(below);
        }
        ui.separator();
        for (key, name, same) in &others {
            if Choice::new(name).chosen(*same).show(ui).clicked() {
                to = Some(vec![*key]);
            }
        }
    });
    if let Some(to) = to {
        // `same` was computed with the values of this frame.
        if others.iter().any(|(key, _, same)| to.contains(key) && !same) {
            d.change(|list| {
                let changed = list.apply(part, &to);
                let entries = if changed == 1 { "1 entry".to_owned() } else { format!("{changed} entries") };
                format!("{} copied to {entries}", part.name())
            });
        } else {
            d.said = Some(Said::Told("They have this value already".into()));
        }
    }
    r
}
