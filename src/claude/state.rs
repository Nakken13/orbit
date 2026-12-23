//! Agent state machine driven by Claude Code lifecycle hooks.
//!
//! The machine only trusts structured events. Silence never means "waiting", terminal text is
//! never inspected, and the few inferences it makes are labelled [`Confidence::Inferred`].

use std::collections::{HashSet, VecDeque};

use super::bridge::HookEvent;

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
    at: u64,
    since_ms: u64,
    /// The user pressed an answering key; hidden unless Claude reports it is still waiting.
    answered_at: Option<u64>,
}

#[derive(Clone, Debug)]
struct InFlight {
    agent: Option<String>,
    tool: String,
    id: String,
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
    pub subagents: usize,
    pub session: Option<String>,
}

pub struct Tracker {
    base: AgentState,
    base_at: u64,
    base_since_ms: u64,
    base_reason: String,
    background: bool,
    session: Option<String>,
    retired: VecDeque<String>,
    /// The other side of the last fork.
    fork: Option<String>,
    pending: Vec<Pending>,
    in_flight: VecDeque<InFlight>,
    /// Completed calls, to discard requests that arrive after their own completion.
    completed: VecDeque<Completed>,
    subagents: HashSet<String>,
    seen: VecDeque<u64>,
    epoch: u64,
}

const HISTORY: usize = 128;
/// 100 ns ticks per millisecond.
const TICKS_MS: u64 = 10_000;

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
            base: if integrated { AgentState::Starting } else { AgentState::Unknown },
            base_at: 0,
            base_since_ms: now_ms,
            base_reason: if integrated {
                String::new()
            } else {
                "This Claude Code version does not report its state".into()
            },
            background: false,
            session: expected,
            retired: VecDeque::new(),
            fork: None,
            pending: Vec::new(),
            in_flight: VecDeque::new(),
            completed: VecDeque::new(),
            subagents: HashSet::new(),
            seen: VecDeque::new(),
            epoch: 0,
        }
    }

    pub fn session(&self) -> Option<&str> {
        self.session.as_deref()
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
        self.base_at = self.base_at.max(at);
    }

    /// Applies one event. Returns whether anything visible changed.
    pub fn apply(&mut self, e: &HookEvent, now_ms: u64) -> bool {
        if self.is_duplicate(e) || !self.accept_session(e) {
            return false;
        }
        let before = self.snapshot();
        self.transition(e, now_ms);
        self.snapshot() != before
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
    fn accept_session(&mut self, e: &HookEvent) -> bool {
        if self.session.as_ref() == Some(&e.session) {
            return true;
        }
        let start = e.event == "SessionStart";
        // `/clear` and `/resume` end one conversation, then start another, possibly an earlier one.
        let foreign = matches!(e.source.as_deref(), Some("startup" | "fork"));
        if start && !foreign && self.base == AgentState::Starting && self.base_at > 0 {
            self.retired.retain(|id| *id != e.session);
            self.follow(&e.session);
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
        self.follow(&e.session);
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
        self.reset_conversation();
        true
    }

    fn follow(&mut self, session: &str) {
        if self.fork.as_deref() == Some(session) {
            self.fork = None;
        }
        if let Some(old) = self.session.replace(session.to_owned()) {
            push_bounded(&mut self.retired, old);
        }
        self.reset_conversation();
    }

    fn reset_turn(&mut self) {
        self.pending.clear();
        self.in_flight.clear();
    }

    fn reset_conversation(&mut self) {
        self.reset_turn();
        self.subagents.clear();
    }

    /// Ends everything that belongs to the main conversation's turn. A background subagent may still
    /// be waiting for an answer, but one already given must not keep the session looking busy.
    fn end_main_turn(&mut self, at: u64) {
        self.pending.retain(|p| p.at > at || (p.agent.is_some() && p.answered_at.is_none()));
        self.in_flight.retain(|f| f.agent.is_some());
    }

    fn transition(&mut self, e: &HookEvent, now: u64) {
        use AgentState::*;
        let main = e.agent.is_none();
        let current = e.at >= self.base_at;
        match e.event.as_str() {
            "SessionStart" => {
                // Compaction restarts the session record in the middle of a turn.
                if e.source.as_deref() != Some("compact") && current {
                    self.reset_turn();
                    self.background = false;
                    self.set_base(Ready, e.at, now, "");
                }
            }
            "UserPromptSubmit" if current => {
                self.end_main_turn(e.at);
                self.background = false;
                self.set_base(Working, e.at, now, "");
            }
            "PreToolUse" => {
                let tool = e.tool.clone().unwrap_or_default();
                if let Some(id) = &e.tool_use
                    && !self.is_completed(e)
                {
                    push_bounded(
                        &mut self.in_flight,
                        InFlight { agent: e.agent.clone(), tool: tool.clone(), id: id.clone() },
                    );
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
                self.complete_tool(e);
                if main && current && !matches!(self.base, ResponseFinished | Idle) {
                    self.set_base(Working, e.at, now, "");
                }
            }
            "PostToolBatch" => {
                // Every call of the batch is settled, including ones the user declined.
                self.pending.retain(|p| p.agent != e.agent || p.at > e.at);
                self.in_flight.retain(|f| f.agent != e.agent);
                if main && current {
                    self.set_base(Working, e.at, now, "");
                }
            }
            "Elicitation" => self.add_pending(e, now),
            "ElicitationResult" => self.resolve_questions(e.at),
            "SubagentStart" => {
                self.subagents.extend(e.agent.clone());
            }
            "SubagentStop" => {
                // Never the main agent finishing.
                if let Some(id) = &e.agent {
                    self.subagents.remove(id);
                    self.pending.retain(|p| p.agent.as_ref() != Some(id));
                    self.in_flight.retain(|f| f.agent.as_ref() != Some(id));
                }
            }
            "Stop" if current => {
                self.end_main_turn(e.at);
                self.background = e.background_agents > 0;
                if self.background {
                    self.set_base(Working, e.at, now, "Background agents are still running");
                } else {
                    self.set_base(ResponseFinished, e.at, now, "Response finished");
                }
            }
            "StopFailure" if current => {
                self.end_main_turn(e.at);
                self.background = false;
                let error = e.error.as_deref().unwrap_or("unknown");
                if error == "rate_limit" {
                    self.set_base(RateLimited, e.at, now, "Usage or rate limit reached");
                } else {
                    self.set_base(BlockingError, e.at, now, error_text(error));
                }
            }
            "Interrupt" if current => {
                self.end_main_turn(e.at);
                self.background = false;
                self.set_base(Ready, e.at, now, "Interrupted");
            }
            "SessionEnd" if current => {
                self.reset_conversation();
                let switching = matches!(e.reason.as_deref(), Some("clear" | "resume"));
                self.set_base(if switching { Starting } else { Disconnected }, e.at, now, "");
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
                for p in self.pending.iter_mut().filter(|p| p.kind == Kind::Permission) {
                    found = true;
                    if p.answered_at.take().is_some() {
                        self.epoch += 1;
                    }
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
            "elicitation_complete" | "elicitation_response" => self.resolve_questions(e.at),
            // Claude is at its prompt and nobody typed. This is not a request for anything.
            "idle_prompt" if current && matches!(self.base, Working | Starting | Unknown) => {
                self.end_main_turn(e.at);
                self.set_base(Idle, e.at, now, "");
            }
            "quota_auto_resume_fired" if current => self.set_base(Working, e.at, now, ""),
            "quota_auto_resume_disabled" if current => {
                self.set_base(RateLimited, e.at, now, "Usage limit: will not resume by itself");
            }
            _ => {}
        }
    }

    fn has_question(&self) -> bool {
        self.pending.iter().any(|p| p.kind == Kind::Question)
    }

    fn resolve_questions(&mut self, at: u64) {
        self.pending.retain(|p| p.kind != Kind::Question || p.tool.is_some() || p.at > at);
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
        if e.agent.is_none() && e.at < self.base_at && self.base != AgentState::Working {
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
        self.pending.push(Pending {
            kind,
            agent: e.agent.clone(),
            tool: e.tool.clone(),
            at: e.at,
            since_ms: now,
            answered_at: None,
        });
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
    fn complete_tool(&mut self, e: &HookEvent) {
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
            self.pending.remove(*answered.unwrap_or(&matching[0]));
        }
        // A request known only from a notification has no tool to match against.
        self.pending.retain(|p| p.tool.is_some() || p.kind != Kind::Permission || p.at > e.at);
    }

    /// The user pressed a key that answers a permission dialog in this terminal.
    ///
    /// Claude emits nothing between approval and tool completion, so a long command would look
    /// blocked for its whole duration. The oldest request is therefore hidden as *inferred*
    /// answered; a later `permission_prompt` notification brings it back.
    pub fn user_answered(&mut self, at: u64) -> bool {
        let oldest = self
            .pending
            .iter_mut()
            .find(|p| p.answered_at.is_none() && (p.kind == Kind::Permission || p.tool.is_none()));
        match oldest {
            // Ignore keys already on their way when the dialog appeared.
            Some(p) if at > p.at + 250 * TICKS_MS => {
                p.answered_at = Some(at);
                true
            }
            _ => false,
        }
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
        if at < self.base_at || (at == 0 && self.base != AgentState::Starting) {
            return false;
        }
        self.reset_conversation();
        self.background = false;
        self.set_base(AgentState::Unknown, at, now_ms, reason);
        true
    }

    /// The user has seen the finished response.
    pub fn seen(&mut self, now_ms: u64) -> bool {
        if self.base == AgentState::ResponseFinished && self.pending.is_empty() {
            self.base = AgentState::Idle;
            self.base_reason.clear();
            self.base_since_ms = now_ms;
            return true;
        }
        false
    }

    pub fn snapshot(&self) -> Snapshot {
        let open = || self.pending.iter().filter(|p| p.answered_at.is_none());
        let first = open().find(|p| p.kind == Kind::Permission).or_else(|| open().next());
        let answered = self.pending.iter().filter_map(|p| p.answered_at).max();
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
            None if answered.is_some() => {
                (AgentState::Working, Confidence::Inferred, self.base_since_ms, "Permission answered".into())
            }
            None => (self.base, Confidence::Reported, self.base_since_ms, self.base_reason.clone()),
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
        "model_not_found" => "Model not available",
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
    }

    impl Sim {
        fn new() -> Self {
            let mut s = Self { t: Tracker::new(Some("s1".into()), true, 0), at: 1_000_000 };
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
            self.t.apply(&e, self.at / TICKS_MS);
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
            self.t.user_answered(self.at);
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
        assert!(!s.t.user_answered(s.at + 10 * TICKS_MS));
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
        assert!(s.t.apply(&request, 0));
        let epoch = s.t.snapshot().epoch;
        assert!(!s.t.apply(&request, 0), "duplicate");
        assert_eq!(s.t.snapshot().epoch, epoch);
        let old_stop = HookEvent { event: "Stop".into(), session: "s1".into(), at: 5, ..Default::default() };
        assert!(!s.t.apply(&old_stop, 0));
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
}
