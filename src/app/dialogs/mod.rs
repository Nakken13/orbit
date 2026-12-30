//! Modal dialogs: which one is open, and their shared parts.

mod confirm;
mod diagnostics;
mod find;
mod name;
mod new_terminal;
mod palette;
mod paste;
mod settings;
mod worktree;

use eframe::egui::{self, Align, Context, Id, Layout, RichText, TextEdit, Ui, Vec2, vec2};

use super::widgets::{hint, panel};
use super::{App, Msg};
use crate::theme::{self, icon, radius, size, space};
use new_terminal::New;
use palette::Palette;
use worktree::Trees;

pub use diagnostics::Diagnostics;
pub use find::Find;
pub use name::Naming;
pub use settings::{Choice, Tab};

/// Between the border of a text field and its text.
const FIELD_MARGIN: Vec2 = vec2(space::S, 6.0);
/// Column of the labels before the fields.
const LABEL: Vec2 = vec2(96.0, icon::HIT);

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

fn field(ui: &mut Ui, label: &str, f: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(LABEL, Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(LABEL.x);
            ui.label(RichText::new(label).color(theme::SECONDARY));
        });
        f(ui);
    });
}

pub(super) fn actions(ui: &mut Ui, f: impl FnOnce(&mut Ui)) {
    ui.add_space(space::M);
    ui.with_layout(Layout::right_to_left(Align::Center), f);
}

fn input(value: &mut String) -> TextEdit<'_> {
    TextEdit::singleline(value).margin(FIELD_MARGIN)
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
}
