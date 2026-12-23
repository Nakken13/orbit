//! Presentation of session state: label, color, icon and attention priority.

use eframe::egui::Color32;

use crate::claude::server::AgentView;
use crate::claude::state::{AgentState, Confidence};
use crate::icons::Icon;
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
            Self::Finished => "Finished",
            Self::Idle => "Idle",
            Self::Limited => "Rate limited",
            Self::Error => "Blocked",
            Self::Unknown => "Unknown",
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            Self::Working => theme::WORKING,
            Self::Permission => theme::APPROVAL,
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
        }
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
            reason: s.reason.clone(),
            since_ms: Some(s.since_ms),
            acknowledged: v.acknowledged,
            snoozed: v.snoozed,
            inferred: s.confidence == Confidence::Inferred,
            epoch: s.epoch,
        }
    }

    pub fn needs_attention(&self) -> bool {
        self.kind.priority().is_some()
    }

    /// Still asking loudly: neither acknowledged nor snoozed.
    pub fn alerting(&self) -> bool {
        self.needs_attention() && !self.acknowledged && !self.snoozed
    }

    /// Sentence for tooltips and assistive text.
    pub fn describe(&self) -> String {
        let mut s = self.kind.label().to_owned();
        let first = s.split(' ').next().unwrap_or_default().to_lowercase();
        if self.reason.to_lowercase().contains(&first) {
            s.clone_from(&self.reason);
        } else if !self.reason.is_empty() {
            s = format!("{s}: {}", self.reason);
        }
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

pub fn elapsed(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m", s / 60),
        3600..=86_399 => format!("{}h {:02}m", s / 3600, s / 60 % 60),
        _ => format!("{}d", s / 86_400),
    }
}

#[derive(Clone, Debug)]
pub struct Attention {
    pub id: String,
    pub workspace: usize,
    pub name: String,
    pub project: Option<String>,
    pub status: Status,
}

/// Errors, permissions, questions, other waits, finished; the longest waiting first within each.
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
    fn elapsed_is_compact() {
        assert_eq!(elapsed(59_999), "59s");
        assert_eq!(elapsed(61_000), "1m");
        assert_eq!(elapsed(3_600_000 + 5 * 60_000), "1h 05m");
    }
}
