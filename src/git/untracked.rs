//! Files that Git does not know, found without asking Git to look for them.
//!
//! `git status` opens whatever a `.git` in an untracked folder points to, which may be a network share.
//! Orbit walks the folders itself and enters no link. Git only tells which names are ignored, so where the
//! two disagree, a line of the list is wrong and nothing else happens.

use std::collections::HashSet;
use std::path::Path;

use super::checked::{Checked, Index, Kind, children};
use super::run::Error;
use super::trust::is_link;

/// Names looked at before giving up, ignored ones included.
const MAX_SEEN: usize = 200_000;

/// Up to `max` untracked files in order, and whether there may be more. A final `/` marks a repository or
/// a link to a folder, which is not entered.
pub(super) fn list(repo: &Checked, index: &Index, max: usize) -> Result<(Vec<String>, bool), Error> {
    // Git on Windows ignores the case of ASCII letters.
    let mut known_files: HashSet<String> = index.names().map(str::to_ascii_lowercase).collect();
    let mut known_folders: HashSet<String> = index.folders().map(str::to_ascii_lowercase).collect();
    // A file can have taken the place of a folder, and a folder that of a file.
    let mut is_new = |(path, kind): &(String, Kind)| {
        let known = if *kind == Kind::Folder { &mut known_folders } else { &mut known_files };
        known.insert(path.to_ascii_lowercase())
    };
    // First beside all tracked files, then inside the folders found there, one level at a time.
    let mut found: Vec<(String, Kind)> = index.beside.iter().filter(|e| is_new(e)).cloned().collect();
    let mut files = Vec::new();
    let mut seen = 0;
    let mut cut = false;
    while !found.is_empty() && !cut {
        seen += found.len();
        let names: Vec<&str> = found.iter().map(|(path, _)| path.as_str()).collect();
        let ignored = match repo.ignored(&names) {
            Err(Error::TimedOut) => {
                cut = true;
                break;
            }
            ignored => ignored?,
        };
        let mut level = Vec::new();
        for (path, kind) in found.drain(..).filter(|(path, _)| !ignored.contains(path)) {
            match kind {
                Kind::File => files.push(path),
                Kind::Folder if !is_repository(&repo.root.join(&path)) => level.push(path),
                Kind::Folder | Kind::Link => files.push(path + "/"),
            }
        }
        cut = files.len() > max;
        for folder in &level {
            cut |= repo.is_late() || seen + found.len() > MAX_SEEN;
            if cut {
                break;
            }
            found.extend(children(&repo.root, folder).filter(&mut is_new));
        }
    }
    files.sort_unstable();
    files.truncate(max);
    Ok((files, cut))
}

/// Whether `folder` looks like a repository. Does not open what its `.git` points to.
fn is_repository(folder: &Path) -> bool {
    let is_file = |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file());
    let git = folder.join(".git");
    is_file(&git) || !is_link(&git) && is_file(&git.join("HEAD"))
}
