//! Modal dialogs: which one is open, and their shared parts.

pub(super) mod confirm;
mod diagnostics;
mod find;
mod name;
mod new_terminal;
mod palette;
mod paste;
mod settings;
mod worktree;

use eframe::egui::{self, Context, Event, Id, Key, RichText, Ui};

use super::chrome::notices::Notice;
use super::composer::Templates;
use super::controls::let_go;
use super::insert::Draft;
use super::mission::Mission;
use super::timeline::Timeline;
use super::widgets::{hint, panel};
use super::{App, Msg};
use crate::theme::{self, radius, size, space};
use new_terminal::New;
use palette::Palette;
use worktree::Trees;

pub use find::Find;
pub use name::Naming;
pub(super) use name::clean;
pub use settings::{Choice, Tab};

pub enum Dialog {
    New(Box<New>),
    Name {
        title: &'static str,
        value: String,
        target: Naming,
    },
    Close(Vec<String>),
    CloseEnded(Vec<String>),
    Restart(String),
    Kill(String),
    Quit,
    DeleteWorkspace,
    DeleteTemplate(usize),
    Paste {
        id: String,
        text: String,
    },
    Insert(Box<Draft>),
    Palette(Palette),
    Mission(Box<Mission>),
    Timeline(Box<Timeline>),
    Settings(Tab),
    Worktrees(Box<Trees>),
    GroupFolder(String),
    Restore,
    Resources,
    /// Its entries are in `App::launch`, where they stay when it closes.
    Compose,
    Templates(Box<Templates>),
}

impl Dialog {
    pub fn palette(sessions_only: bool) -> Self {
        Self::Palette(Palette { query: String::new(), cursor: 0, sessions_only })
    }
    pub fn name(title: &'static str, value: &str, target: Naming) -> Self {
        Self::Name { title, value: value.to_owned(), target }
    }
}

/// What the user decided this frame.
pub(super) enum Outcome {
    Keep,
    Close,
}

pub(super) fn modal<R>(ctx: &Context, width: f32, f: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    let r = egui::Modal::new(Id::unique("dialog"))
        .backdrop_color(egui::Color32::from_black_alpha(120))
        .frame(panel(ctx).inner_margin(space::L).corner_radius(radius::DIALOG))
        .show(ctx, |ui| {
            ui.set_width(width);
            f(ui)
        });
    let close = r.should_close();
    (r.inner, close)
}

pub(super) fn title(ui: &mut Ui, t: &str) {
    ui.label(RichText::new(t).font(theme::semibold(size::TITLE)).color(theme::TEXT));
    ui.add_space(space::XS);
}

impl App {
    pub(super) fn draw_dialogs(&mut self, ctx: &Context) {
        self.find_bar(ctx);
        let Some(mut d) = self.dialog.take() else {
            self.drawn_dialog = None;
            return;
        };
        let kind = Some(std::mem::discriminant(&d));
        if std::mem::replace(&mut self.drawn_dialog, kind) != kind {
            let_go(ctx);
            // It was pressed for what opened this dialog, which was not on the screen yet.
            ctx.input_mut(|i| {
                i.events.retain(|e| !matches!(e, Event::Key { key: Key::Enter, pressed: true, .. }))
            });
        }
        let outcome = match &mut d {
            Dialog::New(n) => self.new_dialog(ctx, n),
            Dialog::Name { title, value, target } => self.name_dialog(ctx, title, value, target),
            Dialog::Close(ids) => self.close_dialog(ctx, ids),
            Dialog::CloseEnded(ids) => self.close_ended_dialog(ctx, ids),
            Dialog::Restart(id) => self.restart_dialog(ctx, id),
            Dialog::Kill(id) => self.kill_dialog(ctx, id),
            Dialog::Quit => self.quit_dialog(ctx),
            Dialog::DeleteWorkspace => self.delete_workspace_dialog(ctx),
            Dialog::DeleteTemplate(i) => self.delete_template_dialog(ctx, *i),
            Dialog::Paste { id, text } => self.paste_dialog(ctx, id, text),
            Dialog::Insert(d) => self.insert_dialog(ctx, d),
            Dialog::Palette(p) => self.palette(ctx, p),
            Dialog::Mission(m) => self.mission(ctx, m),
            Dialog::Timeline(t) => self.timeline(ctx, t),
            Dialog::Settings(tab) => self.settings_dialog(ctx, tab),
            Dialog::Worktrees(t) => self.worktree_dialog(ctx, t),
            Dialog::Restore => self.restore_dialog(ctx),
            Dialog::Resources => self.resources_dialog(ctx),
            Dialog::Compose => self.composer_dialog(ctx),
            Dialog::Templates(t) => self.templates_dialog(ctx, t),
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
            self.drawn_dialog = None;
            let_go(ctx);
            ctx.request_repaint();
        }
    }

    pub(super) fn dialog_message(&mut self, m: Msg) {
        match (m, &mut self.dialog) {
            (Msg::Folders(key, dirs), _) => self.compose_folders(key, dirs),
            (Msg::Document(path, at), _) => self.link_document(path, at),
            (Msg::Reference(id, path, at), _) => self.reference_picked(id, path, at),
            (Msg::Found(path, found, show), _) => self.reference_found(path, found, show),
            (Msg::Folder(Some(p)), Some(Dialog::New(n))) => n.folder = p.display().to_string(),
            (Msg::Folder(Some(p)), Some(Dialog::Templates(t))) => t.set_base(p.display().to_string()),
            (Msg::TemplateRead(path, r), _) => self.template_read(path, r),
            (Msg::TemplateWritten(path, r), _) => self.template_written(&path, r),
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
                    let (entry, kind) = (t.entry, t.kind.clone());
                    self.worktree_chosen(entry, dir, kind);
                    if let Some(Dialog::New(n)) = &mut self.dialog {
                        n.unasked = true;
                    }
                }
                Err(e) => {
                    t.creating = false;
                    t.runs_programs = self.git.get(&t.dir).is_none_or(|g| !crate::git::is_inert(&g.worktree));
                    t.error = Some(e);
                }
            },
            (Msg::WorktreeCreated(Ok(dir)), _) => {
                let created = Notice::info(format!("Worktree created at {}", dir.display()));
                self.notify(created.offer("Open folder", move |app| {
                    if !crate::platform::shell::open_directory(&dir) {
                        app.error("The folder could not be opened");
                    }
                }));
            }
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
}
