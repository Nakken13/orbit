//! Token counts of Claude Code sessions, read from its transcripts once the user has turned it on.
//!
//! Best effort: the format of the transcripts is internal to Claude Code, and requests that it makes in the
//! background may be missing. Nothing here is a bill. One thread of low priority does all the reading.

pub mod date;
pub mod index;
pub mod transcript;

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::persist::{leftover_of, patiently, write_atomic};
use crate::terminal::Waker;

pub use index::{By, Group, Missing, Query, Sum, Usage};
use index::{Found, Index, Outcome};

/// In Orbit's data directory. It can be deleted at any time: the transcripts are then counted again.
pub const FILE: &str = "usage.json";

/// Settings block.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// Off: no transcript is opened, and what was counted is deleted.
    pub enabled: bool,
    /// Also the sessions that Orbit does not show.
    pub all_sessions: bool,
}

/// A session shown by Orbit.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Followed {
    /// Identifier of the conversation.
    pub session: String,
    /// Where its Claude Code keeps the transcripts. See `Locations::transcripts`.
    pub projects: PathBuf,
}

/// Sums for a list or a chart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Totals {
    pub groups: Vec<Group>,
    /// Day of the oldest answer in the transcripts that are still on this computer.
    pub oldest: Option<u32>,
    /// Sessions without reliable figures: their format is not known, or they could not be read. What was
    /// counted of them before is in the groups.
    pub unavailable: usize,
    /// Lines that could not be read, in all sessions.
    pub skipped: u64,
    /// False until every transcript was read once, after a failure to list them, and when usage is off.
    pub complete: bool,
}

#[derive(Clone, Copy)]
struct Pace {
    /// Wait before reading, so that Claude Code has written the lines of an event, and others come along.
    look: Duration,
    /// Wait before saving. A crash only causes the lines of this time to be read again.
    save: Duration,
}

const PACE: Pace = Pace { look: Duration::from_secs(2), save: Duration::from_secs(60) };

/// Nothing here waits for the disk, except the drop: it waits for the work in progress and for the last save.
pub struct Reader {
    orders: Sender<Order>,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct Shared {
    /// Sessions followed and read at least once.
    views: Mutex<HashMap<String, Result<Usage, Missing>>>,
    problem: Mutex<Option<String>>,
    opened: AtomicU64,
}

enum Order {
    Configure(Preferences),
    Follow(Vec<Followed>),
    Look(String),
    Scan,
    Ask(Query, Sender<Totals>),
    Close,
}

impl Usage {
    /// Percentage of the context window in use. Claude Code shows another one: it leaves out the output,
    /// and may divide by the smaller size at which it compacts.
    pub fn occupancy(&self, window: Option<u64>) -> Option<u8> {
        let (used, window) = (self.context?, window.filter(|w| *w > 0)?);
        Some((used.saturating_mul(100) / window).min(100) as u8)
    }
}

impl Reader {
    /// `dir` is Orbit's data directory, `projects` the folder of the transcripts for `all_sessions`.
    pub fn start(
        dir: &Path,
        projects: &Path,
        preferences: Preferences,
        followed: Vec<Followed>,
        waker: Arc<dyn Waker>,
    ) -> io::Result<Self> {
        Self::paced(dir, projects, preferences, followed, waker, PACE)
    }

    fn paced(
        dir: &Path,
        projects: &Path,
        preferences: Preferences,
        followed: Vec<Followed>,
        waker: Arc<dyn Waker>,
        pace: Pace,
    ) -> io::Result<Self> {
        let (orders, received) = channel();
        let shared = Arc::new(Shared::default());
        let worker = Worker::new(dir, projects, followed, shared.clone(), waker, pace);
        let thread = std::thread::Builder::new().name("orbit-usage".into()).stack_size(256 * 1024);
        let worker = thread.spawn(move || worker.run(preferences, &received))?;
        Ok(Self { orders, shared, worker: Some(worker) })
    }

    pub fn configure(&self, preferences: Preferences) {
        self.order(Order::Configure(preferences));
    }

    /// The sessions that Orbit shows. They replace those given before, which are forgotten unless all sessions
    /// are wanted.
    pub fn follow(&self, sessions: Vec<Followed>) {
        self.order(Order::Follow(sessions));
    }

    /// Something happened in this session, so its transcript has grown or is about to.
    pub fn look(&self, session: &str) {
        self.order(Order::Look(session.to_owned()));
    }

    /// Looks for new transcripts, and for those that are gone.
    pub fn scan(&self) {
        self.order(Order::Scan);
    }

    /// The answer wakes the interface. It comes from what is counted already, without reading.
    pub fn ask(&self, query: Query) -> Receiver<Totals> {
        let (sender, answer) = channel();
        self.order(Order::Ask(query, sender));
        answer
    }

    /// `None` for a session that is not followed or not read yet, and when usage is off.
    pub fn view(&self, session: &str) -> Option<Result<Usage, Missing>> {
        self.shared.views.lock().get(session).cloned()
    }

    /// Number of times that a transcript was opened.
    pub fn opened(&self) -> u64 {
        self.shared.opened.load(Ordering::Relaxed)
    }

    /// The last failure, for the user to read, given once.
    pub fn take_problem(&self) -> Option<String> {
        self.shared.problem.lock().take()
    }

    fn order(&self, order: Order) {
        // Fails only when the thread is gone, and then there is nothing left to do.
        let _ = self.orders.send(order);
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.order(Order::Close);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Worker {
    path: PathBuf,
    projects: PathBuf,
    pace: Pace,
    preferences: Preferences,
    index: Index,
    /// Sorted.
    followed: Vec<Followed>,
    state: State,
    shared: Arc<Shared>,
    waker: Arc<dyn Waker>,
}

/// Where the work is. Nothing of it stays when usage is turned off.
#[derive(Default)]
struct State {
    /// Transcripts of the last list, by session. The same session can be in two projects.
    places: HashMap<String, Vec<PathBuf>>,
    /// Read one by one, so that orders do not wait for all of them.
    todo: VecDeque<Found>,
    /// Sessions where something happened.
    due: BTreeSet<String>,
    look_at: Option<Instant>,
    /// Set when there is something to save.
    save_at: Option<Instant>,
    /// The last list misses a folder, and the user knows.
    unlisted: bool,
    /// The last attempt to save failed, and the user knows.
    unsaved: bool,
    /// See [`Totals`].
    complete: bool,
}

impl Worker {
    fn new(
        dir: &Path,
        projects: &Path,
        mut followed: Vec<Followed>,
        shared: Arc<Shared>,
        waker: Arc<dyn Waker>,
        pace: Pace,
    ) -> Self {
        followed.sort();
        let (path, projects, index) = (dir.join(FILE), projects.to_owned(), Index::new(date::local_day));
        let (preferences, state) = Default::default();
        Self { path, projects, pace, preferences, index, followed, state, shared, waker }
    }

    fn run(mut self, preferences: Preferences, orders: &Receiver<Order>) {
        lower_priority();
        self.configure(preferences);
        loop {
            if self.index.take_changed() {
                self.save_later();
            }
            let next = if self.state.todo.is_empty() {
                [self.state.look_at, self.state.save_at].into_iter().flatten().min()
            } else {
                Some(Instant::now())
            };
            let order = match next {
                Some(at) => orders.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => orders.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match order {
                Ok(Order::Configure(preferences)) => self.configure(preferences),
                Ok(Order::Follow(sessions)) => self.follow(sessions),
                Ok(Order::Look(session)) => {
                    if self.preferences.enabled && self.is_followed(&session) {
                        self.state.due.insert(session);
                        self.state.look_at.get_or_insert_with(|| Instant::now() + self.pace.look);
                    }
                }
                Ok(Order::Scan) => self.scan(),
                Ok(Order::Ask(query, sender)) => {
                    let (groups, oldest) = (self.index.groups(&query), self.index.oldest());
                    let (unavailable, skipped) = self.index.gaps();
                    let complete = self.state.complete;
                    // Fails when nobody waits for it any more.
                    let _ = sender.send(Totals { groups, oldest, unavailable, skipped, complete });
                    self.waker.wake(Duration::ZERO);
                }
                Err(RecvTimeoutError::Timeout) => self.work(),
                Ok(Order::Close) | Err(RecvTimeoutError::Disconnected) => {
                    if self.state.save_at.is_some() {
                        self.save();
                    }
                    return;
                }
            }
        }
    }

    fn configure(&mut self, preferences: Preferences) {
        let before = std::mem::replace(&mut self.preferences, preferences);
        if !self.preferences.enabled {
            self.forget();
        } else if before != self.preferences {
            if !before.enabled {
                let stored = patiently(|| std::fs::read(&self.path)).unwrap_or_default();
                self.index = Index::decode(&stored, date::local_day);
            }
            self.scan();
        }
    }

    /// Leaves nothing of what was counted.
    fn forget(&mut self) {
        self.index = Index::new(date::local_day);
        self.state = State::default();
        self.shared.views.lock().clear();
        match delete(&self.path) {
            Err(e) => self.tell(format!("The token counts could not be deleted: {e}")),
            Ok(()) => self.waker.wake(Duration::ZERO),
        }
    }

    fn follow(&mut self, mut sessions: Vec<Followed>) {
        sessions.sort();
        if sessions == self.followed {
            return;
        }
        let folders = self.folders();
        self.followed = sessions;
        self.shared.views.lock().retain(|id, _| self.is_followed(id));
        if self.preferences == (Preferences { enabled: true, all_sessions: true })
            && folders == self.folders()
        {
            // They are listed already, except the new ones.
            self.state.due = self.followed.iter().map(|f| f.session.clone()).collect();
            self.look();
        } else {
            self.scan();
        }
    }

    fn is_followed(&self, session: &str) -> bool {
        self.followed.iter().any(|f| f.session == session)
    }

    /// Where the transcripts are.
    fn folders(&self) -> BTreeSet<PathBuf> {
        self.followed.iter().map(|f| &f.projects).chain([&self.projects]).cloned().collect()
    }

    /// One step: a file, or what is due.
    fn work(&mut self) {
        if let Some(found) = self.state.todo.pop_front() {
            self.read(&found);
            return;
        }
        let now = Instant::now();
        if self.state.look_at.take_if(|at| *at <= now).is_some() {
            self.look();
        }
        if self.state.save_at.take_if(|at| *at <= now).is_some() {
            self.save();
        }
    }

    /// Lists the transcripts of all the sessions that are wanted, and forgets the others.
    fn scan(&mut self) {
        if !self.preferences.enabled {
            return;
        }
        let folders = Vec::from_iter(self.folders());
        let all = self.preferences.all_sessions;
        let wanted = |id: &str| all || self.followed.iter().any(|f| f.session == id);
        let (found, error) = self.index.list(&folders, wanted);
        self.state.places.clear();
        for f in found.iter().filter(|f| f.is_main()) {
            self.state.places.entry(f.session.clone()).or_default().push(f.path.clone());
        }
        self.state.todo = found.into();
        self.state.complete = false;
        let told = std::mem::replace(&mut self.state.unlisted, error.is_some());
        if let Some(e) = error.filter(|_| !told) {
            self.tell(format!("Some Claude Code transcripts could not be listed: {e}"));
        }
        if self.state.todo.is_empty() {
            self.finish();
        }
    }

    /// Reads what was added to the sessions where something happened.
    fn look(&mut self) {
        for session in std::mem::take(&mut self.state.due) {
            let places = self.state.places.get(&session);
            let files = |path: &PathBuf| index::files_of(path, &session);
            let found: Vec<_> = places.into_iter().flatten().flat_map(files).collect();
            let is_new =
                || self.followed.iter().any(|f| f.session == session && index::exists(&f.projects, &session));
            if found.is_empty() && (places.is_some() || is_new()) {
                return self.scan();
            }
            self.state.todo.extend(found);
        }
        if self.state.todo.is_empty() {
            self.finish();
        }
    }

    fn read(&mut self, found: &Found) {
        let opened = self.index.opened();
        let outcome = self.index.read(found);
        self.shared.opened.fetch_add(self.index.opened() - opened, Ordering::Relaxed);
        if matches!(outcome, Ok(Outcome::Restart)) {
            self.scan();
        } else if self.state.todo.is_empty() {
            self.finish();
        }
    }

    /// After the last file, so that a session is never shown with a part of its figures.
    fn finish(&mut self) {
        let complete = !self.state.unlisted;
        let mut news = std::mem::replace(&mut self.state.complete, complete) != complete;
        for Followed { session, .. } in &self.followed {
            news |= self.show(session);
        }
        if news {
            self.waker.wake(Duration::ZERO);
        }
    }

    /// Whether there was something new.
    fn show(&self, session: &str) -> bool {
        let view = match self.index.usage(session) {
            // It may be in the folder that could not be listed.
            Err(Missing::NoTranscript) if self.state.unlisted => Err(Missing::Unreadable),
            view => view,
        };
        // Made before the lock, which the interface takes too.
        let (id, new) = (session.to_owned(), view.clone());
        let before = self.shared.views.lock().insert(id, new);
        before != Some(view)
    }

    fn save_later(&mut self) {
        self.state.save_at.get_or_insert_with(|| Instant::now() + self.pace.save);
    }

    fn save(&mut self) {
        let result = self.index.encode().map_err(io::Error::from);
        let result = result.and_then(|bytes| patiently(|| write_atomic(&self.path, &bytes)));
        let told = std::mem::replace(&mut self.state.unsaved, result.is_err());
        if let Err(e) = result {
            self.save_later();
            if !told {
                self.tell(format!("The token counts could not be saved: {e}"));
            }
        }
    }

    fn tell(&self, problem: String) {
        *self.shared.problem.lock() = Some(problem);
        self.waker.wake(Duration::ZERO);
    }
}

/// Deletes the file, and the copies of it that a crash left while it was replaced.
fn delete(path: &Path) -> io::Result<()> {
    let mut result = Ok(());
    for entry in index::entries(path.parent().unwrap_or(path))? {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == FILE || leftover_of(&name) == Some(FILE) {
            result = patiently(|| std::fs::remove_file(entry.path())).and(result);
        }
    }
    result
}

/// The reading must not slow down the sessions themselves.
fn lower_priority() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST,
    };
    // SAFETY: the pseudo handle of this thread is always valid. A refusal leaves the normal priority.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST) };
}

#[cfg(test)]
mod tests {
    use super::index::tests::{Projects, answer, id};
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[derive(Default)]
    struct Wakes(AtomicUsize);

    impl Waker for Wakes {
        fn wake(&self, _: Duration) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// Transcripts, and the data directory of Orbit in the same folder.
    struct Run {
        projects: Projects,
        wakes: Arc<Wakes>,
    }

    impl Run {
        fn new() -> Self {
            Self { projects: Projects::new(), wakes: Arc::default() }
        }

        fn data(&self) -> PathBuf {
            self.projects.0.join("data")
        }

        fn stored(&self) -> PathBuf {
            self.data().join(FILE)
        }

        fn followed(&self, sessions: &[u32]) -> Vec<Followed> {
            let followed = |n: &u32| Followed { session: id(*n), projects: self.projects.0.clone() };
            sessions.iter().map(followed).collect()
        }

        fn start(&self, preferences: Preferences, sessions: &[u32]) -> Reader {
            self.start_with(preferences, self.followed(sessions))
        }

        fn start_with(&self, preferences: Preferences, followed: Vec<Followed>) -> Reader {
            let pace = Pace { look: Duration::from_millis(20), save: Duration::from_millis(50) };
            let (dir, projects, waker) = (self.data(), &self.projects.0, self.wakes.clone());
            Reader::paced(&dir, projects, preferences, followed, waker, pace).unwrap()
        }

        fn follow(&self, reader: &Reader, sessions: &[u32]) {
            reader.follow(self.followed(sessions));
        }

        fn saved(&self) -> String {
            std::fs::read_to_string(self.stored()).unwrap_or_default()
        }
    }

    fn soon<T>(mut f: impl FnMut() -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            if let Some(found) = f() {
                return found;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "nothing happened");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits until a session has this many output tokens.
    fn output(reader: &Reader, session: u32, tokens: u64) {
        soon(|| {
            let view = reader.view(&id(session))?;
            (view.ok()?.main.tokens.output == tokens).then_some(())
        });
    }

    const OFF: Preferences = Preferences { enabled: false, all_sessions: true };
    const SHOWN: Preferences = Preferences { enabled: true, all_sessions: false };
    const ALL: Preferences = Preferences { enabled: true, all_sessions: true };

    fn ask(reader: &Reader) -> Totals {
        reader.ask(Query { by: By::Session, from: None, to: None }).recv().unwrap()
    }

    fn sessions(reader: &Reader) -> Vec<String> {
        let totals = soon(|| Some(ask(reader)).filter(|t| t.complete));
        totals.groups.into_iter().filter_map(|g| g.key).collect()
    }

    #[test]
    fn nothing_is_read_or_kept_unless_the_user_turned_it_on() {
        assert_eq!(serde_json::from_str::<Preferences>("{}").unwrap(), Preferences::default());
        assert!(!Preferences::default().enabled && !Preferences::default().all_sessions);
        let run = Run::new();
        run.projects.write(&id(1), &answer("a", 1));
        let reader = run.start(OFF, &[1]);
        run.follow(&reader, &[]);
        run.follow(&reader, &[1]);
        reader.look(&id(1));
        reader.scan();
        std::thread::sleep(Duration::from_millis(100));
        let totals = ask(&reader);
        assert_eq!((totals.groups, totals.complete), (Vec::new(), false));
        assert_eq!((reader.opened(), reader.view(&id(1))), (0, None));
        drop(reader);
        assert!(!run.stored().exists());
    }

    #[test]
    fn a_session_shown_by_orbit_is_counted_and_the_others_are_left_alone() {
        let run = Run::new();
        run.projects.write(&id(1), &answer("a", 1));
        run.projects.write(&id(2), &answer("b", 2));
        let reader = run.start(SHOWN, &[1]);
        output(&reader, 1, 1);
        let wakes = run.wakes.0.load(Ordering::SeqCst);
        assert!(wakes > 0);
        run.projects.append(&id(1), &answer("c", 4));
        reader.look(&id(1));
        output(&reader, 1, 5);
        assert!(run.wakes.0.load(Ordering::SeqCst) > wakes);
        assert_eq!((sessions(&reader), reader.opened()), (vec![id(1)], 2));
        // Without a transcript of its own yet.
        run.follow(&reader, &[2, 3]);
        output(&reader, 2, 2);
        soon(|| (reader.view(&id(3)) == Some(Err(Missing::NoTranscript))).then_some(()));
        assert_eq!((sessions(&reader), reader.view(&id(1))), (vec![id(2)], None));
    }

    #[test]
    fn a_transcript_that_does_not_exist_yet_is_found_later() {
        let run = Run::new();
        let reader = run.start(SHOWN, &[1]);
        assert_eq!(soon(|| reader.view(&id(1))), Err(Missing::NoTranscript));
        run.projects.write(&id(1), &answer("a", 1));
        reader.look(&id(1));
        output(&reader, 1, 1);
        // Another conversation under the same name.
        run.projects.write(&id(1), &(answer("b", 2) + &answer("c", 4)));
        reader.look(&id(1));
        output(&reader, 1, 6);
        std::fs::remove_file(run.projects.path(&id(1))).unwrap();
        reader.look(&id(1));
        soon(|| (reader.view(&id(1)) == Some(Err(Missing::NoTranscript))).then_some(()));
    }

    #[test]
    fn all_sessions_are_counted_when_the_user_asks_for_them() {
        let run = Run::new();
        run.projects.write(&id(1), &answer("a", 1));
        run.projects.write(&id(2), &answer("b", 2));
        let reader = run.start(ALL, &[]);
        assert_eq!(sessions(&reader), [id(1), id(2)]);
        run.projects.write(&id(3), &answer("c", 4));
        reader.scan();
        soon(|| (sessions(&reader).len() == 3).then_some(()));
        run.follow(&reader, &[2]);
        output(&reader, 2, 2);
        reader.configure(SHOWN);
        assert_eq!(sessions(&reader), [id(2)]);
        reader.configure(ALL);
        assert_eq!(sessions(&reader).len(), 3);
    }

    #[test]
    fn sessions_that_are_not_wanted_any_more_leave_the_disk_and_do_not_come_back() {
        let run = Run::new();
        run.projects.write(&id(1), &answer("a", 1));
        run.projects.write(&id(2), &answer("b", 2));
        let reader = run.start(ALL, &[]);
        soon(|| (run.saved().contains(&id(1)) && run.saved().contains(&id(2))).then_some(()));
        let before = run.saved();
        // Nothing is left to read.
        reader.configure(SHOWN);
        soon(|| (run.stored().exists() && !run.saved().contains(&id(1))).then_some(()));
        drop(reader);
        assert!(!run.saved().contains(&id(1)) && !run.saved().contains(&id(2)));
        // As if Orbit had stopped before it could save.
        std::fs::write(run.stored(), before).unwrap();
        let reader = run.start(SHOWN, &[2]);
        assert_eq!((sessions(&reader), reader.opened()), (vec![id(2)], 0));
        drop(reader);
        assert!(!run.saved().contains(&id(1)) && run.saved().contains(&id(2)));
    }

    #[test]
    fn figures_go_from_the_disk_with_their_transcript() {
        let run = Run::new();
        run.projects.write(&id(1), &answer("a", 1));
        run.projects.write(&id(2), &answer("b", 2));
        drop(run.start(ALL, &[]));
        let reader = run.start(ALL, &[]);
        assert_eq!(sessions(&reader).len(), 2);
        std::fs::remove_file(run.projects.path(&id(1))).unwrap();
        reader.scan();
        drop(reader);
        assert!(!run.saved().contains(&id(1)) && run.saved().contains(&id(2)));
    }

    #[test]
    fn a_new_start_reads_nothing_again_not_even_from_another_folder_of_claude_code() {
        let (run, other) = (Run::new(), Projects::new());
        run.projects.write(&id(1), &answer("a", 1));
        other.write(&id(2), &answer("b", 2));
        let mut followed = run.followed(&[1, 2]);
        followed[1].projects.clone_from(&other.0);
        assert_eq!(sessions(&run.start_with(SHOWN, followed.clone())), [id(1), id(2)]);
        let reader = run.start_with(SHOWN, followed.clone());
        output(&reader, 2, 2);
        assert_eq!((sessions(&reader), reader.opened()), (vec![id(1), id(2)], 0));
        drop(reader);
        std::fs::remove_file(run.stored()).unwrap();
        let reader = run.start_with(SHOWN, followed);
        assert_eq!((sessions(&reader), reader.opened()), (vec![id(1), id(2)], 2));
    }

    #[test]
    fn totals_say_what_they_leave_out() {
        let run = Run::new();
        run.projects.write(&id(1), &(answer("a", 1) + "not JSON\n"));
        run.projects
            .write(&id(2), &(answer("b", 2) + &answer("c", 4).replace("output_tokens", "tokens_out")));
        let reader = run.start(ALL, &[]);
        let first = ask(&reader);
        assert!(!first.complete || first.groups.len() == 2);
        assert_eq!(sessions(&reader).len(), 2);
        let totals = ask(&reader);
        assert_eq!((totals.unavailable, totals.skipped), (1, 2));
    }

    #[test]
    fn a_failure_to_list_the_transcripts_is_not_shown_as_no_usage() {
        let mut run = Run::new();
        let folder = run.projects.0.clone();
        run.projects.0 = folder.join("a file");
        std::fs::write(&run.projects.0, "").unwrap();
        let reader = Reader::paced(
            &folder.join("data"),
            &run.projects.0,
            SHOWN,
            run.followed(&[1]),
            run.wakes.clone(),
            PACE,
        );
        let reader = reader.unwrap();
        let problem = soon(|| reader.take_problem());
        run.projects.0 = folder;
        assert!(problem.starts_with("Some Claude Code transcripts could not be listed"), "{problem}");
        assert_eq!(soon(|| reader.view(&id(1))), Err(Missing::Unreadable));
        assert!(!ask(&reader).complete);
        reader.scan();
        ask(&reader);
        assert_eq!(reader.take_problem(), None, "told twice");
    }

    #[test]
    fn only_the_session_where_something_happened_is_read() {
        let run = Run::new();
        run.projects.write(&id(1), &answer("a", 1));
        run.projects.write(&id(2), &answer("b", 2));
        let reader = run.start(SHOWN, &[1, 2]);
        output(&reader, 2, 2);
        run.projects.append(&id(1), &answer("c", 4));
        run.projects.append(&id(2), &answer("d", 8));
        reader.look(&id(1));
        output(&reader, 1, 5);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(reader.opened(), 3);
        reader.look(&id(2));
        output(&reader, 2, 10);
    }

    #[test]
    fn figures_are_not_shown_before_the_subagents_are_read() {
        use std::os::windows::fs::OpenOptionsExt;
        let run = Run::new();
        let sub = format!("{}/subagents/agent-1", id(1));
        run.projects.write(&id(1), &answer("a", 1));
        run.projects.write(&sub, &answer("b", 2));
        // It takes a while to give up a file in use.
        let alone = std::fs::File::options().read(true).share_mode(0).open(run.projects.path(&sub)).unwrap();
        let reader = run.start(SHOWN, &[1]);
        assert_eq!(soon(|| reader.view(&id(1))), Err(Missing::Unreadable));
        drop(alone);
        reader.look(&id(1));
        output(&reader, 1, 3);
    }

    #[test]
    fn turning_it_off_deletes_what_was_counted() {
        let run = Run::new();
        run.projects.write(&id(1), &answer("a", 1));
        let reader = run.start(ALL, &[1]);
        output(&reader, 1, 1);
        soon(|| run.stored().exists().then_some(()));
        // Left by a crash while the file was replaced, and a file that is not ours.
        let (copy, other) =
            (run.data().join("usage.json.4321.tmp"), run.data().join("settings.json.4321.tmp"));
        std::fs::write(&copy, "{}").unwrap();
        std::fs::write(&other, "{}").unwrap();
        reader.configure(OFF);
        assert_eq!(ask(&reader).groups, []);
        assert_eq!((reader.view(&id(1)), run.stored().exists()), (None, false));
        assert_eq!((copy.exists(), other.exists()), (false, true));
        let opened = reader.opened();
        run.projects.append(&id(1), &answer("b", 2));
        reader.look(&id(1));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(reader.opened(), opened);
        reader.configure(ALL);
        output(&reader, 1, 3);
        drop(reader);
        // Turned off while Orbit was closed.
        assert!(run.stored().exists());
        drop(run.start(OFF, &[1]));
        assert!(!run.stored().exists());
    }

    #[test]
    fn a_failure_to_save_is_told_once_and_tried_again() {
        let run = Run::new();
        run.projects.write(&id(1), &answer("a", 1));
        // A folder in the place of the file.
        std::fs::create_dir_all(run.stored().join("folder")).unwrap();
        let reader = run.start(ALL, &[]);
        let problem = soon(|| reader.take_problem());
        assert!(problem.starts_with("The token counts could not be saved"), "{problem}");
        assert_eq!(sessions(&reader), [id(1)]);
        // Longer than several attempts with their repetitions.
        std::thread::sleep(Duration::from_secs(3));
        assert_eq!(reader.take_problem(), None);
        std::fs::remove_dir_all(run.stored()).unwrap();
        soon(|| run.saved().contains(&id(1)).then_some(()));
    }

    #[test]
    fn the_share_of_the_context_needs_the_size_of_the_window() {
        let usage = Usage { context: Some(50_000), ..Usage::default() };
        assert_eq!(usage.occupancy(Some(200_000)), Some(25));
        assert_eq!(usage.occupancy(None), None);
        assert_eq!(usage.occupancy(Some(0)), None);
        assert_eq!(Usage::default().occupancy(Some(200_000)), None);
    }

    /// `cargo test --release --lib usage:: -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, valid only in a release build on a quiet machine"]
    fn fifteen_active_sessions_stay_within_one_percent_of_a_processor() {
        let run = Run::new();
        // As many answers as the owner's computer had in 30 days, in 1500 sessions. The active ones have four
        // subagents that are finished.
        let answers =
            |name: &str| -> String { (0..26).map(|n| answer(&format!("{name}-{n}"), 100)).collect() };
        for session in 0..1500 {
            run.projects.write(&id(session), &answers(&id(session)));
        }
        let active: Vec<_> = (0..15).collect();
        for session in &active {
            for n in 0..4 {
                let name = format!("{}/subagents/agent-{n}", id(*session));
                run.projects.write(&name, &answers(&name));
            }
        }
        let started = || {
            let (followed, waker) = (run.followed(&active), run.wakes.clone());
            let mut worker = Worker::new(&run.data(), &run.projects.0, followed, Arc::default(), waker, PACE);
            let start = Instant::now();
            worker.configure(ALL);
            read_all(&mut worker);
            (start.elapsed(), worker)
        };
        fn read_all(worker: &mut Worker) {
            while !worker.state.todo.is_empty() {
                worker.work();
            }
        }
        let (first, mut worker) = started();
        worker.save();
        let (second, mut worker) = started();
        assert_eq!(worker.index.opened(), 0);
        println!("first count of 1560 files: {first:?}, start with nothing new: {second:?}");

        // In 2 s, each active session gets two answers in three lines and a result of 100 KB.
        let result =
            format!("{{\"type\":\"user\",\"message\":{{\"content\":\"{}\"}}}}\n", "x".repeat(100_000));
        let mut looks = Vec::new();
        for turn in 0..30 {
            for session in &active {
                let line = |n| answer(&format!("new-{turn}-{session}-{n}"), 100).repeat(3);
                run.projects.append(&id(*session), &(line(0) + &result + &line(1)));
            }
            let start = Instant::now();
            worker.state.due = active.iter().map(|n| id(*n)).collect();
            worker.look();
            read_all(&mut worker);
            looks.push(start.elapsed());
        }
        assert_eq!(worker.index.opened(), 15 * 30);
        looks.sort();
        let start = Instant::now();
        worker.save();
        let (look, save) = (looks[15], start.elapsed());
        let share =
            look.as_secs_f64() / PACE.look.as_secs_f64() + save.as_secs_f64() / PACE.save.as_secs_f64();
        let size = std::fs::metadata(run.stored()).unwrap().len();
        println!("look: median {look:?}, worst {:?}; save: {save:?}, {size} bytes", looks[29]);
        println!("share of one processor: {:.2}%", share * 100.0);
        assert!(share < 0.01);
    }
}
