//! The history of events over the canvas. It only reads what the store kept and moves the user.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use eframe::egui::{Context, Event, FocusDirection, IdSalt, Key, Modifiers, ScrollArea, Ui, vec2};

use super::App;
use super::controls::{
    Blank, Button, Field, actions, answer, autofocus, option, refocus, row, segmented, was_enter,
};
use super::dialogs::{Dialog, Outcome, modal, title};
use super::status::count;
use super::widgets::{hint, text};
use crate::persist::Saved;
use crate::recovery;
use crate::settings::{Action, Settings};
use crate::theme::{self, size, space};
use crate::timeline::{Answer, History, Position, Query, Record, Type};
use crate::usage::date::local_minute;

const ROW: f32 = 26.0;
const GAP: f32 = 1.0;
/// Events asked at once.
const PAGE: usize = 500;
/// Rows left below the view when the next page is asked for.
const AHEAD: usize = 100;
/// Without input for this long, the user was away.
const AWAY: u64 = 10 * 60_000;
/// Nothing for this long is said between two events.
const PAUSE: u64 = 10 * 60_000;
/// Tools of one session that follow each other within this are one line.
const TOGETHER: u64 = 5 * 60_000;
const DAYS: &[(u32, &str)] = &[(7, "7 days"), (30, "30 days"), (90, "90 days")];

/// When the user last did something, and where they left the last time they were away. In memory only.
pub(super) struct Away {
    last: u64,
    left: Option<u64>,
}

impl Away {
    pub(super) fn new() -> Self {
        Self { last: recovery::now(), left: None }
    }

    fn used(&mut self, at: u64) {
        if at.saturating_sub(self.last) >= AWAY {
            self.left = Some(self.last);
        }
        self.last = at;
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Scope {
    Everything,
    Project,
    Session,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    All,
    Requests,
    Errors,
    Responses,
    Tools,
}

impl Sort {
    fn kinds(self) -> Vec<Type> {
        match self {
            Self::All => Vec::new(),
            Self::Requests => vec![Type::PermissionRequested, Type::QuestionAsked],
            Self::Errors => vec![Type::Failed, Type::LimitReached],
            Self::Responses => vec![Type::ResponseFinished],
            Self::Tools => vec![Type::ToolStarted],
        }
    }
}

const SORTS: &[(Sort, &str)] = &[
    (Sort::All, "All"),
    (Sort::Requests, "Requests"),
    (Sort::Errors, "Errors"),
    (Sort::Responses, "Responses"),
    (Sort::Tools, "Tools"),
];

/// One line of the list.
enum Row {
    Day(String),
    Pause(u64),
    Left(u64),
    /// The newest of `count` events, the oldest of which was at `first`.
    Events {
        record: usize,
        first: u64,
        count: usize,
    },
}

pub struct Timeline {
    project: Option<String>,
    session: Option<(String, String)>,
    scope: Scope,
    sort: Sort,
    search: String,
    asked: Option<Receiver<Answer>>,
    /// The answer on its way takes the place of what is shown.
    replaces: bool,
    records: Vec<Record>,
    next: Option<Position>,
    rows: Rows,
    failure: Option<String>,
    /// Where the user left, and what was counted since.
    left: Option<u64>,
    counting: Option<Receiver<Answer>>,
    counts: Option<[usize; 3]>,
    clearing: bool,
    /// The shorter period that waits for a second click: it removes events for good.
    shorter: Option<u32>,
    /// The event row that Enter goes to.
    cursor: Option<usize>,
    /// Changes with the question, so that the new list starts at its top.
    round: u32,
    /// Rows in view in the last frame.
    seen: std::ops::Range<usize>,
}

/// What the rows so far leave to the next page.
#[derive(Default)]
struct Rows {
    list: Vec<Row>,
    /// The row of the tools of each session that may still take an older one.
    open: HashMap<String, usize>,
    /// Where the user left, until its row is placed.
    left: Option<u64>,
    day: String,
    newer: Option<u64>,
    /// Records that already have their row.
    read: usize,
}

impl Rows {
    fn new(left: Option<u64>) -> Self {
        Self { left, ..Self::default() }
    }

    /// Adds the records that have no row yet. Newest first, as the records are.
    fn add(&mut self, records: &[Record], pauses: bool, all_read: bool) {
        for (i, r) in records.iter().enumerate().skip(self.read) {
            if self.left.is_some_and(|at| r.at < at) {
                self.list.extend(self.left.take().map(Row::Left));
                self.open.clear();
            }
            if r.kind == Type::ToolStarted
                && let Some(Row::Events { first, count, .. }) =
                    self.open.get(&r.session).and_then(|&at| self.list.get_mut(at))
                && first.saturating_sub(r.at) <= TOGETHER
            {
                *first = r.at;
                *count += 1;
                self.newer = Some(r.at);
                continue;
            }
            let gap = self.newer.map(|n| n.saturating_sub(r.at)).filter(|g| pauses && *g >= PAUSE);
            self.list.extend(gap.map(|g| Row::Pause(g / 60_000)));
            self.newer = Some(r.at);
            let date = local_minute(r.at).map(|t| t[..10].to_owned()).unwrap_or_default();
            if date != self.day {
                self.day.clone_from(&date);
                self.list.push(Row::Day(date));
            }
            if r.kind == Type::ToolStarted {
                self.open.insert(r.session.clone(), self.list.len());
            } else {
                self.open.remove(&r.session);
            }
            self.list.push(Row::Events { record: i, first: r.at, count: 1 });
        }
        self.read = records.len();
        if all_read && !records.is_empty() {
            self.list.extend(self.left.take().map(Row::Left));
        }
    }
}

/// `14:05`, in the time zone of Windows.
fn clock(at: u64) -> String {
    local_minute(at).map(|t| t[11..].to_owned()).unwrap_or_default()
}

fn words(r: &Record, first: u64, count: usize) -> String {
    let tool = |what: &str| match &r.tool {
        Some(tool) => format!("{what}: {tool}"),
        None => what.to_owned(),
    };
    let what = match r.kind {
        Type::ToolStarted if count > 1 => {
            let minutes = ((r.at.saturating_sub(first) + 30_000) / 60_000).max(1);
            format!("{count} tools used in {minutes} min")
        }
        Type::ToolStarted => tool("Tool used"),
        Type::SessionStarted => "Session started".into(),
        Type::PromptSubmitted => "Prompt sent".into(),
        Type::PermissionRequested => tool("Permission requested"),
        Type::PermissionResolved => tool("Permission resolved"),
        Type::QuestionAsked => "Question asked".into(),
        Type::QuestionResolved => "Question answered".into(),
        Type::ResponseFinished => "Response finished".into(),
        Type::Interrupted => "Interrupted".into(),
        Type::Failed => "Failed".into(),
        Type::LimitReached => "Limit reached".into(),
        Type::SignalLost => "Signal lost".into(),
        Type::Exited => "Program ended".into(),
    };
    if r.inferred { what + " (inferred)" } else { what }
}

impl App {
    /// Pretends that the user did nothing for this long.
    #[doc(hidden)]
    pub fn rest(&mut self, time: Duration) {
        self.away.last = self.away.last.saturating_sub(time.as_millis() as u64);
    }

    pub(super) fn note_use(&mut self, new: &[Event]) {
        if new.iter().any(|e| !matches!(e, Event::WindowFocused(_))) {
            self.away.used(recovery::now());
        }
    }

    /// Starts recording, unless the files are not ours to write, or the user's choices about the history
    /// are not known: recording or removing events on the defaults could not be undone.
    pub(super) fn start_history(&mut self) {
        let file = Settings::FILE;
        let unknown = self.held.contains(&file) || self.offers.iter().any(|o| o.file == file);
        let Some(hub) = self.hub.clone().filter(|_| !self.read_only && !unknown) else { return };
        let preferences = self.settings.blocks.timeline.clone();
        match History::start(&self.dir, hub, preferences, self.waker.clone()) {
            Ok(history) => self.events = Some(history),
            Err(e) => self.error(format!("The history is not recorded: {e}")),
        }
    }

    /// Opens the history of everything, or of this session alone.
    pub(super) fn open_timeline(&mut self, only: Option<&str>) {
        let id = only
            .map(str::to_owned)
            .or_else(|| self.active.clone())
            .or_else(|| (self.selection.len() == 1).then(|| self.selection[0].clone()));
        let found =
            id.and_then(|id| self.doc.locate(&id).map(|(_, s)| (s.project(), (id.clone(), s.name.clone()))));
        let (project, session) = found.map_or((None, None), |(p, s)| (p, Some(s)));
        let mut t = Box::new(Timeline {
            scope: if only.is_some() && session.is_some() { Scope::Session } else { Scope::Everything },
            project,
            session,
            sort: Sort::All,
            search: String::new(),
            asked: None,
            replaces: true,
            records: Vec::new(),
            next: None,
            rows: Rows::default(),
            failure: None,
            left: self.away.left,
            counting: None,
            counts: None,
            clearing: false,
            shorter: None,
            cursor: None,
            round: 0,
            seen: 0..0,
        });
        self.ask_anew(&mut t);
        self.dialog = Some(Dialog::Timeline(t));
    }

    /// What the scope and the search let through. `None` when no session can match.
    fn question(&self, t: &Timeline) -> Option<Query> {
        let mut q = Query { limit: PAGE, kinds: t.sort.kinds(), ..Query::default() };
        match t.scope {
            Scope::Everything => {}
            Scope::Project => q.project.clone_from(&t.project),
            Scope::Session => q.sessions.extend(t.session.as_ref().map(|s| s.0.clone())),
        }
        let search = t.search.trim().to_lowercase();
        if !search.is_empty() {
            // Names are not stored: only a session that is still there can be found by its name.
            let found = self.doc.workspaces.iter().flat_map(|w| &w.sessions);
            let found = found.filter(|s| s.name.to_lowercase().contains(&search)).map(|s| s.id.clone());
            let found: Vec<_> = match t.scope {
                Scope::Session => found.filter(|id| q.sessions.contains(id)).collect(),
                _ => found.collect(),
            };
            if found.is_empty() {
                return None;
            }
            q.sessions = found;
        }
        Some(q)
    }

    fn ask_anew(&self, t: &mut Timeline) {
        t.round += 1;
        t.replaces = true;
        t.next = None;
        t.cursor = None;
        t.failure = None;
        t.counts = None;
        t.seen = 0..0;
        let question = self.question(t);
        let history = self.events.as_ref();
        t.asked = question.clone().zip(history).map(|(q, h)| h.ask(q));
        t.counting = question.zip(history).zip(t.left).map(|((mut q, h), left)| {
            q.kinds =
                [Sort::Responses, Sort::Requests, Sort::Errors].into_iter().flat_map(Sort::kinds).collect();
            q.from = Some(left);
            q.limit = usize::MAX;
            h.ask(q)
        });
        if t.asked.is_none() {
            t.records.clear();
            t.rows = Rows::default();
        }
    }

    fn take_answers(&self, t: &mut Timeline) {
        match t.counting.as_ref().map(Receiver::try_recv) {
            Some(Ok(Answer::Page { records, .. })) => {
                let of = |s: Sort| {
                    let kinds = s.kinds();
                    records.iter().filter(|r| kinds.contains(&r.kind)).count()
                };
                t.counts = Some([of(Sort::Responses), of(Sort::Requests), of(Sort::Errors)]);
                t.counting = None;
            }
            Some(Err(TryRecvError::Empty)) | None => {}
            Some(_) => t.counting = None,
        }
        let Some(answer) = t.asked.as_ref().map(Receiver::try_recv) else { return };
        match answer {
            Err(TryRecvError::Empty) => return,
            Ok(Answer::Page { records, next }) => {
                if std::mem::take(&mut t.replaces) {
                    t.records = records;
                    t.rows = Rows::new(t.left);
                } else {
                    t.records.extend(records);
                }
                t.next = next;
                let pauses = t.sort == Sort::All && t.search.trim().is_empty();
                t.rows.add(&t.records, pauses, t.next.is_none());
            }
            Ok(Answer::Changed) => return self.ask_anew(t),
            Ok(Answer::Failed(why)) => t.failure = Some(why),
            Err(TryRecvError::Disconnected) => t.failure = Some("The history stopped".into()),
        }
        t.asked = None;
    }

    /// Asks for older events when the view comes close to the end of what was read.
    fn ask_older(&self, t: &mut Timeline) {
        if t.next.is_none() || t.asked.is_some() || t.seen.end + AHEAD < t.rows.list.len() {
            return;
        }
        let (Some(after), Some(mut q), Some(h)) = (t.next.take(), self.question(t), self.events.as_ref())
        else {
            return;
        };
        q.after = Some(after);
        t.asked = Some(h.ask(q));
    }

    /// Moves the cursor with the arrows. Returns the session that Enter goes to.
    /// Returns the session that Enter goes to, and whether the cursor moved.
    fn timeline_keys(&self, ctx: &Context, t: &mut Timeline) -> (Option<String>, bool) {
        let field = ctx.text_edit_focused() || ctx.memory(|m| m.focused()).is_none();
        let arrow = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let (up, down) = (arrow(Key::ArrowUp), arrow(Key::ArrowDown));
        let events = |at: &usize| matches!(t.rows.list.get(*at), Some(Row::Events { .. }));
        let mut moved = false;
        if up || down {
            refocus(ctx);
            // egui has already read the arrow, and would go to another control after this frame.
            ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
            let found = match (t.cursor, down) {
                (None, _) => (0..t.rows.list.len()).find(events),
                (Some(at), true) => (at + 1..t.rows.list.len()).find(events),
                (Some(at), false) => (0..at).rev().find(events),
            };
            if found.is_some() {
                t.cursor = found;
                moved = true;
            }
        }
        let enter = field && ctx.input(was_enter);
        if enter {
            ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        }
        let chosen = enter.then(|| self.session_of(t, t.cursor?)).flatten();
        (chosen, moved)
    }

    fn session_of(&self, t: &Timeline, at: usize) -> Option<String> {
        let Some(Row::Events { record, .. }) = t.rows.list.get(at) else { return None };
        let id = &t.records.get(*record)?.session;
        self.doc.locate(id).map(|_| id.clone())
    }

    pub(super) fn timeline(&mut self, ctx: &Context, t: &mut Timeline) -> Outcome {
        if self.events.is_none() {
            let (_, close) = modal(ctx, 420.0, |ui| {
                title(ui, "History");
                Blank::unavailable("The history is not available").show(ui);
            });
            return if close { Outcome::Close } else { Outcome::Keep };
        }
        self.take_answers(t);
        let toggle = self.settings.shortcut(Action::Timeline);
        if toggle.is_some_and(|s| ctx.input_mut(|i| i.consume_key(s.modifiers, s.key))) {
            return Outcome::Close;
        }
        let mut again = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5));
        let (mut go, moved) = self.timeline_keys(ctx, t);
        let before = (t.scope.clone(), t.sort, t.search.clone());
        let mut preferences = self.settings.blocks.timeline.clone();
        let mut clear = None;
        let width = (ctx.content_rect().width() - 2.0 * space::XL).min(860.0);
        let (done, dismissed) = modal(ctx, width, |ui| {
            title(ui, "History");
            self.timeline_filters(ui, t);
            if !preferences.enabled {
                hint(ui, "History is off. Nothing new is recorded.");
            }
            if let (Some([responses, requests, errors]), true) = (t.counts, t.left.is_some()) {
                let since = [(responses, "response"), (requests, "request"), (errors, "error")];
                let since: Vec<_> = since.iter().map(|(n, one)| count(*n, one)).collect();
                hint(ui, format!("Since then: {}", since.join(", ")));
            }
            let height = (ui.ctx().content_rect().height() - 300.0).clamp(4.0 * ROW, 520.0);
            if let Some(id) = self.timeline_list(ui, t, height, moved) {
                go = Some(id);
            }
            ui.add_space(space::S);
            option(ui, &mut preferences.enabled, "Record history", "Event names and times only", None);
            ui.horizontal(|ui| {
                hint(ui, "Keep for");
                let mut days = preferences.days;
                segmented(ui, &mut days, DAYS, None);
                if days > preferences.days {
                    preferences.days = days;
                    t.shorter = None;
                } else if days < preferences.days {
                    t.shorter = Some(days);
                }
                if let Some(days) = t.shorter {
                    if Button::danger("Delete older events").show(ui).clicked() {
                        preferences.days = days;
                        t.shorter = None;
                    }
                    if Button::new("Keep them").show(ui).clicked() {
                        t.shorter = None;
                    }
                }
            });
            let mut done = false;
            actions(ui, |ui| {
                done = answer(ui, "Done", None);
                if !t.clearing {
                    t.clearing = Button::new("Clear history").show(ui).clicked();
                    return;
                }
                if Button::danger("Clear everything").show(ui).clicked() {
                    clear = Some(None);
                }
                if let Some((id, _)) = t.session.as_ref().filter(|_| t.scope == Scope::Session)
                    && Button::danger("Clear this session").show(ui).clicked()
                {
                    clear = Some(Some(id.clone()));
                }
                if Button::new("Cancel").show(ui).clicked() {
                    t.clearing = false;
                }
            });
            done
        });
        if preferences != self.settings.blocks.timeline {
            if let Some(h) = &self.events {
                h.configure(&preferences);
            }
            again |= preferences.days != self.settings.blocks.timeline.days;
            self.settings.blocks.timeline = preferences;
            self.save_settings();
        }
        if let (Some(session), Some(h)) = (clear, &self.events) {
            h.clear(session.as_deref());
            t.clearing = false;
            again = true;
        }
        if again || before != (t.scope.clone(), t.sort, t.search.clone()) {
            self.ask_anew(t);
            ctx.request_repaint();
        } else {
            self.ask_older(t);
        }
        if let Some(id) = go {
            self.visit(&id, |app| app.focus_session(&id));
            return Outcome::Close;
        }
        if done || dismissed { Outcome::Close } else { Outcome::Keep }
    }

    fn timeline_filters(&self, ui: &mut Ui, t: &mut Timeline) {
        autofocus(ui, Field::new(&mut t.search).hint("Search by session name"));
        ui.horizontal_wrapped(|ui| {
            segmented(ui, &mut t.sort, SORTS, None);
            let mut scopes = vec![(Scope::Everything, "Everything")];
            scopes.extend(t.project.as_deref().map(|p| (Scope::Project, p)));
            scopes.extend(t.session.as_ref().map(|s| (Scope::Session, s.1.as_str())));
            if scopes.len() > 1 {
                ui.add_space(space::L);
                segmented(ui, &mut t.scope, &scopes, None);
            }
        });
    }

    /// Only the rows in view are laid out. Returns the session of a row that was clicked.
    fn timeline_list(&self, ui: &mut Ui, t: &mut Timeline, height: f32, moved: bool) -> Option<String> {
        let blank = if let Some(why) = &t.failure {
            Some(Blank::error(why))
        } else if !t.rows.list.is_empty() {
            None
        } else if t.asked.is_some() {
            Some(Blank::loading("Reading the history"))
        } else if t.sort != Sort::All || t.scope != Scope::Everything || !t.search.trim().is_empty() {
            Some(Blank::empty("Nothing matches"))
        } else {
            Some(Blank::empty("Nothing recorded yet"))
        };
        if let Some(blank) = blank {
            ui.allocate_ui(vec2(ui.available_width(), height), |ui| {
                ui.set_min_height(height);
                blank.show(ui);
            });
            return None;
        }
        let mut go = None;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = GAP;
            let mut area = ScrollArea::vertical()
                .id_salt(IdSalt::new(("timeline", t.round)))
                .max_height(height)
                .min_scrolled_height(height)
                .auto_shrink(false);
            if let Some(at) = t.cursor.filter(|&at| moved && !(at > t.seen.start && at + 1 < t.seen.end)) {
                area = area.vertical_scroll_offset(at.saturating_sub(2) as f32 * (ROW + GAP));
            }
            area.show_rows(ui, ROW, t.rows.list.len(), |ui, range| {
                t.seen = range.clone();
                for at in range {
                    if self.timeline_row(ui, t, at) {
                        go = self.session_of(t, at);
                    }
                }
            });
        });
        go
    }

    /// Returns whether the row was clicked.
    fn timeline_row(&self, ui: &mut Ui, t: &Timeline, at: usize) -> bool {
        let line = match &t.rows.list[at] {
            Row::Day(date) => date.clone(),
            Row::Pause(minutes) => format!("No events for {minutes} min"),
            Row::Left(left) => {
                format!("You left here at {}", clock(*left))
            }
            Row::Events { record, first, count } => {
                return self.event_row(ui, &t.records[*record], *first, *count, t.cursor == Some(at));
            }
        };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), eframe::egui::Sense::hover());
        let ink = if matches!(t.rows.list[at], Row::Left(_)) { theme::TEXT } else { theme::SECONDARY };
        let from = rect.left_center() + vec2(space::S, 0.0);
        text(ui.painter(), from, &line, theme::ui_font(size::SMALL), ink, rect.width());
        false
    }

    fn event_row(&self, ui: &mut Ui, r: &Record, first: u64, count: usize, on: bool) -> bool {
        let session = self.doc.locate(&r.session).map(|(_, s)| s);
        let name = session.map_or("Closed session", |s| s.name.as_str());
        let what = words(r, first, count);
        let time = clock(r.at);
        let response = row(ui, ROW, on, || format!("{time} {name} {what}"), None);
        let rect = response.rect;
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            let font = theme::ui_font(size::BODY);
            let left = rect.left_center();
            let ink = if session.is_some() { theme::TEXT } else { theme::SECONDARY };
            text(p, left + vec2(space::S, 0.0), &time, font.clone(), theme::SECONDARY, 48.0);
            text(p, left + vec2(64.0, 0.0), name, font.clone(), ink, 180.0);
            let project = r.project.as_deref().filter(|_| rect.width() >= 620.0);
            let room = rect.width() - 260.0 - if project.is_some() { 170.0 } else { 0.0 };
            text(p, left + vec2(256.0, 0.0), &what, font.clone(), theme::TEXT, room);
            if let Some(project) = project {
                text(p, left + vec2(rect.width() - 162.0, 0.0), project, font, theme::SECONDARY, 154.0);
            }
        }
        response.clicked() && session.is_some()
    }

    /// Tells what the store could not do.
    pub(super) fn history_problem(&mut self) {
        if let Some(problem) = self.events.as_ref().and_then(History::take_problem) {
            self.error(problem);
        }
    }
}
