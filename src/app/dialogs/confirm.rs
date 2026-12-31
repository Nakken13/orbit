//! Questions before closing, ending, deleting or quitting.

use std::sync::Arc;

use eframe::egui::{Context, RichText, Sense, Ui, Vec2, ViewportCommand};

use super::{Outcome, modal, title};
use crate::app::controls::{Button, actions, safe};
use crate::app::status::count;
use crate::app::widgets::hint;
use crate::app::{App, Live};
use crate::claude::server::Hub;
use crate::claude::state::AgentState;
use crate::icons;
use crate::model::{Kind, Session};
use crate::theme::{self, icon};

/// Terminals named in a question.
const NAMED: usize = 8;

/// What a workspace or a template holds.
pub(in crate::app) fn contents(terminals: usize, objects: usize) -> String {
    let terminals = count(terminals, "terminal");
    if objects == 0 { terminals } else { format!("{terminals} and {}", count(objects, "object")) }
}

/// The one form of all these questions.
struct Question<'a> {
    /// Names what would be lost.
    title: String,
    /// Terminals named one by one, each with what is lost.
    listed: Vec<&'a Session>,
    consequence: String,
    /// Label of the button that does it.
    action: &'a str,
}

impl App {
    /// Returns the answer once there is one. Cancel has the keyboard, so Enter loses nothing.
    fn ask(&self, ctx: &Context, q: &Question<'_>) -> Option<bool> {
        let (answer, dismissed) = modal(ctx, 400.0, |ui| {
            title(ui, &q.title);
            self.list(ui, &q.listed);
            ui.label(&q.consequence);
            let mut answer = None;
            actions(ui, |ui| {
                if Button::danger(q.action).show(ui).clicked() {
                    answer = Some(true);
                }
                if safe(ui, "Cancel") {
                    answer = Some(false);
                }
            });
            answer
        });
        answer.or(dismissed.then_some(false))
    }

    fn running(&self, ids: &[String]) -> Vec<&Session> {
        let running = ids.iter().filter(|id| self.live.get(*id).is_some_and(Live::running));
        running.filter_map(|id| self.doc.locate(id)).map(|(_, s)| s).collect()
    }

    /// What the end of a session loses, or keeps. `None` when its program has ended and leaves nothing.
    fn loss(&self, s: &Session) -> Option<&'static str> {
        if s.kind.is_claude() {
            // Without hooks it may have a long one, also once it has ended.
            let known = |h: &Arc<Hub>| h.view(&s.id).is_none_or(|v| v.snapshot.state != AgentState::Unknown);
            return Some(match &s.conversation {
                Some(_) => "Its conversation can be resumed",
                None if self.hub.as_ref().is_some_and(known) => "It has no conversation to resume yet",
                None => "Orbit does not know its conversation",
            });
        }
        let live = self.live.get(&s.id).filter(|l| l.running())?;
        // The shell itself is one of them.
        let processes = live.term.as_ref().map_or(0, |t| t.pty().process_ids().len());
        Some(match s.kind {
            Kind::Custom { .. } => "Its program is running",
            _ if processes > 1 => "A program started from it is running",
            _ => "No program started from it is running",
        })
    }

    fn list(&self, ui: &mut Ui, sessions: &[&Session]) {
        for s in sessions.iter().take(NAMED) {
            let st = self.status(s);
            ui.horizontal_top(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(icon::BAR), Sense::hover());
                icons::draw(ui.painter(), st.kind.icon(), r, st.kind.color());
                ui.vertical(|ui| {
                    // Lines of text, not controls: the two of one terminal stay together.
                    ui.spacing_mut().interact_size.y = 0.0;
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&s.name).color(theme::TEXT));
                        ui.label(RichText::new(st.words()).color(theme::SECONDARY));
                    });
                    if let Some(loss) = self.loss(s) {
                        hint(ui, loss);
                    }
                });
            });
        }
        if sessions.len() > NAMED {
            hint(ui, format!("and {} more", sessions.len() - NAMED));
        }
    }

    fn name_of(&self, id: &str) -> &str {
        self.doc.locate(id).map_or("this terminal", |(_, s)| &s.name)
    }

    pub(super) fn close_dialog(&mut self, ctx: &Context, ids: &[String]) -> Outcome {
        let (objects, terminals): (Vec<&String>, Vec<&String>) =
            ids.iter().partition(|id| self.doc.current().object(id).is_some());
        let who = match terminals.as_slice() {
            [id] => self.name_of(id).to_owned(),
            all => count(all.len(), "terminal"),
        };
        let (title, action, undo) = if objects.is_empty() {
            (format!("Close {who}?"), "Close", "")
        } else {
            let title = format!("Close {who} and delete {}?", count(objects.len(), "object"));
            (title, "Close and delete", " Undo brings back the objects only.")
        };
        let running = self.running(ids);
        let ends = |who: &str, them: &str| {
            format!("{who} still running. Orbit asks {them} to exit, then ends {them} after five seconds. ")
        };
        let ends = match (running.len(), terminals.len()) {
            // They ended while the question was open.
            (0, _) => String::new(),
            (1, 1) => ends("Its process is", "it"),
            (1, _) => ends("One of them is", "it"),
            (n, all) if n == all => ends("Their processes are", "them"),
            (n, _) => ends(&format!("{n} of them are"), "them"),
        };
        let consequence = ends + undo;
        let q = Question { title, listed: running, consequence: consequence.trim().into(), action };
        let Some(yes) = self.ask(ctx, &q) else { return Outcome::Keep };
        if yes {
            self.close_items(ids);
        }
        Outcome::Close
    }

    pub(super) fn close_ended_dialog(&mut self, ctx: &Context, ids: &mut Vec<String>) -> Outcome {
        // One that was started again meanwhile is no longer concerned.
        let ended = self.ended();
        ids.retain(|id| ended.contains(id));
        let title = match ids.as_slice() {
            [] => return Outcome::Close,
            [id] => format!("Close {}?", self.name_of(id)),
            all => format!("Close {}?", count(all.len(), "ended terminal")),
        };
        let q = Question {
            title,
            listed: ids.iter().filter_map(|id| self.doc.current().session(id)).collect(),
            consequence: "The output is lost. Files are not touched.".into(),
            action: "Close",
        };
        let Some(yes) = self.ask(ctx, &q) else { return Outcome::Keep };
        if yes {
            self.close_items(ids);
        }
        Outcome::Close
    }

    pub(super) fn restart_dialog(&mut self, ctx: &Context, id: &str) -> Outcome {
        let Some((_, s)) = self.doc.locate(id) else { return Outcome::Close };
        let next = match (&s.kind, &s.conversation, &s.startup) {
            (Kind::Claude, Some(_), _) => "Then a new process resumes the conversation.",
            (Kind::Claude, None, _) => "Then a new process begins a new conversation.",
            (Kind::Custom { .. }, ..) => "Then the same program starts again.",
            (_, _, Some(_)) => "Then a new shell runs its first command again.",
            _ => "Then a new shell starts.",
        };
        let running = self.running(&[id.to_owned()]);
        let ends = if running.is_empty() {
            "Its process has ended."
        } else {
            "Orbit asks its process to exit, and ends it after five seconds."
        };
        let q = Question {
            title: format!("Restart {}?", s.name),
            listed: running,
            consequence: format!("{ends} {next}"),
            action: "Restart",
        };
        let Some(yes) = self.ask(ctx, &q) else { return Outcome::Keep };
        if yes {
            self.restart(id);
        }
        Outcome::Close
    }

    pub(super) fn kill_dialog(&mut self, ctx: &Context, id: &str) -> Outcome {
        let n = self.terminal(id).map_or(0, |t| t.pty().process_ids().len());
        let (processes, them) = if n == 1 { ("process", "it") } else { ("processes", "them") };
        let consequence = format!(
            "{n} {processes} started by this terminal will be ended immediately. Unsaved work in {them} is lost."
        );
        let title = format!("End all processes of {}?", self.name_of(id));
        let q = Question { title, listed: vec![], consequence, action: "End processes" };
        let Some(yes) = self.ask(ctx, &q) else { return Outcome::Keep };
        if yes && let Some(t) = self.terminal(id) {
            t.pty().kill_tree();
        }
        Outcome::Close
    }

    pub(super) fn quit_dialog(&mut self, ctx: &Context) -> Outcome {
        let ids: Vec<String> =
            self.live.iter().filter(|(_, l)| l.running()).map(|(i, _)| i.clone()).collect();
        let consequence = "Running terminals will be closed. Your layout is saved and Claude conversations can be resumed next time.";
        let q = Question {
            title: "Quit Orbit?".into(),
            listed: self.running(&ids),
            consequence: consequence.into(),
            action: "Quit",
        };
        let answer = self.ask(ctx, &q);
        if answer == Some(true) || ids.is_empty() {
            self.allow_close = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return Outcome::Close;
        }
        if answer.is_some() { Outcome::Close } else { Outcome::Keep }
    }

    pub(super) fn delete_workspace_dialog(&mut self, ctx: &Context) -> Outcome {
        let w = self.doc.current();
        let ids: Vec<String> = w.sessions.iter().map(|s| s.id.clone()).collect();
        let running = self.running(&ids);
        let consequence = format!(
            "Its layout and {} are removed from Orbit.{} Files and conversations are not touched.",
            contents(ids.len(), w.objects.len()),
            if running.is_empty() { "" } else { " Running programs are ended." }
        );
        let title = format!("Delete workspace {}?", w.name);
        let q = Question { title, listed: running, consequence, action: "Delete" };
        let Some(yes) = self.ask(ctx, &q) else { return Outcome::Keep };
        if yes && self.doc.workspaces.len() > 1 {
            for id in &ids {
                self.remove_session(id);
            }
            let gone = self.doc.active;
            self.switch_workspace(if gone == 0 { 1 } else { 0 });
            self.doc.workspaces.remove(gone);
            self.doc.active = 0;
            self.touch();
        }
        Outcome::Close
    }

    pub(super) fn delete_template_dialog(&mut self, ctx: &Context, i: usize) -> Outcome {
        let Some(t) = self.doc.templates.get(i) else { return Outcome::Close };
        let holds = contents(t.sessions.len(), t.objects.len());
        let q = Question {
            title: format!("Delete template {}?", t.name),
            listed: vec![],
            consequence: format!(
                "Its layout of {holds} is removed from Orbit. Workspaces made from it stay."
            ),
            action: "Delete",
        };
        let Some(yes) = self.ask(ctx, &q) else { return Outcome::Keep };
        if yes {
            self.doc.templates.remove(i);
            self.touch();
        }
        Outcome::Close
    }
}
