//! What happened in the sessions, for the parts of Orbit that need more than the current state.

use std::collections::VecDeque;
use std::time::Duration;

use parking_lot::{Condvar, Mutex};

use super::state::Confidence;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventKind {
    /// `Inferred` when only a later event showed that another conversation began.
    SessionStarted,
    /// Also sent for scheduled prompts and for background subagents reporting back.
    PromptSubmitted,
    ToolStarted(String),
    /// The tool is unknown when only a notification described the request.
    PermissionRequested(Option<String>),
    /// Answered either way. `Inferred` when the user pressed a key or when another event suggests it. A key
    /// press is usually followed by a `Reported` one.
    PermissionResolved(Option<String>),
    QuestionAsked,
    QuestionResolved,
    ResponseFinished,
    Interrupted,
    Failed(&'static str),
    LimitReached,
    /// Hooks were turned off, so nothing is known any more.
    SignalLost,
    Exited,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub kind: EventKind,
    pub confidence: Confidence,
    pub subagent: bool,
    /// Same value in every event about one request, `None` in all others.
    pub request: Option<u64>,
    /// Conversation identifier.
    pub session: Option<String>,
    /// Wall clock, in FILETIME ticks.
    pub at: u64,
    /// Milliseconds on Orbit's clock.
    pub at_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub terminal: String,
    pub event: Event,
}

/// Position of one reader. A new one starts with the first event ever sent.
#[derive(Debug, Default)]
pub struct Cursor(u64);

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Batch {
    pub reports: Vec<Report>,
    /// Events dropped before this reader came for them, counted once.
    pub lost: u64,
}

#[derive(Default)]
struct Ring {
    /// Events sent since the start.
    sent: u64,
    kept: VecDeque<Report>,
}

/// Bounded, with any number of readers. A slow reader loses the oldest events and never delays a hook.
#[derive(Default)]
pub struct Feed {
    ring: Mutex<Ring>,
    ready: Condvar,
}

impl Feed {
    /// Twenty seconds of a very busy window, about 300 KB.
    pub const CAPACITY: usize = 1024;

    pub(super) fn push(&self, terminal: &str, events: Vec<Event>) {
        if events.is_empty() {
            return;
        }
        let mut ring = self.ring.lock();
        for event in events {
            if ring.kept.len() == Self::CAPACITY {
                ring.kept.pop_front();
            }
            ring.kept.push_back(Report { terminal: terminal.to_owned(), event });
            ring.sent += 1;
        }
        drop(ring);
        self.ready.notify_all();
    }

    /// Events this reader has not seen, oldest first. Waits up to `wait` when there is none: zero on the
    /// interface thread, which is woken only by events that change what it shows.
    pub fn read(&self, cursor: &mut Cursor, wait: Duration) -> Batch {
        let mut ring = self.ring.lock();
        self.ready.wait_while_for(&mut ring, |r| r.sent == cursor.0, wait);
        let oldest = ring.sent - ring.kept.len() as u64;
        let seen = cursor.0.saturating_sub(oldest) as usize;
        let batch = Batch {
            reports: ring.kept.iter().skip(seen).cloned().collect(),
            lost: oldest.saturating_sub(cursor.0),
        };
        cursor.0 = ring.sent;
        batch
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    fn event(at_ms: u64) -> Event {
        Event {
            kind: EventKind::PromptSubmitted,
            confidence: Confidence::Reported,
            subagent: false,
            request: None,
            session: None,
            at: 0,
            at_ms,
        }
    }

    fn times(b: &Batch) -> Vec<u64> {
        b.reports.iter().map(|r| r.event.at_ms).collect()
    }

    #[test]
    fn each_reader_gets_every_event_once() {
        let feed = Feed::default();
        let (mut a, mut b) = (Cursor::default(), Cursor::default());
        feed.push("t", vec![event(1), event(2)]);
        assert_eq!(times(&feed.read(&mut a, Duration::ZERO)), [1, 2]);
        feed.push("u", vec![event(3)]);
        let batch = feed.read(&mut a, Duration::ZERO);
        assert_eq!((times(&batch), batch.reports[0].terminal.as_str(), batch.lost), (vec![3], "u", 0));
        assert_eq!(feed.read(&mut a, Duration::ZERO), Batch::default());
        assert_eq!(times(&feed.read(&mut b, Duration::ZERO)), [1, 2, 3]);
    }

    #[test]
    fn a_full_feed_drops_the_oldest_and_counts_them() {
        let feed = Feed::default();
        let (mut slow, mut quick) = (Cursor::default(), Cursor::default());
        let total = Feed::CAPACITY as u64 + 10;
        for i in 0..total {
            feed.push("t", vec![event(i)]);
            assert_eq!(feed.read(&mut quick, Duration::ZERO).lost, 0);
        }
        let batch = feed.read(&mut slow, Duration::ZERO);
        assert_eq!((batch.lost, times(&batch)), (10, (10..total).collect()));
        feed.push("t", vec![event(total)]);
        let batch = feed.read(&mut slow, Duration::ZERO);
        assert_eq!((batch.lost, times(&batch)), (0, vec![total]), "a loss is counted once");
    }

    #[test]
    fn a_reader_can_wait_for_the_next_event() {
        let feed = Feed::default();
        let mut cursor = Cursor::default();
        let start = Instant::now();
        assert_eq!(feed.read(&mut cursor, Duration::from_millis(50)), Batch::default());
        assert!(start.elapsed() >= Duration::from_millis(50));
        std::thread::scope(|s| {
            let waiting = s.spawn(|| feed.read(&mut Cursor::default(), Duration::from_secs(20)));
            std::thread::sleep(Duration::from_millis(50));
            feed.push("t", vec![event(7)]);
            assert_eq!(times(&waiting.join().unwrap()), [7]);
        });
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
