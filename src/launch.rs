//! Starts several sessions, a few at a time.
//!
//! Knows neither the window nor the processes: the caller starts the sessions it is given and tells what
//! became of them.

use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::model::{Kind, Session};
use crate::platform::shell::{join_args, resolve};

/// How many start together, and how long the next one waits for a slow one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub together: u32,
    pub patience_s: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self { together: 2, patience_s: 5 }
    }
}

impl Limits {
    pub const TOGETHER: RangeInclusive<u32> = 1..=8;
    pub const PATIENCE_S: RangeInclusive<u32> = 1..=60;

    // Clamped on use: the settings accept any number they can read.
    pub fn places(&self) -> usize {
        self.together.clamp(*Self::TOGETHER.start(), *Self::TOGETHER.end()) as usize
    }

    fn patience(&self) -> Duration {
        Duration::from_secs(self.patience_s.clamp(*Self::PATIENCE_S.start(), *Self::PATIENCE_S.end()).into())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Waiting,
    /// Its turn has come and its folder and program are looked for. It has no process yet.
    Checking,
    Starting,
    Started,
    Failed(String),
    Cancelled,
}

impl State {
    /// Without a process, so that it can still be stopped without ending anything.
    pub fn can_cancel(&self) -> bool {
        matches!(self, Self::Waiting | Self::Checking)
    }

    /// Has a place, until its time is over.
    pub fn busy(&self) -> bool {
        matches!(self, Self::Checking | Self::Starting)
    }

    pub fn can_retry(&self) -> bool {
        matches!(self, Self::Failed(_) | Self::Cancelled)
    }
}

/// One attempt to start a session. An answer to an earlier attempt must not decide a later one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn {
    pub id: String,
    number: u64,
}

struct Entry {
    id: String,
    turn: u64,
    state: State,
    /// When its check or its program began.
    since: Instant,
}

/// Sessions to start, in order. Those that are over stay for the user to read, until the next launch
/// or [`Queue::clear`].
#[derive(Default)]
pub struct Queue {
    entries: Vec<Entry>,
    turns: u64,
}

impl Queue {
    /// A session already in the list is not repeated: it waits again if it was over. When nothing is under
    /// way this is a new launch, and of the last one only the failures stay.
    pub fn add(&mut self, ids: impl IntoIterator<Item = String>) {
        if !self.under_way() {
            self.entries.retain(|e| matches!(e.state, State::Failed(_)));
        }
        for id in ids {
            match self.entry(&id) {
                Some(e) if e.state.busy() => {}
                Some(e) => e.state = State::Waiting,
                None => {
                    self.entries.push(Entry { id, turn: 0, state: State::Waiting, since: Instant::now() })
                }
            }
        }
    }

    /// The next session whose turn has come. The caller checks it, then calls [`Queue::checked`].
    pub fn next(&mut self, now: Instant, limits: &Limits, can: impl Fn(&str) -> bool) -> Option<Turn> {
        if self.ends(limits).filter(|end| *end > now).count() >= limits.places() {
            return None;
        }
        let e = self.entries.iter_mut().find(|e| e.state == State::Waiting && can(&e.id))?;
        self.turns += 1;
        (e.state, e.since, e.turn) = (State::Checking, now, self.turns);
        Some(Turn { id: e.id.clone(), number: e.turn })
    }

    /// Whether the result still counts. The caller starts the program after a good one.
    pub fn checked(&mut self, turn: &Turn, result: &Result<(), String>, now: Instant) -> bool {
        let current = |e: &&mut Entry| e.state == State::Checking && e.turn == turn.number;
        // Cancelled or removed in the meantime, perhaps even tried again.
        let Some(e) = self.entry(&turn.id).filter(current) else { return false };
        e.state = result.clone().map_or_else(State::Failed, |()| State::Starting);
        e.since = now;
        true
    }

    pub fn ready(&mut self, id: &str) {
        self.set(id, State::Started);
    }

    /// It runs and will never say that it is ready: it counts as started once its time is over.
    pub fn silent(&mut self, id: &str, now: Instant, limits: &Limits) {
        if self.entry(id).is_some_and(|e| e.since + limits.patience() <= now) {
            self.ready(id);
        }
    }

    pub fn failed(&mut self, id: &str, why: impl Into<String>) {
        self.set(id, State::Failed(why.into()));
    }

    /// The user has started this one without waiting for its turn.
    pub fn overtaken(&mut self, id: &str, now: Instant) {
        if let Some(e) = self.entry(id) {
            (e.state, e.since) = (State::Starting, now);
        }
    }

    pub fn cancel(&mut self, id: &str) {
        if let Some(e) = self.entry(id).filter(|e| e.state.can_cancel()) {
            e.state = State::Cancelled;
        }
    }

    pub fn cancel_all(&mut self) {
        self.entries.iter_mut().filter(|e| e.state.can_cancel()).for_each(|e| e.state = State::Cancelled);
    }

    pub fn retry(&mut self, id: &str) {
        if let Some(e) = self.entry(id).filter(|e| e.state.can_retry()) {
            e.state = State::Waiting;
        }
    }

    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.entries.retain(|e| keep(&e.id));
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn entries(&self) -> impl ExactSizeIterator<Item = (&str, &State)> {
        self.entries.iter().map(|e| (e.id.as_str(), &e.state))
    }

    /// Something still waits or starts.
    pub fn under_way(&self) -> bool {
        self.entries.iter().any(|e| e.state.can_cancel() || e.state.busy())
    }

    /// When a place becomes free by itself. Every other change comes with an event of its own.
    pub fn wake(&self, now: Instant, limits: &Limits) -> Option<Instant> {
        self.entries.iter().any(|e| e.state == State::Waiting).then_some(())?;
        self.ends(limits).filter(|end| *end > now).min()
    }

    /// When each session on its way gives up its place.
    fn ends(&self, limits: &Limits) -> impl Iterator<Item = Instant> {
        let patience = limits.patience();
        self.entries.iter().filter(|e| e.state.busy()).map(move |e| e.since + patience)
    }

    fn entry(&mut self, id: &str) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    fn set(&mut self, id: &str, state: State) {
        if let Some(e) = self.entry(id) {
            e.state = state;
        }
    }
}

/// What must exist before a session starts. Looking can block on a network folder, so not in a frame.
pub struct Check {
    folder: Option<PathBuf>,
    /// Any of these will do.
    programs: Vec<String>,
    name: String,
}

impl Check {
    pub fn of(s: &Session) -> Self {
        let name = match &s.kind {
            Kind::Claude => String::new(),
            Kind::PowerShell => "PowerShell".into(),
            Kind::Cmd => "cmd.exe".into(),
            Kind::Custom { program, .. } => program.clone(),
        };
        let programs = s.kind.programs().into_iter().map(Into::into).collect();
        Self { folder: s.cwd.clone(), programs, name }
    }

    pub fn run(&self) -> Result<(), String> {
        if let Some(d) = self.folder.as_ref().filter(|d| !d.is_dir()) {
            return Err(format!("The folder {} does not exist", d.display()));
        }
        if !self.programs.is_empty() && !self.programs.iter().any(|p| resolve(p).is_some()) {
            return Err(format!("{} was not found on this computer", self.name));
        }
        Ok(())
    }
}

/// What a session runs, in full, for the user to read before it starts. Nothing for a program that gets
/// nothing but what Orbit always gives it.
pub fn shown_command(s: &Session) -> Option<String> {
    let line = |words: Vec<&String>| join_args(words.into_iter().map(String::as_str));
    match &s.kind {
        Kind::Custom { program, args } => Some(line(std::iter::once(program).chain(args).collect())),
        Kind::Claude => {
            let named = [("--model", &s.model), ("--effort", &s.effort)];
            let mut words: Vec<String> = vec!["claude".into()];
            for (option, value) in named {
                if let Some(v) = value.as_ref().filter(|v| !v.trim().is_empty()) {
                    words.extend([option.to_owned(), v.clone()]);
                }
            }
            words.extend(s.args.iter().cloned());
            (words.len() > 1).then(|| line(words.iter().collect()))
        }
        Kind::PowerShell | Kind::Cmd => s.startup.clone().filter(|c| !c.trim().is_empty()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Rect;

    const LIMITS: Limits = Limits { together: 2, patience_s: 5 };

    #[test]
    fn a_command_is_shown_with_everything_that_the_session_adds() {
        let shown = |kind: Kind, change: fn(&mut Session)| {
            let mut s = Session::new("s", kind, None, Rect::new(0.0, 0.0, 9.0, 9.0));
            change(&mut s);
            shown_command(&s)
        };
        assert_eq!(shown(Kind::Claude, |_| {}), None);
        let claude = shown(Kind::Claude, |s| {
            (s.model, s.effort) = (Some("opus".into()), Some("high".into()));
            s.args = vec!["--add-dir".into(), r"C:\my docs".into()];
        });
        assert_eq!(claude.as_deref(), Some(r#"claude --model opus --effort high --add-dir "C:\my docs""#));
        let run = Kind::Custom { program: "npm".into(), args: vec!["run".into(), "a b".into()] };
        assert_eq!(shown(run, |_| {}).as_deref(), Some(r#"npm run "a b""#));
        let first = shown(Kind::PowerShell, |s| s.startup = Some("npm test".into()));
        assert_eq!(first.as_deref(), Some("npm test"));
        assert_eq!(shown(Kind::Cmd, |s| s.startup = Some(" ".into())), None);
    }

    fn queue(ids: &[&str]) -> Queue {
        let mut q = Queue::default();
        q.add(ids.iter().map(|i| (*i).to_owned()));
        q
    }

    /// Takes every session that may start now, as one frame does.
    fn take(q: &mut Queue, now: Instant) -> Vec<String> {
        std::iter::from_fn(|| q.next(now, &LIMITS, |_| true)).map(|t| t.id).collect()
    }

    /// The answer to the last check of this session.
    fn checked(q: &mut Queue, id: &str, result: Result<(), String>, now: Instant) -> bool {
        let number = q.entry(id).map_or(0, |e| e.turn);
        q.checked(&Turn { id: id.into(), number }, &result, now)
    }

    fn state<'a>(q: &'a Queue, id: &str) -> &'a State {
        q.entries().find(|e| e.0 == id).unwrap().1
    }

    #[test]
    fn two_start_at_a_time_in_order() {
        let (mut q, now) = (queue(&["a", "b", "c", "d"]), Instant::now());
        assert_eq!(take(&mut q, now), ["a", "b"]);
        assert_eq!(take(&mut q, now), [""; 0]);
        assert_eq!(*state(&q, "a"), State::Checking);
        assert_eq!(*state(&q, "c"), State::Waiting);
        checked(&mut q, "a", Ok(()), now);
        assert_eq!(*state(&q, "a"), State::Starting);
        assert_eq!(take(&mut q, now), [""; 0], "a program that starts keeps its place");
        q.ready("a");
        assert_eq!(*state(&q, "a"), State::Started);
        assert_eq!(take(&mut q, now), ["c"]);
    }

    #[test]
    fn a_failure_lets_the_next_one_start_and_keeps_its_reason() {
        let (mut q, now) = (queue(&["a", "b", "c"]), Instant::now());
        take(&mut q, now);
        checked(&mut q, "a", Err("The folder X does not exist".into()), now);
        assert_eq!(*state(&q, "a"), State::Failed("The folder X does not exist".into()));
        assert_eq!(take(&mut q, now), ["c"]);
        checked(&mut q, "b", Ok(()), now);
        q.failed("b", "b.exe could not start");
        assert_eq!(*state(&q, "b"), State::Failed("b.exe could not start".into()));
    }

    #[test]
    fn a_slow_program_gives_up_its_place_but_not_its_state() {
        let (mut q, now) = (queue(&["a", "b", "c", "d", "e"]), Instant::now());
        take(&mut q, now);
        checked(&mut q, "a", Ok(()), now);
        let later = now + Duration::from_secs(3);
        checked(&mut q, "b", Ok(()), later);
        assert_eq!(q.wake(later, &LIMITS), Some(now + Duration::from_secs(5)));
        assert_eq!(take(&mut q, now + Duration::from_millis(4_999)), [""; 0]);
        assert_eq!(take(&mut q, now + Duration::from_secs(5)), ["c"]);
        assert_eq!(*state(&q, "a"), State::Starting);
        assert_eq!(take(&mut q, later + Duration::from_secs(5)), ["d"], "counted from its own start");
        q.ready("a");
        assert_eq!(*state(&q, "a"), State::Started);
        assert_eq!(take(&mut q, later + Duration::from_secs(5)), [""; 0], "its place was given already");
        let end = now + Duration::from_secs(60);
        assert_eq!(q.next(end, &LIMITS, |_| false), None);
        assert_eq!(q.wake(end, &LIMITS), None, "a time that has passed would redraw without end");
    }

    #[test]
    fn nothing_wakes_the_window_when_nothing_waits() {
        let (mut q, now) = (queue(&["a", "b"]), Instant::now());
        assert_eq!(q.wake(now, &LIMITS), None, "nothing has started: the next frame does it");
        take(&mut q, now);
        assert_eq!(q.wake(now, &LIMITS), None);
    }

    #[test]
    fn a_session_that_cannot_start_yet_does_not_hold_the_others() {
        let (mut q, now) = (queue(&["claude", "shell"]), Instant::now());
        assert_eq!(q.next(now, &LIMITS, |id| id != "claude").map(|t| t.id).as_deref(), Some("shell"));
        assert_eq!(q.next(now, &LIMITS, |id| id != "claude"), None);
        assert_eq!(*state(&q, "claude"), State::Waiting);
        assert_eq!(take(&mut q, now), ["claude"]);
    }

    #[test]
    fn cancel_stops_what_has_no_process_yet_and_nothing_else() {
        let (mut q, now) = (queue(&["starting", "checking", "waiting"]), Instant::now());
        take(&mut q, now);
        checked(&mut q, "starting", Ok(()), now);
        q.cancel("starting");
        assert_eq!(*state(&q, "starting"), State::Starting);
        q.cancel("checking");
        assert_eq!(*state(&q, "checking"), State::Cancelled);
        assert!(!checked(&mut q, "checking", Ok(()), now), "a late check must not start it");
        assert_eq!(*state(&q, "checking"), State::Cancelled);

        let mut q = queue(&["starting", "checking", "waiting"]);
        take(&mut q, now);
        assert!(checked(&mut q, "starting", Ok(()), now));
        q.cancel_all();
        let states: Vec<_> = q.entries().map(|e| e.1.clone()).collect();
        assert_eq!(states, [State::Starting, State::Cancelled, State::Cancelled]);
        assert_eq!(take(&mut q, now), [""; 0]);
    }

    #[test]
    fn a_late_answer_does_not_decide_the_next_attempt() {
        let (mut q, now) = (queue(&["a"]), Instant::now());
        let old = q.next(now, &LIMITS, |_| true).unwrap();
        q.cancel("a");
        q.retry("a");
        let new = q.next(now, &LIMITS, |_| true).unwrap();
        assert!(!q.checked(&old, &Err("The folder X does not exist".into()), now));
        assert_eq!(*state(&q, "a"), State::Checking);
        assert!(q.checked(&new, &Ok(()), now));
    }

    #[test]
    fn a_session_that_reports_nothing_has_started_when_its_time_is_over() {
        let (mut q, now) = (queue(&["a", "b", "c"]), Instant::now());
        take(&mut q, now);
        for id in ["a", "b"] {
            checked(&mut q, id, Ok(()), now);
            q.silent(id, now + Duration::from_secs(4), &LIMITS);
        }
        assert_eq!(*state(&q, "a"), State::Starting);
        assert_eq!(take(&mut q, now + Duration::from_secs(4)), [""; 0], "it keeps its place");
        q.silent("a", now + Duration::from_secs(5), &LIMITS);
        assert_eq!(*state(&q, "a"), State::Started);
    }

    #[test]
    fn a_failed_or_cancelled_session_can_be_tried_again() {
        let (mut q, now) = (queue(&["a", "b", "c"]), Instant::now());
        take(&mut q, now);
        checked(&mut q, "a", Err("no".into()), now);
        q.cancel("c");
        checked(&mut q, "b", Ok(()), now);
        for id in ["a", "b", "c"] {
            q.retry(id);
        }
        let states: Vec<_> = q.entries().map(|e| e.1.clone()).collect();
        assert_eq!(states, [State::Waiting, State::Starting, State::Waiting]);
        assert_eq!(take(&mut q, now), ["a"], "one place is free");
    }

    #[test]
    fn adding_again_starts_what_is_over_and_does_not_repeat_the_rest() {
        let (mut q, now) = (queue(&["a", "b", "c"]), Instant::now());
        take(&mut q, now);
        checked(&mut q, "a", Ok(()), now);
        q.ready("a");
        checked(&mut q, "b", Ok(()), now);
        q.add(["c", "a", "b", "d", "d"].map(str::to_owned));
        let states: Vec<_> = q.entries().map(|(id, s)| (id, s.clone())).collect();
        let waiting = State::Waiting;
        assert_eq!(
            states,
            [("a", waiting.clone()), ("b", State::Starting), ("c", waiting.clone()), ("d", waiting)]
        );
    }

    #[test]
    fn a_new_launch_forgets_the_last_one_except_its_failures() {
        let (mut q, now) = (queue(&["fine", "bad", "stopped"]), Instant::now());
        take(&mut q, now);
        checked(&mut q, "fine", Ok(()), now);
        checked(&mut q, "bad", Err("no".into()), now);
        q.cancel("stopped");
        q.add(["new".to_owned()]);
        assert_eq!(q.entries().count(), 4, "one is still starting");
        q.cancel("new");
        q.ready("fine");
        q.add(["other".to_owned()]);
        assert_eq!(q.entries().map(|e| e.0).collect::<Vec<_>>(), ["bad", "other"]);
    }

    #[test]
    fn removed_sessions_leave_the_list() {
        let (mut q, now) = (queue(&["a", "b", "c"]), Instant::now());
        take(&mut q, now);
        q.retain(|id| id != "a");
        assert_eq!(q.entries().map(|e| e.0).collect::<Vec<_>>(), ["b", "c"]);
        assert_eq!(take(&mut q, now), ["c"]);
        assert!(!checked(&mut q, "a", Ok(()), now));
    }

    #[test]
    fn any_saved_limit_is_usable() {
        let none = Limits { together: 0, patience_s: 0 };
        let mut q = queue(&["a", "b"]);
        let now = Instant::now();
        assert!(q.next(now, &none, |_| true).is_some());
        assert!(q.next(now, &none, |_| true).is_none(), "one at least, and not all in the same frame");
        let huge = Limits { together: u32::MAX, patience_s: u32::MAX };
        let mut q = queue(&["x"; 0]);
        q.add((0..100).map(|i| i.to_string()));
        let taken = std::iter::from_fn(|| q.next(now, &huge, |_| true)).count();
        assert_eq!(taken, *Limits::TOGETHER.end() as usize);
        assert!(q.wake(now, &huge).is_some());
    }

    #[test]
    fn a_missing_folder_or_program_is_named_before_the_start() {
        let check = |kind, dir: Option<&str>| {
            let s = Session::new("s", kind, dir.map(PathBuf::from), Rect::new(0.0, 0.0, 1.0, 1.0));
            Check::of(&s).run()
        };
        let tool = |p: &str| Kind::Custom { program: p.into(), args: vec![] };
        assert_eq!(check(Kind::Cmd, None), Ok(()));
        assert_eq!(check(Kind::PowerShell, Some(r"C:\Windows")), Ok(()));
        assert_eq!(
            check(Kind::Cmd, Some(r"C:\no\such folder")),
            Err(r"The folder C:\no\such folder does not exist".into())
        );
        assert_eq!(check(tool("cmd.exe"), None), Ok(()));
        assert_eq!(
            check(tool("no-such-tool"), None),
            Err("no-such-tool was not found on this computer".into())
        );
    }
}
