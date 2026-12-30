//! What was counted, and how far each transcript was read.
//!
//! It always equals a new count of the wanted sessions whose transcripts are still there, so losing it costs
//! only time.

use std::collections::hash_map::{Entry as Slot, HashMap};
use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::fs::{DirEntry, File, Metadata};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use memchr::memchr;
use serde::{Deserialize, Serialize};

use super::date;
use super::transcript::{self, Entry, Refusal, Tokens, hash};
use crate::persist::patiently;
use crate::platform::is_uuid;

/// Another one in the stored file causes a new count.
const VERSION: u32 = 1;

/// Longest line that is read. The longest one seen had 3.7 MB, an image.
const LONGEST: usize = 8 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sum {
    pub answers: u64,
    pub tokens: Tokens,
}

/// One session, as far as its transcript tells.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub project: Option<String>,
    pub main: Sum,
    /// Subagents.
    pub side: Sum,
    /// Tokens that the next request sends again. Unknown between a compaction and the next answer.
    pub context: Option<u64>,
    /// Lines that could not be read.
    pub skipped: u64,
}

/// Why a figure is not available.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    NoTranscript,
    NoAnswer,
    /// The newest answers have a form that Orbit does not know.
    UnknownFormat,
    Unreadable,
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoTranscript => "no transcript",
            Self::NoAnswer => "no answer yet",
            Self::UnknownFormat => "unknown transcript format",
            Self::Unreadable => "the transcript cannot be read",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Day,
    Session,
    Project,
    Model,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Query {
    pub by: By,
    /// Days since 1970, included. See [`super::date`].
    pub from: Option<u32>,
    pub to: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// A date, or the name of what was asked for. `None` for a project without a known folder.
    pub key: Option<String>,
    pub main: Sum,
    pub side: Sum,
}

/// A transcript, or the one of a subagent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub path: PathBuf,
    pub session: String,
    rank: Rank,
}

/// Decides which file counts an answer that is in several: a main chain first, then the oldest file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct Rank {
    side: bool,
    /// Nanoseconds since 1970.
    created: u64,
    /// Hash of the path. The path itself is not stored.
    path: u64,
}

impl Found {
    /// The transcript of the session itself.
    pub fn is_main(&self) -> bool {
        !self.rank.side
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// Another file was there before, or an answer belongs to this one and not to the one that counted it. What
    /// is concerned was forgotten: list and read again.
    Restart,
}

pub struct Index {
    day: fn(u64) -> u32,
    sessions: BTreeMap<String, Session>,
    /// Answers counted, and the file that has each.
    known: HashMap<u64, Rank>,
    opened: u64,
    /// Since the last save.
    changed: bool,
}

#[derive(Serialize, Deserialize)]
struct Stored<S> {
    version: u32,
    sessions: S,
}

#[derive(Default, Serialize, Deserialize)]
struct Session {
    project: Option<String>,
    rows: Vec<Row>,
    /// By [`Rank::path`].
    files: BTreeMap<u64, Progress>,
    /// Has answers that are counted in another file.
    copies: bool,
    context: Option<u64>,
    skipped: u64,
}

#[derive(Serialize, Deserialize)]
struct Row {
    day: u32,
    model: String,
    side: bool,
    sum: Sum,
}

#[derive(Serialize, Deserialize)]
struct Progress {
    rank: Rank,
    /// End of the last whole line.
    read: u64,
    /// Hash of what comes just before that place, to notice another file under the same name.
    tail: u64,
    /// Of the file, when it was read.
    len: u64,
    modified: u64,
    /// The newest answer has a form that Orbit does not know.
    unknown: bool,
    #[serde(skip)]
    unreadable: bool,
    last: Option<Last>,
    /// Answers counted here.
    ids: Vec<u64>,
}

/// The newest answer of a file. Its next line may bring larger figures.
#[derive(Serialize, Deserialize)]
struct Last {
    id: u64,
    tokens: Tokens,
    /// Where it is counted in this session. `None` when another file counts it.
    row: Option<usize>,
}

impl Session {
    fn is_reliable(&self) -> bool {
        !self.files.values().any(|p| p.unreadable || p.unknown)
    }

    fn row(&mut self, day: u32, side: bool, model: String) -> usize {
        let same = |r: &Row| (r.day, r.side) == (day, side) && r.model == model;
        self.rows.iter().position(same).unwrap_or_else(|| {
            self.rows.push(Row { day, model, side, sum: Sum::default() });
            self.rows.len() - 1
        })
    }
}

impl Progress {
    fn new(rank: Rank) -> Self {
        let tail = hash(&[]);
        Self {
            rank,
            tail,
            read: 0,
            len: 0,
            modified: 0,
            unknown: false,
            unreadable: false,
            last: None,
            ids: vec![],
        }
    }
}

impl Sum {
    pub fn add(&mut self, o: Self) {
        self.answers = self.answers.saturating_add(o.answers);
        self.tokens.add(o.tokens);
    }
}

impl Index {
    /// `day` gives the day of a time in milliseconds, both since 1970.
    pub fn new(day: fn(u64) -> u32) -> Self {
        Self { day, sessions: BTreeMap::new(), known: HashMap::new(), opened: 0, changed: false }
    }

    /// Goes on from what [`Self::encode`] gave. Anything else starts a new count.
    pub fn decode(bytes: &[u8], day: fn(u64) -> u32) -> Self {
        let mut index = Self::new(day);
        match serde_json::from_slice::<Stored<BTreeMap<String, Session>>>(bytes) {
            Ok(stored) if stored.version == VERSION => index.sessions = stored.sessions,
            _ => index.changed = !bytes.is_empty(),
        }
        for file in index.sessions.values().flat_map(|s| s.files.values()) {
            index.known.extend(file.ids.iter().map(|id| (*id, file.rank)));
        }
        index
    }

    pub fn encode(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec(&Stored { version: VERSION, sessions: &self.sessions })
    }

    /// Whether what is stored has changed since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// The transcripts of the wanted sessions, in the order to read them. Forgets the other sessions, and what
    /// was counted in files that are gone. After an error the list is not complete, and no file counts as gone.
    pub fn list(
        &mut self,
        projects: &[PathBuf],
        wanted: impl Fn(&str) -> bool,
    ) -> (Vec<Found>, Option<io::Error>) {
        self.recount(|id, _| !wanted(id));
        self.sessions.retain(|id, _| wanted(id));
        let (mut found, mut error) = (Vec::new(), None);
        for project in projects.iter().flat_map(|p| or_note(folders(p), &mut error)).collect::<Vec<_>>() {
            for entry in or_note(entries(&project), &mut error) {
                let path = entry.path();
                let session = path.file_stem().and_then(|s| s.to_str()).filter(|s| is_uuid(s) && wanted(s));
                if let Some(session) = session.filter(|_| is_transcript(&entry)) {
                    or_note(add_session(&path, session, &mut found), &mut error);
                }
            }
        }
        if error.is_none() {
            let there: HashSet<_> = found.iter().map(|f| (f.session.as_str(), f.rank.path)).collect();
            self.recount(|id, s| s.files.keys().any(|key| !there.contains(&(id, *key))));
            let sessions: HashSet<_> = found.iter().map(|f| f.session.as_str()).collect();
            self.sessions.retain(|id, _| sessions.contains(id.as_str()));
        }
        found.sort_by_key(|f| f.rank);
        (found, error)
    }

    /// Starts some sessions from nothing, and with them those that may take over their answers.
    fn recount(&mut self, which: impl Fn(&str, &Session) -> bool) {
        if !self.sessions.iter().any(|(id, s)| which(id, s)) {
            return;
        }
        self.changed = true;
        for (id, s) in &mut self.sessions {
            if s.copies || which(id, s) {
                for answer in std::mem::take(s).files.into_values().flat_map(|f| f.ids) {
                    self.known.remove(&answer);
                }
            }
        }
    }

    /// Reads what was added to a transcript. Another order than the one of the list only causes a restart for the
    /// answers that are in several files.
    pub fn read(&mut self, found: &Found) -> io::Result<Outcome> {
        let key = found.rank.path;
        let mut session = self.sessions.remove(&found.session).unwrap_or_default();
        let conflict = self.read_added(found, &mut session);
        let progress = session.files.entry(key).or_insert_with(|| Progress::new(found.rank));
        progress.unreadable = conflict.is_err();
        self.sessions.insert(found.session.clone(), session);
        let Some(other) = conflict? else { return Ok(Outcome::Done) };
        self.recount(|_, s| s.files.contains_key(&key) || s.files.contains_key(&other));
        Ok(Outcome::Restart)
    }

    /// Gives the key of a file that must be counted again, with this one: the other one that counted an answer of
    /// this one, or this one itself when it is not the file that was read before.
    fn read_added(&mut self, found: &Found, session: &mut Session) -> io::Result<Option<u64>> {
        // Asked for the file itself: a listing gives the size of a file in use as it was earlier.
        let meta = std::fs::metadata(&found.path)?;
        let (len, modified) = (meta.len(), nanos(meta.modified()));
        let key = found.rank.path;
        let known = session.files.get(&key);
        if known.is_some_and(|p| (p.len, p.modified, p.rank) == (len, modified, found.rank)) {
            return Ok(None);
        }
        let mut file = patiently(|| File::open(&found.path))?;
        self.opened += 1;
        if let Some(p) = known
            && (p.rank != found.rank || len < p.read || tail(&mut file, p.read)? != p.tail)
        {
            return Ok(Some(key));
        }
        self.changed = true;
        let mut progress = session.files.remove(&key).unwrap_or_else(|| Progress::new(found.rank));
        let conflict = self.read_lines(&mut file, len, session, &mut progress);
        // After an error, what was read stays counted, and the rest is read the next time.
        if conflict.is_ok() {
            (progress.len, progress.modified) = (len, modified);
        }
        // Without it, the file is taken for another one and counted again.
        progress.tail = tail(&mut file, progress.read).unwrap_or_default();
        session.files.insert(key, progress);
        conflict
    }

    fn read_lines(
        &mut self,
        file: &mut File,
        len: u64,
        session: &mut Session,
        progress: &mut Progress,
    ) -> io::Result<Option<u64>> {
        file.seek(SeekFrom::Start(progress.read))?;
        let mut lines = Lines::new(file.take(len - progress.read));
        while let Some((line, size)) = lines.next()? {
            let conflict = self.count(line, session, progress);
            if conflict.is_some() {
                return Ok(conflict);
            }
            progress.read += size;
        }
        Ok(None)
    }

    /// Gives the key of the file that counted this answer, when it belongs to this one.
    fn count(&mut self, line: &[u8], session: &mut Session, progress: &mut Progress) -> Option<u64> {
        let main = !progress.rank.side;
        let (entry, folder) = match transcript::read(line) {
            Ok(read) => read,
            Err(refusal) => {
                session.skipped = session.skipped.saturating_add(1);
                progress.unknown |= refusal == Refusal::UnknownShape;
                return None;
            }
        };
        // A subagent may work in another folder.
        if main && session.project.is_none() {
            session.project = folder;
        }
        let answer = match entry {
            Entry::Answer(answer) => answer,
            Entry::Compaction => {
                if main {
                    session.context = None;
                }
                return None;
            }
            Entry::Other => return None,
        };
        progress.unknown = false;
        let last = match progress.last.take() {
            Some(last) if last.id == answer.id => last,
            _ => {
                let row = match self.known.entry(answer.id) {
                    Slot::Vacant(slot) => {
                        slot.insert(progress.rank);
                        progress.ids.push(answer.id);
                        let row = session.row((self.day)(answer.at), answer.side, answer.model);
                        session.rows[row].sum.add(Sum { answers: 1, tokens: Tokens::default() });
                        Some(row)
                    }
                    Slot::Occupied(slot) if progress.rank < *slot.get() => return Some(slot.get().path),
                    Slot::Occupied(slot) => {
                        session.copies |= *slot.get() != progress.rank;
                        None
                    }
                };
                Last { id: answer.id, tokens: Tokens::default(), row }
            }
        };
        let tokens = last.tokens.largest(answer.tokens);
        // The place may come from a damaged file.
        if let Some(row) = last.row.and_then(|i| session.rows.get_mut(i)) {
            row.sum.tokens.add(tokens.minus(last.tokens));
        }
        if main && !answer.side {
            session.context = Some(tokens.context());
        }
        progress.last = Some(Last { tokens, ..last });
        None
    }

    /// Number of times that a transcript was opened.
    pub fn opened(&self) -> u64 {
        self.opened
    }

    /// Sessions without reliable figures, and lines skipped in all sessions.
    pub fn gaps(&self) -> (usize, u64) {
        let skipped = self.sessions.values().fold(0, |n: u64, s| n.saturating_add(s.skipped));
        (self.sessions.values().filter(|s| !s.is_reliable()).count(), skipped)
    }

    pub fn usage(&self, session: &str) -> Result<Usage, Missing> {
        let s = self.sessions.get(session).ok_or(Missing::NoTranscript)?;
        if s.files.values().any(|p| p.unreadable) {
            return Err(Missing::Unreadable);
        }
        if !s.is_reliable() {
            return Err(Missing::UnknownFormat);
        }
        let mut usage = Usage { context: s.context, skipped: s.skipped, ..Usage::default() };
        for row in &s.rows {
            let sum = if row.side { &mut usage.side } else { &mut usage.main };
            sum.add(row.sum);
        }
        // A new branch has a context, but no answer of its own yet.
        if usage.main.answers + usage.side.answers == 0 && usage.context.is_none() {
            return Err(Missing::NoAnswer);
        }
        usage.project.clone_from(&s.project);
        Ok(usage)
    }

    pub fn groups(&self, query: &Query) -> Vec<Group> {
        let period = query.from.unwrap_or(0)..=query.to.unwrap_or(u32::MAX);
        let mut groups = BTreeMap::<Option<String>, (Sum, Sum)>::new();
        for (id, session) in &self.sessions {
            for row in session.rows.iter().filter(|r| period.contains(&r.day)) {
                let key = match query.by {
                    By::Day => Some(date::name(row.day)),
                    By::Session => Some(id.clone()),
                    By::Project => session.project.clone(),
                    By::Model => Some(row.model.clone()),
                };
                let (main, side) = groups.entry(key).or_default();
                (if row.side { side } else { main }).add(row.sum);
            }
        }
        groups.into_iter().map(|(key, (main, side))| Group { key, main, side }).collect()
    }

    /// Day of the oldest answer.
    pub fn oldest(&self) -> Option<u32> {
        self.sessions.values().flat_map(|s| &s.rows).map(|r| r.day).min()
    }
}

/// Whether a session has a transcript in any project.
pub fn exists(projects: &Path, session: &str) -> bool {
    let name = format!("{session}.jsonl");
    // It becomes part of a path. Links are not followed, as in a list.
    let is_file = |p: &PathBuf| p.join(&name).symlink_metadata().is_ok_and(|m| m.is_file());
    is_uuid(session) && folders(projects).unwrap_or_default().iter().any(is_file)
}

/// A transcript and those of its subagents, as they are now. Nothing when it is gone.
pub fn files_of(path: &Path, session: &str) -> Vec<Found> {
    let mut found = Vec::new();
    // Without the subagents that cannot be listed: the next time may do.
    let _ = add_session(path, session, &mut found);
    found
}

/// Adds the transcript of a session, then those of its subagents.
fn add_session(path: &Path, session: &str, found: &mut Vec<Found>) -> io::Result<()> {
    let mut add = |path: PathBuf, side: bool, meta: &Metadata| {
        let (created, path_hash) = (nanos(meta.created()), hash(path.as_os_str().as_encoded_bytes()));
        let rank = Rank { side, created, path: path_hash };
        found.push(Found { path, session: session.to_owned(), rank });
    };
    match std::fs::metadata(path) {
        Ok(meta) => add(path.to_owned(), false, &meta),
        // Since it was listed.
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    }
    let mut folders = vec![path.with_extension("").join("subagents")];
    while let Some(folder) = folders.pop() {
        for entry in entries(&folder)? {
            // Part of the listing, so it costs nothing.
            let meta = entry.metadata()?;
            if meta.is_dir() {
                folders.push(entry.path());
            } else if is_transcript(&entry) {
                add(entry.path(), true, &meta);
            }
        }
    }
    Ok(())
}

/// Since 1970, or 0 when not known.
fn nanos(time: io::Result<SystemTime>) -> u64 {
    let since = time.ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok());
    since.map_or(0, |d| d.as_nanos() as u64)
}

/// Goes on without what failed.
fn or_note<T: Default>(result: io::Result<T>, error: &mut Option<io::Error>) -> T {
    result.unwrap_or_else(|e| {
        *error = Some(e);
        T::default()
    })
}

/// Links are not followed.
fn is_transcript(entry: &DirEntry) -> bool {
    entry.file_type().is_ok_and(|t| t.is_file()) && entry.path().extension().is_some_and(|e| e == "jsonl")
}

fn folders(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let folder = |e: DirEntry| e.file_type().is_ok_and(|t| t.is_dir()).then(|| e.path());
    Ok(entries(dir)?.into_iter().filter_map(folder).collect())
}

/// None when the folder does not exist.
pub(super) fn entries(dir: &Path) -> io::Result<Vec<DirEntry>> {
    match std::fs::read_dir(dir) {
        Ok(entries) => entries.collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Hash of the last bytes before a place in a file. Lines end alike, so there must be enough of them to
/// hold an identifier or a time.
fn tail(file: &mut File, end: u64) -> io::Result<u64> {
    let mut bytes = [0; 1024];
    let bytes = &mut bytes[..end.min(1024) as usize];
    file.seek(SeekFrom::Start(end - bytes.len() as u64))?;
    file.read_exact(bytes)?;
    Ok(hash(bytes))
}

struct Lines<R> {
    file: BufReader<R>,
    line: Vec<u8>,
}

impl<R: Read> Lines<R> {
    fn new(file: R) -> Self {
        Self { file: BufReader::with_capacity(256 << 10, file), line: Vec::new() }
    }

    /// The next line and its length in the file, or none when it is not finished. Of a line that is too
    /// long, only the start, which is refused like any damaged line.
    fn next(&mut self) -> io::Result<Option<(&[u8], u64)>> {
        self.line.clear();
        let mut size = 0;
        loop {
            let chunk = self.file.fill_buf()?;
            if chunk.is_empty() {
                return Ok(None);
            }
            let end = memchr(b'\n', chunk).map(|i| i + 1);
            let part = &chunk[..end.unwrap_or(chunk.len())];
            let len = part.len();
            self.line.extend_from_slice(&part[..len.min(LONGEST - self.line.len())]);
            self.file.consume(len);
            size += len as u64;
            if end.is_some() {
                return Ok(Some((&self.line, size)));
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::platform::uuid_v4;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/usage");
    /// 2026-01-01, the day of every made-up answer without another date.
    const DAY: u32 = 20_454;

    fn utc(ms: u64) -> u32 {
        (ms / 86_400_000) as u32
    }

    /// A `projects` folder of Claude Code, with one project.
    pub struct Projects(pub PathBuf);

    impl Projects {
        pub fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("orbit-usage-{}", uuid_v4()));
            std::fs::create_dir_all(dir.join("project")).unwrap();
            Self(dir)
        }

        pub fn path(&self, name: &str) -> PathBuf {
            self.0.join("project").join(format!("{name}.jsonl"))
        }

        pub fn write(&self, name: &str, text: &str) {
            let path = self.path(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        pub fn append(&self, name: &str, text: &str) {
            use io::Write;
            let mut file = std::fs::File::options().append(true).create(true).open(self.path(name)).unwrap();
            file.write_all(text.as_bytes()).unwrap();
        }
    }

    impl Drop for Projects {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Identifier of a session.
    pub fn id(n: u32) -> String {
        format!("{n:08}-0000-4000-8000-000000000000")
    }

    /// A line of an answer with 1 input token.
    pub fn answer(id: &str, output: u64) -> String {
        r#"{"type":"assistant","timestamp":"2026-01-01T10:00:00.000Z","cwd":"C:\\PRIVATE\\orbit","#.to_owned()
            + &format!(
                r#""message":{{"id":"{id}","model":"claude-opus-5-6","content":"PRIVATE","usage":{{"input_tokens":1,"#
            )
            + &format!(
                r#""output_tokens":{output},"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}}}}}"#
            )
            + "\n"
    }

    fn side(line: &str) -> String {
        line.replace(r#""type""#, r#""isSidechain":true,"type""#)
    }

    /// Reads all that is new, as the thread does.
    fn update(index: &mut Index, projects: &Path) {
        update_some(index, projects, |_| true);
    }

    fn update_some(index: &mut Index, projects: &Path, wanted: impl Fn(&str) -> bool) {
        for _ in 0..20 {
            let (todo, error) = index.list(&[projects.to_owned()], &wanted);
            assert!(error.is_none());
            if !todo.iter().any(|f| index.read(f).unwrap() == Outcome::Restart) {
                return;
            }
        }
        panic!("it never ends");
    }

    fn count(projects: &Path) -> Index {
        let mut index = Index::new(utc);
        update(&mut index, projects);
        index
    }

    /// Everything that can be asked, for some sessions.
    fn everything(index: &Index) -> impl PartialEq + fmt::Debug + use<> {
        let groups = [By::Day, By::Session, By::Project, By::Model].map(|b| by(index, b));
        ((0..6).map(|n| index.usage(&id(n))).collect::<Vec<_>>(), groups, index.oldest(), index.gaps())
    }

    fn set_modified(path: &Path, seconds: u64) {
        let time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
        std::fs::File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
    }

    fn by(index: &Index, by: By) -> Vec<Group> {
        index.groups(&Query { by, from: None, to: None })
    }

    fn sum(answers: u64, tokens: [u64; 4]) -> Sum {
        Sum { answers, tokens: tokens.into() }
    }

    fn output(index: &Index) -> u64 {
        by(index, By::Model).iter().map(|g| g.main.tokens.output + g.side.tokens.output).sum()
    }

    fn restarted(index: &Index) -> Index {
        Index::decode(&index.encode().unwrap(), utc)
    }

    #[test]
    fn totals_equal_the_count_made_by_hand() {
        let index = count(Path::new(FIXTURES));
        let (main, side) = (sum(4, [46, 290, 17_200, 2_200]), sum(2, [9, 90, 100, 700]));
        let want = |key: &str| vec![Group { key: Some(key.into()), main, side }];
        assert_eq!(by(&index, By::Model), want("claude-opus-5-6"));
        assert_eq!(by(&index, By::Project), want("folder"));
        assert_eq!(by(&index, By::Day), want("2026-01-01"));
        assert_eq!(index.oldest(), Some(DAY));
    }

    #[test]
    fn a_transcript_read_in_two_parts_gives_the_same_count() {
        let session = "11111111-1111-4111-8111-111111111111";
        let whole = std::fs::read(format!("{FIXTURES}/C--made-up-project/{session}.jsonl")).unwrap();
        let projects = Projects::new();
        let path = projects.path(session);
        std::fs::write(&path, &whole).unwrap();
        let want = count(&projects.0).usage(session);
        assert_eq!(want.as_ref().unwrap().main, sum(3, [37, 230, 11_000, 2_100]));
        for cut in (0..whole.len()).step_by(61) {
            std::fs::write(&path, &whole[..cut]).unwrap();
            let mut index = count(&projects.0);
            index = restarted(&index);
            std::fs::write(&path, &whole).unwrap();
            update(&mut index, &projects.0);
            assert_eq!(index.usage(session), want, "cut at {cut}");
        }
    }

    #[test]
    fn a_restart_opens_only_what_changed() {
        let projects = Projects::new();
        projects.write(&id(1), &(answer("a", 1) + "{\"type\":\"assi"));
        projects.write(&id(2), &answer("b", 2));
        projects.write(&format!("{}/subagents/agent-1", id(2)), &side(&answer("c", 4)));
        let first = count(&projects.0);
        assert_eq!((first.opened(), output(&first)), (3, 7));
        let mut second = restarted(&first);
        update(&mut second, &projects.0);
        assert_eq!((second.opened(), output(&second)), (0, 7));
        projects.append(&id(2), &answer("d", 8));
        update(&mut second, &projects.0);
        assert_eq!((second.opened(), output(&second)), (1, 15));
    }

    #[test]
    fn a_file_that_was_written_again_is_counted_again() {
        let projects = Projects::new();
        let sub = format!("{}/subagents/agent-1", id(1));
        for new in [
            answer("c", 100),
            answer("c", 100) + &answer("d", 200) + &answer("e", 400),
            // As long as before.
            answer("c", 1) + &answer("d", 2),
            String::new(),
        ] {
            projects.write(&id(1), &(answer("a", 1) + &answer("b", 2)));
            projects.write(&sub, &side(&answer("s", 1000)));
            let mut index = restarted(&count(&projects.0));
            projects.write(&id(1), &new);
            // The time of the file may not change within one tick of the clock.
            set_modified(&projects.path(&id(1)), 1);
            update(&mut index, &projects.0);
            assert_eq!(index.usage(&id(1)), count(&projects.0).usage(&id(1)));
            assert_eq!(by(&index, By::Model)[0].side, sum(1, [1, 1000, 0, 0]));
        }
    }

    #[test]
    fn counts_go_with_their_transcript_and_copies_take_over() {
        let projects = Projects::new();
        projects.write(&id(1), &(answer("a", 1) + &answer("b", 2)));
        std::thread::sleep(std::time::Duration::from_millis(30));
        projects.write(&id(2), &(answer("a", 1) + &answer("c", 4)));
        let mut index = restarted(&count(&projects.0));
        assert_eq!(index.usage(&id(2)).unwrap().main.tokens.output, 4);
        std::fs::remove_file(projects.path(&id(1))).unwrap();
        update(&mut index, &projects.0);
        assert_eq!(index.usage(&id(1)), Err(Missing::NoTranscript));
        assert_eq!(index.usage(&id(2)).unwrap().main.tokens.output, 5);
    }

    #[test]
    fn a_folder_that_cannot_be_listed_forgets_nothing_and_does_not_stop_the_others() {
        let projects = Projects::new();
        projects.write(&id(1), &answer("a", 1));
        projects.write(&id(2), &answer("b", 2));
        let mut index = count(&projects.0);
        std::fs::remove_file(projects.path(&id(1))).unwrap();
        projects.append(&id(2), &answer("c", 4));
        // A file is not a folder.
        let (found, error) = index.list(&[projects.path(&id(2)), projects.0.clone()], |_| true);
        assert!(error.is_some());
        found.iter().for_each(|f| assert_eq!(index.read(f).unwrap(), Outcome::Done));
        assert_eq!(output(&index), 7);
    }

    #[test]
    fn a_transcript_in_use_by_another_program_is_not_available_until_it_can_be_read() {
        use std::os::windows::fs::OpenOptionsExt;
        let projects = Projects::new();
        projects.write(&id(1), &answer("a", 1));
        let (found, _) = Index::new(utc).list(std::slice::from_ref(&projects.0), |_| true);
        let mut index = Index::new(utc);
        let alone = std::fs::File::options().read(true).share_mode(0).open(projects.path(&id(1))).unwrap();
        assert!(index.read(&found[0]).is_err());
        assert_eq!((index.usage(&id(1)), index.gaps()), (Err(Missing::Unreadable), (1, 0)));
        drop(alone);
        update(&mut index, &projects.0);
        assert_eq!((index.usage(&id(1)).unwrap().main.answers, index.gaps()), (1, (0, 0)));
    }

    #[test]
    fn an_error_in_the_file_of_a_subagent_is_not_hidden_by_what_is_read_after_it() {
        use std::os::windows::fs::OpenOptionsExt;
        let projects = Projects::new();
        let sub = format!("{}/subagents/agent-1", id(1));
        projects.write(&id(1), &answer("a", 1));
        projects.write(&sub, &side(&answer("b", 2)));
        let (found, _) = Index::new(utc).list(std::slice::from_ref(&projects.0), |_| true);
        let alone = std::fs::File::options().read(true).share_mode(0).open(projects.path(&sub)).unwrap();
        for order in [[0, 1], [1, 0]] {
            let mut index = Index::new(utc);
            assert_eq!(order.map(|i| index.read(&found[i]).is_err()), order.map(|i| i == 1));
            assert_eq!(index.usage(&id(1)), Err(Missing::Unreadable));
        }
        drop(alone);
    }

    #[test]
    fn what_was_read_before_an_error_counts_once() {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{LockFile, UnlockFile};
        let projects = Projects::new();
        // Much longer than what is read at once.
        let text: String = (0..6000).map(|n| answer(&format!("m{n}"), 1)).collect();
        projects.write(&id(1), &text);
        let file = std::fs::File::options().read(true).write(true).open(projects.path(&id(1))).unwrap();
        let (handle, end) = (file.as_raw_handle(), text.len() as u32 - 100);
        // SAFETY: the handle is open until the end of this test.
        assert_ne!(unsafe { LockFile(handle, end, 0, 50, 0) }, 0);
        let (found, _) = Index::new(utc).list(std::slice::from_ref(&projects.0), |_| true);
        let mut index = Index::new(utc);
        assert!(index.read(&found[0]).is_err());
        assert_eq!(index.usage(&id(1)), Err(Missing::Unreadable));
        let read = by(&index, By::Model)[0].main.answers;
        assert!((1000..6000).contains(&read), "{read}");
        // SAFETY: as above.
        assert_ne!(unsafe { UnlockFile(handle, end, 0, 50, 0) }, 0);
        update(&mut index, &projects.0);
        assert_eq!(index.usage(&id(1)).unwrap().main, sum(6000, [6000, 6000, 0, 0]));
    }

    #[test]
    fn a_shared_answer_counts_in_the_oldest_file_in_any_order_of_reading() {
        let projects = Projects::new();
        projects.write(&id(2), &(answer("a", 1) + &answer("b", 2)));
        std::thread::sleep(std::time::Duration::from_millis(30));
        projects.write(&id(1), &(answer("a", 1) + &answer("c", 4)));
        let want = everything(&count(&projects.0));
        let mut index = Index::new(utc);
        update_some(&mut index, &projects.0, |s| s == id(1));
        assert_eq!(output(&index), 5);
        update(&mut index, &projects.0);
        assert_eq!(everything(&index), want);
        assert_eq!(index.usage(&id(1)).unwrap().main.tokens.output, 4);
    }

    #[test]
    fn only_a_change_must_be_saved() {
        let projects = Projects::new();
        let mut index = Index::new(utc);
        assert!(!index.take_changed());
        projects.write(&id(1), &answer("a", 1));
        projects.write(&id(2), &answer("b", 2));
        update(&mut index, &projects.0);
        assert!(index.take_changed() && !index.take_changed());
        update(&mut index, &projects.0);
        assert!(!index.take_changed());
        std::fs::remove_file(projects.path(&id(1))).unwrap();
        update(&mut index, &projects.0);
        assert!(index.take_changed());
        update_some(&mut index, &projects.0, |_| false);
        assert!(index.take_changed());
        // What cannot be used must not stay on the disk.
        assert!(!Index::decode(b"", utc).take_changed());
        assert!(Index::decode(b"{}", utc).take_changed());
        assert!(!Index::decode(&index.encode().unwrap(), utc).take_changed());
    }

    /// Every answer has its own figures, day and model, so that a wrong owner shows.
    fn random_answer(n: u64) -> String {
        answer(&format!("m{n}"), 1 << (n % 40))
            .replace("2026-01-01", &format!("2026-01-0{}", 1 + n % 3))
            .replace("opus-5-6", ["opus-5-6", "sonnet-5-6"][n as usize % 2])
            .replace("orbit", ["orbit", "site"][n as usize / 2 % 2])
    }

    #[test]
    fn any_order_of_changes_ends_like_a_new_count() {
        let projects = Projects::new();
        let names: Vec<_> =
            (0..4).map(id).chain((0..2).map(|n| format!("{}/subagents/agent-1", id(n)))).collect();
        for n in 0..2 {
            std::fs::create_dir_all(projects.0.join("project").join(id(n)).join("subagents")).unwrap();
        }
        let mut index = Index::new(utc);
        let mut state = 7u64;
        let mut random = |n: u64| {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) % n
        };
        let (mut wanted, mut most, mut shared) = (15, 0, 0);
        for step in 0..400 {
            let name = &names[random(6) as usize];
            let mut changed = name;
            let old = std::fs::read_to_string(projects.path(name)).unwrap_or_default();
            let action = random(14);
            match action {
                0 => drop(std::fs::remove_file(projects.path(name))),
                1 => projects.write(name, &old[..random(old.len() as u64 + 1) as usize]),
                2 => {
                    changed = &names[random(6) as usize];
                    projects.write(changed, &old);
                }
                3 => projects.append(name, "{\"type\":\"assistant\",\"half"),
                4 => index = restarted(&index),
                5 => wanted = random(16),
                6 => projects.append(name, "{\"type\":\"system\",\"subtype\":\"compact_boundary\"}\n"),
                7 => projects.append(name, &random_answer(1).replace("output_tokens", "tokens_out")),
                _ if name.contains("subagents") => projects.append(name, &side(&random_answer(random(60)))),
                _ => projects.append(name, &random_answer(random(60))),
            }
            // Two changes within one tick of the clock would look like none.
            if projects.path(changed).exists() {
                set_modified(&projects.path(changed), step);
            }
            let is_wanted = |s: &str| (0..4).any(|n| wanted >> n & 1 == 1 && s == id(n));
            // Some files alone and in any order, as when the shown sessions are read. Files that are gone and
            // sessions that are not wanted any more are for the list.
            if action > 5 {
                for _ in 0..3 {
                    let session = id(random(4) as u32);
                    if is_wanted(&session) {
                        files_of(&projects.path(&session), &session)
                            .iter()
                            .rev()
                            .for_each(|f| _ = index.read(f).unwrap());
                    }
                }
            }
            update_some(&mut index, &projects.0, is_wanted);
            let mut fresh = Index::new(utc);
            update_some(&mut fresh, &projects.0, is_wanted);
            assert_eq!(everything(&index), everything(&fresh), "after step {step}");
            most = most.max(by(&index, By::Model).iter().map(|g| g.main.answers + g.side.answers).sum());
            shared += index.sessions.values().filter(|s| s.copies).count();
        }
        assert!(most > 10 && shared > 50, "{most} {shared}");
    }

    #[test]
    fn a_line_with_larger_figures_replaces_the_former_one_also_after_a_restart() {
        let projects = Projects::new();
        projects.write(&id(1), &answer("a", 3));
        let mut index = restarted(&count(&projects.0));
        projects.append(&id(1), &(answer("a", 120) + &answer("a", 5)));
        update(&mut index, &projects.0);
        let usage = index.usage(&id(1)).unwrap();
        assert_eq!((usage.main, usage.context), (sum(1, [1, 120, 0, 0]), Some(121)));
    }

    #[test]
    fn an_answer_in_both_chains_counts_for_the_main_one() {
        let projects = Projects::new();
        projects.write(&format!("{}/subagents/agent-1", id(1)), &side(&answer("a", 1)));
        projects.write(&id(1), &answer("a", 1));
        let usage = count(&projects.0).usage(&id(1)).unwrap();
        assert_eq!((usage.main.answers, usage.side.answers), (1, 0));
    }

    #[test]
    fn the_stored_file_holds_no_text_and_no_path() {
        let stored = String::from_utf8(count(Path::new(FIXTURES)).encode().unwrap()).unwrap();
        assert!(
            stored.contains("claude-opus-5-6") && stored.contains("11111111-1111-4111-8111-111111111111")
        );
        for private in ["PRIVATE", "made-up", "jsonl", "agent", "msg_", "req_", "toolu", "\\", "/"] {
            assert!(!stored.contains(private), "{private} in {stored}");
        }
    }

    #[test]
    fn a_stored_file_that_cannot_be_used_only_causes_a_new_count() {
        let want = count(Path::new(FIXTURES));
        assert_ne!(by(&want, By::Session), []);
        let stored = want.encode().unwrap();
        let other_version = String::from_utf8(stored.clone()).unwrap().replacen(":1,", ":2,", 1);
        for bytes in [b"".as_slice(), &stored[..stored.len() / 2], other_version.as_bytes()] {
            let mut index = Index::decode(bytes, utc);
            assert_eq!(by(&index, By::Model), []);
            update(&mut index, Path::new(FIXTURES));
            assert_eq!(by(&index, By::Session), by(&want, By::Session));
        }
    }

    #[test]
    fn the_context_is_the_last_answer_of_the_main_chain() {
        let projects = Projects::new();
        let mut index = Index::new(utc);
        let boundary = "{\"type\":\"system\",\"subtype\":\"compact_boundary\"}\n";
        for (added, context) in [
            (answer("a", 10), Some(11)),
            (side(&answer("b", 500)), Some(11)),
            (boundary.into(), None),
            (side(&answer("c", 500)), None),
            (answer("d", 3), Some(4)),
        ] {
            projects.append(&id(1), &added);
            update(&mut index, &projects.0);
            index = restarted(&index);
            assert_eq!(index.usage(&id(1)).unwrap().context, context, "after {added}");
        }
        // Copied answers count once, but they are in the context of both sessions.
        projects.write(&id(2), &answer("d", 3));
        update(&mut index, &projects.0);
        assert_eq!(by(&index, By::Day)[0].main.answers, 2);
        assert_eq!(index.usage(&id(2)).unwrap().context, Some(4));
    }

    #[test]
    fn a_session_whose_newest_answers_are_refused_is_not_available() {
        let projects = Projects::new();
        let changed = answer("b", 1).replace("output_tokens", "tokens_out");
        let mut index = Index::new(utc);
        for (added, want) in [
            ("{\"type\":\"user\"}\n".to_owned(), Err(Missing::NoAnswer)),
            (answer("a", 1), Ok(0)),
            (changed, Err(Missing::UnknownFormat)),
            (answer("c", 1), Ok(1)),
            ("not JSON\n".to_owned(), Ok(2)),
        ] {
            projects.append(&id(1), &added);
            update(&mut index, &projects.0);
            index = restarted(&index);
            assert_eq!(index.usage(&id(1)).map(|u| u.skipped), want, "after {added}");
        }
        assert_eq!(index.usage(&id(9)), Err(Missing::NoTranscript));
    }

    #[test]
    fn a_line_too_long_is_skipped_without_the_next_one() {
        let projects = Projects::new();
        let long = "x".repeat(LONGEST + 1);
        projects.write(&id(1), &format!("{}{long}\n{}", answer("a", 1), answer("b", 2)));
        let usage = count(&projects.0).usage(&id(1)).unwrap();
        assert_eq!((usage.main, usage.skipped), (sum(2, [2, 3, 0, 0]), 1));
    }

    #[test]
    fn groups_follow_the_day_the_session_and_the_period() {
        let projects = Projects::new();
        let next = answer("b", 2).replace("2026-01-01", "2026-01-02").replace("orbit", "site");
        projects.write(&id(1), &answer("a", 1));
        projects.write(&id(2), &next);
        let index = count(&projects.0);
        let keys = |by, from, to| -> Vec<_> {
            index.groups(&Query { by, from, to }).into_iter().filter_map(|g| g.key).collect()
        };
        assert_eq!(keys(By::Day, None, None), ["2026-01-01", "2026-01-02"]);
        assert_eq!(keys(By::Project, None, None), ["orbit", "site"]);
        assert_eq!(keys(By::Session, Some(DAY + 1), None), [id(2)]);
        assert_eq!(keys(By::Session, None, Some(DAY)), [id(1)]);
        assert_eq!(keys(By::Session, Some(DAY + 2), None), [""; 0]);
    }

    #[test]
    fn only_wanted_sessions_are_read_and_kept() {
        let projects = Projects::new();
        projects.write(&id(1), &answer("a", 1));
        projects.write(&id(2), &answer("b", 2));
        projects.write("notes", &answer("c", 4));
        let mut index = Index::new(utc);
        update_some(&mut index, &projects.0, |_| false);
        assert_eq!((index.opened(), output(&index)), (0, 0));
        update_some(&mut index, &projects.0, |s| s == id(2));
        assert_eq!((index.opened(), output(&index)), (1, 2));
        update_some(&mut index, &projects.0, |s| s == id(1));
        assert_eq!((index.opened(), output(&index)), (2, 1));
        assert!(!String::from_utf8(index.encode().unwrap()).unwrap().contains(&id(2)));
        // Also when nothing can be listed.
        assert!(index.list(&[projects.path(&id(1))], |_| false).1.is_some());
        assert_eq!(output(&index), 0);
    }

    #[test]
    fn the_files_of_one_session_are_found_in_any_project() {
        let projects = Projects::new();
        projects.write(&format!("../another/{}", id(1)), "");
        projects.write(&format!("../another/{}/subagents/deep/agent-1", id(1)), "");
        projects.write(&id(2), "");
        assert!(exists(&projects.0, &id(1)));
        let found = files_of(&projects.path(&format!("../another/{}", id(1))), &id(1));
        assert_eq!(found.iter().map(Found::is_main).collect::<Vec<_>>(), [true, false]);
        assert!(found.iter().all(|f| f.session == id(1)));
        assert_eq!(files_of(&projects.path(&id(3)), &id(3)), []);
        assert!(!exists(&projects.0, &id(3)));
        projects.write("notes", "");
        assert!(!exists(&projects.0, "notes"));
    }
}
