//! Modal dialogs: new terminal, confirmations, palette, settings, worktrees and diagnostics.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Context, Id, Key, Layout, RichText, ScrollArea, Sense, TextEdit, Ui,
    ViewportCommand, vec2,
};

use super::status::elapsed;
use super::widgets::{danger, hint, icon_button, panel, primary, secondary, text};
use super::{App, CliState, Live, Msg, Restored, Start};
use crate::geometry as geo;
use crate::git::Worktree;
use crate::icons::{self, Icon};
use crate::model::{Kind, Session, Template, Workspace};
use crate::platform::process::{Usage, own_usage, pid_usage};
use crate::settings::{Action, Settings, Shortcut};
use crate::theme;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    General,
    Terminal,
    Attention,
    Shortcuts,
    Diagnostics,
}

pub enum Naming {
    NewWorkspace,
    Workspace(String),
    Session(String),
    Group(String),
    Template,
}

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
    folder: String,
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
    missing: Vec<PathBuf>,
    error: Option<String>,
}

pub struct Trees {
    dir: PathBuf,
    kind: Kind,
    list: Option<Result<Vec<Worktree>, String>>,
    branch: String,
    creating: bool,
    /// The repository configures programs that a checkout may start.
    runs_programs: bool,
    trusted: bool,
    error: Option<String>,
}

pub struct Palette {
    query: String,
    cursor: usize,
    sessions_only: bool,
}

pub enum Dialog {
    New(Box<New>),
    Name { title: &'static str, value: String, target: Naming },
    Close(Vec<String>),
    Kill(String),
    Quit,
    DeleteWorkspace,
    Paste { id: String, text: String },
    Palette(Palette),
    Settings(Tab),
    Worktrees(Box<Trees>),
    GroupFolder(String),
    Restore,
}

impl Dialog {
    pub fn palette(sessions_only: bool) -> Self {
        Self::Palette(Palette { query: String::new(), cursor: 0, sessions_only })
    }
    pub fn name(title: &'static str, value: &str, target: Naming) -> Self {
        Self::Name { title, value: value.to_owned(), target }
    }
}

pub struct Find {
    id: String,
    query: String,
    found: bool,
    fresh: bool,
}

impl Find {
    pub fn new(id: String) -> Self {
        Self { id, query: String::new(), found: true, fresh: true }
    }
}

/// Sampled only while the view is open.
pub struct Diagnostics {
    at: Instant,
    own: Usage,
    cpu: f32,
    children: Vec<(String, usize, Usage, f32)>,
}

/// What the user decided this frame.
enum Outcome {
    Keep,
    Close,
}

const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

fn modal<R>(ctx: &Context, width: f32, f: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    let r = egui::Modal::new(Id::unique("dialog"))
        .backdrop_color(egui::Color32::from_black_alpha(120))
        .frame(panel().inner_margin(18).corner_radius(10))
        .show(ctx, |ui| {
            ui.set_width(width);
            f(ui)
        });
    let close = r.should_close();
    (r.inner, close)
}

fn title(ui: &mut Ui, t: &str) {
    ui.label(RichText::new(t).font(theme::semibold(16.0)).color(theme::TEXT));
    ui.add_space(4.0);
}

fn field(ui: &mut Ui, label: &str, f: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(96.0, 28.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(96.0);
            ui.label(RichText::new(label).color(theme::SECONDARY));
        });
        f(ui);
    });
}

fn actions(ui: &mut Ui, f: impl FnOnce(&mut Ui)) {
    ui.add_space(10.0);
    ui.with_layout(Layout::right_to_left(Align::Center), f);
}

fn input(value: &mut String) -> TextEdit<'_> {
    TextEdit::singleline(value).margin(vec2(8.0, 6.0))
}

/// Text field that takes the keyboard when its dialog opens.
fn autofocus(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> egui::Response {
    let r = ui.add(input(value).hint_text(hint).desired_width(width));
    let key = Id::unique("autofocus");
    if ui.data(|d| d.get_temp::<bool>(key)) != Some(true) {
        r.request_focus();
        ui.data_mut(|d| d.insert_temp(key, true));
    }
    r
}

impl App {
    pub(super) fn draw_dialogs(&mut self, ctx: &Context) {
        self.find_bar(ctx);
        let Some(mut d) = self.dialog.take() else {
            ctx.data_mut(|m| m.remove::<bool>(Id::unique("autofocus")));
            self.diagnostics = None;
            return;
        };
        let outcome = match &mut d {
            Dialog::New(n) => self.new_dialog(ctx, n),
            Dialog::Name { title, value, target } => self.name_dialog(ctx, title, value, target),
            Dialog::Close(ids) => self.close_dialog(ctx, ids),
            Dialog::Kill(id) => self.kill_dialog(ctx, id),
            Dialog::Quit => self.quit_dialog(ctx),
            Dialog::DeleteWorkspace => self.delete_workspace_dialog(ctx),
            Dialog::Paste { id, text } => self.paste_dialog(ctx, id, text),
            Dialog::Palette(p) => self.palette(ctx, p),
            Dialog::Settings(tab) => self.settings_dialog(ctx, tab),
            Dialog::Worktrees(t) => self.worktree_dialog(ctx, t),
            Dialog::Restore => self.restore_dialog(ctx),
            Dialog::GroupFolder(_) => {
                let (_, close) =
                    modal(ctx, 300.0, |ui| hint(ui, "Choose a folder in the window that opened"));
                if close { Outcome::Close } else { Outcome::Keep }
            }
        };
        if matches!(outcome, Outcome::Close) && self.dialog.is_none() && !self.offers.is_empty() {
            self.dialog = Some(Dialog::Restore);
        }
        // An action may already have opened the next dialog.
        if matches!(outcome, Outcome::Keep) && self.dialog.is_none() {
            self.dialog = Some(d);
        } else {
            ctx.data_mut(|m| m.remove::<bool>(Id::unique("autofocus")));
            ctx.request_repaint();
        }
    }

    pub(super) fn dialog_message(&mut self, m: Msg) {
        match (m, &mut self.dialog) {
            (Msg::Folder(Some(p)), Some(Dialog::New(n))) => n.folder = p.display().to_string(),
            (Msg::MissingFavorites(m), Some(Dialog::New(n))) => n.missing = m,
            (Msg::Folder(dir), Some(Dialog::GroupFolder(id))) => {
                let id = id.clone();
                self.dialog = None;
                if let (Some(d), Some(g)) = (dir, self.doc.current_mut().group_mut(&id)) {
                    g.dir = Some(d);
                    self.touch();
                }
            }
            (Msg::Worktrees(r), Some(Dialog::Worktrees(t))) => t.list = Some(r),
            (Msg::WorktreeCreated(r), Some(Dialog::Worktrees(t))) => match r {
                Ok(dir) => {
                    let kind = t.kind.clone();
                    self.open_new_in(dir, kind, None);
                }
                Err(e) => {
                    t.creating = false;
                    t.runs_programs = self.git.get(&t.dir).is_none_or(|g| !crate::git::is_inert(&g.worktree));
                    t.error = Some(e);
                }
            },
            (Msg::WorktreeCreated(Ok(dir)), _) => self.info(format!("Worktree created at {}", dir.display())),
            (Msg::WorktreeCreated(Err(e)), _) => self.error(e),
            _ => {}
        }
    }

    pub(super) fn pick_folder(&self) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Folder(rfd::FileDialog::new().pick_folder()));
            ctx.request_repaint();
        });
    }

    // ---- New terminal ---------------------------------------------------------------------------

    pub(super) fn open_new(&mut self, group: Option<String>) {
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

    pub(super) fn open_new_in(&mut self, dir: PathBuf, kind: Kind, group: Option<String>) {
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

    fn new_dialog(&mut self, ctx: &Context, n: &mut New) -> Outcome {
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

    // ---- Small dialogs --------------------------------------------------------------------------

    fn name_dialog(&mut self, ctx: &Context, heading: &str, value: &mut String, target: &Naming) -> Outcome {
        let ((ok, cancel), dismissed) = modal(ctx, 340.0, |ui| {
            title(ui, heading);
            let r = autofocus(ui, value, "Name", 320.0);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let mut result = (enter, false);
            actions(ui, |ui| {
                result.0 |= primary(ui, !value.trim().is_empty(), "Save").clicked();
                result.1 = secondary(ui, "Cancel").clicked();
            });
            result
        });
        let name: String = value.trim().chars().filter(|c| !c.is_control()).take(80).collect();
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
                Naming::Session(id) => {
                    if let Some(h) = &self.hub {
                        h.rename(id, &name);
                    }
                    if let Some(s) = self.doc.session_mut(id) {
                        s.name = name;
                    }
                }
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

    /// Two-button question. Returns `Some(true)` when confirmed.
    fn confirm(ctx: &Context, heading: &str, body: impl FnOnce(&mut Ui), action: &str) -> Option<bool> {
        let (r, dismissed) = modal(ctx, 400.0, |ui| {
            title(ui, heading);
            body(ui);
            let mut r = None;
            actions(ui, |ui| {
                if danger(ui, action).clicked() {
                    r = Some(true);
                }
                let cancel = secondary(ui, "Cancel");
                // Enter must never confirm by accident.
                if ui.memory(|m| m.focused().is_none()) {
                    cancel.request_focus();
                }
                if cancel.clicked() {
                    r = Some(false);
                }
            });
            r
        });
        r.or(dismissed.then_some(false))
    }

    fn list_running(&self, ui: &mut Ui, ids: &[String]) {
        for id in ids.iter().take(8) {
            if let Some((_, s)) = self.doc.locate(id)
                && self.live.get(id).is_some_and(Live::running)
            {
                let st = self.status(s);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    icons::draw(ui.painter(), st.kind.icon(), r, st.kind.color());
                    ui.label(RichText::new(&s.name).color(theme::TEXT));
                    ui.label(RichText::new(st.kind.label()).color(theme::SECONDARY));
                });
            }
        }
        if ids.len() > 8 {
            hint(ui, format!("and {} more", ids.len() - 8));
        }
    }

    fn close_dialog(&mut self, ctx: &Context, ids: &[String]) -> Outcome {
        let heading = if ids.len() == 1 {
            "Close this terminal?".to_owned()
        } else {
            format!("Close {} terminals?", ids.len())
        };
        let r = Self::confirm(
            ctx,
            &heading,
            |ui| {
                self.list_running(ui, ids);
                ui.label("Its process is still running. Orbit asks it to exit, then ends it after five seconds. Claude conversations can be resumed later.");
            },
            "Close",
        );
        match r {
            Some(true) => {
                for id in ids {
                    self.remove_session(id);
                }
                Outcome::Close
            }
            Some(false) => Outcome::Close,
            None => Outcome::Keep,
        }
    }

    fn kill_dialog(&mut self, ctx: &Context, id: &str) -> Outcome {
        let n = self.terminal(id).map_or(0, |t| t.pty().process_ids().len());
        let r = Self::confirm(
            ctx,
            "End all its processes?",
            |ui| {
                ui.label(format!("{n} process{} started by this terminal will be ended immediately. Unsaved work in them is lost.", if n == 1 { "" } else { "es" }));
            },
            "End processes",
        );
        if r == Some(true)
            && let Some(t) = self.terminal(id)
        {
            t.pty().kill_tree();
        }
        if r.is_some() { Outcome::Close } else { Outcome::Keep }
    }

    fn quit_dialog(&mut self, ctx: &Context) -> Outcome {
        let ids: Vec<String> =
            self.live.iter().filter(|(_, l)| l.running()).map(|(i, _)| i.clone()).collect();
        let r = Self::confirm(
            ctx,
            "Quit Orbit?",
            |ui| {
                self.list_running(ui, &ids);
                ui.label("Running terminals will be closed. Your layout is saved and Claude conversations can be resumed next time.");
            },
            "Quit",
        );
        if r == Some(true) || ids.is_empty() {
            self.allow_close = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return Outcome::Close;
        }
        if r.is_some() { Outcome::Close } else { Outcome::Keep }
    }

    fn delete_workspace_dialog(&mut self, ctx: &Context) -> Outcome {
        let ids: Vec<String> = self.doc.current().sessions.iter().map(|s| s.id.clone()).collect();
        let r = Self::confirm(
            ctx,
            &format!("Delete {}?", self.doc.current().name),
            |ui| {
                self.list_running(ui, &ids);
                ui.label(format!("Its layout and {} terminal{} are removed from Orbit. Files and conversations are not touched.", ids.len(), if ids.len() == 1 { "" } else { "s" }));
            },
            "Delete",
        );
        if r == Some(true) && self.doc.workspaces.len() > 1 {
            for id in &ids {
                self.remove_session(id);
            }
            let gone = self.doc.active;
            self.switch_workspace(if gone == 0 { 1 } else { 0 });
            self.doc.workspaces.remove(gone);
            self.doc.active = 0;
            self.touch();
        }
        if r.is_some() { Outcome::Close } else { Outcome::Keep }
    }

    /// Nothing is saved over the damaged file before an answer, so Escape does not close this.
    fn restore_dialog(&mut self, ctx: &Context) -> Outcome {
        let Some(offer) = self.offers.first() else { return Outcome::Close };
        let age = offer.saved.elapsed().unwrap_or_default().as_millis() as u64;
        let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
        let (heading, holds, without) = match &offer.data {
            Restored::Document(d) => (
                "Restore your workspaces?",
                format!(
                    " It holds {} and {}.",
                    count(d.workspaces.len(), "workspace"),
                    count(d.workspaces.iter().map(|w| w.sessions.len()).sum(), "terminal")
                ),
                "Start empty",
            ),
            Restored::Settings(_) => ("Restore your settings?", String::new(), "Use defaults"),
        };
        let (answer, _) = modal(ctx, 420.0, |ui| {
            title(ui, heading);
            ui.label(format!(
                "{} is damaged. Orbit has a copy saved {} ago.{holds}",
                offer.file,
                elapsed(age)
            ));
            hint(ui, "The damaged file is kept. Starting empty keeps the copy too.");
            let mut answer = None;
            actions(ui, |ui| {
                if primary(ui, true, "Restore").clicked() {
                    answer = Some(true);
                }
                if secondary(ui, without).clicked() {
                    answer = Some(false);
                }
            });
            answer
        });
        let Some(restore) = answer else { return Outcome::Keep };
        self.answer_offer(restore);
        // The next question must not start on the button that answered this one.
        ctx.memory_mut(|m| m.stop_text_input());
        Outcome::Close
    }

    fn paste_dialog(&mut self, ctx: &Context, id: &str, content: &str) -> Outcome {
        let lines = content.lines().count();
        let ((ok, cancel), dismissed) = modal(ctx, 460.0, |ui| {
            title(ui, &format!("Paste {lines} lines?"));
            ui.label("This shell runs each line as soon as it arrives.");
            egui::Frame::new().fill(theme::CANVAS).corner_radius(6).inner_margin(8).show(ui, |ui| {
                // Everything is shown, with control characters visible: this is what will run.
                let rows = paste_rows(content);
                ui.spacing_mut().item_spacing.y = 0.0;
                ScrollArea::vertical().max_height(180.0).show_rows(ui, 17.0, rows.len(), |ui, range| {
                    ui.set_width(ui.available_width());
                    for r in &rows[range] {
                        let shown: String = r.chars().map(visible_char).collect();
                        ui.add(
                            egui::Label::new(RichText::new(shown).monospace().color(theme::TEXT)).extend(),
                        );
                    }
                });
            });
            let mut r = (false, false);
            actions(ui, |ui| {
                r.0 = primary(ui, true, "Paste").clicked();
                r.1 = secondary(ui, "Cancel").clicked();
            });
            r
        });
        if ok {
            self.paste_now(id, content);
        }
        if ok || cancel || dismissed { Outcome::Close } else { Outcome::Keep }
    }

    // ---- Command palette ------------------------------------------------------------------------

    fn palette(&mut self, ctx: &Context, p: &mut Palette) -> Outcome {
        enum Go {
            Session(String),
            Action(Action),
            Workspace(usize),
            Template(usize),
        }
        struct Item {
            icon: Icon,
            color: egui::Color32,
            label: String,
            detail: String,
            go: Go,
        }
        let mut items: Vec<Item> = Vec::new();
        for (i, w) in self.doc.workspaces.iter().enumerate() {
            for s in &w.sessions {
                let st = self.status(s);
                let branch = s.cwd.as_ref().and_then(|d| self.git.get(d)).map(|g| g.branch);
                let place: Vec<String> = [
                    s.project(),
                    branch,
                    (i != self.doc.active).then(|| w.name.clone()),
                    Some(st.kind.label().to_owned()),
                ]
                .into_iter()
                .flatten()
                .collect();
                items.push(Item {
                    icon: st.kind.icon(),
                    color: st.kind.color(),
                    label: s.name.clone(),
                    detail: place.join(" · "),
                    go: Go::Session(s.id.clone()),
                });
            }
        }
        if !p.sessions_only {
            for a in Action::ALL.iter().filter(|a| !matches!(a, Action::Palette)) {
                items.push(Item {
                    icon: Icon::ChevronRight,
                    color: theme::MUTED,
                    label: a.label().into(),
                    detail: self.settings.shortcut(*a).map(|s| s.to_string()).unwrap_or_default(),
                    go: Go::Action(*a),
                });
            }
            for (i, w) in self.doc.workspaces.iter().enumerate().filter(|(i, _)| *i != self.doc.active) {
                items.push(Item {
                    icon: Icon::Orbit,
                    color: theme::MUTED,
                    label: format!("Go to {}", w.name),
                    detail: "Workspace".into(),
                    go: Go::Workspace(i),
                });
            }
            for (i, t) in self.doc.templates.iter().enumerate() {
                items.push(Item {
                    icon: Icon::Grid,
                    color: theme::MUTED,
                    label: format!("Open {}", t.name),
                    detail: "Template".into(),
                    go: Go::Template(i),
                });
            }
        }
        let mut ranked: Vec<(i32, usize)> = items
            .iter()
            .enumerate()
            .filter_map(|(i, it)| {
                Some((
                    score(&p.query, &it.label).or_else(|| score(&p.query, &it.detail).map(|s| s + 100))?,
                    i,
                ))
            })
            .collect();
        ranked.sort();
        let (up, down, enter) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, Key::Enter),
            )
        });
        if !ranked.is_empty() {
            p.cursor = p.cursor.min(ranked.len() - 1);
            if down {
                p.cursor = (p.cursor + 1) % ranked.len();
            }
            if up {
                p.cursor = (p.cursor + ranked.len() - 1) % ranked.len();
            }
        }
        let mut chosen = enter.then(|| ranked.get(p.cursor).map(|r| r.1)).flatten();
        let r = egui::Modal::new(Id::unique("palette"))
            .area(
                egui::Modal::default_area(Id::unique("palette")).anchor(Align2::CENTER_TOP, vec2(0.0, 90.0)),
            )
            .backdrop_color(egui::Color32::from_black_alpha(90))
            .frame(panel().inner_margin(8).corner_radius(10))
            .show(ctx, |ui| {
                ui.set_width(520.0);
                let words = if p.sessions_only { "Search sessions" } else { "Search sessions and commands" };
                if autofocus(ui, &mut p.query, words, 504.0).changed() {
                    p.cursor = 0;
                }
                ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    if ranked.is_empty() {
                        ui.add_space(8.0);
                        ui.vertical_centered(|ui| hint(ui, "Nothing matches"));
                    }
                    for (row, (_, i)) in ranked.iter().enumerate() {
                        let it = &items[*i];
                        let (rect, r) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                        if row == p.cursor {
                            ui.painter().rect_filled(rect, 6.0, theme::HOVER);
                            if up || down {
                                r.scroll_to_me(None);
                            }
                        } else if r.hovered() {
                            ui.painter().rect_filled(rect, 6.0, theme::RAISED);
                        }
                        let c = rect.left_center();
                        icons::draw(
                            ui.painter(),
                            it.icon,
                            egui::Rect::from_center_size(c + vec2(18.0, 0.0), vec2(15.0, 15.0)),
                            it.color,
                        );
                        let used = text(
                            ui.painter(),
                            c + vec2(36.0, 0.0),
                            &it.label,
                            theme::ui_font(13.0),
                            theme::TEXT,
                            280.0,
                        );
                        let g = super::widgets::elided(
                            ui.painter(),
                            &it.detail,
                            theme::ui_font(12.0),
                            theme::MUTED,
                            rect.width() - used - 60.0,
                        );
                        let at = rect.right_center() - vec2(10.0 + g.size().x, g.size().y / 2.0);
                        ui.painter().galley(at, g, theme::MUTED);
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &it.label));
                        if r.clicked() {
                            chosen = Some(*i);
                        }
                    }
                });
            });
        let dismissed = r.should_close();
        if let Some(i) = chosen {
            match &items[i].go {
                Go::Session(id) => self.focus_session(id),
                Go::Action(a) => self.actions.push(*a),
                Go::Workspace(i) => self.switch_workspace(*i),
                Go::Template(i) => self.open_template(*i),
            }
            return Outcome::Close;
        }
        if dismissed { Outcome::Close } else { Outcome::Keep }
    }

    // ---- Find -----------------------------------------------------------------------------------

    fn find_bar(&mut self, ctx: &Context) {
        let Some(mut f) = self.find.take() else { return };
        if self.terminal(&f.id).is_none() || self.dialog.is_some() {
            return;
        }
        let mut step = None;
        let mut close = false;
        egui::Area::new(Id::unique("find"))
            .anchor(Align2::RIGHT_TOP, vec2(-14.0, 62.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                panel().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let r =
                            ui.add(input(&mut f.query).hint_text("Find in terminal").desired_width(210.0));
                        if std::mem::take(&mut f.fresh) {
                            r.request_focus();
                        }
                        let (enter, shift) = ui.input(|i| (i.key_pressed(Key::Enter), i.modifiers.shift));
                        if r.changed() {
                            step = Some(true);
                        }
                        if r.lost_focus() && enter {
                            step = Some(!shift);
                            r.request_focus();
                        }
                        if !f.found && !f.query.is_empty() {
                            ui.label(RichText::new("No match").color(theme::WAITING));
                        }
                        if icon_button(ui, Icon::ChevronDown, "Next match (Enter)").clicked() {
                            step = Some(true);
                        }
                        close = icon_button(ui, Icon::Close, "Close (Esc)").clicked()
                            || ui.input(|i| i.key_pressed(Key::Escape));
                    });
                });
            });
        if let (Some(forward), Some(t)) = (step, self.live.get_mut(&f.id).and_then(|l| l.term.as_mut())) {
            f.found = t.find(&f.query, forward);
        }
        if !close {
            self.find = Some(f);
        }
    }

    // ---- Worktrees ------------------------------------------------------------------------------

    pub(super) fn open_worktrees(&mut self, id: &str, dir: &Path) {
        let kind = self.doc.current().session(id).map_or(Kind::Claude, |s| s.kind.clone());
        let (tx, ctx, at) = (self.tx.clone(), self.ctx.clone(), dir.to_owned());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Worktrees(crate::git::worktrees(&at)));
            ctx.request_repaint();
        });
        self.dialog = Some(Dialog::Worktrees(Box::new(Trees {
            dir: dir.to_owned(),
            kind,
            list: None,
            branch: String::new(),
            creating: false,
            runs_programs: self.git.get(dir).is_none_or(|g| !crate::git::is_inert(&g.worktree)),
            trusted: false,
            error: None,
        })));
    }

    fn worktree_dialog(&mut self, ctx: &Context, t: &mut Trees) -> Outcome {
        let mut open = None;
        let (cancel, dismissed) = modal(ctx, 500.0, |ui| {
            title(ui, "Git worktrees");
            match &t.list {
                None => hint(ui, "Reading worktrees"),
                Some(Err(e)) => {
                    ui.label(RichText::new(e).color(theme::ERROR));
                }
                Some(Ok(list)) => {
                    ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                        for w in list {
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(vec2(390.0, 38.0), Sense::hover());
                                let branch = w.branch.as_deref().unwrap_or("Detached");
                                text(
                                    ui.painter(),
                                    rect.left_top() + vec2(4.0, 11.0),
                                    branch,
                                    theme::semibold(13.0),
                                    theme::TEXT,
                                    380.0,
                                );
                                text(
                                    ui.painter(),
                                    rect.left_top() + vec2(4.0, 28.0),
                                    &w.path.display().to_string(),
                                    theme::ui_font(12.0),
                                    theme::MUTED,
                                    380.0,
                                );
                                if ui.button("Open here").clicked() {
                                    open = Some(w.path.clone());
                                }
                            });
                        }
                    });
                }
            }
            ui.separator();
            ui.label(RichText::new("New worktree").color(theme::TEXT));
            let root = self.git.get(&t.dir).map(|g| g.worktree).unwrap_or_else(|| t.dir.clone());
            let target = crate::git::valid_branch(t.branch.trim())
                .then(|| crate::git::worktree_path(&root, t.branch.trim()))
                .flatten();
            ui.horizontal(|ui| {
                ui.add(input(&mut t.branch).hint_text("New branch name").desired_width(280.0));
                let ready = target.is_some() && !t.creating && (t.trusted || !t.runs_programs);
                if ui
                    .add_enabled(ready, egui::Button::new(if t.creating { "Creating" } else { "Create" }))
                    .clicked()
                {
                    t.creating = true;
                    t.error = None;
                    let (tx, ctx, dir, branch, trusted) = (
                        self.tx.clone(),
                        self.ctx.clone(),
                        t.dir.clone(),
                        t.branch.trim().to_owned(),
                        t.trusted,
                    );
                    std::thread::spawn(move || {
                        let _ = tx
                            .send(Msg::WorktreeCreated(crate::git::create_worktree(&dir, &branch, trusted)));
                        ctx.request_repaint();
                    });
                }
            });
            if t.runs_programs {
                ui.label(RichText::new("This repository has its own Git settings, which can start programs when files are checked out.").color(theme::WAITING).size(12.0));
                ui.checkbox(&mut t.trusted, "I trust this repository");
            }
            match &target {
                Some(p) => hint(ui, format!("Creates a branch and a folder at {}", p.display())),
                None => hint(ui, "Orbit never deletes worktrees or branches."),
            }
            if let Some(e) = &t.error {
                ui.label(RichText::new(e).color(theme::ERROR));
            }
            let mut cancel = false;
            actions(ui, |ui| cancel = secondary(ui, "Close").clicked());
            cancel
        });
        if let Some(d) = open {
            self.open_new_in(d, t.kind.clone(), None);
            return Outcome::Close;
        }
        if cancel || dismissed { Outcome::Close } else { Outcome::Keep }
    }

    // ---- Settings -------------------------------------------------------------------------------

    fn settings_dialog(&mut self, ctx: &Context, tab: &mut Tab) -> Outcome {
        let before = self.settings.clone();
        let (done, dismissed) = modal(ctx, 560.0, |ui| {
            title(ui, "Settings");
            ui.horizontal(|ui| {
                for (t, l) in [
                    (Tab::General, "General"),
                    (Tab::Terminal, "Terminal"),
                    (Tab::Attention, "Attention"),
                    (Tab::Shortcuts, "Shortcuts"),
                    (Tab::Diagnostics, "Diagnostics"),
                ] {
                    ui.selectable_value(tab, t, l);
                }
            });
            ui.separator();
            ScrollArea::vertical().max_height(400.0).min_scrolled_height(300.0).show(ui, |ui| {
                ui.set_min_height(300.0);
                ui.set_width(ui.available_width());
                match tab {
                    Tab::General => self.general_tab(ui),
                    Tab::Terminal => self.terminal_tab(ui),
                    Tab::Attention => self.attention_tab(ui),
                    Tab::Shortcuts => self.shortcuts_tab(ui),
                    Tab::Diagnostics => self.diagnostics_tab(ui),
                }
            });
            let mut done = false;
            actions(ui, |ui| done = primary(ui, true, "Done").clicked());
            done
        });
        if *tab != Tab::Diagnostics {
            self.diagnostics = None;
        }
        if self.settings != before {
            if self.settings.font_family != before.font_family {
                self.ctx.set_fonts(theme::fonts(self.settings.font_family.as_deref()));
            }
            self.save_settings();
        }
        if done || dismissed {
            self.diagnostics = None;
            return Outcome::Close;
        }
        Outcome::Keep
    }

    fn general_tab(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        ui.checkbox(&mut s.reduced_motion, "Reduce motion");
        ui.checkbox(&mut s.snapping, "Snap to neighbours while moving (hold Alt to override)");
        ui.checkbox(&mut s.show_grid, "Show the dot grid");
        ui.checkbox(&mut s.show_minimap, "Show the minimap");
        ui.checkbox(&mut s.show_load, "Show CPU, memory and GPU load");
        ui.checkbox(&mut s.reopen_sessions, "Start every terminal when Orbit opens");
        if s.reopen_sessions {
            hint(ui, "Each Claude session is a separate process. Many at once can slow this computer.");
        }
        field(ui, "Zoom speed", |ui| {
            ui.add(egui::Slider::new(&mut s.zoom_sensitivity, 0.2..=4.0).logarithmic(true).show_value(true));
        });
        ui.checkbox(&mut s.git_dirty, "Show uncommitted changes");
        hint(
            ui,
            "Runs git status in the background for your session folders. Repositories whose configuration can start programs are skipped.",
        );
        ui.add_space(8.0);
        ui.label(RichText::new("Claude Code").color(theme::TEXT));
        match &self.cli {
            CliState::Searching => hint(ui, "Looking for Claude Code"),
            CliState::Missing => {
                ui.label(RichText::new("Not found").color(theme::WAITING));
            }
            CliState::Found(c) => {
                let v = c.version.map_or("unknown version".into(), |v| v.to_string());
                ui.label(format!("{v} at {}", c.launch.program.display()));
                if !c.integrated() {
                    ui.label(
                        RichText::new(format!(
                            "Update to {} or later to see session state.",
                            crate::claude::hooks::MIN_INTEGRATED
                        ))
                        .color(theme::WAITING),
                    );
                }
            }
        }
        let mut path = self.settings.claude_path.clone().unwrap_or_default();
        let mut retry = false;
        field(ui, "Location", |ui| {
            ui.add(input(&mut path).hint_text("Found automatically").desired_width(300.0));
            retry = ui.button("Check").clicked();
        });
        self.settings.claude_path = Some(path).filter(|p| !p.trim().is_empty());
        if retry {
            self.find_cli();
        }
        hint(
            ui,
            "Orbit adds its own hooks to each session it starts. Your Claude settings files are never changed.",
        );
    }

    fn terminal_tab(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        field(ui, "Font", |ui| {
            let current = s.font_family.clone().unwrap_or_else(|| theme::MONO_FONTS[0].0.to_owned());
            egui::ComboBox::from_id_salt("font").selected_text(&current).show_ui(ui, |ui| {
                for (name, ..) in theme::MONO_FONTS {
                    if ui.selectable_label(current == *name, *name).clicked() {
                        s.font_family = Some((*name).to_owned());
                    }
                }
            });
        });
        field(ui, "Size", |ui| {
            ui.add(egui::Slider::new(&mut s.font_size, 8.0..=28.0).step_by(1.0));
        });
        hint(ui, "Changing the font changes how many columns fit, so running programs redraw.");
        field(ui, "Scrollback", |ui| {
            ui.add(egui::Slider::new(&mut s.scrollback, 100..=50_000).logarithmic(true).suffix(" lines"));
        });
        ui.checkbox(&mut s.terminal_clipboard, "Let the active terminal copy to the clipboard");
        hint(ui, "Programs can never read the clipboard.");
        field(ui, "New terminals", |ui| {
            for (k, l) in [
                (Kind::Claude, "Claude Code"),
                (Kind::PowerShell, "PowerShell"),
                (Kind::Cmd, "Command Prompt"),
            ] {
                ui.selectable_value(&mut s.default_kind, k, l);
            }
        });
    }

    fn attention_tab(&mut self, ui: &mut Ui) {
        ui.label("Windows notifications, only while Orbit is in the background:");
        ui.checkbox(&mut self.settings.notify_actions, "Permissions, questions and errors");
        ui.checkbox(&mut self.settings.notify_finished, "Finished responses");
        hint(ui, "Notifications contain the session name and the reason, never terminal content.");
        ui.add_space(8.0);
        for k in [
            super::StatusKind::Error,
            super::StatusKind::Permission,
            super::StatusKind::Question,
            super::StatusKind::Limited,
            super::StatusKind::Finished,
            super::StatusKind::Working,
            super::StatusKind::Idle,
            super::StatusKind::Unknown,
        ] {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                icons::draw(ui.painter(), k.icon(), r.shrink(1.0), k.color());
                ui.label(RichText::new(k.label()).color(theme::TEXT));
            });
        }
        hint(ui, "Acknowledging hides the alert. The session keeps waiting until you answer it.");
    }

    fn shortcuts_tab(&mut self, ui: &mut Ui) {
        hint(ui, "Click a shortcut, then press the new combination. Backspace removes it, Escape cancels.");
        let editing = Id::unique("shortcut-edit");
        let current: Option<Action> = ui.data(|d| d.get_temp(editing));
        if let Some(a) = current {
            let pressed = ui.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                    _ => None,
                })
            });
            if let Some((key, m)) = pressed {
                let shortcut =
                    Shortcut { modifiers: egui::Modifiers { command: false, mac_cmd: false, ..m }, key };
                match key {
                    Key::Escape => {}
                    Key::Backspace => {
                        self.settings.shortcuts.insert(a, String::new());
                    }
                    _ => {
                        let stored = shortcut.stored();
                        let taken = Action::ALL
                            .iter()
                            .find(|o| **o != a && self.settings.shortcut(**o) == Some(shortcut));
                        if let Some(o) = taken {
                            let words = format!("{shortcut} already belongs to {}", o.label());
                            self.error(words);
                        } else {
                            self.settings.shortcuts.insert(a, stored);
                        }
                    }
                }
                ui.data_mut(|d| d.remove::<Action>(editing));
            }
        }
        for a in Action::ALL {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(vec2(280.0, 26.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_min_width(280.0);
                    ui.label(RichText::new(a.label()).color(theme::TEXT));
                });
                let label = if current == Some(*a) {
                    "Press keys".into()
                } else {
                    self.settings.shortcut(*a).map_or("None".into(), |s| s.to_string())
                };
                if ui.add_sized(vec2(150.0, 26.0), egui::Button::new(label)).clicked() {
                    ui.data_mut(|d| d.insert_temp(editing, *a));
                }
                let limited = self.settings.shortcut(*a).is_some_and(|s| !s.works_in_terminal());
                if limited && !matches!(a, Action::Undo | Action::Redo) {
                    ui.label(RichText::new("Not while typing").color(theme::WAITING).size(12.0))
                        .on_hover_text(
                            "Terminals keep plain Ctrl and Alt combinations. Use Ctrl+Shift or Ctrl+Alt.",
                        );
                }
            });
        }
        if ui.button("Restore defaults").clicked() {
            self.settings.shortcuts = Settings::default().shortcuts;
        }
    }

    fn diagnostics_tab(&mut self, ui: &mut Ui) {
        let due = self.diagnostics.as_ref().is_none_or(|d| d.at.elapsed() >= Duration::from_secs(2));
        if due {
            self.sample();
        }
        ui.ctx().request_repaint_after(Duration::from_secs(2));
        let Some(d) = &self.diagnostics else { return };
        let mb = |b: u64| format!("{:.0} MB", b as f64 / 1_048_576.0);
        egui::Grid::new("diagnostics").num_columns(5).spacing(vec2(18.0, 6.0)).show(ui, |ui| {
            for h in ["", "Processes", "Private", "Working set", "CPU"] {
                ui.label(RichText::new(h).color(theme::MUTED));
            }
            ui.end_row();
            ui.label(RichText::new("Orbit").color(theme::TEXT));
            ui.label("1");
            ui.label(mb(d.own.private_bytes));
            ui.label(mb(d.own.working_set));
            ui.label(format!("{:.1}%", d.cpu));
            ui.end_row();
            for (name, n, u, cpu) in &d.children {
                ui.add_sized(
                    vec2(150.0, 18.0),
                    egui::Label::new(RichText::new(name).color(theme::TEXT)).truncate(),
                );
                ui.label(n.to_string());
                ui.label(mb(u.private_bytes));
                ui.label(mb(u.working_set));
                ui.label(format!("{cpu:.1}%"));
                ui.end_row();
            }
        });
        ui.separator();
        let mut times = self.frame_times.clone();
        times.sort_by(f32::total_cmp);
        if !times.is_empty() {
            let at = |q: f32| times[((times.len() - 1) as f32 * q) as usize];
            ui.label(format!("Frame work: median {:.1} ms, 95th percentile {:.1} ms", at(0.5), at(0.95)));
        }
        if let Some(h) = &self.hub {
            use std::sync::atomic::Ordering::Relaxed;
            ui.label(format!(
                "Claude events: {} accepted, {} rejected",
                h.accepted.load(Relaxed),
                h.rejected.load(Relaxed)
            ));
        }
        hint(ui, format!("Data folder: {}", self.dir.display()));
        hint(ui, format!("Orbit {}", env!("CARGO_PKG_VERSION")));
    }

    fn sample(&mut self) {
        let cores = std::thread::available_parallelism().map_or(1, usize::from) as f32;
        let now = Instant::now();
        let old = self.diagnostics.take();
        let span = old.as_ref().map(|o| now.duration_since(o.at).as_secs_f32().max(0.1));
        let percent = |new: u64, old: u64| {
            span.map_or(0.0, |s| new.saturating_sub(old) as f32 / 1e7 / s / cores * 100.0)
        };
        let own = own_usage();
        let mut children = Vec::new();
        for s in self.doc.workspaces.iter().flat_map(|w| &w.sessions) {
            let Some(t) = self.terminal(&s.id).filter(|t| t.pty().is_running()) else { continue };
            let pids = t.pty().process_ids();
            let mut u = Usage::default();
            pids.iter().filter_map(|p| pid_usage(*p)).for_each(|x| u += x);
            let before = old
                .as_ref()
                .and_then(|o| o.children.iter().find(|c| c.0 == s.name))
                .map_or(u.cpu_time, |c| c.2.cpu_time);
            children.push((s.name.clone(), pids.len(), u, percent(u.cpu_time, before)));
        }
        let cpu = percent(own.cpu_time, old.as_ref().map_or(own.cpu_time, |o| o.own.cpu_time));
        self.diagnostics = Some(Diagnostics { at: now, own, cpu, children });
    }
}

const PASTE_COLUMNS: usize = 56;

/// Lines of a paste, long ones folded, borrowing from the text.
fn paste_rows(text: &str) -> Vec<&str> {
    let mut rows = Vec::new();
    for mut line in text.split(['\n', '\r']) {
        while let Some((cut, _)) = line.char_indices().nth(PASTE_COLUMNS) {
            rows.push(&line[..cut]);
            line = &line[cut..];
        }
        rows.push(line);
    }
    rows
}

fn visible_char(c: char) -> char {
    match c {
        '\t' => ' ',
        '\0'..='\x1f' => char::from_u32(0x2400 + c as u32).unwrap_or('?'),
        c if c.is_control() => '\u{fffd}',
        // Direction overrides could make text read differently from what runs.
        '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200b}'..='\u{200f}' => '\u{fffd}',
        c => c,
    }
}

/// Fuzzy rank, lower is better: prefix, word start, substring, then scattered letters.
fn score(query: &str, text: &str) -> Option<i32> {
    let (q, t) = (query.trim().to_lowercase(), text.to_lowercase());
    if q.is_empty() || t.starts_with(&q) {
        return Some(0);
    }
    if let Some(i) = t.find(&q) {
        return Some(if t[..i].ends_with([' ', '-', '_', '/']) { 5 } else { 10 });
    }
    let mut rest = t.chars();
    let mut gaps = 0;
    for c in q.chars().filter(|c| !c.is_whitespace()) {
        gaps += rest.position(|x| x == c)? as i32;
    }
    Some(20 + gaps)
}

#[cfg(test)]
mod tests {
    use super::score;

    #[test]
    fn paste_preview_hides_nothing() {
        let long = "x".repeat(200);
        let text = format!("a\n{long}\nrm\x1b\u{202e}z");
        let rows = super::paste_rows(&text);
        assert_eq!(rows.concat(), text.replace('\n', ""));
        assert!(rows.iter().all(|r| r.chars().count() <= super::PASTE_COLUMNS));
        assert_eq!("\x1b\u{202e}z".chars().map(super::visible_char).collect::<String>(), "␛\u{fffd}z");
    }

    #[test]
    fn palette_ranking() {
        let rank = |q, t| score(q, t).unwrap_or(i32::MAX);
        assert!(rank("fit", "Fit all") < rank("fit", "Outfit"));
        assert!(rank("all", "Fit all") < rank("all", "Install"));
        assert!(rank("nt", "New terminal") < i32::MAX);
        assert_eq!(score("xyz", "New terminal"), None);
        assert_eq!(score("lanimret", "terminal"), None);
    }
}
