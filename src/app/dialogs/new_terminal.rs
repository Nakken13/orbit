//! New terminal.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Align, Context, Key, Layout, RichText, ScrollArea, TextEdit, Ui, vec2};

use super::{Dialog, Outcome, actions, autofocus, field, input, modal, title};
use crate::app::widgets::{hint, icon_button, primary, secondary};
use crate::app::{App, CliState, Live, Msg, Start};
use crate::icons::Icon;
use crate::model::{Kind, Session};
use crate::{geometry as geo, theme};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Claude,
    PowerShell,
    Cmd,
    Custom,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Begin {
    New,
    Pick,
}

pub struct New {
    choice: Choice,
    name: String,
    pub(super) folder: String,
    group: Option<String>,
    program: String,
    args: String,
    startup: String,
    model: String,
    effort: Option<&'static str>,
    begin: Begin,
    env: String,
    more: bool,
    /// A multi-line field has the keyboard, so Enter adds a line instead of confirming.
    multiline: bool,
    pub(super) missing: Vec<PathBuf>,
    error: Option<String>,
}

const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

impl App {
    pub(in crate::app) fn open_new(&mut self, group: Option<String>) {
        let w = self.doc.current();
        // The folder of the terminal in use is the most likely one.
        let near = self
            .active
            .as_ref()
            .or(self.selection.first())
            .and_then(|i| w.session(i))
            .and_then(|s| s.cwd.clone());
        let dir = group
            .as_ref()
            .and_then(|g| w.group(g)?.dir.clone().or_else(|| w.members(g).find_map(|s| s.cwd.clone())))
            .or(near)
            .or_else(|| w.sessions.last().and_then(|s| s.cwd.clone()))
            .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from));
        let kind = self.settings.default_kind.clone();
        self.open_new_in(dir.unwrap_or_default(), kind, group);
    }

    pub(in crate::app) fn open_new_in(&mut self, dir: PathBuf, kind: Kind, group: Option<String>) {
        let mut program = String::new();
        let mut args = String::new();
        let choice = match kind {
            Kind::Claude if matches!(self.cli, CliState::Missing) => Choice::PowerShell,
            Kind::Claude => Choice::Claude,
            Kind::PowerShell => Choice::PowerShell,
            Kind::Cmd => Choice::Cmd,
            Kind::Custom { program: p, args: a } => {
                program = p;
                args = a.join("\n");
                Choice::Custom
            }
        };
        self.dialog = Some(Dialog::New(Box::new(New {
            choice,
            name: String::new(),
            folder: dir.display().to_string(),
            group,
            program,
            args,
            startup: String::new(),
            model: String::new(),
            effort: None,
            begin: Begin::New,
            env: String::new(),
            more: false,
            multiline: false,
            missing: Vec::new(),
            error: None,
        })));
        self.check_favorites();
    }

    /// Looks for the favorite folders in the background: a network drive can take seconds to answer.
    fn check_favorites(&self) {
        let mut dirs = self.settings.favorites.clone();
        if dirs.is_empty() {
            return;
        }
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            dirs.retain(|d| !d.is_dir());
            let _ = tx.send(Msg::MissingFavorites(dirs));
            ctx.request_repaint();
        });
    }

    /// Star that adds the typed folder to the favorites or removes it.
    fn favorite_star(&mut self, ui: &mut Ui, n: &mut New) {
        let dir = PathBuf::from(n.folder.trim().trim_matches('"'));
        let on = self.settings.is_favorite(&dir);
        let (icon, tip) =
            if on { (Icon::StarFilled, "Remove from favorites") } else { (Icon::Star, "Add to favorites") };
        let clicked = ui.add_enabled_ui(dir.is_absolute(), |ui| icon_button(ui, icon, tip).clicked()).inner;
        if !clicked {
            return;
        }
        if on || dir.is_dir() {
            self.settings.toggle_favorite(&dir);
            self.save_settings();
            n.error = None;
        } else {
            n.error = Some("This folder does not exist".into());
        }
    }

    fn favorite_list(&mut self, ui: &mut Ui, n: &mut New) {
        if self.settings.favorites.is_empty() {
            return;
        }
        let mut remove = None;
        // Unlike `field`, the label stays level with the first of several rows.
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(96.0, 28.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_size(vec2(96.0, 28.0));
                ui.label(RichText::new("Favorites").color(theme::SECONDARY));
            });
            // The row is one line high, so the area must claim the height of three by itself.
            let area =
                ScrollArea::vertical().id_salt("favorites").max_height(100.0).min_scrolled_height(100.0);
            area.show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for d in &self.settings.favorites {
                        let missing = n.missing.contains(d);
                        let mut label = self.settings.favorite_label(d);
                        if label.chars().count() > 36 {
                            label = label.chars().take(35).chain(['…']).collect();
                        }
                        let color = if missing { theme::MUTED } else { theme::TEXT };
                        let r = ui.add(
                            egui::Button::new(RichText::new(label).color(color))
                                .wrap_mode(egui::TextWrapMode::Extend),
                        );
                        if r.clicked() {
                            n.folder = d.display().to_string();
                            n.error = missing.then(|| "This folder does not exist".into());
                        }
                        r.context_menu(|ui| {
                            if ui.button("Remove from favorites").clicked() {
                                remove = Some(d.clone());
                            }
                        });
                        let note = if missing { "\nFolder not found" } else { "" };
                        r.on_hover_text(format!("{}{note}", d.display()));
                    }
                });
            });
        });
        if let Some(d) = remove {
            self.settings.toggle_favorite(&d);
            self.save_settings();
        }
    }

    fn recent_folders(&self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        for s in self.doc.workspaces.iter().flat_map(|w| w.sessions.iter().rev()) {
            if let Some(d) = &s.cwd
                && !dirs.contains(d)
            {
                dirs.push(d.clone());
            }
        }
        dirs.truncate(8);
        dirs
    }

    pub(super) fn new_dialog(&mut self, ctx: &Context, n: &mut New) -> Outcome {
        let mut create = false;
        let (cancel, dismissed) = modal(ctx, 470.0, |ui| {
            title(ui, "New terminal");
            n.multiline = false;
            ui.horizontal(|ui| {
                for (c, l) in [
                    (Choice::Claude, "Claude Code"),
                    (Choice::PowerShell, "PowerShell"),
                    (Choice::Cmd, "Command Prompt"),
                    (Choice::Custom, "Other"),
                ] {
                    if ui.selectable_label(n.choice == c, l).clicked() {
                        n.choice = c;
                    }
                }
            });
            ui.add_space(6.0);
            let suggested = Path::new(n.folder.trim())
                .file_name()
                .map_or("Terminal".into(), |f| f.to_string_lossy().into_owned());
            field(ui, "Name", |ui| {
                autofocus(ui, &mut n.name, &suggested, 330.0);
            });
            field(ui, "Folder", |ui| {
                ui.add(input(&mut n.folder).desired_width(216.0));
                self.favorite_star(ui, n);
                if icon_button(ui, Icon::Folder, "Browse").clicked() {
                    self.pick_folder();
                }
                let recent = self.recent_folders();
                ui.add_enabled_ui(!recent.is_empty(), |ui| {
                    let r = icon_button(ui, Icon::ChevronDown, "Recent folders");
                    egui::Popup::menu(&r).show(|ui| {
                        for d in recent {
                            if ui.button(d.display().to_string()).clicked() {
                                n.folder = d.display().to_string();
                            }
                        }
                    });
                });
            });
            self.favorite_list(ui, n);
            if n.choice == Choice::Custom {
                field(ui, "Program", |ui| {
                    ui.add(
                        input(&mut n.program)
                            .hint_text("python, wsl, C:\\tools\\app.exe")
                            .desired_width(330.0),
                    );
                });
                field(ui, "Arguments", |ui| {
                    n.multiline |= ui
                        .add(
                            TextEdit::multiline(&mut n.args)
                                .hint_text("One per line")
                                .desired_rows(2)
                                .desired_width(330.0)
                                .margin(vec2(8.0, 6.0)),
                        )
                        .has_focus();
                });
            }
            if n.choice == Choice::Claude {
                if matches!(self.cli, CliState::Missing) {
                    ui.label(
                        RichText::new("Claude Code was not found. Set its location in Settings.")
                            .color(theme::WAITING),
                    );
                }
                field(ui, "Conversation", |ui| {
                    ui.selectable_value(&mut n.begin, Begin::New, "New");
                    ui.selectable_value(&mut n.begin, Begin::Pick, "Choose existing");
                });
                if let Some(count) = self.agents_in(Path::new(n.folder.trim())) {
                    ui.label(
                        RichText::new(format!(
                            "{count} running {} this working tree. A Git worktree avoids colliding edits.",
                            if count == 1 { "agent already uses" } else { "agents already use" }
                        ))
                        .color(theme::WAITING)
                        .size(12.0),
                    );
                }
            }
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(if n.more { "Fewer options" } else { "More options" })
                            .color(theme::SECONDARY),
                    )
                    .frame(false),
                )
                .clicked()
            {
                n.more = !n.more;
            }
            if n.more {
                if n.choice == Choice::Claude {
                    field(ui, "Model", |ui| {
                        ui.add(input(&mut n.model).hint_text("Default").desired_width(150.0));
                        egui::ComboBox::from_id_salt("effort")
                            .selected_text(n.effort.unwrap_or("Default effort"))
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut n.effort, None, "Default effort");
                                for e in EFFORTS {
                                    ui.selectable_value(&mut n.effort, Some(e), e);
                                }
                            });
                    });
                } else if n.choice != Choice::Custom {
                    field(ui, "First command", |ui| {
                        ui.add(
                            input(&mut n.startup)
                                .hint_text("Runs every time this terminal starts")
                                .desired_width(330.0),
                        );
                    });
                }
                field(ui, "Environment", |ui| {
                    n.multiline |= ui
                        .add(
                            TextEdit::multiline(&mut n.env)
                                .hint_text("NAME=value, one per line")
                                .desired_rows(2)
                                .desired_width(330.0)
                                .margin(vec2(8.0, 6.0)),
                        )
                        .has_focus();
                });
                hint(ui, "Environment values are kept in memory only and never saved.");
            }
            if let Some(e) = &n.error {
                ui.label(RichText::new(e).color(theme::ERROR));
            }
            let mut cancel = false;
            actions(ui, |ui| {
                create = primary(ui, true, "Open").clicked();
                cancel = secondary(ui, "Cancel").clicked();
            });
            cancel
        });
        let enter = ctx.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.any()) && !n.multiline;
        if create || enter {
            match self.build_session(n) {
                Ok(s) => {
                    let start = if n.choice == Choice::Claude && n.begin == Begin::Pick {
                        Start::Pick
                    } else {
                        Start::Fresh
                    };
                    let group = s.group.clone();
                    self.add_session(s, start);
                    if let Some(g) = group {
                        self.doc.current_mut().fit_group(&g);
                    }
                    return Outcome::Close;
                }
                Err(e) => n.error = Some(e),
            }
        }
        if cancel || dismissed { Outcome::Close } else { Outcome::Keep }
    }

    /// Agents already running in the working tree that contains `dir`.
    fn agents_in(&self, dir: &Path) -> Option<usize> {
        if dir.as_os_str().is_empty() || !dir.is_absolute() {
            return None;
        }
        let tree = self.git.get(dir)?.worktree;
        let n = self
            .doc
            .workspaces
            .iter()
            .flat_map(|w| &w.sessions)
            .filter(|s| s.kind.is_claude() && self.live.get(&s.id).is_some_and(Live::running))
            .filter(|s| s.cwd.as_ref().and_then(|d| self.git.get(d)).is_some_and(|g| g.worktree == tree))
            .count();
        (n > 0).then_some(n)
    }

    fn build_session(&self, n: &New) -> Result<Session, String> {
        let folder = n.folder.trim().trim_matches('"');
        let cwd = (!folder.is_empty()).then(|| PathBuf::from(folder));
        if let Some(d) = &cwd
            && !(d.is_absolute() && d.is_dir())
        {
            return Err("This folder does not exist".into());
        }
        let kind = match n.choice {
            Choice::Claude => Kind::Claude,
            Choice::PowerShell => Kind::PowerShell,
            Choice::Cmd => Kind::Cmd,
            Choice::Custom if n.program.trim().is_empty() => return Err("Enter a program to run".into()),
            Choice::Custom => Kind::Custom {
                program: n.program.trim().trim_matches('"').to_owned(),
                args: n.args.lines().filter(|l| !l.is_empty()).map(Into::into).collect(),
            },
        };
        let w = self.doc.current();
        let base = match n.name.trim() {
            "" => cwd
                .as_ref()
                .and_then(|d| d.file_name())
                .map_or_else(|| kind.label().to_owned(), |f| f.to_string_lossy().into_owned()),
            name => name.chars().filter(|c| !c.is_control()).take(80).collect(),
        };
        let mut s = Session::new(w.unique_name(&base), kind, cwd, geo::Rect::default());
        let optional = |v: &str| Some(v.trim().to_owned()).filter(|v| !v.is_empty());
        if n.choice == Choice::Claude {
            s.model = optional(&n.model);
            s.effort = n.effort.map(Into::into);
        } else if n.choice != Choice::Custom {
            s.startup = optional(&n.startup);
        }
        for l in n.env.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let (k, v) = l
                .split_once('=')
                .filter(|(k, _)| !k.trim().is_empty())
                .ok_or("Write environment values as NAME=value")?;
            s.env.insert(k.trim().to_owned(), v.to_owned());
        }
        if let Some(g) = n.group.as_ref().and_then(|g| w.group(g)) {
            s.group = Some(g.id.clone());
            let taken: Vec<_> = w.sessions.iter().map(|s| s.rect).collect();
            s.rect = geo::free_slot(self.default_size(), g.rect.center(), &taken);
        }
        Ok(s)
    }
}
