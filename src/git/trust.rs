//! What makes a repository safe to read, judged from its files without starting Git.
//!
//! A repository is data from someone else. Its settings can name programs, and its links can lead to a
//! network share, which would receive the user's credentials.

use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf, Prefix};

use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW};

use super::folder::plain;
use crate::platform::wide;

/// Working tree that contains `dir`, a folder from [`real_folder`], whatever its `.git` is worth.
pub(super) fn root_of(dir: &Path) -> Option<&Path> {
    // Without following a link, which could already lead to another computer.
    dir.ancestors().find(|a| std::fs::symlink_metadata(a.join(".git")).is_ok())
}

pub(super) fn prefix(path: &Path) -> Option<Prefix<'_>> {
    match path.components().next() {
        Some(Component::Prefix(prefix)) => Some(prefix.kind()),
        _ => None,
    }
}

/// Whether `target` lives on a local drive, or on the same share as the worktree itself.
fn same_volume(target: &Path, root: &Path) -> bool {
    match prefix(target) {
        Some(Prefix::Disk(_) | Prefix::VerbatimDisk(_)) => true,
        Some(kind) => prefix(root) == Some(kind),
        None => false,
    }
}

/// Whether every program takes `name`, one part of a path, for the same thing. Windows drops a final space
/// or dot, but not always: a link called `x ` can then be seen as a missing `x`, and still be followed.
pub(super) fn is_exact(name: &str) -> bool {
    !name.ends_with(['.', ' '])
}

/// Reads a path as Git does: only the line ending is dropped. Values that Git and this reader could
/// understand differently are refused.
fn pointer(text: &str) -> Option<&str> {
    let path = text.trim_end_matches(['\r', '\n']);
    // Back from a folder is refused: if that is a link, Windows and Git may not agree on where it ends.
    let mut entered = false;
    let exact = path.split(['/', '\\']).all(|part| match part {
        "." => true,
        ".." => !entered,
        name => {
            entered = true;
            is_exact(name)
        }
    });
    // Not `//host//share`, a share for Windows and a folder of this drive for Rust. Not `C:x` either: it
    // depends on the folder that a program is in.
    let at = Path::new(path);
    let relative = || !matches!(at.components().next(), Some(Component::Prefix(_) | Component::RootDir));
    let clear = at.is_absolute() || relative();
    let plain = !path.is_empty() && path.trim() == path && !path.contains(char::is_control);
    (plain && exact && clear).then_some(path)
}

/// Like [`pointer`], for the place of a linked worktree. One made in WSL or in a container has a path such as
/// `/home/x`, which Windows and Git take for a folder of the current drive.
fn tree_pointer(text: &str) -> Option<&str> {
    let path = text.trim_end_matches(['\r', '\n']);
    match path.strip_prefix('/') {
        // Not `/??/UNC/host`, which could reach a share.
        Some(rest) if !rest.starts_with('/') => {
            let ordinary = Path::new(rest).components().all(|c| matches!(c, Component::Normal(_)));
            (ordinary && !rest.contains(['?', ':']) && pointer(rest).is_some()).then_some(path)
        }
        _ => pointer(path),
    }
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

/// Whether Git, reading the repository made of these directories, could be led elsewhere by a link.
fn holds_link(dir: &Path, common: &Path) -> bool {
    has_link(common, "") || dir != common && has_link(dir, "")
}

/// Whether `folder`, at the place `within` a Git directory, holds a link or cannot be searched.
fn has_link(folder: &Path, within: &str) -> bool {
    /// Far more than any tool makes. Each level takes room on the stack.
    const MAX_DEPTH: usize = 32;
    if within.matches('/').count() > MAX_DEPTH {
        return true;
    }
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) => return e.kind() != ErrorKind::NotFound,
    };
    entries.into_iter().any(|entry| {
        let Ok((entry, kind)) = entry.and_then(|e| e.file_type().map(|kind| (e, kind))) else { return true };
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        match (within, &*name) {
            // No question starts a hook or a filter, and some people do share these two folders.
            ("", "hooks" | "lfs") => false,
            _ if kind.is_symlink() || !is_exact(&name) => true,
            // Submodules are judged when Git would open them.
            ("", "modules") => false,
            // Single objects. There can be 256 of these folders, with thousands of files: `has_linked_object`
            // searches them once per question, not before each start of Git.
            ("/objects", part) if part.len() == 2 => false,
            _ => kind.is_dir() && has_link(&entry.path(), &format!("{within}/{name}")),
        }
    })
}

/// Whether the folder of Git LFS, which only a checkout opens, is a link or holds one.
pub(super) fn has_lfs_link(common: &Path) -> bool {
    let folder = common.join("lfs");
    is_link(&folder) || has_link(&folder, "/lfs")
}

/// Whether a folder of single objects holds a link, which [`is_harmless`] does not tell.
pub(super) fn has_linked_object(common: &Path) -> bool {
    let entries = match std::fs::read_dir(common.join("objects")) {
        Ok(entries) => entries,
        Err(e) => return e.kind() != ErrorKind::NotFound,
    };
    entries.into_iter().any(|entry| {
        let Ok((entry, kind)) = entry.and_then(|e| e.file_type().map(|kind| (e, kind))) else { return true };
        // The place is not that of single objects any more, so nothing in it is left out.
        entry.file_name().len() == 2 && (kind.is_symlink() || has_link(&entry.path(), "/objects/single"))
    })
}

/// Whether nothing in the repository made of these directories starts a program or leads elsewhere.
pub(super) fn is_harmless((dir, common): &(PathBuf, PathBuf)) -> bool {
    // An unfinished repository inside another one may have no settings.
    let inert = match std::fs::read_to_string(common.join("config")) {
        Ok(text) => config_is_inert(&text),
        Err(e) => e.kind() == ErrorKind::NotFound,
    };
    // Then links, which the last looks would follow.
    if !inert || holds_link(dir, common) {
        return false;
    }
    let elsewhere =
        [dir.join("config.worktree"), common.join("config.worktree"), common.join("objects/info/alternates")];
    !elsewhere.iter().any(|p| p.exists())
}

/// Whether a link stands on the way to `path`, past the folders that lead to `root` as well. One that
/// [`leads_toward`] `root` does not count.
fn crosses_link(root: &Path, path: &Path) -> bool {
    let (Ok(root), Ok(path)) = (std::path::absolute(root), std::path::absolute(path)) else { return true };
    let shared = path.components().zip(root.components()).take_while(|(a, b)| a == b).count();
    let mut at = PathBuf::new();
    path.components().enumerate().any(|(i, part)| {
        at.push(part);
        i >= shared && is_link(&at) && !leads_toward(&at, &root)
    })
}

/// Whether the link at `link` leads to a folder on the way to `root`, as the junction left where a folder was
/// moved from does. `root` is a real folder, so no other link follows. The target is read, not followed.
fn leads_toward(link: &Path, root: &Path) -> bool {
    let folded = |path: &Path| PathBuf::from(plain(path).to_string_lossy().to_ascii_lowercase());
    // An empty or relative target would say nothing about where the link leads.
    std::fs::read_link(link)
        .is_ok_and(|target| target.is_absolute() && folded(root).starts_with(folded(&target)))
}

/// What Git keeps in `.git/worktrees` about one linked worktree.
pub(super) struct Record {
    pub dir: PathBuf,
    /// Folder of the worktree, which may be gone. `None` when the record could lead to another computer, or
    /// when Git could read it differently.
    pub tree: Option<PathBuf>,
}

/// Every record that Git would read in the repository of `root`. No link is followed.
pub(super) fn records(root: &Path, common: &Path) -> Vec<Record> {
    let folder = common.join("worktrees");
    let astray = |dir: PathBuf| Record { dir, tree: None };
    if is_link(&folder) {
        return vec![astray(folder)];
    }
    let entries = match std::fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Vec::new(),
        Err(_) => return vec![astray(folder)],
    };
    let record = |entry: std::io::Result<std::fs::DirEntry>| {
        let Ok((dir, kind)) = entry.and_then(|e| Ok((e.path(), e.file_type()?))) else {
            return Some(astray(folder.clone()));
        };
        // Git passes over a file, and over a folder that does not name a worktree.
        if kind.is_file() {
            return None;
        }
        let exact = dir.file_name().is_some_and(|name| is_exact(&name.to_string_lossy()));
        if kind.is_symlink() || !exact || has_link(&dir, "/worktrees/one") {
            return Some(astray(dir));
        }
        let near = |link: &str| Some(dir.join(link)).filter(|target| is_near(target, root));
        let link = match std::fs::read_to_string(dir.join("gitdir")) {
            Ok(text) if text.is_empty() => return None,
            // Before 2.48, Git took a relative path from the folder it runs in, not from the record.
            Ok(text) => tree_pointer(&text).filter(|link| is_near(&root.join(link), root)).and_then(near),
            Err(e) if e.kind() == ErrorKind::NotFound => return None,
            Err(_) => None,
        };
        // Git looks for the branch of the record in the shared directory that it names: only this one is judged.
        let shares = match std::fs::read_to_string(dir.join("commondir")) {
            Ok(text) => pointer(&text).and_then(near).is_some_and(|named| is_same(&named, common)),
            Err(e) => e.kind() == ErrorKind::NotFound,
        };
        let tree = link.filter(|_| shares).and_then(|link| Some(link.parent()?.to_owned()));
        Some(Record { dir, tree })
    };
    entries.filter_map(record).collect()
}

/// Whether two paths lead to the same place, whatever their spelling. Follows links.
pub(super) fn is_same(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Whether `target` is on this computer, or on the share of `root`, without a link on the way, except
/// one that [`leads_toward`] `root`.
fn is_near(target: &Path, root: &Path) -> bool {
    same_volume(target, root) && !crosses_link(root, target)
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
    let kind = std::fs::symlink_metadata(&dot).ok()?.file_type();
    let dir = if kind.is_dir() {
        dot
    } else if kind.is_file() {
        let text = std::fs::read_to_string(&dot).ok()?;
        root.join(pointer(text.strip_prefix("gitdir: ")?)?)
    } else {
        return None;
    };
    if !is_near(&dir, root) || is_link(&dir.join("commondir")) {
        return None;
    }
    let link = dir.join("commondir");
    let common =
        if link.exists() { dir.join(pointer(&std::fs::read_to_string(link).ok()?)?) } else { dir.clone() };
    // What Orbit itself opens next. `is_harmless` looks at the rest.
    let inside = ["HEAD", "refs", "objects", "config"];
    let plain = |dir: &Path| !inside.iter().any(|name| is_link(&dir.join(name)));
    (is_near(&common, root) && plain(&dir) && plain(&common)).then_some((dir, common))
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
    git_dirs(root).is_some_and(|dirs| is_harmless(&dirs) && dirs.1.join("config").is_file())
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
        let (key, value) = line.split_once('=').unwrap_or((line, ""));
        let key = key.trim().to_ascii_lowercase();
        // For a submodule of unknown format, Git goes on to another place, which nobody has judged.
        let known = key != "repositoryformatversion" || matches!(value.trim(), "0" | "1");
        known && is_inert_key(&section, &key)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_that_git_and_orbit_could_read_differently_is_refused() {
        for path in ["C:/x/.git", r"C:\x\.git", "../../x/.git", "./x", "x", "//host/share/x", "a b/é"] {
            assert_eq!(pointer(&format!("{path}\n")), Some(path));
        }
        // A share in the eyes of Windows, a folder of this drive in those of Rust.
        for path in ["//host", "//host/", "//host//share", "///host/share", r"\??\UNC\host\share", "/x"] {
            assert_eq!(pointer(path), None, "{path}");
        }
        // Back from a folder that could be a link. Windows and Git may not agree on where that ends.
        for path in ["x/../y", r"..\x\..\y", "C:/x/../y", "./x/.."] {
            assert_eq!(pointer(path), None, "{path}");
        }
        // Relative to the folder that each program is in.
        assert_eq!(pointer("C:x"), None);
        for path in ["/home/ada/x/.git", "//host/share/x/.git", "C:/x/.git", "../../x/.git"] {
            assert_eq!(tree_pointer(&format!("{path}\n")), Some(path));
        }
        for path in ["//host/", "//host//share", "///host/share", "/??/UNC/host/share", r"\??\UNC\host\share"]
        {
            assert_eq!(tree_pointer(path), None, "{path}");
        }
        for path in [r"/\host\share", "/../x", "/C:/x", "/x/../y", "/x./y", "/", r"\x"] {
            assert_eq!(tree_pointer(path), None, "{path}");
        }
        for path in ["way /x", "way./x", "x ", "x.", "x...", "", "a\nb"] {
            assert_eq!(pointer(path), None, "{path}");
        }
    }

    #[test]
    fn a_linked_folder_of_single_objects_is_not_entered() {
        let base = std::env::temp_dir().join(format!("orbit-trust-{}", crate::platform::uuid_v4()));
        let (common, empty) = (base.join("common"), base.join("empty"));
        std::fs::create_dir_all(common.join("objects/12")).unwrap();
        std::fs::create_dir_all(&empty).unwrap();
        assert!(!has_linked_object(&common));
        // Nothing in the target tells that it was reached through a link.
        crate::git::test_junction(&common.join(r"objects\ab"), &empty);
        assert!(has_linked_object(&common));
        std::fs::remove_dir_all(base).unwrap();
    }
}
