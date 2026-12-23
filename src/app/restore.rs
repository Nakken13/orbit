//! What happens to saved files and sessions when Orbit opens.

use std::path::PathBuf;

use eframe::egui::Context;

use super::dialogs::{Outcome, actions, modal, title};
use super::status::elapsed;
use super::widgets::{hint, primary, secondary};
use super::{App, Change, Save, Start};
use crate::model::Document;
use crate::persist::{self, Loaded, Saved};
use crate::settings::Settings;
use crate::theme;

/// A good backup of a damaged file, waiting for the user's decision.
pub(super) struct Offer {
    pub(super) file: &'static str,
    saved: std::time::SystemTime,
    copy: PathBuf,
    data: Restored,
}

pub(super) enum Restored {
    Document(Document),
    Settings(Settings),
}

/// What opening the saved files found besides their data.
#[derive(Default)]
pub(super) struct Opening {
    pub(super) notices: Vec<String>,
    pub(super) offers: Vec<Offer>,
    pub(super) held: Vec<&'static str>,
    pub(super) read_only: bool,
}

impl Opening {
    pub(super) fn load<T: Saved>(&mut self, dir: &std::path::Path, restored: fn(T) -> Restored) -> Option<T> {
        match persist::load(dir) {
            Loaded::Ok(v) => return Some(v),
            Loaded::Missing => {}
            Loaded::Damaged(b) => {
                let data = restored(b.data);
                self.offers.push(Offer { file: T::FILE, saved: b.saved, copy: b.path, data });
            }
            Loaded::Recovered(aside) => {
                let name = aside.file_name().unwrap_or_default().to_string_lossy().into_owned();
                self.notices.push(format!("A damaged file was set aside as {name}"));
            }
            Loaded::TooNew(_) => {
                self.read_only = true;
                self.notices.push("Saved by a newer Orbit. Changes will not be saved".into());
            }
            Loaded::Unreadable(why) => {
                self.held.push(T::FILE);
                self.notices
                    .push(format!("Changes to {} will not be saved, it could not be opened: {why}", T::FILE));
            }
        }
        None
    }
}

impl App {
    /// Uses the first offered backup, or keeps the empty start. The writer sets the damaged file aside.
    fn answer_offer(&mut self, restore: bool) {
        let offer = self.offers.remove(0);
        match offer.data {
            Restored::Document(d) if restore => self.doc = d,
            Restored::Settings(s) if restore => {
                self.settings = s;
                self.ctx.set_fonts(theme::fonts(self.settings.font_family.as_deref()));
                self.find_cli();
            }
            _ => {
                let _ = self.saver.send(Save { file: offer.file, change: Change::Declined(offer.copy) });
            }
        }
        if offer.file == Document::FILE {
            self.save_document();
        } else {
            self.save_settings();
        }
        if restore && self.offers.is_empty() {
            self.reopen_sessions();
        }
    }

    /// Starts the sessions of the current workspace when the user wants that at each opening.
    pub(super) fn reopen_sessions(&mut self) {
        if !self.settings.reopen_sessions {
            return;
        }
        for id in self.doc.current().sessions.iter().map(|s| s.id.clone()).collect::<Vec<_>>() {
            if !self.live.contains_key(&id) {
                self.start(&id, Start::Resume);
            }
        }
    }

    /// Nothing is saved over the damaged file before an answer, so Escape does not close this.
    pub(super) fn restore_dialog(&mut self, ctx: &Context) -> Outcome {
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
}
