//! The entries being prepared, and what Orbit does with them.

use std::cell::OnceCell;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;

use super::entry::{Entry, Folder, Known, List, Problem, Program, Type, names, problems};
use super::facts::{Answer, Facts, Question, Sample};
use super::place::places;
use crate::app::dialogs::Dialog;
use crate::app::{App, CliState};
use crate::claude::hooks::{self, Conversation};
use crate::geometry::{Point, Rect, free_slot};
use crate::model::{Group, Kind, Session};
use crate::platform::process::pid_usage;
use crate::platform::shell::{Resolved, join_args};

/// Stands for the identifier that Orbit gives to the conversation at its start.
const NEW: &str = "00000000-0000-4000-8000-000000000000";

/// What the line beside the title says.
pub(super) enum Said {
    Told(String),
    /// It can be taken back.
    Done(String),
    /// These entries were left here earlier.
    Kept,
}

/// Lives until its entries are launched. Never saved.
pub(in crate::app) struct Draft {
    pub(super) list: List,
    /// As it was proposed, before the user did anything.
    fresh: List,
    /// Before and after what can be taken back.
    undo: Option<(List, List)>,
    pub(super) said: Option<Said>,
    /// Middle of the view, for entries without a place of their own.
    near: Point,
    pub(super) facts: Facts,
    samples: Arc<Mutex<Vec<Sample>>>,
    /// Settings file with the hooks, when Claude Code will get one. Unknown until it was found.
    hooks: OnceCell<Option<PathBuf>>,
    /// The name of the current entry takes the keyboard in the next frame.
    pub(super) name_next: bool,
    pub(super) board: super::board::Board,
    pub(super) focused: bool,
}

/// What follows from the entries.
pub(super) struct Now {
    /// The entries that the rest was computed for.
    of: List,
    pub(super) problems: Vec<Vec<Problem>>,
    pub(super) names: Vec<String>,
    pub(super) places: Vec<Rect>,
    /// Frames that are on the canvas already.
    pub(super) taken: Vec<Rect>,
}

impl Now {
    pub(super) fn ready(&self, i: usize) -> bool {
        !self.problems[i].iter().any(|p| p.blocks)
    }
}

impl Draft {
    /// Changes the list, and offers to take it back.
    pub(super) fn change(&mut self, f: impl FnOnce(&mut List) -> String) {
        let before = self.list.clone();
        self.said = Some(Said::Done(f(&mut self.list)));
        self.undo = Some((before, self.list.clone()));
    }

    pub(super) fn start_over(&mut self, first: Entry) {
        self.change(|list| {
            list.restart(first);
            "Draft cleared".into()
        });
        self.fresh = self.list.clone();
    }

    /// What was done since would be lost with it, so the offer ends with the next change.
    pub(super) fn drop_undo(&mut self) {
        if self.undo.as_ref().is_some_and(|(_, after)| after.entries != self.list.entries) {
            self.undo = None;
            self.said = None;
        }
    }

    pub(super) fn take_back(&mut self) {
        let key = self.list.current().key;
        let Some((before, after)) = self.undo.take() else { return };
        let removed = before.entries.len() > after.entries.len();
        self.list = before;
        // The entry that is shown stays, unless another one comes back.
        if let Some(at) = self.list.entries.iter().position(|e| e.key == key).filter(|_| !removed) {
            self.list.at = at;
        }
    }

    pub(super) fn samples(&self) -> Vec<Sample> {
        self.samples.lock().clone()
    }

    /// Before something moves by hand: the others stay where they are.
    pub(super) fn pin(&mut self, places: &[Rect]) {
        for (e, r) in self.list.entries.iter_mut().zip(places) {
            e.at = Some(r.center());
        }
    }
}

impl App {
    /// Opens the entries that wait for their launch, with one more if there is a `first` one.
    pub(in crate::app) fn compose(&mut self, first: Option<Entry>) {
        let near = self.heading().visible(self.view.w, self.view.h).center();
        let mut draft = match (self.launch.draft.take(), first) {
            (Some(mut d), first) => {
                d.said = Some(Said::Kept);
                if let Some(e) = first {
                    d.list.push(e);
                }
                d
            }
            (None, first) => {
                let fresh = List::new(self.first_entry());
                // What comes from the other dialog was typed, so it is kept like any draft.
                let list = first.map_or_else(|| fresh.clone(), List::new);
                Box::new(Draft {
                    fresh,
                    list,
                    undo: None,
                    said: None,
                    near,
                    facts: Facts::default(),
                    samples: Arc::default(),
                    hooks: OnceCell::new(),
                    name_next: true,
                    board: super::board::Board::default(),
                    focused: true,
                })
            }
        };
        (draft.near, draft.name_next) = (near, true);
        draft.facts.again();
        draft.hooks = OnceCell::new();
        self.sample_memory(&draft.samples);
        self.launch.draft = Some(draft);
        self.dialog = Some(Dialog::Compose);
    }

    pub(super) fn first_entry(&self) -> Entry {
        let kind = match Type::of(&self.settings.default_kind) {
            Type::Claude if matches!(self.cli, CliState::Missing) => Type::PowerShell,
            kind => kind,
        };
        let mut e =
            Entry { kind, folder: self.likely_folder(None).display().to_string(), ..Entry::default() };
        if let Kind::Custom { program, args } = &self.settings.default_kind {
            e.program.clone_from(program);
            e.args = join_args(args.iter().map(String::as_str));
        }
        e
    }

    /// Nothing is kept of a dialog in which nothing was done.
    pub(super) fn leave(&mut self, draft: Box<Draft>) {
        self.launch.draft = (draft.list != draft.fresh).then_some(draft);
    }

    /// The file that [`App::start`] will write, with the same conditions.
    fn hooks_file(&self) -> Option<PathBuf> {
        let CliState::Found(cli) = &self.cli else { return None };
        self.hub.as_ref()?;
        crate::app::sessions::bridge_path()?;
        let version = cli.version.filter(|_| cli.integrated())?;
        Some(hooks::settings_path(&self.dir.join("runtime"), version))
    }

    /// Reads the memory of what runs now, on a thread.
    fn sample_memory(&self, to: &Arc<Mutex<Vec<Sample>>>) {
        let sessions = self.doc.workspaces.iter().flat_map(|w| &w.sessions);
        let running: Vec<(Type, Vec<u32>)> = sessions
            .filter_map(|s| {
                let pty = self.terminal(&s.id)?.pty();
                pty.is_running().then(|| (Type::of(&s.kind), pty.process_ids()))
            })
            .collect();
        let (to, ctx) = (to.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            // The commands of hooks come and go, so one that ended since does not spoil the sum.
            let read = |(kind, pids): (Type, Vec<u32>)| {
                let bytes: u64 = pids.iter().filter_map(|p| pid_usage(*p)).map(|u| u.private_bytes).sum();
                (bytes > 0).then_some(Sample { kind, bytes })
            };
            *to.lock() = running.into_iter().filter_map(read).collect();
            ctx.request_repaint();
        });
    }

    fn folder_of(&self, d: &Draft, dir: PathBuf) -> Option<Folder> {
        match d.facts.get(&self.ctx, Question::Folder(dir))? {
            Answer::Folder(f) => Some(f),
            Answer::Program(_) => None,
        }
    }

    fn program_of(&self, d: &Draft, name: &str) -> Option<Option<Resolved>> {
        match d.facts.get(&self.ctx, Question::Program(name.to_owned()))? {
            Answer::Program(p) => Some(p),
            Answer::Folder(_) => None,
        }
    }

    pub(super) fn look(&self, d: &Draft) -> Now {
        let sessions = self.doc.workspaces.iter().flat_map(|w| &w.sessions);
        let running: Vec<(String, PathBuf)> = sessions
            .filter(|s| s.kind.is_claude() && self.has_program(&s.id))
            .filter_map(|s| match self.folder_of(d, s.cwd.clone()?)? {
                Folder::Found { tree, .. } => Some((s.name.clone(), tree)),
                Folder::Missing => None,
            })
            .collect();
        let known = Known {
            folder: &|dir| self.folder_of(d, dir.to_owned()),
            program: &|name| {
                Some(match self.program_of(d, name)? {
                    None => Program::Missing,
                    Some(p) if p.is_batch => Program::Script,
                    Some(_) => Program::Direct,
                })
            },
            claude_missing: matches!(self.cli, CliState::Missing),
            running: &running,
        };
        let w = self.doc.current();
        let entries = &d.list.entries;
        let taken: Vec<Rect> = w.items().map(|i| i.rect()).chain(w.groups.iter().map(Group::shown)).collect();
        let wishes: Vec<_> = entries.iter().map(|e| e.at).collect();
        Now {
            of: d.list.clone(),
            problems: problems(entries, &known),
            names: names(entries, |n| w.sessions.iter().any(|s| s.name == n)),
            places: places(self.default_size(), &wishes, d.near, &taken, self.view.w / self.view.h.max(1.0)),
            taken,
        }
    }

    /// Computes it again if an entry was changed, added or removed meanwhile. Tells whether it was.
    pub(super) fn keep_up(&self, d: &Draft, now: &mut Now) -> bool {
        let late = d.list != now.of;
        if late {
            *now = self.look(d);
        }
        late
    }

    /// The nearest free place for an entry that was dropped there.
    pub(super) fn drop_entry(&self, d: &mut Draft, now: &Now, i: usize, middle: Point) {
        let others = now.places.iter().enumerate().filter(|(o, _)| *o != i).map(|(_, r)| *r);
        let taken: Vec<Rect> = now.taken.iter().copied().chain(others).collect();
        d.pin(&now.places);
        d.list.entries[i].at = Some(free_slot(self.default_size(), middle, &taken).center());
    }

    /// What Windows will be asked to run, by the rules of [`App::start`]. Nothing while the program is
    /// looked for, or when a value is refused.
    pub(super) fn command_line(&self, d: &Draft, e: &Entry) -> Option<String> {
        let s = e.session(String::new(), Rect::default());
        let startup = s.startup.clone();
        let (program, args): (Resolved, Vec<OsString>) = match &s.kind {
            Kind::Claude => {
                let CliState::Found(cli) = &self.cli else { return None };
                let launch = hooks::Launch {
                    settings: d.hooks.get_or_init(|| self.hooks_file()).as_deref(),
                    conversation: &Conversation::New(NEW.into()),
                    model: s.model.as_deref(),
                    effort: s.effort.as_deref(),
                    extra: &s.args,
                };
                (cli.launch.clone(), hooks::arguments(&launch).ok()?)
            }
            Kind::PowerShell => {
                let newest = self.program_of(d, "pwsh")?;
                let shell = if newest.is_some() { newest } else { self.program_of(d, "powershell")? };
                let first = startup.map(|c| ["-NoExit".into(), "-Command".into(), c.into()]);
                (shell?, std::iter::once("-NoLogo".into()).chain(first.into_iter().flatten()).collect())
            }
            Kind::Cmd => {
                let first = startup.map(|_| ["/K".into(), "%ORBIT_STARTUP%".into()]);
                (self.program_of(d, "cmd")??, first.into_iter().flatten().collect())
            }
            Kind::Custom { program, args } => {
                (self.program_of(d, program)??, args.iter().map(Into::into).collect())
            }
        };
        let words: Vec<String> = std::iter::once(program.program.into_os_string())
            .chain(program.prefix)
            .chain(args)
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        Some(join_args(words.iter().map(String::as_str)).replace(NEW, "<new>"))
    }

    /// Starts what can start. Tells whether nothing is left to do.
    pub(super) fn launch_entries(&mut self, d: &mut Draft, now: &Now) -> bool {
        let ready: Vec<usize> = (0..d.list.entries.len()).filter(|i| now.ready(*i)).collect();
        if ready.is_empty() {
            return false;
        }
        let new: Vec<Session> =
            ready.iter().map(|i| d.list.entries[*i].session(now.names[*i].clone(), now.places[*i])).collect();
        let ids: Vec<String> = new.iter().map(|s| s.id.clone()).collect();
        self.doc.current_mut().sessions.extend(new);
        self.touch();
        self.select_copies(ids.clone());
        self.fit_selection();
        self.start_several(ids);
        let keys: Vec<u64> = ready.iter().map(|i| d.list.entries[*i].key).collect();
        let left = d.list.launched(&keys);
        let count = d.list.entries.len();
        let needs = if count == 1 { "needs" } else { "need" };
        d.said = Some(Said::Told(format!("{} launched, {count} {needs} a fix", keys.len())));
        d.undo = None;
        !left
    }

    /// Folders chosen in a window of Windows: for one entry, or a new entry for each.
    pub(in crate::app) fn compose_folders(&mut self, key: Option<u64>, dirs: Vec<PathBuf>) {
        let Some(d) = &mut self.launch.draft else { return };
        let mut dirs = dirs.into_iter().map(|p| p.display().to_string());
        match key {
            Some(key) => {
                let entry = d.list.entries.iter_mut().find(|e| e.key == key);
                if let (Some(e), Some(dir)) = (entry, dirs.next()) {
                    e.folder = dir;
                }
            }
            None => dirs.for_each(|dir| d.list.add(dir)),
        }
    }

    pub(super) fn browse(&self, key: Option<u64>) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new();
            let dirs = match key {
                Some(_) => dialog.pick_folder().into_iter().collect(),
                None => dialog.pick_folders().unwrap_or_default(),
            };
            let _ = tx.send(crate::app::Msg::Folders(key, dirs));
            ctx.request_repaint();
        });
    }

    /// Shows the worktrees around the folder of the current entry, which gets the chosen one.
    pub(super) fn find_worktree(&mut self, d: &Draft) {
        let e = d.list.current();
        if let Some(dir) = e.dir() {
            self.open_worktrees("", &dir);
            self.launch.tree_for = Some(e.key);
        }
    }

    pub(in crate::app) fn worktree_chosen(&mut self, dir: PathBuf, kind: Kind) {
        match self.launch.tree_for {
            Some(key) => {
                self.compose_folders(Some(key), vec![dir]);
                self.worktrees_closed();
            }
            None => self.open_new_in(dir, kind, None),
        }
    }

    /// Goes back to the entries when the worktrees were shown for one of them.
    pub(in crate::app) fn worktrees_closed(&mut self) {
        if self.launch.tree_for.take().is_some() && self.launch.draft.is_some() {
            self.dialog = Some(Dialog::Compose);
        }
    }
}
