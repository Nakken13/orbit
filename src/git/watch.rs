//! Answers about repositories, kept up to date for what is on screen.
//!
//! One thread asks Git, only for the [`View`]s that exist. Without any, it sleeps until the next one.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_FAILED, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_SIZE,
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};

use super::folder::real_folder;
use super::query::{self, Branch, Change, Changes, Commit, Diff, Listing};
use super::{Error, git_dirs, root_of};
use crate::platform::{Handle, wide};
use crate::terminal::Waker;

/// The same question is never asked again sooner than this after its answer.
const FLOOR: Duration = Duration::from_secs(2);
/// Pause between a change and the question that follows it.
const SETTLE: Duration = Duration::from_millis(100);

/// A question about the repository that contains a folder. Views share an answer when their folders are
/// written alike: prefer the root of the working tree.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Query {
    Changes(PathBuf),
    Diff(PathBuf, Change),
    Log(PathBuf),
    Branches(PathBuf),
}

impl Query {
    fn dir(&self) -> &Path {
        match self {
            Self::Changes(dir) | Self::Diff(dir, _) | Self::Log(dir) | Self::Branches(dir) => dir,
        }
    }

    fn ask(&self) -> Result<Answer, Error> {
        match self {
            Self::Changes(dir) => query::changes(dir).map(Answer::Changes),
            Self::Diff(dir, change) => query::diff(dir, change).map(Answer::Diff),
            Self::Log(dir) => query::log(dir).map(Answer::Log),
            Self::Branches(dir) => query::branches(dir).map(Answer::Branches),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Changes(Changes),
    Diff(Diff),
    Log(Listing<Commit>),
    Branches(Listing<Branch>),
}

#[derive(Debug)]
pub struct Reading {
    /// When Git answered.
    pub at: Instant,
    pub result: Result<Answer, Error>,
}

struct Slot {
    query: Query,
    /// Rank of a request that was not served yet. The highest goes first.
    wanted: Option<u64>,
    reading: Option<Arc<Reading>>,
    /// Shortest time between two answers, when longer than for everyone.
    every: Duration,
}

impl Slot {
    /// When the question may be asked again.
    fn due(&self) -> Option<Instant> {
        self.reading.as_ref().map(|r| r.at + self.every)
    }
}

#[derive(Default)]
struct State {
    slots: HashMap<u64, Slot>,
    /// Answers younger than the shortest interval, whose questions must wait.
    recent: HashMap<Query, Arc<Reading>>,
    /// Source of ranks and of slot names.
    counter: u64,
    closed: bool,
}

impl State {
    fn count(&mut self) -> u64 {
        self.counter += 1;
        self.counter
    }

    /// Gives a view its question, and an answer if one was just read.
    fn put(&mut self, id: u64, query: Query, every: Duration) {
        let wanted = Some(self.count());
        let reading = self.recent.get(&query).cloned();
        self.slots.insert(id, Slot { query, wanted, reading, every });
    }

    /// Asks again for every view of a folder, except those of one question.
    fn want(&mut self, dir: &Path, except: Option<&Query>) {
        let rank = self.count();
        for slot in self.slots.values_mut().filter(|s| s.query.dir() == dir && Some(&s.query) != except) {
            slot.wanted.get_or_insert(rank);
        }
    }

    /// Takes the latest request that may be asked now, for every view that shares it. Without any, tells
    /// when to look again.
    fn take(&mut self, floor: Duration) -> Result<Query, Option<Instant>> {
        let now = Instant::now();
        self.recent.retain(|_, r| r.at + floor > now);
        let waiting = || self.slots.values().filter(|s| s.wanted.is_some());
        let ready = waiting()
            .filter(|s| !self.recent.contains_key(&s.query) && s.due().is_none_or(|due| due <= now))
            .max_by_key(|s| s.wanted);
        let Some(query) = ready.map(|s| s.query.clone()) else {
            let recent = self.recent.values().map(|r| r.at + floor);
            return Err(recent.chain(waiting().filter_map(Slot::due)).filter(|t| *t > now).min());
        };
        for slot in self.slots.values_mut().filter(|s| s.query == query) {
            slot.wanted = None;
        }
        Ok(query)
    }
}

struct Shared {
    state: Mutex<State>,
    /// Set when the state changed.
    signal: Handle,
}

impl Shared {
    fn notify(&self) {
        // SAFETY: the event is owned and open.
        unsafe { SetEvent(self.signal.raw()) };
    }

    /// Stores an answer. Returns whether a view shows something new.
    fn store(&self, query: Query, result: Result<Answer, Error>) -> bool {
        // Long answers are compared without the lock, which the interface may want.
        let shown = |s: &Slot| (s.query == query).then(|| s.reading.clone());
        let before: Vec<_> = self.state.lock().slots.values().filter_map(shown).collect();
        let mut news = before.iter().flatten().any(|r| r.result != result);
        let reading = Arc::new(Reading { at: Instant::now(), result });
        let mut state = self.state.lock();
        for slot in state.slots.values_mut().filter(|s| s.query == query) {
            news |= slot.reading.replace(reading.clone()).is_none();
        }
        state.recent.insert(query, reading);
        news
    }
}

/// Tells when something changes in the Git directory of a repository. While it exists, Windows refuses
/// to rename the folders above.
struct Watch {
    handle: HANDLE,
    /// Watched directory, and whether everything below it counts.
    target: (PathBuf, bool),
}

impl Watch {
    fn new(target: (PathBuf, bool)) -> Option<Self> {
        // Dates alone do not count: Git renews that of a shared index each time it reads it. Whatever Git
        // really changes is a new file or has a new size.
        let sizes = if target.1 { FILE_NOTIFY_CHANGE_SIZE } else { 0 };
        let events = FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_FILE_NAME | sizes;
        // SAFETY: the path is null-terminated and outlives the call.
        let handle =
            unsafe { FindFirstChangeNotificationW(wide(&target.0).as_ptr(), target.1 as i32, events) };
        (!handle.is_null() && handle != INVALID_HANDLE_VALUE).then_some(Self { handle, target })
    }

    /// The shared Git directory. Without a repository, the place where one, or the folder itself, would appear.
    fn target(dir: &Path) -> (PathBuf, bool) {
        let dir = &real_folder(dir).unwrap_or_else(|| dir.to_owned());
        let root = root_of(dir);
        if let Some((_, common)) = root.and_then(git_dirs) {
            return (common, true);
        }
        let unfinished = root.map(|r| r.join(".git"));
        match unfinished.filter(|d| std::fs::symlink_metadata(d).is_ok_and(|m| m.is_dir())) {
            Some(git) => (git, true),
            None => (dir.ancestors().find(|a| a.is_dir()).unwrap_or(dir).to_owned(), false),
        }
    }

    /// Forgets the changes so far and returns whether there were any. `None` when the directory is gone.
    fn forget(&self) -> Option<bool> {
        let mut heard = false;
        // Windows may keep a second notice for what happened since the first. More than that is new.
        for _ in 0..3 {
            // SAFETY: the handle is owned and open.
            if unsafe { WaitForSingleObject(self.handle, 0) } != WAIT_OBJECT_0 {
                break;
            }
            heard = true;
            // SAFETY: as above.
            if unsafe { FindNextChangeNotification(self.handle) } == 0 {
                return None;
            }
        }
        Some(heard)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: we own the handle and drop runs once.
        unsafe { FindCloseChangeNotification(self.handle) };
    }
}

fn work(shared: &Shared, waker: &dyn Waker, floor: Duration, ask: impl Fn(&Query) -> Result<Answer, Error>) {
    let mut watches: HashMap<PathBuf, Watch> = HashMap::new();
    loop {
        let (next, dirs) = {
            let mut state = shared.state.lock();
            if state.closed {
                return;
            }
            let next = state.take(floor);
            // Folders on screen, and whether a change there would tell anything new.
            let mut dirs: HashMap<PathBuf, bool> = HashMap::new();
            for slot in state.slots.values() {
                *dirs.entry(slot.query.dir().to_owned()).or_default() |= slot.wanted.is_none();
            }
            (next, dirs)
        };
        // Before the question, so that a change made while Git answers is noticed.
        watches.retain(|dir, _| dirs.contains_key(dir));
        let mut moved = false;
        for dir in dirs.keys() {
            let target = Watch::target(dir);
            if watches.get(dir).is_some_and(|w| w.target == target) {
                continue;
            }
            // A repository appeared, moved or went away. What happened while nothing or the old watch
            // listened may be unknown to the answers so far.
            let replaced = watches.remove(dir).is_some();
            let watch = Watch::new(target);
            if replaced || watch.is_some() {
                shared.state.lock().want(dir, next.as_ref().ok());
                moved = true;
            }
            watches.extend(watch.map(|w| (dir.clone(), w)));
        }
        let until = match next {
            Ok(query) => {
                // This question will see the changes so far. The other views of the folder did not.
                let heard = watches.get(query.dir()).map(Watch::forget);
                if heard == Some(None) {
                    watches.remove(query.dir());
                }
                if heard.is_some_and(|changed| changed != Some(false)) {
                    shared.state.lock().want(query.dir(), Some(&query));
                }
                let result = ask(&query);
                if shared.store(query, result) {
                    waker.wake(Duration::from_millis(100));
                }
                continue;
            }
            Err(_) if moved => continue,
            Err(until) => until,
        };
        let Some(dir) = wait(shared, &watches, &dirs, until) else { continue };
        // Git writes several files in a row: let it finish before looking.
        std::thread::sleep(SETTLE);
        shared.state.lock().want(&dir, None);
    }
}

/// Sleeps until a request, until the given time, or until a change in a folder, which is returned.
fn wait(
    shared: &Shared,
    watches: &HashMap<PathBuf, Watch>,
    dirs: &HashMap<PathBuf, bool>,
    until: Option<Instant>,
) -> Option<PathBuf> {
    // Windows waits for 64 handles at most. Folders beyond that are only refreshed on demand.
    const MAX_WATCHES: usize = 63;
    let listened: Vec<(&PathBuf, &Watch)> =
        watches.iter().filter(|(dir, _)| dirs[*dir]).take(MAX_WATCHES).collect();
    let handles: Vec<HANDLE> =
        std::iter::once(shared.signal.raw()).chain(listened.iter().map(|(_, w)| w.handle)).collect();
    let time = until.map_or(INFINITE, |t| t.saturating_duration_since(Instant::now()).as_millis() as u32 + 1);
    // SAFETY: every handle is open for the duration of the call, and the count is right.
    let woken = unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, time) };
    if woken == WAIT_FAILED {
        // Not expected. Never turn it into a busy loop.
        std::thread::sleep(FLOOR);
    }
    let index = (woken.wrapping_sub(WAIT_OBJECT_0) as usize).checked_sub(1)?;
    listened.get(index).map(|(dir, _)| (*dir).clone())
}

/// Owner of the thread that asks Git.
pub struct Queries(Arc<Shared>);

impl Queries {
    pub fn new(waker: Arc<dyn Waker>) -> std::io::Result<Self> {
        Self::with(waker, FLOOR, Query::ask)
    }

    fn with(
        waker: Arc<dyn Waker>,
        floor: Duration,
        ask: impl Fn(&Query) -> Result<Answer, Error> + Send + 'static,
    ) -> std::io::Result<Self> {
        // SAFETY: plain call without pointers to keep alive. The event resets itself.
        let signal = Handle::new(unsafe { CreateEventW(null(), 0, 0, null()) })
            .ok_or_else(std::io::Error::last_os_error)?;
        let shared = Arc::new(Shared { state: Mutex::default(), signal });
        let own = shared.clone();
        std::thread::Builder::new()
            .name("orbit-git-query".into())
            .stack_size(256 * 1024)
            .spawn(move || work(&own, &*waker, floor, ask))?;
        Ok(Self(shared))
    }

    /// Keeps the answer to `query` up to date until the view is dropped.
    pub fn view(&self, query: Query) -> View {
        self.view_every(query, Duration::ZERO)
    }

    /// Like [`Self::view`], with at least `every` between two answers.
    pub fn view_every(&self, query: Query, every: Duration) -> View {
        let mut state = self.0.state.lock();
        let id = state.count();
        state.put(id, query, every);
        drop(state);
        self.0.notify();
        View { id, shared: self.0.clone() }
    }
}

impl Drop for Queries {
    fn drop(&mut self) {
        self.0.state.lock().closed = true;
        self.0.notify();
    }
}

/// One question on screen. No method waits for Git.
pub struct View {
    id: u64,
    shared: Arc<Shared>,
}

impl View {
    /// Replaces the question. One that was still waiting for its turn is never asked.
    pub fn show(&self, query: Query) {
        let mut state = self.shared.state.lock();
        let Some(slot) = state.slots.get(&self.id).filter(|s| s.query != query) else { return };
        let every = slot.every;
        state.put(self.id, query, every);
        drop(state);
        self.shared.notify();
    }

    /// Asks again as soon as the shortest interval allows.
    pub fn refresh(&self) {
        let mut state = self.shared.state.lock();
        let rank = state.count();
        if let Some(slot) = state.slots.get_mut(&self.id) {
            slot.wanted = Some(rank);
        }
        drop(state);
        self.shared.notify();
    }

    /// Last answer to the current question.
    pub fn latest(&self) -> Option<Arc<Reading>> {
        self.shared.state.lock().slots.get(&self.id)?.reading.clone()
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.shared.state.lock().slots.remove(&self.id);
        self.shared.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_git;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{Sender, channel};

    const SHORT: Duration = Duration::from_millis(100);

    #[derive(Default)]
    struct Wakes(AtomicUsize);
    impl Waker for Wakes {
        fn wake(&self, _: Duration) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn until(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(15), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The least that counts as a repository, removed at the end.
    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("orbit-watch-{}", crate::platform::uuid_v4()));
            std::fs::create_dir_all(root.join(".git/objects")).unwrap();
            std::fs::create_dir_all(root.join(".git/refs/heads")).unwrap();
            std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
            Self(root)
        }
        fn log(&self) -> Query {
            Query::Log(self.0.clone())
        }
        fn commit(&self) {
            // As Git does: a new file takes the place of the old one.
            let (new, name) = (self.0.join(".git/refs/heads/main.lock"), self.0.join(".git/refs/heads/main"));
            std::fs::write(&new, crate::platform::uuid_v4()).unwrap();
            std::fs::rename(new, name).unwrap();
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    type Asked = Arc<Mutex<Vec<(Query, Instant)>>>;

    fn count(asked: &Asked) -> usize {
        asked.lock().len()
    }

    /// Answers at once, with a different commit each time.
    fn quick(floor: Duration) -> (Queries, Asked, Arc<Wakes>) {
        let asked = Asked::default();
        let wakes = Arc::new(Wakes::default());
        let list = asked.clone();
        let queries = Queries::with(wakes.clone(), floor, move |q| {
            list.lock().push((q.clone(), Instant::now()));
            Err(Error::Git(count(&list).to_string()))
        });
        (queries.unwrap(), asked, wakes)
    }

    /// Answers only when told to, like a slow repository.
    fn slow() -> (Queries, Asked, Sender<()>) {
        let asked = Asked::default();
        let list = asked.clone();
        let (go, wait) = channel();
        let queries = Queries::with(Arc::new(Wakes::default()), SHORT, move |q| {
            list.lock().push((q.clone(), Instant::now()));
            let _ = wait.recv();
            Err(Error::TimedOut)
        });
        (queries.unwrap(), asked, go)
    }

    #[test]
    fn the_watched_folder_is_the_real_one_of_a_link() {
        let repo = Folder::new();
        let elsewhere =
            Folder(std::env::temp_dir().join(format!("orbit-watch-{}", crate::platform::uuid_v4())));
        let plain = &elsewhere.0;
        std::fs::create_dir_all(plain).unwrap();
        crate::git::test_junction(&repo.0.join("link"), plain);
        let (watched, below) = Watch::target(&repo.0.join("link"));
        let real = |path: &std::path::Path| path.canonicalize().unwrap();
        assert_eq!((real(&watched), below), (real(plain), false));
        std::fs::remove_dir(repo.0.join("link")).unwrap();
    }

    #[test]
    fn a_view_is_answered_and_redrawn_and_nothing_is_asked_without_one() {
        let (queries, asked, wakes) = quick(SHORT);
        let folder = Folder::new();
        let view = queries.view(folder.log());
        until("an answer", || view.latest().is_some());
        until("a redraw", || wakes.0.load(Ordering::Relaxed) == 1);
        drop(view);
        std::thread::sleep(SHORT * 3);
        folder.commit();
        std::thread::sleep(SHORT * 5);
        assert_eq!(count(&asked), 1, "no view is left");
    }

    #[test]
    fn a_change_in_the_repository_asks_again() {
        let (queries, asked, _) = quick(SHORT);
        let (folder, other) = (Folder::new(), Folder::new());
        let view = queries.view(folder.log());
        let _other = queries.view(other.log());
        until("both answers", || count(&asked) == 2);
        std::thread::sleep(SHORT * 5);
        assert_eq!(count(&asked), 2, "nothing changed");
        folder.commit();
        until("a second answer", || count(&asked) == 3);
        assert_eq!(asked.lock()[2].0, folder.log(), "the other repository did not change");
        until("the new answer", || view.latest().unwrap().result == Err(Error::Git("3".into())));
    }

    #[test]
    fn repeated_requests_respect_the_shortest_interval() {
        let floor = Duration::from_millis(400);
        let (queries, asked, _) = quick(floor);
        let folder = Folder::new();
        let view = queries.view(folder.log());
        let start = Instant::now();
        while start.elapsed() < floor * 4 {
            view.refresh();
            folder.commit();
            std::thread::sleep(Duration::from_millis(5));
        }
        until("several answers", || count(&asked) >= 3);
        let times: Vec<Instant> = asked.lock().iter().map(|a| a.1).collect();
        assert!(times.windows(2).all(|w| w[1] - w[0] >= floor), "{times:?}");
    }

    #[test]
    fn only_the_latest_question_of_a_view_is_asked_and_calls_never_wait() {
        let (queries, asked, go) = slow();
        let folders: Vec<Folder> = (0..4).map(|_| Folder::new()).collect();
        let view = queries.view(folders[0].log());
        until("the first question", || count(&asked) == 1);
        // Git is now busy. Every call returns all the same, or this test would never end.
        for folder in &folders[1..] {
            view.show(folder.log());
            view.refresh();
            assert!(view.latest().is_none());
        }
        let other = queries.view(folders[1].log());
        assert!(other.latest().is_none());
        drop(other);
        go.send(()).unwrap();
        until("the second question", || count(&asked) == 2);
        assert_eq!(asked.lock()[1].0, folders[3].log());
        assert!(view.latest().is_none(), "an answer to another question is not shown");
        go.send(()).unwrap();
        until("the answer", || view.latest().is_some());
    }

    #[test]
    fn a_change_during_a_question_is_not_lost() {
        let (queries, asked, go) = slow();
        let folder = Folder::new();
        let _view = queries.view(folder.log());
        until("the first question", || count(&asked) == 1);
        folder.commit();
        go.send(()).unwrap();
        until("a second question", || count(&asked) == 2);
    }

    #[test]
    fn a_repository_that_disappears_during_a_question_is_asked_about_again() {
        let (queries, asked, go) = slow();
        let folder = Folder::new();
        let _view = queries.view(folder.log());
        until("the first question", || count(&asked) == 1);
        std::fs::remove_dir_all(folder.0.join(".git")).unwrap();
        go.send(()).unwrap();
        until("a second question", || count(&asked) == 2);
        go.send(()).unwrap();
        std::thread::sleep(SHORT * 5);
        assert_eq!(count(&asked), 2, "no loop on a folder that is gone");
    }

    #[test]
    fn a_change_is_told_to_every_view_of_the_repository() {
        let (queries, asked, go) = slow();
        let (folder, busy) = (Folder::new(), Folder::new());
        let _log = queries.view(folder.log());
        let branches = queries.view(Query::Branches(folder.0.clone()));
        go.send(()).unwrap();
        go.send(()).unwrap();
        until("both answers", || count(&asked) == 2 && branches.latest().is_some());
        std::thread::sleep(SHORT * 3);
        let _busy = queries.view(busy.log());
        until("the question about the other folder", || count(&asked) == 3);
        // Seen by the question that comes next, but not by the other view.
        folder.commit();
        branches.refresh();
        go.send(()).unwrap();
        go.send(()).unwrap();
        until("the other view", || asked.lock()[3..].iter().any(|a| a.0 == folder.log()));
    }

    #[test]
    fn views_with_the_same_question_share_the_answer() {
        let (queries, asked, go) = slow();
        let (folder, busy) = (Folder::new(), Folder::new());
        let _busy = queries.view(busy.log());
        until("the first question", || count(&asked) == 1);
        let views = [queries.view(folder.log()), queries.view(folder.log())];
        go.send(()).unwrap();
        go.send(()).unwrap();
        until("both answers", || views.iter().all(|v| v.latest().is_some()));
        std::thread::sleep(SHORT * 5);
        assert_eq!(count(&asked), 2);
    }

    #[test]
    fn a_repository_that_disappears_is_asked_about_and_forgotten() {
        let (queries, asked, _) = quick(SHORT);
        let folder = Folder::new();
        let _view = queries.view(folder.log());
        until("the first question", || count(&asked) == 1);
        std::fs::remove_dir_all(folder.0.join(".git")).unwrap();
        until("a second question", || count(&asked) >= 2);
        std::thread::sleep(SHORT * 5);
        let settled = count(&asked);
        std::thread::sleep(SHORT * 5);
        assert_eq!(count(&asked), settled, "no loop on a folder that is gone");
    }

    #[test]
    fn a_repository_created_later_is_noticed() {
        let (queries, asked, _) = quick(SHORT);
        let folder = Folder::new();
        let git = folder.0.join(".git");
        std::fs::rename(&git, folder.0.join("later")).unwrap();
        let _view = queries.view(folder.log());
        until("the first question", || count(&asked) == 1);
        std::thread::sleep(SHORT * 3);
        std::fs::rename(folder.0.join("later"), &git).unwrap();
        until("a question about the new repository", || count(&asked) >= 2);
        std::thread::sleep(SHORT * 5);
        let settled = count(&asked);
        folder.commit();
        until("a question after a commit", || count(&asked) > settled);
    }

    #[test]
    fn a_repository_found_by_a_refresh_is_then_watched() {
        let (queries, asked, _) = quick(SHORT);
        let folder = Folder::new();
        let git = folder.0.join(".git");
        std::fs::rename(&git, folder.0.join("later")).unwrap();
        std::fs::create_dir(folder.0.join("below")).unwrap();
        let view = queries.view(Query::Log(folder.0.join("below")));
        until("the first question", || count(&asked) == 1);
        std::fs::rename(folder.0.join("later"), &git).unwrap();
        view.refresh();
        until("the refresh", || count(&asked) == 2);
        folder.commit();
        until("a question after a commit", || count(&asked) == 3);
    }

    #[test]
    fn a_folder_that_comes_back_is_asked_about_and_watched() {
        let (queries, asked, _) = quick(SHORT);
        let base = std::env::temp_dir().join(format!("orbit-watch-{}", crate::platform::uuid_v4()));
        let (_base, back) = (Folder(base.clone()), Folder(base.join("demo")));
        std::fs::create_dir(&base).unwrap();
        let _view = queries.view(back.log());
        until("the first question", || count(&asked) == 1);
        std::fs::rename(&Folder::new().0, &back.0).unwrap();
        until("a question once the folder is there", || count(&asked) == 2);
        std::thread::sleep(SHORT * 3);
        let before = count(&asked);
        back.commit();
        until("a question after a commit", || count(&asked) > before);
    }

    #[test]
    fn a_slower_view_waits_longer() {
        let (queries, asked, _) = quick(SHORT);
        let folder = Folder::new();
        let every = SHORT * 8;
        let _view = queries.view_every(folder.log(), every);
        until("the first question", || count(&asked) == 1);
        std::thread::sleep(SHORT * 2);
        folder.commit();
        until("the second question", || count(&asked) == 2);
        let times: Vec<Instant> = asked.lock().iter().map(|a| a.1).collect();
        let gap = times[1] - times[0];
        assert!(gap >= every, "{gap:?}");
    }

    #[test]
    fn changes_seen_by_a_question_do_not_cause_another() {
        let (queries, asked, _) = quick(SHORT * 6);
        let folder = Folder::new();
        let _view = queries.view(folder.log());
        until("the first question", || count(&asked) == 1);
        // All of them while the next question waits for its turn.
        for _ in 0..4 {
            folder.commit();
            std::thread::sleep(SHORT);
        }
        until("the second question", || count(&asked) == 2);
        std::thread::sleep(SHORT * 12);
        assert_eq!(count(&asked), 2);
    }

    #[test]
    fn real_questions_do_not_cause_themselves() {
        let folder = Folder::new();
        std::fs::remove_dir_all(folder.0.join(".git")).unwrap();
        std::fs::write(folder.0.join("a.txt"), "x").unwrap();
        test_git(&folder.0, &["init", "-q"]);
        test_git(&folder.0, &["add", "a.txt"]);
        // Git renews the date of the shared part each time it reads such an index.
        test_git(&folder.0, &["update-index", "--split-index"]);
        test_git(&folder.0, &["commit", "-qm", "x"]);
        let asked = Arc::new(AtomicUsize::new(0));
        let n = asked.clone();
        let queries = Queries::with(Arc::new(Wakes::default()), SHORT, move |q| {
            n.fetch_add(1, Ordering::Relaxed);
            q.ask()
        });
        let queries = queries.unwrap();
        let dir = || folder.0.clone();
        let views =
            [Query::Changes(dir()), Query::Log(dir()), Query::Branches(dir())].map(|q| queries.view(q));
        until("three answers", || views.iter().all(|v| v.latest().is_some()));
        assert!(views.iter().all(|v| v.latest().unwrap().result.is_ok()));
        std::thread::sleep(SHORT * 10);
        assert_eq!(asked.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn the_thread_ends_with_its_owner() {
        let alive = Arc::new(());
        let held = alive.clone();
        let queries = Queries::with(Arc::new(Wakes::default()), SHORT, move |_| {
            let _ = &held;
            Err(Error::TimedOut)
        });
        let queries = queries.unwrap();
        let view = queries.view(Folder::new().log());
        until("an answer", || view.latest().is_some());
        drop(queries);
        until("the end of the thread", || Arc::strong_count(&alive) == 1);
        view.refresh();
    }
}
