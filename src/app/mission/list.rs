//! Which sessions the list shows, and in which order.
//!
//! Rows stay where they are while the list is used: what changed since is counted, and shown when the user
//! asks for it.

use std::collections::HashMap;

use crate::app::status::{Kind, Status};
use crate::claude::feed::Event;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Filter {
    #[default]
    All,
    Working,
    Action,
    Permission,
    Questions,
    Ready,
    Errors,
    Unknown,
}

pub(super) const FILTERS: [(Filter, &str); 8] = [
    (Filter::All, "All"),
    (Filter::Working, "Working"),
    (Filter::Action, "Requires action"),
    (Filter::Permission, "Permission"),
    (Filter::Questions, "Questions"),
    (Filter::Ready, "Response ready"),
    (Filter::Errors, "Errors"),
    (Filter::Unknown, "Unknown"),
];

impl Filter {
    /// A state that was acknowledged or snoozed still counts. Silence never does.
    fn takes(self, s: &Status) -> bool {
        match self {
            Self::All => true,
            Self::Working => s.kind == Kind::Working,
            Self::Action => matches!(s.kind, Kind::Error | Kind::Permission | Kind::Question),
            Self::Permission => s.kind == Kind::Permission,
            Self::Questions => s.kind == Kind::Question,
            Self::Ready => s.kind == Kind::Finished,
            Self::Errors => s.kind == Kind::Error || s.failed(),
            Self::Unknown => s.kind == Kind::Unknown,
        }
    }
}

/// One session as it is now.
pub(super) struct Entry {
    pub id: String,
    pub name: String,
    pub project: Option<String>,
    pub workspace: String,
    pub status: Status,
    /// Last event other than a tool call.
    pub last: Option<Event>,
}

/// The order of the attention queue, then sessions that ask for nothing.
fn need(s: &Status) -> u8 {
    match s.kind {
        _ if s.failed() => 5,
        Kind::Unknown => 6,
        Kind::Working => 7,
        Kind::Ready | Kind::Idle => 8,
        Kind::Launching | Kind::Starting => 9,
        Kind::Shell => 10,
        Kind::Exited | Kind::Stopped | Kind::Failed => 11,
        kind => kind.priority().unwrap_or(u8::MAX),
    }
}

#[derive(Default)]
pub(super) struct List {
    pub filter: Filter,
    pub query: String,
    pub rows: Vec<String>,
    /// Row that the keyboard acts on.
    pub cursor: Option<String>,
    /// The keyboard has just moved the cursor, so its row must come into view.
    pub moved: bool,
    /// What each session asked for when the list was put in order.
    epochs: HashMap<String, u64>,
}

impl List {
    /// Every word of the query is in the name or the project. The workspace does not count: it often has the
    /// name of a project, and would keep all its sessions.
    fn takes(&self, e: &Entry) -> bool {
        let text = format!("{}\n{}", e.name, e.project.as_deref().unwrap_or_default());
        let text = text.to_lowercase();
        self.filter.takes(&e.status)
            && self.query.to_lowercase().split_whitespace().all(|word| text.contains(word))
    }

    /// Puts the list in order again. The cursor stays on its session.
    pub fn sort(&mut self, all: &[Entry]) {
        let mut shown: Vec<&Entry> = all.iter().filter(|e| self.takes(e)).collect();
        shown.sort_by_key(|e| (need(&e.status), e.status.since_ms, &e.name, &e.id));
        self.rows = shown.into_iter().map(|e| e.id.clone()).collect();
        self.epochs = all.iter().map(|e| (e.id.clone(), e.status.epoch)).collect();
        if !self.cursor.as_ref().is_some_and(|c| self.rows.contains(c)) {
            self.cursor = self.rows.first().cloned();
        }
    }

    /// For another filter or query: the most urgent row is the interesting one.
    pub fn restart(&mut self, all: &[Entry]) {
        self.cursor = None;
        self.sort(all);
    }

    /// Forgets sessions that no longer exist.
    pub fn retain(&mut self, all: &[Entry]) {
        self.rows.retain(|id| all.iter().any(|e| e.id == *id));
        if !self.cursor.as_ref().is_some_and(|c| self.rows.contains(c)) {
            self.cursor = self.rows.first().cloned();
        }
    }

    /// Sessions that belong in the list and are not there, or that ask for something new, since it was
    /// put in order. The most urgent first.
    pub fn news<'a>(&self, all: &'a [Entry]) -> Vec<&'a Entry> {
        let new = |e: &&Entry| {
            let asks = e.status.alerting() && self.epochs.get(&e.id) != Some(&e.status.epoch);
            self.takes(e) && (asks || !self.rows.contains(&e.id))
        };
        let mut news: Vec<&Entry> = all.iter().filter(new).collect();
        news.sort_by_key(|e| (need(&e.status), e.status.since_ms));
        news
    }

    /// Moves the cursor by one row, around the ends.
    pub fn step(&mut self, down: bool) {
        let n = self.rows.len();
        if n == 0 {
            return;
        }
        let at = self.cursor.as_ref().and_then(|c| self.rows.iter().position(|r| r == c));
        let to = match (at, down) {
            (None, _) => 0,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        };
        self.cursor = Some(self.rows[to].clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, kind: Kind, since: u64) -> Entry {
        let asks = kind.priority().is_some();
        let status = Status {
            since_ms: Some(since),
            acknowledged: !asks,
            epoch: u64::from(asks),
            ..Status::plain(kind, "")
        };
        let (project, workspace) = (Some(format!("project-{id}")), "Personal".into());
        Entry { id: id.into(), name: id.into(), project, workspace, status, last: None }
    }

    fn sorted(all: &[Entry], filter: Filter) -> List {
        let mut list = List { filter, ..List::default() };
        list.sort(all);
        list
    }

    #[test]
    fn need_comes_first_then_the_longest_wait() {
        let all = [
            entry("stopped", Kind::Stopped, 0),
            entry("idle", Kind::Idle, 5),
            entry("ready", Kind::Ready, 2),
            entry("working", Kind::Working, 1),
            entry("unknown", Kind::Unknown, 1),
            entry("failed", Kind::Failed, 1),
            entry("done", Kind::Finished, 1),
            entry("limit", Kind::Limited, 1),
            entry("question", Kind::Question, 9),
            entry("late", Kind::Permission, 8),
            entry("early", Kind::Permission, 3),
            entry("error", Kind::Error, 50),
        ];
        let order = [
            "error", "early", "late", "question", "limit", "done", "failed", "unknown", "working", "ready",
            "idle", "stopped",
        ];
        assert_eq!(sorted(&all, Filter::All).rows, order);
    }

    #[test]
    fn a_project_named_like_the_workspace_can_be_found() {
        let all = [entry("a", Kind::Idle, 1), entry("b", Kind::Idle, 2)];
        let mut list = List { query: "personal".into(), ..List::default() };
        list.sort(&all);
        assert!(list.rows.is_empty(), "every session here is in the workspace Personal");
        let mine = Entry { project: Some("personal".into()), ..entry("c", Kind::Idle, 3) };
        list.sort(&[entry("a", Kind::Idle, 1), mine]);
        assert_eq!(list.rows, ["c"]);
    }

    #[test]
    fn a_filter_takes_states_and_never_guesses() {
        let kinds = [
            Kind::Stopped,
            Kind::Launching,
            Kind::Failed,
            Kind::Shell,
            Kind::Exited,
            Kind::Starting,
            Kind::Ready,
            Kind::Working,
            Kind::Permission,
            Kind::Question,
            Kind::Finished,
            Kind::Idle,
            Kind::Limited,
            Kind::Error,
            Kind::Unknown,
        ];
        let taken = |f: Filter| -> Vec<Kind> {
            kinds.into_iter().filter(|k| f.takes(&Status::plain(*k, ""))).collect()
        };
        assert_eq!(taken(Filter::All).len(), kinds.len());
        assert_eq!(taken(Filter::Action), [Kind::Permission, Kind::Question, Kind::Error]);
        assert_eq!(taken(Filter::Errors), [Kind::Failed, Kind::Error]);
        assert_eq!(taken(Filter::Working), [Kind::Working]);
        assert_eq!(taken(Filter::Ready), [Kind::Finished]);
        assert_eq!(taken(Filter::Unknown), [Kind::Unknown]);
        assert!(Filter::Errors.takes(&Status::exited(3)) && !Filter::Errors.takes(&Status::exited(0)));
    }

    #[test]
    fn typing_looks_in_name_and_project() {
        let all = [entry("Checkout", Kind::Working, 1), entry("Search", Kind::Working, 2)];
        let find = |query: &str| {
            let mut list = List { query: query.into(), ..List::default() };
            list.sort(&all);
            list.rows
        };
        assert_eq!(find("  CHECK "), ["Checkout"]);
        assert_eq!(find("project-search"), ["Search"]);
        assert_eq!(find("search project"), ["Search"]);
        assert!(find("search checkout").is_empty());
    }

    #[test]
    fn rows_stay_until_the_list_is_put_in_order_again() {
        let mut all = [entry("a", Kind::Permission, 1), entry("b", Kind::Working, 2)];
        let mut list = sorted(&all, Filter::All);
        list.step(true);
        assert!(list.news(&all).is_empty());
        all[1] = entry("b", Kind::Error, 9);
        assert_eq!(list.rows, ["a", "b"]);
        assert_eq!(list.news(&all)[0].id, "b");
        list.sort(&all);
        assert_eq!(
            (list.rows.as_slice(), list.cursor.as_deref()),
            (&["b".into(), "a".into()][..], Some("b"))
        );
        assert!(list.news(&all).is_empty());
        // The same request again is not new, another one is.
        all[0].status.acknowledged = true;
        assert!(list.news(&all).is_empty());
        all[0].status = Status { epoch: 2, ..entry("a", Kind::Permission, 9).status };
        assert_eq!(list.news(&all)[0].id, "a");
    }

    #[test]
    fn a_session_that_enters_a_filter_is_news_and_one_that_leaves_it_stays() {
        let mut all = [entry("a", Kind::Permission, 1), entry("b", Kind::Working, 2)];
        let list = sorted(&all, Filter::Permission);
        assert_eq!(list.rows, ["a"]);
        all = [entry("a", Kind::Working, 3), entry("b", Kind::Permission, 4)];
        assert_eq!(list.rows, ["a"]);
        assert_eq!(list.news(&all).iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["b"]);
    }

    #[test]
    fn the_cursor_goes_around_and_survives_a_removal() {
        let all = [entry("a", Kind::Error, 1), entry("b", Kind::Working, 2), entry("c", Kind::Idle, 3)];
        let mut list = sorted(&all, Filter::All);
        list.step(false);
        assert_eq!(list.cursor.as_deref(), Some("c"));
        list.step(true);
        assert_eq!(list.cursor.as_deref(), Some("a"));
        list.retain(&all[1..]);
        assert_eq!((list.rows.len(), list.cursor.as_deref()), (2, Some("b")));
        list.retain(&[]);
        list.step(true);
        assert_eq!(list.cursor, None);
    }
}
