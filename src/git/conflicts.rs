//! Which sessions could write over each other's work, and how much is known about it.
//!
//! Judged from the folder a session was launched in: Claude Code can move elsewhere, and paths never leave
//! the hook process. For the same reason no session can be tied to a file, so [`Level::ConfirmedOverlap`]
//! is never returned. Files that changed in a shared tree prove nothing: anyone could have changed them.
//!
//! An edit is known by the name of its tool, before it is allowed. It can still be refused, or concern a file
//! outside the tree, so even [`Level::PossibleOverlap`] must not be told as a fact.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf, Prefix};

use super::trust::is_exact;
use super::{git_dirs, main_tree, root_of};
use crate::claude::activity::ActivityKind;
use crate::claude::feed::{Batch, EventKind};
use crate::claude::state::AgentState;

/// From the least to the most serious.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Separate working trees of one repository. Their files cannot collide.
    SameRepository,
    /// Git's records cannot be read, or Orbit refuses to follow them, and both sessions may be in one tree.
    Unknown,
    SameTree,
    /// Same tree, and both sessions use editing tools, maybe not on the same files.
    PossibleOverlap,
    /// Both sessions edited the same file. Never returned: nothing tells Orbit which files a session edits.
    ConfirmedOverlap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Continue one of the two in a new worktree.
    OpenWorktree,
    /// Remember that this pair shares its folder on purpose.
    IgnorePair,
}

/// Two sessions, in no particular order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Pair([String; 2]);

impl Pair {
    pub fn new(a: impl Into<String>, b: impl Into<String>) -> Self {
        let mut ids = [a.into(), b.into()];
        ids.sort();
        Self(ids)
    }

    pub fn ids(&self) -> [&str; 2] {
        [&self.0[0], &self.0[1]]
    }
}

/// A path without the `\\?\` that Windows adds to resolved ones: links inside a repository are compared with it.
/// It stays where Windows would read another name without it.
fn plain(path: &Path) -> PathBuf {
    if !path.iter().all(|part| is_exact(&part.to_string_lossy())) {
        return path.to_owned();
    }
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else { return path.to_owned() };
    let mut plain = match prefix.kind() {
        Prefix::VerbatimDisk(drive) => PathBuf::from(format!("{}:", drive as char)),
        Prefix::VerbatimUNC(server, share) => Path::new(r"\\").join(server).join(share),
        _ => return path.to_owned(),
    };
    plain.push(parts.as_path());
    plain
}

/// Where a folder belongs. Links and letter case are resolved, so that one tree has one name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// Folder that holds `.git`. A new worktree starts from here: the folder of a session can be a link.
    pub root: PathBuf,
    /// Git directory shared by all worktrees. `None` when Git's records cannot be read.
    repository: Option<PathBuf>,
    /// Whether [`super::create_worktree`] finds where to put a new one. It does not in a submodule.
    can_grow: bool,
}

impl Place {
    /// `None` outside any repository. Reads files: never call it during a frame.
    pub fn of(dir: &Path) -> Option<Self> {
        // Git starts from the real folder too, not from the link that leads to it. A folder that is gone
        // belongs where the nearest one that is left does.
        let dir = dir.ancestors().find(|folder| folder.exists())?;
        let dir = dir.canonicalize().map_or_else(|_| dir.to_owned(), |real| plain(&real));
        let root = root_of(&dir)?;
        let dirs = git_dirs(root);
        let linked = dirs.as_ref().is_some_and(|(own, common)| own != common);
        let repository = dirs.and_then(|(_, common)| common.canonicalize().ok());
        Some(Self {
            root: root.to_owned(),
            // The records of the worktrees would tell too, but they can lead to another computer.
            can_grow: linked || repository.as_deref().and_then(main_tree).is_some(),
            repository,
        })
    }

    /// Whether Git, which passes over what it cannot read, could take this folder for a part of `other`.
    fn may_belong_to(&self, other: &Self) -> bool {
        self.repository.is_none() && self.root.starts_with(&other.root)
    }
}

/// An agent, as the conflicts see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub running: bool,
    /// See [`Edits::editing`].
    pub editing: bool,
    /// `None` outside any repository, or until it is read.
    pub place: Option<Place>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub level: Level,
    pub sessions: Pair,
    /// What the user can safely do about it. Empty when nothing needs doing.
    pub actions: Vec<Action>,
}

impl Conflict {
    fn between(a: &Session, b: &Session) -> Option<Self> {
        let (x, y) = (a.place.as_ref()?, b.place.as_ref()?);
        let level = match (&x.repository, &y.repository) {
            (Some(_), Some(_)) if x.root == y.root => {
                if a.editing && b.editing {
                    Level::PossibleOverlap
                } else {
                    Level::SameTree
                }
            }
            (Some(r), Some(s)) if r == s => Level::SameRepository,
            (Some(_), Some(_)) => return None,
            _ if x.may_belong_to(y) || y.may_belong_to(x) => Level::Unknown,
            _ => return None,
        };
        let actions = match level {
            Level::SameRepository => vec![],
            Level::SameTree | Level::PossibleOverlap if x.can_grow => {
                vec![Action::OpenWorktree, Action::IgnorePair]
            }
            _ => vec![Action::IgnorePair],
        };
        Some(Self { level, sessions: Pair::new(&a.id, &b.id), actions })
    }
}

/// The conflicts between the sessions last given.
#[derive(Debug, Default)]
pub struct Conflicts {
    sessions: Vec<Session>,
    ignored: HashSet<Pair>,
    found: Vec<Conflict>,
}

impl Conflicts {
    /// Compares the sessions again if anything about them changed, and returns whether it did.
    /// `ignored` holds the pairs that share a folder on purpose.
    pub fn update(&mut self, sessions: Vec<Session>, ignored: &HashSet<Pair>) -> bool {
        if self.sessions == sessions && self.ignored == *ignored {
            return false;
        }
        let running: Vec<_> = sessions.iter().filter(|s| s.running).collect();
        let pairs =
            running.iter().enumerate().flat_map(|(i, a)| running[i + 1..].iter().map(move |b| (a, b)));
        self.found = pairs
            .filter_map(|(a, b)| Conflict::between(a, b))
            .filter(|c| !ignored.contains(&c.sessions))
            .collect();
        self.sessions = sessions;
        self.ignored = ignored.clone();
        true
    }

    pub fn all(&self) -> &[Conflict] {
        &self.found
    }
}

/// Sessions that asked for an editing tool since their last prompt. Commands can change files too, but
/// nothing tells which ones do.
#[derive(Debug, Default)]
pub struct Edits(HashSet<String>);

impl Edits {
    pub fn note(&mut self, news: &Batch) {
        if news.lost > 0 {
            self.0.clear();
        }
        for report in &news.reports {
            match &report.event.kind {
                // Not after a limit: the same turn can go on by itself.
                EventKind::PromptSubmitted
                | EventKind::SessionStarted
                | EventKind::ResponseFinished
                | EventKind::Interrupted
                | EventKind::Failed(_)
                | EventKind::SignalLost
                | EventKind::Exited => {
                    self.0.remove(&report.terminal);
                }
                EventKind::ToolStarted(tool) if ActivityKind::of(tool) == Some(ActivityKind::Editing) => {
                    self.0.insert(report.terminal.clone());
                }
                _ => {}
            }
        }
    }

    /// Whether the session asked to edit in a turn that is not over.
    pub fn editing(&self, id: &str, state: AgentState) -> bool {
        use AgentState::{AwaitingPermission, AwaitingUserInput, Working};
        matches!(state, Working | AwaitingPermission | AwaitingUserInput) && self.0.contains(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::bridge::HookEvent;
    use crate::claude::feed::{Event, EventKind, Report};
    use crate::claude::state::{Confidence, Tracker};
    use crate::git::{TURN, create_worktree, test_git};

    /// A temporary folder, removed at the end.
    struct Temp(PathBuf, #[expect(dead_code)] parking_lot::MutexGuard<'static, ()>);

    impl Temp {
        fn new() -> Self {
            let base = std::env::temp_dir().join(format!("orbit-conflicts-{}", crate::platform::uuid_v4()));
            std::fs::create_dir_all(&base).unwrap();
            Self(base, TURN.lock())
        }

        /// A repository with one commit and a folder `sub`.
        fn repository(&self, name: &str) -> PathBuf {
            let root = self.0.join(name);
            std::fs::create_dir_all(root.join("sub")).unwrap();
            std::fs::write(root.join("a.txt"), "one\n").unwrap();
            test_git(&root, &["init", "-q", "-b", "main"]);
            test_git(&root, &["add", "-A"]);
            test_git(&root, &["commit", "-q", "-m", "first"]);
            root
        }

        fn junction(&self, link: &Path, target: &Path) {
            crate::git::test_junction(link, target);
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn session(id: &str, dir: &Path) -> Session {
        Session { id: id.into(), running: true, editing: false, place: Place::of(dir) }
    }

    fn editing(id: &str, dir: &Path) -> Session {
        Session { editing: true, ..session(id, dir) }
    }

    fn conflicts(sessions: Vec<Session>) -> Vec<Conflict> {
        let mut conflicts = Conflicts::default();
        conflicts.update(sessions, &HashSet::new());
        conflicts.all().to_vec()
    }

    /// Level of the only conflict between two sessions, if any.
    fn level(a: Session, b: Session) -> Option<Level> {
        let found = conflicts(vec![a, b]);
        assert!(found.len() < 2, "{found:?}");
        found.first().map(|c| c.level)
    }

    #[test]
    fn linked_worktrees_share_a_repository_and_never_a_tree() {
        let temp = Temp::new();
        let main = temp.repository("demo");
        let beside = create_worktree(&main, "beside", false).unwrap();
        // Claude Code puts its own worktrees inside the main one.
        test_git(&main, &["worktree", "add", "-q", "-b", "inside", "trees/inside"]);
        let inside = main.join("trees/inside/sub");
        std::fs::create_dir_all(&inside).unwrap();
        let found = conflicts(vec![editing("a", &main), editing("b", &beside), editing("c", &inside)]);
        let expected = [("a", "b"), ("a", "c"), ("b", "c")].map(|(a, b)| Conflict {
            level: Level::SameRepository,
            sessions: Pair::new(a, b),
            actions: vec![],
        });
        assert_eq!(found, expected);
    }

    #[test]
    fn a_tree_is_the_same_however_its_folder_is_written() {
        let temp = Temp::new();
        let root = temp.repository("demo");
        let link = temp.0.join("link");
        temp.junction(&link, &root);
        let upper = PathBuf::from(root.to_str().unwrap().to_ascii_uppercase());
        // The last one can have been deleted since the session was opened in it.
        for other in [root.clone(), root.join("sub"), upper, link.join("sub"), link.join("gone")] {
            let found = conflicts(vec![session("a", &root), session("b", &other)]);
            let expected = Conflict {
                level: Level::SameTree,
                sessions: Pair::new("a", "b"),
                actions: vec![Action::OpenWorktree, Action::IgnorePair],
            };
            assert_eq!(found, [expected], "{}", other.display());
        }
        std::fs::remove_dir(link).unwrap();
    }

    #[test]
    fn a_resolved_path_is_written_as_usual() {
        for (resolved, usual) in [
            (r"\\?\C:\a b\c", r"C:\a b\c"),
            (r"\\?\C:\", r"C:\"),
            (r"\\?\UNC\host\share\a", r"\\host\share\a"),
            (r"D:\a", r"D:\a"),
            // Without the prefix, Windows would drop the end of these names and find another folder.
            (r"\\?\C:\a.\b", r"\\?\C:\a.\b"),
            (r"\\?\UNC\host\share\a ", r"\\?\UNC\host\share\a "),
        ] {
            assert_eq!(plain(Path::new(resolved)).to_str(), Some(usual));
        }
    }

    #[test]
    fn a_folder_reached_through_a_link_belongs_where_it_really_is() {
        let temp = Temp::new();
        let (small, big) = (temp.repository("small"), temp.repository("big"));
        let shared = small.join("shared");
        temp.junction(&shared, &big.join("sub"));
        assert_eq!(level(session("a", &shared), session("b", &big)), Some(Level::SameTree));
        assert_eq!(level(session("a", &shared), session("b", &small)), None);

        let tree = create_worktree(&big, "tree", false).unwrap();
        let inside = big.join("inside");
        temp.junction(&inside, &tree);
        std::fs::create_dir(tree.join("deep")).unwrap();
        let inside = inside.join("deep");
        assert_eq!(level(session("a", &inside), session("b", &tree)), Some(Level::SameTree));
        assert_eq!(level(session("a", &inside), session("b", &big)), Some(Level::SameRepository));
    }

    #[test]
    fn an_overlap_is_possible_only_when_both_sessions_edit() {
        let temp = Temp::new();
        let root = temp.repository("demo");
        assert_eq!(level(session("a", &root), editing("b", &root)), Some(Level::SameTree));
        let found = conflicts(vec![editing("a", &root), editing("b", &root)]);
        assert_eq!(found[0].level, Level::PossibleOverlap, "each may edit another file");
        assert_eq!(found[0].actions, [Action::OpenWorktree, Action::IgnorePair]);
    }

    #[test]
    fn a_changed_file_is_no_proof_of_an_overlap() {
        let temp = Temp::new();
        let root = temp.repository("demo");
        std::fs::write(root.join("a.txt"), "two\n").unwrap();
        assert_eq!(level(session("a", &root), session("b", &root)), Some(Level::SameTree));
    }

    #[test]
    fn an_unreadable_repository_is_unknown_only_where_a_tree_could_be_shared() {
        let temp = Temp::new();
        let (outer, other) = (temp.repository("demo"), temp.repository("other"));
        let inner = outer.join("inner");
        std::fs::create_dir_all(inner.join(".git")).unwrap();
        let found = conflicts(vec![editing("a", &inner), editing("b", &inner)]);
        assert_eq!((found[0].level, &found[0].actions[..]), (Level::Unknown, &[Action::IgnorePair][..]));
        // Git passes over what it cannot read, and could find the repository around it.
        assert_eq!(level(session("a", &inner), session("b", &outer)), Some(Level::Unknown));
        assert_eq!(level(session("a", &outer), session("b", &inner)), Some(Level::Unknown));
        assert_eq!(level(session("a", &inner), session("b", &other)), None);
        // A repository that can be read is separate from the broken one around it.
        std::fs::rename(outer.join(".git/HEAD"), outer.join(".git/HEAD.old")).unwrap();
        let nested = temp.repository("demo/nested");
        assert_eq!(level(session("a", &outer), session("b", &nested)), None);
    }

    #[test]
    fn separate_repositories_and_plain_folders_have_no_conflict() {
        let temp = Temp::new();
        let (a, b, nested) = (temp.repository("a"), temp.repository("b"), temp.repository("a/nested"));
        let plain = temp.0.join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        assert_eq!(level(session("a", &a), session("b", &b)), None);
        assert_eq!(level(session("a", &a), session("b", &nested)), None);
        assert_eq!(level(session("a", &plain), session("b", &plain)), None);
    }

    #[test]
    fn a_worktree_is_not_proposed_where_orbit_cannot_create_one() {
        let temp = Temp::new();
        let (root, library) = (temp.repository("demo"), temp.repository("library"));
        let source = library.to_str().unwrap();
        test_git(&root, &["-c", "protocol.file.allow=always", "submodule", "--quiet", "add", source, "lib"]);
        let module = root.join("lib");
        assert!(create_worktree(&module, "x", true).is_err());
        let found = conflicts(vec![session("a", &module), session("b", &module), session("c", &root)]);
        let expected = Conflict {
            level: Level::SameTree,
            sessions: Pair::new("a", "b"),
            actions: vec![Action::IgnorePair],
        };
        assert_eq!(found, [expected]);
    }

    #[test]
    fn a_worktree_is_proposed_from_another_one_of_a_bare_repository() {
        let temp = Temp::new();
        let (source, bare, tree) = (temp.repository("demo"), temp.0.join("bare.git"), temp.0.join("tree"));
        test_git(&temp.0, &["clone", "-q", "--bare", source.to_str().unwrap(), "bare.git"]);
        test_git(&bare, &["worktree", "add", "-q", tree.to_str().unwrap()]);
        let found = conflicts(vec![session("a", &tree), session("b", &tree.join("sub"))]);
        assert_eq!(found[0].actions, [Action::OpenWorktree, Action::IgnorePair]);
        create_worktree(&tree, "x", true).unwrap();
    }

    #[test]
    fn stopped_sessions_and_ignored_pairs_are_left_out() {
        let temp = Temp::new();
        let root = temp.repository("demo");
        let stopped = Session { running: false, ..session("d", &root) };
        let sessions = vec![session("a", &root), session("b", &root), session("c", &root), stopped];
        let mut conflicts = Conflicts::default();
        // The order in which a pair was written does not matter.
        conflicts.update(sessions, &HashSet::from([Pair::new("b", "a")]));
        let pairs: Vec<_> = conflicts.all().iter().map(|c| c.sessions.ids()).collect();
        assert_eq!(pairs, [["a", "c"], ["b", "c"]]);
    }

    #[test]
    fn sessions_are_compared_again_only_after_a_change() {
        let temp = Temp::new();
        let (root, other) = (temp.repository("demo"), temp.repository("other"));
        let both = |editing| {
            vec![Session { editing, ..session("a", &root) }, Session { editing: true, ..session("b", &root) }]
        };
        let mut conflicts = Conflicts::default();
        let none = HashSet::new();
        assert!(conflicts.update(both(false), &none));
        assert!(!conflicts.update(both(false), &none), "nothing changed");
        assert!(conflicts.update(both(true), &none), "activity");
        assert_eq!(conflicts.all()[0].level, Level::PossibleOverlap);
        assert!(conflicts.update(vec![session("a", &other), session("b", &root)], &none), "folder");
        assert_eq!(conflicts.all(), []);
        assert!(conflicts.update(both(true), &none), "folder");
        assert!(conflicts.update(both(true), &HashSet::from([Pair::new("a", "b")])), "ignored pair");
        assert_eq!(conflicts.all(), []);
        assert!(conflicts.update(vec![], &none), "sessions");
    }

    #[test]
    fn the_cache_learns_where_a_folder_belongs() {
        struct Quiet;
        impl crate::terminal::Waker for Quiet {
            fn wake(&self, _: std::time::Duration) {}
        }
        let temp = Temp::new();
        let root = temp.repository("demo");
        let broken = temp.0.join("broken");
        std::fs::create_dir_all(broken.join(".git")).unwrap();
        let cache = crate::git::GitCache::new(std::sync::Arc::new(Quiet));
        let start = std::time::Instant::now();
        for dir in [root.join("sub"), broken] {
            while cache.place(&dir).is_none() {
                assert!(start.elapsed().as_secs() < 10, "{}", dir.display());
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert_eq!(cache.place(&dir), Place::of(&dir));
        }
    }

    fn news(id: &str, kinds: impl IntoIterator<Item = EventKind>) -> Batch {
        let report = |kind| Report {
            terminal: id.into(),
            event: Event {
                kind,
                confidence: Confidence::Reported,
                subagent: false,
                request: None,
                session: None,
                at: 0,
                at_ms: 0,
            },
        };
        Batch { reports: kinds.into_iter().map(report).collect(), lost: 0 }
    }

    fn tool(name: &str) -> EventKind {
        EventKind::ToolStarted(name.into())
    }

    #[test]
    fn a_session_edits_from_its_first_edit_to_the_end_of_the_turn() {
        use AgentState::*;
        let mut edits = Edits::default();
        edits.note(&news("a", [EventKind::PromptSubmitted, tool("Read"), tool("Bash")]));
        assert!(!edits.editing("a", Working), "a command is not known to edit");
        edits.note(&news("a", [tool("Edit"), tool("Read")]));
        for state in [Working, AwaitingPermission, AwaitingUserInput] {
            assert!(edits.editing("a", state), "{state:?}");
        }
        for state in [ResponseFinished, Idle, Ready, RateLimited, BlockingError, Disconnected, Unknown] {
            assert!(!edits.editing("a", state), "{state:?}");
        }
        assert!(!edits.editing("b", Working), "another session");
        edits.note(&news("a", [EventKind::PromptSubmitted]));
        assert!(!edits.editing("a", Working), "a new turn has edited nothing yet");
    }

    /// One session, from its hooks to the answer.
    struct Talk {
        tracker: Tracker,
        edits: Edits,
        at: u64,
    }

    impl Talk {
        fn new() -> Self {
            let mut talk = Self { tracker: Tracker::new(None, true, 0), edits: Edits::default(), at: 0 };
            talk.hear("SessionStart", |_| {});
            talk
        }

        /// Whether the session is editing after this event.
        fn hear(&mut self, event: &str, more: impl FnOnce(&mut HookEvent)) -> bool {
            self.at += 10_000_000;
            let mut e =
                HookEvent { event: event.into(), session: "s1".into(), at: self.at, ..Default::default() };
            more(&mut e);
            self.tracker.apply(&e, self.at / 10_000);
            let report = |event| Report { terminal: "a".into(), event };
            let reports = self.tracker.take_events().into_iter().map(report).collect();
            self.edits.note(&Batch { reports, lost: 0 });
            self.edits.editing("a", self.tracker.snapshot().state)
        }

        fn edit(&mut self) -> bool {
            self.hear("UserPromptSubmit", |_| {});
            self.hear("PreToolUse", |e| (e.tool, e.tool_use) = (Some("Edit".into()), Some("1".into())))
        }
    }

    #[test]
    fn a_question_after_the_turn_does_not_bring_its_edits_back() {
        for (end, reason) in [
            ("Stop", ""),
            ("Interrupt", ""),
            ("StopFailure", ""),
            ("SessionEnd", "clear"),
            ("SessionEnd", ""),
        ] {
            let mut talk = Talk::new();
            assert!(talk.edit());
            assert!(!talk.hear(end, |e| e.reason = Some(reason.into())), "{end} {reason}");
            if end == "SessionEnd" {
                talk.hear("SessionStart", |e| e.session = "s2".into());
            }
            let session = talk.tracker.snapshot().session.unwrap();
            let asked =
                |e: &mut HookEvent| (e.session, e.notification) = (session, Some("agent_needs_input".into()));
            assert!(!talk.hear("Notification", asked), "{end} {reason}");
            assert_eq!(talk.tracker.snapshot().state, AgentState::AwaitingUserInput, "{end} {reason}");
        }
    }

    #[test]
    fn a_turn_that_a_limit_stopped_goes_on_with_its_edits() {
        let mut talk = Talk::new();
        assert!(talk.edit());
        assert!(!talk.hear("StopFailure", |e| e.error = Some("rate_limit".into())));
        assert!(talk.hear("Notification", |e| e.notification = Some("quota_auto_resume_fired".into())));
    }

    #[test]
    fn lost_events_leave_no_session_editing() {
        let mut edits = Edits::default();
        edits.note(&news("a", [tool("Write")]));
        // The prompt that began another turn may be among the lost ones.
        edits.note(&Batch { lost: 1, ..news("b", [tool("Write")]) });
        assert!(!edits.editing("a", AgentState::Working));
        assert!(edits.editing("b", AgentState::Working));
    }
}
