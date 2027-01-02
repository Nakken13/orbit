//! What happens to saved files and sessions when Orbit opens.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::SystemTime;

use eframe::egui::{
    Align2, Color32, Context, FontId, Key, Modifiers, Painter, Rangef, Response, Sense, Ui, pos2, vec2,
};

use super::chrome::floating;
use super::controls::{Button, actions, by_key, checkbox, icon_button, scroll, segmented};
use super::crash::numbers;
use super::dialogs::confirm::contents;
use super::dialogs::{Outcome, modal, title};
use super::status::{self, Kind, count, elapsed};
use super::widgets::{elided, hint, panel, text};
use super::{App, Change, Save};
use crate::icons::Icon;
use crate::model::{Document, Session};
use crate::persist::{self, Backup, Loaded, Saved};
use crate::recovery::{self, LastState, Memory, Process, Project, Running, Stopped, Way, projects};
use crate::settings::Settings;
use crate::theme::{self, bar, icon, size, space};
use crate::usage::date::local_minute;

/// The good backups of a damaged file, waiting for the user's decision.
pub(super) struct Offer {
    pub(super) file: &'static str,
    /// Never empty, the newest first.
    copies: Vec<Copy>,
    /// The one that the user looks at.
    at: usize,
}

struct Copy {
    saved: SystemTime,
    path: PathBuf,
    data: Restored,
}

impl Offer {
    /// The name of a session in one of the copies, for what is said before the user chooses one.
    pub(super) fn name_of(&self, id: &str) -> Option<String> {
        self.copies.iter().find_map(|c| match &c.data {
            Restored::Document(d) => d.locate(id).map(|(_, s)| s.name.clone()),
            Restored::Settings(_) => None,
        })
    }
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
            Loaded::Damaged(newest) => {
                let mut all = persist::backups::<T>(dir);
                if all.is_empty() {
                    all.push(newest);
                }
                let copy = |b: Backup<T>| Copy { saved: b.saved, path: b.path, data: restored(b.data) };
                let copies = all.into_iter().map(copy).collect();
                self.offers.push(Offer { file: T::FILE, copies, at: 0 });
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

    /// Whether every file so far was read, or was never there.
    pub(super) fn is_clean(&self) -> bool {
        self.problems.is_empty() && self.offers.is_empty()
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
    unsaved: bool,
    /// Those the user has not decided about yet.
    offered: HashSet<String>,
    picked: HashSet<String>,
    pub(super) open: bool,
    /// Orbit did not close: nothing starts by itself.
    crashed: bool,
    /// Terminals that were running then.
    lost: HashSet<String>,
    /// Those of them with processes that still ran when Orbit opened.
    left: HashMap<String, Vec<Process>>,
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
        let lost: HashSet<String> = self.offered.intersection(&self.lost).cloned().collect();
        if !lost.is_empty() {
            (self.picked, self.open) = (lost, true);
        }
    }

    /// After a stop the list opens by itself, with what was running selected.
    pub(super) fn stopped(&mut self, before: &Stopped, doc: &Document) {
        self.crashed = true;
        self.lost = before.sessions.iter().cloned().collect();
        self.left = before.leftovers.iter().map(|r| (r.id.clone(), r.processes.clone())).collect();
        self.offer(doc);
    }

    /// Terminals of a stopped run that the user has not decided about and that do not run again.
    /// `all` while the saved workspaces are not known. Those that wait for their turn to start still count.
    pub(super) fn undecided(&self, all: bool, coming: impl Fn(&str) -> bool) -> Vec<Running> {
        let waits = |id: &&String| all || self.offered.contains(*id) || coming(id);
        let mut ids: Vec<&String> = self.lost.iter().filter(waits).collect();
        ids.sort_unstable();
        let processes = |id: &String| self.left.get(id).cloned().unwrap_or_default();
        ids.into_iter().map(|id| Running { id: id.clone(), processes: processes(id) }).collect()
    }

    /// Once it runs again, what it did before the stop is of no more use.
    pub(super) fn ran<'a>(&mut self, ids: impl Iterator<Item = &'a String>) {
        for id in ids {
            self.lost.remove(id);
        }
    }

    fn decided(&mut self, ids: &[String]) {
        self.offered.retain(|id| !ids.contains(id));
    }

    /// Starting is a use, even when the state becomes the one of last time.
    pub(super) fn launched(&mut self, id: &str) {
        self.memory.used(id, recovery::now());
        self.unsaved = true;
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

impl App {
    /// Uses the backup that the user looks at, or keeps the empty start. The writer sets the damaged file
    /// aside.
    fn answer_offer(&mut self, restore: bool) {
        let mut offer = self.offers.remove(0);
        let copy = offer.copies.swap_remove(if restore { offer.at } else { 0 });
        match copy.data {
            Restored::Document(d) if restore => self.doc = d,
            Restored::Settings(s) if restore => {
                self.settings = s;
                self.ctx.set_fonts(theme::fonts(self.settings.font_family.as_deref()));
                self.find_cli();
            }
            _ => {
                let _ = self.saver.send(Save { file: offer.file, change: Change::Declined(copy.path) });
            }
        }
        if offer.file == Document::FILE {
            self.save_document();
        } else {
            self.save_settings();
            self.start_history();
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
        if !self.settings.reopen_sessions || self.reopen.crashed {
            return;
        }
        let all: Vec<String> = self.doc.current().sessions.iter().map(|s| s.id.clone()).collect();
        self.reopen.decided(&all);
        self.start_several(all);
    }

    /// Notes the state of each terminal that runs, for the next time Orbit opens.
    pub(super) fn remember_sessions(&mut self, focused: bool) {
        let now = recovery::now();
        let mut memory = std::mem::take(&mut self.reopen.memory);
        let mut news = std::mem::take(&mut self.reopen.unsaved);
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
        self.mark_running(news);
        // At once: waiting for more news would need a timer, and the saver writes only the last of several.
        if news {
            self.save_memory();
        }
    }

    pub(super) fn save_memory(&mut self) {
        // Without the saved workspaces, their sessions would look deleted.
        let file = Document::FILE;
        if self.held.contains(&file) || self.offers.iter().any(|o| o.file == file) {
            return;
        }
        self.reopen.memory.retain(|id| self.doc.locate(id).is_some());
        self.save(&self.reopen.memory);
    }

    /// Sessions of this workspace that are still to be decided about, and those of any workspace that
    /// were running when Orbit stopped.
    fn reopenable(&self) -> Vec<&Session> {
        let stopped = |s: &&Session| self.reopen.offered.contains(&s.id) && !self.live.contains_key(&s.id);
        let current = &self.doc.current().id;
        let lost = |s: &&Session| self.reopen.lost.contains(&s.id);
        let mut sessions: Vec<_> = self
            .doc
            .workspaces
            .iter()
            .flat_map(|w| w.sessions.iter().filter(move |s| w.id == *current || lost(s)))
            .filter(stopped)
            .collect();
        if !sessions.is_empty() {
            let mut coming = self.launches();
            coming.retain(|(_, state)| state.can_cancel() || state.busy());
            sessions.retain(|s| !coming.iter().any(|(id, _)| *id == s.id));
        }
        sessions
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
                // A click on a text leaves the keyboard to the terminal.
                ui.style_mut().interaction.selectable_labels = false;
                let n = self.picked(all);
                self.pick_box(ui, all, "All terminals", WIDTH, &mut act);
                let room = ui.ctx().content_rect().bottom() - ui.cursor().top() - BELOW;
                scroll(ui, "reopen", Rangef::new(0.0, room.clamp(ROWS.min, ROWS.max)), |ui| {
                    let now = recovery::now();
                    for p in projects {
                        self.reopen_project(ui, p, now, &mut act);
                    }
                });
                ui.add_space(space::S);
                let still = all.iter().any(|id| self.reopen.left.contains_key(id));
                let words = if still {
                    "Some programs of last time were still running. New ones start beside them."
                } else {
                    "Their programs ended when Orbit closed. New ones will start."
                };
                hint(ui, words);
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

    /// A checkbox for all of `ids`, with its name as far as it fits in `width`.
    fn pick_box(
        &self,
        ui: &mut Ui,
        ids: &[String],
        name: &str,
        width: f32,
        act: &mut Option<Act>,
    ) -> Response {
        let label = cut(ui.painter(), name, theme::ui_font(size::BODY), width);
        let mut on = self.picked(ids) == ids.len();
        let r = checkbox(ui, &mut on, &label, None);
        if r.changed() {
            *act = Some(Act::Pick(ids.to_vec(), on));
        }
        if label == name { r } else { r.on_hover_text(name) }
    }

    fn reopen_project(&self, ui: &mut Ui, project: &Project<'_>, now: u64, act: &mut Option<Act>) {
        let ids: Vec<String> = project.sessions.iter().map(|s| s.id.clone()).collect();
        ui.scope(|ui| {
            let (n, right) = (self.picked(&ids), ui.max_rect().right());
            let name = project.name.as_deref().unwrap_or("No folder");
            let r = self.pick_box(ui, &ids, name, ui.available_width() - 100.0, act);
            let at = pos2(right, r.rect.center().y);
            let words = format!("{n} of {}", ids.len());
            ui.painter().text(at, Align2::RIGHT_CENTER, words, theme::ui_font(size::SMALL), theme::SECONDARY);
        });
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
        let r = self.pick_box(ui, std::slice::from_ref(&s.id), &s.name, room, act);
        p.galley(pos2(right - way.size().x, r.rect.center().y - way.size().y / 2.0), way, theme::SECONDARY);
        let mut words = match self.reopen.memory.last(&s.id) {
            Some(l) => {
                let age = status::age_ms(l.used, now);
                ui.ctx().request_repaint_after(status::next_age(age, now));
                format!("Last state {}, used {} ago", state_words(l.state), elapsed(age))
            }
            None => "Last state not available".into(),
        };
        if let Some(pids) = self.reopen.left.get(&s.id) {
            words = format!("Still running when Orbit opened: {}", numbers(pids));
        } else if self.reopen.lost.contains(&s.id) {
            words = format!("Was running. {words}");
        }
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
            Act::Dismiss => self.reopen.decided(&all),
            Act::Start => {
                self.reopen.memory.choose(all.iter().map(String::as_str), &self.reopen.picked);
                self.save_memory();
                self.reopen.decided(&all);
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
        let Some(offer) = self.offers.first_mut() else { return Outcome::Close };
        let since_1970 = |t: SystemTime| t.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let dates: Vec<(usize, String)> = offer
            .copies
            .iter()
            .map(|c| local_minute(since_1970(c.saved).as_millis() as u64).unwrap_or_default())
            .enumerate()
            .collect();
        let (file, mut at) = (offer.file, offer.at);
        let copy = &offer.copies[at];
        let age = copy.saved.elapsed().unwrap_or_default().as_millis() as u64;
        let (heading, holds, without) = match &copy.data {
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
            let many = dates.len() > 1;
            let which = if many { "copies. This one was saved" } else { "a copy saved" };
            let on = &dates[at].1;
            ui.label(format!("{file} is damaged. Orbit has {which} on {on}, {} ago.{holds}", elapsed(age)));
            if many {
                let choices: Vec<(usize, &str)> = dates.iter().map(|(i, d)| (*i, d.as_str())).collect();
                segmented(ui, &mut at, &choices, None);
            }
            hint(ui, "The damaged file is kept. Starting empty keeps the newest copy too.");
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
        if at != offer.at {
            offer.at = at;
            ctx.request_repaint();
        }
        let Some(restore) = answer else { return Outcome::Keep };
        self.answer_offer(restore);
        Outcome::Close
    }
}
