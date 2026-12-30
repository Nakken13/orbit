//! What makes a repository safe to read, judged from its files without starting Git.
//!
//! A repository is data from someone else. Its settings can name programs, and its links can lead to a
//! network share, which would receive the user's credentials.

use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf, Prefix};

use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW};

use crate::platform::wide;

/// Working tree that contains `dir`, whatever its `.git` is worth.
pub(super) fn root_of(dir: &Path) -> Option<&Path> {
    // Without following a link, which could already lead to another computer.
    dir.ancestors().find(|a| std::fs::symlink_metadata(a.join(".git")).is_ok())
}

/// Whether `target` lives on a local drive, or on the same share as the worktree itself.
pub(super) fn same_volume(target: &Path, root: &Path) -> bool {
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

/// Whether `path` is a symbolic link or a junction. Neither is followed.
pub(super) fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// Whether the link at `path` is a symbolic one, which Git reads, and not a junction, which Git enters.
pub(super) fn is_symbolic(path: &Path) -> bool {
    const IO_REPARSE_TAG_SYMLINK: u32 = 0xA000_000C;
    let mut found = WIN32_FIND_DATAW::default();
    // SAFETY: the path is null-terminated, both pointers outlive the calls, and the handle is closed once.
    unsafe {
        let handle = FindFirstFileW(wide(path).as_ptr(), &mut found);
        handle != INVALID_HANDLE_VALUE
            && FindClose(handle) != 0
            && found.dwReserved0 == IO_REPARSE_TAG_SYMLINK
    }
}

/// Whether `folder` contains a link or cannot be read. One that does not exist contains none.
fn has_link(folder: &Path, deep: bool, except: &[&str]) -> bool {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) => return e.kind() != ErrorKind::NotFound,
    };
    entries.into_iter().any(|entry| {
        let Ok((entry, kind)) = entry.and_then(|e| e.file_type().map(|kind| (e, kind))) else { return true };
        let name = entry.file_name();
        kind.is_symlink() && !except.iter().any(|n| name.eq_ignore_ascii_case(n))
            || deep && kind.is_dir() && has_link(&entry.path(), deep, &[])
    })
}

/// Whether Git, reading the repository made of these directories, could follow a link. The folders of
/// single objects are not looked into: there can be 256 of them.
pub(super) fn holds_link((dir, common): &(PathBuf, PathBuf)) -> bool {
    // Outer folders first: a link among them must not be entered by the next look.
    [dir, common].into_iter().any(|dir| {
        // No question starts a hook or a filter, and some people do share these two folders.
        has_link(dir, false, &["hooks", "lfs"])
            || has_link(&dir.join("info"), false, &[])
            || has_link(&dir.join("refs"), true, &[])
            || has_link(&dir.join("objects"), false, &[])
            || has_link(&dir.join("objects/info"), false, &[])
            || has_link(&dir.join("objects/pack"), false, &[])
    })
}

/// Whether a link stands on the way to `path`, past the folders that lead to `root` as well.
fn crosses_link(root: &Path, path: &Path) -> bool {
    let (Ok(root), Ok(path)) = (std::path::absolute(root), std::path::absolute(path)) else { return true };
    let shared = path.components().zip(root.components()).take_while(|(a, b)| a == b).count();
    let mut at = PathBuf::new();
    path.components().enumerate().any(|(i, part)| {
        at.push(part);
        i >= shared && is_link(&at)
    })
}

/// Git directory and shared directory of a worktree, resolved the way Git does. `None` for any
/// layout that is not a plain repository or a regular linked worktree.
pub(super) fn git_dirs(root: &Path) -> Option<(PathBuf, PathBuf)> {
    let (dir, common) = links(root)?;
    // The same test Git applies. A directory it would reject makes it search the parents instead.
    let genuine = head_is_valid(&dir) && common.join("objects").is_dir() && common.join("refs").is_dir();
    genuine.then_some((dir, common))
}

/// Where `.git` leads, whether or not there is a repository. `None` when that could be another computer,
/// or when Git could read it differently.
pub(super) fn links(root: &Path) -> Option<(PathBuf, PathBuf)> {
    let dot = root.join(".git");
    let near = |target: &Path| same_volume(target, root) && !crosses_link(root, target);
    let kind = std::fs::symlink_metadata(&dot).ok()?.file_type();
    let dir = if kind.is_dir() {
        dot
    } else if kind.is_file() {
        let text = std::fs::read_to_string(&dot).ok()?;
        root.join(pointer(text.strip_prefix("gitdir: ")?)?)
    } else {
        return None;
    };
    if !near(&dir) || is_link(&dir.join("commondir")) {
        return None;
    }
    let link = dir.join("commondir");
    let common =
        if link.exists() { dir.join(pointer(&std::fs::read_to_string(link).ok()?)?) } else { dir.clone() };
    // What Orbit itself opens next. `holds_link` looks at the rest.
    let inside = ["HEAD", "refs", "objects", "config"];
    let plain = |dir: &Path| !inside.iter().any(|name| is_link(&dir.join(name)));
    (near(&common) && plain(&dir) && plain(&common)).then_some((dir, common))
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
    let Some(dirs) = git_dirs(root).filter(|dirs| !holds_link(dirs)) else { return false };
    let (dir, common) = dirs;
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
