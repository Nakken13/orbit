//! Starting several sessions: what the window does for [`crate::launch`].

mod board;
mod dialog;
mod draft;
mod entry;
mod facts;
mod form;
mod panel;
mod place;
mod texts;

use std::time::{Duration, Instant};

pub(super) use entry::{Entry, Type};
pub(super) use texts::section as texts;

use super::status::Kind;
use super::{App, CliState, Live, Msg, Start};
use crate::launch::{Check, Limits, Queue, State, Turn};
use crate::model::Session;

#[derive(Default)]
pub(super) struct Launch {
    queue: Queue,
    /// Stopped sessions of a template that was just opened.
    offer: Vec<String>,
    /// The list under the line.
    pub(super) open: bool,
    /// The line was drawn in the last frame.
    pub(super) shown: bool,
    /// Since when nothing is under way and nobody looks.
    over: Option<Instant>,
    /// Entries that are being prepared.
    draft: Option<Box<draft::Draft>>,
    /// The entry that waits for a folder from the worktrees.
    pub(super) tree_for: Option<u64>,
}

impl Launch {
    /// The line shows the offer. A launch under way comes first: it can be cancelled there.
    fn offers(&self) -> bool {
        !self.offer.is_empty() && !self.queue.under_way()
    }
}

impl App {
    /// Starts those of these sessions that have no program, a few at a time.
    pub fn start_several(&mut self, ids: Vec<String>) {
        let idle: Vec<_> = ids.into_iter().filter(|i| !self.has_program(i)).collect();
        self.launch.queue.add(idle);
        self.ctx.request_repaint();
    }

    #[doc(hidden)]
    pub fn launches(&self) -> Vec<(String, State)> {
        self.launch.queue.entries().map(|(id, s)| (id.to_owned(), s.clone())).collect()
    }

    /// Follows what became of the sessions of the queue and gives the free places to the next ones.
    pub(super) fn step_launch(&mut self) {
        if self.launch.queue.entries().len() == 0 {
            return;
        }
        let now = Instant::now();
        self.launch.queue.retain(|id| self.doc.locate(id).is_some());
        let limits = self.settings.blocks.launch;
        for (id, state) in self.launches().into_iter().filter(|l| l.1 != State::Started) {
            self.follow(&id, &state, now, &limits);
        }
        let searching = matches!(self.cli, CliState::Searching);
        while let Some(turn) = self.launch.queue.next(now, &limits, |id| {
            !searching || self.doc.locate(id).is_some_and(|(_, s)| !s.kind.is_claude())
        }) {
            self.check(turn);
        }
        let place = self.launch.queue.wake(now, &limits).map(|at| at - now);
        // The clock, and no event, tells that a session has been silent for too long.
        let starting = self.launch.queue.entries().any(|e| *e.1 == State::Starting);
        let silence = starting.then_some(Duration::from_secs(1));
        if let Some(next) = place.into_iter().chain(silence).min() {
            self.ctx.request_repaint_after(next);
        }
    }

    fn follow(&mut self, id: &str, state: &State, now: Instant, limits: &Limits) {
        let Some((_, s)) = self.doc.locate(id) else { return };
        let status = self.status(s);
        // A shell reports nothing: it is ready once it exists, and may end when it has done its work.
        let code = self.terminal(id).and_then(|t| t.pty().exit_code());
        let broken = s.kind.is_claude() && code.is_some_and(|c| c != 0);
        let queue = &mut self.launch.queue;
        match (state, status.kind) {
            (State::Starting, Kind::Launching | Kind::Starting) => {}
            (State::Starting, Kind::Failed) => queue.failed(id, status.reason),
            (State::Starting, _) if broken => queue.failed(id, status.describe()),
            // Without hooks the state is unknown from the first moment, which says nothing of the load.
            (State::Starting, Kind::Unknown) => queue.silent(id, now, limits),
            (State::Starting, _) => queue.ready(id),
            (_, Kind::Stopped | Kind::Failed | Kind::Exited) => {}
            _ => queue.overtaken(id, now),
        }
    }

    /// Looks for the folder and the program on a thread: a network folder can take seconds to answer.
    fn check(&mut self, turn: Turn) {
        let Some((_, s)) = self.doc.locate(&turn.id) else { return };
        if let Some(name) = self.conversation_open_in(s) {
            self.launch_checked(&turn, Err(format!("This conversation is already open in {name}")));
            return;
        }
        let check = Check::of(s);
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Checked(turn, check.run()));
            ctx.request_repaint();
        });
    }

    pub(super) fn launch_checked(&mut self, turn: &Turn, result: Result<(), String>) {
        let id = &turn.id;
        // Started by the user during the check.
        if self.has_program(id) {
            return;
        }
        if !self.launch.queue.checked(turn, &result, Instant::now()) {
            return;
        }
        match result {
            Ok(()) => self.start(id, Start::Resume),
            Err(why) => {
                self.runs += 1;
                self.live.insert(id.clone(), Live::failed(self.runs, why));
            }
        }
    }

    /// Name of another session that has this conversation, or is about to open it.
    fn conversation_open_in(&self, s: &Session) -> Option<String> {
        let conversation = s.conversation.as_ref()?;
        let coming = |id: &str| {
            let state = self.launch.queue.entries().find(|e| e.0 == id).map(|e| e.1);
            state.is_some_and(State::busy)
        };
        let mut all = self.doc.workspaces.iter().flat_map(|w| &w.sessions);
        all.find(|o| {
            o.id != s.id
                && o.conversation.as_ref() == Some(conversation)
                && (self.has_program(&o.id) || coming(&o.id))
        })
        .map(|o| o.name.clone())
    }

    /// Running, or being created.
    pub(super) fn has_program(&self, id: &str) -> bool {
        self.live.get(id).is_some_and(|l| l.running() || l.coming())
    }

    /// Starts nothing more and waits for the programs that are being created: they would outlive Orbit.
    pub(super) fn end_launch(&mut self) {
        self.launch.queue.clear();
        for (id, _) in std::mem::take(&mut self.waiting_for_cli) {
            self.live.remove(&id);
        }
        let end = Instant::now() + Duration::from_secs(3);
        self.receive();
        while self.live.values().any(Live::coming) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
            self.receive();
        }
    }
}
