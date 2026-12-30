//! What changed in a repository: files, differences, commits and branches. Reads only.
//!
//! Every function starts Git and may take seconds: call them from a worker thread.

use std::ops::Range;
use std::path::Path;

use super::Error;
use super::checked::Checked;
use super::untracked;

/// Files listed at most in [`Changes`].
pub const MAX_FILES: usize = 2000;
/// Bytes read at most for one [`Diff`].
pub const MAX_DIFF: usize = 2 * 1024 * 1024;
/// Commits listed by [`log`].
pub const COMMITS: usize = 50;
/// Branches listed by [`branches`].
const MAX_BRANCHES: usize = 1000;
/// Bytes read at most for a list. Enough for [`MAX_FILES`] entries with very long names.
const MAX_LIST: usize = 4 * 1024 * 1024;
/// The tree without files, known to every Git. Repositories with another hash than SHA-1 declare it in
/// a setting that the trust check refuses.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Head {
    Branch(String),
    /// A branch without any commit yet.
    Unborn(String),
    /// Start of the commit's hash.
    Detached(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    pub name: String,
    /// Commits ahead and behind. `None` when the upstream branch no longer exists.
    pub distance: Option<(u32, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Added,
    Modified,
    Deleted,
    Renamed,
    /// A file became a link, or the opposite.
    TypeChanged,
    Conflicted,
    Untracked,
}

/// One file that differs from the last commit.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Change {
    /// Relative to the working tree, with `/` separators. A final `/` marks a repository inside this one,
    /// or a link to a folder. Neither is looked into.
    pub path: String,
    /// Previous path of a renamed file.
    pub from: Option<String>,
    pub kind: Kind,
    /// Some of the change is in the index.
    pub staged: bool,
    /// Some of the change is only in the working tree.
    pub unstaged: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changes {
    pub head: Head,
    pub upstream: Option<Upstream>,
    pub files: Vec<Change>,
    /// There may be more files than listed.
    pub truncated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// Start of a block of changes.
    Hunk,
    Context,
    Added,
    Removed,
    /// Remark by Git, such as a missing end of line.
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    /// Line number before the change.
    pub old: Option<u32>,
    /// Line number after the change.
    pub new: Option<u32>,
    text: Range<u32>,
}

/// Difference of one file between the last commit and the working tree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    raw: String,
    pub lines: Vec<DiffLine>,
    pub binary: bool,
    /// The difference is longer than what was read.
    pub truncated: bool,
}

impl Diff {
    pub fn text(&self, line: &DiffLine) -> &str {
        &self.raw[line.text.start as usize..line.text.end as usize]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub hash: String,
    /// Seconds since 1970, as written by the author.
    pub time: i64,
    pub author: String,
    pub subject: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub current: bool,
    pub upstream: Option<String>,
    /// Date of the last commit, in seconds since 1970.
    pub time: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing<T> {
    pub items: Vec<T>,
    /// There are more than listed. A log that simply has more than [`COMMITS`] commits is not cut.
    pub truncated: bool,
}

/// State of the working tree that contains `dir`.
pub fn changes(dir: &Path) -> Result<Changes, Error> {
    let (repo, index) = Checked::open_files(dir)?;
    let args = [
        "status",
        "--porcelain=v2",
        "--branch",
        "--ahead-behind",
        "-z",
        "--untracked-files=no",
        "--find-renames",
        "--ignore-submodules=all",
    ];
    let out = repo.ask(MAX_LIST, &args)?;
    let mut changes = parse_status(&complete(&out.bytes, 0, out.truncated), out.truncated);
    let (files, more) = untracked::list(&repo, &index, MAX_FILES - changes.files.len())?;
    changes.truncated |= more;
    changes.files.extend(files.into_iter().map(|path| Change {
        path,
        from: None,
        kind: Kind::Untracked,
        staged: false,
        unstaged: true,
    }));
    Ok(changes)
}

/// Text up to the last `end`, so that a cut answer never yields half a record.
fn complete(bytes: &[u8], end: u8, truncated: bool) -> String {
    let length = match truncated {
        true => bytes.iter().rposition(|&b| b == end).map_or(0, |i| i + 1),
        false => bytes.len(),
    };
    String::from_utf8_lossy(&bytes[..length]).into_owned()
}

fn parse_status(text: &str, mut truncated: bool) -> Changes {
    let (mut hash, mut branch, mut upstream, mut distance) = ("", "", None, None);
    let mut files = Vec::new();
    let mut records = text.split_terminator('\0');
    while let Some(record) = records.next() {
        let (tag, rest) = record.split_once(' ').unwrap_or((record, ""));
        // Fields before the path, which may itself contain spaces.
        let path = |fields: usize| rest.splitn(fields + 1, ' ').nth(fields).unwrap_or_default();
        let found = match tag {
            "#" => {
                match rest.split_once(' ') {
                    Some(("branch.oid", v)) => hash = v,
                    Some(("branch.head", v)) => branch = v,
                    Some(("branch.upstream", v)) => upstream = Some(v.to_owned()),
                    Some(("branch.ab", v)) => distance = parse_distance(v),
                    _ => {}
                }
                None
            }
            "1" => entry(rest, path(7), None),
            "2" => entry(rest, path(8), records.next()),
            "u" => entry(rest, path(9), None).map(|c| Change { kind: Kind::Conflicted, ..c }),
            _ => None,
        };
        files.extend(found);
        if files.len() > MAX_FILES {
            files.truncate(MAX_FILES);
            truncated = true;
            break;
        }
    }
    let head = match (hash, branch) {
        (hash, "(detached)") => Head::Detached(hash.chars().take(8).collect()),
        ("(initial)", branch) => Head::Unborn(branch.to_owned()),
        (_, branch) => Head::Branch(branch.to_owned()),
    };
    Changes { head, upstream: upstream.map(|name| Upstream { name, distance }), files, truncated }
}

/// `+2 -1`
fn parse_distance(text: &str) -> Option<(u32, u32)> {
    let (ahead, behind) = text.split_once(' ')?;
    Some((ahead.strip_prefix('+')?.parse().ok()?, behind.strip_prefix('-')?.parse().ok()?))
}

/// A file known to Git. `states` starts with one letter for the index and one for the working tree.
/// `None` when nothing differs from the last commit.
fn entry(states: &str, path: &str, from: Option<&str>) -> Option<Change> {
    let mut letters = states.chars();
    let (index, tree) = (letters.next()?, letters.next()?);
    let (path, from, kind) = match (index, tree) {
        // New in the index, then deleted: only the old name of a renamed file is missing.
        ('A' | 'C', 'D') => return None,
        ('R', 'D') => (from?, None, Kind::Deleted),
        (_, 'D') => (path, None, Kind::Deleted),
        ('R', _) | (_, 'R') => (path, from, Kind::Renamed),
        // Copies are asked for by a setting of the user. The original did not change.
        ('A' | 'C', _) | (_, 'A' | 'C') => (path, None, Kind::Added),
        ('D', _) => (path, None, Kind::Deleted),
        ('T', _) | (_, 'T') => (path, None, Kind::TypeChanged),
        _ => (path, None, Kind::Modified),
    };
    Some(Change {
        path: path.to_owned(),
        from: from.map(str::to_owned),
        kind,
        staged: index != '.',
        unstaged: tree != '.',
    })
}

/// Difference of one file reported by [`changes`]. Empty for a folder or a link that Git does not know.
pub fn diff(dir: &Path, change: &Change) -> Result<Diff, Error> {
    if change.path.ends_with('/') {
        return Ok(Diff::default());
    }
    let (repo, _) = Checked::open_files(dir)?;
    for name in change.from.iter().chain([&change.path]) {
        repo.check_name(name)?;
    }
    let options = [
        "--literal-pathspecs",
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        // Another format starts Git inside a submodule, with settings that were not checked.
        "--submodule=short",
        "--no-color",
        "--find-renames",
        "--ignore-submodules=all",
    ];
    let out = if change.kind == Kind::Untracked {
        // Git would go through a folder, and through the links in it.
        if std::fs::symlink_metadata(repo.root.join(&change.path)).is_ok_and(|m| !m.is_file()) {
            return Ok(Diff::default());
        }
        // A file may be called `-`, which alone would mean the standard input.
        let path = format!("./{}", change.path);
        let args = [&options[..], &["--no-index", "--", "/dev/null", &path]].concat();
        let out = repo.run(MAX_DIFF, &args)?;
        // Without a repository, 1 means both "different" and "cannot be read".
        if out.code == Some(1) && out.bytes.is_empty() || out.code.is_some_and(|c| c > 1) {
            return Err(Error::Git(out.message));
        }
        out
    } else {
        let ask = |base| {
            let mut args = [&options[..], &[base, "--"]].concat();
            args.extend(change.from.as_deref());
            args.push(&change.path);
            repo.ask(MAX_DIFF, &args)
        };
        match ask("HEAD") {
            Err(Error::Git(_)) if !has_commits(&repo)? => ask(EMPTY_TREE)?,
            answer => answer?,
        }
    };
    Ok(parse_diff(complete(&out.bytes, b'\n', out.truncated), out.truncated))
}

fn has_commits(repo: &Checked) -> Result<bool, Error> {
    Ok(repo.run(MAX_LIST, &["rev-parse", "--verify", "--quiet", "HEAD"])?.code == Some(0))
}

fn parse_diff(raw: String, truncated: bool) -> Diff {
    let mut lines = Vec::new();
    let mut binary = false;
    // Next line numbers, and lines still expected in the current block. Only these counts tell a removed
    // line that starts with dashes from the header of a file.
    let (mut old, mut new, mut old_left, mut new_left) = (0, 0, 0, 0);
    let mut start = 0;
    for line in raw.split_terminator('\n') {
        let end = start + line.len();
        let mut push = |kind, old, new, skip| {
            lines.push(DiffLine { kind, old, new, text: (start + skip) as u32..end as u32 });
        };
        if line.starts_with('\\') {
            push(LineKind::Note, None, None, 2);
        } else if old_left > 0 || new_left > 0 {
            match line.as_bytes().first() {
                Some(b'+') => {
                    push(LineKind::Added, None, Some(new), 1);
                    (new, new_left) = (new + 1, new_left - 1);
                }
                Some(b'-') => {
                    push(LineKind::Removed, Some(old), None, 1);
                    (old, old_left) = (old + 1, old_left - 1);
                }
                // A setting of the user drops the space in front of an empty line.
                first => {
                    push(LineKind::Context, Some(old), Some(new), first.is_some() as usize);
                    (old, old_left, new, new_left) = (old + 1, old_left - 1, new + 1, new_left - 1);
                }
            }
        } else if let Some((from, to)) = parse_hunk(line) {
            push(LineKind::Hunk, None, None, 0);
            ((old, old_left), (new, new_left)) = (from, to);
        } else if line.starts_with("Binary files ") {
            binary = true;
        }
        start = end + 1;
    }
    Diff { raw, lines, binary, truncated }
}

/// First line and number of lines on each side of `@@ -1,5 +1,6 @@`.
fn parse_hunk(line: &str) -> Option<((u32, i64), (u32, i64))> {
    let (old, rest) = line.strip_prefix("@@ -")?.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    let side = |text: &str| {
        let (first, count) = text.split_once(',').unwrap_or((text, "1"));
        Some((first.parse().ok()?, count.parse().ok()?))
    };
    Some((side(old)?, side(new)?))
}

/// Last commits, newest first. Empty in a repository without commits.
pub fn log(dir: &Path) -> Result<Listing<Commit>, Error> {
    let repo = Checked::open(dir)?;
    let count = format!("--max-count={COMMITS}");
    let format = "--format=%H%x00%at%x00%an%x00%s";
    let args = ["log", &count, "-z", "--encoding=UTF-8", format, "HEAD", "--"];
    let out = match repo.ask(MAX_LIST, &args) {
        Err(Error::Git(_)) if !has_commits(&repo)? => {
            return Ok(Listing { items: Vec::new(), truncated: false });
        }
        answer => answer?,
    };
    let text = complete(&out.bytes, 0, out.truncated);
    let fields: Vec<&str> = text.split_terminator('\0').collect();
    let commit = |f: &[&str]| Commit {
        hash: f[0].to_owned(),
        time: f[1].parse().unwrap_or_default(),
        author: f[2].to_owned(),
        subject: f[3].to_owned(),
    };
    Ok(Listing { items: fields.chunks_exact(4).map(commit).collect(), truncated: out.truncated })
}

/// Local branches, most recently changed first.
pub fn branches(dir: &Path) -> Result<Listing<Branch>, Error> {
    let repo = Checked::open(dir)?;
    let count = format!("--count={}", MAX_BRANCHES + 1);
    let format = "--format=%(HEAD)%00%(committerdate:unix)%00%(upstream:short)%00%(refname:lstrip=2)";
    let out = repo.ask(MAX_LIST, &["for-each-ref", &count, "--sort=-committerdate", format, "refs/heads"])?;
    let text = complete(&out.bytes, b'\n', out.truncated);
    let branch = |line: &str| {
        let mut fields = line.split('\0');
        let (mark, time, upstream, name) = (fields.next()?, fields.next()?, fields.next()?, fields.next()?);
        Some(Branch {
            name: name.to_owned(),
            current: mark == "*",
            upstream: (!upstream.is_empty()).then(|| upstream.to_owned()),
            time: time.parse().unwrap_or_default(),
        })
    };
    let mut items: Vec<Branch> = text.lines().filter_map(branch).collect();
    let truncated = out.truncated || items.len() > MAX_BRANCHES;
    items.truncate(MAX_BRANCHES);
    Ok(Listing { items, truncated })
}
