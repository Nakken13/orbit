//! What happens to saved files and sessions when Orbit opens.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{
    Align2, Color32, Context, FontId, Key, Label, Modifiers, Painter, Rangef, RichText, Sense, Ui, pos2, vec2,
};

use super::chrome::floating;
use super::controls::{Button, actions, by_key, checkbox, icon_button, scroll};
use super::dialogs::confirm::contents;
use super::dialogs::{Outcome, modal, title};
use super::status::{self, Kind, count, elapsed};
use super::widgets::{elided, hint, panel, text};
use super::{App, Change, Save};
use crate::icons::Icon;
use crate::model::{Document, Session};
use crate::persist::{self, Loaded, Saved};
use crate::recovery::{self, LastState, Memory, Project, Way, projects};
use crate::settings::Settings;
use crate::theme::{self, bar, icon, size, space};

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
    pub(super) problems: Vec<String>,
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
                self.problems.push(format!("A damaged file was set aside as {name}"));
            }
            Loaded::TooNew(_) => {
                self.read_only = true;
                self.problems.push("Saved by a newer Orbit. Changes will not be saved".into());
            }
            Loaded::Unreadable(why) => {
                self.held.push(T::FILE);
                self.problems
                    .push(format!("Changes to {} will not be saved, it could not be opened: {why}", T::FILE));
            }
        }
        None
    }

    /// Not worth a question: without it the user only has to choose again. The writer sets a damaged file
    /// aside.
    pub(super) fn load_memory(&mut self, dir: &std::path::Path) -> Memory {
        let why = match persist::load(dir) {
            Loaded::Ok(m) => return m,
            Loaded::Damaged(b) => return b.data,
            Loaded::Missing | Loaded::Recovered(_) => return Memory::default(),
            Loaded::TooNew(_) => "it was saved by a newer Orbit".to_owned(),
            Loaded::Unreadable(why) => why,
        };
        self.held.push(Memory::FILE);
        self.problems.push(format!("Changes to {} will not be saved: {why}", Memory::FILE));
        Memory::default()
    }
}

/// The place under the name of the workspace, which the line of a launch takes when there is one.
const TOP: f32 = bar::EDGE + bar::HEIGHT + 10.0;
const WIDTH: f32 = 400.0;
/// Kept free under the rows, for the end of the list, the notices and the bar below them.
const BELOW: f32 = 236.0;
const ROWS: Rangef = Rangef { min: 150.0, max: 700.0 };
/// Under this width the attention queue needs the place of the bar.
const TWO_PANELS: f64 = 852.0;
/// Height of the last state under the name of a terminal.
const LAST_LINE: f32 = 16.0;
/// The sign and the box of a checkbox come before its label.
const INDENT: f32 = space::XS + icon::BAR + space::S;
/// A change of state waits this long for others before it is saved.
const PAUSE: Duration = Duration::from_millis(1200);

/// The states worth remembering, which are shown in the same words as those of today.
const STATES: [(Kind, LastState); 11] = [
    (Kind::Shell, LastState::Running),
    (Kind::Exited, LastState::Exited),
    (Kind::Ready, LastState::Ready),
    (Kind::Working, LastState::Working),
    (Kind::Permission, LastState::Permission),
    (Kind::Question, LastState::Question),
    (Kind::Finished, LastState::Finished),
    (Kind::Idle, LastState::Idle),
    (Kind::Limited, LastState::Limited),
    (Kind::Error, LastState::Error),
    (Kind::Unknown, LastState::Unknown),
];

fn state_words(state: LastState) -> &'static str {
    STATES.iter().find(|s| s.1 == state).map_or("", |s| s.0.label())
}

fn way_words(way: Way) -> &'static str {
    match way {
        Way::Resume => "Resume conversation",
        Way::New => "New conversation",
        Way::Shell => "New shell, empty history",
        Way::Command => "New shell, runs its command",
        Way::Program => "Start program",
    }
}

/// The terminals that were there when Orbit opened, and which of them to start again.
#[derive(Default)]
pub(super) struct Reopen {
    memory: Memory,
    unsaved: Option<Instant>,
    /// Those the user has not decided about yet.
    offered: HashSet<String>,
    picked: HashSet<String>,
    pub(super) open: bool,
}

impl Reopen {
    pub(super) fn new(memory: Memory, doc: &Document) -> Self {
        let mut new = Self { memory, ..Self::default() };
        new.offer(doc);
        new
    }

    fn offer(&mut self, doc: &Document) {
        self.offered = doc.workspaces.iter().flat_map(|w| &w.sessions).map(|s| s.id.clone()).collect();
        self.picked = self.offered.iter().filter(|id| self.memory.is_chosen(id)).cloned().collect();
    }

    /// Starting is a use, even when the state becomes the one of last time.
    pub(super) fn launched(&mut self, id: &str) {
        self.memory.used(id, recovery::now());
        self.unsaved.get_or_insert_with(Instant::now);
    }

    fn pick(&mut self, ids: Vec<String>, on: bool) {
        if on {
            self.picked.extend(ids);
        } else {
            self.picked.retain(|id| !ids.contains(id));
        }
    }
}

enum Act {
    Toggle,
    Dismiss,
    Pick(Vec<String>, bool),
    Start,
}

/// `text` as far as it fits in `width`, with an ellipsis.
fn cut(p: &Painter, text: &str, font: FontId, width: f32) -> String {
    let g = elided(p, text, font, Color32::PLACEHOLDER, width);
    g.rows.iter().flat_map(|r| &r.glyphs).map(|g| g.chr).collect()
}

/// Small text that a click does not select: the terminal keeps the keyboard.
fn small(ui: &mut Ui, text: impl Into<String>) {
    let text = RichText::new(text).font(theme::ui_font(size::SMALL)).color(theme::MUTED);
    ui.add(Label::new(text).selectable(false));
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
        if self.offers.is_empty() {
            self.reopen.offer(&self.doc);
            if restore {
                self.reopen_sessions();
            }
        }
    }

    /// Starts the sessions of the current workspace when the user wants that at each opening.
    pub(super) fn reopen_sessions(&mut self) {
        if !self.settings.reopen_sessions {
            return;
        }
        let all: Vec<String> = self.doc.current().sessions.iter().map(|s| s.id.clone()).collect();
        self.reopen.offered.retain(|id| !all.contains(id));
        self.start_several(all);
    }

    /// Notes the state of each terminal that runs, for the next time Orbit opens.
    pub(super) fn remember_sessions(&mut self, focused: bool) {
        let now = recovery::now();
        let mut memory = std::mem::take(&mut self.reopen.memory);
        let mut news = false;
        for s in self.doc.workspaces.iter().flat_map(|w| &w.sessions) {
            if self.live.contains_key(&s.id) {
                let kind = self.status(s).kind;
                let state = STATES.iter().find(|s| s.0 == kind);
                news |= state.is_some_and(|state| memory.saw(&s.id, state.1, now));
            }
        }
        // No reason to save by itself: the time is written with the next change, or at the end.
        if let Some(id) = self.active.as_ref().filter(|id| focused && self.has_program(id)) {
            memory.used(id, now);
        }
        self.reopen.memory = memory;
        if news {
            self.reopen.unsaved.get_or_insert_with(Instant::now);
        }
        if let Some(since) = self.reopen.unsaved {
            match PAUSE.checked_sub(since.elapsed()) {
                Some(left) => self.ctx.request_repaint_after(left + Duration::from_millis(10)),
                None => self.save_memory(),
            }
        }
    }

    pub(super) fn save_memory(&mut self) {
        self.reopen.unsaved = None;
        // Without the saved workspaces, their sessions would look deleted.
        let file = Document::FILE;
        if self.held.contains(&file) || self.offers.iter().any(|o| o.file == file) {
            return;
        }
        self.reopen.memory.retain(|id| self.doc.locate(id).is_some());
        self.save(&self.reopen.memory);
    }

    /// Sessions of this workspace that are still to be decided about.
    fn reopenable(&self) -> Vec<&Session> {
        if self.reopen.offered.is_empty() {
            return Vec::new();
        }
        let mut coming = self.launches();
        coming.retain(|(_, state)| state.can_cancel() || state.busy());
        let stopped = |s: &&Session| {
            self.reopen.offered.contains(&s.id)
                && !self.live.contains_key(&s.id)
                && !coming.iter().any(|(id, _)| *id == s.id)
        };
        self.doc.current().sessions.iter().filter(stopped).collect()
    }

    /// Offers to start the terminals of last time. It never takes the keyboard, and starts nothing alone.
    pub(super) fn reopen_bar(&mut self, ctx: &Context) {
        self.reopen.open &= !self.queue_open;
        let covered = self.launch.shown || (self.queue_open && self.view.w < TWO_PANELS);
        let sessions = if covered { Vec::new() } else { self.reopenable() };
        if sessions.is_empty() {
            self.reopen.open = false;
            return;
        }
        let projects = projects(sessions, &self.reopen.memory);
        let all: Vec<String> = projects.iter().flat_map(|p| &p.sessions).map(|s| s.id.clone()).collect();
        let mut act = self.reopen_line(ctx, &all);
        if self.reopen.open {
            act = self.reopen_list(ctx, &projects, &all).or(act);
            if self.dialog.is_none() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                act = Some(Act::Toggle);
            }
        }
        // Marks of sessions out of view keep clear of it, as of the line of a launch.
        self.launch.shown = true;
        if let Some(act) = act {
            self.reopen_act(act, all);
        }
    }

    fn picked(&self, ids: &[String]) -> usize {
        ids.iter().filter(|id| self.reopen.picked.contains(*id)).count()
    }

    fn reopen_line(&self, ctx: &Context, all: &[String]) -> Option<Act> {
        let mut act = None;
        let content = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.x = space::XS;
            let words = format!("{} not running", all.len());
            let short = all.len().to_string();
            let label = if self.view.w < 1100.0 { &short } else { &words };
            let what = if self.reopen.open { "hide" } else { "show" };
            let tip = format!("{words}. Click to {what} the terminals");
            let line = Button::labeled(Icon::Stopped, theme::SECONDARY, label, &tip);
            let line = line.on(self.reopen.open).show(ui);
            if line.clicked() {
                act = Some(Act::Toggle);
            }
            // The open list has its own button.
            if !self.reopen.open {
                let n = self.picked(all);
                let (label, tip, does) = if n > 0 {
                    (format!("Reopen {n}"), self.reopen_tip(n), Act::Start)
                } else {
                    ("Choose".into(), "Choose the terminals to reopen".into(), Act::Toggle)
                };
                let r = Button::new(&label).tip(&tip).at_least(vec2(0.0, icon::HIT)).show(ui);
                if r.clicked() && !r.double_clicked() {
                    if by_key(&r) {
                        // This button goes, and the keyboard with it.
                        line.request_focus();
                    }
                    act = Some(does);
                }
            }
            let r = icon_button(ui, Icon::Close, "Dismiss. Each terminal keeps its own button");
            // It comes under the pointer when the button before it goes.
            if r.clicked() && !r.double_clicked() && !r.triple_clicked() {
                act = Some(Act::Dismiss);
            }
        };
        floating("reopen", Align2::LEFT_TOP, vec2(bar::EDGE, TOP))
            .show(ctx, |ui| panel(ui.ctx()).show(ui, |ui| ui.horizontal(content)));
        act
    }

    fn reopen_tip(&self, n: usize) -> String {
        let together = self.settings.blocks.launch.places();
        format!("Starts {}, {together} at a time", count(n, "selected terminal"))
    }

    fn reopen_list(&self, ctx: &Context, projects: &[Project<'_>], all: &[String]) -> Option<Act> {
        let mut act = None;
        let at = vec2(bar::EDGE, TOP + bar::HEIGHT + space::XS);
        floating("reopen-list", Align2::LEFT_TOP, at).show(ctx, |ui| {
            panel(ui.ctx()).inner_margin(space::S).show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.spacing_mut().item_spacing.y = 0.0;
                let n = self.picked(all);
                let mut every = n == all.len();
                if checkbox(ui, &mut every, "All terminals", None).changed() {
                    act = Some(Act::Pick(all.to_vec(), every));
                }
                let room = ui.ctx().content_rect().bottom() - ui.cursor().top() - BELOW;
                scroll(ui, "reopen", Rangef::new(0.0, room.clamp(ROWS.min, ROWS.max)), |ui| {
                    for p in projects {
                        self.reopen_project(ui, p, &mut act);
                    }
                });
                ui.add_space(space::S);
                small(ui, "Their programs ended when Orbit closed. New ones will start.");
                actions(ui, |ui| {
                    let label = if n > 0 { format!("Reopen {n}") } else { "Reopen".into() };
                    let none = (n == 0).then_some("Select at least one terminal");
                    let r = Button::main(&label).tip(&self.reopen_tip(n)).blocked(none).show(ui);
                    if r.clicked() {
                        act = Some(Act::Start);
                    }
                });
            });
        });
        act
    }

    fn reopen_project(&self, ui: &mut Ui, project: &Project<'_>, act: &mut Option<Act>) {
        let font = theme::ui_font(size::BODY);
        let ids: Vec<String> = project.sessions.iter().map(|s| s.id.clone()).collect();
        ui.scope(|ui| {
            let (n, right) = (self.picked(&ids), ui.max_rect().right());
            let mut every = n == ids.len();
            let name = project.name.as_deref().unwrap_or("No folder");
            let label = cut(ui.painter(), name, font.clone(), ui.available_width() - 100.0);
            let r = checkbox(ui, &mut every, &label, None);
            if r.changed() {
                *act = Some(Act::Pick(ids.clone(), every));
            }
            let at = pos2(right, r.rect.center().y);
            let words = format!("{n} of {}", ids.len());
            ui.painter().text(at, Align2::RIGHT_CENTER, words, theme::ui_font(size::SMALL), theme::SECONDARY);
        });
        let now = recovery::now();
        for s in &project.sessions {
            let row = |ui: &mut Ui| {
                ui.add_space(INDENT);
                ui.vertical(|ui| self.reopen_row(ui, s, now, act));
            };
            ui.scope(|ui| ui.horizontal(row));
        }
    }

    fn reopen_row(&self, ui: &mut Ui, s: &Session, now: u64, act: &mut Option<Act>) {
        let right = ui.max_rect().right();
        let p = ui.painter().clone();
        let way =
            p.layout_no_wrap(way_words(Way::of(s)).into(), theme::ui_font(size::SMALL), theme::SECONDARY);
        let room = ui.available_width() - way.size().x - INDENT - 2.0 * space::S;
        let name = cut(&p, &s.name, theme::ui_font(size::BODY), room);
        let mut on = self.reopen.picked.contains(&s.id);
        let r = checkbox(ui, &mut on, &name, None);
        if r.changed() {
            *act = Some(Act::Pick(vec![s.id.clone()], on));
        }
        p.galley(pos2(right - way.size().x, r.rect.center().y - way.size().y / 2.0), way, theme::SECONDARY);
        if name != s.name {
            r.on_hover_text(&s.name);
        }
        let words = match self.reopen.memory.last(&s.id) {
            Some(l) => {
                let age = status::age_ms(l.used, now);
                ui.ctx().request_repaint_after(status::next_age(age, now));
                format!("Last state {}, used {} ago", state_words(l.state), elapsed(age))
            }
            None => "Last state not available".into(),
        };
        // As high as its text, not as a control.
        let font = theme::ui_font(size::SMALL);
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), LAST_LINE), Sense::hover());
        let left = pos2(line.left() + INDENT, line.center().y - 2.0);
        text(&p, left, &words, font, theme::MUTED, line.width() - INDENT);
        ui.add_space(space::XS);
    }

    /// `all` are the sessions on offer, in the order of the list.
    fn reopen_act(&mut self, act: Act, all: Vec<String>) {
        match act {
            Act::Toggle => {
                self.reopen.open = !self.reopen.open;
                self.queue_open &= !self.reopen.open;
            }
            Act::Pick(ids, on) => self.reopen.pick(ids, on),
            Act::Dismiss => self.reopen.offered.retain(|id| !all.contains(id)),
            Act::Start => {
                self.reopen.memory.choose(all.iter().map(String::as_str), &self.reopen.picked);
                self.save_memory();
                self.reopen.offered.retain(|id| !all.contains(id));
                self.reopen.open = false;
                let picked = all.into_iter().filter(|id| self.reopen.picked.contains(id)).collect();
                self.start_several(picked);
            }
        }
        self.ctx.request_repaint();
    }

    /// Nothing is saved over the damaged file before an answer, so Escape does not close this
    /// and Enter has no default: the question comes by itself, maybe while the user types.
    pub(super) fn restore_dialog(&mut self, ctx: &Context) -> Outcome {
        let Some(offer) = self.offers.first() else { return Outcome::Close };
        let age = offer.saved.elapsed().unwrap_or_default().as_millis() as u64;
        let (heading, holds, without) = match &offer.data {
            Restored::Document(d) => (
                "Restore your workspaces?",
                format!(
                    " It holds {} and {}.",
                    count(d.workspaces.len(), "workspace"),
                    contents(
                        d.workspaces.iter().map(|w| w.sessions.len()).sum(),
                        d.workspaces.iter().map(|w| w.objects.len()).sum()
                    )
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
                if Button::main("Restore").show(ui).clicked() {
                    answer = Some(true);
                }
                if Button::new(without).show(ui).clicked() {
                    answer = Some(false);
                }
            });
            answer
        });
        let Some(restore) = answer else { return Outcome::Keep };
        self.answer_offer(restore);
        Outcome::Close
    }
}
