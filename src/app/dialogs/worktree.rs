//! Git worktrees.

use std::path::{Path, PathBuf};

use eframe::egui::{Context, Rangef, RichText, Sense, Ui, vec2};

use super::{Dialog, Outcome, modal, title};
use crate::app::controls::{Blank, Button, Field, actions, answer, autofocus, checkbox, scroll};
use crate::app::widgets::{hint, note, text};
use crate::app::{App, Msg};
use crate::git::Worktree;
use crate::model::Kind;
use crate::theme::{self, size, space};

pub struct Trees {
    pub(super) dir: PathBuf,
    /// The entry of the composer that gets the chosen folder.
    pub(in crate::app) entry: Option<u64>,
    pub(super) kind: Kind,
    pub(super) list: Option<Result<Vec<Worktree>, String>>,
    branch: String,
    pub(super) creating: bool,
    /// The repository configures programs that a checkout may start.
    pub(super) runs_programs: bool,
    trusted: bool,
    pub(super) error: Option<String>,
}

impl App {
    pub(in crate::app) fn open_worktrees(&mut self, id: &str, dir: &Path) {
        let kind = self.doc.current().session(id).map_or(Kind::Claude, |s| s.kind.clone());
        let (tx, ctx, at) = (self.tx.clone(), self.ctx.clone(), dir.to_owned());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Worktrees(crate::git::worktrees(&at)));
            ctx.request_repaint();
        });
        self.dialog = Some(Dialog::Worktrees(Box::new(Trees {
            dir: dir.to_owned(),
            entry: None,
            kind,
            list: None,
            branch: String::new(),
            creating: false,
            runs_programs: self.git.get(dir).is_none_or(|g| !crate::git::is_inert(&g.worktree)),
            trusted: false,
            error: None,
        })));
    }

    pub(super) fn worktree_dialog(&mut self, ctx: &Context, t: &mut Trees) -> Outcome {
        let mut open = None;
        let (cancel, dismissed) = modal(ctx, 500.0, |ui| {
            title(ui, "Git worktrees");
            // A scope counts as one widget, so the field below keeps its identity, and with it the
            // keyboard, when the list arrives.
            ui.scope(|ui| match &t.list {
                None => drop(Blank::loading("Reading worktrees").show(ui)),
                Some(Err(e)) => drop(Blank::error(e).show(ui)),
                Some(Ok(list)) => {
                    scroll(ui, "worktrees", Rangef::new(0.0, 220.0), |ui| {
                        for w in list {
                            let line = |ui: &mut Ui| {
                                let (rect, _) = ui.allocate_exact_size(vec2(390.0, 38.0), Sense::hover());
                                let branch = w.branch.as_deref().unwrap_or("Detached");
                                text(
                                    ui.painter(),
                                    rect.left_top() + vec2(space::XS, 11.0),
                                    branch,
                                    theme::semibold(size::BODY),
                                    theme::TEXT,
                                    380.0,
                                );
                                text(
                                    ui.painter(),
                                    rect.left_top() + vec2(space::XS, 28.0),
                                    &w.path.display().to_string(),
                                    theme::ui_font(size::SMALL),
                                    theme::MUTED,
                                    380.0,
                                );
                                if Button::new("Open here").show(ui).clicked() {
                                    open = Some(w.path.clone());
                                }
                            };
                            ui.horizontal(line);
                        }
                    });
                }
            });
            ui.separator();
            ui.label(RichText::new("New worktree").color(theme::TEXT));
            let root = self.git.get(&t.dir).map(|g| g.worktree).unwrap_or_else(|| t.dir.clone());
            let target = crate::git::valid_branch(t.branch.trim())
                .then(|| crate::git::worktree_path(&root, t.branch.trim()))
                .flatten();
            let blocked = if t.creating {
                Some("Git is creating the worktree")
            } else if t.branch.trim().is_empty() {
                Some("Enter the name of a new branch")
            } else if !crate::git::valid_branch(t.branch.trim()) {
                Some("Branch names may use letters, digits, - _ . and /")
            } else if target.is_none() {
                Some("Unsupported repository location")
            } else if t.runs_programs && !t.trusted {
                Some("Say first that you trust this repository")
            } else {
                None
            };
            ui.horizontal(|ui| {
                autofocus(ui, Field::new(&mut t.branch).hint("New branch name").width(280.0));
                if answer(ui, if t.creating { "Creating" } else { "Create" }, blocked) {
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
                note(
                    ui,
                    "This repository has its own Git settings, which can start programs when files are checked out.",
                    theme::WAITING,
                );
                checkbox(ui, &mut t.trusted, "I trust this repository", None);
            }
            match &target {
                Some(p) => hint(ui, format!("Creates a branch and a folder at {}", p.display())),
                None => hint(ui, "Orbit never deletes worktrees or branches."),
            }
            if let Some(e) = &t.error {
                ui.label(RichText::new(e).color(theme::ERROR));
            }
            let mut cancel = false;
            actions(ui, |ui| cancel = Button::new("Close").show(ui).clicked());
            cancel
        });
        if let Some(d) = open {
            self.worktree_chosen(t.entry, d, t.kind.clone());
            return Outcome::Close;
        }
        if cancel || dismissed {
            self.worktrees_closed(t.entry);
            return Outcome::Close;
        }
        Outcome::Keep
    }
}
