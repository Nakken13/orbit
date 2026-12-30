//! Questions before closing, ending, deleting or quitting.

use eframe::egui::{Context, RichText, Sense, Ui, Vec2, ViewportCommand};

use super::{Outcome, actions, modal, title};
use crate::app::status::count;
use crate::app::widgets::{danger, hint, secondary};
use crate::app::{App, Live};
use crate::icons;
use crate::theme::{self, icon};

impl App {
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
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(icon::BAR), Sense::hover());
                    icons::draw(ui.painter(), st.kind.icon(), r, st.kind.color());
                    ui.label(RichText::new(&s.name).color(theme::TEXT));
                    ui.label(RichText::new(st.words()).color(theme::SECONDARY));
                });
            }
        }
        if ids.len() > 8 {
            hint(ui, format!("and {} more", ids.len() - 8));
        }
    }

    pub(super) fn close_dialog(&mut self, ctx: &Context, ids: &[String]) -> Outcome {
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

    pub(super) fn kill_dialog(&mut self, ctx: &Context, id: &str) -> Outcome {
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

    pub(super) fn quit_dialog(&mut self, ctx: &Context) -> Outcome {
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

    pub(super) fn delete_workspace_dialog(&mut self, ctx: &Context) -> Outcome {
        let ids: Vec<String> = self.doc.current().sessions.iter().map(|s| s.id.clone()).collect();
        let r = Self::confirm(
            ctx,
            &format!("Delete {}?", self.doc.current().name),
            |ui| {
                self.list_running(ui, &ids);
                ui.label(format!(
                    "Its layout and {} are removed from Orbit. Files and conversations are not touched.",
                    count(ids.len(), "terminal")
                ));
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
}
