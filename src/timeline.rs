//! History of the sessions: what happened and when, never what was written or answered.
//!
//! One file of JSON lines per month, in UTC, under `timeline/`. One thread does all the work on disk.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::ops::{ControlFlow, Range};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use memchr::{memchr, memrchr};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::claude::feed::{Batch, Cursor, EventKind, Report};
use crate::claude::server::Hub;
use crate::claude::state::Confidence;
use crate::persist::{leftover_of, patiently, write_atomic};
use crate::platform::filetime_now;
use crate::terminal::Waker;

const DAY: u64 = 86_400_000;
/// Read at once when going back in a file.
const READ: u64 = 256 << 10;
/// Events wait this long for others. The feed keeps ten times what a busy window sends in that time.
const BATCH: Duration = Duration::from_secs(2);

/// Settings block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// Off: nothing more is written. What was kept stays until it is cleared or too old.
    pub enabled: bool,
    pub days: u32,
    pub megabytes: u32,
}

impl Default for Preferences {
    fn default() -> Self {
        Self { enabled: true, days: 30, megabytes: 20 }
    }
}

impl Preferences {
    fn bytes(&self) -> u64 {
        u64::from(self.megabytes.max(1)) << 20
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Type {
    SessionStarted,
    PromptSubmitted,
    ToolStarted,
    PermissionRequested,
    PermissionResolved,
    QuestionAsked,
    QuestionResolved,
    ResponseFinished,
    Interrupted,
    Failed,
    LimitReached,
    SignalLost,
    Exited,
}

/// One line of a file. What a query filters comes first: see [`Filter`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// Milliseconds since 1970, UTC.
    pub at: u64,
    #[serde(rename = "type")]
    pub kind: Type,
    /// Identifier of the terminal, not of the conversation.
    pub session: String,
    /// Name of the folder it was started in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// Deduced by Orbit, not reported by Claude Code.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inferred: bool,
}

impl Record {
    /// `None` when the terminal has no usable identifier.
    fn new(report: &Report, project: Option<&str>) -> Option<Self> {
        use EventKind as E;
        let e = &report.event;
        let (kind, tool) = match &e.kind {
            E::SessionStarted => (Type::SessionStarted, None),
            E::PromptSubmitted => (Type::PromptSubmitted, None),
            E::ToolStarted(tool) => (Type::ToolStarted, Some(tool)),
            E::PermissionRequested(tool) => (Type::PermissionRequested, tool.as_ref()),
            E::PermissionResolved(tool) => (Type::PermissionResolved, tool.as_ref()),
            E::QuestionAsked => (Type::QuestionAsked, None),
            E::QuestionResolved => (Type::QuestionResolved, None),
            E::ResponseFinished => (Type::ResponseFinished, None),
            E::Interrupted => (Type::Interrupted, None),
            E::Failed(_) => (Type::Failed, None),
            E::LimitReached => (Type::LimitReached, None),
            E::SignalLost => (Type::SignalLost, None),
            E::Exited => (Type::Exited, None),
        };
        Some(Self {
            at: unix_ms(e.at),
            session: identifier(&report.terminal)?,
            project: project.map(str::to_owned),
            kind,
            tool: tool.and_then(|t| identifier(t)),
            inferred: e.confidence == Confidence::Inferred,
        })
    }
}

/// A name made by a program, never a sentence or a path.
fn identifier(text: &str) -> Option<String> {
    let valid = |c: char| c.is_ascii_alphanumeric() || "-_.:".contains(c);
    (!text.is_empty() && text.len() <= 96 && text.chars().all(valid)).then(|| text.to_owned())
}

/// What a line needs to be kept or removed, also when a newer Orbit wrote it.
#[derive(Deserialize)]
struct Head<'a> {
    at: u64,
    #[serde(borrow)]
    session: Cow<'a, str>,
}

/// From the 100 ns steps since 1601 that Windows counts.
fn unix_ms(filetime: u64) -> u64 {
    filetime.saturating_sub(116_444_736_000_000_000) / 10_000
}

/// Months since year 0, so that they compare in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Month(u32);

impl Month {
    fn of(at: u64) -> Self {
        // Days are counted from 0000-03-01, which puts the leap day at the end of a year.
        let days = at / DAY + 719_468;
        let (era, day) = (days / 146_097, days % 146_097);
        let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
        let day = day - (365 * year + year / 4 - year / 100);
        let months = (era * 400 + year) * 12 + (5 * day + 2) / 153 + 2;
        // A clock gone wrong must still give a name that `parse` accepts.
        Self(months.min(9999 * 12 + 11) as u32)
    }

    fn file(self) -> String {
        format!("{:04}-{:02}.jsonl", self.0 / 12, self.0 % 12 + 1)
    }

    fn parse(file: &str) -> Option<Self> {
        let (year, month) = file.strip_suffix(".jsonl")?.split_once('-')?;
        let month =
            Self(year.parse::<u32>().ok()?.checked_mul(12)? + month.parse::<u32>().ok()?.checked_sub(1)?);
        (month.file() == file).then_some(month)
    }
}

/// Where the next page starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Position {
    month: Month,
    /// Lines before this place in the file are still to be read.
    end: u64,
    rewrites: u64,
}

/// Empty filters accept everything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub sessions: Vec<String>,
    pub project: Option<String>,
    pub kinds: Vec<Type>,
    /// Milliseconds since 1970, included.
    pub from: Option<u64>,
    /// Milliseconds since 1970, not included.
    pub to: Option<u64>,
    pub after: Option<Position>,
    /// Length of the page, at least 1.
    pub limit: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Newest first. `next` is `None` when nothing older is left to read.
    Page {
        records: Vec<Record>,
        next: Option<Position>,
    },
    /// Events were removed since the position was given. Ask again from the start.
    Changed,
    Failed(String),
}

/// Keeps the events of every session. Dropping it writes what is left, so sessions must end before.
///
/// Nothing here waits for the disk, except the drop.
pub struct History {
    hub: Arc<Hub>,
    orders: Sender<Order>,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct Shared {
    /// Name of the project of each terminal. Not an order: an event may overtake those.
    projects: Mutex<HashMap<String, String>>,
    problem: Mutex<Option<String>>,
}

enum Order {
    Write,
    /// With the time on Orbit's clock.
    Configure(Preferences, u64),
    Clear(Option<String>),
    Ask(Query, Sender<Answer>),
    Close,
}

impl History {
    /// `dir` is Orbit's data directory.
    pub fn start(
        dir: &Path,
        hub: Arc<Hub>,
        preferences: Preferences,
        waker: Arc<dyn Waker>,
    ) -> io::Result<Self> {
        let (orders, received) = channel();
        let shared = Arc::new(Shared::default());
        let worker = Worker {
            hub: hub.clone(),
            cursor: Cursor::default(),
            preferences,
            since_ms: 0,
            store: Store::new(dir),
            trimmed: 0,
            unsaved: false,
            untrimmed: false,
            shared: shared.clone(),
            waker,
        };
        let thread = |name: &str| std::thread::Builder::new().name(name.into()).stack_size(256 * 1024);
        let worker = thread("orbit-history").spawn(move || worker.run(&received))?;
        let (source, write) = (hub.clone(), orders.clone());
        // Sleeps in the feed, without any timer, as long as nothing happens. It never ends before Orbit.
        thread("orbit-history-feed").spawn(move || {
            let mut cursor = Cursor::default();
            loop {
                source.feed.read(&mut cursor, Duration::MAX);
                std::thread::sleep(BATCH);
                // Those of the meantime are in the same batch.
                source.feed.read(&mut cursor, Duration::ZERO);
                if write.send(Order::Write).is_err() {
                    return;
                }
            }
        })?;
        Ok(Self { hub, orders, shared, worker: Some(worker) })
    }

    /// Gives the folder of a terminal before its first event. Only its name is kept, as the project.
    pub fn set_folder(&self, session: &str, folder: &Path) {
        let mut projects = self.shared.projects.lock();
        match folder.file_name() {
            Some(name) => projects.insert(session.to_owned(), name.to_string_lossy().into_owned()),
            None => projects.remove(session),
        };
    }

    pub fn configure(&self, preferences: &Preferences) {
        self.order(Order::Configure(preferences.clone(), self.hub.now_ms()));
    }

    /// Removes the events of one session, or all of them. A failure is told by [`Self::take_problem`].
    pub fn clear(&self, session: Option<&str>) {
        self.order(Order::Clear(session.map(str::to_owned)));
    }

    /// The answer wakes the interface. Orders given before are done first.
    pub fn ask(&self, query: Query) -> Receiver<Answer> {
        let (sender, answer) = channel();
        self.order(Order::Ask(query, sender));
        answer
    }

    /// The last failure, for the user to read, given once.
    pub fn take_problem(&self) -> Option<String> {
        self.shared.problem.lock().take()
    }

    fn order(&self, order: Order) {
        // Fails only when the thread is gone, and then there is nothing left to do.
        let _ = self.orders.send(order);
    }
}

impl Drop for History {
    fn drop(&mut self) {
        self.order(Order::Close);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Worker {
    hub: Arc<Hub>,
    cursor: Cursor,
    preferences: Preferences,
    /// When the history was turned on, on Orbit's clock.
    since_ms: u64,
    store: Store,
    /// Day of the last check of the limits.
    trimmed: u64,
    /// The last attempt failed and the user knows.
    unsaved: bool,
    untrimmed: bool,
    shared: Arc<Shared>,
    waker: Arc<dyn Waker>,
}

impl Worker {
    fn run(mut self, orders: &Receiver<Order>) {
        self.save();
        self.trim();
        for order in orders {
            match order {
                Order::Write => {
                    self.save();
                    self.trim();
                }
                Order::Configure(preferences, now_ms) => {
                    if !preferences.enabled {
                        // Not even what was about to be written.
                        self.store.waiting.clear();
                    } else if !self.preferences.enabled {
                        self.since_ms = now_ms;
                    }
                    self.preferences = preferences;
                    self.trimmed = 0;
                    self.save();
                    self.trim();
                }
                Order::Clear(session) => {
                    let received = self.receive();
                    self.store.waiting.extend(received);
                    if let Err(e) = self.store.clear(session.as_deref()) {
                        self.tell(format!("The history could not be cleared: {e}"));
                    }
                }
                Order::Ask(query, sender) => {
                    self.save();
                    let answer = self.store.search(&query);
                    // Fails when nobody waits for it any more.
                    let _ = sender.send(answer.unwrap_or_else(|e| Answer::Failed(e.to_string())));
                    self.waker.wake(Duration::ZERO);
                }
                Order::Close => {
                    self.save();
                    return;
                }
            }
        }
    }

    /// New events, or none when the history is off.
    fn receive(&mut self) -> Vec<Record> {
        let Batch { reports, lost } = self.hub.feed.read(&mut self.cursor, Duration::ZERO);
        if !self.preferences.enabled {
            return Vec::new();
        }
        if lost > 0 {
            self.tell(format!("The history missed {lost} events, because the disk was too slow"));
        }
        let projects = self.shared.projects.lock();
        let project = |r: &Report| projects.get(&r.terminal).map(String::as_str);
        let since = |r: &&Report| r.event.at_ms >= self.since_ms;
        reports.iter().filter(since).filter_map(|r| Record::new(r, project(r))).collect()
    }

    fn save(&mut self) {
        let records = self.receive();
        let result = self.store.append(records);
        if let Some(e) = news(&mut self.unsaved, result) {
            self.tell(format!("The history could not be saved: {e}"));
        }
    }

    /// Applies the limits once a day, and when the files grew too large.
    fn trim(&mut self) {
        let now = unix_ms(filetime_now());
        let too_large = || self.store.size().is_ok_and(|size| size > self.preferences.bytes());
        if now / DAY == self.trimmed && !(self.preferences.enabled && too_large()) {
            return;
        }
        let result = self.store.trim(now, &self.preferences);
        if result.is_ok() {
            self.trimmed = now / DAY;
        }
        if let Some(e) = news(&mut self.untrimmed, result) {
            self.tell(format!("Old history could not be removed: {e}"));
        }
    }

    fn tell(&self, problem: String) {
        *self.shared.problem.lock() = Some(problem);
        self.waker.wake(Duration::ZERO);
    }
}

/// The error, unless the last attempt failed too: the user was told then.
fn news(failing: &mut bool, result: io::Result<()>) -> Option<io::Error> {
    let told = std::mem::replace(failing, result.is_err());
    result.err().filter(|_| !told)
}

/// The files. Everything here blocks.
struct Store {
    dir: PathBuf,
    /// Not written yet, because the last write failed.
    waiting: Vec<Record>,
    /// Grows when lines are removed, which moves the others.
    rewrites: u64,
}

impl Store {
    /// Half an hour of a busy window, when the disk refuses every write.
    const MAX_WAITING: usize = 50_000;

    fn new(dir: &Path) -> Self {
        Self { dir: dir.join("timeline"), waiting: Vec::new(), rewrites: 0 }
    }

    /// Writes the records, after those of earlier calls that failed.
    fn append(&mut self, records: Vec<Record>) -> io::Result<()> {
        self.waiting.extend(records);
        let mut months = BTreeMap::<Month, Vec<u8>>::new();
        for r in &self.waiting {
            let lines = months.entry(Month::of(r.at)).or_default();
            serde_json::to_writer(&mut *lines, r)?;
            lines.push(b'\n');
        }
        let result = each(months, |(month, lines)| {
            let path = self.dir.join(month.file());
            patiently(|| append(&path, &lines))?;
            self.waiting.retain(|r| Month::of(r.at) != month);
            Ok(())
        });
        let excess = self.waiting.len().saturating_sub(Self::MAX_WAITING);
        self.waiting.drain(..excess);
        result
    }

    /// Months that have a file, oldest first.
    fn months(&self) -> io::Result<Vec<(Month, PathBuf)>> {
        let mut months: Vec<_> = self
            .files()?
            .into_iter()
            .filter_map(|p| Some((Month::parse(p.file_name()?.to_str()?)?, p)))
            .collect();
        months.sort();
        Ok(months)
    }

    fn files(&self) -> io::Result<Vec<PathBuf>> {
        match std::fs::read_dir(&self.dir) {
            Ok(files) => files.map(|f| Ok(f?.path())).collect(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    fn size(&self) -> io::Result<u64> {
        self.months()?.iter().try_fold(0, |sum, (_, path)| Ok(sum + std::fs::metadata(path)?.len()))
    }

    /// Applies the limits. The clock is trusted: one set far ahead makes everything too old.
    fn trim(&mut self, now: u64, preferences: &Preferences) -> io::Result<()> {
        let leftovers = self.remove_leftovers();
        // A whole day at once, or every start would write the oldest month again.
        let oldest = (now / DAY).saturating_sub(u64::from(preferences.days.max(1))) * DAY;
        let aged = each(self.months()?, |(month, path)| match month.cmp(&Month::of(oldest)) {
            Ordering::Less => self.remove(&path),
            Ordering::Equal => self.keep_lines(&path, |head| head.at >= oldest),
            Ordering::Greater => Ok(()),
        });
        leftovers.and(aged)?;
        let limit = preferences.bytes();
        let size = self.size()?;
        if size <= limit {
            return Ok(());
        }
        // A tenth more than needed, so that the files are not written again for every batch.
        let mut excess = size - limit + limit / 10;
        for (_, path) in self.months()? {
            let bytes = patiently(|| std::fs::read(&path))?;
            let len = bytes.len() as u64;
            if len > excess {
                let cut = excess as usize;
                let line = bytes[cut..].iter().position(|b| *b == b'\n').map_or(bytes.len(), |i| cut + i + 1);
                return self.replace(&path, &bytes[line..]);
            }
            self.remove(&path)?;
            excess -= len;
        }
        Ok(())
    }

    /// Removes the events of one session, or all, from the files themselves.
    fn clear(&mut self, session: Option<&str>) -> io::Result<()> {
        self.waiting.retain(|r| session.is_some_and(|s| r.session != s));
        let leftovers = self.remove_leftovers();
        let cleared = each(self.months()?, |(_, path)| match session {
            Some(session) => self.keep_lines(&path, |head| head.session != session),
            None => self.remove(&path),
        });
        // Stays when a file is left in it, such as one that Orbit did not make.
        let _ = std::fs::remove_dir(&self.dir);
        leftovers.and(cleared)
    }

    /// Copies left by a crash while a file was replaced.
    fn remove_leftovers(&self) -> io::Result<()> {
        each(self.files()?, |path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let made_here = leftover_of(&name).is_some_and(|file| Month::parse(file).is_some());
            if made_here { patiently(|| std::fs::remove_file(&path)) } else { Ok(()) }
        })
    }

    /// A damaged line goes too: nobody can tell which session it is about.
    fn keep_lines(&mut self, path: &Path, keep: impl Fn(&Head) -> bool) -> io::Result<()> {
        let old = patiently(|| std::fs::read(path))?;
        let wanted = |line: &&[u8]| serde_json::from_slice::<Head>(line).is_ok_and(|head| keep(&head));
        let kept: Vec<_> = old.split_inclusive(|b| *b == b'\n').filter(wanted).collect();
        let size: usize = kept.iter().map(|line| line.len()).sum();
        if size == old.len() { Ok(()) } else { self.replace(path, &kept.concat()) }
    }

    fn replace(&mut self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        if bytes.is_empty() {
            return self.remove(path);
        }
        self.rewrites += 1;
        patiently(|| write_atomic(path, bytes))
    }

    fn remove(&mut self, path: &Path) -> io::Result<()> {
        self.rewrites += 1;
        patiently(|| std::fs::remove_file(path))
    }

    fn search(&self, query: &Query) -> io::Result<Answer> {
        let after = query.after.as_ref();
        if after.is_some_and(|p| p.rewrites != self.rewrites) {
            return Ok(Answer::Changed);
        }
        let filter = Filter::new(query)?;
        let mut records = Vec::new();
        let mut next = None;
        // A month outside the period is not even opened.
        let Range { start, end } = query.period();
        let period = Month::of(start)..=after.map_or(Month::of(end), |p| p.month);
        for (month, path) in self.months()?.into_iter().rev().filter(|(month, _)| period.contains(month)) {
            let mut file = patiently(|| File::open(&path))?;
            let end = match after {
                Some(p) if month == p.month => p.end,
                _ => file.metadata()?.len(),
            };
            read_back(&mut file, end, |end, line| {
                if records.len() == query.limit.max(1) {
                    next = Some(Position { month, end, rewrites: self.rewrites });
                    return ControlFlow::Break(());
                }
                if !filter.refuses(line).unwrap_or(false) {
                    let record = serde_json::from_slice::<Record>(line).ok();
                    records.extend(record.filter(|r| query.accepts(r)));
                }
                ControlFlow::Continue(())
            })?;
            if next.is_some() {
                break;
            }
        }
        Ok(Answer::Page { records, next })
    }
}

impl Query {
    fn accepts(&self, r: &Record) -> bool {
        (self.sessions.is_empty() || self.sessions.contains(&r.session))
            && self.project.as_ref().is_none_or(|p| Some(p) == r.project.as_ref())
            && (self.kinds.is_empty() || self.kinds.contains(&r.kind))
            && self.period().contains(&r.at)
    }

    fn period(&self) -> Range<u64> {
        self.from.unwrap_or(0)..self.to.unwrap_or(u64::MAX)
    }
}

/// Refuses most lines from their first bytes, as Orbit writes them. Reading a line entirely takes much
/// longer, and a search may go through all of them.
struct Filter {
    period: Option<Range<u64>>,
    /// Values as they are written, with their quotes.
    kinds: Vec<Vec<u8>>,
    sessions: Vec<Vec<u8>>,
    project: Option<Vec<u8>>,
}

impl Filter {
    fn new(query: &Query) -> io::Result<Self> {
        Ok(Self {
            period: (query.from.is_some() || query.to.is_some()).then(|| query.period()),
            kinds: query.kinds.iter().map(serde_json::to_vec).collect::<Result<_, _>>()?,
            sessions: query.sessions.iter().map(serde_json::to_vec).collect::<Result<_, _>>()?,
            project: query.project.as_ref().map(serde_json::to_vec).transpose()?,
        })
    }

    /// `None` when the line does not start as expected, which says nothing about it.
    fn refuses(&self, line: &[u8]) -> Option<bool> {
        let line = line.strip_prefix(b"{\"at\":")?;
        let (at, line) = line.split_at(line.iter().position(|b| !b.is_ascii_digit())?);
        if let Some(period) = &self.period
            && !period.contains(&std::str::from_utf8(at).ok()?.parse().ok()?)
        {
            return Some(true);
        }
        let others = |wanted: &[Vec<u8>], line: &[u8]| {
            !wanted.is_empty() && !wanted.iter().any(|value| line.starts_with(value))
        };
        let line = line.strip_prefix(b",\"type\":")?;
        if others(&self.kinds, line) {
            return Some(true);
        }
        let line = after_text(line)?.strip_prefix(b",\"session\":")?;
        if others(&self.sessions, line) {
            return Some(true);
        }
        let Some(project) = &self.project else { return Some(false) };
        let line = after_text(line)?.strip_prefix(b",\"project\":");
        Some(!line.is_some_and(|line| line.starts_with(project)))
    }
}

/// What follows a text without escapes, which starts with its quote.
fn after_text(line: &[u8]) -> Option<&[u8]> {
    let end = line.iter().skip(1).position(|b| *b == b'"')?;
    Some(&line[end + 2..])
}

/// Goes on after a failure and gives the first one: a file held by another program must not protect the others.
fn each<T>(items: impl IntoIterator<Item = T>, mut f: impl FnMut(T) -> io::Result<()>) -> io::Result<()> {
    let mut result = Ok(());
    for item in items {
        result = result.and(f(item));
    }
    result
}

/// Adds whole lines, or nothing when the disk is full.
fn append(path: &Path, lines: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = File::options().read(true).write(true).create(true).truncate(false).open(path)?;
    let len = file.seek(SeekFrom::End(0))?;
    // A crash may have cut the last line: it must not take the next one with it.
    let mut last = *b"\n";
    if len > 0 {
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
    }
    if last != *b"\n" {
        file.write_all(b"\n")?;
    }
    file.write_all(lines).inspect_err(|_| {
        let _ = file.set_len(len);
    })
}

/// Gives every line before `end` with the place where it ends, last one first, until `f` breaks.
fn read_back(file: &mut File, end: u64, mut f: impl FnMut(u64, &[u8]) -> ControlFlow<()>) -> io::Result<()> {
    let mut start = end;
    // Ends with what was read of the line that begins before `start`.
    let mut bytes = Vec::new();
    while start > 0 {
        let size = start.min(READ);
        start -= size;
        let (size, rest) = (size as usize, bytes.len());
        bytes.resize(size + rest, 0);
        bytes.copy_within(..rest, size);
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut bytes[..size])?;
        let first = match memchr(b'\n', &bytes) {
            _ if start == 0 => 0,
            Some(i) => i + 1,
            None => bytes.len(),
        };
        let mut to = bytes.len();
        while to > first {
            let from = memrchr(b'\n', &bytes[first..to - 1]).map_or(first, |i| first + i + 1);
            if f(start + to as u64, &bytes[from..to]).is_break() {
                return Ok(());
            }
            to = from;
        }
        bytes.truncate(first);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::windows::fs::OpenOptionsExt;

    use super::*;
    use crate::claude::bridge::HookEvent;
    use crate::claude::feed::Event;

    /// 2027-01-01T00:00:00Z.
    const NEW_YEAR: u64 = 1_798_761_600_000;

    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            Self(std::env::temp_dir().join(format!("orbit-timeline-{}", crate::platform::uuid_v4())))
        }

        fn month(&self, name: &str) -> PathBuf {
            self.0.join("timeline").join(format!("{name}.jsonl"))
        }

        fn only_file(&self) -> PathBuf {
            std::fs::read_dir(self.0.join("timeline")).unwrap().next().unwrap().unwrap().path()
        }

        /// Everything on disk, whatever the name of the file.
        fn all(&self) -> String {
            let Ok(files) = std::fs::read_dir(self.0.join("timeline")) else { return String::new() };
            let mut paths: Vec<_> = files.map(|f| f.unwrap().path()).collect();
            paths.sort();
            // The history may remove or replace one meanwhile.
            let read = |p: &PathBuf| std::fs::read(p).ok();
            paths.iter().filter_map(read).map(|b| String::from_utf8_lossy(&b).into_owned()).collect()
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Holds a file as an antivirus or a backup tool does.
    fn hold(path: &Path) -> File {
        File::options().read(true).share_mode(0).open(path).unwrap()
    }

    fn report(at: u64, terminal: &str, kind: EventKind) -> Report {
        Report {
            terminal: terminal.into(),
            event: Event {
                kind,
                confidence: Confidence::Reported,
                subagent: false,
                request: None,
                session: None,
                at: at * 10_000 + 116_444_736_000_000_000,
                at_ms: 0,
            },
        }
    }

    fn record(at: u64, session: &str, project: &str, kind: Type) -> Record {
        let (session, project) = (session.into(), Some(project.into()));
        Record { at, session, project, kind, tool: None, inferred: false }
    }

    fn prompts(at: impl IntoIterator<Item = u64>) -> Vec<Record> {
        at.into_iter().map(|at| record(at, "a", "orbit", Type::PromptSubmitted)).collect()
    }

    fn page(store: &Store, query: &Query) -> (Vec<u64>, Option<Position>) {
        match store.search(query).unwrap() {
            Answer::Page { records, next } => (records.iter().map(|r| r.at).collect(), next),
            other => panic!("{other:?}"),
        }
    }

    fn times(store: &Store) -> Vec<u64> {
        page(store, &Query { limit: usize::MAX, ..Query::default() }).0
    }

    #[test]
    fn each_event_is_a_line_in_the_file_of_its_month() {
        let dir = Temp::new();
        let last = report(NEW_YEAR - 1, "a", EventKind::ToolStarted("Bash".into()));
        let mut first = report(NEW_YEAR, "a", EventKind::PermissionResolved(Some("Bash".into())));
        first.event.confidence = Confidence::Inferred;
        let records = [Record::new(&last, Some("orbit")), Record::new(&first, None)];
        Store::new(&dir.0).append(records.into_iter().flatten().collect()).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.month("2026-12")).unwrap(),
            "{\"at\":1798761599999,\"type\":\"tool_started\",\"session\":\"a\",\"project\":\"orbit\",\
             \"tool\":\"Bash\"}\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.month("2027-01")).unwrap(),
            "{\"at\":1798761600000,\"type\":\"permission_resolved\",\"session\":\"a\",\"tool\":\"Bash\",\
             \"inferred\":true}\n"
        );
    }

    #[test]
    fn months_follow_the_calendar() {
        for (at, month) in [
            (0, "1970-01.jsonl"),
            (NEW_YEAR - 1, "2026-12.jsonl"),
            (NEW_YEAR, "2027-01.jsonl"),
            (1_835_481_599_999, "2028-02.jsonl"),
            (1_835_481_600_000, "2028-03.jsonl"),
        ] {
            assert_eq!(Month::of(at).file(), month, "{at}");
        }
    }

    /// A field added to the record does not compile here until it is written down, and then fails. The project
    /// is not in question: it comes only from `set_folder`.
    #[test]
    fn no_field_can_hold_the_text_of_a_prompt_or_a_tool() {
        const TEXT: &str = "delete C:\\secret\\plan.txt, password hunter2";
        let text = || TEXT.to_owned();
        let mut stored = Vec::new();
        for kind in [
            EventKind::SessionStarted,
            EventKind::PromptSubmitted,
            EventKind::ToolStarted(text()),
            EventKind::PermissionRequested(Some(text())),
            EventKind::PermissionResolved(Some(text())),
            EventKind::QuestionAsked,
            EventKind::QuestionResolved,
            EventKind::ResponseFinished,
            EventKind::Interrupted,
            EventKind::Failed(TEXT),
            EventKind::LimitReached,
            EventKind::SignalLost,
            EventKind::Exited,
        ] {
            let mut r = report(NEW_YEAR, "a", kind);
            r.event.session = Some(text());
            stored.push(Record::new(&r, Some("orbit")).expect("the event itself is kept"));
        }
        assert_eq!(Record::new(&report(NEW_YEAR, TEXT, EventKind::Exited), None), None);
        let dir = Temp::new();
        Store::new(&dir.0).append(stored.clone()).unwrap();
        let disk = dir.all();
        assert_eq!(disk.lines().count(), 13);
        assert!(!disk.contains("hunter2") && !disk.contains("secret"), "{disk}");
        for r in stored {
            let Record { at: _, session, project, kind: _, tool, inferred: _ } = r;
            assert_eq!((session.as_str(), project.as_deref(), tool), ("a", Some("orbit"), None));
        }
    }

    #[test]
    fn pages_go_from_the_newest_to_the_oldest_across_months() {
        let dir = Temp::new();
        let mut store = Store::new(&dir.0);
        // Enough lines for several reads of each file.
        let first = NEW_YEAR - 5000;
        for start in (first..first + 10_000).step_by(1000) {
            store.append(prompts(start..start + 1000)).unwrap();
        }
        let mut query = Query { limit: 700, ..Query::default() };
        let mut seen = Vec::new();
        loop {
            let (at, next) = page(&store, &query);
            assert!(at.len() == 700 || next.is_none());
            seen.extend(at);
            // Events that arrive while the user reads do not move the older ones.
            store.append(prompts([NEW_YEAR + DAY])).unwrap();
            query.after = next;
            if query.after.is_none() {
                break;
            }
        }
        assert_eq!(seen, (first..first + 10_000).rev().collect::<Vec<_>>());
    }

    #[test]
    fn events_are_found_by_session_project_type_and_time() {
        let dir = Temp::new();
        let mut store = Store::new(&dir.0);
        assert!(times(&store).is_empty(), "no history yet");
        let at = |n| NEW_YEAR + n;
        store
            .append(vec![
                record(at(1), "a", "orbit", Type::PromptSubmitted),
                record(at(2), "b", "orbit", Type::Failed),
                record(at(3), "a", "a \"b\" é", Type::Failed),
                record(at(4), "ab", "site", Type::ResponseFinished),
            ])
            .unwrap();
        let all = || Query { limit: 10, ..Query::default() };
        for (query, expected) in [
            (all(), vec![4, 3, 2, 1]),
            (Query { sessions: vec!["a".into()], ..all() }, vec![3, 1]),
            (Query { sessions: vec!["ab".into(), "b".into()], ..all() }, vec![4, 2]),
            (Query { project: Some("orbit".into()), ..all() }, vec![2, 1]),
            (Query { project: Some("a \"b\" é".into()), ..all() }, vec![3]),
            (Query { kinds: vec![Type::Failed, Type::ResponseFinished], ..all() }, vec![4, 3, 2]),
            (Query { from: Some(at(2)), to: Some(at(4)), ..all() }, vec![3, 2]),
            (Query { sessions: vec!["a".into()], kinds: vec![Type::Failed], ..all() }, vec![3]),
            (Query { sessions: vec!["nobody".into()], ..all() }, vec![]),
        ] {
            let expected: Vec<_> = expected.into_iter().map(at).collect();
            assert_eq!(page(&store, &query), (expected, None), "{query:?}");
        }
        // A page is never empty while there are events, or reading until the last one would not end.
        assert_eq!(page(&store, &Query::default()).0, [at(4)]);
        // Another order of the fields is slower to read, not wrong.
        let line = format!("{{\"session\":\"c\",\"type\":\"exited\", \"at\":{}}}\n", at(5));
        append(&dir.month("2027-01"), line.as_bytes()).unwrap();
        assert_eq!(page(&store, &Query { sessions: vec!["c".into()], ..all() }).0, [at(5)]);
    }

    #[test]
    fn damaged_lines_are_skipped_and_the_rest_is_kept() {
        let dir = Temp::new();
        let mut store = Store::new(&dir.0);
        store.append(prompts([NEW_YEAR])).unwrap();
        let path = dir.month("2027-01");
        let mut bytes = std::fs::read(&path).unwrap();
        bytes.extend(
            b"{\"at\":17987\n\n\xff\xfe\n[]\n{\"at\":1,\"session\":\"a\",\"type\":\"not_yet_known\"}\n",
        );
        // What a power cut leaves: a length without the content.
        bytes.extend([0; 300]);
        std::fs::write(&path, bytes).unwrap();
        store.append(prompts([NEW_YEAR + 1])).unwrap();
        assert_eq!(times(&store), [NEW_YEAR + 1, NEW_YEAR]);
    }

    #[test]
    fn a_crash_during_a_write_loses_at_most_the_last_batch() {
        let dir = Temp::new();
        let mut store = Store::new(&dir.0);
        store.append(prompts([NEW_YEAR, NEW_YEAR + 1])).unwrap();
        let path = dir.month("2027-01");
        let before = std::fs::read(&path).unwrap().len();
        store.append(prompts([NEW_YEAR + 2, NEW_YEAR + 3])).unwrap();
        let full = std::fs::read(&path).unwrap();
        for cut in before..full.len() {
            std::fs::write(&path, &full[..cut]).unwrap();
            let mut store = Store::new(&dir.0);
            store.append(prompts([NEW_YEAR + 4])).unwrap();
            let kept = times(&store);
            assert_eq!(kept[0], NEW_YEAR + 4, "cut at {cut}");
            assert!(kept.ends_with(&[NEW_YEAR + 1, NEW_YEAR]), "cut at {cut}: {kept:?}");
        }
    }

    #[test]
    fn a_batch_that_could_not_be_written_is_written_later_once() {
        let dir = Temp::new();
        let mut store = Store::new(&dir.0);
        store.append(prompts([NEW_YEAR])).unwrap();
        let held = hold(&dir.month("2027-01"));
        // The month before can be written, so it must not be written twice.
        assert!(store.append(prompts([NEW_YEAR - 1, NEW_YEAR + 1])).is_err());
        drop(held);
        store.append(prompts([NEW_YEAR + 2])).unwrap();
        assert_eq!(times(&store), [NEW_YEAR + 2, NEW_YEAR + 1, NEW_YEAR, NEW_YEAR - 1]);
    }

    #[test]
    fn events_older_than_the_limit_leave_the_disk() {
        let dir = Temp::new();
        let mut store = Store::new(&dir.0);
        let now = NEW_YEAR + 40 * DAY;
        let limit = now - 30 * DAY;
        store.append(prompts([NEW_YEAR - DAY, NEW_YEAR, limit - 1, limit, now])).unwrap();
        store.trim(now, &Preferences::default()).unwrap();
        assert!(!dir.month("2026-12").exists());
        assert_eq!(dir.all().lines().count(), 2);
        assert_eq!(times(&store), [now, limit]);
    }

    #[test]
    fn the_oldest_events_leave_when_the_files_are_too_large() {
        let dir = Temp::new();
        let mut store = Store::new(&dir.0);
        let count = 30_000;
        store.append(prompts(NEW_YEAR - 10_000..NEW_YEAR - 10_000 + count)).unwrap();
        assert!(dir.all().len() > 2_000_000);
        let one = Preferences { megabytes: 1, ..Preferences::default() };
        store.trim(NEW_YEAR + DAY, &one).unwrap();
        let size = dir.all().len();
        assert!((800_000..=1 << 20).contains(&size), "{size}");
        let kept = times(&store);
        let newest = NEW_YEAR - 10_000 + count - 1;
        assert_eq!(kept, (0..kept.len() as u64).map(|i| newest - i).collect::<Vec<_>>());
        store.trim(NEW_YEAR + DAY, &one).unwrap();
        assert_eq!(dir.all().len(), size, "nothing to do");
    }

    #[test]
    fn clearing_a_session_removes_it_from_the_disk() {
        let dir = Temp::new();
        let mut store = Store::new(&dir.0);
        let of = |at, session| record(at, session, "orbit", Type::Exited);
        store.append(vec![of(NEW_YEAR - 1, "gone"), of(NEW_YEAR, "gone"), of(NEW_YEAR + 1, "kept")]).unwrap();
        let path = dir.month("2027-01");
        let mut text = std::fs::read_to_string(&path).unwrap();
        // Written by a newer Orbit, then damaged, then left by a crash during an earlier cleaning.
        text += "{\"at\":1798761600002,\"session\":\"kept\",\"type\":\"not_yet_known\",\"x\":1}\n{\"session\":\"gone";
        std::fs::write(&path, text).unwrap();
        std::fs::write(dir.0.join("timeline/2027-01.jsonl.42.tmp"), "{\"session\":\"gone\"}").unwrap();
        store.clear(Some("gone")).unwrap();
        let disk = dir.all();
        assert!(!disk.contains("gone"), "{disk}");
        assert!(disk.contains("not_yet_known") && disk.lines().count() == 2, "{disk}");
        assert_eq!(times(&store), [NEW_YEAR + 1]);
    }

    #[test]
    fn clearing_everything_leaves_no_file_and_no_event_waiting() {
        let dir = Temp::new();
        let mut store = Store::new(&dir.0);
        store.append(prompts([NEW_YEAR - 1, NEW_YEAR])).unwrap();
        std::fs::write(dir.0.join("timeline/2027-01.jsonl.42.tmp"), "{}").unwrap();
        let held = hold(&dir.month("2027-01"));
        assert!(store.append(prompts([NEW_YEAR + 1])).is_err());
        // An antivirus lets go of the file after a moment.
        let scan = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            drop(held);
        });
        store.clear(None).unwrap();
        scan.join().unwrap();
        assert!(!dir.0.join("timeline").exists());
        store.append(prompts([NEW_YEAR + 2])).unwrap();
        assert_eq!(times(&store), [NEW_YEAR + 2]);
    }

    #[test]
    fn a_file_held_by_another_program_does_not_protect_the_others() {
        let dir = Temp::new();
        let mut store = Store::new(&dir.0);
        let old = NEW_YEAR - 40 * DAY;
        store.append(prompts([old, NEW_YEAR - 1, NEW_YEAR])).unwrap();
        let held = hold(&dir.month("2026-12"));
        // What happened since a date does not depend on the months before it.
        assert_eq!(page(&store, &Query { from: Some(NEW_YEAR), limit: 9, ..Query::default() }).0, [NEW_YEAR]);
        assert!(store.clear(Some("a")).is_err());
        assert!(!dir.month("2026-11").exists() && !dir.month("2027-01").exists());
        assert!(store.append(prompts([NEW_YEAR - 2, NEW_YEAR + 1])).is_err());
        assert!(dir.month("2027-01").exists(), "written although an older month was refused");
        assert!(store.clear(None).is_err());
        assert!(!dir.month("2027-01").exists());
        drop(held);
        store.append(prompts([old, NEW_YEAR - 2])).unwrap();
        let held = hold(&dir.month("2026-11"));
        assert!(store.trim(NEW_YEAR + 60 * DAY, &Preferences::default()).is_err());
        assert!(!dir.month("2026-12").exists());
        drop(held);
    }

    #[test]
    fn a_position_is_refused_after_events_were_removed() {
        let dir = Temp::new();
        let mut store = Store::new(&dir.0);
        store.append(prompts(NEW_YEAR..NEW_YEAR + 10)).unwrap();
        let next = page(&store, &Query { limit: 3, ..Query::default() }).1;
        assert!(next.is_some());
        store.append(vec![record(NEW_YEAR + 10, "b", "orbit", Type::Exited)]).unwrap();
        store.clear(Some("b")).unwrap();
        let query = Query { limit: 3, after: next, ..Query::default() };
        assert_eq!(store.search(&query).unwrap(), Answer::Changed);
    }

    struct Quiet;

    impl Waker for Quiet {
        fn wake(&self, _: Duration) {}
    }

    /// Terminals `a` and `b` with Claude Code in them, and their history.
    struct Run {
        hub: Arc<Hub>,
        tokens: [(&'static str, String); 2],
        history: History,
    }

    impl Run {
        fn new(dir: &Temp, enabled: bool) -> Self {
            let hub = Hub::start(Arc::new(Quiet), |_, _, _| {}).unwrap();
            let tokens = ["a", "b"].map(|t| (t, hub.register(t, t, None, true).pop().unwrap().1));
            let preferences = Preferences { enabled, ..Preferences::default() };
            let history = History::start(&dir.0, hub.clone(), preferences, Arc::new(Quiet)).unwrap();
            Self { hub, tokens, history }
        }

        fn prompt(&self, terminal: &str) {
            let token = self.tokens.iter().find(|t| t.0 == terminal).unwrap().1.clone();
            let event = HookEvent {
                terminal: terminal.into(),
                token,
                at: filetime_now(),
                event: "UserPromptSubmit".into(),
                session: format!("conversation-{terminal}"),
                ..HookEvent::default()
            };
            assert!(self.hub.accept(&event, None));
        }

        /// Sessions and projects of the prompts, newest first.
        fn prompts(&self, limit: usize) -> Vec<(String, Option<String>)> {
            let query = Query { kinds: vec![Type::PromptSubmitted], limit, ..Query::default() };
            match self.history.ask(query).recv().unwrap() {
                Answer::Page { records, .. } => records.into_iter().map(|r| (r.session, r.project)).collect(),
                other => panic!("{other:?}"),
            }
        }
    }

    fn soon<T>(mut f: impl FnMut() -> Option<T>) -> T {
        for _ in 0..2000 {
            if let Some(value) = f() {
                return value;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("nothing after 10 s");
    }

    fn prompts_in(text: &str) -> usize {
        text.matches("prompt_submitted").count()
    }

    #[test]
    fn events_are_written_after_a_moment_and_when_orbit_closes() {
        let dir = Temp::new();
        let run = Run::new(&dir, true);
        run.history.set_folder("a", Path::new(r"C:\nowhere\site"));
        run.history.set_folder("b", Path::new(r"C:\nowhere\plain"));
        // The first may be found when the history starts, the second only later.
        for written in 1..=2 {
            run.prompt("a");
            soon(|| (prompts_in(&dir.all()) == written).then_some(()));
        }
        run.prompt("b");
        drop(run);
        let disk = dir.all();
        assert_eq!(prompts_in(&disk), 3, "{disk}");
        assert!(disk.contains("\"session\":\"a\",\"project\":\"site\""), "{disk}");
        assert!(disk.contains("\"session\":\"b\",\"project\":\"plain\""), "{disk}");
        assert!(!disk.contains("nowhere") && !disk.contains("conversation"), "{disk}");
    }

    #[test]
    fn nothing_is_written_while_the_history_is_off() {
        let dir = Temp::new();
        let run = Run::new(&dir, false);
        run.prompt("a");
        assert_eq!(run.prompts(9), []);
        assert!(!dir.0.exists(), "not even a folder");
        run.prompt("a");
        // Longer than one step of the clock.
        let tick = || std::thread::sleep(Duration::from_millis(5));
        tick();
        run.history.configure(&Preferences::default());
        tick();
        run.prompt("b");
        assert_eq!(run.prompts(9), [("b".into(), None)], "only what came after it was turned on");
        run.prompt("a");
        run.history.configure(&Preferences { enabled: false, ..Preferences::default() });
        run.prompt("a");
        drop(run);
        assert_eq!(prompts_in(&dir.all()), 1);
    }

    #[test]
    fn a_question_sees_the_events_and_the_clearing_before_it() {
        let dir = Temp::new();
        let run = Run::new(&dir, true);
        run.history.set_folder("a", Path::new(r"C:\nowhere\before"));
        run.history.set_folder("a", Path::new(r"D:\"));
        for terminal in ["a", "b", "b"] {
            run.prompt(terminal);
        }
        let (a, b) = (("a".to_owned(), None), ("b".to_owned(), None));
        assert_eq!(run.prompts(9), [b.clone(), b, a.clone()]);
        run.prompt("a");
        run.history.clear(Some("b"));
        assert_eq!(run.prompts(9), [a.clone(), a]);
        run.prompt("a");
        run.history.clear(None);
        assert_eq!(run.prompts(9), []);
        drop(run);
        assert_eq!(dir.all(), "");
    }

    #[test]
    fn the_limits_are_applied_without_being_asked() {
        let dir = Temp::new();
        let many = || Store::new(&dir.0).append(prompts([unix_ms(filetime_now()); 20_000])).unwrap();
        Store::new(&dir.0).append(prompts([NEW_YEAR - 365 * DAY])).unwrap();
        many();
        let small = || (dir.all().len() <= 1 << 20).then_some(());
        let run = Run::new(&dir, true);
        soon(|| (!dir.month("2026-01").exists()).then_some(()));
        assert!(small().is_none(), "20 MB are allowed");
        run.history.configure(&Preferences { megabytes: 1, ..Preferences::default() });
        soon(small);
        // The answer tells that the order before it is done.
        run.prompts(1);
        many();
        assert!(small().is_none());
        run.prompt("a");
        soon(small);
        assert_eq!(run.history.take_problem(), None);
    }

    #[test]
    fn events_that_could_not_be_kept_are_told_once() {
        let dir = Temp::new();
        let run = Run::new(&dir, true);
        run.prompt("a");
        assert_eq!(run.prompts(9).len(), 1);
        let held = hold(&dir.only_file());
        for told in [true, false] {
            run.prompt("a");
            assert!(matches!(run.history.ask(Query::default()).recv().unwrap(), Answer::Failed(_)));
            assert_eq!(run.history.take_problem().is_some(), told);
        }
        drop(held);
        assert_eq!(run.prompts(9).len(), 3);
        // More than the feed holds, faster than they are written.
        for _ in 0..3000 {
            run.prompt("a");
        }
        assert!(soon(|| run.history.take_problem()).contains("missed"));
    }

    #[test]
    fn a_clearing_that_failed_is_told() {
        let dir = Temp::new();
        let run = Run::new(&dir, true);
        run.prompt("a");
        assert_eq!(run.prompts(9).len(), 1);
        assert_eq!(run.history.take_problem(), None);
        let held = hold(&dir.only_file());
        run.history.clear(None);
        soon(|| run.history.take_problem());
        drop(held);
        assert_eq!(run.prompts(9).len(), 1);
    }

    /// `cargo test --release --lib timeline:: -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, valid only in a release build on a quiet machine"]
    fn a_full_history_stays_within_its_budgets() {
        let dir = Temp::new();
        let mut store = Store::new(&dir.0);
        let sessions: Vec<_> = (0..12).map(|_| crate::platform::uuid_v4()).collect();
        let event = |i: u64| Record {
            tool: Some("Bash".into()),
            ..record(NEW_YEAR + i * 1000, &sessions[i as usize % 12], "orbit", Type::ToolStarted)
        };
        let mut sent = 0;
        while store.size().unwrap() < 19 << 20 {
            store.append((sent..sent + 5000).map(event).collect()).unwrap();
            sent += 5000;
        }
        let median = |f: &mut dyn FnMut()| {
            let mut times: Vec<_> = (0..21)
                .map(|_| {
                    let start = std::time::Instant::now();
                    f();
                    start.elapsed()
                })
                .collect();
            times.sort();
            times[10]
        };
        let all = || Query { limit: 100, ..Query::default() };
        let mut slowest = Duration::ZERO;
        for (name, query, found) in [
            ("newest", all(), 100),
            ("one session", Query { sessions: vec![sessions[0].clone()], ..all() }, 100),
            ("nothing found", Query { sessions: vec!["nobody".into()], ..all() }, 0),
            ("no such type", Query { kinds: vec![Type::Failed], ..all() }, 0),
            ("oldest", Query { to: Some(NEW_YEAR + 100_000), ..all() }, 100),
        ] {
            let time = median(&mut || assert_eq!(page(&store, &query).0.len(), found));
            println!("page, {name}: {time:?}");
            slowest = slowest.max(time);
        }
        let batch = median(&mut || {
            store.append((sent..sent + 100).map(event).collect()).unwrap();
            assert!(store.size().unwrap() < 20 << 20);
            sent += 100;
        });
        println!("batch of 100 events: {batch:?}, {sent} events in {} bytes", store.size().unwrap());
        assert!(slowest < Duration::from_millis(20));
        // 100 events every 2 s, against one of the processors.
        assert!(batch < BATCH / 1000);
    }
}
