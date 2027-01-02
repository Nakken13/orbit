//! Inspector: what Orbit knows of the selected session, and how it knows it.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    Align2, Color32, Context, Id, Key, LayerId, Modifiers, Order, Rangef, Rect, Sense, Ui, Vec2, pos2, vec2,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use super::App;
use super::chrome::floating;
use super::controls::{Button, icon_button, row, scroll};
use super::keyboard::PanelKeys;
use super::status::{Kind as StatusKind, Status, age_ms, elapsed, next_age};
use super::widgets::{hint, measure, panel, sign, text};
use crate::claude::feed::{Cursor, Event, EventKind};
use crate::claude::server::AgentView;
use crate::claude::state::{AgentState, Confidence};
use crate::geometry::{self as geo, Camera, Detail};
use crate::icons::Icon;
use crate::model::Session;
use crate::platform::process::{load_percent, pid_usage};
use crate::settings::Action;
use crate::theme::{self, bar, border, icon, size, space};

const WIDTH: f32 = 320.0;
/// Between the panel and the bars above and below it.
const GAP: f32 = 10.0;
const ROW: f32 = 24.0;
const LABEL: f32 = 92.0;
/// Least width of the canvas beside the panel: a new terminal can still be read there. In a narrower
/// window the panel lies over the canvas.
const LEAST: f32 = 660.0;
/// More than the camera leaves around a terminal that it shows whole.
const AROUND: f64 = 64.0;
const EVENTS: usize = 5;
const EVERY: Duration = Duration::from_secs(2);

/// Sections of other features, below those of the session: usage first, then changes in Git. Each draws
/// its own title, and nothing at all while it has nothing to show.
const SLOTS: &[fn(&mut App, &mut Ui, &Session)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub open: bool,
}

/// Forgotten when the panel closes.
#[derive(Default)]
pub(super) struct Inspector {
    cursor: Cursor,
    /// Newest first, by terminal.
    events: HashMap<String, VecDeque<Event>>,
    asked: Option<(Run, Instant)>,
    sample: Arc<Mutex<Option<Sample>>>,
    /// The active terminal that was last given room beside the panel.
    beside: Option<String>,
    pub(super) keys: PanelKeys,
}

/// A session and which of its starts.
type Run = (String, u64);

/// Processes of one session, measured on a thread.
#[derive(Clone, Debug)]
struct Sample {
    of: Run,
    at: Instant,
    processes: usize,
    /// Processor time of each process that could be read.
    times: Vec<(u32, u64)>,
    private_bytes: u64,
    /// Percentage of the whole computer since the sample before, if there was one.
    cpu: Option<f32>,
}

impl Sample {
    fn take(of: Run, pids: &[u32]) -> Self {
        let read = |pid: &u32| Some((*pid, pid_usage(*pid).filter(|u| u.private_bytes > 0)?));
        let all: Vec<_> = pids.iter().filter_map(read).collect();
        Self {
            of,
            at: Instant::now(),
            processes: pids.len(),
            times: all.iter().map(|(pid, u)| (*pid, u.cpu_time)).collect(),
            private_bytes: all.iter().map(|(_, u)| u.private_bytes).sum(),
            cpu: None,
        }
    }

    fn since(mut self, before: Option<&Self>) -> Self {
        self.cpu = before
            .filter(|b| b.of == self.of && !self.times.is_empty())
            .map(|b| load_percent(busy(&b.times, &self.times), self.at.duration_since(b.at)));
        self
    }

    /// Says so when some processes could not be read: a sum with holes is not a total.
    fn memory(&self) -> Option<String> {
        let mb = self.private_bytes as f64 / 1_048_576.0;
        let words = if mb < 1.0 { "Under 1 MB".to_owned() } else { format!("{mb:.0} MB") };
        match self.times.len() {
            0 => None,
            read if read < self.processes => (mb >= 1.0).then(|| format!("At least {:.0} MB", mb.floor())),
            _ => Some(words),
        }
    }
}

/// Processor time used between two readings. All the time of a new process is new.
fn busy(before: &[(u32, u64)], now: &[(u32, u64)]) -> u64 {
    let old = |pid| before.iter().find(|(p, _)| *p == pid).map_or(0, |(_, time)| *time);
    now.iter().map(|(pid, time)| time.saturating_sub(old(*pid))).sum()
}

/// The end of a path, which tells folders apart, when the whole does not fit.
fn ending(path: &str, fits: impl Fn(&str) -> bool) -> String {
    let mut shown = path.to_owned();
    let mut rest = path;
    while !fits(&shown) {
        let Some((next, _)) = rest.char_indices().skip(1).find(|(_, c)| matches!(c, '\\' | '/')) else {
            break;
        };
        rest = &rest[next..];
        shown = format!("…{rest}");
    }
    shown
}

/// Who says that the session is in this state.
fn source(s: &Status) -> &'static str {
    match s.kind {
        // Orbit's own conclusions: it waited in vain, or read that hooks are off.
        StatusKind::Starting | StatusKind::Unknown => "Nothing reported",
        _ if s.inferred => "Inferred by Orbit",
        _ if s.since_ms.is_some() => "Reported by Claude Code",
        StatusKind::Shell | StatusKind::Exited => "Reported by Windows",
        _ => "Known to Orbit",
    }
}

/// Whether hooks reach Orbit, or why that is not known.
fn hooks(state: Option<AgentState>) -> Result<&'static str, &'static str> {
    Ok(match state.ok_or("Orbit receives no events from this session")? {
        AgentState::Unknown => "No events",
        AgentState::Starting => "Waiting for the first event",
        AgentState::Disconnected => "Ended with the conversation",
        _ => "Events arrive",
    })
}

fn said(e: &Event) -> String {
    let (words, tool) = match &e.kind {
        EventKind::SessionStarted => ("Conversation started", None),
        EventKind::PromptSubmitted => ("Prompt submitted", None),
        EventKind::ToolStarted(tool) => ("Tool started", Some(tool)),
        EventKind::PermissionRequested(tool) => ("Permission requested", tool.as_ref()),
        EventKind::PermissionResolved(tool) => ("Permission answered", tool.as_ref()),
        EventKind::QuestionAsked => ("Question asked", None),
        EventKind::QuestionResolved => ("Question answered", None),
        EventKind::ResponseFinished => (StatusKind::Finished.label(), None),
        EventKind::Interrupted => ("Interrupted", None),
        EventKind::Failed(why) => (*why, None),
        EventKind::LimitReached => (StatusKind::Limited.label(), None),
        EventKind::SignalLost => ("Hooks turned off", None),
        EventKind::Exited => ("Exited", None),
    };
    let who = if e.subagent { "Subagent: " } else { "" };
    let tool = tool.map(|t| format!(": {t}")).unwrap_or_default();
    let guess = if e.confidence == Confidence::Inferred { " (inferred)" } else { "" };
    format!("{who}{words}{tool}{guess}")
}

/// One line: what is known, or why it is not.
struct Fact {
    label: &'static str,
    value: Result<String, &'static str>,
    /// Copied instead of what is shown.
    whole: Option<String>,
    path: bool,
    sign: Option<(Icon, Color32)>,
    age: Option<u64>,
}

impl Fact {
    fn new(label: &'static str, value: Result<String, &'static str>) -> Self {
        Self { label, value, whole: None, path: false, sign: None, age: None }
    }

    /// Draws the line and returns its text when the user copied it.
    fn show(&self, ui: &mut Ui) -> Option<String> {
        let words = self.value.as_deref().unwrap_or("Not available");
        let name =
            || if self.label.is_empty() { words.to_owned() } else { format!("{}: {words}", self.label) };
        let r = row(ui, ROW, false, name, self.value.as_ref().err().copied());
        let whole = self.whole.as_deref().unwrap_or(words);
        let rect = r.rect;
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            let font = theme::ui_font(size::SMALL);
            let y = rect.center().y;
            let mut left = rect.left() + space::S;
            let mut right = rect.right() - space::S;
            if !self.label.is_empty() {
                text(p, pos2(left, y), self.label, font.clone(), theme::SECONDARY, LABEL - space::S);
                left += LABEL;
            }
            if r.enabled() && (ui.rect_contains_pointer(rect) || r.has_focus()) {
                right -= icon::TEXT;
                sign(p, pos2(right, y), Icon::Copy, theme::SECONDARY);
                right -= space::S;
            } else if let Some(age) = self.age.map(elapsed) {
                let width = measure(p, &age, font.clone());
                right -= width;
                text(p, pos2(right, y), &age, font.clone(), theme::SECONDARY, width + 1.0);
                right -= space::S;
            }
            if let Some((shape, color)) = self.sign {
                sign(p, pos2(left, y), shape, color);
                left += icon::TEXT + space::XS;
            }
            let ink = match (&self.value, self.sign) {
                (Err(_), _) => theme::MUTED,
                (_, Some((_, color))) => color,
                _ => theme::TEXT,
            };
            let room = right - left;
            let cut = self.path.then(|| ending(words, |t| measure(p, t, font.clone()) <= room));
            text(p, pos2(left, y), cut.as_deref().unwrap_or(words), font, ink, room);
        }
        if self.value.is_err() {
            return None;
        }
        let r = r.on_hover_text(format!("{whole}\nClick to copy"));
        r.clicked().then(|| whole.to_owned())
    }
}

/// Free height at the right edge of the window, between the bars.
fn room(ctx: &Context) -> Rangef {
    let shown = |order, name| {
        let id = Id::unique(name);
        ctx.memory(|m| m.areas().is_visible(&LayerId::new(order, id)).then(|| m.area_rect(id)).flatten())
    };
    let window = ctx.content_rect();
    let mut room = window.y_range().shrink(bar::EDGE + bar::HEIGHT + GAP);
    if let Some(find) = shown(Order::Foreground, "find") {
        room.min = room.min.max(find.bottom() + GAP);
    }
    for bar in ["minimap", "load"] {
        if let Some(bar) = shown(Order::Middle, bar) {
            room.max = room.max.min(bar.top() - GAP);
        }
    }
    room
}

impl App {
    pub(super) fn toggle_inspector(&mut self) {
        let open = !self.settings.blocks.inspector.open;
        self.settings.blocks.inspector.open = open;
        let last = std::mem::take(&mut self.inspector);
        if let Some(id) = last.keys.took.filter(|_| !open && last.keys.holds)
            && self.doc.current().session(&id).is_some()
        {
            self.give_keyboard(&id);
        }
        self.save(&self.settings);
    }

    /// Gives the canvas what the panel leaves of the window. When the panel opens over the active
    /// terminal, or a terminal below it becomes the active one, the camera moves once; afterwards the user
    /// may put it anywhere.
    pub(super) fn place_view(&mut self, ctx: &Context, area: Rect) {
        if self.focus_mode.is_some() {
            // The panel is hidden, and remembers which terminal it was beside.
            self.view = geo::Rect::new(0.0, 0.0, area.width().into(), area.height().into());
            return;
        }
        let rest = area.width() - WIDTH - bar::EDGE;
        let docked = self.settings.blocks.inspector.open && rest >= LEAST;
        let width = if docked { rest } else { area.width() };
        self.view = geo::Rect::new(0.0, 0.0, width.into(), area.height().into());
        if !docked {
            self.inspector.beside = None;
            return;
        }
        // A press may be the start of a selection, which must not move under the pointer.
        let busy = ctx.input(|i| i.pointer.any_down()) || self.camera_flying();
        if busy || self.inspector.beside == self.active {
            return;
        }
        self.inspector.beside.clone_from(&self.active);
        let w = self.doc.current();
        let Some(s) = self.active.as_ref().and_then(|id| w.session(id)) else { return };
        let r = w.camera.rect_to_screen(s.rect);
        let in_sight = r.x < f64::from(area.width()) && r.bottom() > 0.0 && r.y < self.view.h;
        if in_sight && r.right() > self.view.w && !self.whole_ends_typing(s) {
            self.reveal(&s.id.clone());
        }
    }

    /// Whether the terminal takes keys now and would be too small for that if all of it were shown.
    fn whole_ends_typing(&self, s: &Session) -> bool {
        let typed_in = Some(Detail::Interactive);
        let zoom = Camera::fitting(s.rect, self.view.expanded(-AROUND), 1.0).zoom;
        let readable = self.settings.blocks.readable.pixels();
        self.live.get(&s.id).is_some_and(|l| l.detail == typed_in)
            && Some(geo::detail(self.card_at(s, zoom), readable, typed_in)) != typed_in
    }

    /// The terminal in use, or the only one that is selected.
    fn inspected(&self) -> Option<&Session> {
        let id = match (&self.active, self.selection.as_slice()) {
            (Some(id), _) | (None, [id]) => id,
            _ => return None,
        };
        self.doc.current().session(id)
    }

    pub(super) fn inspector_panel(&mut self, ctx: &Context) {
        if !self.settings.blocks.inspector.open {
            return;
        }
        // Taken, so that it does not close the find bar as well.
        let escape = || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if self.inspector.keys.holds && self.dialog.is_none() && escape() {
            self.close_inspector();
        }
        let session = self.inspected().cloned();
        let room = room(ctx);
        let offset = vec2(-bar::EDGE, room.min - ctx.content_rect().top());
        let shown = floating("inspector", Align2::RIGHT_TOP, offset).show(ctx, |ui| {
            panel(ui.ctx()).inner_margin(space::S).show(ui, |ui| {
                ui.set_width(WIDTH - 2.0 * (space::S + border::NORMAL));
                self.inspector_title(ui, session.as_ref());
                let Some(s) = &session else {
                    ui.horizontal(|ui| {
                        ui.add_space(space::S);
                        hint(ui, "Select one terminal to see its details");
                    });
                    return;
                };
                let height = room.max - ui.cursor().top() - space::S - border::NORMAL;
                scroll(ui, "inspector", Rangef::new(0.0, height.max(ROW)), |ui| self.details(ui, s));
            });
        });
        self.follow_panel(ctx, &shown.response);
    }

    /// Shows this terminal, or closes the panel when it shows it already.
    pub(super) fn inspect(&mut self, id: &str) {
        let shown = self.inspected().is_some_and(|s| s.id == id);
        if self.active.as_deref() != Some(id) {
            self.active = None;
        }
        self.select_only(id);
        if shown || !self.settings.blocks.inspector.open {
            self.actions.push(Action::Inspector);
        }
        self.ctx.request_repaint();
    }

    /// In the next frame: this one still draws the panel, which would keep the keyboard.
    fn close_inspector(&mut self) {
        self.actions.push(Action::Inspector);
        self.ctx.request_repaint();
    }

    fn inspector_title(&mut self, ui: &mut Ui, s: Option<&Session>) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), icon::HIT), Sense::hover());
        let y = rect.center().y;
        let mut left = rect.left() + space::S;
        if let Some(s) = s {
            let kind = if s.kind.is_claude() { Icon::Claude } else { Icon::Shell };
            sign(ui.painter(), pos2(left, y), kind, theme::SECONDARY);
            left += icon::TEXT + space::S;
        }
        let name = s.map_or("Inspector", |s| s.name.as_str());
        let end = rect.right() - icon::HIT;
        text(
            ui.painter(),
            pos2(left, y),
            name,
            theme::semibold(size::BODY),
            theme::TEXT,
            end - left - space::S,
        );
        let close = Rect::from_center_size(pos2(end + icon::HIT / 2.0, y), Vec2::splat(icon::HIT));
        let mut corner = ui.new_child(eframe::egui::UiBuilder::new().max_rect(close));
        let tip =
            self.settings.shortcut(Action::Inspector).map_or("Close".into(), |k| format!("Close ({k})"));
        if icon_button(&mut corner, Icon::Close, &tip).clicked() {
            self.close_inspector();
        }
    }

    fn details(&mut self, ui: &mut Ui, s: &Session) {
        ui.spacing_mut().item_spacing.y = 0.0;
        self.read_events();
        let sample = self.measure(ui.ctx(), &s.id);
        let now = self.now_ms();
        let status = self.status(s);
        let live = self.live.get(&s.id).filter(|l| l.running());
        let pid = live.and_then(|l| Some(l.term.as_ref()?.pty().pid()));
        let claude = s.kind.is_claude();
        let view = self.hub.as_ref().filter(|_| claude).and_then(|h| h.view(&s.id));

        let mut state = vec![Fact {
            sign: Some((status.kind.icon(), status.color())),
            age: status.age_ms(now),
            ..Fact::new("State", Ok(status.kind.label().into()))
        }];
        if !status.reason.is_empty() {
            state.push(Fact::new("Reason", Ok(status.reason.clone())));
        }
        state.push(Fact::new("Source", Ok(source(&status).into())));
        if let Some(role) = &s.role {
            state.push(Fact::new("Role", Ok(role.clone())));
        }
        let events = if claude { self.event_facts(&s.id, view.as_ref(), now) } else { vec![] };
        let ages = state.iter().chain(&events).filter_map(|f| f.age);
        if let Some(next) = ages.map(|age| next_age(age, now)).min() {
            ui.ctx().request_repaint_after(next);
        }

        self.section(ui, "", &state);
        super::composer::texts(self, ui, s);
        if claude {
            self.section(ui, "Last events", &events);
        }
        self.section(ui, "Folder", &self.folder_facts(s));
        ui.add_space(space::XS);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S;
            ui.add_space(space::S);
            let blocked = s.cwd.is_none().then_some("This session has no folder of its own");
            let button = |label| Button::new(label).at_least(vec2(0.0, icon::HIT)).blocked(blocked);
            if button("Open folder").show(ui).clicked() {
                self.open_folder(&s.id);
            }
            if button("Open in VS Code").show(ui).clicked()
                && let Some(dir) = &s.cwd
            {
                self.open_in_vscode(dir);
            }
        });
        if claude {
            self.section(ui, "Claude Code", &claude_facts(s, view.as_ref(), pid.is_some()));
        }
        self.section(ui, "Process", &process_facts(pid, sample.as_ref()));
        for slot in SLOTS {
            slot(self, ui, s);
        }
    }

    /// Lines under a title. A click on one copies it.
    fn section(&mut self, ui: &mut Ui, title: &str, facts: &[Fact]) {
        if !title.is_empty() {
            let size = vec2(ui.available_width(), ROW + space::XS);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let at = pos2(rect.left() + space::S, rect.bottom() - ROW / 2.0);
            text(ui.painter(), at, title, theme::semibold(size::CAPTION), theme::MUTED, rect.width());
        }
        for fact in facts {
            if let Some(copied) = fact.show(ui) {
                self.set_clipboard(copied);
                self.info("Copied");
            }
        }
    }

    fn event_facts(&self, id: &str, view: Option<&AgentView>, now: u64) -> Vec<Fact> {
        // The feed is short: a busy neighbour may have pushed out the events of a quiet session.
        let last = view.and_then(|v| v.snapshot.detail.last.as_ref());
        let kept: Vec<&Event> = self.inspector.events.get(id).into_iter().flatten().collect();
        let kept = if kept.is_empty() { last.into_iter().collect() } else { kept };
        if kept.is_empty() {
            return vec![Fact::new("", Err("Claude Code has not reported any event"))];
        }
        let fact = |e: &Event| Fact { age: Some(age_ms(e.at_ms, now)), ..Fact::new("", Ok(said(e))) };
        kept.into_iter().map(fact).collect()
    }

    fn folder_facts(&self, s: &Session) -> Vec<Fact> {
        let git = s.cwd.as_ref().and_then(|d| self.git.get(d));
        let none = "No Git repository was found in the folder";
        let tree = git.as_ref().map(|g| g.worktree.display().to_string());
        let linked = git.as_ref().is_some_and(|g| g.is_linked_worktree);
        let shown = tree.clone().map(|t| if linked { t } else { "Main working tree".into() });
        let dir = s.cwd.as_ref().map(|d| d.display().to_string());
        vec![
            Fact {
                path: true,
                ..Fact::new("Started in", dir.ok_or("No folder was chosen for this session"))
            },
            Fact { path: linked, whole: tree, ..Fact::new("Worktree", shown.ok_or(none)) },
            Fact::new("Branch", git.map(|g| g.branch).ok_or(none)),
        ]
    }

    /// Takes the events since the last frame. Tool calls would push out everything else.
    fn read_events(&mut self) {
        let Some(hub) = &self.hub else { return };
        for r in hub.feed.read(&mut self.inspector.cursor, Duration::ZERO).reports {
            if !matches!(r.event.kind, EventKind::ToolStarted(_)) {
                let events = self.inspector.events.entry(r.terminal).or_default();
                events.push_front(r.event);
                events.truncate(EVENTS);
            }
        }
    }

    /// The last measure of a running session. Asks for the next one when it is time.
    fn measure(&mut self, ctx: &Context, id: &str) -> Option<Sample> {
        let live = self.live.get(id).filter(|l| l.running())?;
        let of = (id.to_owned(), live.run);
        let last = self.inspector.asked.as_ref().filter(|(run, _)| *run == of).map(|(_, at)| at.elapsed());
        let asked = last.filter(|a| *a < EVERY);
        if asked.is_none() {
            let pids = live.term.as_ref()?.pty().process_ids();
            let (slot, ctx, of) = (self.inspector.sample.clone(), ctx.clone(), of.clone());
            self.inspector.asked = Some((of.clone(), Instant::now()));
            std::thread::spawn(move || {
                let new = Sample::take(of, &pids);
                let mut slot = slot.lock();
                *slot = Some(new.since(slot.as_ref()));
                drop(slot);
                ctx.request_repaint();
            });
        }
        ctx.request_repaint_after(asked.map_or(EVERY, |a| EVERY.saturating_sub(a)));
        self.inspector.sample.lock().clone().filter(|s| s.of == of)
    }
}

fn claude_facts(s: &Session, view: Option<&AgentView>, running: bool) -> Vec<Fact> {
    let now = view.map(|v| &v.snapshot);
    let told = |label, reported: Option<String>, asked: &Option<String>| match (reported, asked) {
        (Some(name), _) => Fact::new(label, Ok(name)),
        (None, Some(name)) => {
            let words = format!("{name} (asked at launch)");
            Fact { whole: Some(name.clone()), ..Fact::new(label, Ok(words)) }
        }
        (None, None) => Fact::new(label, Err("Claude Code has not reported it")),
    };
    let conversation = now.and_then(|n| n.session.clone()).or_else(|| s.conversation.clone());
    vec![
        Fact::new("Conversation", conversation.ok_or("There is no conversation yet")),
        told("Model", now.and_then(|n| n.detail.model.clone()), &s.model),
        told("Effort", now.and_then(|n| n.detail.effort.clone()), &s.effort),
        Fact::new("Hooks", hooks(now.filter(|_| running).map(|n| n.state)).map(Into::into)),
    ]
}

fn process_facts(pid: Option<u32>, sample: Option<&Sample>) -> Vec<Fact> {
    let soon = "Being measured";
    let none = match (pid, sample) {
        (None, _) => "The session is not running",
        (_, None) => soon,
        _ => "Windows did not let Orbit read it",
    };
    // A load needs a second sample of what could be read.
    let no_load = if sample.is_some_and(|s| !s.times.is_empty()) { soon } else { none };
    // A running session has a process: none means that the list could not be read.
    let count = sample.map(|s| s.processes).filter(|n| *n > 0);
    let load = sample.and_then(|s| Some(format!("{:.1}%", s.cpu?)));
    vec![
        Fact::new("Process ID", pid.map(|p| p.to_string()).ok_or(none)),
        Fact::new("Processes", count.map(|n| n.to_string()).ok_or(none)),
        Fact::new("Memory", sample.and_then(Sample::memory).ok_or(none)),
        Fact::new("Processor", load.ok_or(no_load)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(processes: usize, times: &[(u32, u64)], private_bytes: u64) -> Sample {
        let of = ("a".into(), 1);
        Sample { of, at: Instant::now(), processes, times: times.to_vec(), private_bytes, cpu: None }
    }

    #[test]
    fn processor_time_counts_new_processes_and_never_goes_back() {
        let before = [(1, 100), (2, 900)];
        assert_eq!(busy(&before, &[(1, 130), (2, 900)]), 30);
        assert_eq!(busy(&before, &[(1, 130)]), 30, "a process that ended does not hide the others");
        assert_eq!(busy(&before, &[(1, 100), (3, 40)]), 40, "a process that started since");
        assert_eq!(busy(&before, &[(1, 20)]), 0, "a number that Windows gave to another process");
    }

    #[test]
    fn memory_is_a_total_only_when_every_process_was_read() {
        let mb = 1 << 20;
        assert_eq!(sample(1, &[(1, 0)], 84 * mb).memory().as_deref(), Some("84 MB"));
        assert_eq!(sample(2, &[(1, 0)], 84 * mb).memory().as_deref(), Some("At least 84 MB"));
        assert_eq!(sample(1, &[(1, 0)], 1000).memory().as_deref(), Some("Under 1 MB"));
        assert_eq!(sample(2, &[], 0).memory(), None);
        assert_eq!(sample(2, &[(1, 0)], 1000).memory(), None, "at least nothing is no figure");
    }

    #[test]
    fn missing_figures_say_why() {
        let why = |pid, sample: Option<&Sample>| -> Vec<Option<&str>> {
            process_facts(pid, sample).iter().map(|f| f.value.as_ref().err().copied()).collect()
        };
        let (stopped, soon) = (Some("The session is not running"), Some("Being measured"));
        let refused = Some("Windows did not let Orbit read it");
        assert_eq!(why(None, None), [stopped; 4]);
        assert_eq!(why(Some(1), None), [None, soon, soon, soon]);
        assert_eq!(why(Some(1), Some(&sample(1, &[(1, 5)], 0))), [None, None, None, soon]);
        assert_eq!(why(Some(1), Some(&sample(1, &[], 0))), [None, None, refused, refused]);
        // A running session has one process at least: the list could not be read.
        assert_eq!(why(Some(1), Some(&sample(0, &[], 0))), [None, refused, refused, refused]);
    }

    #[test]
    fn a_load_needs_two_samples_of_the_same_run() {
        let at = Instant::now();
        let sample = |run, seconds, time| Sample {
            of: ("a".into(), run),
            at: at + Duration::from_secs(seconds),
            ..sample(1, &[(1, time)], 1)
        };
        let cores = std::thread::available_parallelism().map_or(1, usize::from) as f32;
        let first = sample(1, 0, 0);
        assert_eq!(first.clone().since(None).cpu, None);
        assert_eq!(sample(2, 2, 0).since(Some(&first)).cpu, None, "started again");
        let load = sample(1, 2, 20_000_000).since(Some(&first)).cpu.unwrap();
        assert!((load - 100.0 / cores).abs() < 0.1, "one core for two seconds: {load}");
    }

    #[test]
    fn a_path_loses_its_beginning_first() {
        let path = r"C:\work\client\storefront";
        let within = |n: usize| ending(path, |t| t.chars().count() <= n);
        assert_eq!(within(40), path);
        assert_eq!(within(20), r"…\client\storefront");
        assert_eq!(within(12), r"…\storefront");
        assert_eq!(within(3), r"…\storefront", "the last name is cut where it is drawn");
    }

    #[test]
    fn a_state_names_its_source() {
        let agent = |kind, inferred| Status { since_ms: Some(1), inferred, ..Status::plain(kind, "") };
        let cases = [
            (agent(StatusKind::Working, false), "Reported by Claude Code"),
            (agent(StatusKind::Working, true), "Inferred by Orbit"),
            (agent(StatusKind::Exited, false), "Reported by Claude Code"),
            // Orbit gave up waiting, or read that hooks are off: Claude Code said nothing.
            (agent(StatusKind::Unknown, false), "Nothing reported"),
            (agent(StatusKind::Starting, false), "Nothing reported"),
            (Status::plain(StatusKind::Unknown, ""), "Nothing reported"),
            (Status::plain(StatusKind::Shell, ""), "Reported by Windows"),
            (Status::plain(StatusKind::Exited, "code 3"), "Reported by Windows"),
            (Status::plain(StatusKind::Failed, ""), "Known to Orbit"),
            (Status::plain(StatusKind::Stopped, ""), "Known to Orbit"),
        ];
        for (status, words) in cases {
            assert_eq!(source(&status), words, "{status:?}");
        }
    }

    #[test]
    fn hooks_are_judged_from_what_arrived() {
        assert_eq!(hooks(Some(AgentState::Working)), Ok("Events arrive"));
        assert_eq!(hooks(Some(AgentState::Starting)), Ok("Waiting for the first event"));
        assert_eq!(hooks(Some(AgentState::Unknown)), Ok("No events"));
        assert_eq!(hooks(Some(AgentState::Disconnected)), Ok("Ended with the conversation"));
        assert!(hooks(None).is_err());
    }

    #[test]
    fn events_say_what_who_and_how_sure() {
        let event = |kind, confidence, subagent| Event {
            kind,
            confidence,
            subagent,
            request: None,
            session: None,
            at: 0,
            at_ms: 0,
        };
        let sure = |kind| said(&event(kind, Confidence::Reported, false));
        assert_eq!(sure(EventKind::PermissionRequested(Some("Bash".into()))), "Permission requested: Bash");
        assert_eq!(sure(EventKind::PermissionRequested(None)), "Permission requested");
        assert_eq!(sure(EventKind::Failed("Sign-in failed")), "Sign-in failed");
        let guess = event(EventKind::QuestionResolved, Confidence::Inferred, true);
        assert_eq!(said(&guess), "Subagent: Question answered (inferred)");
    }
}
