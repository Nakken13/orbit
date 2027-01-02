//! Read-only questions to Git, on real temporary repositories.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use parking_lot::{Mutex, MutexGuard};

use orbit::git::conflicts::Place;
use orbit::git::query::{self, Change, Changes, Diff, Head, Kind, LineKind, Upstream};
use orbit::git::{Error, create_worktree, worktrees};

/// Tests take turns: dozens of Git processes at once would reach the time limit on a busy computer.
static TURN: Mutex<()> = Mutex::new(());

/// A temporary repository, removed at the end.
struct Repo {
    _turn: MutexGuard<'static, ()>,
    base: PathBuf,
    root: PathBuf,
}

impl Repo {
    /// Without any commit.
    fn empty() -> Self {
        Self::at("demo")
    }

    fn at(path: &str) -> Self {
        let base = std::env::temp_dir().join(format!("orbit-query-{}", orbit::platform::uuid_v4()));
        let root = base.join(path);
        std::fs::create_dir_all(&root).unwrap();
        let repo = Self { _turn: TURN.lock(), base, root };
        repo.git(&["init", "-q", "-b", "main"]);
        let config = repo.root.join(".git/config");
        let text = std::fs::read_to_string(&config).unwrap();
        std::fs::write(config, format!("{text}[core]\n\tautocrlf = false\n")).unwrap();
        repo
    }

    /// With one commit that holds the given files.
    fn with(files: &[(&str, &str)]) -> Self {
        let repo = Self::empty();
        repo.commit("first", files);
        repo
    }

    fn git(&self, args: &[&str]) -> String {
        git(&self.root, args)
    }

    fn write(&self, path: &str, text: impl AsRef<[u8]>) {
        let path = self.root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn commit(&self, message: &str, files: &[(&str, &str)]) {
        for (path, text) in files {
            self.write(path, text);
        }
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", message]);
    }

    /// Records `sub` as a submodule that was not fetched.
    fn record_submodule(&self) {
        let hash = self.git(&["rev-parse", "HEAD"]);
        self.git(&["update-index", "--add", "--cacheinfo", &format!("160000,{hash},sub")]);
    }

    /// Gives `sub` its repository, in the place of submodules.
    fn fetch_submodule(&self) {
        std::fs::create_dir_all(self.root.join("sub")).unwrap();
        std::fs::create_dir_all(self.root.join(".git/modules")).unwrap();
        git(&self.root.join("sub"), &["init", "-q", "--separate-git-dir", "../.git/modules/sub"]);
    }

    fn changes(&self) -> Changes {
        query::changes(&self.root).unwrap()
    }

    fn change(&self, path: &str) -> Change {
        let changes = self.changes();
        changes.files.iter().find(|f| f.path == path).unwrap_or_else(|| panic!("{path}: {changes:?}")).clone()
    }

    fn diff(&self, path: &str) -> Diff {
        query::diff(&self.root, &self.change(path)).unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

/// Git as a user would run it, but without the settings of this computer.
fn command(dir: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new("git");
    cmd.args(["-c", "user.name=Ada", "-c", "user.email=ada@example.invalid"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "NUL");
    cmd
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = command(dir, args).output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// Lines of a difference as `kind old new text`.
fn shown(diff: &Diff) -> Vec<String> {
    let number = |n: Option<u32>| n.map_or("-".into(), |n| n.to_string());
    let line = |l| {
        let l: &query::DiffLine = l;
        let kind = match l.kind {
            LineKind::Hunk => '@',
            LineKind::Context => ' ',
            LineKind::Added => '+',
            LineKind::Removed => '-',
            LineKind::Note => '\\',
        };
        format!("{kind} {} {} {}", number(l.old), number(l.new), diff.text(l))
    };
    diff.lines.iter().map(line).collect()
}

#[test]
fn changed_files_have_their_kind() {
    let long = "a\nb\nc\nd\ne\nf\n";
    let repo = Repo::with(&[
        ("edited.txt", "one\n"),
        ("staged.txt", "one\n"),
        ("both.txt", "one\n"),
        ("gone.txt", "one\n"),
        ("unindexed.txt", "one\n"),
        ("old name.txt", long),
        ("same.txt", "one\n"),
    ]);
    repo.write("staged.txt", "two\n");
    repo.write("both.txt", "two\n");
    repo.write("new.txt", "new\n");
    repo.git(&["mv", "old name.txt", "new name.txt"]);
    repo.git(&["rm", "-q", "gone.txt"]);
    repo.git(&["add", "staged.txt", "both.txt", "new.txt"]);
    repo.write("both.txt", "three\n");
    repo.write("edited.txt", "two\n");
    std::fs::remove_file(repo.root.join("unindexed.txt")).unwrap();
    repo.write("dir/é [1].txt", "x\n");
    repo.write("dir/two.txt", "x\n");

    let changes = repo.changes();
    assert_eq!(changes.head, Head::Branch("main".into()));
    assert_eq!((changes.upstream, changes.truncated), (None, false));
    let mut found: Vec<_> = changes
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.from.as_deref(), f.kind, f.staged, f.unstaged))
        .collect();
    found.sort_by_key(|f| f.0);
    assert_eq!(
        found,
        [
            ("both.txt", None, Kind::Modified, true, true),
            ("dir/two.txt", None, Kind::Untracked, false, true),
            ("dir/é [1].txt", None, Kind::Untracked, false, true),
            ("edited.txt", None, Kind::Modified, false, true),
            ("gone.txt", None, Kind::Deleted, true, false),
            ("new name.txt", Some("old name.txt"), Kind::Renamed, true, false),
            ("new.txt", None, Kind::Added, true, false),
            ("staged.txt", None, Kind::Modified, true, false),
            ("unindexed.txt", None, Kind::Deleted, false, true),
        ]
    );
    std::fs::rename(repo.root.join("same.txt"), repo.root.join("SAME.txt")).unwrap();
    let below = query::changes(&repo.root.join("dir")).unwrap();
    assert_eq!(below.files.len(), 9, "a subfolder shows the whole working tree, from its root");
}

#[test]
fn a_file_deleted_after_staging_is_compared_with_the_last_commit() {
    let repo = Repo::with(&[("old.txt", "a\nb\nc\n")]);
    repo.git(&["mv", "old.txt", "new.txt"]);
    repo.write("brief.txt", "x\n");
    repo.git(&["add", "brief.txt"]);
    std::fs::remove_file(repo.root.join("new.txt")).unwrap();
    std::fs::remove_file(repo.root.join("brief.txt")).unwrap();
    let files = repo.changes().files;
    let gone =
        Change { path: "old.txt".into(), from: None, kind: Kind::Deleted, staged: true, unstaged: true };
    assert_eq!(files, [gone], "the other names never were in a commit");
    assert_eq!(repo.diff("old.txt").lines.len(), 4);
}

#[test]
fn ignored_files_are_left_out_and_nested_repositories_stay_closed() {
    let repo = Repo::with(&[(".gitignore", "out/\n")]);
    repo.write("out/log.txt", "x");
    repo.write("inner/file.txt", "x");
    repo.write("[out]/deep/é.txt", "x");
    repo.write("[out]/out/é.txt", "x");
    git(&repo.root.join("inner"), &["init", "-q"]);
    let change = repo.change("inner/");
    assert_eq!(repo.changes().files, [repo.change("[out]/deep/é.txt"), change.clone()]);
    assert_eq!(query::diff(&repo.root, &change).unwrap(), Diff::default());
}

#[test]
fn a_repository_without_commits_answers_every_question() {
    let repo = Repo::empty();
    assert_eq!(repo.changes().head, Head::Unborn("main".into()));
    assert_eq!(repo.changes().files, []);
    assert_eq!(query::log(&repo.root).unwrap().items, []);
    assert_eq!(query::branches(&repo.root).unwrap().items, []);
    repo.write("staged.txt", "one\n");
    repo.git(&["add", "staged.txt"]);
    assert_eq!(repo.change("staged.txt").kind, Kind::Added);
    assert_eq!(shown(&repo.diff("staged.txt")), ["@ - - @@ -0,0 +1 @@", "+ - 1 one"]);
}

#[test]
fn a_detached_head_shows_its_commit() {
    let repo = Repo::with(&[("a.txt", "one\n")]);
    repo.git(&["checkout", "-q", "--detach"]);
    let hash = repo.git(&["rev-parse", "HEAD"]);
    assert_eq!(repo.changes().head, Head::Detached(hash[..8].into()));
    assert_eq!(query::log(&repo.root).unwrap().items[0].hash, hash);
    let branches = query::branches(&repo.root).unwrap().items;
    assert_eq!((branches[0].name.as_str(), branches[0].current), ("main", false));
}

#[test]
fn a_linked_worktree_shows_its_own_state() {
    let repo = Repo::with(&[("a.txt", "one\n")]);
    repo.git(&["worktree", "add", "-q", "-b", "side", "../linked"]);
    let linked = repo.base.join("linked");
    std::fs::write(linked.join("a.txt"), "two\n").unwrap();
    git(&linked, &["commit", "-qam", "second"]);
    std::fs::write(linked.join("b.txt"), "new\n").unwrap();

    let changes = query::changes(&linked).unwrap();
    assert_eq!(changes.head, Head::Branch("side".into()));
    assert_eq!(changes.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["b.txt"]);
    assert_eq!(
        shown(&query::diff(&linked, &changes.files[0]).unwrap()),
        ["@ - - @@ -0,0 +1 @@", "+ - 1 new"]
    );
    assert_eq!(query::log(&linked).unwrap().items.len(), 2);
    let branches = query::branches(&linked).unwrap().items;
    assert_eq!(branches.iter().find(|b| b.current).unwrap().name, "side");
    assert_eq!(repo.changes().files, []);
}

#[test]
fn distance_to_the_upstream_branch_is_counted() {
    let repo = Repo::with(&[("a.txt", "one\n")]);
    repo.git(&["remote", "add", "origin", "https://example.invalid/x"]);
    repo.commit("theirs", &[]);
    repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    repo.git(&["reset", "-q", "--hard", "HEAD~1"]);
    repo.commit("mine", &[]);
    repo.commit("mine too", &[]);
    repo.git(&["branch", "-q", "--set-upstream-to=origin/main"]);
    let upstream = |distance| Some(Upstream { name: "origin/main".into(), distance });
    assert_eq!(repo.changes().upstream, upstream(Some((2, 1))));
    assert_eq!(query::branches(&repo.root).unwrap().items[0].upstream.as_deref(), Some("origin/main"));
    repo.git(&["update-ref", "-d", "refs/remotes/origin/main"]);
    assert_eq!(repo.changes().upstream, upstream(None), "the upstream branch was deleted");
}

#[test]
fn a_long_list_of_files_is_cut_and_says_so() {
    let repo = Repo::with(&[("tracked.txt", "one\n")]);
    repo.write("tracked.txt", "two\n");
    for i in 0..query::MAX_FILES - 1 {
        repo.write(&format!("many/{i}.txt"), "");
    }
    let changes = repo.changes();
    assert_eq!((changes.files.len(), changes.truncated), (query::MAX_FILES, false));
    repo.write("many/more.txt", "");
    let changes = repo.changes();
    assert_eq!((changes.files.len(), changes.truncated), (query::MAX_FILES, true));
    assert_eq!(changes.files[0].path, "tracked.txt", "files known to Git come first");
}

#[test]
fn a_difference_has_line_numbers_and_covers_the_index() {
    let lines = |f: &dyn Fn(usize) -> String| (1..=20).map(f).collect::<String>();
    let repo = Repo::with(&[("a.txt", &lines(&|i| format!("line {i}\n")))]);
    // The first change is staged, the second is not. Removed lines may look like a file header.
    repo.write("a.txt", lines(&|i| if i == 2 { "-- two\n".into() } else { format!("line {i}\n") }));
    repo.git(&["add", "a.txt"]);
    repo.write(
        "a.txt",
        lines(&|i| match i {
            2 => "-- two\n".into(),
            19 => String::new(),
            _ => format!("line {i}\n"),
        }),
    );
    let diff = repo.diff("a.txt");
    assert_eq!(
        shown(&diff),
        [
            "@ - - @@ -1,5 +1,5 @@",
            "  1 1 line 1",
            "- 2 - line 2",
            "+ - 2 -- two",
            "  3 3 line 3",
            "  4 4 line 4",
            "  5 5 line 5",
            "@ - - @@ -16,5 +16,4 @@ line 15",
            "  16 16 line 16",
            "  17 17 line 17",
            "  18 18 line 18",
            "- 19 - line 19",
            "  20 19 line 20",
        ]
    );
    assert!(!diff.binary && !diff.truncated);
    repo.commit("dashes", &[]);
    repo.write("a.txt", "++ x\n");
    assert!(shown(&repo.diff("a.txt")).contains(&"- 2 - -- two".to_owned()));
}

#[test]
fn a_file_without_a_final_line_ending_has_a_note() {
    let repo = Repo::with(&[("a.txt", "one\n")]);
    repo.write("a.txt", "one\ntwo");
    assert_eq!(
        shown(&repo.diff("a.txt")),
        ["@ - - @@ -1 +1,2 @@", "  1 1 one", "+ - 2 two", "\\ - - No newline at end of file"]
    );
}

#[test]
fn renamed_deleted_and_binary_files_have_a_difference() {
    let repo = Repo::with(&[("old.txt", "a\nb\nc\nd\ne\nf\n"), ("gone.txt", "bye\n"), ("pic.bin", "\0one")]);
    repo.git(&["mv", "old.txt", "new.txt"]);
    repo.write("new.txt", "a\nb\nc\nd\ne\ng\n");
    std::fs::remove_file(repo.root.join("gone.txt")).unwrap();
    repo.write("pic.bin", "\0two");
    repo.write("other.bin", "\0new");
    let renamed = shown(&repo.diff("new.txt"));
    assert_eq!(renamed[4..], ["- 6 - f", "+ - 6 g"], "only the edit, not the whole file: {renamed:?}");
    assert_eq!(shown(&repo.diff("gone.txt")), ["@ - - @@ -1 +0,0 @@", "- 1 - bye"]);
    for path in ["pic.bin", "other.bin"] {
        let diff = repo.diff(path);
        assert_eq!((diff.binary, diff.lines.len()), (true, 0), "{path}");
    }
}

#[test]
fn a_file_name_is_never_a_pattern() {
    let repo = Repo::with(&[("[ab].txt", "one\n"), ("a.txt", "one\n")]);
    repo.write("[ab].txt", "two\n");
    repo.write("a.txt", "other\n");
    repo.write("-x.txt", "dash\n");
    repo.write("-", "alone\n");
    let texts = shown(&repo.diff("[ab].txt"));
    assert_eq!(texts, ["@ - - @@ -1 +1 @@", "- 1 - one", "+ - 1 two"]);
    assert_eq!(shown(&repo.diff("-x.txt"))[1..], ["+ - 1 dash"]);
    assert_eq!(shown(&repo.diff("-"))[1..], ["+ - 1 alone"], "not the standard input");

    repo.write(".gitignore", "\\[ab\\].log\n");
    repo.write("a.log", "x");
    repo.git(&["add", "a.log"]);
    repo.write("[ab].log", "x");
    let files = paths(repo.changes());
    assert!(!files.contains(&"[ab].log".to_owned()), "ignored, although a tracked name fits: {files:?}");
}

#[test]
fn a_conflict_shows_both_sides() {
    let repo = Repo::with(&[("a.txt", "base\n")]);
    repo.git(&["checkout", "-q", "-b", "side"]);
    repo.commit("side", &[("a.txt", "theirs\n")]);
    repo.git(&["checkout", "-q", "main"]);
    repo.commit("main", &[("a.txt", "ours\n")]);
    let merge = command(&repo.root, &["merge", "side"]).output().unwrap();
    assert_eq!(merge.status.code(), Some(1), "a conflict, not a failure of Git: {merge:?}");
    assert_eq!(repo.change("a.txt").kind, Kind::Conflicted);
    let lines = shown(&repo.diff("a.txt"));
    assert!(lines.iter().any(|l| l.ends_with("theirs")), "{lines:?}");
}

#[test]
fn a_huge_difference_is_cut_and_says_so() {
    let repo = Repo::with(&[("a.txt", "one\n")]);
    repo.write("a.txt", "0123456789\n".repeat(400_000));
    repo.write("new.txt", "0123456789\n".repeat(400_000));
    for path in ["a.txt", "new.txt"] {
        let diff = repo.diff(path);
        assert!(diff.truncated, "{path}");
        assert!((150_000..200_000).contains(&diff.lines.len()), "{path}: {}", diff.lines.len());
        assert_eq!(diff.text(diff.lines.last().unwrap()), "0123456789", "no half line");
    }
}

#[test]
fn the_log_holds_the_last_commits() {
    let repo = Repo::empty();
    let commit = |i| {
        let message = format!("change {i}\n\nDetails");
        let author = format!("Ada <ada@example.invalid> {} +0000", 1_700_000_000 + i);
        format!("commit refs/heads/main\ncommitter {author}\ndata {}\n{message}\n", message.len())
    };
    let stream = repo.base.join("stream");
    std::fs::write(&stream, (0..=query::COMMITS).map(commit).collect::<String>()).unwrap();
    let import =
        command(&repo.root, &["fast-import", "--quiet"]).stdin(std::fs::File::open(stream).unwrap()).status();
    assert!(import.unwrap().success());
    let log = query::log(&repo.root).unwrap();
    assert_eq!((log.items.len(), log.truncated), (50, false));
    assert_eq!((log.items[0].subject.as_str(), log.items[0].author.as_str()), ("change 50", "Ada"));
    assert_eq!(log.items[49].subject, "change 1");
    assert_eq!(log.items[0].hash, repo.git(&["rev-parse", "HEAD"]));
    assert_eq!(log.items[0].time, 1_700_000_050);
}

#[test]
fn local_branches_are_listed_with_the_current_one() {
    let repo = Repo::with(&[]);
    repo.git(&["branch", "feat/a.b"]);
    repo.git(&["update-ref", "refs/remotes/origin/far", "HEAD"]);
    let listing = query::branches(&repo.root).unwrap();
    let mut found: Vec<_> = listing.items.iter().map(|b| (b.name.as_str(), b.current)).collect();
    found.sort();
    assert_eq!((found, listing.truncated), (vec![("feat/a.b", false), ("main", true)], false));
    assert_eq!(listing.items[0].time.to_string(), repo.git(&["log", "-1", "--format=%ct"]));
}

#[test]
fn a_folder_outside_a_repository_is_reported() {
    let base = std::env::temp_dir().join(format!("orbit-none-{}", orbit::platform::uuid_v4()));
    std::fs::create_dir_all(&base).unwrap();
    assert_eq!(query::changes(&base), Err(Error::NoRepository));
    assert_eq!(query::log(&base).err(), Some(Error::NoRepository));
    std::fs::remove_dir_all(base).unwrap();
}

/// Every file below `dir` with its bytes.
fn contents(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut all = BTreeMap::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            all.insert(path.clone(), Vec::new());
            all.extend(contents(&path));
        } else {
            all.insert(path.clone(), std::fs::read(path).unwrap());
        }
    }
    all
}

/// Asks everything about a repository, and one difference per changed file.
fn ask_everything(root: &Path) -> Result<Changes, Error> {
    let changes = query::changes(root)?;
    for change in &changes.files {
        query::diff(root, change)?;
    }
    query::log(root)?;
    query::branches(root)?;
    Ok(changes)
}

#[test]
fn questions_leave_every_byte_in_place() {
    for layout in ["plain", "detached", "split index", "linked", "no commit"] {
        let repo = Repo::empty();
        let files = [("edited.txt", "one\n"), ("old.txt", "a\nb\nc\n"), ("touched.txt", "one\n")];
        let mut root = repo.root.clone();
        if layout == "no commit" {
            files.iter().for_each(|(path, text)| repo.write(path, text));
            repo.git(&["add", "-A"]);
        } else {
            repo.commit("first", &files);
        }
        match layout {
            "detached" => drop(repo.git(&["checkout", "-q", "--detach"])),
            "split index" => drop(repo.git(&["update-index", "--split-index"])),
            "linked" => {
                repo.git(&["worktree", "add", "-q", "-b", "side", "../linked"]);
                root = repo.base.join("linked");
            }
            _ => {}
        }
        git(&root, &["mv", "old.txt", "new.txt"]);
        std::fs::write(root.join("edited.txt"), "two\n").unwrap();
        std::fs::write(root.join("untracked.txt"), "x\n").unwrap();
        // Same text, other date: Git is tempted to write the date in the index.
        let touched = std::fs::File::options().write(true).open(root.join("touched.txt")).unwrap();
        touched.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600)).unwrap();
        drop(touched);

        let before = contents(&repo.base);
        let changes = ask_everything(&root).unwrap();
        assert!(changes.files.len() >= 3, "{layout}: {changes:?}");
        let touched = Change {
            path: "touched.txt".into(),
            from: None,
            kind: Kind::Modified,
            staged: false,
            unstaged: true,
        };
        query::diff(&root, &touched).unwrap();
        let after = contents(&repo.base);
        let changed = before.iter().filter(|(k, v)| after.get(*k) != Some(v)).map(|(k, _)| k);
        assert_eq!(changed.collect::<Vec<_>>(), Vec::<&PathBuf>::new(), "{layout}");
        assert_eq!(before.len(), after.len(), "{layout}: no file was added");
    }
}

#[test]
fn a_hostile_configuration_is_refused_without_starting_a_program() {
    let repo = Repo::with(&[("a.txt", "one\n"), (".gitattributes", "* filter=x diff=x\n")]);
    repo.write("a.txt", "two\n");
    let changes = repo.changes();
    let config = repo.root.join(".git/config");
    let clean = std::fs::read_to_string(&config).unwrap();
    let marker = repo.base.join("started");
    let run = format!("echo x > {}", marker.display().to_string().replace('\\', "/"));
    for bad in [
        format!("[filter \"x\"]\n\tclean = {run}\n"),
        format!("[diff \"x\"]\n\ttextconv = {run}\n"),
        format!("[diff]\n\texternal = {run}\n"),
        format!("[core]\n\tfsmonitor = {run}\n"),
        format!("[core]\n\tpager = {run}\n"),
        "[core]\n\thooksPath = ../hooks\n".into(),
        "[log]\n\tshowSignature = true\n".into(),
        "[include]\n\tpath = x\n".into(),
        "[core]\n\trepositoryformatversion = 99\n".into(),
    ] {
        std::fs::write(&config, format!("{clean}{bad}")).unwrap();
        assert_eq!(query::changes(&repo.root), Err(Error::Untrusted), "{bad}");
        assert_eq!(query::diff(&repo.root, &changes.files[0]), Err(Error::Untrusted), "{bad}");
        assert_eq!(query::log(&repo.root), Err(Error::Untrusted), "{bad}");
        assert_eq!(query::branches(&repo.root), Err(Error::Untrusted), "{bad}");
    }
    assert!(!marker.exists());
}

/// The user's own settings name programs, and a repository chooses the files they run on.
#[test]
fn a_repository_cannot_start_the_programs_of_the_user() {
    const CHILD: &str = "ORBIT_TEST_REPOSITORY";
    if let Some(root) = std::env::var_os(CHILD) {
        let root = Path::new(&root);
        let changes = ask_everything(root).unwrap();
        let mut paths: Vec<_> = changes.files.iter().map(|f| f.path.as_str()).collect();
        paths.sort();
        assert_eq!(paths, ["a.txt", "new.txt", "sub"]);
        let first = changes.files.iter().find(|f| f.path == "a.txt").unwrap();
        let diff = query::diff(root, first).unwrap();
        assert_eq!(shown(&diff), ["@ - - @@ -1 +1 @@", "- 1 - one", "+ - 1 two"]);
        return;
    }
    let repo =
        Repo::with(&[("a.txt", "one\n"), ("sub", "file\n"), (".gitattributes", "*.txt filter=x.y diff=x\n")]);
    // A signed commit: showing it can start the program that checks signatures.
    let text = repo.git(&["cat-file", "commit", "HEAD"]);
    let (head, message) = text.split_once("\n\n").unwrap();
    let signature = "gpgsig -----BEGIN PGP SIGNATURE-----\n \n x\n -----END PGP SIGNATURE-----";
    let signed = repo.base.join("signed");
    std::fs::write(&signed, format!("{head}\n{signature}\n\n{message}\n")).unwrap();
    let hash = repo.git(&["hash-object", "-t", "commit", "-w", &signed.to_string_lossy()]);
    repo.git(&["update-ref", "HEAD", &hash]);
    repo.write("a.txt", "two\n");
    repo.write("new.txt", "new\n");

    // A file replaced by a submodule, which has its own settings.
    let sub = repo.root.join("sub");
    std::fs::remove_file(&sub).unwrap();
    repo.write("sub/inner.txt", "x\n");
    git(&sub, &["init", "-q"]);
    git(&sub, &["add", "-A"]);
    git(&sub, &["commit", "-qm", "inner"]);
    let inner = git(&sub, &["rev-parse", "HEAD"]);
    repo.git(&["rm", "-q", "--cached", "sub"]);
    repo.git(&["update-index", "--add", "--cacheinfo", &format!("160000,{inner},sub")]);

    let slashes = |p: &Path| p.display().to_string().replace('\\', "/");
    let marker = repo.base.join("started");
    let tool = repo.base.join("tool");
    std::fs::write(&tool, format!("#!/bin/sh\necho \"$1\" >> '{}'\ncat\n", slashes(&marker))).unwrap();
    let tool = slashes(&tool);
    git(&sub, &["config", "diff.external", &format!("sh {tool} nested")]);
    let settings = repo.base.join("settings");
    let text = format!(
        "[filter \"x.y\"]\n\tclean = sh {tool} clean\n\tsmudge = sh {tool} smudge\n\trequired = true\n\
         [diff \"x\"]\n\ttextconv = sh {tool} textconv\n\
         [diff]\n\texternal = sh {tool} external\n\tsubmodule = diff\n\
         [core]\n\tfsmonitor = {tool}\n\tpager = sh {tool} pager\n[pager]\n\tlog = true\n\
         [log]\n\tshowSignature = true\n[gpg]\n\tprogram = {tool}\n[status]\n\tshowStash = true\n"
    );
    std::fs::write(&settings, text).unwrap();

    // Without protection, these settings do start programs.
    for args in [&["status"][..], &["diff", "HEAD"], &["diff", "--no-ext-diff", "HEAD"], &["log", "-1"]] {
        command(&repo.root, args).env("GIT_CONFIG_GLOBAL", &settings).output().unwrap();
    }
    let started = std::fs::read_to_string(&marker).unwrap();
    for name in ["clean", "external", "textconv", "nested", "--"] {
        assert!(started.contains(name), "{name} is not exercised: {started}");
    }
    std::fs::remove_file(&marker).unwrap();
    assert_eq!(query::changes(&repo.root), Err(Error::Untrusted), "a program named by the submodule");
    git(&sub, &["config", "--unset", "diff.external"]);

    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "a_repository_cannot_start_the_programs_of_the_user"])
        .env(CHILD, &repo.root)
        .env("GIT_CONFIG_GLOBAL", &settings)
        .env("GIT_EXTERNAL_DIFF", &tool)
        // As left behind when Git itself starts Orbit.
        .envs([("GIT_DIR", "x"), ("GIT_INDEX_FILE", "x"), ("GIT_OBJECT_DIRECTORY", "x"), ("GIT_CONFIG", "x")])
        .output()
        .unwrap();
    let started = std::fs::read_to_string(&marker).unwrap_or_default();
    assert_eq!(started, "", "programs started");
    assert!(child.status.success(), "{}", String::from_utf8_lossy(&child.stdout));
}

/// Git LFS asks the server that a committed `.lfsconfig` or a remote names, and follows its own folder.
#[test]
fn an_lfs_setting_remote_or_link_that_could_lead_away_keeps_filters_out_of_a_new_worktree() {
    const CHILD: &str = "ORBIT_TEST_LFS";
    if let Some(root) = std::env::var_os(CHILD) {
        // Trusted: some of the settings below are not known as harmless.
        create_worktree(Path::new(&root), "new", true).unwrap();
        return;
    }
    type Prepare = fn(&Repo);
    fn setting(repo: &Repo, name: &str) {
        repo.commit("settings", &[(name, "[lfs]\n\turl = https://example.invalid/x\n")]);
    }
    fn remote(repo: &Repo, url: &str) {
        repo.git(&["config", "remote.origin.url", url]);
    }
    fn set(repo: &Repo, key: &str, value: &str) {
        repo.git(&["config", key, value]);
    }
    fn linked(repo: &Repo, place: &str) {
        let (link, kept) = (repo.root.join(place), repo.base.join("kept"));
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&kept).unwrap();
        junction(&link, &kept.display().to_string());
    }
    let cases: [(&str, Prepare, bool); 24] = [
        ("nothing", |_| {}, true),
        ("a setting", |r| setting(r, ".lfsconfig"), false),
        ("a setting in capitals", |r| setting(r, ".LFSConfig"), false),
        ("HTTPS", |r| remote(r, "https://example.invalid/x.git"), true),
        ("SSH", |r| remote(r, "git@example.invalid:x.git"), true),
        ("a share", |r| remote(r, "//host.invalid/share/x.git"), false),
        ("a share with backslashes", |r| remote(r, r"\\host.invalid\share\x.git"), false),
        ("a file URL", |r| remote(r, "file://host.invalid/share/x.git"), false),
        ("a path, which a link could lead away", |r| remote(r, "../other.git"), false),
        ("a share named by a branch", |r| set(r, "branch.main.remote", "//host.invalid/share/x"), false),
        ("a remote without URL, named by a path", |r| set(r, "remote.../other.git.fetch", "x"), false),
        ("a server of Git LFS", |r| set(r, "lfs.url", "//host.invalid/x"), false),
        (
            "a server of Git LFS for one remote",
            |r| {
                remote(r, "https://example.invalid/x.git");
                set(r, "remote.origin.lfsurl", "//host.invalid/x");
            },
            false,
        ),
        ("a share after the scheme of files", |r| remote(r, r"file:/\\host.invalid\share"), false),
        ("a second line in a value", |r| set(r, "user.name", "a\nlfs.url=//host.invalid/x"), false),
        ("an old file of a remote", |r| r.write(".git/remotes/origin", "URL: //host.invalid/x\n"), false),
        ("a link for old files of remotes", |r| linked(r, ".git/remotes"), false),
        (
            "a rewrite of addresses",
            |r| {
                remote(r, "https://example.invalid/x.git");
                set(r, "url.//host.invalid/.insteadOf", "https://example.invalid/");
            },
            false,
        ),
        ("a default remote of Git LFS", |r| set(r, "remote.lfsdefault", "//host.invalid/x"), false),
        ("a store of Git LFS", |r| set(r, "lfs.storage", "//host.invalid/x"), false),
        ("a name with =", |r| set(r, "branch.main.remote=//host.invalid/x.merge", "x"), false),
        ("its folder", |r| std::fs::create_dir_all(r.root.join(".git/lfs/objects")).unwrap(), true),
        ("a link for its folder", |r| linked(r, ".git/lfs"), false),
        ("a link in its folder", |r| linked(r, ".git/lfs/objects/ab"), false),
    ];
    for (case, prepare, runs) in cases {
        let repo = Repo::with(&[("a.txt", "one\n"), (".gitattributes", "*.txt filter=probe\n")]);
        prepare(&repo);
        let slashes = |p: &Path| p.display().to_string().replace('\\', "/");
        let (marker, tool, settings) =
            (repo.base.join("started"), repo.base.join("tool"), repo.base.join("settings"));
        std::fs::write(&tool, format!("#!/bin/sh\necho smudge >> '{}'\ncat\n", slashes(&marker))).unwrap();
        let text = format!("[filter \"probe\"]\n\tsmudge = sh {}\n\trequired = true\n", slashes(&tool));
        std::fs::write(&settings, text).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "an_lfs_setting_remote_or_link_that_could_lead_away_keeps_filters_out_of_a_new_worktree",
            ])
            .env(CHILD, &repo.root)
            .env("GIT_CONFIG_GLOBAL", &settings)
            .output()
            .unwrap();
        assert!(child.status.success(), "{}", String::from_utf8_lossy(&child.stdout));
        assert_eq!(marker.exists(), runs, "{case}");
        assert_eq!(std::fs::read_to_string(repo.base.join("demo-new/a.txt")).unwrap().trim(), "one");
    }
}

/// Stands for a file on a network share: tells whether anyone opened it.
struct Trap {
    name: String,
    pipe: orbit::platform::Handle,
}

impl Trap {
    /// On one file of the share.
    fn new(file: &str) -> Self {
        Self::named(format!("orbit-trap-{}", orbit::platform::uuid_v4()), file)
    }

    /// On one file of the share, with `folder` as a junction to that share.
    fn behind(folder: &Path, file: &str) -> Self {
        let name = format!("orbit-trap-{}", orbit::platform::uuid_v4());
        junction(folder, &format!(r"pipe\{name}"));
        Self::named(name, file)
    }

    fn named(name: String, file: &str) -> Self {
        use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
        use windows_sys::Win32::System::Pipes::{CreateNamedPipeW, PIPE_NOWAIT};
        let path = format!(r"\\.\pipe\{name}\{file}");
        let path = orbit::platform::wide(path);
        // SAFETY: the name is null-terminated and outlives the call.
        let pipe = unsafe {
            CreateNamedPipeW(path.as_ptr(), PIPE_ACCESS_DUPLEX, PIPE_NOWAIT, 1, 64, 64, 0, std::ptr::null())
        };
        let name = format!("//./pipe/{name}");
        let trap = Self { name, pipe: orbit::platform::Handle::new(pipe).unwrap() };
        assert!(!trap.sprung());
        trap
    }

    fn sprung(&self) -> bool {
        use windows_sys::Win32::Foundation::{ERROR_PIPE_LISTENING, GetLastError};
        use windows_sys::Win32::System::Pipes::ConnectNamedPipe;
        // SAFETY: the handle is owned. In this mode the call returns at once.
        unsafe {
            ConnectNamedPipe(self.pipe.raw(), std::ptr::null_mut()) != 0
                || GetLastError() != ERROR_PIPE_LISTENING
        }
    }
}

#[test]
fn a_trap_notices_whoever_opens_it() {
    let trap = Trap::new("HEAD");
    let _ = std::fs::symlink_metadata(format!("{}/HEAD", trap.name));
    assert!(trap.sprung());
    let link = std::env::temp_dir().join(format!("orbit-link-{}", orbit::platform::uuid_v4()));
    let trap = Trap::behind(&link, "HEAD");
    assert!(std::fs::symlink_metadata(&link).is_ok() && !trap.sprung(), "a look at the link itself");
    let _ = link.join("HEAD").exists();
    assert!(trap.sprung());
    std::fs::remove_dir(&link).unwrap();
}

struct Quiet;
impl orbit::terminal::Waker for Quiet {
    fn wake(&self, _: std::time::Duration) {}
}

/// Answer of the optional check for uncommitted changes.
fn dirty(root: &Path) -> Option<bool> {
    let cache = orbit::git::GitCache::new(std::sync::Arc::new(Quiet));
    cache.check_dirty.store(true, std::sync::atomic::Ordering::Relaxed);
    let start = std::time::Instant::now();
    loop {
        if let Some(info) = cache.get(root) {
            return info.dirty;
        }
        assert!(start.elapsed().as_secs() < 60);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn a_submodule_cannot_lead_outside_the_computer() {
    let repo = Repo::with(&[("a.txt", "one\n")]);
    repo.write("a.txt", "two\n");
    repo.record_submodule();
    let edited = repo.change("a.txt");
    assert_eq!(dirty(&repo.root), Some(true), "a submodule that was not fetched is harmless");

    // A regular submodule.
    repo.fetch_submodule();
    assert_eq!(repo.change("a.txt"), edited);

    // One whose repository was moved away: Git sees an ordinary folder.
    repo.write("sub/.git", "gitdir: ../.git/modules/missing\n");
    assert_eq!(repo.change("a.txt"), edited);

    let trap = Trap::new("HEAD");
    repo.write("sub/.git", format!("gitdir: {}\n", trap.name));
    assert_eq!(query::changes(&repo.root), Err(Error::Untrusted));
    assert_eq!(query::diff(&repo.root, &edited), Err(Error::Untrusted));
    assert_eq!(dirty(&repo.root), None);
    assert!(!trap.sprung());
}

/// Windows has several spellings for one folder: letter case, short names such as `RUNNER~1`, and links.
#[test]
fn a_submodule_is_judged_by_its_place_and_not_by_its_spelling() {
    let repo = Repo::with(&[("a.txt", "one\n")]);
    repo.record_submodule();
    repo.fetch_submodule();
    let other = repo.base.join("DEMO");
    let door = repo.base.join("door");
    junction(&door, &repo.root.display().to_string());
    let expected = repo.changes();
    for root in [&other, &door] {
        assert_eq!(query::changes(root).as_ref(), Ok(&expected), "{root:?}");
    }
    repo.write("sub/.git", "gitdir: ../.GIT/Modules/SUB\n");
    assert_eq!(query::changes(&repo.root).as_ref(), Ok(&expected));

    // Beside the place of submodules, where a longer name starts in the same way.
    std::fs::rename(repo.root.join(".git/modules/sub"), repo.root.join(".git/modules2")).unwrap();
    repo.write("sub/.git", "gitdir: ../.git/modules2\n");
    for root in [&repo.root, &other, &door] {
        assert_eq!(query::changes(root), Err(Error::Untrusted), "{root:?}");
    }
}

/// The cache does this on its own for every session.
#[test]
fn finding_the_place_of_a_folder_cannot_lead_outside_the_computer() {
    let repo = Repo::with(&[("a.txt", "one\n")]);
    let share = repo.base.join("share");
    let trap = Trap::behind(&share, "tree");
    repo.write(".git/worktrees/x/gitdir", format!("{}\\tree\\.git\n", share.display()));
    assert!(Place::of(&repo.root).is_some());
    assert!(!trap.sprung(), "a record of a worktree");
    std::fs::remove_dir(&share).unwrap();

    let trap = Trap::new("HEAD");
    repo.write("sub/.git", format!("gitdir: {}\n", trap.name));
    assert!(Place::of(&repo.root.join("sub")).is_some());
    assert!(!trap.sprung(), "a link to a repository");
}

/// Plants the start of a repository whose shared part is the trap.
fn plant(folder: &Path, trap: &Trap) {
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    std::fs::write(folder.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(folder.join(".git/commondir"), &trap.name).unwrap();
}

/// Makes `folder` a junction to any path, which `mklink` would refuse.
fn junction(folder: &Path, target: &str) {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT};
    const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
    std::fs::create_dir_all(folder).unwrap();
    let name: Vec<u8> =
        format!("\\??\\{target}").encode_utf16().chain([0, 0]).flat_map(u16::to_le_bytes).collect();
    let length = name.len() as u16 - 4;
    let mut data = 0xA000_0003u32.to_le_bytes().to_vec();
    // Size of what follows, then place and length of the target and of an empty display name.
    for n in [name.len() as u16 + 8, 0, 0, length, length + 2, 0] {
        data.extend(n.to_le_bytes());
    }
    data.extend(name);
    let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    let file = std::fs::File::options().write(true).custom_flags(flags).open(folder).unwrap();
    let mut returned = 0;
    // SAFETY: the buffer is valid for its size and the handle is open.
    let done = unsafe {
        windows_sys::Win32::System::IO::DeviceIoControl(
            file.as_raw_handle(),
            FSCTL_SET_REPARSE_POINT,
            data.as_ptr().cast(),
            data.len() as u32,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    assert!(done != 0, "{}", std::io::Error::last_os_error());
}

fn paths(changes: Changes) -> Vec<String> {
    changes.files.into_iter().map(|f| f.path).collect()
}

#[test]
fn an_untracked_folder_cannot_lead_outside_the_computer() {
    let repo = Repo::with(&[("a.txt", "one\n"), ("kept/b.txt", "one\n"), (".gitignore", "out/\n")]);
    for place in ["lib", "kept/lib", "new/deep/lib", "out/lib"] {
        let trap = Trap::new("objects");
        repo.write("new/file.txt", "x");
        plant(&repo.root.join(place), &trap);
        let mut expected = vec![format!("{place}/"), "new/file.txt".into()];
        expected.retain(|p| !p.starts_with("out/"));
        expected.sort();
        assert_eq!(paths(repo.changes()), expected);
        assert!(!trap.sprung(), "{place}");
        std::fs::remove_dir_all(repo.root.join(place)).unwrap();
    }
    let trap = Trap::new("HEAD");
    repo.write("lib/.git", format!("gitdir: {}\n", trap.name));
    assert_eq!(paths(repo.changes()), ["lib/", "new/file.txt"]);
    assert!(!trap.sprung());
}

#[test]
fn a_folder_that_git_sees_differently_cannot_lead_outside_the_computer() {
    // Git ignores case for ASCII letters only, or not at all with this setting.
    let repo = Repo::with(&[("é/a.txt", "one\n"), ("Lib/a.txt", "one\n")]);
    repo.git(&["config", "core.ignorecase", "false"]);
    let trap = Trap::new("objects");
    for (old, new) in [("é", "É"), ("Lib", "lib")] {
        std::fs::rename(repo.root.join(old), repo.root.join("moving")).unwrap();
        std::fs::rename(repo.root.join("moving"), repo.root.join(new)).unwrap();
        plant(&repo.root.join(new), &trap);
    }
    // Too large for Git, which then goes into the folder.
    std::fs::create_dir_all(repo.root.join("big/inner")).unwrap();
    repo.write("big/.git", format!("gitdir: ../.git{}", "\n".repeat(1 << 20)));
    plant(&repo.root.join("big/inner"), &trap);
    repo.changes();
    assert!(!trap.sprung());
}

#[test]
fn a_link_in_place_of_a_folder_cannot_lead_outside_the_computer() {
    let repo = Repo::with(&[("kept/a.txt", "one\n")]);
    let edited =
        Change { path: "kept/a.txt".into(), from: None, kind: Kind::Modified, staged: false, unstaged: true };
    // Beside tracked files, a link is one entry. It is never entered.
    let trap = Trap::behind(&repo.root.join("link"), "a.txt");
    assert_eq!(paths(repo.changes()), ["link/"]);
    assert_eq!(repo.diff("link/"), Diff::default());
    assert!(!trap.sprung());
    std::fs::remove_dir(repo.root.join("link")).unwrap();
    // In place of a tracked folder, Git would enter it.
    std::fs::remove_dir_all(repo.root.join("kept")).unwrap();
    let trap = Trap::behind(&repo.root.join("kept"), "a.txt");
    assert_eq!(query::changes(&repo.root), Err(Error::Untrusted));
    assert_eq!(query::diff(&repo.root, &edited), Err(Error::Untrusted));
    assert_eq!(dirty(&repo.root), None);
    let untracked = Change { kind: Kind::Untracked, ..edited };
    assert_eq!(query::diff(&repo.root, &untracked), Err(Error::Untrusted));
    assert!(!trap.sprung());
    std::fs::remove_dir(repo.root.join("kept")).unwrap();

    // On the way to the repository of a submodule, and inside the repository itself.
    repo.record_submodule();
    let trap = Trap::behind(&repo.root.join("way"), "HEAD");
    repo.write("sub/.git", "gitdir: ../way\n");
    assert_eq!(query::changes(&repo.root), Err(Error::Untrusted));
    assert!(!trap.sprung());
    repo.git(&["update-index", "--force-remove", "sub"]);
    std::fs::rename(repo.root.join(".git/refs"), repo.base.join("refs")).unwrap();
    junction(&repo.root.join(".git/refs"), &repo.base.join("refs").display().to_string());
    assert_eq!(query::changes(&repo.root), Err(Error::Untrusted));
}

#[test]
fn a_folder_in_place_of_a_tracked_file_cannot_lead_outside_the_computer() {
    let repo = Repo::with(&[("a.txt", "one\n"), ("tool", "one\n")]);
    let refused = |trap: Trap, what: &str| {
        let gone =
            Change { path: "tool".into(), from: None, kind: Kind::Deleted, staged: false, unstaged: true };
        assert_eq!(query::changes(&repo.root), Err(Error::Untrusted), "{what}");
        assert_eq!(query::diff(&repo.root, &gone), Err(Error::Untrusted), "{what}");
        assert_eq!(dirty(&repo.root), None, "{what}");
        assert!(!trap.sprung(), "{what}");
    };
    let tool = repo.root.join("tool");
    std::fs::remove_file(&tool).unwrap();
    let trap = Trap::new("objects");
    plant(&tool, &trap);
    refused(trap, "a repository with a shared part elsewhere");
    std::fs::remove_dir_all(&tool).unwrap();
    let trap = Trap::new("HEAD");
    repo.write("tool/.git", format!("gitdir: {}\n", trap.name));
    refused(trap, "a file that leads elsewhere");
    std::fs::remove_dir_all(&tool).unwrap();
    refused(Trap::behind(&tool, ".git"), "a junction");
    std::fs::remove_dir(&tool).unwrap();

    // Repositories whose files stay here, but name another place.
    git(&repo.root, &["init", "-q", "tool"]);
    let trap = Trap::new("objects");
    repo.write("tool/.git/objects/info/alternates", format!("{}/objects\n", trap.name));
    refused(trap, "objects borrowed from elsewhere");
    std::fs::remove_file(tool.join(".git/objects/info/alternates")).unwrap();
    let trap = Trap::new("settings");
    repo.write("tool/.git/config", format!("[include]\n\tpath = {}/settings\n", trap.name));
    refused(trap, "settings from elsewhere");
    std::fs::remove_file(tool.join(".git/config")).unwrap();
    // Git looks for the repository of a submodule in a second place when it does not know the format.
    let trap = Trap::new("objects");
    repo.write("tool/.git/config", "[core]\n\trepositoryformatversion = 99\n");
    repo.write(".gitmodules", "[submodule \"x\"]\n\tpath = tool\n\turl = x\n");
    repo.write(".git/modules/x/HEAD", "ref: refs/heads/main\n");
    std::fs::create_dir_all(repo.root.join(".git/modules/x/refs")).unwrap();
    repo.write(".git/modules/x/objects/info/alternates", format!("{}/objects\n", trap.name));
    refused(trap, "the second place of a submodule");
    let trap = Trap::new("objects");
    repo.write(".git/modules/x/objects/info/alternates", format!("{}/objects\n", trap.name));
    std::fs::remove_file(tool.join(".git/config")).unwrap();
    refused(trap, "a repository that is not in the place of submodules, while there is one");
    // For Git, `objects` and `refs` only have to exist, be it as files.
    let trap = Trap::new("objects");
    repo.write(".git/modules/x/objects/info/alternates", format!("{}/objects\n", trap.name));
    repo.write("tool/.git/config", "[core]\n\trepositoryformatversion = 99\n");
    std::fs::remove_dir_all(tool.join(".git/objects")).unwrap();
    repo.write("tool/.git/objects", "");
    refused(trap, "a file in place of objects");
    std::fs::remove_dir_all(repo.root.join(".git/modules")).unwrap();
    std::fs::remove_file(repo.root.join(".gitmodules")).unwrap();
    std::fs::remove_file(tool.join(".git/config")).unwrap();
    std::fs::remove_file(tool.join(".git/objects")).unwrap();
    let trap = Trap::new("objects");
    repo.write("tool/.git/objects/info/alternates", format!("{}/objects\n", trap.name));
    std::fs::remove_dir_all(tool.join(".git/refs")).unwrap();
    repo.write("tool/.git/refs", "");
    refused(trap, "a file in place of refs");
    std::fs::remove_file(tool.join(".git/objects/info/alternates")).unwrap();
    // Windows takes this for a share, although its name has an empty part. This one is on this computer.
    let trap = Trap::new("objects");
    let share = trap.name.replace("//./pipe", "//localhost//pipe");
    repo.write("tool/.git/commondir", format!("{share}\n"));
    refused(trap, "a share with an empty part");
    // A folder that is no repository can be a whole drive. It is not searched for links.
    let elsewhere = repo.base.join("elsewhere");
    junction(&elsewhere.join("link"), &repo.base.join("missing").display().to_string());
    repo.write("tool/.git/commondir", format!("{}\n", elsewhere.display()));
    assert_eq!(repo.change("tool").kind, Kind::Deleted);
    std::fs::remove_dir_all(&tool).unwrap();
    std::fs::create_dir(&tool).unwrap();

    let hash = repo.git(&["hash-object", "-w", "a.txt"]);
    repo.git(&["update-index", "--cacheinfo", &format!("120000,{hash},tool")]);
    std::fs::remove_dir(&tool).unwrap();
    refused(Trap::behind(&tool, ".git"), "a junction in place of a symbolic link");
}

#[test]
fn a_link_inside_the_git_directory_is_never_followed() {
    let repo = Repo::with(&[("a.txt", "one\n")]);
    // A link to a missing folder looks like nothing to whoever follows it.
    let missing = repo.base.join("missing").display().to_string();
    let link = |place: &str, file: Option<&str>| {
        let (place, kept) = (repo.root.join(place), repo.base.join("kept"));
        let there = place.exists();
        if there {
            std::fs::rename(&place, &kept).unwrap();
        }
        let trap = file.map(|file| Trap::behind(&place, file));
        if trap.is_none() {
            junction(&place, &missing);
        }
        let answers = [
            query::changes(&repo.root).err(),
            query::log(&repo.root).err(),
            query::branches(&repo.root).err(),
        ];
        assert_eq!(answers, [const { Some(Error::Untrusted) }; 3], "{place:?}");
        assert_eq!(dirty(&repo.root), None, "{place:?}");
        assert!(create_worktree(&repo.root, "new", false).is_err(), "{place:?}");
        assert!(!trap.is_some_and(|t| t.sprung()), "{place:?}");
        std::fs::remove_dir(&place).unwrap();
        if there {
            std::fs::rename(&kept, &place).unwrap();
        }
    };
    link(".git/config.worktree", None);
    link(".git/refs/heads", Some("main"));
    link(".git/refs/remotes/origin/deep", None);
    link(".git/objects/info", Some("alternates"));
    link(".git/objects/pack", None);
    link(".git/modules", Some("x"));
    link(".git/objects/info/commit-graphs", None);
    link(".git/logs/refs/deep", None);
    link(".git/sequencer/deep", None);
    link(".git/refs/heads/objects/ab", None);
    link(".git/objects/ab", None);
    // In place of a single object. Only a symbolic link would be followed there, and it needs a privilege.
    link(".git/objects/ab/cdef", None);
    // More levels than any tool makes: the search has an end.
    let deep = repo.root.join(".git/deep");
    std::fs::create_dir_all(deep.join("d/".repeat(40))).unwrap();
    assert_eq!(query::log(&repo.root), Err(Error::Untrusted));
    std::fs::remove_dir_all(deep).unwrap();
    // Shared hooks are common, and no question starts any.
    std::fs::rename(repo.root.join(".git/hooks"), repo.base.join("hooks")).unwrap();
    junction(&repo.root.join(".git/hooks"), &repo.base.join("hooks").display().to_string());
    assert_eq!(repo.changes().files, []);

    // `.git` itself, below another repository.
    std::fs::create_dir(repo.root.join("below")).unwrap();
    junction(&repo.root.join("below/.git"), &missing);
    assert_eq!(orbit::git::inspect(&repo.root.join("below")), None);
    assert_eq!(query::log(&repo.root.join("below")), Err(Error::Untrusted));
}

/// Writes what Git keeps about a linked worktree in `tree`.
fn record_worktree(repo: &Repo, name: &str, tree: &str) {
    let at = format!(".git/worktrees/{name}");
    repo.write(&format!("{at}/HEAD"), "ref: refs/heads/other\n");
    repo.write(&format!("{at}/commondir"), "../..\n");
    repo.write(&format!("{at}/gitdir"), format!("{tree}/.git\n"));
}

#[test]
fn a_record_of_a_worktree_cannot_lead_outside_the_computer() {
    let repo = Repo::with(&[("a.txt", "one\n")]);
    let (record, share) = (repo.root.join(".git/worktrees/away"), repo.base.join("share"));
    let refused = |trap: Trap, harmless: bool, case: &str| {
        assert_eq!(worktrees(&repo.root).unwrap().len(), 1, "{case}");
        assert!(!trap.sprung(), "{case}: listed");
        // The user trusts the settings of the repository, not a place that nobody has seen.
        for trusted in [false, true] {
            let refusal = create_worktree(&repo.root, "new", trusted).unwrap_err();
            assert!(!trap.sprung(), "{case}: created, {trusted}");
            // Without trust, a link in the Git directory is refused before anyone looks at the records.
            assert!(!(trusted || harmless) || refusal.contains("away"), "{case}: {refusal}");
        }
        assert!(!repo.base.join("demo-new").exists(), "{case}");
    };

    let shared_elsewhere = |place: &str| {
        record_worktree(&repo, "away", &repo.base.join("deleted").display().to_string());
        repo.write(".git/worktrees/away/commondir", format!("{place}\n"));
    };

    // Git itself does open the place of every record, and the shared directory that a record names.
    let trap = Trap::new("tree");
    record_worktree(&repo, "away", &format!("{}/tree", trap.name));
    command(&repo.root, &["worktree", "add", "-b", "raw", "../raw"]).output().unwrap();
    assert!(trap.sprung(), "Git does not follow records any more");
    let trap = Trap::new("packed-refs");
    shared_elsewhere(&trap.name);
    command(&repo.root, &["worktree", "add", "-b", "raw2", "../raw2"]).output().unwrap();
    assert!(trap.sprung(), "Git does not follow the shared directory of a record any more");
    std::fs::remove_dir_all(repo.root.join(".git/worktrees")).unwrap();

    let trap = Trap::new("packed-refs");
    shared_elsewhere(&trap.name);
    refused(trap, true, "a shared directory on a share");

    // On this computer, but nobody looked for links in it.
    let other = repo.base.join("other");
    let trap = Trap::behind(&other.join("refs"), r"heads\other");
    shared_elsewhere(&other.display().to_string());
    refused(trap, true, "another shared directory");

    let trap = Trap::new("tree");
    record_worktree(&repo, "away", &format!("{}/tree", trap.name));
    refused(trap, true, "a share");

    let trap = Trap::behind(&share, "tree");
    record_worktree(&repo, "away", &format!("{}/tree", share.display()));
    refused(trap, true, "a folder that is a link to a share");
    std::fs::remove_dir_all(&record).unwrap();

    // Git before 2.48 reads a relative path from the folder it runs in, not from the record.
    let door = repo.root.join("door");
    let trap = Trap::behind(&door, "tree");
    record_worktree(&repo, "away", "door/tree");
    refused(trap, true, "a path that older versions of Git read differently");
    std::fs::remove_dir(&door).unwrap();
    std::fs::remove_dir_all(&record).unwrap();

    refused(Trap::behind(&record, "gitdir"), false, "a record that is a link to a share");
    std::fs::remove_dir(&record).unwrap();
}

#[test]
fn a_link_where_the_new_worktree_goes_is_not_followed() {
    let repo = Repo::with(&[("a.txt", "one\n")]);
    // To a missing folder: whoever follows the link sees nothing there. No trap can stand here, because a
    // look at a link that names a pipe in full does not open the pipe.
    let folder = repo.base.join("demo-new");
    junction(&folder, &repo.base.join("missing").display().to_string());
    let refusal = create_worktree(&repo.root, "new", false).unwrap_err();
    // Orbit's own refusal: Git was not started to find the folder taken.
    assert!(refusal.ends_with("already exists") && !refusal.contains("fatal"), "{refusal}");
    std::fs::remove_dir(&folder).unwrap();
}

#[test]
fn ordinary_records_of_worktrees_are_listed_and_do_not_prevent_a_new_one() {
    let repo = Repo::with(&[("a.txt", "one\n")]);
    let list = || {
        let mut names: Vec<_> = worktrees(&repo.root)
            .unwrap()
            .into_iter()
            .map(|w| w.path.file_name().unwrap().to_owned())
            .collect();
        names.sort();
        names
    };
    repo.git(&["worktree", "add", "-q", "-b", "inside", "inside"]);
    create_worktree(&repo.root, "beside", false).unwrap();
    assert_eq!(list(), ["demo", "demo-beside", "inside"]);

    // As `git worktree add --relative-paths` writes it.
    repo.write(".git/worktrees/demo-beside/gitdir", "../../../../demo-beside/.git\n");
    assert_eq!(list(), ["demo", "demo-beside", "inside"]);

    // Left behind: a tree that was deleted, one on a drive that is gone, unfinished records, a file. And one
    // that was made in WSL or in a container.
    record_worktree(&repo, "deleted", &repo.base.join("deleted").display().to_string());
    record_worktree(&repo, "unplugged", "B:/tree");
    record_worktree(&repo, "linux", "/home/ada/orbit-no-such-tree");
    repo.write(".git/worktrees/empty/gitdir", "");
    std::fs::create_dir(repo.root.join(".git/worktrees/unfinished")).unwrap();
    repo.write(".git/worktrees/file", "");
    assert_eq!(list(), ["demo", "demo-beside", "inside"]);
    create_worktree(&repo.root, "new", false).unwrap();
    assert_eq!(list(), ["demo", "demo-beside", "demo-new", "inside"]);
}

#[test]
fn a_name_that_windows_shortens_cannot_hide_a_link() {
    // Only programs that ask for it can make a name with a final space or dot. Others then mean the name
    // without it, but only at the end of a path.
    let repo = Repo::with(&[("a.txt", "one\n")]);
    let exact = |name: &str| {
        let root = std::path::absolute(&repo.root).unwrap();
        PathBuf::from(format!(r"\\?\{}\{name}", root.display()))
    };
    let way = exact("way ");
    let trap = Trap::behind(&way, r"x\commondir");
    repo.write("below/.git", "gitdir: ../way /x\n");
    assert_eq!(orbit::git::inspect(&repo.root.join("below")), None);
    assert!(!trap.sprung(), "a file that leads through the link");
    std::fs::remove_file(repo.root.join("below/.git")).unwrap();
    std::fs::remove_dir(&way).unwrap();

    let trap = Trap::behind(&way, r"b\.git");
    let hash = repo.git(&["hash-object", "-w", "a.txt"]);
    let entry = format!("100644,{hash},way /b");
    repo.git(&["-c", "core.protectNTFS=false", "update-index", "--add", "--cacheinfo", &entry]);
    assert_eq!(query::changes(&repo.root), Err(Error::Untrusted));
    assert_eq!(dirty(&repo.root), None);
    assert!(!trap.sprung(), "a tracked file behind the link");
    std::fs::remove_file(repo.root.join(".git/index")).unwrap();
    std::fs::remove_dir(&way).unwrap();

    // An ordinary folder `way.`, which others take for the link `way`.
    std::fs::create_dir(exact("way.")).unwrap();
    let trap = Trap::behind(&exact("way"), ".git");
    query::changes(&repo.root).unwrap();
    assert!(!trap.sprung(), "a folder beside the link");
    std::fs::remove_dir(exact("way.")).unwrap();
}

#[test]
fn files_and_folders_can_take_the_place_of_each_other() {
    let repo = Repo::with(&[("tool", "one\n"), ("dir/a.txt", "one\n")]);
    std::fs::remove_file(repo.root.join("tool")).unwrap();
    std::fs::remove_dir_all(repo.root.join("dir")).unwrap();
    repo.write("tool/main.txt", "x");
    repo.write("dir", "x");
    assert_eq!(paths(repo.changes()), ["dir/a.txt", "tool", "dir", "tool/main.txt"]);
    let folder = Change { path: "tool".into(), ..repo.change("tool/main.txt") };
    assert_eq!(query::diff(&repo.root, &folder), Ok(Diff::default()), "only files have a difference");
}

#[test]
fn nested_repositories_are_told_from_ordinary_folders() {
    let repo = Repo::with(&[("a.txt", "one\n")]);
    repo.write("new/inner/file.txt", "x");
    git(&repo.root.join("new/inner"), &["init", "-q"]);
    std::fs::create_dir_all(repo.root.join("new/unfinished/.git")).unwrap();
    repo.write("new/unfinished/file.txt", "x");
    std::fs::create_dir_all(repo.root.join("new/empty")).unwrap();
    assert_eq!(paths(repo.changes()), ["new/inner/", "new/unfinished/file.txt"]);
}

#[test]
fn a_crafted_index_cannot_lead_outside_the_repository() {
    let repo = Repo::with(&[("a.txt", "one\n")]);
    let hash = repo.git(&["rev-parse", "HEAD"]);
    let blob = repo.git(&["rev-parse", "HEAD:a.txt"]);
    let index = repo.root.join(".git/index");
    let original = std::fs::read(&index).unwrap();
    let link = Trap::new(".git");
    let file = Trap::new("x.txt");
    for (mode, object, name) in [
        ("160000", &hash, link.name.clone()),
        ("100644", &blob, format!("{}/x.txt", file.name)),
        ("100644", &blob, "../outside.txt".into()),
        ("100644", &blob, "in/../../outside.txt".into()),
        ("100644", &blob, "..\\outside.txt".into()),
        ("100644", &blob, "C:/outside.txt".into()),
    ] {
        // Git refuses to write such a name: write another one of the same length, then change the bytes.
        let plain = "z".repeat(name.len());
        repo.git(&["update-index", "--add", "--cacheinfo", &format!("{mode},{object},{plain}")]);
        let mut bytes = std::fs::read(&index).unwrap();
        let at = bytes.windows(plain.len()).position(|w| w == plain.as_bytes()).unwrap();
        bytes[at..at + plain.len()].copy_from_slice(name.as_bytes());
        std::fs::write(&index, bytes).unwrap();
        assert_eq!(query::changes(&repo.root), Err(Error::Untrusted), "{name}");
        assert_eq!(dirty(&repo.root), None, "{name}");
        std::fs::write(&index, &original).unwrap();
        // The same name as it would come from a commit.
        let change =
            Change { path: name.clone(), from: None, kind: Kind::Deleted, staged: true, unstaged: false };
        assert_eq!(query::diff(&repo.root, &change), Err(Error::Untrusted), "{name}");
    }
    assert!(!link.sprung() && !file.sprung());

    // Git recognises a submodule by the first digits only.
    let trap = Trap::new("HEAD");
    repo.write("sub/.git", format!("gitdir: {}\n", trap.name));
    repo.git(&["update-index", "--add", "--cacheinfo", &format!("100644,{blob},sub")]);
    let mut bytes = std::fs::read(&index).unwrap();
    let name = bytes.windows(4).rposition(|w| w == b"sub\0").unwrap();
    bytes[name - 38..name - 34].copy_from_slice(&0o160_644u32.to_be_bytes());
    std::fs::write(&index, bytes).unwrap();
    assert!(repo.git(&["ls-files", "--stage"]).contains("160644"));
    assert_eq!(query::changes(&repo.root), Err(Error::Untrusted));
    assert_eq!(dirty(&repo.root), None);
    assert!(!trap.sprung());
}

#[test]
fn a_folder_with_a_semicolon_is_supported() {
    let repo = Repo::at("a;b/demo");
    repo.commit("first", &[("a.txt", "one\n")]);
    assert_eq!(dirty(&repo.root), Some(false));
    repo.write("a.txt", "two\n");
    assert_eq!(dirty(&repo.root), Some(true));
    ask_everything(&repo.root).unwrap();
    assert_eq!(repo.diff("a.txt").lines.len(), 3);
    let linked = create_worktree(&repo.root, "feat/x", false).unwrap();
    // Written as the disk has it, which the temporary folder may not be.
    assert_eq!(linked.canonicalize().unwrap(), repo.base.join("a;b/demo-feat-x").canonicalize().unwrap());
    assert_eq!(query::changes(&linked).unwrap().head, Head::Branch("feat/x".into()));
}

/// A repository `demo` with a folder `sub`, and beside it `plain`, which is in no repository.
fn repository_beside_a_plain_folder() -> Repo {
    let repo = Repo::with(&[("sub/a.txt", "one\n")]);
    std::fs::create_dir(repo.base.join("plain")).unwrap();
    repo
}

/// Orbit must find nothing for `dir`, whose written path climbs into `repo`.
fn assert_in_no_repository(repo: &Repo, dir: &Path) {
    assert_eq!(orbit::git::inspect(dir), None, "{dir:?}");
    assert!(worktrees(dir).is_err(), "{dir:?}");
    assert!(create_worktree(dir, "new", false).is_err(), "{dir:?}");
    assert!(!repo.base.join("demo-new").exists(), "{dir:?}");
    assert_eq!(repo.git(&["branch", "--list", "new"]), "", "{dir:?}");
    assert_eq!(query::changes(dir), Err(Error::NoRepository), "{dir:?}");
}

#[test]
fn a_way_back_out_of_a_repository_is_taken_before_looking_for_it() {
    let repo = repository_beside_a_plain_folder();
    assert_in_no_repository(&repo, &repo.root.join("sub").join("..").join("..").join("plain"));
}

#[test]
fn a_link_that_leaves_a_repository_is_followed_before_looking_for_it() {
    let repo = repository_beside_a_plain_folder();
    let link = repo.root.join("link");
    junction(&link, &repo.base.join("plain").display().to_string());
    assert_in_no_repository(&repo, &link);
    std::fs::remove_dir(&link).unwrap();
}

#[test]
fn a_link_from_outside_leads_to_the_repository_of_the_real_folder() {
    let repo = repository_beside_a_plain_folder();
    let door = repo.base.join("plain").join("door");
    junction(&door, &repo.root.join("sub").display().to_string());
    let real = repo.root.canonicalize().unwrap();
    let same = |path: &Path| assert_eq!(path.canonicalize().unwrap(), real, "{path:?}");

    let info = orbit::git::inspect(&door).unwrap();
    assert_eq!((info.name.as_str(), info.branch.as_str()), ("demo", "main"));
    same(&info.worktree);
    assert!(!info.worktree.starts_with(repo.base.join("plain")));
    same(&worktrees(&door).unwrap()[0].path);
    ask_everything(&door).unwrap();
    // Another letter case names the same folder.
    let upper = PathBuf::from(repo.root.display().to_string().to_ascii_uppercase());
    assert_eq!(orbit::git::inspect(&upper).unwrap().name, "demo");
    same(&worktrees(&upper).unwrap()[0].path);
    let made = create_worktree(&door, "new", false).unwrap();
    assert!(made.join("sub/a.txt").is_file() && made.ends_with("demo-new"), "{made:?}");
    std::fs::remove_dir(&door).unwrap();
}

/// A folder that was moved, with a junction left in its place, which the pointers of Git still name.
#[test]
fn a_linked_worktree_whose_pointers_go_through_a_junction_still_answers() {
    let repo = Repo::at("real/demo");
    repo.commit("first", &[("a.txt", "one\n")]);
    repo.git(&["worktree", "add", "-q", "-b", "side", "../side"]);
    // As the disk has them: a junction holds its target as written.
    let real = repo.base.canonicalize().unwrap().display().to_string();
    let old = repo.base.join("old");
    junction(&old, &format!(r"{}\real", real.trim_start_matches(r"\\?\")));
    let through = old.display().to_string().replace('\\', "/");
    repo.write(".git/worktrees/side/gitdir", format!("{through}/side/.git\n"));
    repo.write("../side/.git", format!("gitdir: {through}/demo/.git/worktrees/side\n"));

    for tree in [old.join("side"), repo.base.join("real/side")] {
        assert_eq!(orbit::git::inspect(&tree).unwrap().branch, "side", "{tree:?}");
        ask_everything(&tree).unwrap();
        assert_eq!(worktrees(&tree).unwrap().len(), 2, "{tree:?}");
    }
    assert_eq!(worktrees(&old.join("demo")).unwrap().len(), 2);
    create_worktree(&old.join("demo"), "new", false).unwrap();
    std::fs::remove_dir(&old).unwrap();
}
