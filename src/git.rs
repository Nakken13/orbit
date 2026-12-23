//! Lightweight, read-mostly Git metadata.
//!
//! Branch and repository names come from files, without starting Git. A repository's own
//! configuration can name programs that Git runs (fsmonitor, hooks, filters), so `git` is started
//! only for worktree actions the user asks for and for the opt-in dirty indicator.

use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::terminal::Waker;

const TTL: Duration = Duration::from_secs(20);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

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
    let root = dir.ancestors().find(|a| a.join(".git").exists())?;
    let dot = root.join(".git");
    let (git_dir, linked) = if dot.is_file() {
        let text = std::fs::read_to_string(&dot).ok()?;
        let target = PathBuf::from(text.strip_prefix("gitdir:")?.trim());
        let target = root.join(target);
        // Following a planted `gitdir: //host/share` would send the user's credentials to it.
        if !same_volume(&target, root) {
            return None;
        }
        let linked = target.parent().is_some_and(|p| p.ends_with("worktrees"));
        (target, linked)
    } else {
        (dot, false)
    };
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

/// Whether `target` lives on a local drive, or on the same share as the worktree itself.
fn same_volume(target: &Path, root: &Path) -> bool {
    fn prefix(p: &Path) -> Option<Prefix<'_>> {
        match p.components().next() {
            Some(Component::Prefix(p)) => Some(p.kind()),
            _ => None,
        }
    }
    match prefix(target) {
        Some(Prefix::Disk(_) | Prefix::VerbatimDisk(_)) => true,
        Some(kind) => prefix(root) == Some(kind),
        None => false,
    }
}

/// Reads a path as Git does: only the line ending is dropped. Values that Git and this reader could
/// understand differently are refused.
fn pointer(text: &str) -> Option<&str> {
    let path = text.trim_end_matches(['\r', '\n']);
    (!path.is_empty() && path.trim() == path && !path.contains(char::is_control)).then_some(path)
}

/// Git skips a directory whose `HEAD` is malformed and searches its parents instead.
fn head_is_valid(git_dir: &Path) -> bool {
    let regular = std::fs::symlink_metadata(git_dir.join("HEAD")).is_ok_and(|m| m.is_file());
    let text = std::fs::read_to_string(git_dir.join("HEAD")).unwrap_or_default();
    let head = text.trim_end_matches(['\r', '\n']);
    let is_ref = head
        .strip_prefix("ref: refs/")
        .is_some_and(|r| !r.is_empty() && !r.contains(|c: char| c.is_control() || c.is_whitespace()));
    let is_hash = matches!(head.len(), 40 | 64) && head.bytes().all(|b| b.is_ascii_hexdigit());
    regular && (is_ref || is_hash)
}

/// Whether Git, looking for a repository from `root`, finds exactly the one read by [`git_dirs`].
/// `rev-parse` only prints paths; it starts none of the programs a repository can configure.
fn git_agrees(root: &Path) -> bool {
    let same = |a: &Path, b: &str| matches!((a.canonicalize(), root.join(b).canonicalize()), (Ok(a), Ok(b)) if a == b);
    let Some((dir, common)) = git_dirs(root) else { return false };
    let Ok(out) = git(root, &["rev-parse", "--absolute-git-dir", "--git-common-dir", "--show-toplevel"])
    else {
        return false;
    };
    let lines: Vec<&str> = out.lines().collect();
    matches!(lines[..], [d, c, top] if same(&dir, d) && same(&common, c) && same(root, top))
}

/// Git directory and shared directory of a worktree, resolved the way Git does. `None` for any
/// layout that is not a plain repository or a regular linked worktree.
fn git_dirs(root: &Path) -> Option<(PathBuf, PathBuf)> {
    let dot = root.join(".git");
    let kind = std::fs::symlink_metadata(&dot).ok()?.file_type();
    let dir = if kind.is_dir() {
        dot
    } else if kind.is_file() {
        let text = std::fs::read_to_string(&dot).ok()?;
        let target = root.join(pointer(text.strip_prefix("gitdir: ")?)?);
        if !same_volume(&target, root) {
            return None;
        }
        target
    } else {
        return None;
    };
    let link = dir.join("commondir");
    let common = if link.exists() {
        let target = dir.join(pointer(&std::fs::read_to_string(link).ok()?)?);
        if !same_volume(&target, root) {
            return None;
        }
        target
    } else {
        dir.clone()
    };
    // The same test Git applies. A directory it would reject makes it search the parents instead.
    let genuine = head_is_valid(&dir) && common.join("objects").is_dir() && common.join("refs").is_dir();
    genuine.then_some((dir, common))
}

/// Settings that neither start programs nor make `git status` or a checkout read other places.
fn is_inert_key(section: &str, key: &str) -> bool {
    let keys: &[&str] = match section {
        "core" => &[
            "repositoryformatversion",
            "filemode",
            "bare",
            "logallrefupdates",
            "symlinks",
            "ignorecase",
            "precomposeunicode",
            "autocrlf",
            "safecrlf",
            "eol",
            "longpaths",
            "quotepath",
        ],
        "remote" => &["url", "pushurl", "fetch", "tagopt", "prune", "gh-resolved"],
        "branch" => {
            &["remote", "merge", "rebase", "pushremote", "description", "vscode-merge-base", "gh-merge-base"]
        }
        "user" => &["name", "email"],
        "pull" => &["rebase", "ff"],
        "push" => &["default", "autosetupremote", "followtags"],
        "init" => &["defaultbranch"],
        _ => return false,
    };
    keys.contains(&key)
}

/// Whether the repository's own configuration consists only of known harmless settings. Anything
/// unreadable, unknown or unusual counts as unsafe.
pub fn is_inert(root: &Path) -> bool {
    let Some((dir, common)) = git_dirs(root) else { return false };
    let elsewhere =
        [dir.join("config.worktree"), common.join("config.worktree"), common.join("objects/info/alternates")];
    if elsewhere.iter().any(|p| p.exists()) {
        return false;
    }
    std::fs::read_to_string(common.join("config")).is_ok_and(|t| config_is_inert(&t))
}

fn config_is_inert(text: &str) -> bool {
    let mut section = String::new();
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with(['#', ';'])).all(|line| {
        // Continuation lines could hide a second setting from this reader.
        if line.ends_with('\\') {
            return false;
        }
        if let Some(head) = line.strip_prefix('[') {
            return match section_name(head) {
                Some(name) => {
                    section = name;
                    true
                }
                None => false,
            };
        }
        let key = line.split('=').next().unwrap_or_default().trim().to_ascii_lowercase();
        is_inert_key(&section, &key)
    })
}

/// Section of a header after its `[`. Only `name]` and `name "sub"]` with nothing else on the line
/// are accepted, because Git also reads a setting that follows the bracket.
fn section_name(head: &str) -> Option<String> {
    let body = head.strip_suffix(']')?;
    let (name, sub) = body.split_once(' ').unwrap_or((body, "\"\""));
    let sub = sub.strip_prefix('"')?.strip_suffix('"')?;
    let plain = !sub.contains(['"', '\\', '[', ']']) && name.chars().all(|c| c.is_ascii_alphabetic());
    let name = name.to_ascii_lowercase();
    let known = ["core", "remote", "branch", "user", "pull", "push", "init"].contains(&name.as_str());
    (plain && known).then_some(name)
}

/// Uncommitted changes to tracked files, or `None` when that cannot be determined safely.
fn is_dirty(root: &Path) -> Option<bool> {
    if !is_inert(root) || !git_agrees(root) {
        return None;
    }
    git(root, &["status", "--porcelain", "-uno", "--ignore-submodules=all"])
        .ok()
        .map(|s| !s.trim().is_empty())
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let ceiling = dir.parent().unwrap_or(dir);
    if ceiling.to_string_lossy().contains(';') {
        // The list separator would disable the limit on how far up Git searches.
        return Err("Folders with a semicolon in their path are not supported".into());
    }
    let out = std::process::Command::new("git")
        .args(["-c", "core.fsmonitor=false", "-c", "core.hooksPath=NUL"])
        .args(["-c", "safe.bareRepository=explicit", "-c", "credential.helper="])
        .args(["-c", "protocol.allow=never"])
        .env("GIT_NO_LAZY_FETCH", "1")
        // Git must use the repository that was checked, never one further up.
        .env("GIT_CEILING_DIRECTORIES", ceiling)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .arg("-C")
        .arg(dir)
        .args(args)
        // Never contend for the index lock with the user's own commands.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Git could not start: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub branch: Option<String>,
}

/// Working trees of the repository containing `dir`, main one first. Reads Git's records directly,
/// so listing never starts a program in a repository the user has not vouched for.
pub fn worktrees(dir: &Path) -> Result<Vec<Worktree>, String> {
    const NONE: &str = "No Git repository here";
    let root = dir.ancestors().find(|a| a.join(".git").exists()).ok_or(NONE)?;
    let (_, common) = git_dirs(root).ok_or(NONE)?;
    let common = std::path::absolute(common).map_err(|e| e.to_string())?;
    let common = normalize(&common);
    let branch = |git_dir: &Path| {
        let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
        Some(head.trim().strip_prefix("ref: refs/heads/")?.to_owned())
    };
    let mut out = Vec::new();
    if common.ends_with(".git")
        && let Some(main) = common.parent()
    {
        out.push(Worktree { path: main.to_owned(), branch: branch(&common) });
    }
    for entry in std::fs::read_dir(common.join("worktrees")).into_iter().flatten().flatten() {
        let record = entry.path();
        let Ok(link) = std::fs::read_to_string(record.join("gitdir")) else { continue };
        let Some(tree) = record.join(link.trim()).parent().map(normalize) else { continue };
        if same_volume(&tree, root) && tree.is_dir() {
            out.push(Worktree { path: tree, branch: branch(&record) });
        }
    }
    Ok(out)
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
    let root = &worktrees(dir)?.first().ok_or("No Git repository here")?.path.clone();
    let path = worktree_path(root, branch).ok_or("Unsupported repository location")?;
    if path.exists() {
        return Err(format!("{} already exists", path.display()));
    }
    let here = dir.ancestors().find(|a| a.join(".git").exists()).ok_or("No Git repository here")?;
    // Checked here, immediately before Git runs, not when the dialog opened.
    if !trusted && !is_inert(here) {
        return Err("This repository has its own Git settings. Confirm that you trust it first".into());
    }
    if !git_agrees(here) {
        return Err("Git does not recognise this folder as the repository Orbit checked".into());
    }
    git(here, &["worktree", "add", "-b", branch, "--", &path.to_string_lossy()])?;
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
                    let mut map = cache.lock();
                    let slot = map.entry(dir).or_default();
                    if slot.info != info {
                        slot.info = info;
                        drop(map);
                        waker.wake(Duration::from_millis(100));
                    }
                }
            });
        Self { entries, requests, check_dirty }
    }

    /// Last known metadata. Schedules a refresh when stale.
    pub fn get(&self, dir: &Path) -> Option<RepoInfo> {
        let mut map = self.entries.lock();
        if !map.contains_key(dir) {
            map.insert(dir.to_owned(), Slot::default());
        }
        let slot = map.get_mut(dir)?;
        if slot.requested.is_none_or(|t| t.elapsed() > TTL) && self.requests.try_send(dir.to_owned()).is_ok()
        {
            slot.requested = Some(Instant::now());
        }
        slot.info.clone()
    }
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
        let base = std::env::temp_dir().join(format!("orbit-evil-{}", crate::platform::uuid_v4()));
        std::fs::create_dir_all(&base).unwrap();
        for target in
            ["//host.invalid/share/x", r"\\host.invalid\share\x", r"\\?\UNC\host.invalid\s\x", r"\\.\pipe\x"]
        {
            std::fs::write(base.join(".git"), format!("gitdir: {target}")).unwrap();
            assert_eq!(inspect(&base), None, "{target}");
        }
        std::fs::remove_file(base.join(".git")).unwrap();
        git(&base, &["init", "-q"]).unwrap();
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
        assert!(git(&base.join("inner"), &["status"]).is_err());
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
        assert!(git(Path::new("C:/a;b/c"), &["status"]).is_err());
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
        let base = std::env::temp_dir().join(format!("orbit-git-{}", crate::platform::uuid_v4()));
        let repo = base.join("demo");
        std::fs::create_dir_all(repo.join("sub")).unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.invalid",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "x",
            ],
        ] {
            git(&repo, args).unwrap();
        }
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
