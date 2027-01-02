//! The check that comes before every question to Git.
//!
//! Whatever could start a program or lead to another computer is refused before Git reads it. Git is
//! never asked about untracked files: it would look for a repository in each of their folders.

use std::collections::HashSet;
use std::io::ErrorKind;
use std::os::windows::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use super::run::{Error, Output, command, limited, pinned};
use super::trust::{
    git_dirs, has_lfs_link, has_linked_object, is_exact, is_harmless, is_inert, is_link, is_same,
    is_symbolic, links, root_of,
};

/// Time for all checks together, then again for all questions that follow.
const TIME_LIMIT: Duration = Duration::from_secs(5);
/// Bytes read at most for paths or names of settings, and for the index.
const MAX_NAMES: usize = 4 * 1024 * 1024;
const MAX_INDEX: usize = 64 * 1024 * 1024;
/// How the index marks a submodule.
const SUBMODULE: &[u8] = b"160000";

/// Git for a command that the user asked for, without a time limit. The caller has looked at the settings
/// of the repository, or asked the user.
pub(super) fn ready(root: &Path) -> Result<Command, Error> {
    agree(root, Instant::now() + TIME_LIMIT)?;
    pinned(root)
}

/// Checks that Git, looking for a repository from `root`, finds exactly the one read by [`git_dirs`] and
/// accepts its owner. `rev-parse` only prints paths; it starts none of the programs a repository can
/// configure.
fn agree(root: &Path, deadline: Instant) -> Result<(), Error> {
    let (dir, common) = git_dirs(root).ok_or(Error::Untrusted)?;
    let mut cmd = command(root);
    let ceiling = root.parent().unwrap_or(root);
    // A list separator cannot be written there. The comparison below then refuses what Git finds.
    if !ceiling.to_string_lossy().contains(';') {
        cmd.env("GIT_CEILING_DIRECTORIES", ceiling);
    }
    cmd.args(["rev-parse", "--absolute-git-dir", "--git-common-dir", "--show-toplevel"]);
    let out = limited(&mut cmd, Vec::new(), MAX_NAMES, deadline)?.success()?;
    let same = |a: &Path, b: &str| is_same(a, &root.join(b));
    let text = String::from_utf8_lossy(&out.bytes);
    let lines: Vec<&str> = text.lines().collect();
    match lines[..] {
        [d, c, top] if same(&dir, d) && same(&common, c) && same(root, top) => Ok(()),
        _ => Err(Error::Untrusted),
    }
}

/// Whether a name from the index or from a commit stays below the working tree. Windows reads some names
/// that are ordinary elsewhere as a share, a drive or a parent folder.
fn is_inside(name: &str) -> bool {
    !name.contains(['\\', ':']) && name.split('/').all(|part| !part.is_empty() && is_exact(part))
}

/// The folders that lead to `name`, outermost first.
fn parents(name: &str) -> impl Iterator<Item = &str> {
    name.match_indices('/').map(|(at, _)| &name[..at])
}

/// Something in a folder, named without opening it.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    /// Or a symbolic link to a file.
    File,
    Folder,
    /// To a folder.
    Link,
}

/// Everything directly inside `folder`, a path from `root`, except Git's own directory.
pub(super) fn children(root: &Path, folder: &str) -> impl Iterator<Item = (String, Kind)> {
    let entries = std::fs::read_dir(root.join(folder)).into_iter().flatten().flatten();
    entries.filter_map(move |entry| {
        // A folder with an inexact name could stand for a link beside it. Few programs can open one.
        let own = |name: &String| !name.eq_ignore_ascii_case(".git") && is_exact(name);
        let name = entry.file_name().into_string().ok().filter(own)?;
        let path = if folder.is_empty() { name } else { format!("{folder}/{name}") };
        let kind = match entry.file_type().ok()? {
            t if t.is_symlink_dir() => Kind::Link,
            t if t.is_dir() => Kind::Folder,
            _ => Kind::File,
        };
        Some((path, kind))
    })
}

/// Files known to Git, and what is beside them.
pub(super) struct Index {
    /// As `<mode> <hash> <stage>\t<name>`, each ended by a null byte.
    raw: Vec<u8>,
    /// Folders of these files that exist. None of them is a link.
    folders: Vec<String>,
    /// Everything directly inside the working tree and inside these folders.
    pub beside: Vec<(String, Kind)>,
}

impl Index {
    /// Names of files and submodules.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        entries(&self.raw).flatten().map(|(_, name)| name)
    }

    /// Folders that are not untracked: those of the files, and submodules.
    pub fn folders(&self) -> impl Iterator<Item = &str> {
        let submodules = entries(&self.raw).flatten().filter(|(mode, _)| *mode == SUBMODULE);
        self.folders.iter().map(String::as_str).chain(submodules.map(|(_, name)| name))
    }
}

/// Mode and name of each entry, or `None` for one that Orbit and Git could read differently.
fn entries(raw: &[u8]) -> impl Iterator<Item = Option<(&[u8], &str)>> {
    raw.split(|&b| b == 0).filter(|entry| !entry.is_empty()).map(|entry| {
        let tab = entry.iter().position(|&b| b == b'\t')?;
        Some((entry.get(..SUBMODULE.len())?, std::str::from_utf8(&entry[tab + 1..]).ok()?))
    })
}

/// A repository that passed the trust check and can be asked questions.
pub(super) struct Checked {
    pub root: PathBuf,
    /// Settings that disable the content filters of the user.
    filters: Vec<String>,
    deadline: Instant,
}

impl Checked {
    /// For questions about commits and branches only.
    pub fn open(dir: &Path) -> Result<Self, Error> {
        Ok(Self::begin(dir)?.done())
    }

    /// For questions that make Git read the tracked files of the working tree.
    pub fn open_files(dir: &Path) -> Result<(Self, Index), Error> {
        let mut repo = Self::begin(dir)?;
        let index = repo.check_index()?;
        repo.disable_filters()?;
        Ok((repo.done(), index))
    }

    fn begin(dir: &Path) -> Result<Self, Error> {
        let root = root_of(dir).ok_or(Error::NoRepository)?;
        if !is_inert(root) || git_dirs(root).is_none_or(|(_, common)| has_linked_object(&common)) {
            return Err(Error::Untrusted);
        }
        let deadline = Instant::now() + TIME_LIMIT;
        agree(root, deadline)?;
        Ok(Self { root: root.to_owned(), filters: Vec::new(), deadline })
    }

    fn done(self) -> Self {
        Self { deadline: Instant::now() + TIME_LIMIT, ..self }
    }

    pub fn is_late(&self) -> bool {
        Instant::now() >= self.deadline
    }

    /// Git opens every file of the index through whatever links lead to it. Where it finds a folder instead,
    /// it opens the repository in it, even when told to ignore submodules.
    fn check_index(&self) -> Result<Index, Error> {
        let raw = self.ask(MAX_INDEX, &["ls-files", "--stage", "-z"])?;
        if raw.truncated {
            return Err(Error::Git("This repository has too many files".into()));
        }
        // All names first: looking at a single file could already reach another computer.
        let usual = |entry: Option<(&[u8], &str)>| {
            // Git recognises a submodule by a part of the mode. Any other spelling is refused.
            entry.is_some_and(|(mode, name)| {
                matches!(mode, b"100644" | b"100755" | b"120000" | SUBMODULE) && is_inside(name)
            })
        };
        if !entries(&raw.bytes).all(usual) {
            return Err(Error::Untrusted);
        }
        let mut seen = HashSet::new();
        let mut folders = Vec::new();
        for folder in entries(&raw.bytes).flatten().flat_map(|(_, name)| parents(name)) {
            if !seen.insert(folder) {
                continue;
            }
            self.check_time()?;
            match std::fs::symlink_metadata(self.root.join(folder)) {
                Ok(m) if m.file_type().is_symlink() => return Err(Error::Untrusted),
                Ok(m) if m.is_dir() => folders.push(folder.to_owned()),
                _ => {}
            }
        }
        // Listing the folders takes far less time than a look at every file.
        let mut beside = Vec::new();
        for folder in std::iter::once("").chain(folders.iter().map(String::as_str)) {
            self.check_time()?;
            beside.extend(children(&self.root, folder));
        }
        let files: HashSet<&str> =
            beside.iter().filter(|(_, kind)| *kind == Kind::File).map(|(path, _)| path.as_str()).collect();
        let modules = git_dirs(&self.root).ok_or(Error::Untrusted)?.0.join("modules");
        // The others are gone, are a folder now, or have another spelling on disk, such as a short name.
        for (mode, name) in entries(&raw.bytes).flatten().filter(|(_, name)| !files.contains(name)) {
            self.check_time()?;
            let path = self.root.join(name);
            let read = mode == b"120000" && is_symbolic(&path);
            if !read && leads_away(&path, &modules) {
                return Err(Error::Untrusted);
            }
        }
        Ok(Index { raw: raw.bytes, folders, beside })
    }

    fn check_time(&self) -> Result<(), Error> {
        if self.is_late() { Err(Error::TimedOut) } else { Ok(()) }
    }

    /// Refuses a name that leads outside the working tree by itself or through a link.
    pub fn check_name(&self, name: &str) -> Result<(), Error> {
        let safe = is_inside(name) && !parents(name).any(|folder| is_link(&self.root.join(folder)));
        if safe { Ok(()) } else { Err(Error::Untrusted) }
    }

    /// Those of `paths` that Git ignores. It reads rules in the folders that lead to them, not beyond.
    pub fn ignored(&self, paths: &[&str]) -> Result<HashSet<String>, Error> {
        if paths.is_empty() {
            return Ok(HashSet::new());
        }
        // Names are taken literally unless they start with `:`, which Windows does not allow. Without
        // `--no-index`, they would also be patterns for tracked files, which are never ignored.
        let input = paths.join("\0").into_bytes();
        let out = self.run_with(input, MAX_INDEX, &["check-ignore", "--no-index", "--stdin", "-z"])?;
        // Code 1 means that none is ignored.
        let out = if out.code == Some(1) { out } else { out.success()? };
        Ok(String::from_utf8_lossy(&out.bytes).split_terminator('\0').map(str::to_owned).collect())
    }

    /// `.gitattributes` chooses files for the filters that the user installed, such as `git-lfs`. Reading
    /// must not start them: files kept by such a filter then differ as soon as they are touched.
    fn disable_filters(&mut self) -> Result<(), Error> {
        self.filters = filters_off(self.run(MAX_NAMES, FILTER_NAMES)?)?;
        Ok(())
    }

    /// Asks Git, reading at most `max` bytes. The caller judges the exit code.
    pub fn run(&self, max: usize, args: &[&str]) -> Result<Output, Error> {
        self.run_with(Vec::new(), max, args)
    }

    fn run_with(&self, input: Vec<u8>, max: usize, args: &[&str]) -> Result<Output, Error> {
        // Checked again each time, immediately before Git reads it.
        if !is_inert(&self.root) {
            return Err(Error::Untrusted);
        }
        limited(pinned(&self.root)?.args(&self.filters).args(args), input, max, self.deadline)
    }

    /// Like [`Self::run`], when anything but success is an error.
    pub fn ask(&self, max: usize, args: &[&str]) -> Result<Output, Error> {
        self.run(max, args)?.success()
    }
}

/// Lists the settings that name content filters.
const FILTER_NAMES: &[&str] = &["config", "--name-only", "-z", "--get-regexp", r"^filter\."];

/// Settings that turn off every filter named in the answer to [`FILTER_NAMES`].
fn filters_off(out: Output) -> Result<Vec<String>, Error> {
    let names = String::from_utf8_lossy(&out.bytes);
    let mut drivers: Vec<&str> = names
        .split_terminator('\0')
        .filter_map(|key| Some(key.strip_prefix("filter.")?.rsplit_once('.')?.0))
        .collect();
    drivers.sort_unstable();
    drivers.dedup();
    // A name with `=` cannot be written on the command line. Code 1 means that there is no filter.
    if out.truncated || out.code.is_none_or(|c| c > 1) || drivers.iter().any(|d| d.contains('=')) {
        return Err(Error::Untrusted);
    }
    let mut filters = Vec::new();
    for driver in drivers {
        for setting in ["clean=", "smudge=", "process=", "required=false"] {
            filters.extend(["-c".to_owned(), format!("filter.{driver}.{setting}")]);
        }
    }
    Ok(filters)
}

/// Settings for the checkout of a new worktree from `HEAD`. The user's filters run, so that Git LFS files
/// arrive whole, unless the repository could send Git LFS elsewhere: then none runs.
pub(super) fn checkout_filters(root: &Path) -> Result<Vec<String>, Error> {
    let deadline = Instant::now() + TIME_LIMIT;
    let ask = |args: &[&str]| limited(pinned(root)?.args(args), Vec::new(), MAX_NAMES, deadline);
    // A list that could not be read in full counts against the repository.
    let tree = ask(&["ls-tree", "--name-only", "-z", "HEAD"])?;
    let is_setting = |name: &[u8]| name.eq_ignore_ascii_case(b".lfsconfig");
    let committed = tree.code != Some(0) || tree.truncated || tree.bytes.split(|&b| b == 0).any(is_setting);
    let (_, common) = git_dirs(root).ok_or(Error::Untrusted)?;
    // Git also reads remotes from files of these two folders.
    let holds = |name: &str| std::fs::read_dir(common.join(name)).is_ok_and(|mut d| d.next().is_some());
    let old_remotes = holds("remotes") || holds("branches");
    if committed || old_remotes || has_lfs_link(&common) || !has_network_remotes(ask(SERVERS)?) {
        filters_off(ask(FILTER_NAMES)?)
    } else {
        Ok(Vec::new())
    }
}

/// Lists the settings that can tell Git LFS where its server is.
const SERVERS: &[&str] = &[
    "config",
    "-z",
    "--get-regexp",
    r"^(remote\..*\.(url|lfsurl)|lfs\.url|branch\..*\.(remote|pushremote))$",
];

/// Whether every server in the answer to [`SERVERS`] is reached over HTTP, SSH or Git's own protocol. A
/// share would receive the user's credentials, and a path could lead to one through a link.
fn has_network_remotes(out: Output) -> bool {
    // Code 1 means that none is set.
    if out.truncated || out.code.is_none_or(|c| c > 1) {
        return false;
    }
    let text = String::from_utf8_lossy(&out.bytes);
    let settings: Vec<(&str, &str)> =
        text.split_terminator('\0').map(|s| s.split_once('\n').unwrap_or((s, ""))).collect();
    let is_remote = |name: &str| {
        let key = format!("remote.{name}.url");
        name == "." || settings.iter().any(|(k, _)| *k == key)
    };
    settings.iter().all(|&(key, value)| (key.starts_with("branch.") && is_remote(value)) || is_network(value))
}

/// Whether `url` is an address of a network protocol, and not a path.
fn is_network(url: &str) -> bool {
    match url.split_once("://") {
        Some((scheme, _)) => ["https", "http", "ssh", "git"].iter().any(|s| scheme.eq_ignore_ascii_case(s)),
        // `host:path` for SSH. A single letter is a drive, and `x::y` starts a helper.
        None => url.split_once(':').is_some_and(|(host, path)| {
            host.len() > 1 && !host.contains(['/', '\\']) && !path.starts_with(':')
        }),
    }
}

/// Whether Git, looking for a repository in `folder`, could reach another computer. `modules` is where it
/// keeps the repositories of submodules.
fn leads_away(folder: &Path, modules: &Path) -> bool {
    if is_link(folder) {
        return true;
    }
    if let Err(e) = std::fs::symlink_metadata(folder.join(".git")) {
        return !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory);
    }
    let Some(dirs) = links(folder) else { return true };
    let (dir, common) = &dirs;
    // Without these, it is no repository for Git either, which accepts files under these names. The rest of
    // the check would search all of `common`, which could be a whole drive.
    let is_missing = |name: &str| {
        std::fs::symlink_metadata(common.join(name)).is_err_and(|e| e.kind() == ErrorKind::NotFound)
    };
    if is_missing("objects") || is_missing("refs") {
        return false;
    }
    // Git may turn to `modules` when it cannot use what it finds in the folder. Real paths are compared,
    // because Windows has several spellings for one folder. This follows no link inside the repository:
    // `check_index` and `links` refused those on the way to `dir`, and `is_inert` one in place of `modules`.
    let real = |path: &Path| path.canonicalize().ok();
    let is_kept_there = || real(modules).is_some_and(|m| real(dir).is_some_and(|d| d.starts_with(m)));
    let has_second_place = std::fs::symlink_metadata(modules).is_ok() && !is_kept_there();
    has_second_place || !is_harmless(&dirs) || has_linked_object(common)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{test_git, untracked};

    fn repository() -> PathBuf {
        let root = std::env::temp_dir().join(format!("orbit-checked-{}", crate::platform::uuid_v4()));
        std::fs::create_dir_all(&root).unwrap();
        test_git(&root, &["init", "-q"]);
        root
    }

    #[test]
    fn a_question_past_its_time_is_not_answered() {
        let root = repository();
        std::fs::write(root.join("a.txt"), "x").unwrap();
        let (mut repo, index) = Checked::open_files(&root).unwrap();
        assert_eq!(untracked::list(&repo, &index, 10).unwrap(), (vec!["a.txt".to_owned()], false));
        repo.deadline = Instant::now();
        assert_eq!(repo.ask(MAX_NAMES, &["status"]).err(), Some(Error::TimedOut));
        assert_eq!(untracked::list(&repo, &index, 10).unwrap(), (vec![], true));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_failure_without_a_message_is_explained() {
        let root = repository();
        let silent = Checked::open(&root).unwrap().ask(100, &["rev-parse", "--verify", "--quiet", "HEAD"]);
        assert!(matches!(silent, Err(Error::Git(m)) if m.contains('1')));
        std::fs::remove_dir_all(root).unwrap();
    }
}
