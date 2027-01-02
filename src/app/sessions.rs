//! Session lifecycle: size, start, command line, status and end.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::chrome::notices::Notice;
use super::dialogs::Dialog;
use super::status::{self, Attention, Kind as StatusKind, Status};
use super::{App, CLOSE_GRACE, CliState, DEFAULT_GRID, HEADER, Live, Msg, PAD, Start};
use crate::claude::bridge::ENV_TOKEN;
use crate::claude::hooks::{self, Conversation};
use crate::claude::policy::Locations;
use crate::claude::state::AgentState;
use crate::geometry::{self as geo, Detail, free_slot};
use crate::model::{Kind, Session};
use crate::platform::shell::resolve;
use crate::pty;
use crate::terminal::{GridSize, Terminal, Waker};

const NO_FOLDER: &str = "This terminal has no folder to open";
/// Closed terminals that can be reopened.
const KEPT: usize = 20;

/// The program that a session had before: it was asked to exit, or will be as soon as it exists.
pub(super) struct Ending {
    session: String,
    run: u64,
    /// `None` while it is being created.
    pub(super) term: Option<Box<Terminal>>,
}

impl Ending {
    pub(super) fn stays(&self) -> bool {
        self.term.as_ref().is_none_or(|t| t.pty().is_running())
    }
}

impl App {
    /// Logical grid for a frame of this world size. Independent of camera and display scale.
    pub(super) fn grid_for(&self, r: &geo::Rect) -> GridSize {
        let cells = |space: f64, cell: f32, min: f64| {
            ((space + 0.01) / f64::from(cell)).floor().clamp(min, 1000.0) as u16
        };
        GridSize {
            cols: cells(r.w - 2.0 * PAD, self.cell.x, 10.0),
            rows: cells(r.h - HEADER - 2.0 * PAD, self.cell.y, 3.0),
        }
    }

    pub(super) fn default_size(&self) -> (f64, f64) {
        (
            DEFAULT_GRID.0 * f64::from(self.cell.x) + 2.0 * PAD,
            DEFAULT_GRID.1 * f64::from(self.cell.y) + 2.0 * PAD + HEADER,
        )
    }

    /// Adds a session to the current workspace, starts it and brings it into view.
    pub fn add_session(&mut self, mut s: Session, start: Start) -> String {
        let camera = self.doc.current().camera;
        let center = camera.visible(self.view.w, self.view.h).center();
        if !s.rect.is_valid() {
            s.rect = free_slot(self.default_size(), center, &self.doc.current().taken());
        }
        let id = s.id.clone();
        self.doc.current_mut().sessions.push(s);
        self.select_only(&id);
        self.give_keyboard(&id);
        self.start(&id, start);
        self.reveal(&id);
        self.touch();
        id
    }

    /// Starts a session that has no program. When its last one is still ending, waits for that: two
    /// processes must not have one conversation.
    pub fn start(&mut self, id: &str, how: Start) {
        if self.has_program(id) {
            return;
        }
        let Some((_, session)) = self.doc.locate(id) else { return };
        let session = session.clone();
        let grid = self.grid_for(&session.rect);
        self.runs += 1;
        let run = self.runs;
        self.live.insert(id.to_owned(), Live::new(run));
        if self.held_back(&session) {
            if let Some(l) = self.live.get_mut(id) {
                l.waits = Some(how);
            }
            return;
        }
        let command = match self.command(&session, &how) {
            Ok(c) => c,
            Err(e) => {
                if let Some(l) = self.live.get_mut(id) {
                    l.failure = Some(e);
                }
                return;
            }
        };
        let (tx, ctx, waker) = (self.tx.clone(), self.ctx.clone(), self.waker.clone());
        let (id, scrollback, hub) = (id.to_owned(), self.settings.scrollback, self.hub.clone());
        // Process creation can take long on a busy machine; the window must not wait for it.
        std::thread::spawn(move || {
            let exit = waker.clone();
            // With its token: a program that was replaced may end after the next one started.
            let told = hub.clone().zip(command.env.get(ENV_TOKEN).cloned().flatten());
            let terminal = id.clone();
            let result = Terminal::spawn(&command, grid, scrollback, waker, move |_| {
                if let Some((hub, token)) = told {
                    hub.exited(&terminal, &token);
                }
                exit.wake(Duration::ZERO);
            })
            .map(Box::new)
            .map_err(|e| start_error(&command, &e));
            if let (Ok(t), Some(h)) = (&result, &hub) {
                h.set_owner(&id, t.pty().owner_check());
                h.check_settings(&id, Locations::new(command.cwd.as_deref(), &command.env));
            }
            let _ = tx.send(Msg::Launched(id, run, result));
            ctx.request_repaint();
        });
    }

    fn command(&mut self, s: &Session, how: &Start) -> Result<pty::Command, String> {
        if let Some(d) = &s.cwd
            && !d.is_dir()
        {
            return Err(format!("The folder {} does not exist", d.display()));
        }
        // A session started from inside Claude Code must not look like its child.
        let mut env: BTreeMap<String, Option<String>> =
            hooks::inherited_session_vars().into_iter().map(|k| (k, None)).collect();
        env.extend(
            [("COLORTERM", "truecolor"), ("TERM_PROGRAM", "Orbit")]
                .map(|(k, v)| (k.to_owned(), Some(v.to_owned()))),
        );
        env.extend(s.env.iter().map(|(k, v)| (k.clone(), Some(v.clone()))));
        let not_found = |n: &str| format!("{n} was not found on this computer");
        let startup = s.startup.as_deref().map(str::trim).filter(|c| !c.is_empty());
        let (program, args) = match &s.kind {
            Kind::Claude => {
                let CliState::Found(cli) = &self.cli else {
                    return Err("Claude Code was not found. Set its location in Settings".into());
                };
                let conversation = match (how, &s.conversation) {
                    (Start::Pick, _) => Conversation::Pick,
                    (Start::Resume, Some(id)) => Conversation::Resume(id.clone()),
                    _ => Conversation::New(crate::platform::uuid_v4()),
                };
                let mut settings = None;
                if let (Some(history), Some(folder)) = (&self.events, &s.cwd) {
                    history.set_folder(&s.id, folder);
                }
                if let Some(hub) = &self.hub {
                    let expected = match &conversation {
                        Conversation::New(id) | Conversation::Resume(id) => Some(id.clone()),
                        Conversation::Pick => None,
                    };
                    let bridge = bridge_path();
                    if let (true, Some(v), Some(bridge)) = (cli.integrated(), cli.version, &bridge) {
                        settings = hooks::write_settings(&self.dir.join("runtime"), bridge, v).ok();
                    }
                    env.extend(
                        hub.register(&s.id, &s.name, expected, settings.is_some())
                            .into_iter()
                            .map(|(k, v)| (k, Some(v))),
                    );
                }
                let args = hooks::arguments(&hooks::Launch {
                    settings: settings.as_deref(),
                    conversation: &conversation,
                    model: s.model.as_deref(),
                    effort: s.effort.as_deref(),
                    extra: &s.args,
                })?;
                (cli.launch.clone(), args)
            }
            Kind::PowerShell => {
                let shell = resolve("pwsh")
                    .or_else(|| resolve("powershell"))
                    .ok_or_else(|| not_found("PowerShell"))?;
                let mut args: Vec<OsString> = vec!["-NoLogo".into()];
                if let Some(c) = startup {
                    args.extend(["-NoExit".into(), "-Command".into(), c.into()]);
                }
                (shell, args)
            }
            Kind::Cmd => {
                let mut args: Vec<OsString> = Vec::new();
                if let Some(c) = startup {
                    // Passed through the environment, so no quoting rules can alter it.
                    env.insert("ORBIT_STARTUP".into(), Some(c.into()));
                    args.extend(["/K".into(), "%ORBIT_STARTUP%".into()]);
                }
                (resolve("cmd").ok_or_else(|| not_found("cmd.exe"))?, args)
            }
            Kind::Custom { program, args } => {
                (resolve(program).ok_or_else(|| not_found(program))?, args.iter().map(Into::into).collect())
            }
        };
        let mut full = program.prefix;
        full.extend(args);
        Ok(pty::Command { program: program.program, args: full, cwd: s.cwd.clone(), env })
    }

    /// Removes a session. A running program gets a close request first and is only ended after a
    /// grace period.
    pub(super) fn remove_session(&mut self, id: &str) {
        self.end_program(id);
        if let Some(h) = &self.hub {
            h.remove(id);
        }
        for w in &mut self.doc.workspaces {
            w.sessions.retain(|s| s.id != id);
        }
        self.selection.retain(|s| s != id);
        if self.active.as_deref() == Some(id) {
            self.active = None;
        }
        self.touch();
    }

    /// Takes the program away from a session and asks it to exit.
    fn end_program(&mut self, id: &str) {
        let Some(live) = self.live.remove(id) else { return };
        if live.term.is_some() || (live.coming() && live.waits.is_none()) {
            self.end(Ending { session: id.to_owned(), run: live.run, term: live.term });
        }
    }

    fn end(&mut self, e: Ending) {
        if let Some(t) = &e.term {
            t.pty().close(CLOSE_GRACE);
        }
        self.closing.push(e);
    }

    /// A program was created, or not, for a session that was closed meanwhile.
    pub(super) fn came_late(&mut self, session: String, run: u64, term: Option<Box<Terminal>>) {
        self.closing.retain(|e| e.run != run);
        if term.is_some() {
            self.end(Ending { session, run, term });
        }
    }

    /// Waits for programs that are being created for closed sessions: they would outlive Orbit.
    pub(super) fn receive_late(&mut self, limit: Duration) {
        let end = Instant::now() + limit;
        self.receive();
        while self.closing.iter().any(|e| e.term.is_none()) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
            self.receive();
        }
    }

    fn last_program_stays(&self, id: &str) -> bool {
        self.closing.iter().any(|e| e.session == id && e.stays())
    }

    /// Whether it cannot start yet.
    fn held_back(&self, s: &Session) -> bool {
        let searching = s.kind.is_claude() && matches!(self.cli, CliState::Searching);
        searching || self.last_program_stays(&s.id)
    }

    /// Ends the program as closing does, then starts the session again. A Claude session goes on with its
    /// conversation if it has one.
    pub(super) fn restart(&mut self, id: &str) {
        if !self.live.get(id).is_some_and(Live::coming) {
            self.end_program(id);
            self.start(id, Start::Resume);
        }
    }

    /// Starts the sessions that nothing holds back any more. The end of a program and that of the search for
    /// Claude both draw a frame.
    pub(super) fn step_waiting(&mut self) {
        let free = |(id, l): (&String, &Live)| {
            let (_, s) = l.waits.as_ref().and_then(|_| self.doc.locate(id))?;
            (!self.held_back(s)).then(|| id.clone())
        };
        let free: Vec<_> = self.live.iter().filter_map(free).collect();
        for id in free {
            if let Some(how) = self.live.remove(&id).and_then(|l| l.waits) {
                self.start(&id, how);
            }
        }
    }

    /// Terminals of this workspace whose program has ended. Those that were not started since Orbit
    /// opened are not among them.
    pub(super) fn ended(&self) -> Vec<String> {
        let ended = |s: &&Session| self.terminal(&s.id).is_some_and(|t| !t.pty().is_running());
        self.doc.current().sessions.iter().filter(ended).map(|s| s.id.clone()).collect()
    }

    /// Deletes sessions and objects, and offers to reopen the sessions.
    pub(super) fn close_items(&mut self, ids: &[String]) {
        // The list of resources closes sessions of any workspace.
        let find = |id| {
            let (ws, s) = self.doc.locate(id)?;
            Some((self.doc.workspaces[ws].id.clone(), s.clone()))
        };
        let closed: Vec<_> = ids.iter().filter_map(|id| find(id)).collect();
        self.delete(ids);
        let words = match closed.as_slice() {
            [] => return,
            [(_, s)] => format!("Closed {}. Reopening starts a new process", s.name),
            all if all.len() > KEPT => {
                format!("Closed {} terminals. Reopening starts new processes for the last {KEPT}", all.len())
            }
            all => format!("Closed {} terminals. Reopening starts new processes", all.len()),
        };
        let ids: Vec<_> = closed.iter().map(|(_, s)| s.id.clone()).collect();
        self.closed.extend(closed);
        let old = self.closed.len().saturating_sub(KEPT);
        self.closed.drain(..old);
        let notice = Notice::info(words);
        self.notify(notice.offer("Reopen", move |app| app.reopen(&ids)));
    }

    pub(super) fn last_closed(&self) -> Option<String> {
        self.closed.last().map(|(_, s)| s.id.clone())
    }

    /// Brings terminals that were closed together back where they were, with new processes. The launch queue
    /// starts them: another terminal may have a conversation by now, and several at once are a load.
    pub(super) fn reopen(&mut self, ids: &[String]) {
        let (back, rest) =
            std::mem::take(&mut self.closed).into_iter().partition(|(_, s)| ids.contains(&s.id));
        self.closed = rest;
        let back: Vec<(String, Session)> = back;
        let words = match back.as_slice() {
            [] => return,
            [(_, s)] if s.kind.is_claude() && s.conversation.is_some() => {
                format!("{} comes back with a new process that resumes its conversation", s.name)
            }
            [(_, s)] => format!("{} comes back with a new process", s.name),
            all => format!("{} terminals come back with new processes", all.len()),
        };
        self.info(words);
        if let Some(i) = self.doc.workspaces.iter().position(|w| w.id == back[0].0) {
            self.switch_workspace(i);
        }
        let ids: Vec<_> = back.iter().map(|(_, s)| s.id.clone()).collect();
        let area = geo::bounds(back.iter().map(|(_, s)| s.rect));
        let w = self.doc.current_mut();
        for (_, mut s) in back {
            s.group.take_if(|g| w.group(g).is_none());
            let group = s.group.clone();
            w.sessions.push(s);
            if let Some(g) = group {
                w.fit_group(&g);
            }
        }
        self.select_copies(ids.clone());
        if let [id] = ids.as_slice() {
            self.give_keyboard(id);
        }
        self.start_several(ids);
        // Once: the history would keep the view of each of them.
        if let Some(area) = area {
            self.reveal_area(area);
        }
        self.touch();
    }

    pub(super) fn running_count(&self) -> usize {
        self.live.values().filter(|l| l.running()).count()
    }

    pub fn status(&self, s: &Session) -> Status {
        let Some(live) = self.live.get(&s.id) else {
            return Status::plain(StatusKind::Stopped, "");
        };
        if let Some(f) = &live.failure {
            return Status::plain(StatusKind::Failed, f.clone());
        }
        let Some(term) = &live.term else {
            let why = if self.last_program_stays(&s.id) { "Waiting for the last process to end" } else { "" };
            return Status::plain(StatusKind::Launching, why);
        };
        if let Some(code) = term.pty().exit_code() {
            return Status::exited(code as i32);
        }
        match self.hub.as_ref().and_then(|h| h.view(&s.id)) {
            Some(v) => Status::from_agent(&v),
            None if s.kind.is_claude() => {
                Status::plain(StatusKind::Unknown, "State detection is unavailable")
            }
            None => Status::plain(StatusKind::Shell, ""),
        }
    }

    pub fn queue(&self) -> Vec<Attention> {
        let mut q: Vec<_> = self
            .doc
            .workspaces
            .iter()
            .enumerate()
            .flat_map(|(workspace, w)| w.sessions.iter().map(move |s| (workspace, s)))
            .filter(|(_, s)| self.live.contains_key(&s.id))
            .filter_map(|(workspace, s)| {
                let status = self.status(s);
                status.needs_attention().then(|| Attention {
                    id: s.id.clone(),
                    workspace,
                    name: s.name.clone(),
                    project: s.project(),
                    status,
                })
            })
            .collect();
        status::sort_queue(&mut q);
        q
    }

    pub(super) fn open_folder(&mut self, id: &str) {
        let dir = self.doc.current().session(id).and_then(|s| s.cwd.clone());
        if !dir.is_some_and(|d| crate::platform::shell::open_directory(&d)) {
            self.error(NO_FOLDER);
        }
    }

    pub(super) fn open_in_vscode(&mut self, dir: &Path) {
        if !crate::platform::shell::open_in_vscode(dir) {
            self.error(if dir.is_dir() { "VS Code was not found" } else { NO_FOLDER });
        }
    }

    /// Deletes sessions and objects, after a question when a program would end.
    pub(super) fn request_close(&mut self, ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        if ids.iter().any(|i| self.live.get(i).is_some_and(Live::running)) {
            self.dialog = Some(Dialog::Close(ids));
        } else {
            self.close_items(&ids);
        }
    }

    /// Grids follow frame sizes after undo, arrangement or a font change.
    pub(super) fn sync_grids(&mut self) {
        for w in &self.doc.workspaces {
            for s in &w.sessions {
                if let Some(t) = self.live.get(&s.id).and_then(|l| l.term.as_ref()) {
                    t.resize(self.grid_for(&s.rect));
                }
            }
        }
    }

    /// Per-session bookkeeping that does not depend on what is visible.
    pub(super) fn track_sessions(&mut self, focused: bool) {
        let Some(hub) = self.hub.clone() else { return };
        hub.window_focused.store(focused, Ordering::Relaxed);
        let mut changed = false;
        let mut snooze = None;
        for w in &mut self.doc.workspaces {
            for s in w.sessions.iter_mut().filter(|s| s.kind.is_claude()) {
                let Some(live) = self.live.get_mut(&s.id).filter(|l| l.term.is_some()) else { continue };
                let Some(v) = hub.view(&s.id) else { continue };
                snooze = snooze.into_iter().chain(v.snoozed).min();
                // Only a conversation with at least one turn can be resumed.
                let started = !matches!(
                    v.snapshot.state,
                    AgentState::Starting | AgentState::Ready | AgentState::Unknown | AgentState::Disconnected
                );
                if started && v.snapshot.session.is_some() && s.conversation != v.snapshot.session {
                    s.conversation.clone_from(&v.snapshot.session);
                    changed = true;
                }
                if v.snapshot.epoch != live.epoch {
                    live.epoch = v.snapshot.epoch;
                    live.pulse = Some(Instant::now());
                }
            }
        }
        // A dialog, such as the list of all sessions, covers the terminal and may stay open for long.
        if focused
            && self.dialog.is_none()
            && let Some(id) = &self.active
            && self.live.get(id).is_some_and(|l| l.detail == Some(Detail::Interactive))
        {
            hub.seen(id);
        }
        // Asked again in each frame: a frame that was asked for once is forgotten when another comes first.
        if let Some(left) = snooze {
            self.ctx.request_repaint_after(left);
        }
        if changed {
            self.touch();
        }
    }
}

/// The hook bridge ships next to the application.
pub(super) fn bridge_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [dir.join("orbit-hook.exe"), dir.parent()?.join("orbit-hook.exe")].into_iter().find(|p| p.is_file())
}

fn start_error(c: &pty::Command, e: &std::io::Error) -> String {
    let name = c.program.file_name().unwrap_or_default().to_string_lossy();
    match e.raw_os_error() {
        Some(2 | 3) => format!("{name} was not found"),
        Some(5) => format!("Windows denied access to {name}"),
        _ => format!("{name} could not start: {e}"),
    }
}
