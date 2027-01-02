//! Folders of a project, read one level at a time on a thread that also watches them.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use ignore::gitignore::{Gitignore, GitignoreBuilder, gitconfig_excludes_path};
use parking_lot::Mutex;
use windows_sys::Win32::Foundation::{WAIT_FAILED, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED,
    FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
    FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    ReadDirectoryChangesW,
};
use windows_sys::Win32::System::IO::{CancelIo, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects};

use crate::platform::{Handle, wide};
use crate::terminal::Waker;

/// Entries kept of one folder.
pub const MAX_ENTRIES: usize = 20_000;
/// A larger list of patterns is not read.
const MAX_PATTERNS: u64 = 1024 * 1024;
/// Pause between a change and the reading that follows it, so that a burst is read once.
const SETTLE: Duration = Duration::from_millis(500);
/// Changes that Windows keeps between two looks, in 4-byte units. Beyond it, everything is read again.
const HEARD: usize = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    /// A link or junction. It is never looked into, so no link can lead in a circle.
    pub link: bool,
    /// Left out by Git's ignore files.
    pub ignored: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Folder {
    /// Folders first, then by name.
    pub entries: Vec<Entry>,
    /// Entries beyond [`MAX_ENTRIES`], which are not kept.
    pub more: usize,
}

pub type Listing = Result<Arc<Folder>, String>;

/// Top of the working tree that holds `dir`, by the place of `.git` alone.
pub fn repository(dir: &Path) -> Option<&Path> {
    // Without following a link planted there, which could lead to another computer.
    dir.ancestors().find(|a| std::fs::symlink_metadata(a.join(".git")).is_ok())
}

/// Patterns that apply in `dir`, the most specific first.
fn patterns(dir: &Path) -> Vec<Gitignore> {
    let Some(repo) = repository(dir) else { return Vec::new() };
    let load = |base: &Path, file: PathBuf| {
        // Never through a link, which could lead to another computer.
        let meta = std::fs::symlink_metadata(&file).ok()?;
        if !meta.is_file() || meta.len() > MAX_PATTERNS {
            return None;
        }
        let mut builder = GitignoreBuilder::new(base);
        // A line that is not a pattern leaves the others in force.
        let _ = builder.add(file);
        builder.build().ok()
    };
    let inside = dir.ancestors().take_while(|a| a.starts_with(repo));
    let mut found: Vec<_> = inside.filter_map(|a| load(a, a.join(".gitignore"))).collect();
    found.extend(load(repo, repo.join(".git").join("info").join("exclude")));
    found.extend(gitconfig_excludes_path().and_then(|file| load(repo, file)));
    found
}

fn matches(patterns: &[Gitignore], path: &Path, dir: bool) -> bool {
    for p in patterns {
        // A list says nothing about what is outside the folder that holds it.
        if !path.starts_with(p.path()) {
            continue;
        }
        let found = p.matched(path, dir);
        if !found.is_none() {
            return found.is_ignore();
        }
    }
    false
}

/// One level of the folder `relative` under `root`. Blocks: not for a frame.
pub fn read(root: &Path, relative: &Path) -> Result<Folder, String> {
    let dir = root.join(relative);
    let mut all = Vec::new();
    for found in std::fs::read_dir(&dir).map_err(|e| e.to_string())? {
        let Ok(found) = found else { continue };
        let name = found.file_name().to_string_lossy().into_owned();
        if name.eq_ignore_ascii_case(".git") {
            continue;
        }
        // Both come with the listing: no file is opened.
        let (Ok(kind), Ok(meta)) = (found.file_type(), found.metadata()) else { continue };
        let is_dir = meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0;
        all.push(Entry { name, dir: is_dir, link: kind.is_symlink(), ignored: false });
    }
    all.sort_by_cached_key(|e| (!e.dir, e.name.to_lowercase()));
    let more = all.len().saturating_sub(MAX_ENTRIES);
    all.truncate(MAX_ENTRIES);

    let patterns = patterns(&dir);
    // Everything in an ignored folder is ignored.
    let above = relative.ancestors().filter(|a| !a.as_os_str().is_empty());
    let hidden = above.into_iter().any(|a| matches(&patterns, &root.join(a), true));
    for e in &mut all {
        e.ignored = hidden || matches(&patterns, &dir.join(&e.name), e.dir);
    }
    Ok(Folder { entries: all, more })
}

#[derive(Default)]
struct State {
    wanted: HashSet<PathBuf>,
    read: HashMap<PathBuf, Listing>,
    /// Folders to read, new ones and those where something changed.
    dirty: HashSet<PathBuf>,
    repository: Option<PathBuf>,
    /// Counts what a reader of this state should look at again.
    version: u64,
    closed: bool,
}

struct Shared {
    state: Mutex<State>,
    signal: Handle,
    watched: Arc<AtomicUsize>,
}

impl Shared {
    fn notify(&self) {
        // SAFETY: the event is owned and open.
        unsafe { SetEvent(self.signal.raw()) };
    }
}

fn event() -> std::io::Result<Handle> {
    // SAFETY: no name and no security attributes. The event resets itself.
    Handle::new(unsafe { CreateEventW(null(), 0, 0, null()) }).ok_or_else(std::io::Error::last_os_error)
}

/// Reads the open folders of a tree and follows what changes under its root. Dropping it ends both.
pub struct Reader(Arc<Shared>);

impl Reader {
    pub fn new(root: PathBuf, waker: Arc<dyn Waker>) -> std::io::Result<Self> {
        let shared = Arc::new(Shared { state: Mutex::default(), signal: event()?, watched: Arc::default() });
        let of = shared.clone();
        std::thread::Builder::new()
            .name("orbit-files".into())
            .stack_size(256 * 1024)
            .spawn(move || work(&of, &root, waker.as_ref()))?;
        Ok(Self(shared))
    }

    /// The folders to show, relative to the root. The root itself is the empty path.
    pub fn open(&self, folders: impl IntoIterator<Item = PathBuf>) {
        let wanted: HashSet<PathBuf> = folders.into_iter().collect();
        let mut state = self.0.state.lock();
        if state.wanted != wanted {
            state.read.retain(|folder, _| wanted.contains(folder));
            let new: Vec<_> = wanted.difference(&state.wanted).cloned().collect();
            state.dirty.retain(|folder| wanted.contains(folder));
            state.dirty.extend(new);
            state.wanted = wanted;
            drop(state);
            self.0.notify();
        }
    }

    /// Counts the changes: as long as it stays, nothing under the root is known to have changed.
    pub fn version(&self) -> u64 {
        self.0.state.lock().version
    }

    pub fn listings(&self) -> HashMap<PathBuf, Listing> {
        self.0.state.lock().read.clone()
    }

    /// Top of the working tree that holds the root, once the thread has looked.
    pub fn repository(&self) -> Option<PathBuf> {
        self.0.state.lock().repository.clone()
    }

    /// How many open folders are followed now. It stays readable after the reader is gone.
    pub fn watched(&self) -> Arc<AtomicUsize> {
        self.0.watched.clone()
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // The thread is not waited for: it may be reading a slow folder.
        self.0.state.lock().closed = true;
        self.0.notify();
    }
}

/// One watch over everything under the root. Nothing below it is held open, so that any folder there can
/// still be renamed or removed.
struct Watch {
    folder: Handle,
    done: Handle,
    /// Both are written by Windows while a question is pending, so neither may move.
    overlapped: Box<OVERLAPPED>,
    heard: Box<[u32; HEARD]>,
    pending: bool,
}

impl Watch {
    fn new(root: &Path) -> Option<Self> {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED;
        // SAFETY: the path is null-terminated and outlives the call.
        let folder = Handle::new(unsafe {
            CreateFileW(
                wide(root).as_ptr(),
                FILE_LIST_DIRECTORY,
                share,
                null(),
                OPEN_EXISTING,
                flags,
                null_mut(),
            )
        })?;
        let done = event().ok()?;
        // SAFETY: a structure of numbers and pointers, for which zero means nothing.
        let overlapped = Box::new(unsafe { std::mem::zeroed() });
        let mut watch = Self { folder, done, overlapped, heard: Box::new([0; HEARD]), pending: false };
        watch.ask().then_some(watch)
    }

    fn ask(&mut self) -> bool {
        let what = FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE;
        *self.overlapped = OVERLAPPED { hEvent: self.done.raw(), ..*self.overlapped };
        // SAFETY: the buffer and the structure live, unmoved, until the answer or the cancellation.
        self.pending = unsafe {
            ReadDirectoryChangesW(
                self.folder.raw(),
                self.heard.as_mut_ptr().cast(),
                size_of_val(&*self.heard) as u32,
                1,
                what,
                null_mut(),
                &mut *self.overlapped,
                None,
            )
        } != 0;
        self.pending
    }

    /// Paths that changed, relative to the root, and asks again. None when some were lost.
    fn take(&mut self) -> Option<Vec<PathBuf>> {
        let mut bytes = 0;
        // SAFETY: the question is this one, and its event was signalled.
        let ok = unsafe { GetOverlappedResult(self.folder.raw(), &*self.overlapped, &mut bytes, 1) } != 0;
        self.pending = false;
        let paths = (ok && bytes > 0).then(|| {
            // SAFETY: Windows wrote this many bytes into the buffer.
            let heard =
                unsafe { std::slice::from_raw_parts(self.heard.as_ptr().cast::<u8>(), bytes as usize) };
            changed_paths(heard)
        });
        self.ask();
        paths
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if self.pending {
            let mut bytes = 0;
            // SAFETY: asked by this thread. The wait ensures Windows is done with the buffer.
            unsafe {
                CancelIo(self.folder.raw());
                GetOverlappedResult(self.folder.raw(), &*self.overlapped, &mut bytes, 1);
            }
        }
    }
}

/// Names in a list of `FILE_NOTIFY_INFORMATION`: the offset of the next entry, the action, the length of
/// the name in bytes, then the name.
fn changed_paths(heard: &[u8]) -> Vec<PathBuf> {
    let number = |at: usize| Some(u32::from_le_bytes(heard.get(at..at + 4)?.try_into().ok()?) as usize);
    let mut paths = Vec::new();
    let mut at = 0;
    while let (Some(next), Some(length)) = (number(at), number(at + 8)) {
        let Some(name) = heard.get(at + 12..at + 12 + length) else { break };
        let name: Vec<u16> = name.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        paths.push(PathBuf::from(OsString::from_wide(&name)));
        if next == 0 {
            break;
        }
        at += next;
    }
    paths
}

/// Marks the open folders that these changes touch. Returns whether Git may answer differently, which
/// matters only in a repository: what a listing shows is counted when it is read again.
fn touch(state: &mut State, paths: Option<&[PathBuf]>) -> bool {
    let Some(paths) = paths else {
        state.dirty.extend(state.wanted.iter().cloned());
        return state.repository.is_some();
    };
    let mut seen = false;
    for path in paths {
        let parent = path.parent().unwrap_or(Path::new(""));
        // The folder that holds it, and what was opened at or below it: it may be another folder now.
        let touched = |open: &&PathBuf| open.as_path() == parent || open.starts_with(path);
        let found: Vec<_> = state.wanted.iter().filter(touched).cloned().collect();
        state.dirty.extend(found);
        // A build that writes into an ignored folder says nothing new.
        let top = path.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned());
        let root = state.read.get(Path::new("")).and_then(|l| l.as_ref().ok());
        let ignored =
            root.zip(top).is_some_and(|(l, top)| l.entries.iter().any(|e| e.ignored && e.name == top));
        // The watcher of Git hears its own folder.
        seen |= !ignored && !path.starts_with(".git");
    }
    seen && state.repository.is_some()
}

fn work(shared: &Shared, root: &Path, waker: &dyn Waker) {
    let repository = repository(root).map(Path::to_owned);
    shared.state.lock().repository = repository;
    // Before the first reading, so that a change made during it is noticed.
    let mut watch = Watch::new(root);
    loop {
        let next = {
            let state = shared.state.lock();
            if state.closed {
                break;
            }
            shared.watched.store(if watch.is_some() { state.wanted.len() } else { 0 }, Ordering::Release);
            // The nearest to the root first: the others are shown under it.
            state.dirty.iter().min_by_key(|f| f.components().count()).cloned()
        };
        if let Some(folder) = next {
            shared.state.lock().dirty.remove(&folder);
            let listing = read(root, &folder).map(Arc::new);
            let mut state = shared.state.lock();
            if state.wanted.contains(&folder) && state.read.get(&folder) != Some(&listing) {
                state.read.insert(folder, listing);
                state.version += 1;
                drop(state);
                waker.wake(Duration::from_millis(16));
            }
            continue;
        }
        let done = watch.as_ref().filter(|w| w.pending).map(|w| w.done.raw());
        let handles: Vec<_> = std::iter::once(shared.signal.raw()).chain(done).collect();
        // SAFETY: every handle is open for the duration of the call, and the count is right.
        let woken = unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE) };
        if woken == WAIT_FAILED {
            // Not expected. Never turn it into a busy loop.
            std::thread::sleep(Duration::from_secs(2));
        }
        if woken != WAIT_OBJECT_0 + 1 {
            continue;
        }
        // Windows keeps what happens during the pause for the next question.
        std::thread::sleep(SETTLE);
        let Some(watch) = watch.as_mut() else { continue };
        let paths = watch.take();
        let mut state = shared.state.lock();
        if touch(&mut state, paths.as_deref()) {
            state.version += 1;
            drop(state);
            waker.wake(Duration::from_millis(16));
        }
    }
    drop(watch);
    shared.watched.store(0, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    struct Quiet;

    impl Waker for Quiet {
        fn wake(&self, _: Duration) {}
    }

    fn folder() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("orbit-files-{}", crate::platform::uuid_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn until(mut done: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < end, "took too long");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn names(f: &Folder) -> Vec<(&str, bool)> {
        f.entries.iter().map(|e| (e.name.as_str(), e.ignored)).collect()
    }

    #[test]
    fn one_level_with_folders_first_without_git_and_with_what_is_ignored() {
        let dir = folder();
        for sub in [".git", "src", "target/debug"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        std::fs::write(dir.join(".gitignore"), "target/\n*.log\n").unwrap();
        std::fs::write(dir.join("src/.gitignore"), "!keep.log\n").unwrap();
        for file in ["b.txt", "A.log", "src/keep.log", "target/debug/x"] {
            std::fs::write(dir.join(file), "").unwrap();
        }
        let top = read(&dir, Path::new("")).unwrap();
        let expected =
            [("src", false), ("target", true), (".gitignore", false), ("A.log", true), ("b.txt", false)];
        assert_eq!(names(&top), expected);
        let src = read(&dir, Path::new("src")).unwrap();
        assert_eq!(names(&src), [(".gitignore", false), ("keep.log", false)]);
        let below = read(&dir, Path::new("target/debug")).unwrap();
        assert_eq!(names(&below), [("x", true)], "inside an ignored folder");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_link_to_a_parent_is_not_a_folder_to_open() {
        let dir = folder();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(dir.join("up"))
            .arg(&dir)
            .output()
            .unwrap();
        assert!(made.status.success());
        let top = read(&dir, Path::new("")).unwrap();
        assert!(top.entries[0].link && top.entries[0].dir);
        std::fs::remove_dir(dir.join("up")).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn open_folders_follow_the_disk_until_the_reader_is_gone() {
        let dir = folder();
        let reader = Reader::new(dir.clone(), Arc::new(Quiet)).unwrap();
        reader.open([PathBuf::new()]);
        let count = || {
            let top = reader.listings().remove(Path::new("")).and_then(Result::ok);
            top.map(|f| f.entries.len())
        };
        until(|| count() == Some(0));
        std::fs::write(dir.join("new.txt"), "").unwrap();
        until(|| count() == Some(1));
        let watched = reader.watched();
        assert_eq!(watched.load(Ordering::Acquire), 1);
        // A folder that is open below can still be renamed, with its parent, and is read again.
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        reader.open([PathBuf::new(), "a".into(), "a/b".into()]);
        until(|| reader.listings().len() == 3);
        std::fs::rename(dir.join("a"), dir.join("c")).unwrap();
        until(|| reader.listings().get(Path::new("a/b")).is_some_and(Result::is_err));
        drop(reader);
        until(|| watched.load(Ordering::Acquire) == 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Writes 100,000 files. Run by hand: `cargo test --release --lib files:: -- --ignored --nocapture`.
    #[test]
    #[ignore = "writes 100,000 files"]
    fn the_first_level_of_a_large_folder() {
        let dir = folder();
        for i in 0..100_000 {
            std::fs::write(dir.join(format!("file-{i}")), "").unwrap();
        }
        let started = Instant::now();
        let top = read(&dir, Path::new("")).unwrap();
        println!("first level of 100,000 files: {:?}", started.elapsed());
        assert_eq!((top.entries.len(), top.more), (MAX_ENTRIES, 100_000 - MAX_ENTRIES));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
