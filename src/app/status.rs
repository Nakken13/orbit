//! Presentation of session state: label, color, icon and attention priority.

use std::time::Duration;

use eframe::egui::Color32;

use crate::claude::activity::ActivityKind;
use crate::claude::server::AgentView;
use crate::claude::state::{AgentState, Confidence};
use crate::icons::Icon;
use crate::model::{Group, Workspace};
use crate::theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Stopped,
    Launching,
    Failed,
    Shell,
    Exited,
    Starting,
    Ready,
    Working,
    Permission,
    Question,
    Finished,
    Idle,
    Limited,
    Error,
    Unknown,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Stopped => "Not running",
            Self::Launching => "Opening",
            Self::Failed => "Could not start",
            Self::Shell => "Running",
            Self::Exited => "Exited",
            Self::Starting => "Starting",
            Self::Ready => "Ready",
            Self::Working => "Working",
            Self::Permission => "Permission",
            Self::Question => "Waiting for you",
            Self::Finished => "Response ready",
            Self::Idle => "Idle",
            Self::Limited => "Rate limited",
            Self::Error => "Error",
            Self::Unknown => "Unknown",
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            Self::Working => theme::WORKING,
            Self::Permission => theme::PERMISSION,
            Self::Question => theme::WAITING,
            Self::Finished => theme::FINISHED,
            Self::Limited => theme::LIMITED,
            Self::Error | Self::Failed => theme::ERROR,
            _ => theme::SECONDARY,
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Stopped | Self::Exited => Icon::Stopped,
            Self::Launching | Self::Starting | Self::Limited => Icon::Clock,
            Self::Failed | Self::Error => Icon::Alert,
            Self::Shell | Self::Ready | Self::Idle => Icon::Idle,
            Self::Working => Icon::Working,
            Self::Permission => Icon::Lock,
            Self::Question => Icon::Question,
            Self::Finished => Icon::Check,
            Self::Unknown => Icon::Unknown,
        }
    }

    /// Position in the attention queue, lowest first. `None` needs no attention.
    pub fn priority(self) -> Option<u8> {
        match self {
            Self::Error => Some(0),
            Self::Permission => Some(1),
            Self::Question => Some(2),
            Self::Limited => Some(3),
            Self::Finished => Some(4),
            _ => None,
        }
    }

    /// Shown in its own color and with its age.
    pub fn stands_out(self) -> bool {
        self.priority().is_some() || self == Self::Working
    }

    /// `n` sessions in this state.
    pub fn count(self, n: usize) -> String {
        match self {
            Self::Error => count(n, "error"),
            Self::Permission => count(n, "permission"),
            Self::Question => format!("{n} waiting"),
            Self::Finished => count(n, "response"),
            _ => format!("{n} {}", self.label().to_lowercase()),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub kind: Kind,
    pub reason: String,
    /// On the hub clock.
    pub since_ms: Option<u64>,
    pub acknowledged: bool,
    pub snoozed: bool,
    pub inferred: bool,
    pub epoch: u64,
    /// Exit code of a program that ended.
    pub code: Option<i32>,
    /// The call that is running.
    pub activity: Option<ActivityKind>,
}

impl Status {
    pub fn plain(kind: Kind, reason: impl Into<String>) -> Self {
        Self {
            kind,
            reason: reason.into(),
            since_ms: None,
            acknowledged: true,
            snoozed: false,
            inferred: false,
            epoch: 0,
            code: None,
            activity: None,
        }
    }

    pub fn exited(code: i32) -> Self {
        let reason = if code == 0 { "Finished normally".into() } else { format!("code {code}") };
        Self { code: Some(code), ..Self::plain(Kind::Exited, reason) }
    }

    pub fn from_agent(v: &AgentView) -> Self {
        let s = &v.snapshot;
        let kind = match s.state {
            AgentState::Starting => Kind::Starting,
            AgentState::Ready => Kind::Ready,
            AgentState::Working => Kind::Working,
            AgentState::AwaitingPermission => Kind::Permission,
            AgentState::AwaitingUserInput => Kind::Question,
            AgentState::ResponseFinished => Kind::Finished,
            AgentState::Idle => Kind::Idle,
            AgentState::RateLimited => Kind::Limited,
            AgentState::BlockingError => Kind::Error,
            AgentState::Disconnected => Kind::Exited,
            AgentState::Unknown => Kind::Unknown,
        };
        Self {
            kind,
            reason: wording(&s.reason).to_owned(),
            since_ms: Some(s.since_ms),
            acknowledged: v.acknowledged,
            snoozed: v.snoozed.is_some(),
            inferred: s.confidence == Confidence::Inferred,
            epoch: s.epoch,
            code: None,
            activity: s.detail.activity.as_ref().map(|a| a.kind),
        }
    }

    pub fn needs_attention(&self) -> bool {
        self.kind.priority().is_some()
    }

    /// Time since the state began, for one that stands out or waits for a prompt.
    pub fn age_ms(&self, now_ms: u64) -> Option<u64> {
        let shown = self.kind.stands_out() || matches!(self.kind, Kind::Ready | Kind::Idle);
        self.since_ms.filter(|_| shown).map(|since| age_ms(since, now_ms))
    }

    /// The user must act: the strongest look of a card too small to be read as a terminal.
    pub fn strong(&self) -> bool {
        let request = self.kind == Kind::Error || self.asks();
        self.failed() || request && self.alerting()
    }

    /// The program waits for an answer that only the user can give.
    pub fn asks(&self) -> bool {
        matches!(self.kind, Kind::Permission | Kind::Question)
    }

    /// Nothing runs, and nothing went wrong.
    pub fn faint(&self) -> bool {
        !self.failed() && matches!(self.kind, Kind::Stopped | Kind::Exited)
    }

    /// What an event told beyond the state: the running call, what is asked, or a cause.
    pub fn description(&self) -> Option<&str> {
        let reason = Some(self.reason.as_str()).filter(|r| !r.is_empty() && *r != self.kind.label());
        match self.kind {
            Kind::Working => self.activity.map(doing).or(reason.filter(|_| !self.inferred)),
            _ if self.needs_attention() || matches!(self.kind, Kind::Failed | Kind::Unknown) => reason,
            _ => None,
        }
    }

    /// Still asking loudly: neither acknowledged nor snoozed.
    pub fn alerting(&self) -> bool {
        self.needs_attention() && !self.acknowledged && !self.snoozed
    }

    /// Its program could not start or ended with an error. It asks for nothing.
    pub fn failed(&self) -> bool {
        self.kind == Kind::Failed || self.code.is_some_and(|c| c != 0)
    }

    pub fn color(&self) -> Color32 {
        if self.failed() { theme::ERROR } else { self.kind.color() }
    }

    /// The label, with what caused an error or the code of an end.
    pub fn words(&self) -> String {
        match (self.kind, self.code) {
            (Kind::Error, _) => self.with_reason(),
            (kind, Some(code)) => format!("{}, code {code}", kind.label()),
            (kind, None) => kind.label().to_owned(),
        }
    }

    fn with_reason(&self) -> String {
        let label = self.kind.label();
        let first = label.split(' ').next().unwrap_or_default().to_lowercase();
        if self.reason.is_empty() {
            label.to_owned()
        } else if self.reason.to_lowercase().contains(&first) {
            self.reason.clone()
        } else {
            format!("{label}: {}", self.reason)
        }
    }

    /// Sentence for tooltips and assistive text.
    pub fn describe(&self) -> String {
        let mut s = self.with_reason();
        if self.inferred {
            s.push_str(" (inferred)");
        }
        if self.needs_attention() && self.acknowledged {
            s.push_str(", acknowledged");
        } else if self.snoozed {
            s.push_str(", snoozed");
        }
        s
    }
}

fn doing(call: ActivityKind) -> &'static str {
    match call {
        ActivityKind::Reading => "Reading",
        ActivityKind::Editing => "Editing",
        ActivityKind::Running => "Running a command",
        ActivityKind::Searching => "Searching",
        ActivityKind::Delegating => "Using subagents",
        ActivityKind::Other => "Using a tool",
    }
}

/// What a group holds, in words.
pub(in crate::app) fn contents(w: &Workspace, g: &Group) -> String {
    let objects = w.objects.iter().filter(|o| o.group.as_ref() == Some(&g.id)).count();
    match (w.members(&g.id).count(), objects) {
        (0, 0) => "Empty".into(),
        (n, 0) => count(n, "terminal"),
        (0, n) => count(n, "object"),
        (n, m) => format!("{}, {}", count(n, "terminal"), count(m, "object")),
    }
}

/// A reason of the state tracker in the words of the interface, also for notifications.
pub fn wording(reason: &str) -> &str {
    match reason {
        "Response finished" => Kind::Finished.label(),
        r => r,
    }
}

pub fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// In whole seconds of one clock, so that all ages on screen change in the same frame.
pub fn age_ms(since_ms: u64, now_ms: u64) -> u64 {
    (now_ms / 1000).saturating_sub(since_ms / 1000) * 1000
}

pub fn elapsed(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m", s / 60),
        3600..=86_399 => format!("{}h {:02}m", s / 3600, s / 60 % 60),
        _ => format!("{}d", s / 86_400),
    }
}

/// Time until `elapsed` writes this age of `age_ms` in another way.
pub fn next_age(age_ms: u64, now_ms: u64) -> Duration {
    const MINUTE: u64 = 60_000;
    const DAY: u64 = 1440 * MINUTE;
    let step = match age_ms {
        0..MINUTE => 1000,
        MINUTE..DAY => MINUTE,
        _ => DAY,
    };
    Duration::from_millis(step - age_ms % step - now_ms % 1000)
}

#[derive(Clone, Debug)]
pub struct Attention {
    pub id: String,
    pub workspace: usize,
    pub name: String,
    pub project: Option<String>,
    pub status: Status,
}

/// Errors, permissions, questions, other waits, responses; the longest waiting first within each.
pub fn sort_queue(queue: &mut [Attention]) {
    queue.sort_by_key(|a| (a.status.kind.priority(), a.status.since_ms, a.id.clone()));
}

/// Next alert after `current`, wrapping around, so repeated presses walk the whole queue.
pub fn next_alert<'a>(queue: &'a [Attention], current: Option<&str>) -> Option<&'a Attention> {
    let alerts: Vec<_> = queue.iter().filter(|a| a.status.alerting()).collect();
    let at = current.and_then(|c| alerts.iter().position(|a| a.id == c));
    alerts.get(at.map_or(0, |i| (i + 1) % alerts.len())).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, kind: Kind, since: u64, acknowledged: bool) -> Attention {
        let status = Status { since_ms: Some(since), acknowledged, ..Status::plain(kind, "") };
        Attention { id: id.into(), workspace: 0, name: id.into(), project: None, status }
    }

    #[test]
    fn queue_orders_by_severity_then_age() {
        let mut q = vec![
            item("done", Kind::Finished, 1, false),
            item("q", Kind::Question, 2, false),
            item("p-new", Kind::Permission, 9, false),
            item("p-old", Kind::Permission, 3, false),
            item("err", Kind::Error, 50, false),
        ];
        sort_queue(&mut q);
        let order: Vec<_> = q.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(order, ["err", "p-old", "p-new", "q", "done"]);
    }

    #[test]
    fn next_alert_walks_and_wraps_and_skips_acknowledged() {
        let q = [
            item("a", Kind::Permission, 1, false),
            item("b", Kind::Permission, 2, true),
            item("c", Kind::Question, 3, false),
        ];
        let next = |c| next_alert(&q, c).map(|a| a.id.as_str());
        assert_eq!(next(None), Some("a"));
        assert_eq!(next(Some("a")), Some("c"));
        assert_eq!(next(Some("c")), Some("a"));
        assert_eq!(next(Some("elsewhere")), Some("a"));
        assert!(next_alert(&q[1..2], None).is_none());
    }

    #[test]
    fn an_error_is_named_with_its_cause() {
        let words = |kind, reason: &str| Status::plain(kind, reason).words();
        assert_eq!(words(Kind::Error, "Sign-in failed"), "Error: Sign-in failed");
        assert_eq!(words(Kind::Error, "Claude service error"), "Claude service error");
        assert_eq!(words(Kind::Error, ""), "Error");
        assert_eq!(words(Kind::Permission, "Permission for Bash"), "Permission");
    }

    #[test]
    fn an_end_says_its_code_and_an_error_code_stands_out() {
        let (good, bad) = (Status::exited(0), Status::exited(-1));
        assert_eq!((good.words().as_str(), bad.words().as_str()), ("Exited, code 0", "Exited, code -1"));
        assert_eq!((good.failed(), bad.failed()), (false, true));
        assert_ne!(good.color(), bad.color());
        assert!(!bad.needs_attention());
        assert_eq!(bad.describe(), "Exited: code -1");
    }

    fn since(kind: Kind, since: u64) -> Status {
        Status { since_ms: Some(since), ..Status::plain(kind, "") }
    }

    #[test]
    fn a_session_that_waits_for_a_prompt_has_an_age() {
        for kind in [Kind::Ready, Kind::Idle, Kind::Working, Kind::Permission, Kind::Finished] {
            assert_eq!(since(kind, 1_000).age_ms(61_000), Some(60_000), "{kind:?}");
        }
        for kind in [Kind::Starting, Kind::Exited, Kind::Unknown] {
            assert_eq!(since(kind, 1_000).age_ms(61_000), None, "{kind:?}");
        }
    }

    /// Otherwise 20 sessions that began at different moments need 20 frames in each second.
    #[test]
    fn ages_change_together() {
        let ages = |now| [100, 450, 999].map(|at| since(Kind::Working, at).age_ms(now).unwrap());
        assert_eq!(ages(5_000), [5_000; 3]);
        assert_eq!(ages(5_999), [5_000; 3]);
        assert_eq!(ages(6_000), [6_000; 3]);
    }

    #[test]
    fn a_card_is_strong_when_the_user_must_act_and_faint_when_nothing_runs() {
        let fresh = |kind| Status { acknowledged: false, ..since(kind, 1) };
        for kind in [Kind::Error, Kind::Permission, Kind::Question] {
            assert!(fresh(kind).strong(), "{kind:?}");
            assert!(!since(kind, 1).strong(), "{kind:?} was acknowledged");
            assert!(!Status { snoozed: true, ..fresh(kind) }.strong(), "{kind:?} is snoozed");
        }
        for kind in [Kind::Limited, Kind::Finished, Kind::Working, Kind::Ready, Kind::Idle, Kind::Unknown] {
            assert!(!fresh(kind).strong() && !fresh(kind).faint(), "{kind:?}");
        }
        for (status, strong) in [
            (Status::plain(Kind::Stopped, ""), false),
            (Status::exited(0), false),
            (Status::exited(3), true),
            (Status::plain(Kind::Failed, ""), true),
        ] {
            assert_eq!((status.strong(), status.faint()), (strong, !strong), "{status:?}");
        }
    }

    #[test]
    fn a_description_needs_an_event() {
        let says = |kind, reason: &str| Status::plain(kind, reason).description().map(str::to_owned);
        assert_eq!(says(Kind::Permission, "Permission for Bash").as_deref(), Some("Permission for Bash"));
        assert_eq!(
            says(Kind::Question, "Claude asked a question").as_deref(),
            Some("Claude asked a question")
        );
        assert_eq!(says(Kind::Limited, "Rate limited"), None, "it only repeats the state");
        assert_eq!(says(Kind::Permission, ""), None);
        assert_eq!(says(Kind::Working, ""), None, "no call is running");
        let agents = "Background agents are still running";
        assert_eq!(says(Kind::Working, agents).as_deref(), Some(agents));
        let answered = Status { inferred: true, ..Status::plain(Kind::Working, "Permission answered") };
        assert_eq!(answered.description(), None);
        assert_eq!(says(Kind::Idle, "Response seen"), None);
        let working = Status::plain(Kind::Working, "");
        let doing = |a| Status { activity: Some(a), ..working.clone() }.description().map(str::to_owned);
        assert_eq!(doing(ActivityKind::Editing).as_deref(), Some("Editing"));
        assert_eq!(doing(ActivityKind::Running).as_deref(), Some("Running a command"));
        assert_eq!(doing(ActivityKind::Other).as_deref(), Some("Using a tool"));
    }

    #[test]
    fn a_response_is_ready_not_finished() {
        assert_eq!(Kind::Finished.label(), "Response ready");
        assert_eq!(wording("Response finished"), "Response ready");
        assert_eq!(wording("Permission for Bash"), "Permission for Bash");
    }

    #[test]
    fn counts_agree_with_their_word() {
        assert_eq!(Kind::Error.count(1), "1 error");
        assert_eq!(Kind::Error.count(2), "2 errors");
        assert_eq!(Kind::Permission.count(2), "2 permissions");
        assert_eq!(Kind::Finished.count(3), "3 responses");
        assert_eq!(Kind::Question.count(2), "2 waiting");
        assert_eq!(Kind::Limited.count(2), "2 rate limited");
        assert_eq!(Kind::Working.count(1), "1 working");
    }

    #[test]
    fn elapsed_is_compact() {
        assert_eq!(elapsed(59_999), "59s");
        assert_eq!(elapsed(61_000), "1m");
        assert_eq!(elapsed(3_600_000 + 5 * 60_000), "1h 05m");
    }

    #[test]
    fn the_next_frame_for_an_age_is_when_its_text_changes() {
        for s in [0, 1, 58, 59, 60, 61, 3_599, 3_600, 3_661, 86_399, 86_400, 100_000] {
            for (since, part) in [(0, 0), (300, 0), (300, 299), (300, 999), (999, 1)] {
                let now = s * 1000 + part;
                let text = |now| elapsed(age_ms(since, now));
                let next = next_age(age_ms(since, now), now).as_millis() as u64;
                assert_ne!(text(now + next), text(now), "{now} since {since}");
                assert_eq!(text(now + next - 1), text(now), "{now} since {since}");
            }
        }
    }
}
