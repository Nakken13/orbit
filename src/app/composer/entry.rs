//! Terminals that are being prepared: what the user has filled in, before anything exists.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::claude::hooks;
use crate::geometry::{Point, Rect};
use crate::model::{Kind, Session, numbered};
use crate::objects::MAX_TEXT;
use crate::platform::shell::{is_safe_for_scripts, split_args};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Type {
    #[default]
    Claude,
    PowerShell,
    Cmd,
    Other,
}

impl Type {
    pub fn of(kind: &Kind) -> Self {
        match kind {
            Kind::Claude => Self::Claude,
            Kind::PowerShell => Self::PowerShell,
            Kind::Cmd => Self::Cmd,
            Kind::Custom { .. } => Self::Other,
        }
    }
}

/// Where a terminal starts that was given no folder. Claude reads and changes what is in its folder, so that
/// one is always chosen.
pub fn home_of(kind: &Kind) -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").filter(|_| !kind.is_claude()).map(PathBuf::from)
}

/// What an empty folder field says about it.
pub fn folder_hint(kind: &Kind) -> &'static str {
    if kind.is_claude() { r"C:\projects\my-app" } else { "Your user folder" }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    /// Stays the same while the entry moves in the list.
    pub key: u64,
    pub kind: Type,
    pub name: String,
    pub role: String,
    pub folder: String,
    pub model: String,
    pub effort: String,
    /// As typed: options of Claude Code, or the arguments of another program.
    pub args: String,
    pub program: String,
    /// First command of a shell.
    pub startup: String,
    pub instructions: String,
    pub prompt: String,
    /// Where the user wants its middle. Without it, Orbit finds a place.
    pub at: Option<Point>,
    /// Can hold secrets: only the names are ever shown, and nothing is saved.
    pub env: BTreeMap<String, String>,
}

/// A value that can be given to other entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Type,
    Role,
    Folder,
    /// With the effort, whose levels depend on it.
    Model,
    /// With the program that they are for.
    Args,
    Startup,
    Instructions,
    Prompt,
}

impl Part {
    /// Whether an entry of this type has the field.
    pub fn fits(self, to: Type) -> bool {
        match self {
            Self::Model => to == Type::Claude,
            Self::Args => matches!(to, Type::Claude | Type::Other),
            Self::Startup => matches!(to, Type::PowerShell | Type::Cmd),
            _ => true,
        }
    }
}

impl Entry {
    pub fn dir(&self) -> Option<PathBuf> {
        let folder = self.folder.trim().trim_matches('"');
        (!folder.is_empty()).then(|| PathBuf::from(folder))
    }

    /// What the list shows, and the base of the final name.
    pub fn shown_name(&self) -> String {
        let folder = || Some(self.dir()?.file_name()?.to_string_lossy().into_owned());
        let typed = [&self.name, &self.role].into_iter().find_map(|t| filled(t));
        let name = typed.or_else(folder).unwrap_or_else(|| self.kind().label().to_owned());
        name.chars().filter(|c| !c.is_control()).take(80).collect()
    }

    /// Whether another entry has this value, or can have it.
    pub fn accepts(&self, part: Part, from: &Self) -> bool {
        // Options of one program mean nothing to another.
        part.fits(self.kind) && (part != Part::Args || self.kind == from.kind)
    }

    /// Whether taking this value would change nothing.
    pub fn has(&self, part: Part, from: &Self) -> bool {
        match part {
            Part::Type => self.kind == from.kind,
            Part::Role => self.role == from.role,
            Part::Folder => self.folder == from.folder,
            Part::Model => (&self.model, &self.effort) == (&from.model, &from.effort),
            Part::Args => (&self.args, &self.program) == (&from.args, &from.program),
            Part::Startup => self.startup == from.startup,
            Part::Instructions => self.instructions == from.instructions,
            Part::Prompt => self.prompt == from.prompt,
        }
    }

    pub fn take(&mut self, part: Part, from: &Self) {
        match part {
            Part::Type => self.kind = from.kind,
            Part::Role => self.role.clone_from(&from.role),
            Part::Folder => self.folder.clone_from(&from.folder),
            Part::Model => {
                self.model.clone_from(&from.model);
                self.effort.clone_from(&from.effort);
            }
            Part::Args => {
                self.args.clone_from(&from.args);
                self.program.clone_from(&from.program);
            }
            Part::Startup => self.startup.clone_from(&from.startup),
            Part::Instructions => self.instructions.clone_from(&from.instructions),
            Part::Prompt => self.prompt.clone_from(&from.prompt),
        }
    }

    fn program(&self) -> &str {
        self.program.trim().trim_matches('"')
    }

    pub fn kind(&self) -> Kind {
        match self.kind {
            Type::Claude => Kind::Claude,
            Type::PowerShell => Kind::PowerShell,
            Type::Cmd => Kind::Cmd,
            Type::Other => Kind::Custom { program: self.program().to_owned(), args: split_args(&self.args) },
        }
    }

    pub fn session(&self, name: String, rect: Rect) -> Session {
        let kind = self.kind();
        let dir = self.dir().or_else(|| home_of(&kind));
        let mut s = Session::new(name, kind, dir, rect);
        if self.kind == Type::Claude {
            s.model = filled(&self.model);
            s.effort = filled(&self.effort);
            s.args = split_args(&self.args);
        }
        if Part::Startup.fits(self.kind) {
            s.startup = filled(&self.startup);
        }
        s.env.clone_from(&self.env);
        s.role = filled(&self.role);
        s.instructions = filled(&self.instructions);
        s.prompt = filled(&self.prompt);
        s
    }
}

pub fn filled(text: &str) -> Option<String> {
    Some(text.trim().to_owned()).filter(|t| !t.is_empty())
}

/// Names for all entries, different from each other and from those already `taken`.
pub fn names(entries: &[Entry], taken: impl Fn(&str) -> bool) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for e in entries {
        all.push(numbered(&e.shown_name(), |n| taken(n) || all.iter().any(|a| a == n)));
    }
    all
}

/// The entries, and the one that is shown. There is always one.
#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub entries: Vec<Entry>,
    pub at: usize,
    next: u64,
}

impl List {
    pub fn new(first: Entry) -> Self {
        Self { entries: vec![Entry { key: 1, ..first }], at: 0, next: 2 }
    }

    pub fn current(&self) -> &Entry {
        &self.entries[self.at]
    }

    pub fn current_mut(&mut self) -> &mut Entry {
        &mut self.entries[self.at]
    }

    /// Goes to a neighbour in the list.
    pub fn select(&mut self, by: isize) {
        self.at = self.at.saturating_add_signed(by).min(self.entries.len() - 1);
    }

    pub fn push(&mut self, e: Entry) {
        self.insert(self.entries.len(), e);
    }

    /// One entry instead of all of them.
    pub fn restart(&mut self, first: Entry) {
        self.entries.clear();
        self.push(first);
    }

    /// Another terminal like the current one, in another folder.
    pub fn add(&mut self, folder: String) {
        let Entry { kind, model, effort, .. } = self.current().clone();
        self.push(Entry { kind, model, effort, folder, ..Entry::default() });
    }

    pub fn duplicate(&mut self) {
        // Its own place would be over this one.
        self.insert(self.at + 1, Entry { at: None, ..self.current().clone() });
    }

    fn insert(&mut self, at: usize, e: Entry) {
        self.entries.insert(at, Entry { key: self.next, ..e });
        self.next += 1;
        self.at = at;
    }

    /// The last one stays.
    pub fn remove(&mut self) -> bool {
        if self.entries.len() == 1 {
            return false;
        }
        self.entries.remove(self.at);
        self.at = self.at.min(self.entries.len() - 1);
        true
    }

    /// Moves the current entry in the list.
    pub fn shift(&mut self, by: isize) {
        if let Some(to) = self.at.checked_add_signed(by).filter(|to| *to < self.entries.len()) {
            self.entries.swap(self.at, to);
            self.at = to;
        }
    }

    /// Gives a value of the current entry to these others. Tells how many have changed.
    pub fn apply(&mut self, part: Part, to: &[u64]) -> usize {
        let from = self.current().clone();
        let mut changed = 0;
        for e in self.entries.iter_mut().filter(|e| to.contains(&e.key) && e.accepts(part, &from)) {
            changed += usize::from(!e.has(part, &from));
            e.take(part, &from);
        }
        changed
    }

    /// Removes the entries that were launched. Tells whether some are left.
    pub fn launched(&mut self, keys: &[u64]) -> bool {
        self.entries.retain(|e| !keys.contains(&e.key));
        self.at = self.at.min(self.entries.len().saturating_sub(1));
        !self.entries.is_empty()
    }
}

/// What is known about a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Folder {
    Missing,
    /// The working tree it belongs to, or itself outside of a repository.
    Found {
        tree: PathBuf,
        git: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    Missing,
    Direct,
    /// A `.cmd` or `.bat` file, started by cmd.exe.
    Script,
}

/// The field a problem is shown under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Folder,
    Program,
    Model,
    Args,
    Texts,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub spot: Spot,
    /// The entry cannot start. Otherwise it is only a warning.
    pub blocks: bool,
    pub words: String,
    /// A worktree would solve it.
    pub worktree: bool,
}

/// What threads have found out so far. `None` while they are still looking, which blocks nothing: every
/// session is checked again when its turn to start has come.
pub struct Known<'a> {
    pub folder: &'a dyn Fn(&Path) -> Option<Folder>,
    pub program: &'a dyn Fn(&str) -> Option<Program>,
    pub claude_missing: bool,
    /// Names and working trees of the agents that already run.
    pub running: &'a [(String, PathBuf)],
}

/// Claude Code accepts these options without a word, and the terminal may be out of view.
fn skips_questions(args: &[String]) -> bool {
    let mode = "bypassPermissions";
    let skips = args
        .iter()
        .any(|a| a == "--dangerously-skip-permissions" || a.strip_prefix("--permission-mode=") == Some(mode));
    let chosen = args.windows(2).any(|w| w[0] == "--permission-mode" && w[1] == mode);
    skips || chosen
}

const UNASKED: &str = "Claude will not ask before it changes files or runs commands";

fn unasked(e: &Entry) -> Option<Problem> {
    let skips = e.kind == Type::Claude && skips_questions(&split_args(&e.args));
    skips.then(|| Problem { spot: Spot::Args, blocks: false, words: UNASKED.into(), worktree: false })
}

/// What deserves a second look in a command that somebody else wrote.
pub fn risks(kind: &Kind, args: &[String]) -> Vec<&'static str> {
    let (args, network) = match kind {
        Kind::Custom { program, args } => {
            let claude = Path::new(program).file_stem().is_some_and(|n| n.eq_ignore_ascii_case("claude"));
            // Windows takes both signs, also mixed.
            let network = program.replace('/', r"\").starts_with(r"\\");
            (if claude { args.as_slice() } else { &[] }, network)
        }
        _ if kind.is_claude() => (args, false),
        _ => return vec![],
    };
    let has = |names: &[&str]| args.iter().any(|a| names.contains(&a.split('=').next().unwrap_or_default()));
    let programs = ["--mcp-config", "--plugin-dir", "--plugin-url", "--agents", "--setting-sources"];
    [
        (network, "This program is on a network"),
        (skips_questions(args), UNASKED),
        (has(&["--allowedTools", "--allowed-tools"]), "Claude will use some tools without asking"),
        (has(&programs), "Its options can load other programs and instructions"),
    ]
    .into_iter()
    .filter_map(|(on, words)| on.then_some(words))
    .collect()
}

/// For each entry, what keeps it from starting first.
pub fn problems(entries: &[Entry], known: &Known<'_>) -> Vec<Vec<Problem>> {
    // One tree has one name here, whatever the letters its path is written in.
    let same = |tree: &Path| tree.to_string_lossy().to_lowercase();
    let folders: Vec<Option<Folder>> = entries
        .iter()
        .map(|e| e.dir().filter(|d| d.is_absolute()).and_then(|d| (known.folder)(&d)))
        .collect();
    let tree_of = |(folder, e): (&Option<Folder>, &Entry)| match folder {
        Some(Folder::Found { tree, git }) if e.kind == Type::Claude => Some((same(tree), *git)),
        _ => None,
    };
    let trees: Vec<Option<(String, bool)>> = folders.iter().zip(entries).map(tree_of).collect();
    let running: Vec<(&str, String)> = known.running.iter().map(|r| (r.0.as_str(), same(&r.1))).collect();
    let sharing = |i: usize| {
        let (tree, git) = trees[i].as_ref()?;
        let shares = |o: &usize| *o != i && trees[*o].as_ref().is_some_and(|t| t.0 == *tree);
        let prepared = (0..entries.len()).filter(shares);
        let running = running.iter().filter(|r| r.1 == *tree).map(|r| r.0.to_owned());
        let mut names = prepared.map(|o| entries[o].shown_name()).chain(running);
        let first = names.next()?;
        let who = match names.count() {
            0 => first,
            more => format!("{first} and {more} more"),
        };
        let advice = if *git { "A Git worktree avoids colliding edits" } else { "Their edits can collide" };
        let words = format!("Also used by {who}. {advice}.");
        Some(Problem { spot: Spot::Folder, blocks: false, words, worktree: *git })
    };
    let blocked = |i: usize| {
        let e = &entries[i];
        let missing = matches!(folders[i], Some(Folder::Missing));
        let folder = match e.dir() {
            None => (e.kind == Type::Claude).then_some("Choose a folder"),
            Some(d) if !d.is_absolute() => Some(r"Enter a whole path, such as C:\projects"),
            Some(_) => missing.then_some("This folder does not exist"),
        };
        let claude = e.kind == Type::Claude;
        let kind = e.kind();
        let programs = kind.programs();
        let program = if claude {
            let words = crate::app::NO_CLAUDE;
            known.claude_missing.then(|| words.to_owned())
        } else if programs == [""] {
            Some("Enter a program to run".to_owned())
        } else {
            let absent = programs.iter().all(|p| (known.program)(p) == Some(Program::Missing));
            absent.then(|| format!("{} was not found on this computer", kind.label()))
        };
        let model = claude && filled(&e.model).is_some_and(|m| !hooks::is_name(&m));
        let args = match e.kind {
            Type::Claude => hooks::check_extra(&split_args(&e.args)).err(),
            // While the program is looked for, it may be one.
            Type::Other if matches!((known.program)(e.program()), None | Some(Program::Script)) => {
                let mut unsafe_args = split_args(&e.args).into_iter().filter(|a| !is_safe_for_scripts(a));
                let words = "The arguments of a script cannot contain \" % & | < > ^";
                unsafe_args.next().map(|a| format!("{words}, as in {}", a.escape_debug()))
            }
            _ => None,
        };
        let long = [&e.instructions, &e.prompt].into_iter().any(|t| t.len() > MAX_TEXT);
        [
            (Spot::Folder, folder.map(Into::into)),
            (Spot::Program, program),
            (Spot::Model, model.then(|| "A model name has no spaces or signs like &".to_owned())),
            (Spot::Args, args),
            (Spot::Texts, long.then(|| "Each text can have at most 64 KB".to_owned())),
        ]
    };
    (0..entries.len())
        .map(|i| {
            let blocks = blocked(i).into_iter().filter_map(|(spot, words)| {
                Some(Problem { spot, blocks: true, words: words?, worktree: false })
            });
            blocks.chain(sharing(i)).chain(unasked(&entries[i])).collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, folder: &str) -> Entry {
        Entry { name: name.into(), folder: folder.into(), ..Entry::default() }
    }

    fn list(names: &[&str]) -> List {
        let mut l = List::new(entry(names[0], r"C:\work\shop"));
        for n in &names[1..] {
            l.add(r"C:\work\shop".into());
            l.current_mut().name = (*n).into();
        }
        l
    }

    #[test]
    fn options_that_load_programs_or_skip_questions_deserve_a_second_look() {
        let claude = |args: &str| risks(&Kind::Claude, &split_args(args)).len();
        assert_eq!(claude("--add-dir docs --verbose"), 0);
        for one in [
            "--dangerously-skip-permissions",
            "--permission-mode bypassPermissions",
            "--allowedTools Bash",
            "--mcp-config=a.json",
            "--plugin-dir x",
        ] {
            assert_eq!(claude(one), 1, "{one}");
        }
        let program = |p: &str| risks(&Kind::Custom { program: p.into(), args: vec![] }, &[]).len();
        assert_eq!((program("npm"), program(r"C:\x.exe"), program("/x")), (0, 0, 0));
        for one in [r"\\server\x.exe", "//server/x.exe", r"/\server\x.exe", r"\/server\x.exe"] {
            assert_eq!(program(one), 1, "{one}");
        }
        for claude in ["claude", r"C:\bin\Claude.exe", "claude.cmd"] {
            let args = vec!["--dangerously-skip-permissions".to_owned()];
            assert_eq!(risks(&Kind::Custom { program: claude.into(), args }, &[]).len(), 1, "{claude}");
        }
    }

    fn order(l: &List) -> Vec<&str> {
        l.entries.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn a_new_entry_keeps_the_configuration_and_not_the_texts() {
        let mut l = List::new(Entry {
            model: "opus".into(),
            effort: "high".into(),
            role: "Reviewer".into(),
            prompt: "Review".into(),
            args: "--verbose".into(),
            at: Some(Point { x: 1.0, y: 2.0 }),
            ..entry("api", r"C:\work\api")
        });
        l.add(r"C:\work\web".into());
        let new = Entry {
            key: 2,
            folder: r"C:\work\web".into(),
            model: "opus".into(),
            effort: "high".into(),
            ..Entry::default()
        };
        assert_eq!((l.at, l.current()), (1, &new));
        l.at = 0;
        l.duplicate();
        assert_eq!((l.at, l.entries.len()), (1, 3), "beside the original");
        let copy = l.current();
        assert_eq!((copy.key, copy.prompt.as_str(), copy.role.as_str()), (3, "Review", "Reviewer"));
        assert_eq!(copy.at, None, "two at one place would overlap");
    }

    #[test]
    fn entries_move_and_leave_with_the_selection() {
        let mut l = list(&["a", "b", "c"]);
        l.shift(-1);
        assert_eq!((order(&l), l.at), (vec!["a", "c", "b"], 1));
        l.shift(-1);
        l.shift(-1);
        assert_eq!((order(&l), l.at), (vec!["c", "a", "b"], 0), "it stops at the end");
        l.at = 2;
        assert!(l.remove());
        assert_eq!((order(&l), l.at), (vec!["c", "a"], 1));
        assert!(l.remove());
        assert!(!l.remove(), "one is always left");
        assert_eq!(order(&l), ["c"]);
    }

    #[test]
    fn a_value_goes_to_the_chosen_entries_that_have_the_field() {
        let mut l = list(&["a", "b", "c"]);
        l.entries[1].kind = Type::PowerShell;
        l.at = 0;
        (l.entries[0].model, l.entries[0].effort) = ("haiku".into(), "low".into());
        assert_eq!(l.apply(Part::Model, &[2, 3]), 1, "a shell has no model");
        assert_eq!((l.entries[2].model.as_str(), l.entries[2].effort.as_str()), ("haiku", "low"));
        assert_eq!(l.apply(Part::Model, &[3]), 0, "nothing changes the second time");
        l.entries[0].folder = r"D:\other".into();
        assert_eq!(l.apply(Part::Folder, &[3]), 1);
        assert_eq!(
            (l.entries[1].folder.as_str(), l.entries[2].folder.as_str()),
            (r"C:\work\shop", r"D:\other")
        );
        assert_eq!(order(&l), ["a", "b", "c"]);
    }

    #[test]
    fn launched_entries_leave_and_the_blocked_ones_stay() {
        let mut l = list(&["a", "b", "c"]);
        assert!(l.launched(&[1, 3]));
        assert_eq!((order(&l), l.at), (vec!["b"], 0));
        assert!(!l.launched(&[2]));
    }

    #[test]
    fn names_come_from_the_folder_and_never_repeat() {
        let mut all = vec![entry("", r"C:\work\shop"), entry("", r"C:\work\shop\"), entry("web", "")];
        all.push(Entry { role: "Reviewer".into(), ..entry("", r"C:\work\shop") });
        all.push(entry("  shop 3 ", ""));
        let taken = |n: &str| n == "shop";
        assert_eq!(names(&all, taken), ["shop 2", "shop 3", "web", "Reviewer", "shop 3 2"]);
        let long = names(&[entry(&"x".repeat(200), "")], |_| false);
        assert_eq!(long[0].len(), 80);
    }

    #[test]
    fn a_session_gets_only_what_its_type_has() {
        let all = Entry {
            role: " Reviewer ".into(),
            model: " opus ".into(),
            effort: "high".into(),
            args: "--add-dir \"C:\\my docs\"".into(),
            program: "npm".into(),
            startup: "cargo test".into(),
            instructions: "Read first.\n".into(),
            prompt: "  ".into(),
            ..entry("x", "\"C:\\work\"")
        };
        let of = |kind| Entry { kind, ..all.clone() }.session("x".into(), Rect::new(1.0, 2.0, 3.0, 4.0));
        let s = of(Type::Claude);
        assert_eq!((s.kind, s.cwd), (Kind::Claude, Some(PathBuf::from(r"C:\work"))));
        assert_eq!((s.model.as_deref(), s.effort.as_deref()), (Some("opus"), Some("high")));
        assert_eq!(s.args, ["--add-dir", r"C:\my docs"]);
        assert_eq!((s.role.as_deref(), s.startup), (Some("Reviewer"), None));
        assert_eq!((s.instructions.as_deref(), s.prompt), (Some("Read first."), None));
        let s = of(Type::Cmd);
        assert_eq!((s.kind, s.startup.as_deref()), (Kind::Cmd, Some("cargo test")));
        assert_eq!((s.model, s.effort, s.args.len()), (None, None, 0));
        let s = of(Type::Other);
        let args = vec!["--add-dir".into(), r"C:\my docs".into()];
        assert_eq!((s.kind, s.args.len()), (Kind::Custom { program: "npm".into(), args }, 0));
    }

    fn found(dir: &Path) -> Option<Folder> {
        let text = dir.to_str()?.replace("c:", "C:");
        if text.contains("slow") {
            return None;
        }
        if text.contains("gone") {
            return Some(Folder::Missing);
        }
        let git = text.starts_with(r"C:\repo");
        let tree = if git { PathBuf::from(r"C:\repo") } else { dir.to_owned() };
        Some(Folder::Found { tree, git })
    }

    fn check(
        entries: &[Entry],
        running: &[(String, PathBuf)],
        claude_missing: bool,
    ) -> Vec<Vec<(Spot, bool, String)>> {
        let program = |p: &str| {
            let found = if p.contains("missing") { Program::Missing } else { Program::Direct };
            (p != "slow").then_some(found)
        };
        let known = Known { folder: &found, program: &program, claude_missing, running };
        let all = problems(entries, &known);
        all.into_iter().map(|e| e.into_iter().map(|p| (p.spot, p.blocks, p.words)).collect()).collect()
    }

    #[test]
    fn what_cannot_start_is_blocked_with_its_reason() {
        let other =
            |program: &str| Entry { kind: Type::Other, program: program.into(), ..entry("x", r"C:\a") };
        let with = |f: fn(&mut Entry)| {
            let mut e = entry("x", r"C:\a");
            f(&mut e);
            e
        };
        let cases = [
            (entry("x", ""), Spot::Folder, "Choose a folder"),
            (entry("x", "work"), Spot::Folder, r"Enter a whole path, such as C:\projects"),
            (entry("x", r"C:\gone"), Spot::Folder, "This folder does not exist"),
            (other(""), Spot::Program, "Enter a program to run"),
            (other("missing-tool"), Spot::Program, "missing-tool was not found on this computer"),
            (with(|e| e.model = "a b".into()), Spot::Model, "A model name has no spaces or signs like &"),
        ];
        for (e, spot, words) in cases {
            assert_eq!(check(&[e], &[], false), [[(spot, true, words.to_owned())]]);
        }
        let prompt = check(&[with(|e| e.args = "--verbose fix it".into())], &[], false);
        assert!(prompt[0][0].1 && prompt[0][0].0 == Spot::Args, "{prompt:?}");
        let long = check(&[with(|e| e.prompt = "x".repeat(MAX_TEXT + 1))], &[], false);
        assert_eq!((long[0][0].0, long[0][0].1), (Spot::Texts, true));
        let claude = check(&[entry("x", r"C:\a")], &[], true);
        assert_eq!((claude[0][0].0, claude[0][0].1), (Spot::Program, true));
        let slow = Entry { args: "--filter=a&ver".into(), ..other("slow") };
        assert!(check(&[slow], &[], false)[0][0].1, "it may be a script");
        let shell = Entry { kind: Type::PowerShell, ..entry("x", "") };
        for fine in [shell, entry("x", r"C:\a"), entry("x", r"C:\slow"), other("slow"), other("npm")] {
            assert_eq!(check(&[fine], &[], false), [[]]);
        }
    }

    #[test]
    fn an_agent_that_asks_for_no_permission_gets_a_warning() {
        let with = |args: &str| [Entry { args: args.into(), ..entry("x", r"C:\a") }];
        let modes = ["--permission-mode bypassPermissions", "--permission-mode=bypassPermissions"];
        for args in ["--dangerously-skip-permissions"].into_iter().chain(modes) {
            let words = "Claude will not ask before it changes files or runs commands".to_owned();
            assert_eq!(check(&with(args), &[], false), [[(Spot::Args, false, words)]], "{args}");
        }
        assert_eq!(check(&with("--permission-mode plan"), &[], false), [[]]);
    }

    #[test]
    fn one_tree_for_two_agents_is_a_warning_and_not_a_refusal() {
        let shell = Entry { kind: Type::PowerShell, ..entry("shell", r"C:\repo") };
        let all =
            [entry("api", r"C:\repo\api"), entry("web", r"c:\repo\web"), shell, entry("docs", r"D:\docs")];
        let found = check(&all, &[], false);
        let warning = |who: &str| {
            vec![(Spot::Folder, false, format!("Also used by {who}. A Git worktree avoids colliding edits."))]
        };
        assert_eq!(found, [warning("web"), warning("api"), vec![], vec![]]);
        let running = [("Checkout".to_owned(), PathBuf::from(r"D:\DOCS"))];
        let found = check(&all[2..], &running, false);
        let same = vec![(Spot::Folder, false, "Also used by Checkout. Their edits can collide.".to_owned())];
        assert_eq!(found, [vec![], same]);
        let three = check(&[all[0].clone(), all[0].clone(), all[0].clone()], &running, false);
        assert_eq!(three[0], warning("api and 1 more"));
    }
}
