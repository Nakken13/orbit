//! New terminal.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use eframe::egui::{Align, Context, Event, Key, Layout, Modifiers, Rangef, RichText, Ui, vec2};

use super::{Dialog, Outcome, modal, title};
use crate::app::controls::{
    Button, Entry, Field, LABEL, actions, answer, autofocus, context_menu, dropdown, field, icon_button,
    menu, scroll, segmented,
};
use crate::app::widgets::{hint, note};
use crate::app::{App, CliState, Live, Msg, NO_CLAUDE, Start, composer};
use crate::claude::hooks::EFFORTS;
use crate::geometry as geo;
use crate::icons::Icon;
use crate::model::{Kind, Session};
use crate::platform::shell::join_args;
use crate::theme::{self, icon, space};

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
    /// Where the user wants it, if they have pointed somewhere.
    near: Option<geo::Point>,
    size: Option<(f64, f64)>,
    program: String,
    args: String,
    startup: String,
    model: String,
    effort: Option<&'static str>,
    begin: Begin,
    env: String,
    more: bool,
    pub(super) missing: Vec<PathBuf>,
    error: Option<String>,
    /// The type of a copied session that has no folder. While it stays, the copy needs none either.
    bare: Option<Choice>,
    /// It came by itself, and the user has not done anything in it yet.
    pub(super) unasked: bool,
}

impl New {
    fn dir(&self) -> Option<PathBuf> {
        let folder = self.folder.trim().trim_matches('"');
        (!folder.is_empty()).then(|| PathBuf::from(folder))
    }

    fn kind(&self) -> Kind {
        match self.choice {
            Choice::Claude => Kind::Claude,
            Choice::PowerShell => Kind::PowerShell,
            Choice::Cmd => Kind::Cmd,
            Choice::Custom => Kind::Custom {
                program: self.program.trim().trim_matches('"').to_owned(),
                args: self.args.lines().filter(|l| !l.is_empty()).map(Into::into).collect(),
            },
        }
    }

    fn bare(&self) -> bool {
        self.bare == Some(self.choice)
    }

    /// Of a terminal that the user gives no name.
    fn usual_name(&self) -> String {
        let folder = self.dir().and_then(|d| Some(d.file_name()?.to_string_lossy().into_owned()));
        let kind = self.kind();
        // A program that was not typed yet has no name.
        let label = Some(kind.label()).filter(|l| !l.is_empty()).unwrap_or("Terminal");
        folder.unwrap_or_else(|| label.to_owned())
    }

    /// What the composer has no place for.
    fn only_here(&self) -> Option<&'static str> {
        if self.choice == Choice::Claude && self.begin == Begin::Pick {
            Some("A conversation can only be chosen for one terminal")
        } else if self.group.is_some() {
            Some("Several terminals cannot be prepared inside a group")
        } else {
            None
        }
    }

    /// For the composer.
    fn entry(&self) -> Result<composer::Entry, String> {
        let custom = self.choice == Choice::Custom;
        Ok(composer::Entry {
            kind: match self.choice {
                Choice::Claude => composer::Type::Claude,
                Choice::PowerShell => composer::Type::PowerShell,
                Choice::Cmd => composer::Type::Cmd,
                Choice::Custom => composer::Type::Other,
            },
            name: self.name.clone(),
            folder: self.folder.clone(),
            model: self.model.clone(),
            effort: self.effort.unwrap_or_default().to_owned(),
            // The field is also there, unseen, for the other types.
            args: join_args(self.args.lines().filter(|l| custom && !l.is_empty())),
            program: self.program.clone(),
            startup: self.startup.clone(),
            at: self.near,
            env: environment(&self.env)?,
            ..composer::Entry::default()
        })
    }
}

impl App {
    pub(in crate::app) fn open_new(&mut self, group: Option<String>) {
        self.open_new_of(self.settings.default_kind.clone(), group);
    }

    pub(in crate::app) fn open_new_at(&mut self, at: geo::Point, kind: Kind) {
        self.open_new_of(kind, self.doc.current().group_at(at).map(|g| g.id.clone()));
        if let Some(Dialog::New(n)) = &mut self.dialog {
            n.near = Some(at);
        }
    }

    fn open_new_of(&mut self, kind: Kind, group: Option<String>) {
        let dir = self.likely_folder(group.as_deref());
        self.open_new_in(dir, kind, group);
    }

    /// Where the next terminal most probably goes.
    pub(in crate::app) fn likely_folder(&self, group: Option<&str>) -> PathBuf {
        let w = self.doc.current();
        // The folder of the terminal in use is the most likely one.
        let near = self.chosen_terminal().and_then(|id| w.session(&id)?.cwd.clone());
        let dir = group
            .and_then(|g| w.group(g)?.dir.clone().or_else(|| w.members(g).find_map(|s| s.cwd.clone())))
            .or(near)
            .or_else(|| w.sessions.last().and_then(|s| s.cwd.clone()))
            .or_else(|| self.recent_folders().into_iter().next())
            .or_else(|| self.settings.favorites.first().cloned());
        dir.unwrap_or_default()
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
            near: None,
            size: None,
            program,
            args,
            startup: String::new(),
            model: String::new(),
            effort: None,
            begin: Begin::New,
            env: String::new(),
            more: false,
            missing: Vec::new(),
            error: None,
            bare: None,
            unasked: false,
        })));
        self.check_favorites();
    }

    /// Filled in with the configuration of a session, without its conversation.
    pub(in crate::app) fn open_new_like(&mut self, s: &Session) {
        let w = self.doc.current();
        let base = s.name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
        let name = w.unique_name(if base.is_empty() { "Terminal" } else { base });
        self.open_new_in(s.cwd.clone().unwrap_or_default(), s.kind.clone(), s.group.clone());
        let Some(Dialog::New(n)) = &mut self.dialog else { return };
        n.name = name;
        n.bare = s.cwd.is_none().then_some(n.choice);
        n.near = Some(s.rect.center());
        n.size = Some((s.rect.w, s.rect.h));
        n.startup = s.startup.clone().unwrap_or_default();
        n.model = s.model.clone().unwrap_or_default();
        n.effort = EFFORTS.into_iter().find(|e| Some(*e) == s.effort.as_deref());
        n.env = s.env.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("\n");
        // What is copied must be in view.
        n.more = [&n.startup, &n.model, &n.env].iter().any(|v| !v.is_empty()) || n.effort.is_some();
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
        let blocked = (!dir.is_absolute()).then_some("Enter a whole path, such as C:\\projects");
        if !Button::icon(icon, tip).blocked(blocked).show(ui).clicked() {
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
            ui.allocate_ui_with_layout(LABEL, Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_size(LABEL);
                ui.label(RichText::new("Favorites").color(theme::SECONDARY));
            });
            // Three lines of buttons.
            scroll(ui, "favorites", Rangef::new(0.0, 100.0), |ui| {
                ui.horizontal_wrapped(|ui| {
                    for d in &self.settings.favorites {
                        let missing = n.missing.contains(d);
                        let mut label = self.settings.favorite_label(d);
                        if label.chars().count() > 36 {
                            label = label.chars().take(35).chain(['…']).collect();
                        }
                        let button = if missing { Button::quiet(&label) } else { Button::new(&label) };
                        let note = if missing { "\nFolder not found" } else { "" };
                        let path = format!("{}{note}", d.display());
                        let r = button.at_least(vec2(0.0, icon::HIT)).tip(&path).show(ui);
                        if r.clicked() {
                            n.folder = d.display().to_string();
                            n.error = missing.then(|| "This folder does not exist".into());
                        }
                        context_menu(&r, |ui| {
                            if Entry::new("Remove from favorites").show(ui).clicked() {
                                remove = Some(d.clone());
                            }
                        });
                    }
                });
            });
        });
        if let Some(d) = remove {
            self.settings.toggle_favorite(&d);
            self.save_settings();
        }
    }

    pub(in crate::app) fn recent_folders(&self) -> Vec<PathBuf> {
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
        if n.unasked {
            let noticed = |e: &Event| match e {
                Event::Key { key, pressed, .. } => *pressed && *key != Key::Enter,
                Event::Text(_) | Event::Paste(_) => true,
                Event::PointerButton { pressed, .. } => *pressed,
                _ => false,
            };
            n.unasked = !ctx.input(|i| i.events.iter().any(noticed));
        }
        if n.unasked {
            // Pressed for the dialog that was here before. It would start a program.
            ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        }
        let (mut create, mut several) = (false, false);
        let (cancel, dismissed) = modal(ctx, 470.0, |ui| {
            title(ui, "New terminal");
            let kinds = [
                (Choice::Claude, "Claude Code"),
                (Choice::PowerShell, "PowerShell"),
                (Choice::Cmd, "Command Prompt"),
                (Choice::Custom, "Other"),
            ];
            segmented(ui, &mut n.choice, &kinds, None);
            ui.add_space(space::S);
            let suggested = n.usual_name();
            field(ui, "Name", |ui| {
                autofocus(ui, Field::new(&mut n.name).hint(&suggested));
            });
            field(ui, "Folder", |ui| {
                let buttons = 3.0 * (space::S + icon::HIT);
                let hint = if n.bare() { "None" } else { composer::folder_hint(&n.kind()) };
                Field::new(&mut n.folder).hint(hint).path().width(ui.available_width() - buttons).show(ui);
                self.favorite_star(ui, n);
                if icon_button(ui, Icon::Folder, "Browse").clicked() {
                    self.pick_folder();
                }
                let recent = self.recent_folders();
                let blocked = recent.is_empty().then_some("No terminal has a folder yet");
                let r = Button::icon(Icon::ChevronDown, "Recent folders").blocked(blocked).show(ui);
                menu(&r, |ui| {
                    for d in recent {
                        let path = d.display().to_string();
                        if Entry::new(&path).show(ui).clicked() {
                            n.folder = path;
                        }
                    }
                });
            });
            self.favorite_list(ui, n);
            if n.choice == Choice::Custom {
                field(ui, "Program", |ui| {
                    Field::new(&mut n.program).hint("python, wsl, C:\\tools\\app.exe").show(ui);
                });
                field(ui, "Arguments", |ui| {
                    Field::new(&mut n.args).hint("One per line").lines(2).show(ui);
                });
            }
            if n.choice == Choice::Claude {
                if matches!(self.cli, CliState::Missing) {
                    ui.label(RichText::new(NO_CLAUDE).color(theme::WAITING));
                }
                field(ui, "Conversation", |ui| {
                    let ways = [(Begin::New, "New"), (Begin::Pick, "Choose existing")];
                    segmented(ui, &mut n.begin, &ways, None);
                });
                if let Some(count) = self.agents_in(Path::new(n.folder.trim())) {
                    let agents = if count == 1 { "agent already uses" } else { "agents already use" };
                    let advice = "A Git worktree avoids colliding edits.";
                    note(ui, format!("{count} running {agents} this working tree. {advice}"), theme::WAITING);
                }
            }
            if Button::quiet(if n.more { "Fewer options" } else { "More options" }).show(ui).clicked() {
                n.more = !n.more;
            }
            if n.more {
                if n.choice == Choice::Claude {
                    field(ui, "Model", |ui| {
                        Field::new(&mut n.model).hint("Default").width(150.0).show(ui);
                        let any = "Default effort";
                        dropdown(ui, n.effort.unwrap_or(any), ui.available_width(), None, |ui| {
                            for e in std::iter::once(None).chain(EFFORTS.map(Some)) {
                                let entry = Entry::new(e.unwrap_or(any)).chosen(n.effort == e);
                                if entry.show(ui).clicked() {
                                    n.effort = e;
                                }
                            }
                        });
                    });
                } else if n.choice != Choice::Custom {
                    field(ui, "First command", |ui| {
                        Field::new(&mut n.startup).hint("Runs every time this terminal starts").show(ui);
                    });
                }
                field(ui, "Environment", |ui| {
                    Field::new(&mut n.env).hint("NAME=value, one per line").lines(2).show(ui);
                });
                hint(ui, "Environment values are kept in memory only and never saved.");
            }
            if let Some(e) = &n.error {
                ui.label(RichText::new(e).color(theme::ERROR));
            }
            let mut cancel = false;
            actions(ui, |ui| {
                create = answer(ui, "Open", None);
                cancel = Button::new("Cancel").show(ui).clicked();
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    several = Button::quiet("Prepare several")
                        .tip("Continues with these values")
                        .blocked(n.only_here())
                        .show(ui)
                        .clicked();
                });
            });
            cancel
        });
        if several {
            match n.entry() {
                Ok(e) => {
                    self.compose(Some(e));
                    return Outcome::Close;
                }
                Err(e) => n.error = Some(e),
            }
        }
        if create {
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
        let cwd = n.dir();
        if let Some(d) = &cwd
            && !(d.is_absolute() && d.is_dir())
        {
            return Err("This folder does not exist".into());
        }
        if n.choice == Choice::Custom && n.program.trim().is_empty() {
            return Err("Enter a program to run".into());
        }
        let kind = n.kind();
        let cwd = cwd.or_else(|| composer::home_of(&kind).filter(|_| !n.bare()));
        if cwd.is_none() && kind.is_claude() && !n.bare() {
            return Err("Choose a folder".into());
        }
        let w = self.doc.current();
        let base = match n.name.trim() {
            "" => n.usual_name(),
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
        s.env = environment(&n.env)?;
        let mut near = n.near;
        if let Some(g) = n.group.as_ref().and_then(|g| w.group(g)) {
            s.group = Some(g.id.clone());
            near = near.filter(|p| g.rect.contains(*p)).or(Some(g.inside().center()));
        }
        if let Some(near) = near {
            s.rect = w.free_slot(n.size.unwrap_or_else(|| self.default_size()), near);
        }
        Ok(s)
    }
}

fn environment(text: &str) -> Result<BTreeMap<String, String>, String> {
    let read = |l: &str| {
        let (name, value) = l.split_once('=').filter(|(name, _)| !name.trim().is_empty())?;
        Some((name.trim().to_owned(), value.to_owned()))
    };
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    lines.map(|l| read(l).ok_or_else(|| "Write environment values as NAME=value".to_owned())).collect()
}
