//! One request after another. The mode reads states and events and moves the user; it never writes to a
//! program.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Context, Id, RichText, vec2};

use crate::app::App;
use crate::app::camera::ViewToken;
use crate::app::chrome::floating;
use crate::app::controls::Button;
use crate::app::status::{Kind, Status};
use crate::app::widgets::panel;
use crate::claude::feed::{Cursor, EventKind};
use crate::claude::state::Confidence;
use crate::theme::{self, bar, size, space};

/// How long "Resolved" shows before the next one.
const SHOWN: Duration = Duration::from_millis(1000);
/// No move while the user typed this short a time ago.
const QUIET: Duration = Duration::from_secs(2);
/// What was being typed during a move is not for the new terminal.
const GUARD: Duration = Duration::from_millis(300);

struct Item {
    id: String,
    name: String,
    kind: Kind,
    epoch: u64,
    since_ms: u64,
    reason: String,
    visited: bool,
    /// An event told that the request got its answer.
    answered: bool,
    done: bool,
}

impl Item {
    fn new(id: &str, name: &str, status: &Status) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            kind: status.kind,
            epoch: status.epoch,
            since_ms: status.since_ms.unwrap_or_default(),
            reason: status.describe(),
            visited: false,
            answered: false,
            done: false,
        }
    }

    fn update(&mut self, status: &Status) {
        if status.epoch != self.epoch {
            self.answered = false;
        }
        (self.kind, self.epoch) = (status.kind, status.epoch);
        self.since_ms = status.since_ms.unwrap_or_default();
        self.reason = status.describe();
    }

    fn asks(&self) -> bool {
        matches!(self.kind, Kind::Permission | Kind::Question)
    }
}

pub(in crate::app) struct Intervention {
    from: ViewToken,
    keyboard: Option<String>,
    selection: Vec<String>,
    items: Vec<Item>,
    at: usize,
    cursor: Cursor,
    /// The one shown had its answer already, or it has been counted: only a new one moves on.
    settled: bool,
    /// When the session that is shown got its answer.
    resolved: Option<Instant>,
    typed: Option<Instant>,
    /// Typed in the session that is shown.
    typed_here: bool,
    /// Text in the session that is shown that Enter has not sent yet.
    unsent: bool,
    /// The one that was shown is over, and the user has not been taken from it yet.
    leaving: Option<String>,
    moved_by_itself: Option<Instant>,
    /// Controls of the bar, to know whether Escape was pressed on it.
    controls: Vec<Id>,
}

#[derive(Clone, Copy)]
enum Step {
    Previous,
    Skip,
    Next,
    Finish,
}

impl Intervention {
    fn current(&self) -> Option<&Item> {
        self.items.get(self.at)
    }

    /// The next one without an answer, after the one shown or else before it. One that took the place of
    /// a closed session counts until the user has seen it.
    fn following(&self) -> Option<usize> {
        let open = |i: &usize| !self.items[*i].done && (*i != self.at || !self.items[*i].visited);
        (self.at + 1..self.items.len()).chain(0..(self.at + 1).min(self.items.len())).find(open)
    }
}

impl App {
    pub(in crate::app) fn intervene(&mut self) {
        if self.intervention.is_some() {
            self.finish_intervention();
            return;
        }
        let queue = self.queue();
        let items: Vec<_> = queue
            .iter()
            .filter(|a| a.status.alerting())
            .map(|a| Item::new(&a.id, &a.name, &a.status))
            .collect();
        if items.is_empty() {
            self.info("Nothing needs your attention");
            return;
        }
        self.intervention = Some(Box::new(Intervention {
            from: self.view_token(),
            keyboard: self.active.clone(),
            selection: self.selection.clone(),
            items,
            at: 0,
            cursor: Cursor::default(),
            settled: false,
            resolved: None,
            typed: None,
            typed_here: false,
            unsent: false,
            leaving: None,
            moved_by_itself: None,
            controls: Vec::new(),
        }));
        self.show_intervention(0, false);
    }

    fn show_intervention(&mut self, at: usize, by_itself: bool) {
        let Some(m) = &mut self.intervention else { return };
        m.at = at.min(m.items.len().saturating_sub(1));
        (m.resolved, m.typed_here, m.unsent, m.leaving) = (None, false, false, None);
        m.moved_by_itself = by_itself.then(Instant::now);
        let Some(item) = m.items.get_mut(m.at) else { return };
        item.visited = true;
        m.settled = item.done;
        let id = item.id.clone();
        self.focus_session(&id);
        self.ctx.request_repaint();
    }

    /// Back to where the mode was started, workspace and keyboard included.
    pub(in crate::app) fn finish_intervention(&mut self) {
        let Some(m) = self.intervention.take() else { return };
        self.return_to(&m.from);
        match m.keyboard.filter(|id| self.doc.current().session(id).is_some()) {
            Some(id) => self.give_keyboard(&id),
            None => self.free_keyboard(),
        }
        self.selection = m.selection;
        self.selection.retain(|id| self.doc.current().item(id).is_some());
        self.ctx.request_repaint();
    }

    /// Escape on a control of the bar ends the mode. One in a terminal is for its program.
    pub(in crate::app) fn escape_intervention(&mut self) -> bool {
        let ring = self.ctx.memory(|m| m.focused());
        let on_bar =
            self.intervention.as_ref().is_some_and(|m| ring.is_some_and(|r| m.controls.contains(&r)));
        if on_bar {
            self.finish_intervention();
        }
        on_bar
    }

    /// Whether keys must not reach a terminal yet, because the mode has just moved there.
    pub(in crate::app) fn intervention_holds_keys(&self) -> bool {
        self.intervention.as_ref().is_some_and(|m| m.moved_by_itself.is_some_and(|t| t.elapsed() < GUARD))
    }

    /// What the user typed or pasted in a terminal. `sends` for Enter, and for what clears the line.
    pub(in crate::app) fn intervention_saw_typing(&mut self, id: &str, text: Option<&str>, sends: bool) {
        let asks = self.doc.current().session(id).is_some_and(|s| self.status(s).asks());
        let Some(m) = &mut self.intervention else { return };
        m.typed = Some(Instant::now());
        if m.current().is_none_or(|i| i.id != id) {
            return;
        }
        m.typed_here = true;
        // A digit is the whole answer to a request.
        let answer = asks && text.is_some_and(|t| t.len() == 1 && t.as_bytes()[0].is_ascii_digit());
        if sends {
            m.unsent = false;
        } else if text.is_some() && !answer {
            m.unsent = true;
        }
    }

    /// Reads what happened and moves on when the request that is shown got its answer.
    pub(in crate::app) fn step_intervention(&mut self, focused: bool) {
        let Some(mut m) = self.intervention.take() else { return };
        self.read_answers(&mut m);
        if let Some(over) = self.follow_sessions(&mut m) {
            m.leaving.get_or_insert(over);
        }
        let done = m.current().is_some_and(|i| i.done);
        if !done {
            (m.settled, m.resolved) = (false, None);
        } else if !m.settled {
            (m.settled, m.resolved) = (true, Some(Instant::now()));
        }
        let go = self.time_to_move(&m, focused);
        self.intervention = Some(m);
        if let Some(at) = go {
            self.show_intervention(at, true);
        }
    }

    /// Where to go by itself now. Never while the user is busy anywhere: the keyboard would follow.
    fn time_to_move(&self, m: &Intervention, focused: bool) -> Option<usize> {
        let (here, shown, next) = match (&m.leaving, m.resolved) {
            (Some(over), _) => {
                let open = m.current().is_some_and(|i| !i.done);
                (over.as_str(), Duration::ZERO, if open { Some(m.at) } else { m.following() })
            }
            (None, Some(since)) if !m.unsent => {
                let left = SHOWN.saturating_sub(since.elapsed());
                (m.current()?.id.as_str(), left, m.following())
            }
            _ => return None,
        };
        let busy = !focused
            || self.dialog.is_some()
            || self.editing.is_some()
            || self.inspector.keys.holds
            || egui::Popup::is_any_open(&self.ctx)
            || self.ctx.memory(|mem| mem.focused()).is_some()
            // A session that is gone has left the keyboard to no one.
            || self.active.as_deref().map_or(m.leaving.is_none(), |a| a != here);
        if busy {
            return None;
        }
        let quiet = m.typed.map_or(Duration::ZERO, |t| QUIET.saturating_sub(t.elapsed()));
        let left = shown.max(quiet);
        if !left.is_zero() {
            self.ctx.request_repaint_after(left);
            return None;
        }
        next
    }

    fn read_answers(&self, m: &mut Intervention) {
        let Some(hub) = &self.hub else { return };
        for report in hub.feed.read(&mut m.cursor, Duration::ZERO).reports {
            let e = report.event;
            if e.confidence != Confidence::Reported {
                continue;
            }
            let typed = m.typed_here && m.items.get(m.at).is_some_and(|i| i.id == report.terminal);
            for item in m.items.iter_mut().filter(|i| i.id == report.terminal && e.at_ms >= i.since_ms) {
                item.answered |= match e.kind {
                    EventKind::PermissionResolved(_)
                    | EventKind::QuestionResolved
                    | EventKind::Interrupted => item.asks(),
                    // Also sent when background work reports back, so the user must have typed.
                    EventKind::PromptSubmitted => !item.asks() && typed,
                    _ => false,
                };
            }
        }
    }

    /// Drops sessions that are over, adds new requests at the end, and tells which ones are answered.
    /// Returns the one that was shown, when it is gone.
    fn follow_sessions(&mut self, m: &mut Intervention) -> Option<String> {
        let mut gone = None;
        let mut i = 0;
        while i < m.items.len() {
            let item = &mut m.items[i];
            let status = self.doc.locate(&item.id).map(|(_, s)| self.status(s));
            let over =
                status.as_ref().is_none_or(|s| matches!(s.kind, Kind::Exited | Kind::Stopped | Kind::Failed));
            let mut drop = over;
            if over {
                let how = if status.is_none() { "was closed" } else { "has ended" };
                let words = format!("{} {how}", item.name);
                self.info(words);
            } else if let Some(status) = status {
                let same = status.needs_attention() && status.epoch == item.epoch;
                // It asks again before the user has moved on.
                if item.done && i == m.at && status.asks() && status.epoch != item.epoch {
                    (item.done, item.answered) = (false, false);
                }
                if !item.done {
                    // With two requests open, a key pressed for the second only lets Orbit guess.
                    let guessed = status.inferred && status.kind == Kind::Working;
                    let over = if item.asks() { !status.asks() && !guessed } else { !same };
                    item.done = item.answered && over;
                }
                if !item.done && status.needs_attention() {
                    item.update(&status);
                }
                // Settled before the user came to it.
                drop = i != m.at && !item.visited && !status.needs_attention() && !item.done;
            }
            if !drop {
                i += 1;
                continue;
            }
            let removed = m.items.remove(i);
            if i < m.at {
                m.at -= 1;
            } else if i == m.at && removed.visited {
                gone = Some(removed.id);
            }
        }
        let shown = m.current().map(|i| i.id.clone());
        for a in self.queue().iter().filter(|a| a.status.alerting() && Some(&a.id) != shown.as_ref()) {
            let last = m.items.iter().rev().find(|i| i.id == a.id);
            if last.is_none_or(|i| i.done && i.epoch != a.status.epoch) {
                m.items.push(Item::new(&a.id, &a.name, &a.status));
            }
        }
        gone
    }

    pub(in crate::app) fn intervention_bar(&mut self, ctx: &Context) {
        let Some(m) = &self.intervention else { return };
        let total = m.items.len();
        let place = format!("{} of {total}", (m.at + 1).min(total));
        let (name, reason) = m.current().map_or(("Nothing else waits", ""), |i| (&i.name, &i.reason));
        let resolved = m.current().is_some_and(|i| i.done);
        let previous = m.at > 0;
        let skip = m.current().is_some_and(|i| !i.done) && m.at + 1 < total;
        let next = m.following().is_some();
        let launch = if self.launch.shown { bar::HEIGHT + space::M } else { 0.0 };
        let down = bar::EDGE + bar::HEIGHT + space::S + launch;
        let mut step = None;
        let mut controls = Vec::new();
        floating("intervention", Align2::CENTER_TOP, vec2(0.0, down)).show(ctx, |ui| {
            panel(ui.ctx()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S;
                    let words = |t: &str, color| {
                        RichText::new(t.to_owned()).font(theme::ui_font(size::BODY)).color(color)
                    };
                    ui.label(words(&place, theme::TEXT));
                    ui.label(words(name, theme::TEXT).strong());
                    if resolved {
                        ui.label(words("Resolved", theme::TEXT));
                    } else if !reason.is_empty() {
                        ui.label(words(reason, theme::TEXT));
                    }
                    let mut button = |ui: &mut eframe::egui::Ui, label, on: bool, does| {
                        let r = ui.add_enabled_ui(on, |ui| Button::quiet(label).show(ui)).inner;
                        controls.push(r.id);
                        if r.clicked() {
                            step = Some(does);
                        }
                    };
                    button(ui, "Previous", previous, Step::Previous);
                    button(ui, "Skip", skip, Step::Skip);
                    button(ui, "Next", next, Step::Next);
                    button(ui, "Finish", true, Step::Finish);
                });
            });
        });
        let Some(m) = &mut self.intervention else { return };
        m.controls = controls;
        match step {
            None => {}
            Some(Step::Finish) => self.finish_intervention(),
            Some(Step::Previous) => {
                let at = m.at.saturating_sub(1);
                self.show_intervention(at, false);
            }
            // It comes back after all the others.
            Some(Step::Skip) => {
                let item = m.items.remove(m.at);
                m.items.push(item);
                let at = m.at;
                self.show_intervention(at, false);
            }
            Some(Step::Next) => {
                if let Some(at) = m.following() {
                    self.show_intervention(at, false);
                }
            }
        }
    }
}
