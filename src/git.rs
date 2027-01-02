//! Lightweight, read-mostly Git metadata.
//!
//! Branch and repository names come from files, without starting Git. A repository's own
//! configuration can name programs that Git runs (fsmonitor, hooks, filters), so `git` is started
//! only for worktree actions the user asks for and for the opt-in dirty indicator.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::terminal::Waker;

mod checked;
mod checkout;
pub mod conflicts;
mod folder;
pub mod query;
mod run;
mod trust;
mod untracked;
pub mod watch;

use checked::Checked;
use conflicts::Place;
use folder::real_folder;
pub use run::Error;
pub use trust::is_inert;
use trust::{git_dirs, has_linked_object, links, records, root_of};

const TTL: Duration = Duration::from_secs(20);
const NONE: &str = "No Git repository here";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoInfo {
    pub name: String,
    pub branch: String,
    /// Root of the working tree containing the queried directory.
    pub worktree: PathBuf,
    pub is_linked_worktree: bool,
    pub dirty: Option<bool>,
}

/// Reads repository metadata without spawning a process.
pub fn inspect(dir: &Path) -> Option<RepoInfo> {
    let dir = real_folder(dir)?;
    let root = root_of(&dir)?;
    let (git_dir, _) = links(root)?;
    let linked = root.join(".git").is_file() && git_dir.parent().is_some_and(|p| p.ends_with("worktrees"));
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let head = head.trim();
    let branch = match head.strip_prefix("ref: ") {
        Some(r) => r.strip_prefix("refs/heads/").unwrap_or(r).to_owned(),
        None => head.chars().take(8).collect(),
    };
    // `<repo>/.git/worktrees/<name>`: name the repository, not the worktree folder.
    let main_root = if linked { git_dir.ancestors().nth(3).unwrap_or(root) } else { root };
    Some(RepoInfo {
        name: main_root.file_name()?.to_string_lossy().into_owned(),
        branch,
        worktree: root.to_owned(),
        is_linked_worktree: linked,
        dirty: None,
    })
}

/// Uncommitted changes to tracked files, or `None` when that cannot be determined safely.
fn is_dirty(root: &Path) -> Option<bool> {
    let (repo, _) = Checked::open_files(root).ok()?;
    let out = repo.ask(1, &["status", "--porcelain", "-uno", "--ignore-submodules=all"]).ok()?;
    Some(!out.bytes.is_empty())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub branch: Option<String>,
}

/// Working trees of the repository containing `dir`, main one first. Reads Git's records directly,
/// so listing never starts a program in a repository the user has not vouched for. A record that could
/// lead to another computer is left out.
pub fn worktrees(dir: &Path) -> Result<Vec<Worktree>, String> {
    let dir = real_folder(dir).ok_or(NONE)?;
    let root = root_of(&dir).ok_or(NONE)?;
    trees_of(root)
}

/// Like [`worktrees`], from a `root` that [`root_of`] found in a real folder.
fn trees_of(root: &Path) -> Result<Vec<Worktree>, String> {
    let (_, common) = git_dirs(root).ok_or(NONE)?;
    let common = std::path::absolute(common).map_err(|e| e.to_string())?;
    let common = normalize(&common);
    let branch = |git_dir: &Path| {
        let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
        Some(head.trim().strip_prefix("ref: refs/heads/")?.to_owned())
    };
    let mut out = Vec::new();
    if let Some(main) = main_tree(&common) {
        out.push(Worktree { path: main.to_owned(), branch: branch(&common) });
    }
    for record in records(root, &common) {
        if let Some(tree) = record.tree.map(|t| normalize(&t)).filter(|t| t.is_dir()) {
            out.push(Worktree { path: tree, branch: branch(&record.dir) });
        }
    }
    Ok(out)
}

/// Working tree beside a shared Git directory. A bare repository and a submodule have none there.
fn main_tree(common: &Path) -> Option<&Path> {
    common.parent().filter(|_| common.ends_with(".git"))
}

/// Resolves `.` and `..` textually and uses Windows separators.
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

pub fn valid_branch(name: &str) -> bool {
    !name.is_empty()
        && name.len() < 120
        && !name.starts_with(['-', '/', '.'])
        && !name.ends_with(['/', '.'])
        && !name.ends_with(".lock")
        && !name.contains("..")
        && !name.contains("//")
        && name.chars().all(|c| c.is_alphanumeric() || "-_./".contains(c))
}

/// Folder proposed for a new worktree: a sibling of the repository.
pub fn worktree_path(repo_root: &Path, branch: &str) -> Option<PathBuf> {
    let name = repo_root.file_name()?.to_string_lossy();
    let suffix: String = branch.chars().map(|c| if c == '/' { '-' } else { c }).collect();
    Some(repo_root.parent()?.join(format!("{name}-{suffix}")))
}

/// Creates a new branch in a new worktree. Fails if either already exists; changes nothing else.
/// Without `trusted`, refuses repositories whose configuration could start programs.
pub fn create_worktree(dir: &Path, branch: &str, trusted: bool) -> Result<PathBuf, String> {
    if !valid_branch(branch) {
        return Err("Branch names may use letters, digits, - _ . and /".into());
    }
    // Once for the whole request: a link on the way could be changed in the meantime.
    let dir = real_folder(dir).ok_or(NONE)?;
    let here = root_of(&dir).ok_or(NONE)?;
    let root = &trees_of(here)?.first().ok_or(NONE)?.path.clone();
    let path = worktree_path(root, branch).ok_or("Unsupported repository location")?;
    // Without following a link planted there, which could lead to another computer.
    if std::fs::symlink_metadata(&path).is_ok() {
        return Err(format!("{} already exists", path.display()));
    }
    // Checked here, immediately before Git runs, not when the dialog opened.
    if !trusted && !is_inert(here) {
        return Err("This repository has its own Git settings. Confirm that you trust it first".into());
    }
    let (_, common) = git_dirs(here).ok_or(NONE)?;
    if !trusted && has_linked_object(&common) {
        return Err(Error::Untrusted.to_string());
    }
    // Git opens the folder of every worktree it knows. Trust in the settings says nothing about these places.
    if let Some(record) = records(here, &common).into_iter().find(|r| r.tree.is_none()) {
        let name = record.dir.strip_prefix(&common).unwrap_or(&record.dir).display();
        return Err(format!(
            "No worktree was created: {name} in the Git directory may lead to another computer, and Git \
             would open it. Delete that folder if its worktree is no longer used"
        ));
    }
    let mut git = checked::ready(here).map_err(|e| match e {
        Error::Untrusted => "Git does not recognise this folder as the repository Orbit checked".into(),
        e => e.to_string(),
    })?;
    let filters = checkout::checkout_filters(here, &common).map_err(|e| e.to_string())?;
    // Without a time limit: a large checkout is slow, and ending it would leave half a worktree.
    let out = git
        .args(filters)
        .args(["worktree", "add", "-b", branch, "--", &path.to_string_lossy()])
        .output()
        .map_err(|e| format!("Git could not start: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(path)
}

/// Caches metadata per directory and refreshes it off the UI thread.
pub struct GitCache {
    entries: Arc<Mutex<HashMap<PathBuf, Slot>>>,
    requests: SyncSender<PathBuf>,
    /// Opt-in: also run `git status` for the uncommitted-changes indicator.
    pub check_dirty: Arc<AtomicBool>,
}

#[derive(Default)]
struct Slot {
    info: Option<RepoInfo>,
    place: Option<Place>,
    requested: Option<Instant>,
}

impl GitCache {
    pub fn new(waker: Arc<dyn Waker>) -> Self {
        let entries: Arc<Mutex<HashMap<PathBuf, Slot>>> = Arc::default();
        let (requests, rx): (_, Receiver<PathBuf>) = sync_channel(64);
        let cache = entries.clone();
        let check_dirty = Arc::new(AtomicBool::new(false));
        let dirty = check_dirty.clone();
        let _ =
            std::thread::Builder::new().name("orbit-git".into()).stack_size(256 * 1024).spawn(move || {
                for dir in rx {
                    let info = inspect(&dir).map(|mut i| {
                        if dirty.load(Ordering::Relaxed) {
                            i.dirty = is_dirty(&i.worktree);
                        }
                        i
                    });
                    let place = Place::of(&dir);
                    let mut map = cache.lock();
                    let slot = map.entry(dir).or_default();
                    if (&slot.info, &slot.place) != (&info, &place) {
                        (slot.info, slot.place) = (info, place);
                        drop(map);
                        waker.wake(Duration::from_millis(100));
                    }
                }
            });
        Self { entries, requests, check_dirty }
    }

    /// Last known metadata. Schedules a refresh when stale.
    pub fn get(&self, dir: &Path) -> Option<RepoInfo> {
        self.read(dir, |slot| slot.info.clone())
    }

    /// Where the folder belongs, for [`conflicts`]. Known and refreshed like the metadata.
    pub fn place(&self, dir: &Path) -> Option<Place> {
        self.read(dir, |slot| slot.place.clone())
    }

    fn read<T>(&self, dir: &Path, field: impl Fn(&Slot) -> Option<T>) -> Option<T> {
        let mut map = self.entries.lock();
        if !map.contains_key(dir) {
            map.insert(dir.to_owned(), Slot::default());
        }
        let slot = map.get_mut(dir)?;
        if slot.requested.is_none_or(|t| t.elapsed() > TTL) && self.requests.try_send(dir.to_owned()).is_ok()
        {
            slot.requested = Some(Instant::now());
        }
        field(slot)
    }
}

/// Tests that need an answer from Git take turns: many of them at once would reach its time limit.
#[cfg(test)]
static TURN: Mutex<()> = Mutex::new(());

/// Runs Git in a test, without the settings of this computer.
#[cfg(test)]
fn test_git(dir: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "NUL")
        .status();
    assert!(status.unwrap().success(), "{args:?}");
}

#[cfg(test)]
fn test_junction(link: &Path, target: &Path) {
    let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(link).arg(target).output();
    assert!(made.unwrap().status.success());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_names_are_validated() {
        for ok in ["feat/x", "fix-12", "a_b.c"] {
            assert!(valid_branch(ok), "{ok}");
        }
        for bad in ["", "-D", "a..b", "a b", "x.lock", "/a", "a/", "a;b", "a//b"] {
            assert!(!valid_branch(bad), "{bad}");
        }
    }

    #[test]
    fn hostile_repositories_are_not_followed_or_executed() {
        let _turn = TURN.lock();
        let base = std::env::temp_dir().join(format!("orbit-evil-{}", crate::platform::uuid_v4()));
        std::fs::create_dir_all(&base).unwrap();
        for target in
            ["//host.invalid/share/x", r"\\host.invalid\share\x", r"\\?\UNC\host.invalid\s\x", r"\\.\pipe\x"]
        {
            std::fs::write(base.join(".git"), format!("gitdir: {target}")).unwrap();
            assert_eq!(inspect(&base), None, "{target}");
        }
        std::fs::remove_file(base.join(".git")).unwrap();
        test_git(&base, &["init", "-q"]);
        assert_eq!(is_dirty(&base), Some(false));
        let config = base.join(".git/config");
        let clean = std::fs::read_to_string(&config).unwrap();
        for bad in [
            "[filter \"x\"]\n\tclean = calc.exe\n",
            "[include]\n\tpath = x\n",
            "[core]\n\tfsmonitor = calc.exe\n",
            "[remote \"o\"]\n\tpromisor = true\n",
            "[remote \"o\"] uploadpack = calc.exe\n",
            "[core]\n\tworktree = //host/x\n",
            "[user]\n\tname = a\\\nb\n",
            "[filter \"x\"] clean = calc.exe #]\n",
            "[core] fsmonitor = calc.exe ;]\n",
            "[core]fsmonitor = calc.exe #]\n",
            "[lfs]\n",
        ] {
            std::fs::write(&config, format!("{clean}{bad}")).unwrap();
            assert_eq!(is_dirty(&base), None, "{bad}");
        }
        std::fs::write(&config, format!("{clean}[remote \"origin\"]\n\turl = https://example.invalid/x\n[branch \"feat/a.b\"]\n\tremote = origin\n")).unwrap();
        assert_eq!(is_dirty(&base), Some(false));
        // An incomplete repository would make Git climb to one that was never checked.
        std::fs::create_dir_all(base.join("inner/.git")).unwrap();
        std::fs::write(base.join("inner/.git/config"), &clean).unwrap();
        assert_eq!(is_dirty(&base.join("inner")), None);
        assert!(run::pinned(&base.join("inner")).is_err());
        assert!(create_worktree(&base.join("inner"), "x", false).is_err());
        // Pointers and heads that Git reads differently from Orbit.
        std::fs::create_dir_all(base.join("odd")).unwrap();
        for text in ["gitdir:../.git", "gitdir:  ../.git", "gitdir: ../.git ", "gitdir: ../.git\nx"] {
            std::fs::write(base.join("odd/.git"), text).unwrap();
            assert_eq!(is_dirty(&base.join("odd")), None, "{text:?}");
        }
        let head = std::fs::read_to_string(base.join(".git/HEAD")).unwrap();
        for bad in ["", "garbage", "ref: other/x", "ref: refs/heads/a b"] {
            std::fs::write(base.join(".git/HEAD"), bad).unwrap();
            assert_eq!(is_dirty(&base), None, "{bad:?}");
        }
        std::fs::write(base.join(".git/HEAD"), head).unwrap();
        // A missing or redirected configuration fails closed.
        std::fs::remove_file(&config).unwrap();
        assert_eq!(is_dirty(&base), None);
        std::fs::write(&config, clean).unwrap();
        std::fs::write(base.join(".git/commondir"), "elsewhere").unwrap();
        assert_eq!(is_dirty(&base), None);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn inspects_and_creates_worktrees_in_a_fixture_repository() {
        let _turn = TURN.lock();
        let base = std::env::temp_dir().join(format!("orbit-git-{}", crate::platform::uuid_v4()));
        let repo = base.join("demo");
        std::fs::create_dir_all(repo.join("sub")).unwrap();
        test_git(&repo, &["init", "-q", "-b", "main"]);
        test_git(&repo, &["commit", "-q", "--allow-empty", "-m", "x"]);
        let info = inspect(&repo.join("sub")).unwrap();
        assert_eq!((info.name.as_str(), info.branch.as_str()), ("demo", "main"));
        assert!(!info.is_linked_worktree);

        let path = create_worktree(&repo, "feat/search", false).unwrap();
        assert!(path.ends_with("demo-feat-search"));
        let linked = inspect(&path).unwrap();
        assert_eq!((linked.name.as_str(), linked.branch.as_str()), ("demo", "feat/search"));
        assert!(linked.is_linked_worktree);
        assert_eq!(worktrees(&repo).unwrap().len(), 2);
        assert!(create_worktree(&repo, "feat/search", false).is_err(), "never overwrites");
        std::fs::remove_dir_all(base).unwrap();
    }
}
