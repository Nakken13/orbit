//! A template from a file: everything that it would run, before it is added.

use std::path::{Path, PathBuf};

use eframe::egui::{Context, Key, Modifiers, Rangef, vec2};

use super::browse::Browse;
use super::parts::{has_long_texts, terminal, warnings};
use super::{Next, View, free_name, holds, pressed};
use crate::app::App;
use crate::app::controls::{Button, actions, safe, scroll};
use crate::app::dialogs::{modal, title};
use crate::app::status::count;
use crate::app::widgets::note;
use crate::model::{Imported, Template};
use crate::theme::{self, space};

const WIDEST: f32 = 720.0;
/// Title, notes, buttons and margins.
const AROUND: f32 = 250.0;

pub(super) struct Review {
    path: PathBuf,
    template: Template,
    left_out: usize,
    cleaned: bool,
    /// The end of the list was on screen.
    seen: bool,
    whole: bool,
}

impl Review {
    pub(super) fn new(path: PathBuf, read: Imported) -> Self {
        let Imported { template, left_out, cleaned } = read;
        Self { path, template, left_out, cleaned, seen: false, whole: false }
    }
}

/// Where a terminal of a file would start. The folder itself is not looked for: nothing in the file is.
fn place(dir: Option<&PathBuf>) -> String {
    match dir {
        None => "No folder".into(),
        Some(d) if d.as_os_str().is_empty() => "Base folder".into(),
        Some(d) => format!("Folder {} in the base folder", d.display()),
    }
}

impl App {
    pub(super) fn review_template(&mut self, ctx: &Context, list: &mut Browse, r: &mut Review) -> Next {
        let screen = ctx.content_rect().size();
        let height = (screen.y - AROUND).clamp(120.0, 520.0);
        let mut by = 0.0;
        for (key, step) in [
            (Key::ArrowUp, -40.0),
            (Key::ArrowDown, 40.0),
            (Key::PageUp, -height),
            (Key::PageDown, height),
            (Key::Home, -1e6),
            (Key::End, 1e6),
        ] {
            if pressed(ctx, Modifiers::NONE, key) {
                by += step;
            }
        }
        let ((add, cancel), dismissed) = modal(ctx, (screen.x - 64.0).min(WIDEST), |ui| {
            title(ui, "Check this template");
            note(ui, r.path.display().to_string(), theme::SECONDARY);
            ui.label("Nothing has been added or started. Orbit cannot tell whether a command is safe.");
            let t = &r.template;
            let folders = t.folders_in(Path::new(""));
            let (risky, others): (Vec<_>, Vec<_>) =
                t.sessions.iter().zip(&folders).partition(|(s, _)| !warnings(s).is_empty());
            let mut summary = format!("{}: {}.", t.name, holds(t));
            if !risky.is_empty() {
                let verb = if risky.len() == 1 { "needs" } else { "need" };
                summary.push_str(&format!(" {} {verb} attention.", risky.len()));
            }
            note(ui, summary, theme::TEXT);
            if r.left_out > 0 {
                let what = count(r.left_out, "object");
                let (kind, verb) = if r.left_out == 1 { ("a kind", "was") } else { ("kinds", "were") };
                let words = format!("{what} of {kind} that this Orbit does not know {verb} left out");
                note(ui, words, theme::SECONDARY);
            }
            if r.cleaned {
                note(ui, "Characters that cannot be seen were removed from its texts", theme::WAITING);
            }
            if has_long_texts(t) {
                let label = if r.whole { "Shorten the texts" } else { "Show all of the texts" };
                r.whole ^= Button::quiet(label).show(ui).clicked();
            }
            scroll(ui, "review", Rangef::new(0.0, height), |ui| {
                let right = ui.max_rect().right();
                if by != 0.0 {
                    ui.scroll_with_delta(vec2(0.0, -by));
                }
                for (s, dir) in risky.into_iter().chain(others) {
                    ui.scope(|ui| terminal(ui, s, &place(dir.as_ref()), r.whole));
                }
                let end = ui.min_rect().right_bottom();
                ui.add_space(space::XS);
                let whole = end.x <= right + 1.0 && end.y <= ui.clip_rect().bottom() + 1.0;
                r.seen |= !ui.is_sizing_pass() && whole;
            });
            let mut result = (false, false);
            actions(ui, |ui| {
                let blocked = (!r.seen).then_some("Scroll to the last command first");
                result.0 = Button::main("Add template").blocked(blocked).show(ui).clicked();
                result.1 = safe(ui, "Cancel");
            });
            result
        });
        if add {
            let name = free_name(&r.template.name, &self.doc.templates);
            list.select(self.doc.templates.len());
            list.said = Some((format!("{name} added"), None));
            self.doc.templates.push(Template { name, ..r.template.clone() });
            self.touch();
        }
        if add || cancel || dismissed { Next::Go(View::List) } else { Next::Stay }
    }
}
