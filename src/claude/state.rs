//! Agent state machine driven by Claude Code lifecycle hooks.
//!
//! The machine only trusts structured events. Silence never means "waiting", terminal text is
//! never inspected, and the few inferences it makes are labelled [`Confidence::Inferred`].

use std::collections::{HashSet, VecDeque};

/// Reason of the state after Claude Code did not accept the chosen model.
pub const MODEL_REFUSED: &str = "Model not available";

use super::activity::{Activity, ActivityKind};
use super::bridge::HookEvent;
use super::feed::{Event, EventKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AgentState {
    Starting,
    Ready,
    Working,
    AwaitingPermission,
    AwaitingUserInput,
    ResponseFinished,
    Idle,
    RateLimited,
    BlockingError,
    Disconnected,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confidence {
    /// Stated by a lifecycle event.
    Reported,
    /// Deduced, for example from the user answering a prompt.
    Inferred,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Permission,
    Question,
}

#[derive(Clone, Debug)]
struct Pending {
    kind: Kind,
    agent: Option<String>,
    /// `None` when only a notification described the request.
    tool: Option<String>,
    /// The time it was made, in ticks of 100 ns, tells it from the others.
    id: u64,
    at: u64,
    since_ms: u64,
    /// The user pressed an answering key; hidden unless Claude reports it is still waiting.
    answered_at: Option<u64>,
}

impl Pending {
    fn asked(&self) -> EventKind {
        match self.kind {
            Kind::Permission => EventKind::PermissionRequested(self.tool.clone()),
            Kind::Question => EventKind::QuestionAsked,
        }
    }

    fn resolved(&self) -> EventKind {
        match self.kind {
            Kind::Permission => EventKind::PermissionResolved(self.tool.clone()),
            Kind::Question => EventKind::QuestionResolved,
        }
    }
}

#[derive(Clone, Debug)]
struct InFlight {
    agent: Option<String>,
    tool: String,
    id: String,
    at: u64,
    since_ms: u64,
}

#[derive(Clone, Debug)]
struct Completed {
    agent: Option<String>,
    tool: String,
    id: Option<String>,
    at: u64,
}

/// Compact copy for the UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub state: AgentState,
    pub confidence: Confidence,
    /// Milliseconds on Orbit's clock when the current state began.
    pub since_ms: u64,
    /// Human-readable reason, free of tool input or prompt text.
    pub reason: String,
    /// Changes whenever a new attention-worthy situation begins.
    pub epoch: u64,
    pub background: bool,
    /// Subagents that started and have not ended.
    pub subagents: usize,
    pub session: Option<String>,
    pub detail: Detail,
}

/// The part that may change with every tool call, so it is drawn with a short delay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detail {
    /// Empty between two calls, while a request is open, and after a long silence.
    pub activity: Option<Activity>,
    /// Last event other than a tool call.
    pub last: Option<Event>,
    /// Of the main conversation, as last reported. Unknown until an event gives them.
    pub model: Option<String>,
    pub effort: Option<String>,
}

/// What an event did to the snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Nothing,
    /// Only [`Snapshot::detail`].
    Detail,
    State,
}

pub struct Tracker {
    /// Newest time given by a sign of the session. `follow_clock` keeps every time below on the same clock.
    clock: u64,
    base: AgentState,
    base_at: u64,
    base_since_ms: u64,
    base_reason: String,
    base_confidence: Confidence,
    background: bool,
    session: Option<String>,
    retired: VecDeque<String>,
    /// The other side of the last fork.
    fork: Option<String>,
    pending: Vec<Pending>,
    in_flight: VecDeque<InFlight>,
    /// Calls of the main conversation older than this are over, even those reported later.
    settled_at: u64,
    /// Completed calls, to discard requests that arrive after their own completion.
    completed: VecDeque<Completed>,
    subagents: HashSet<String>,
    seen: VecDeque<u64>,
    epoch: u64,
    model: Option<String>,
    effort: Option<String>,
    model_at: u64,
    last: Option<Event>,
    last_at: u64,
    /// Events nobody took yet.
    events: Vec<Event>,
    /// Orbit's clock at the last sign of the session, if there was any.
    heard_ms: Option<u64>,
    silent: bool,
}

const HISTORY: usize = 128;
/// The longest time Claude Code gives a command by default, and it reports nothing meanwhile.
const SILENCE_MS: u64 = 600_000;
/// 100 ns ticks per millisecond.
const TICKS_MS: u64 = 10_000;
/// A hook gives up after 0.7 s, so an event is never much older than one that overtook it.
const LATE: u64 = 2_000 * TICKS_MS;

/// Overtaken by the event of time `than`. After `follow_clock` only an event without a time is older than
/// that, and its request is shown rather than hidden.
fn is_late(at: u64, than: u64) -> bool {
    at < than && than - at < LATE
}

fn interactive_tool(tool: &str) -> Option<Kind> {
    match tool {
        "AskUserQuestion" => Some(Kind::Question),
        _ => None,
    }
}

impl Tracker {
    /// `expected` is the conversation id Orbit assigned at launch, when it knows one.
    pub fn new(expected: Option<String>, integrated: bool, now_ms: u64) -> Self {
        Self {
            clock: 0,
            base: if integrated { AgentState::Starting } else { AgentState::Unknown },
            base_at: 0,
            base_since_ms: now_ms,
            base_reason: if integrated {
                String::new()
            } else {
                "This Claude Code version does not report its state".into()
            },
            base_confidence: Confidence::Reported,
            background: false,
            session: expected,
            retired: VecDeque::new(),
            fork: None,
            pending: Vec::new(),
            in_flight: VecDeque::new(),
            settled_at: 0,
            completed: VecDeque::new(),
            subagents: HashSet::new(),
            seen: VecDeque::new(),
            epoch: 0,
            model: None,
            effort: None,
            model_at: 0,
            last: None,
            last_at: 0,
            events: Vec::new(),
            heard_ms: None,
            silent: false,
        }
    }

    pub fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }

    /// Takes the time of a sign of the session, before anything is compared with it. When the clock of
    /// Windows was set back, all that is known moves behind that sign, because it happened before.
    fn follow_clock(&mut self, at: u64) {
        // Late at most, or without a time: the pipe reads that as 0, which no clock shows.
        if self.clock.saturating_sub(at) <= LATE || at <= LATE {
            self.clock = self.clock.max(at);
            return;
        }
        self.clock = at;
        // Leaves room for an event that this one has overtaken.
        let before = at - LATE;
        let marks = [&mut self.base_at, &mut self.settled_at, &mut self.model_at, &mut self.last_at];
        let requests = self.pending.iter_mut().map(|p| &mut p.at);
        let calls = self.in_flight.iter_mut().map(|f| &mut f.at);
        let completed = self.completed.iter_mut().map(|c| &mut c.at);
        for time in marks.into_iter().chain(requests).chain(calls).chain(completed) {
            *time = before.min(*time);
        }
    }

    fn set_base(&mut self, state: AgentState, at: u64, now_ms: u64, reason: impl Into<String>) {
        let reason = reason.into();
        if self.base != state || self.base_reason != reason {
            self.base_since_ms = now_ms;
            if matches!(
                state,
                AgentState::ResponseFinished | AgentState::RateLimited | AgentState::BlockingError
            ) {
                self.epoch += 1;
            }
        }
        self.base = state;
        self.base_reason = reason;
        self.base_confidence = Confidence::Reported;
        self.base_at = self.base_at.max(at);
    }

    pub fn apply(&mut self, e: &HookEvent, now_ms: u64) -> Change {
        if self.is_duplicate(e) {
            return Change::Nothing;
        }
        self.follow_clock(e.at);
        if !self.accept_session(e, now_ms) {
            return Change::Nothing;
        }
        // Nothing that happened before the end of the program matters after it.
        if self.has_exited() && e.at < self.last_at {
            return Change::Nothing;
        }
        let mut before = self.snapshot();
        self.heard(now_ms);
        self.read_model(e);
        self.transition(e, now_ms);
        let after = self.snapshot();
        if after == before {
            return Change::Nothing;
        }
        before.detail.clone_from(&after.detail);
        if after == before { Change::Detail } else { Change::State }
    }

    fn heard(&mut self, now_ms: u64) {
        self.heard_ms = Some(now_ms);
        self.silent = false;
    }

    /// Events of a subagent describe the model of that subagent.
    fn read_model(&mut self, e: &HookEvent) {
        if e.agent.is_some() || e.at < self.model_at || (e.model.is_none() && e.effort.is_none()) {
            return;
        }
        self.model_at = e.at;
        // Not every model has effort levels, and not every event gives the level.
        if e.effort.is_some() || (e.model.is_some() && e.model != self.model) {
            self.effort.clone_from(&e.effort);
        }
        if e.model.is_some() {
            self.model.clone_from(&e.model);
        }
    }

    fn tell(&mut self, event: Event) {
        if event.at >= self.last_at && !matches!(event.kind, EventKind::ToolStarted(_)) {
            self.last_at = event.at;
            self.last = Some(event.clone());
        }
        self.events.push(event);
    }

    /// Tells something about the session as a whole.
    fn tell_session(&mut self, kind: EventKind, confidence: Confidence, at: u64, at_ms: u64) {
        let session = self.session.clone();
        self.tell(Event { kind, confidence, subagent: false, request: None, session, at, at_ms });
    }

    /// Tells something the event itself states.
    fn report(&mut self, kind: EventKind, e: &HookEvent, at_ms: u64) {
        let (confidence, subagent, session) = (Confidence::Reported, e.agent.is_some(), self.session.clone());
        self.tell(Event { kind, confidence, subagent, request: None, session, at: e.at, at_ms });
    }

    fn tell_request(&mut self, p: &Pending, kind: EventKind, confidence: Confidence, at: u64, at_ms: u64) {
        let (subagent, request, session) = (p.agent.is_some(), Some(p.id), self.session.clone());
        self.tell(Event { kind, confidence, subagent, request, session, at, at_ms });
    }

    /// Ends the requests that `over` selects.
    fn settle(&mut self, confidence: Confidence, at: u64, now_ms: u64, over: impl Fn(&Pending) -> bool) {
        let (ended, open): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pending).into_iter().partition(over);
        self.pending = open;
        for p in ended {
            // The key press already told as much.
            if confidence == Confidence::Reported || p.answered_at.is_none() {
                self.tell_request(&p, p.resolved(), confidence, at, now_ms);
            }
        }
    }

    fn is_duplicate(&mut self, e: &HookEvent) -> bool {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        (e.at, &e.event, &e.session, &e.agent, &e.tool, &e.tool_use, &e.notification).hash(&mut h);
        let key = h.finish();
        if self.seen.contains(&key) {
            return true;
        }
        push_bounded(&mut self.seen, key);
        false
    }

    /// Follows conversation switches and rejects events of conversations already left behind.
    fn accept_session(&mut self, e: &HookEvent, now_ms: u64) -> bool {
        if self.session.as_ref() == Some(&e.session) {
            return true;
        }
        let start = e.event == "SessionStart";
        // `/clear` and `/resume` end one conversation, then start another, possibly an earlier one.
        let foreign = matches!(e.source.as_deref(), Some("startup" | "fork"));
        if start && !foreign && self.base == AgentState::Starting && self.base_at > 0 {
            self.retired.retain(|id| *id != e.session);
            self.follow(e, now_ms);
            return true;
        }
        if self.retired.contains(&e.session) || e.event == "SessionEnd" {
            return false;
        }
        if self.fork.as_ref() == Some(&e.session) {
            return self.accept_fork(e);
        }
        match e.source.as_deref().filter(|_| start && self.base_at > 0) {
            // Background sessions keep the settings of the one that started them. A terminal's own
            // conversation starts up once, so a second start-up is one of those.
            Some("startup") => {
                push_bounded(&mut self.retired, e.session.clone());
                return false;
            }
            // `/branch` moves this terminal to the fork, `/fork` leaves it where it was, and both
            // report the same start. The first prompt tells them apart.
            Some("fork") => {
                if let Some(older) = self.fork.replace(e.session.clone()) {
                    push_bounded(&mut self.retired, older);
                }
                return false;
            }
            _ => {}
        }
        // Only a start event, or a later event when the start was missed, may replace a
        // conversation that is known to be running.
        if !start && e.at < self.base_at {
            return false;
        }
        self.follow(e, now_ms);
        true
    }

    /// The other side of a fork takes over only with a sign that it is in use, and never hides a
    /// request. Late events and internal agents of the original must not end a branch. A wrong guess
    /// is corrected the same way, so neither side is ever retired here.
    fn accept_fork(&mut self, e: &HookEvent) -> bool {
        let in_use =
            e.agent.is_none() && matches!(e.event.as_str(), "UserPromptSubmit" | "PermissionRequest");
        if !in_use || e.at < self.base_at || self.pending.iter().any(|p| p.answered_at.is_none()) {
            return false;
        }
        std::mem::swap(&mut self.session, &mut self.fork);
        self.reset_conversation(e.at);
        true
    }

    fn follow(&mut self, e: &HookEvent, now_ms: u64) {
        if self.fork.as_ref() == Some(&e.session) {
            self.fork = None;
        }
        if let Some(old) = self.session.replace(e.session.clone()) {
            push_bounded(&mut self.retired, old);
        }
        self.reset_conversation(e.at);
        if e.event != "SessionStart" {
            self.tell_session(EventKind::SessionStarted, Confidence::Inferred, e.at, now_ms);
        }
    }

    fn reset_turn(&mut self, at: u64) {
        self.pending.clear();
        self.in_flight.clear();
        self.settled_at = self.settled_at.max(at);
    }

    fn reset_conversation(&mut self, at: u64) {
        self.reset_turn(at);
        self.subagents.clear();
        self.model = None;
        self.effort = None;
    }

    /// Ends everything that belongs to the main conversation's turn. A background subagent may still
    /// be waiting for an answer, but one already given must not keep the session looking busy.
    fn end_main_turn(&mut self, at: u64, now: u64) {
        self.settle(Confidence::Reported, at, now, |p| p.at <= at && p.agent.is_none());
        self.pending.retain(|p| p.at > at || p.answered_at.is_none());
        self.in_flight.retain(|f| f.agent.is_some());
        self.settled_at = self.settled_at.max(at);
    }

    fn transition(&mut self, e: &HookEvent, now: u64) {
        use AgentState::*;
        let main = e.agent.is_none();
        let current = e.at >= self.base_at;
        match e.event.as_str() {
            "SessionStart" => {
                // Compaction restarts the session record in the middle of a turn.
                if e.source.as_deref() != Some("compact") && current {
                    self.reset_turn(e.at);
                    self.background = false;
                    self.set_base(Ready, e.at, now, "");
                    self.report(EventKind::SessionStarted, e, now);
                }
            }
            "UserPromptSubmit" if current => {
                self.end_main_turn(e.at, now);
                self.background = false;
                self.set_base(Working, e.at, now, "");
                self.report(EventKind::PromptSubmitted, e, now);
            }
            "PreToolUse" => {
                let tool = e.tool.clone().unwrap_or_default();
                let over = self.is_completed(e) || (main && is_late(e.at, self.settled_at));
                if let Some(id) = &e.tool_use
                    && !over
                {
                    let (agent, tool, id) = (e.agent.clone(), tool.clone(), id.clone());
                    push_bounded(&mut self.in_flight, InFlight { agent, tool, id, at: e.at, since_ms: now });
                }
                if !over && ActivityKind::of(&tool).is_some() {
                    self.report(EventKind::ToolStarted(tool.clone()), e, now);
                }
                if main && current {
                    self.set_base(Working, e.at, now, "");
                }
                if interactive_tool(&tool).is_some() {
                    self.add_pending(e, now);
                }
            }
            "PermissionRequest" => {
                self.add_pending(e, now);
                if main && current && self.base != Working {
                    self.set_base(Working, e.at, now, "");
                }
            }
            "PostToolUse" | "PostToolUseFailure" | "PermissionDenied" => {
                self.complete_tool(e, now);
                if main && current && !matches!(self.base, ResponseFinished | Idle) {
                    self.set_base(Working, e.at, now, "");
                }
            }
            "PostToolBatch" => {
                // Every call of the batch is settled, including ones the user declined.
                self.settle(Confidence::Reported, e.at, now, |p| p.agent == e.agent && p.at <= e.at);
                self.in_flight.retain(|f| f.agent != e.agent || f.at > e.at);
                if main {
                    self.settled_at = self.settled_at.max(e.at);
                }
                if main && current {
                    self.set_base(Working, e.at, now, "");
                }
            }
            "Elicitation" => self.add_pending(e, now),
            "ElicitationResult" => self.resolve_questions(e.at, now),
            // Bounded: the end of a subagent may be lost.
            "SubagentStart" if self.subagents.len() < HISTORY => {
                self.subagents.extend(e.agent.clone());
            }
            "SubagentStop" => {
                // Never the main agent finishing.
                if let Some(id) = &e.agent {
                    self.subagents.remove(id);
                    self.settle(Confidence::Reported, e.at, now, |p| p.agent.as_ref() == Some(id));
                    self.in_flight.retain(|f| f.agent.as_ref() != Some(id));
                }
            }
            "Stop" if current => {
                self.end_main_turn(e.at, now);
                self.background = e.background_agents > 0;
                if self.background {
                    self.set_base(Working, e.at, now, "Background agents are still running");
                } else {
                    let news = self.base != ResponseFinished;
                    self.set_base(ResponseFinished, e.at, now, "Response finished");
                    if news {
                        self.report(EventKind::ResponseFinished, e, now);
                    }
                }
            }
            "StopFailure" if current => {
                self.end_main_turn(e.at, now);
                self.background = false;
                let error = e.error.as_deref().unwrap_or("unknown");
                if error == "rate_limit" {
                    self.set_base(RateLimited, e.at, now, "Usage or rate limit reached");
                    self.report(EventKind::LimitReached, e, now);
                } else {
                    self.set_base(BlockingError, e.at, now, error_text(error));
                    self.report(EventKind::Failed(error_text(error)), e, now);
                }
            }
            "Interrupt" if current => {
                self.end_main_turn(e.at, now);
                self.background = false;
                self.set_base(Ready, e.at, now, "Interrupted");
                self.report(EventKind::Interrupted, e, now);
            }
            "SessionEnd" if current => {
                self.reset_conversation(e.at);
                let switching = matches!(e.reason.as_deref(), Some("clear" | "resume"));
                self.set_base(if switching { Starting } else { Disconnected }, e.at, now, "");
                if !switching {
                    self.tell_exit(e.at, now);
                }
            }
            "Notification" => self.notification(e, now, current),
            _ => {}
        }
    }

    fn notification(&mut self, e: &HookEvent, now: u64, current: bool) {
        use AgentState::*;
        match e.notification.as_deref().unwrap_or_default() {
            "permission_prompt" => {
                // Authoritative: a prompt is on screen right now, whatever Orbit inferred.
                let mut found = false;
                let mut reopened = Vec::new();
                for p in self.pending.iter_mut().filter(|p| p.kind == Kind::Permission) {
                    found = true;
                    if p.answered_at.take().is_some() {
                        self.epoch += 1;
                        reopened.push(p.clone());
                    }
                }
                for p in reopened {
                    self.tell_request(&p, p.asked(), Confidence::Reported, e.at, now);
                }
                // Claude's timer may fire for a dialog that a turn-ending event already closed.
                if !found && current && self.base == Working && !self.has_question() {
                    self.add_pending(e, now);
                }
            }
            "elicitation_dialog"
            | "elicitation_url_dialog"
            | "agent_needs_input"
            | "quota_auto_resume_stale" => {
                if !self.has_question() && current {
                    self.add_pending(e, now);
                }
            }
            "elicitation_complete" | "elicitation_response" => self.resolve_questions(e.at, now),
            // Claude is at its prompt and nobody typed. This is not a request for anything.
            "idle_prompt" if current && matches!(self.base, Working | Starting | Unknown) => {
                self.end_main_turn(e.at, now);
                self.set_base(Idle, e.at, now, "");
            }
            "quota_auto_resume_fired" if current => self.set_base(Working, e.at, now, ""),
            "quota_auto_resume_disabled" if current => {
                let news = self.base != RateLimited;
                self.set_base(RateLimited, e.at, now, "Usage limit: will not resume by itself");
                if news {
                    self.report(EventKind::LimitReached, e, now);
                }
            }
            _ => {}
        }
    }

    fn has_question(&self) -> bool {
        self.pending.iter().any(|p| p.kind == Kind::Question)
    }

    fn resolve_questions(&mut self, at: u64, now: u64) {
        let over = |p: &Pending| p.kind == Kind::Question && p.tool.is_none() && p.at <= at;
        self.settle(Confidence::Reported, at, now, over);
    }

    fn has_exited(&self) -> bool {
        self.last.as_ref().is_some_and(|l| l.kind == EventKind::Exited)
    }

    /// Once, or again after anything but a tool call came later, and only for a session that was heard of.
    fn tell_exit(&mut self, at: u64, now_ms: u64) {
        if self.heard_ms.is_some() && !self.has_exited() {
            self.tell_session(EventKind::Exited, Confidence::Reported, at, now_ms);
        }
    }

    /// The program ended, with or without a `SessionEnd`. The state stays, because it tells whether
    /// there is a conversation to resume.
    pub fn exited(&mut self, at: u64, now_ms: u64) {
        self.follow_clock(at);
        self.reset_turn(at);
        self.subagents.clear();
        self.tell_exit(at, now_ms);
    }

    fn is_completed(&self, e: &HookEvent) -> bool {
        self.completed.iter().any(|c| c.agent == e.agent && c.id.is_some() && c.id == e.tool_use)
    }

    fn add_pending(&mut self, e: &HookEvent, now: u64) {
        let kind = match e.event.as_str() {
            "PermissionRequest" => e.tool.as_deref().and_then(interactive_tool).unwrap_or(Kind::Permission),
            "Notification" if e.notification.as_deref() == Some("permission_prompt") => Kind::Permission,
            _ => Kind::Question,
        };
        // Late request: the main turn it belongs to is already over, or its tool already ran.
        let turn_over = e.at < self.base_at && self.base != AgentState::Working;
        if e.agent.is_none() && (turn_over || is_late(e.at, self.settled_at)) {
            return;
        }
        let ran_later = self
            .completed
            .iter()
            .any(|c| c.agent == e.agent && Some(&c.tool) == e.tool.as_ref() && c.at > e.at);
        if ran_later && self.in_flight_count(&e.agent, e.tool.as_deref()) == 0 {
            return;
        }
        // AskUserQuestion raises both PreToolUse and PermissionRequest for one dialog.
        let same = |p: &&Pending| p.agent == e.agent && p.tool == e.tool && p.kind == kind;
        if kind == Kind::Question && self.pending.iter().any(|p| same(&p)) {
            return;
        }
        let request = Pending {
            kind,
            agent: e.agent.clone(),
            tool: e.tool.clone(),
            id: e.at,
            at: e.at,
            since_ms: now,
            answered_at: None,
        };
        self.tell_request(&request, request.asked(), Confidence::Reported, e.at, now);
        self.pending.push(request);
        self.epoch += 1;
        if self.pending.len() > HISTORY {
            self.pending.remove(0);
        }
    }

    fn in_flight_count(&self, agent: &Option<String>, tool: Option<&str>) -> usize {
        self.in_flight.iter().filter(|f| f.agent == *agent && Some(f.tool.as_str()) == tool).count()
    }

    /// Settles a tool call. Requests carry no call id, so a request is considered resolved once
    /// fewer calls of that tool remain in flight than there are requests for it.
    fn complete_tool(&mut self, e: &HookEvent, now: u64) {
        let Some(tool) = e.tool.clone() else { return };
        if let Some(id) = &e.tool_use {
            self.in_flight.retain(|f| f.id != *id);
        }
        push_bounded(
            &mut self.completed,
            Completed { agent: e.agent.clone(), tool: tool.clone(), id: e.tool_use.clone(), at: e.at },
        );
        let running = self.in_flight_count(&e.agent, Some(&tool));
        loop {
            let matching: Vec<usize> = (0..self.pending.len())
                .filter(|&i| {
                    let p = &self.pending[i];
                    p.agent == e.agent && p.tool.as_ref() == Some(&tool) && p.at <= e.at
                })
                .collect();
            if matching.len() <= running {
                break;
            }
            // Prefer the request the user visibly answered, then the oldest.
            let answered = matching.iter().find(|&&i| self.pending[i].answered_at.is_some());
            let ended = self.pending.remove(*answered.unwrap_or(&matching[0]));
            self.tell_request(&ended, ended.resolved(), Confidence::Reported, e.at, now);
        }
        // A request known only from a notification has no tool to match against.
        let over = |p: &Pending| p.tool.is_none() && p.kind == Kind::Permission && p.at <= e.at;
        self.settle(Confidence::Inferred, e.at, now, over);
    }

    /// The user pressed a key that answers a permission dialog in this terminal.
    ///
    /// Claude emits nothing between approval and tool completion, so a long command would look
    /// blocked for its whole duration. The oldest request is therefore hidden as *inferred*
    /// answered; a later `permission_prompt` notification brings it back.
    pub fn user_answered(&mut self, at: u64, now_ms: u64) -> bool {
        self.follow_clock(at);
        let oldest = self
            .pending
            .iter_mut()
            .find(|p| p.answered_at.is_none() && (p.kind == Kind::Permission || p.tool.is_none()));
        match oldest {
            // Ignore keys already on their way when the dialog appeared.
            Some(p) if at > p.at + 250 * TICKS_MS => {
                p.answered_at = Some(at);
                let p = p.clone();
                self.heard(now_ms);
                self.tell_request(&p, p.resolved(), Confidence::Inferred, at, now_ms);
                true
            }
            _ => false,
        }
    }

    /// Events since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// After a long silence the end of the current call was probably lost, so it is no longer shown.
    pub fn activity_timeout(&mut self, now_ms: u64) {
        self.silent = self.heard_ms.is_some_and(|heard| now_ms > heard + SILENCE_MS);
    }

    /// The last call of the main conversation that is certainly running. After an answer it may have been
    /// refused: the same key can mean yes or no, and Claude reports nothing until the call ends.
    fn activity(&self) -> Option<Activity> {
        let waiting = self.pending.iter().any(|p| p.answered_at.is_none());
        if self.base != AgentState::Working || self.silent || waiting {
            return None;
        }
        let asked = |tool: &String| {
            self.pending.iter().any(|p| p.agent.is_none() && p.tool.as_ref().is_none_or(|t| t == tool))
        };
        self.in_flight.iter().rev().filter(|f| f.agent.is_none() && !asked(&f.tool)).find_map(|f| {
            Some(Activity { kind: ActivityKind::of(&f.tool)?, tool: f.tool.clone(), since_ms: f.since_ms })
        })
    }

    /// Without any event for a while after launch the state is unknown, not "waiting": Claude may
    /// be showing its folder-trust or login screen, which emit no hooks.
    pub fn startup_timeout(&mut self, now_ms: u64) -> bool {
        if self.base == AgentState::Starting && self.base_at == 0 && now_ms > self.base_since_ms + 12_000 {
            self.base = AgentState::Unknown;
            self.base_reason = "No signal from Claude yet: startup screen, or hooks turned off".into();
            return true;
        }
        false
    }

    /// Settings say that no further event will come, so whatever was last reported is worthless.
    /// `at` is 0 for a check made at launch, which any event that did arrive disproves.
    pub fn hooks_off(&mut self, reason: &str, at: u64, now_ms: u64) -> bool {
        self.follow_clock(at);
        if at < self.base_at || (at == 0 && self.base != AgentState::Starting) {
            return false;
        }
        self.reset_conversation(at);
        self.background = false;
        self.set_base(AgentState::Unknown, at, now_ms, reason);
        if self.heard_ms.is_some() {
            self.tell_session(EventKind::SignalLost, Confidence::Inferred, at, now_ms);
        }
        true
    }

    /// The user has seen the finished response.
    pub fn seen(&mut self, now_ms: u64) -> bool {
        if self.base == AgentState::ResponseFinished && self.pending.is_empty() {
            self.base = AgentState::Idle;
            self.base_reason = "Response seen".into();
            self.base_confidence = Confidence::Inferred;
            self.base_since_ms = now_ms;
            return true;
        }
        false
    }

    pub fn snapshot(&self) -> Snapshot {
        let open = || self.pending.iter().filter(|p| p.answered_at.is_none());
        let first = open().find(|p| p.kind == Kind::Permission).or_else(|| open().next());
        let answered = self.pending.iter().any(|p| p.answered_at.is_some());
        let (state, confidence, since_ms, reason) = match first {
            Some(p) => {
                let who = if p.agent.is_some() { "Subagent: " } else { "" };
                match (p.kind, p.tool.as_deref()) {
                    (Kind::Permission, Some("ExitPlanMode")) => (
                        AgentState::AwaitingPermission,
                        Confidence::Reported,
                        p.since_ms,
                        format!("{who}Plan ready for approval"),
                    ),
                    (Kind::Permission, tool) => (
                        AgentState::AwaitingPermission,
                        Confidence::Reported,
                        p.since_ms,
                        tool.map_or("Permission needed".into(), |t| {
                            format!("{who}Permission for {}", tool_label(t))
                        }),
                    ),
                    (Kind::Question, tool) => (
                        AgentState::AwaitingUserInput,
                        Confidence::Reported,
                        p.since_ms,
                        if tool.is_some() {
                            format!("{who}Claude asked a question")
                        } else {
                            "Input requested".into()
                        },
                    ),
                }
            }
            None if answered => {
                (AgentState::Working, Confidence::Inferred, self.base_since_ms, "Permission answered".into())
            }
            None => (self.base, self.base_confidence, self.base_since_ms, self.base_reason.clone()),
        };
        Snapshot {
            state,
            confidence,
            since_ms,
            reason,
            epoch: self.epoch,
            background: self.background,
            subagents: self.subagents.len(),
            session: self.session.clone(),
            detail: Detail {
                activity: self.activity(),
                last: self.last.clone(),
                model: self.model.clone(),
                effort: self.effort.clone(),
            },
        }
    }
}

/// `mcp__server__tool` reads better as `server tool`.
fn tool_label(tool: &str) -> String {
    match tool.strip_prefix("mcp__").and_then(|t| t.split_once("__")) {
        Some((server, name)) => format!("{server} {name}"),
        None => tool.to_owned(),
    }
}

fn error_text(error: &str) -> &'static str {
    match error {
        "authentication_failed" => "Sign-in failed",
        "oauth_org_not_allowed" => "Organization not allowed",
        "account_on_hold" => "Account on hold",
        "billing_error" => "Billing problem",
        "invalid_request" => "Request rejected",
        "model_not_found" => MODEL_REFUSED,
        "server_error" => "Claude service error",
        "max_output_tokens" => "Output limit reached",
        "cloud_credential_error" => "Cloud credentials failed",
        _ => "Turn ended with an error",
    }
}

fn push_bounded<T>(q: &mut VecDeque<T>, v: T) {
    if q.len() >= HISTORY {
        q.pop_front();
    }
    q.push_back(v);
}

#[cfg(test)]
mod tests {
    use super::*;
    use AgentState::*;

    struct Sim {
        t: Tracker,
        at: u64,
        /// How far the clock of Windows was set back. Orbit's own clock never is.
        back: u64,
    }

    impl Sim {
        fn new() -> Self {
            let mut s = Self { t: Tracker::new(Some("s1".into()), true, 0), at: 1_000_000, back: 0 };
            s.ev("SessionStart", |_| {});
            s.ev("UserPromptSubmit", |_| {});
            s
        }
        fn make(&mut self, name: &str, f: impl FnOnce(&mut HookEvent)) -> HookEvent {
            self.at += 1000 * TICKS_MS;
            let mut e =
                HookEvent { event: name.into(), session: "s1".into(), at: self.at, ..Default::default() };
            f(&mut e);
            e
        }
        fn ev(&mut self, name: &str, f: impl FnOnce(&mut HookEvent)) -> AgentState {
            let e = self.make(name, f);
            self.t.apply(&e, self.now());
            self.state()
        }
        fn state(&self) -> AgentState {
            self.t.snapshot().state
        }
        fn tool(&mut self, name: &str, tool: &str, id: &str) -> AgentState {
            self.ev(name, |e| {
                e.tool = Some(tool.into());
                e.tool_use = (name != "PermissionRequest").then(|| id.into());
            })
        }
        fn note(&mut self, kind: &str) -> AgentState {
            self.ev("Notification", |e| e.notification = Some(kind.into()))
        }
        fn answer(&mut self) {
            self.at += 1000 * TICKS_MS;
            self.t.user_answered(self.at, self.now());
        }
    }

    #[test]
    fn permission_is_raised_and_resolved() {
        let mut s = Sim::new();
        assert_eq!(s.tool("PreToolUse", "Bash", "1"), Working);
        assert_eq!(s.tool("PermissionRequest", "Bash", ""), AwaitingPermission);
        assert_eq!(s.t.snapshot().reason, "Permission for Bash");
        assert_eq!(s.tool("PostToolUse", "Bash", "1"), Working);
        assert_eq!(s.ev("Stop", |_| {}), ResponseFinished);
    }

    #[test]
    fn declining_with_feedback_resolves_at_batch_end() {
        let mut s = Sim::new();
        s.tool("PreToolUse", "Bash", "1");
        s.tool("PermissionRequest", "Bash", "");
        assert_eq!(s.ev("PostToolBatch", |_| {}), Working);
    }

    #[test]
    fn escape_at_a_prompt_interrupts() {
        let mut s = Sim::new();
        s.tool("PreToolUse", "Bash", "1");
        s.tool("PermissionRequest", "Bash", "");
        assert_eq!(s.ev("Interrupt", |e| e.reason = Some("permission_denied".into())), Ready);
    }

    #[test]
    fn unrelated_parallel_tool_does_not_resolve_a_request() {
        let mut s = Sim::new();
        s.tool("PreToolUse", "Read", "1");
        s.tool("PreToolUse", "Bash", "2");
        s.tool("PermissionRequest", "Bash", "");
        assert_eq!(s.tool("PostToolUse", "Read", "1"), AwaitingPermission);
        // Same tool, but the call that needed permission is still in flight.
        s.tool("PreToolUse", "Bash", "3");
        assert_eq!(s.tool("PostToolUse", "Bash", "3"), AwaitingPermission);
        assert_eq!(s.tool("PostToolUse", "Bash", "2"), Working);
    }

    #[test]
    fn two_requests_stay_until_both_resolve() {
        let mut s = Sim::new();
        s.tool("PreToolUse", "Edit", "1");
        s.tool("PermissionRequest", "Edit", "");
        s.tool("PreToolUse", "Edit", "2");
        s.tool("PermissionRequest", "Edit", "");
        assert_eq!(s.tool("PostToolUse", "Edit", "1"), AwaitingPermission);
        assert_eq!(s.tool("PostToolUse", "Edit", "2"), Working);
    }

    #[test]
    fn approved_long_command_is_inferred_working_until_contradicted() {
        let mut s = Sim::new();
        s.tool("PreToolUse", "Bash", "1");
        s.tool("PermissionRequest", "Bash", "");
        s.answer();
        let snap = s.t.snapshot();
        assert_eq!((snap.state, snap.confidence), (Working, Confidence::Inferred));
        // Claude says the prompt is still open: the inference was wrong.
        assert_eq!(s.note("permission_prompt"), AwaitingPermission);
        s.answer();
        assert_eq!(s.tool("PostToolUse", "Bash", "1"), Working);
        assert_eq!(s.t.snapshot().confidence, Confidence::Reported);
    }

    #[test]
    fn keys_typed_before_the_dialog_do_not_answer_it() {
        let mut s = Sim::new();
        s.tool("PreToolUse", "Bash", "1");
        s.tool("PermissionRequest", "Bash", "");
        assert!(!s.t.user_answered(s.at + 10 * TICKS_MS, 0));
        assert_eq!(s.state(), AwaitingPermission);
    }

    #[test]
    fn questions_wait_for_the_answer() {
        let mut s = Sim::new();
        assert_eq!(s.tool("PreToolUse", "AskUserQuestion", "1"), AwaitingUserInput);
        let epoch = s.t.snapshot().epoch;
        assert_eq!(s.tool("PermissionRequest", "AskUserQuestion", ""), AwaitingUserInput);
        assert_eq!(s.t.snapshot().epoch, epoch, "one dialog, one alert");
        assert_eq!(s.note("permission_prompt"), AwaitingUserInput);
        // Several questions may share a dialog, so a key press proves nothing here.
        s.answer();
        assert_eq!(s.state(), AwaitingUserInput);
        assert_eq!(s.tool("PostToolUse", "AskUserQuestion", "1"), Working);
    }

    #[test]
    fn elicitation_round_trip() {
        let mut s = Sim::new();
        assert_eq!(s.ev("Elicitation", |_| {}), AwaitingUserInput);
        assert_eq!(s.note("elicitation_dialog"), AwaitingUserInput);
        assert_eq!(s.ev("ElicitationResult", |_| {}), Working);
    }

    #[test]
    fn subagents_never_finish_the_main_agent() {
        let mut s = Sim::new();
        s.ev("SubagentStart", |e| e.agent = Some("a".into()));
        assert_eq!(s.ev("SubagentStop", |e| e.agent = Some("a".into())), Working);
        s.ev("Stop", |_| {});
        // A straggling subagent call does not restart the finished main turn.
        let st = s.ev("PreToolUse", |e| {
            e.agent = Some("b".into());
            e.tool = Some("Read".into());
            e.tool_use = Some("9".into());
        });
        assert_eq!(st, ResponseFinished);
    }

    #[test]
    fn subagent_permission_is_visible_and_scoped() {
        let mut s = Sim::new();
        s.ev("PermissionRequest", |e| {
            e.agent = Some("a".into());
            e.tool = Some("Bash".into());
        });
        assert_eq!(s.state(), AwaitingPermission);
        assert_eq!(s.ev("PostToolBatch", |_| {}), AwaitingPermission);
        assert_eq!(s.ev("SubagentStop", |e| e.agent = Some("a".into())), Working);
    }

    #[test]
    fn stop_with_background_agents_is_still_working() {
        let mut s = Sim::new();
        assert_eq!(s.ev("Stop", |e| e.background_agents = 1), Working);
        assert!(s.t.snapshot().background);
        s.ev("UserPromptSubmit", |_| {});
        assert_eq!(s.ev("Stop", |_| {}), ResponseFinished);
    }

    #[test]
    fn user_stop_hook_that_continues_the_turn() {
        let mut s = Sim::new();
        assert_eq!(s.ev("Stop", |_| {}), ResponseFinished);
        assert_eq!(s.tool("PreToolUse", "Bash", "1"), Working);
    }

    #[test]
    fn duplicates_and_stale_events_are_ignored() {
        let mut s = Sim::new();
        s.tool("PreToolUse", "Bash", "1");
        let request = s.make("PermissionRequest", |e| e.tool = Some("Bash".into()));
        assert_eq!(s.t.apply(&request, 0), Change::State);
        let epoch = s.t.snapshot().epoch;
        assert_eq!(s.t.apply(&request, 0), Change::Nothing, "duplicate");
        assert_eq!(s.t.snapshot().epoch, epoch);
        let old_stop = HookEvent { event: "Stop".into(), session: "s1".into(), at: 5, ..Default::default() };
        assert_eq!(s.t.apply(&old_stop, 0), Change::Nothing);
        assert_eq!(s.state(), AwaitingPermission);
    }

    #[test]
    fn request_arriving_after_its_completion_is_dropped() {
        let mut s = Sim::new();
        s.tool("PreToolUse", "Bash", "1");
        let late = s.make("PermissionRequest", |e| e.tool = Some("Bash".into()));
        s.tool("PostToolUse", "Bash", "1");
        s.t.apply(&late, 0);
        assert_eq!(s.state(), Working);
        let late = s.make("PermissionRequest", |e| e.tool = Some("Edit".into()));
        s.ev("Stop", |_| {});
        s.t.apply(&late, 0);
        assert_eq!(s.state(), ResponseFinished);
    }

    #[test]
    fn errors_and_limits_need_structured_evidence() {
        let mut s = Sim::new();
        assert_eq!(s.tool("PostToolUseFailure", "Bash", "1"), Working, "failed tool is not an error state");
        assert_eq!(s.ev("StopFailure", |e| e.error = Some("rate_limit".into())), RateLimited);
        assert_eq!(s.note("quota_auto_resume_fired"), Working);
        assert_eq!(s.ev("StopFailure", |e| e.error = Some("authentication_failed".into())), BlockingError);
        assert_eq!(s.t.snapshot().reason, "Sign-in failed");
        assert_eq!(s.ev("UserPromptSubmit", |_| {}), Working);
    }

    #[test]
    fn silence_is_never_an_alert() {
        let mut t = Tracker::new(Some("s1".into()), true, 0);
        assert!(!t.startup_timeout(5_000));
        assert!(t.startup_timeout(60_000));
        assert_eq!(t.snapshot().state, Unknown);
        let mut s = Sim::new();
        assert!(!s.t.startup_timeout(u64::MAX));
        assert_eq!(s.state(), Working);
        // Idle after a finished response raises nothing new.
        s.ev("Stop", |_| {});
        let epoch = s.t.snapshot().epoch;
        assert_eq!(s.note("idle_prompt"), ResponseFinished);
        assert_eq!(s.t.snapshot().epoch, epoch);
    }

    #[test]
    fn missing_stop_is_recovered_by_idle_prompt() {
        let mut s = Sim::new();
        assert_eq!(s.note("idle_prompt"), Idle);
    }

    #[test]
    fn conversation_switch_retires_the_old_one() {
        let mut s = Sim::new();
        s.tool("PermissionRequest", "Bash", "");
        s.ev("SessionEnd", |e| e.reason = Some("clear".into()));
        assert_eq!(s.state(), Starting);
        s.ev("SessionStart", |e| {
            e.session = "s2".into();
            e.source = Some("clear".into());
        });
        assert_eq!(s.state(), Ready);
        assert_eq!(s.t.session(), Some("s2"));
        // Late events of the old conversation change nothing.
        assert_eq!(s.tool("PermissionRequest", "Bash", ""), Ready);
        s.ev("SessionEnd", |_| {});
        assert_eq!(s.state(), Ready);
    }

    #[test]
    fn compaction_keeps_the_turn_running() {
        let mut s = Sim::new();
        assert_eq!(s.ev("SessionStart", |e| e.source = Some("compact".into())), Working);
    }

    #[test]
    fn seeing_a_response_settles_it_but_not_a_permission() {
        let mut s = Sim::new();
        s.tool("PermissionRequest", "Bash", "");
        assert!(!s.t.seen(0));
        assert_eq!(s.state(), AwaitingPermission);
        s.ev("Stop", |_| {});
        assert!(s.t.seen(0));
        assert_eq!(s.state(), Idle);
        // Claude Code said nothing of the sort.
        let seen = s.t.snapshot();
        assert_eq!((seen.confidence, seen.reason.as_str()), (Confidence::Inferred, "Response seen"));
        s.ev("UserPromptSubmit", |_| {});
        let next = s.t.snapshot();
        assert_eq!((next.state, next.confidence, next.reason.as_str()), (Working, Confidence::Reported, ""));
        // The same state, this time told by Claude Code.
        assert_eq!(s.note("idle_prompt"), Idle);
        assert_eq!(s.t.snapshot().confidence, Confidence::Reported);
    }

    #[test]
    fn an_answered_subagent_request_ends_with_the_main_turn() {
        let ask = |e: &mut HookEvent| {
            e.agent = Some("a".into());
            e.tool = Some("Bash".into());
        };
        for end in ["Interrupt", "Stop"] {
            let mut s = Sim::new();
            s.ev("PermissionRequest", ask);
            s.answer();
            let expected = if end == "Stop" { ResponseFinished } else { Ready };
            assert_eq!(s.ev(end, |_| {}), expected);
        }
        // Nobody answered: a background subagent may still be waiting.
        let mut s = Sim::new();
        s.ev("PermissionRequest", ask);
        assert_eq!(s.ev("Interrupt", |_| {}), AwaitingPermission);
    }

    fn from(session: &str, source: &str) -> impl FnOnce(&mut HookEvent) {
        let (session, source) = (session.to_owned(), source.to_owned());
        move |e| {
            e.session = session;
            e.source = Some(source).filter(|s| !s.is_empty());
        }
    }

    #[test]
    fn a_branch_is_followed_and_survives_late_events_of_the_original() {
        let mut s = Sim::new();
        s.ev("Stop", |_| {});
        assert_eq!(s.ev("SessionStart", from("branch", "fork")), ResponseFinished);
        s.ev("UserPromptSubmit", from("branch", ""));
        // Internal agents of the original may still finish.
        s.ev("SubagentStop", |e| e.agent = Some("a".into()));
        s.ev("Notification", |e| e.notification = Some("idle_prompt".into()));
        assert_eq!((s.state(), s.t.session()), (Working, Some("branch")));
        let ask = |e: &mut HookEvent| {
            e.session = "branch".into();
            e.tool = Some("Bash".into());
        };
        assert_eq!(s.ev("PermissionRequest", ask), AwaitingPermission);
    }

    #[test]
    fn a_background_fork_gives_way_to_the_original() {
        // With a prompt of its own it looks like a branch, until the original gets one too.
        let mut s = Sim::new();
        s.ev("Stop", |_| {});
        s.ev("SessionStart", from("copy", "fork"));
        s.ev("UserPromptSubmit", from("copy", ""));
        assert_eq!(s.t.session(), Some("copy"));
        assert_eq!(s.ev("UserPromptSubmit", |_| {}), Working);
        assert_eq!(s.t.session(), Some("s1"));
        s.ev("Stop", from("copy", ""));
        assert_eq!((s.state(), s.t.session()), (Working, Some("s1")));

        // It never hides a request.
        let mut s = Sim::new();
        s.tool("PermissionRequest", "Bash", "");
        assert_eq!(s.ev("SessionStart", from("copy", "fork")), AwaitingPermission);
        assert_eq!(s.ev("UserPromptSubmit", from("copy", "")), AwaitingPermission);
        assert_eq!(s.t.session(), Some("s1"));

        // Even when the copy took over, a request of the original is shown.
        let mut s = Sim::new();
        s.ev("SessionStart", from("copy", "fork"));
        s.ev("UserPromptSubmit", from("copy", ""));
        assert_eq!(s.tool("PermissionRequest", "Bash", ""), AwaitingPermission);
        assert_eq!(s.t.session(), Some("s1"));
    }

    #[test]
    fn resuming_a_conversation_already_left_is_followed() {
        let mut s = Sim::new();
        s.ev("SessionEnd", |e| e.reason = Some("clear".into()));
        s.ev("SessionStart", from("s2", "clear"));
        s.ev("SessionEnd", |e| {
            e.session = "s2".into();
            e.reason = Some("resume".into());
        });
        // A background session starting at that moment is not the one being resumed.
        s.ev("SessionStart", from("other", "startup"));
        assert_eq!(s.ev("SessionStart", from("s1", "resume")), Ready);
        assert_eq!(s.ev("UserPromptSubmit", |_| {}), Working);
        s.ev("Stop", from("s2", ""));
        assert_eq!((s.state(), s.t.session()), (Working, Some("s1")));
    }

    #[test]
    fn a_background_session_never_replaces_the_running_conversation() {
        let mut s = Sim::new();
        s.ev("SessionStart", |e| {
            e.session = "other".into();
            e.source = Some("startup".into());
        });
        assert_eq!((s.state(), s.t.session()), (Working, Some("s1")));
        s.ev("Stop", |e| e.session = "other".into());
        assert_eq!((s.state(), s.t.session()), (Working, Some("s1")));
    }

    #[test]
    fn disabled_hooks_are_unknown_with_the_reason() {
        let mut t = Tracker::new(Some("s1".into()), true, 0);
        assert!(t.hooks_off("Hooks are off", 0, 5));
        assert_eq!((t.snapshot().state, t.snapshot().reason.as_str()), (Unknown, "Hooks are off"));
        t.startup_timeout(60_000);
        assert_eq!(t.snapshot().reason, "Hooks are off");

        // An event proves the check at launch wrong, before or after it.
        let mut s = Sim::new();
        assert!(!s.t.hooks_off("Hooks are off", 0, 5));
        assert_eq!(s.state(), Working);

        // Turned off while running: the last state must not stay on screen.
        s.tool("PermissionRequest", "Bash", "");
        let epoch = s.t.snapshot().epoch;
        assert!(s.t.hooks_off("Hooks are off", s.at + 1, 5));
        assert_eq!((s.state(), s.t.snapshot().epoch), (Unknown, epoch), "not an alert");
        assert_eq!(s.ev("UserPromptSubmit", |_| {}), Working, "turned on again");

        let mut old = Tracker::new(None, false, 0);
        assert!(!old.hooks_off("Hooks are off", 0, 5), "the version explains more");
    }

    #[test]
    fn unknown_events_and_notifications_change_nothing() {
        let mut s = Sim::new();
        let before = s.t.snapshot();
        s.ev("EventOfTheFuture", |e| e.tool = Some("Bash".into()));
        s.note("notification_of_the_future");
        assert_eq!(s.t.snapshot(), before);
    }

    #[test]
    fn unsupported_versions_stay_unknown() {
        let t = Tracker::new(None, false, 0);
        assert_eq!(t.snapshot().state, Unknown);
        assert!(!t.snapshot().reason.is_empty());
    }

    use crate::claude::activity::ActivityKind::{self, *};
    use crate::claude::feed::EventKind;
    use Confidence::{Inferred, Reported};

    impl Sim {
        fn now(&self) -> u64 {
            (self.at + self.back) / TICKS_MS
        }
        /// One hour into a turn, so that the clock can be set back.
        fn long_running() -> Self {
            let mut s = Self::new();
            s.at += 3_600_000 * TICKS_MS;
            s
        }
        fn set_clock_back(&mut self) {
            self.set_clock_back_by(600);
        }
        fn set_clock_back_by(&mut self, seconds: u64) {
            self.at -= seconds * 1000 * TICKS_MS;
            self.back += seconds * 1000 * TICKS_MS;
        }
        /// What is shown, and for how many seconds.
        fn activity(&self) -> Option<(ActivityKind, u64)> {
            let a = self.t.snapshot().detail.activity?;
            Some((a.kind, (self.now() - a.since_ms) / 1000))
        }
        fn agent(&mut self, name: &str, agent: &str, tool: &str, id: &str) {
            self.ev(name, call(agent, tool, id));
        }
        fn events(&mut self) -> Vec<(EventKind, Confidence)> {
            self.t.take_events().into_iter().map(|e| (e.kind, e.confidence)).collect()
        }
    }

    /// Empty texts stand for absent fields.
    fn call(agent: &str, tool: &str, id: &str) -> impl FnOnce(&mut HookEvent) {
        let given = |s: &str| Some(s.to_owned()).filter(|s| !s.is_empty());
        let (agent, tool, id) = (given(agent), given(tool), given(id));
        move |e| (e.agent, e.tool, e.tool_use) = (agent, tool, id)
    }

    #[test]
    fn a_running_call_is_the_activity_until_it_ends() {
        for (tool, kind) in [
            ("Read", Reading),
            ("WebFetch", Reading),
            ("Edit", Editing),
            ("Write", Editing),
            ("NotebookEdit", Editing),
            ("Bash", Running),
            ("PowerShell", Running),
            ("Grep", Searching),
            ("Glob", Searching),
            ("WebSearch", Searching),
            ("Agent", Delegating),
            ("Task", Delegating),
            ("Workflow", Delegating),
            ("mcp__github__create_issue", Other),
            ("ToolOfTheFuture", Other),
        ] {
            let mut s = Sim::new();
            assert_eq!(s.activity(), None, "nothing is known before the first call");
            s.tool("PreToolUse", tool, "1");
            assert_eq!(s.activity(), Some((kind, 0)), "{tool}");
            assert_eq!(s.t.snapshot().detail.activity.unwrap().tool, tool);
            s.at += 5000 * TICKS_MS;
            assert_eq!(s.activity(), Some((kind, 5)), "{tool}");
            s.tool("PostToolUse", tool, "1");
            assert_eq!(s.activity(), None, "{tool}");
        }
    }

    #[test]
    fn tools_that_wait_for_the_user_are_not_an_activity() {
        for tool in ["AskUserQuestion", "ExitPlanMode", ""] {
            let mut s = Sim::new();
            s.events();
            s.tool("PreToolUse", tool, "1");
            assert_eq!(s.activity(), None, "{tool:?}");
            assert!(!s.events().iter().any(|e| matches!(e.0, EventKind::ToolStarted(_))), "{tool:?}");
        }
    }

    #[test]
    fn the_last_of_several_calls_is_shown_with_its_own_start() {
        let mut s = Sim::new();
        s.tool("PreToolUse", "Bash", "1");
        s.tool("PreToolUse", "Read", "2");
        assert_eq!(s.activity(), Some((Reading, 0)));
        s.tool("PostToolUse", "Read", "2");
        assert_eq!(s.activity(), Some((Running, 2)));
        s.ev("PostToolBatch", |_| {});
        assert_eq!(s.activity(), None);
    }

    #[test]
    fn a_call_that_asked_for_permission_is_never_called_running() {
        let mut s = Sim::new();
        s.tool("PreToolUse", "Bash", "1");
        s.tool("PermissionRequest", "Bash", "");
        assert_eq!(s.activity(), None);
        s.answer();
        assert_eq!((s.state(), s.activity()), (Working, None), "the key may have refused it");
        s.tool("PreToolUse", "Read", "2");
        assert_eq!(s.activity(), Some((Reading, 0)), "another call is certain");
        s.tool("PostToolUse", "Read", "2");
        assert_eq!(s.activity(), None);
        s.tool("PostToolUse", "Bash", "1");
        s.tool("PreToolUse", "Bash", "3");
        assert_eq!(s.activity(), Some((Running, 0)));

        // A request known only from a notification may be about any call.
        let mut s = Sim::new();
        s.tool("PreToolUse", "Bash", "1");
        s.note("permission_prompt");
        s.answer();
        assert_eq!((s.state(), s.activity()), (Working, None));
    }

    #[test]
    fn a_deduced_end_of_a_request_is_inferred() {
        let mut s = Sim::new();
        s.tool("PreToolUse", "Bash", "1");
        s.note("permission_prompt");
        s.tool("PreToolUse", "Read", "2");
        s.events();
        s.tool("PostToolUse", "Read", "2");
        assert_eq!(s.events(), [(EventKind::PermissionResolved(None), Inferred)]);

        let mut s = Sim::new();
        s.agent("PermissionRequest", "a", "Bash", "");
        s.answer();
        s.events();
        s.ev("Interrupt", |_| {});
        assert_eq!(
            s.events(),
            [(EventKind::Interrupted, Reported)],
            "told at the key press, never confirmed"
        );
    }

    #[test]
    fn losing_sight_of_a_session_is_told() {
        let mut s = Sim::new();
        s.tool("PermissionRequest", "Bash", "");
        s.events();
        assert!(s.t.hooks_off("Hooks are off", s.at + 1, s.now()));
        assert_eq!(s.events(), [(EventKind::SignalLost, Inferred)]);

        let mut s = Sim::new();
        s.tool("PermissionRequest", "Bash", "");
        s.events();
        s.ev("UserPromptSubmit", from("s2", ""));
        let expected = [(EventKind::SessionStarted, Inferred), (EventKind::PromptSubmitted, Reported)];
        assert_eq!(s.events(), expected, "the start was missed");

        let mut t = Tracker::new(Some("s1".into()), true, 0);
        assert!(t.hooks_off("Hooks are off", 0, 5));
        t.exited(9, 9);
        assert_eq!(t.take_events(), [], "a session never heard of has no story");

        let mut t = Tracker::new(Some("s1".into()), true, 0);
        let mut call = HookEvent { event: "PreToolUse".into(), session: "s1".into(), ..Default::default() };
        (call.at, call.tool) = (8, Some("Read".into()));
        t.apply(&call, 8);
        t.exited(9, 9);
        let told: Vec<_> = t.take_events().into_iter().map(|e| e.kind).collect();
        assert_eq!(told, [EventKind::ToolStarted("Read".into()), EventKind::Exited], "its start was lost");
    }

    #[test]
    fn a_request_that_arrives_after_its_end_is_not_opened() {
        let mut s = Sim::new();
        s.tool("PreToolUse", "Edit", "1");
        let late = s.make("PermissionRequest", |e| e.tool = Some("Edit".into()));
        s.ev("PostToolBatch", |_| {});
        s.events();
        s.t.apply(&late, s.now());
        assert_eq!((s.state(), s.events()), (Working, vec![]));

        let mut s = Sim::new();
        let late = s.make("PermissionRequest", call("a", "Bash", ""));
        s.t.exited(s.at + 1, s.now());
        s.events();
        s.t.apply(&late, s.now());
        assert_eq!((s.state(), s.events()), (Working, vec![]), "the program is gone");
    }

    #[test]
    fn a_change_of_detail_is_not_a_change_of_state() {
        let mut s = Sim::new();
        let mut apply = |name: &str| {
            let e = s.make(name, |e| {
                e.tool = Some("Bash".into());
                e.tool_use = (name != "PermissionRequest").then(|| "1".into());
            });
            s.t.apply(&e, e.at / TICKS_MS)
        };
        assert_eq!(apply("PreToolUse"), Change::Detail);
        assert_eq!(apply("PermissionRequest"), Change::State);
        assert_eq!(apply("PostToolUse"), Change::State);
        assert_eq!(apply("EventOfTheFuture"), Change::Nothing);
    }

    #[test]
    fn subagents_are_counted_and_never_described_as_the_session() {
        let mut s = Sim::new();
        s.tool("PreToolUse", "Agent", "1");
        s.ev("SubagentStart", |e| e.agent = Some("a".into()));
        s.agent("PreToolUse", "a", "Edit", "2");
        assert_eq!(s.activity(), Some((Delegating, 2)));
        assert_eq!(s.t.snapshot().subagents, 1);
        s.ev("SubagentStop", |e| e.agent = Some("a".into()));
        s.tool("PostToolUse", "Agent", "1");
        assert_eq!((s.activity(), s.t.snapshot().subagents), (None, 0));
        s.agent("PreToolUse", "b", "Bash", "3");
        assert_eq!(s.activity(), None);
    }

    #[test]
    fn no_activity_outlives_its_turn() {
        for end in ["Stop", "StopFailure", "Interrupt", "SessionEnd", "SessionStart", "idle_prompt"] {
            let mut s = Sim::new();
            let late = s.make("PreToolUse", call("", "Read", "2"));
            s.tool("PreToolUse", "Bash", "1");
            assert_eq!(s.activity(), Some((Running, 0)));
            if end == "idle_prompt" {
                s.note(end)
            } else {
                s.ev(end, |_| {})
            };
            assert_eq!(s.activity(), None, "{end}");
            s.t.apply(&late, s.now());
            assert_eq!(s.activity(), None, "{end}, then a late call");
            s.ev("UserPromptSubmit", |_| {});
            assert_eq!(s.activity(), None, "{end}, then a new turn");
        }
    }

    #[test]
    fn a_late_call_is_not_what_background_agents_do() {
        let mut s = Sim::new();
        let late = s.make("PreToolUse", call("", "Bash", "1"));
        assert_eq!(s.ev("Stop", |e| e.background_agents = 1), Working);
        s.t.apply(&late, s.now());
        assert_eq!((s.state(), s.activity()), (Working, None));
    }

    #[test]
    fn the_late_end_of_a_batch_keeps_the_next_call() {
        let mut s = Sim::new();
        s.tool("PreToolUse", "Read", "1");
        let late = s.make("PostToolBatch", |_| {});
        s.tool("PreToolUse", "Bash", "2");
        s.t.apply(&late, s.now());
        assert_eq!(s.activity(), Some((Running, 0)));
    }

    #[test]
    fn a_long_silence_empties_the_activity() {
        let mut s = Sim::new();
        s.tool("PreToolUse", "Bash", "1");
        s.at += 599_000 * TICKS_MS;
        s.t.activity_timeout(s.now());
        assert_eq!(s.activity(), Some((Running, 599)));
        s.at += 2000 * TICKS_MS;
        s.t.activity_timeout(s.now());
        assert_eq!((s.state(), s.activity()), (Working, None), "silence says nothing about the state");
        // The session gives another sign: the call is still open, and began when it began.
        s.ev("SubagentStart", |e| e.agent = Some("a".into()));
        assert_eq!(s.activity(), Some((Running, 602)));
    }

    #[test]
    fn model_and_effort_are_those_of_the_main_conversation() {
        let with = |model: &str, effort: &str| {
            let (model, effort) = (model.to_owned(), effort.to_owned());
            move |e: &mut HookEvent| {
                e.model = Some(model);
                e.effort = Some(effort);
            }
        };
        let shown = |s: &Sim| {
            let snap = s.t.snapshot().detail;
            (snap.model.unwrap_or_default(), snap.effort.unwrap_or_default())
        };
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        let mut s = Sim::new();
        assert_eq!(shown(&s), pair("", ""));
        let late = s.make("PreToolUse", with("older", "low"));
        s.ev("PreToolUse", with("opus", "high"));
        assert_eq!(shown(&s), pair("opus", "high"));
        s.t.apply(&late, s.now());
        assert_eq!(shown(&s), pair("opus", "high"), "a late event is not news");
        s.ev("PreToolUse", |e| {
            with("haiku", "low")(e);
            e.agent = Some("a".into());
        });
        assert_eq!(shown(&s), pair("opus", "high"), "a subagent has its own");
        // Some models have no effort level: an event with only a model says so.
        s.ev("Stop", |e| e.model = Some("haiku".into()));
        assert_eq!(shown(&s), pair("haiku", ""));
        s.ev("UserPromptSubmit", |_| {});
        assert_eq!(shown(&s), pair("haiku", ""), "an event without either changes nothing");
        s.ev("SessionStart", from("s2", "clear"));
        assert_eq!(shown(&s), pair("", ""), "unknown in another conversation");
    }

    #[test]
    fn a_turn_is_told_in_order() {
        let bash = || Some("Bash".to_owned());
        let mut s = Sim::new();
        assert_eq!(
            s.events(),
            [(EventKind::SessionStarted, Reported), (EventKind::PromptSubmitted, Reported)]
        );
        s.tool("PreToolUse", "Bash", "1");
        s.tool("PermissionRequest", "Bash", "");
        s.answer();
        s.tool("PostToolUse", "Bash", "1");
        s.tool("PreToolUse", "AskUserQuestion", "2");
        s.tool("PermissionRequest", "AskUserQuestion", "");
        s.tool("PostToolUse", "AskUserQuestion", "2");
        s.ev("PostToolBatch", |_| {});
        s.ev("Stop", |_| {});
        s.ev("Stop", |_| {});
        s.ev("SessionEnd", |_| {});
        assert_eq!(
            s.events(),
            [
                (EventKind::ToolStarted("Bash".into()), Reported),
                (EventKind::PermissionRequested(bash()), Reported),
                (EventKind::PermissionResolved(bash()), Inferred),
                (EventKind::PermissionResolved(bash()), Reported),
                (EventKind::QuestionAsked, Reported),
                (EventKind::QuestionResolved, Reported),
                (EventKind::ResponseFinished, Reported),
                (EventKind::Exited, Reported),
            ]
        );
        assert_eq!(s.events(), [], "taken once");
    }

    #[test]
    fn a_clock_set_back_hides_no_request() {
        let asked = (EventKind::PermissionRequested(Some("Bash".into())), Confidence::Reported);
        for (end, agent) in [("UserPromptSubmit", ""), ("PostToolBatch", ""), ("SessionEnd", "a")] {
            let mut s = Sim::new();
            s.at += 3_600_000 * TICKS_MS;
            s.ev(end, |_| {});
            s.events();
            let now = s.now();
            s.at -= 600_000 * TICKS_MS;
            let request = s.make("PermissionRequest", call(agent, "Bash", ""));
            s.t.apply(&request, now + 1000);
            assert_eq!(s.events(), std::slice::from_ref(&asked), "after {end}");
        }
    }

    #[test]
    fn a_turn_after_the_clock_was_set_back_is_followed() {
        for end in ["Stop", "Interrupt", "StopFailure", "SessionStart"] {
            let mut s = Sim::long_running();
            s.ev(end, |_| {});
            s.set_clock_back();
            assert_eq!(s.ev("UserPromptSubmit", |_| {}), Working, "after {end}");
            s.tool("PreToolUse", "Bash", "1");
            assert_eq!(s.tool("PermissionRequest", "Bash", ""), AwaitingPermission, "after {end}");
            assert_eq!(s.tool("PostToolUse", "Bash", "1"), Working, "after {end}");
            let late = s.make("PermissionRequest", |e| e.tool = Some("Edit".into()));
            assert_eq!(s.ev("Stop", |_| {}), ResponseFinished, "after {end}");
            s.t.apply(&late, s.now());
            assert_eq!(s.state(), ResponseFinished, "late on the new clock, after {end}");
        }
    }

    #[test]
    fn a_request_after_the_exit_and_a_clock_set_back_is_ended_by_the_real_exit() {
        let mut s = Sim::long_running();
        s.ev("SessionEnd", |_| {});
        s.set_clock_back();
        s.events();
        s.agent("PermissionRequest", "a", "Bash", "");
        s.t.exited(s.at + 1, s.now());
        s.t.exited(s.at + 2, s.now());
        let asked = EventKind::PermissionRequested(Some("Bash".into()));
        assert_eq!(s.events(), [(asked, Reported), (EventKind::Exited, Reported)]);

        let mut s = Sim::long_running();
        s.ev("Stop", |_| {});
        s.set_clock_back();
        s.events();
        s.t.exited(s.at, s.now());
        s.t.exited(s.at + 1, s.now());
        assert_eq!(s.events(), [(EventKind::Exited, Reported)], "told once");
    }

    #[test]
    fn a_request_open_when_the_clock_is_set_back_still_ends() {
        let resolved = (EventKind::PermissionResolved(Some("Bash".into())), Reported);
        for end in ["PostToolUse", "PostToolBatch", "Stop", "Interrupt", "UserPromptSubmit"] {
            let mut s = Sim::long_running();
            s.tool("PreToolUse", "Bash", "1");
            s.tool("PermissionRequest", "Bash", "");
            s.set_clock_back();
            s.events();
            assert_ne!(s.tool(end, "Bash", "1"), AwaitingPermission, "{end}");
            assert_eq!(s.events().first(), Some(&resolved), "{end}");
        }
        let mut s = Sim::long_running();
        s.tool("PermissionRequest", "Bash", "");
        s.set_clock_back();
        s.answer();
        assert_eq!(s.state(), Working, "answered with the keyboard");

        let mut s = Sim::long_running();
        s.ev("Elicitation", |_| {});
        s.set_clock_back();
        assert_eq!(s.ev("ElicitationResult", |_| {}), Working);

        let mut s = Sim::long_running();
        s.note("permission_prompt");
        s.set_clock_back();
        assert_eq!(s.tool("PostToolUse", "Bash", "1"), Working, "known only from a notification");

        let mut s = Sim::long_running();
        s.agent("PermissionRequest", "a", "Bash", "");
        s.answer();
        s.set_clock_back();
        assert_eq!(s.ev("Stop", |_| {}), ResponseFinished, "an answered request of a subagent");
    }

    #[test]
    fn nothing_is_measured_against_the_old_clock_once_it_was_set_back() {
        // Five seconds back, so the clock soon comes near the times of before.
        let mut s = Sim::long_running();
        s.ev("PostToolBatch", |_| {});
        s.set_clock_back_by(5);
        s.tool("PreToolUse", "Read", "1");
        s.tool("PostToolUse", "Read", "1");
        s.tool("PreToolUse", "Bash", "2");
        assert_eq!(
            s.tool("PermissionRequest", "Bash", ""),
            AwaitingPermission,
            "a request of the same batch"
        );

        let mut s = Sim::long_running();
        s.tool("PermissionRequest", "Bash", "");
        s.set_clock_back_by(5);
        s.agent("PreToolUse", "a", "Read", "1");
        s.at += 2_000 * TICKS_MS;
        assert_eq!(s.tool("PostToolUse", "Bash", "2"), Working, "the end of a request");

        let mut s = Sim::long_running();
        s.tool("PostToolUse", "Bash", "1");
        s.set_clock_back_by(5);
        s.agent("PreToolUse", "a", "Read", "2");
        s.at += 2_000 * TICKS_MS;
        assert_eq!(s.tool("PermissionRequest", "Bash", ""), AwaitingPermission, "a tool that ran before");
    }

    #[test]
    fn a_request_overtaken_by_the_first_event_of_the_new_clock_is_shown() {
        let mut s = Sim::long_running();
        s.ev("PostToolBatch", |_| {});
        s.set_clock_back();
        let overtaken = s.make("PermissionRequest", |e| e.tool = Some("Bash".into()));
        s.tool("PreToolUse", "Read", "1");
        s.t.apply(&overtaken, s.now());
        assert_eq!(s.state(), AwaitingPermission);
    }

    #[test]
    fn a_request_overtaken_by_the_end_of_its_batch_stays_closed_on_the_new_clock() {
        let mut s = Sim::long_running();
        s.ev("PostToolBatch", |_| {});
        s.set_clock_back();
        s.tool("PreToolUse", "Edit", "1");
        let late = s.make("PermissionRequest", |e| e.tool = Some("Edit".into()));
        s.ev("PostToolBatch", |_| {});
        s.t.apply(&late, s.now());
        assert_eq!(s.state(), Working);
    }

    #[test]
    fn requests_keep_their_identity_when_the_clock_is_set_back() {
        let mut s = Sim::long_running();
        s.t.take_events();
        s.agent("PermissionRequest", "a", "Bash", "");
        s.agent("PermissionRequest", "b", "Bash", "");
        s.set_clock_back();
        s.agent("PostToolUse", "a", "Bash", "1");
        s.agent("PostToolUse", "b", "Bash", "2");
        let told: Vec<_> = s.t.take_events().into_iter().map(|e| e.request.unwrap()).collect();
        assert_eq!((told[0], told[1]), (told[2], told[3]));
        assert_ne!(told[0], told[1]);
    }

    #[test]
    fn a_time_of_the_far_future_blocks_nothing() {
        let mut s = Sim::long_running();
        s.ev("PermissionRequest", |e| (e.tool, e.at) = (Some("Bash".into()), u64::MAX));
        s.answer();
        assert_eq!(s.state(), Working);
        assert_eq!(s.ev("Stop", |_| {}), ResponseFinished);
    }

    #[test]
    fn a_tool_used_before_the_clock_was_set_back_can_ask_again() {
        let mut s = Sim::long_running();
        s.tool("PreToolUse", "Bash", "1");
        s.tool("PostToolUse", "Bash", "1");
        s.set_clock_back();
        assert_eq!(s.tool("PermissionRequest", "Bash", ""), AwaitingPermission);
    }

    #[test]
    fn details_follow_a_clock_set_back() {
        let mut s = Sim::long_running();
        s.ev("PreToolUse", |e| {
            (e.tool, e.tool_use) = (Some("Read".into()), Some("1".into()));
            (e.model, e.effort) = (Some("old".into()), Some("high".into()));
        });
        s.set_clock_back();
        s.ev("PostToolBatch", |_| {});
        assert_eq!(s.activity(), None, "the batch is over");
        s.ev("Stop", |e| e.model = Some("new".into()));
        let detail = s.t.snapshot().detail;
        assert_eq!(detail.model.as_deref(), Some("new"));
        assert_eq!(detail.last.map(|l| l.kind), Some(EventKind::ResponseFinished));
    }

    #[test]
    fn another_conversation_is_followed_after_a_clock_set_back() {
        // Told by its start, then by a prompt when the start was lost, then by the prompt of a branch.
        let mut s = Sim::long_running();
        s.ev("Stop", |_| {});
        s.set_clock_back();
        assert_eq!(s.ev("SessionEnd", |e| e.reason = Some("clear".into())), Starting);
        assert_eq!(s.ev("SessionStart", from("s2", "clear")), Ready);
        assert_eq!(s.t.session(), Some("s2"));

        let mut s = Sim::long_running();
        s.ev("Stop", |_| {});
        s.set_clock_back();
        assert_eq!(s.ev("UserPromptSubmit", from("s2", "")), Working);
        assert_eq!(s.t.session(), Some("s2"));

        let mut s = Sim::long_running();
        s.ev("Stop", |_| {});
        s.ev("SessionStart", from("branch", "fork"));
        s.set_clock_back();
        assert_eq!(s.ev("UserPromptSubmit", from("branch", "")), Working);
        assert_eq!(s.t.session(), Some("branch"));
    }

    #[test]
    fn hooks_turned_off_after_a_clock_set_back_are_told() {
        let mut s = Sim::long_running();
        s.ev("Stop", |_| {});
        s.set_clock_back();
        assert!(!s.t.hooks_off("Hooks are off", 0, s.now()), "a check made at launch says nothing now");
        assert!(s.t.hooks_off("Hooks are off", s.at, s.now()));
        assert_eq!(s.state(), Unknown);

        // Between two conversations the state is Starting again, but the launch is long over.
        let mut s = Sim::long_running();
        s.ev("SessionEnd", |e| e.reason = Some("clear".into()));
        assert!(!s.t.hooks_off("Hooks are off", 0, s.now()));
    }

    #[test]
    fn an_event_without_a_time_is_not_a_clock_set_back() {
        // The pipe reads a missing time as 0.
        let mut s = Sim::long_running();
        s.tool("PermissionRequest", "Bash", "");
        s.events();
        for name in ["Stop", "Interrupt", "SessionEnd", "UserPromptSubmit", "PostToolBatch"] {
            assert_eq!(s.ev(name, |e| e.at = 0), AwaitingPermission, "{name}");
        }
        assert_eq!(s.events(), []);

        let mut s = Sim::long_running();
        s.ev("PostToolBatch", |_| {});
        let ask = |e: &mut HookEvent| (e.tool, e.at) = (Some("Bash".into()), 0);
        assert_eq!(s.ev("PermissionRequest", ask), AwaitingPermission, "shown rather than hidden");
    }

    #[test]
    fn events_about_one_request_can_be_told_from_the_others() {
        let mut s = Sim::new();
        for agent in ["a", "b"] {
            s.agent("PreToolUse", agent, "Bash", agent);
            s.agent("PermissionRequest", agent, "Bash", "");
        }
        s.answer();
        s.note("permission_prompt");
        s.agent("PostToolUse", "b", "Bash", "b");
        s.agent("PostToolUse", "a", "Bash", "a");
        let mut told = s.t.take_events();
        assert!(told.iter().all(|e| e.request.is_none() == !format!("{:?}", e.kind).starts_with("Perm")));
        told.retain(|e| e.request.is_some());
        let told: Vec<_> =
            told.iter().map(|e| (matches!(e.kind, EventKind::PermissionRequested(_)), e.request)).collect();
        let (a, b) = (told[0].1, told[1].1);
        assert_ne!(a, b);
        assert_eq!(told, [(true, a), (true, b), (false, a), (true, a), (false, b), (false, a)]);
    }

    #[test]
    fn every_end_of_a_request_is_told() {
        let resolved = (EventKind::PermissionResolved(Some("Bash".into())), Reported);
        for (end, then) in [
            ("PostToolUse", None),
            ("PostToolUseFailure", None),
            ("PermissionDenied", None),
            ("PostToolBatch", None),
            ("Interrupt", Some(EventKind::Interrupted)),
            ("Stop", Some(EventKind::ResponseFinished)),
            ("UserPromptSubmit", Some(EventKind::PromptSubmitted)),
        ] {
            let mut s = Sim::new();
            s.tool("PreToolUse", "Bash", "1");
            s.tool("PermissionRequest", "Bash", "");
            s.events();
            s.tool(end, "Bash", "1");
            let expected: Vec<_> =
                [resolved.clone()].into_iter().chain(then.map(|k| (k, Reported))).collect();
            assert_eq!(s.events(), expected, "{end}");
        }
        let mut s = Sim::new();
        s.agent("PermissionRequest", "a", "Bash", "");
        s.events();
        s.ev("SubagentStop", |e| e.agent = Some("a".into()));
        let told = s.t.take_events();
        assert_eq!((told.len(), &told[0].kind, told[0].subagent), (1, &resolved.0, true));
        s.ev("Elicitation", |_| {});
        s.ev("ElicitationResult", |_| {});
        assert_eq!(
            s.events(),
            [(EventKind::QuestionAsked, Reported), (EventKind::QuestionResolved, Reported)]
        );
    }

    #[test]
    fn errors_limits_and_reopened_requests_are_told() {
        let mut s = Sim::new();
        s.events();
        s.ev("StopFailure", |e| e.error = Some("rate_limit".into()));
        s.note("quota_auto_resume_disabled");
        assert_eq!(s.events(), [(EventKind::LimitReached, Reported)], "one limit");
        s.ev("StopFailure", |e| e.error = Some("text that is not a known code".into()));
        assert_eq!(s.events(), [(EventKind::Failed("Turn ended with an error"), Reported)]);

        let mut s = Sim::new();
        s.note("permission_prompt");
        s.events();
        s.answer();
        s.note("permission_prompt");
        assert_eq!(
            s.events(),
            [
                (EventKind::PermissionResolved(None), Inferred),
                (EventKind::PermissionRequested(None), Reported)
            ]
        );
    }

    #[test]
    fn what_did_not_happen_is_not_told() {
        let mut s = Sim::new();
        s.tool("PreToolUse", "Bash", "1");
        let late = s.make("PermissionRequest", |e| e.tool = Some("Bash".into()));
        let post = s.make("PostToolUse", call("", "Bash", "1"));
        s.t.apply(&post, s.now());
        s.events();
        s.t.apply(&post, s.now());
        s.t.apply(&late, s.now());
        s.ev("Stop", |e| e.background_agents = 1);
        s.ev("SessionStart", |e| e.source = Some("compact".into()));
        s.ev("SessionStart", from("other", "startup"));
        s.ev("Stop", from("other", ""));
        s.ev("EventOfTheFuture", |_| {});
        s.ev("SessionEnd", |e| e.reason = Some("clear".into()));
        assert_eq!(s.events(), [], "duplicate, late, unfinished, foreign or unknown");
        s.ev("SessionStart", from("s2", "clear"));
        assert_eq!(s.events(), [(EventKind::SessionStarted, Reported)]);
    }

    #[test]
    fn events_carry_their_conversation_and_both_clocks() {
        let mut s = Sim::new();
        s.t.take_events();
        s.agent("PreToolUse", "a", "Read", "1");
        let told = s.t.take_events();
        let e = &told[0];
        assert_eq!((e.session.as_deref(), e.at, e.at_ms, e.subagent), (Some("s1"), s.at, s.now(), true));
    }

    #[test]
    fn the_last_event_skips_tool_calls_and_never_goes_back() {
        let mut s = Sim::new();
        let last = |s: &Sim| s.t.snapshot().detail.last.map(|l| (l.kind, l.confidence, l.at_ms));
        assert_eq!(Tracker::new(None, true, 0).snapshot().detail.last, None);
        let prompted = s.now();
        s.tool("PreToolUse", "Bash", "1");
        assert_eq!(last(&s), Some((EventKind::PromptSubmitted, Reported, prompted)));
        let late = s.make("PermissionRequest", call("a", "Edit", ""));
        s.ev("Stop", |_| {});
        let finished = Some((EventKind::ResponseFinished, Reported, s.now()));
        assert_eq!(last(&s), finished);
        s.t.apply(&late, s.now());
        assert_eq!((s.state(), last(&s)), (AwaitingPermission, finished));
    }

    #[test]
    fn lost_ends_never_grow_the_memory_of_a_session() {
        let mut s = Sim::new();
        for i in 0..2000 {
            let id = i.to_string();
            s.tool("PreToolUse", "Bash", &id);
            s.agent("SubagentStart", &id, "", "");
            s.agent("PermissionRequest", &id, "Bash", "");
            s.t.take_events();
        }
        let t = &s.t;
        let sizes = [t.in_flight.len(), t.subagents.len(), t.pending.len(), t.completed.len(), t.seen.len()];
        assert!(sizes.iter().all(|n| *n <= HISTORY), "{sizes:?}");
    }
}
