//! The entries being prepared, and what Orbit does with them.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;

use super::board::Board;
use super::entry::{Entry, Folder, Known, List, Problem, Program, Type, filled, names, problems};
use super::facts::{Facts, Sample, estimate, look};
use super::place::places;
use crate::app::dialogs::Dialog;
use crate::app::{App, CliState};
use crate::claude::hooks::{self, Conversation};
use crate::geometry::{Point, Rect, free_slot};
use crate::model::{Kind, Session, Workspace};
use crate::platform::process::pid_usage;
use crate::platform::shell::{Resolved, join_args, resolve, split_args};

/// Stands for the identifier that Orbit gives to the conversation at its start.
const NEW: &str = "00000000-0000-4000-8000-000000000000";

/// What the line beside the title says.
pub(super) enum Said {
    Told(String),
    /// It can be taken back, as long as nothing else has changed.
    Done {
        words: String,
        before: List,
        after: List,
    },
    /// These entries were left here earlier.
    Kept,
}

/// What a thread sees of this computer when the dialog opens.
#[derive(Default)]
struct Seen {
    samples: Vec<Sample>,
    /// Whether the program that reports the states of Claude Code is there.
    bridge: Option<bool>,
}

/// Lives until its entries are launched. Never saved.
pub(in crate::app) struct Draft {
    pub(super) list: List,
    /// As it was proposed, before the user did anything.
    fresh: List,
    pub(super) said: Option<Said>,
    /// Middle of the view, for entries without a place of their own.
    near: Point,
    folders: Facts<PathBuf, Folder>,
    programs: Facts<String, Option<Resolved>>,
    seen: Arc<Mutex<Seen>>,
    /// The name of the current entry takes the keyboard in the next frame.
    pub(super) name_next: bool,
    pub(super) board: Board,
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
    fn new(fresh: List, first: Option<Entry>) -> Self {
        Self {
            // What comes from the other dialog was typed, so it is kept like any draft.
            list: first.map_or_else(|| fresh.clone(), List::new),
            fresh,
            said: None,
            near: Point::default(),
            folders: Facts::new(|dir| look(dir)),
            programs: Facts::new(|name| resolve(name)),
            seen: Arc::default(),
            name_next: true,
            board: Board::default(),
            focused: true,
        }
    }

    /// Changes the list, and offers to take it back.
    pub(super) fn change(&mut self, f: impl FnOnce(&mut List) -> String) {
        let before = self.list.clone();
        let words = f(&mut self.list);
        self.said = Some(Said::Done { words, before, after: self.list.clone() });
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
        if matches!(&self.said, Some(Said::Done { after, .. }) if after.entries != self.list.entries) {
            self.said = None;
        }
    }

    pub(super) fn take_back(&mut self, before: List) {
        let key = self.list.current().key;
        let removed = before.entries.len() > self.list.entries.len();
        self.list = before;
        // The entry that is shown stays, unless another one comes back.
        if let Some(at) = self.list.entries.iter().position(|e| e.key == key).filter(|_| !removed) {
            self.list.at = at;
        }
    }

    pub(super) fn estimate(&self) -> Option<String> {
        estimate(&self.list.entries, &self.seen.lock().samples)
    }

    /// Looks again for folders and programs: the user may have changed them in another window.
    pub(super) fn look_again(&self) {
        self.folders.again();
        self.programs.again();
    }

    pub(super) fn sweep(&self) {
        self.folders.sweep();
        self.programs.sweep();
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
            (None, first) => Box::new(Draft::new(List::new(self.first_entry()), first)),
        };
        (draft.near, draft.name_next) = (near, true);
        draft.look_again();
        self.look_around(&draft.seen);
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
    fn hooks_file(&self, bridge: bool) -> Option<PathBuf> {
        let CliState::Found(cli) = &self.cli else { return None };
        let version = cli.version.filter(|_| bridge && self.hub.is_some() && cli.integrated())?;
        Some(hooks::settings_path(&self.dir.join("runtime"), version))
    }

    /// Reads the memory of what runs now, and looks for the bridge, on a thread.
    fn look_around(&self, to: &Arc<Mutex<Seen>>) {
        let sessions = self.doc.workspaces.iter().flat_map(|w| &w.sessions);
        // Another program says nothing about the next one.
        let sessions = sessions.filter(|s| Type::of(&s.kind) != Type::Other);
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
            let samples = running.into_iter().filter_map(read).collect();
            let bridge = Some(crate::app::sessions::bridge_path().is_some());
            *to.lock() = Seen { samples, bridge };
            ctx.request_repaint();
        });
    }

    pub(super) fn look(&self, d: &Draft) -> Now {
        let sessions = self.doc.workspaces.iter().flat_map(|w| &w.sessions);
        let running: Vec<(String, PathBuf)> = sessions
            .filter(|s| s.kind.is_claude() && self.has_program(&s.id))
            .filter_map(|s| match d.folders.get(&self.ctx, s.cwd.clone()?)? {
                Folder::Found { tree, .. } => Some((s.name.clone(), tree)),
                Folder::Missing => None,
            })
            .collect();
        let program = |name: &str| d.programs.get(&self.ctx, name.to_owned());
        let known = Known {
            folder: &|dir| d.folders.get(&self.ctx, dir.to_owned()),
            program: &|name| {
                Some(match program(name)? {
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
        let taken = w.taken();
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
        let program = |name: &str| d.programs.get(&self.ctx, name.to_owned());
        let startup = filled(&e.startup);
        let (program, args): (Resolved, Vec<OsString>) = match &e.kind() {
            Kind::Claude => {
                let CliState::Found(cli) = &self.cli else { return None };
                let (model, effort) = (filled(&e.model), filled(&e.effort));
                let settings = self.hooks_file(d.seen.lock().bridge?);
                let launch = hooks::Launch {
                    settings: settings.as_deref(),
                    conversation: &Conversation::New(NEW.into()),
                    model: model.as_deref(),
                    effort: effort.as_deref(),
                    extra: &split_args(&e.args),
                };
                (cli.launch.clone(), hooks::arguments(&launch).ok()?)
            }
            Kind::PowerShell => {
                let newest = program("pwsh")?;
                let shell = if newest.is_some() { newest } else { program("powershell")? };
                let first = startup.map(|c| ["-NoExit".into(), "-Command".into(), c.into()]);
                (shell?, std::iter::once("-NoLogo".into()).chain(first.into_iter().flatten()).collect())
            }
            Kind::Cmd => {
                let first = startup.map(|_| ["/K".into(), "%ORBIT_STARTUP%".into()]);
                (program("cmd")??, first.into_iter().flatten().collect())
            }
            Kind::Custom { program: name, args } => (program(name)??, args.iter().map(Into::into).collect()),
        };
        let words: Vec<String> = std::iter::once(program.program.into_os_string())
            .chain(program.prefix)
            .chain(args)
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        Some(join_args(words.iter().map(String::as_str)).replace(NEW, "<new>"))
    }

    /// All entries as they would lie on the canvas, for a template.
    pub(super) fn entries_workspace(&self, d: &Draft, now: &Now) -> Workspace {
        let mut w = Workspace::new(self.doc.current().name.clone());
        let entries = d.list.entries.iter().zip(&now.names).zip(&now.places);
        w.sessions = entries.map(|((e, name), place)| e.session(name.clone(), *place)).collect();
        w
    }

    /// Beside the title, once the entries are shown again.
    pub(super) fn draft_says(&mut self, words: Option<&str>) {
        if let (Some(d), Some(words)) = (&mut self.launch.draft, words) {
            d.said = Some(Said::Told(words.into()));
        }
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
            if let Some(Dialog::Worktrees(t)) = &mut self.dialog {
                t.entry = Some(e.key);
            }
        }
    }

    /// For the entry that the worktrees were shown for, or for a new terminal.
    pub(in crate::app) fn worktree_chosen(&mut self, entry: Option<u64>, dir: PathBuf, kind: Kind) {
        if entry.is_none() {
            return self.open_new_in(dir, kind, None);
        }
        self.compose_folders(entry, vec![dir]);
        self.worktrees_closed(entry);
    }

    /// Goes back to the entries when the worktrees were shown for one of them.
    pub(in crate::app) fn worktrees_closed(&mut self, entry: Option<u64>) {
        if entry.is_some() && self.launch.draft.is_some() {
            self.dialog = Some(Dialog::Compose);
        }
    }
}
