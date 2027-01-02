//! What the user needs to choose which terminals to reopen: when each was last used, its last state, and
//! the choice made last time.
//!
//! Names of states and times only.
//!
//! Also what tells that Orbit did not close: a marker that is there while it runs, with the processes of its
//! terminals, and a note of where it stopped after an internal error. Neither holds anything from a terminal.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::{fs, io};

use serde::{Deserialize, Serialize};

use crate::model::{Kind, Session};
use crate::persist::{self, Saved, Step};
use crate::platform::process;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LastState {
    Running,
    Exited,
    Ready,
    Working,
    Permission,
    Question,
    Finished,
    Idle,
    Limited,
    Error,
    /// Also any state that only a newer Orbit knows.
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Last {
    /// Milliseconds since 1970, UTC. A clock set back can put it in the future.
    pub used: u64,
    pub state: LastState,
}

/// Kept in a file of its own: it changes much more often than the workspaces, and losing it loses no work.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    last: BTreeMap<String, Last>,
    chosen: BTreeSet<String>,
}

impl Saved for Memory {
    const FILE: &'static str = "reopen.json";
    const STEPS: &'static [Step] = &[];
}

impl Memory {
    pub fn last(&self, id: &str) -> Option<Last> {
        self.last.get(id).copied()
    }

    /// Tells whether this is news. A change of state counts as a use.
    pub fn saw(&mut self, id: &str, state: LastState, now: u64) -> bool {
        if self.last.get(id).is_some_and(|l| l.state == state) {
            return false;
        }
        self.last.insert(id.to_owned(), Last { used: now, state });
        true
    }

    /// The user is in this terminal, or it was just started.
    pub fn used(&mut self, id: &str, now: u64) {
        if let Some(l) = self.last.get_mut(id) {
            l.used = now;
        }
    }

    pub fn is_chosen(&self, id: &str) -> bool {
        self.chosen.contains(id)
    }

    /// Remembers which of the offered sessions were picked. The choice about any other stays.
    pub fn choose<'a>(&mut self, offered: impl IntoIterator<Item = &'a str>, picked: &HashSet<String>) {
        for id in offered {
            if picked.contains(id) {
                self.chosen.insert(id.to_owned());
            } else {
                self.chosen.remove(id);
            }
        }
    }

    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.last.retain(|id, _| keep(id));
        self.chosen.retain(|id| keep(id));
    }
}

/// Milliseconds since 1970, UTC.
pub fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub const MARKER: &str = "running.json";

/// A process, by a number that Windows reuses and the time it started, which tells two of them apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Process {
    pub pid: u32,
    pub started: u64,
}

impl Process {
    /// `None` when no process with this number runs.
    pub fn running(pid: u32) -> Option<Self> {
        process::started(pid).map(|started| Self { pid, started })
    }

    pub fn own() -> Self {
        let pid = std::process::id();
        Self::running(pid).unwrap_or(Self { pid, started: 0 })
    }

    pub fn is_running(self) -> bool {
        Self::running(self.pid) == Some(self)
    }
}

/// A terminal that runs, with every process that was in it at its last change.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Running {
    pub id: String,
    pub processes: Vec<Process>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Marker {
    pub orbit: Process,
    pub sessions: Vec<Running>,
}

/// How the Orbit that used this folder before ended.
#[derive(Debug, PartialEq)]
pub enum Before {
    Closed,
    /// It has not: it still runs.
    Open,
    Stopped(Stopped),
}

#[derive(Debug, Default, PartialEq)]
pub struct Stopped {
    /// Sessions that were running.
    pub sessions: Vec<String>,
    /// Those of them with processes that still run.
    pub leftovers: Vec<Running>,
}

pub fn before(dir: &Path) -> Before {
    let Ok(bytes) = persist::patiently(|| fs::read(dir.join(MARKER))) else { return Before::Closed };
    // A cut marker still says that Orbit did not close.
    let marker: Marker = serde_json::from_slice(&bytes).unwrap_or_default();
    if marker.orbit.is_running() {
        return Before::Open;
    }
    let left = |r: &Running| {
        let processes: Vec<_> = r.processes.iter().copied().filter(|p| p.is_running()).collect();
        (!processes.is_empty()).then(|| Running { id: r.id.clone(), processes })
    };
    Before::Stopped(Stopped {
        leftovers: marker.sessions.iter().filter_map(left).collect(),
        sessions: marker.sessions.into_iter().map(|r| r.id).collect(),
    })
}

/// Writes the marker, with the sessions that run and the numbers of their processes, and those of a run
/// before that the user has not decided about: another stop must not forget them.
pub fn mark(
    dir: &Path,
    orbit: Process,
    running: &[(String, Vec<u32>)],
    undecided: &[Running],
) -> io::Result<()> {
    let sessions = running
        .iter()
        .map(|(id, pids)| {
            let processes = pids.iter().filter_map(|pid| Process::running(*pid)).collect();
            Running { id: id.clone(), processes }
        })
        .chain(undecided.iter().cloned())
        .collect();
    persist::write_atomic(&dir.join(MARKER), &serde_json::to_vec(&Marker { orbit, sessions })?)
}

/// Orbit closes.
pub fn unmark(dir: &Path) -> io::Result<()> {
    persist::patiently(|| fs::remove_file(dir.join(MARKER)))
}

fn note_name(orbit: Process) -> String {
    format!("crash-{}-{}.txt", orbit.pid, orbit.started)
}

/// The version and the place in the code. Not the message of the error, which may quote a terminal.
pub fn write_note(dir: &Path, orbit: Process, place: Option<&str>) -> io::Result<PathBuf> {
    let path = dir.join(note_name(orbit));
    let text = format!(
        "Orbit {} stopped after an internal error.\nPlace in the code: {}\n",
        env!("CARGO_PKG_VERSION"),
        place.unwrap_or("unknown")
    );
    fs::write(&path, text)?;
    Ok(path)
}

/// The newest note that the user was not told about yet. Each is told once, whatever became of the marker:
/// a stop can come before it is written.
pub fn new_note(dir: &Path) -> Option<PathBuf> {
    let mut newest = None;
    for file in fs::read_dir(dir).ok()?.flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        let Some(stem) = name.strip_prefix("crash-").and_then(|n| n.strip_suffix(".txt")) else { continue };
        if stem.ends_with("-told") {
            continue;
        }
        let told = dir.join(format!("crash-{stem}-told.txt"));
        if fs::rename(file.path(), &told).is_ok() {
            let written = fs::metadata(&told).and_then(|m| m.modified()).ok();
            newest = newest.max(Some((written, told)));
        }
    }
    newest.map(|n| n.1)
}

/// Writes a note on this computer when an internal error stops Orbit. Nothing is sent.
pub fn note_crashes(dir: PathBuf) {
    let orbit = Process::own();
    let next = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let place = info.location().map(|l| format!("{}:{}:{}", short(l.file()), l.line(), l.column()));
        let _ = write_note(&dir, orbit, place.as_deref());
        next(info);
    }));
}

/// A file of a library comes with a path of the computer that built Orbit: only its end is kept.
fn short(file: &str) -> String {
    let path = Path::new(file);
    if !path.has_root() {
        return file.to_owned();
    }
    let mut last: Vec<_> = path.components().rev().take(3).collect();
    last.reverse();
    last.iter().collect::<PathBuf>().display().to_string()
}

/// What starting a stopped session again gives. Never the program of last time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// A new Claude Code with the conversation that is known.
    Resume,
    /// A new Claude Code with a new conversation.
    New,
    Shell,
    /// A shell that runs its startup command again.
    Command,
    Program,
}

impl Way {
    pub fn of(s: &Session) -> Self {
        match s.kind {
            Kind::Claude if s.conversation.is_some() => Self::Resume,
            Kind::Claude => Self::New,
            Kind::PowerShell | Kind::Cmd if s.startup.as_deref().is_some_and(|c| !c.trim().is_empty()) => {
                Self::Command
            }
            Kind::PowerShell | Kind::Cmd => Self::Shell,
            Kind::Custom { .. } => Self::Program,
        }
    }
}

/// Sessions of one folder.
#[derive(Debug, PartialEq)]
pub struct Project<'a> {
    /// `None` for the sessions without a folder.
    pub name: Option<String>,
    pub sessions: Vec<&'a Session>,
}

/// By folder, the most recently used first, in the list and in each project.
pub fn projects<'a>(sessions: impl IntoIterator<Item = &'a Session>, memory: &Memory) -> Vec<Project<'a>> {
    let mut folders: BTreeMap<Option<String>, Vec<&Session>> = BTreeMap::new();
    for s in sessions {
        folders.entry(s.cwd.as_deref().map(key)).or_default().push(s);
    }
    let recent = |s: &Session| Reverse(memory.last(&s.id).map(|l| l.used));
    for all in folders.values_mut() {
        all.sort_by_cached_key(|s| (recent(s), s.name.to_lowercase(), s.id.clone()));
    }
    let short = |f: &Path| f.file_name().map(|n| n.to_string_lossy().into_owned());
    let names: Vec<_> = folders.values().filter_map(|all| short(all[0].cwd.as_deref()?)).collect();
    let label = |folder: &Path| {
        let Some(name) = short(folder) else { return folder.display().to_string() };
        let twins = names.iter().filter(|n| n.to_lowercase() == name.to_lowercase()).count() > 1;
        match folder.parent().and_then(short).filter(|_| twins) {
            Some(parent) => format!(r"{parent}\{name}"),
            None => name,
        }
    };
    let mut all: Vec<_> = folders
        .into_values()
        .map(|sessions| Project { name: sessions[0].cwd.as_deref().map(label), sessions })
        .collect();
    all.sort_by_cached_key(|p| (p.name.is_none(), recent(p.sessions[0]), p.name.clone()));
    all
}

/// Windows paths ignore case, and separators may be mixed or trailing.
fn key(folder: &Path) -> String {
    folder.components().collect::<PathBuf>().to_string_lossy().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Rect;

    fn session(name: &str, folder: Option<&str>) -> Session {
        let rect = Rect::new(0.0, 0.0, 400.0, 300.0);
        Session { id: name.into(), ..Session::new(name, Kind::Cmd, folder.map(PathBuf::from), rect) }
    }

    #[test]
    fn a_marker_that_was_cut_still_tells_of_a_stop() {
        let dir = std::env::temp_dir().join(format!("orbit-marker-{}", crate::platform::uuid_v4()));
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(before(&dir), Before::Closed);
        fs::write(dir.join(MARKER), "{ cut").unwrap();
        assert_eq!(before(&dir), Before::Stopped(Stopped::default()));
        mark(&dir, Process::own(), &[], &[]).unwrap();
        assert_eq!(before(&dir), Before::Open);
        unmark(&dir).unwrap();
        assert_eq!(before(&dir), Before::Closed);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_place_in_the_code_has_no_path_of_the_computer_that_built_it() {
        assert_eq!(short(r"src\app\chrome\notices.rs"), r"src\app\chrome\notices.rs");
        let built = r"C:\Users\someone\.cargo\registry\src\index\egui-0.38.0\src\context.rs";
        assert_eq!(short(built), r"egui-0.38.0\src\context.rs");
    }

    #[test]
    fn only_a_change_of_state_is_news() {
        let mut m = Memory::default();
        assert!(m.saw("a", LastState::Working, 10));
        assert!(!m.saw("a", LastState::Working, 20));
        assert_eq!(m.last("a"), Some(Last { used: 10, state: LastState::Working }));
        m.used("a", 30);
        assert_eq!(m.last("a").unwrap().used, 30);
        assert!(m.saw("a", LastState::Finished, 40));
        assert_eq!(m.last("a"), Some(Last { used: 40, state: LastState::Finished }));
        m.used("never ran", 50);
        assert_eq!(m.last("never ran"), None);
    }

    #[test]
    fn a_choice_replaces_the_last_one_only_for_what_was_offered() {
        let mut m = Memory::default();
        let picked = |ids: &[&str]| ids.iter().map(|i| (*i).to_owned()).collect::<HashSet<_>>();
        m.choose(["a", "b", "c"], &picked(&["a", "b"]));
        m.choose(["b", "c"], &picked(&["c"]));
        assert_eq!(["a", "b", "c"].map(|i| m.is_chosen(i)), [true, false, true]);
        m.retain(|id| id != "a");
        assert!(!m.is_chosen("a") && m.is_chosen("c"));
    }

    #[test]
    fn a_state_of_a_newer_orbit_is_unknown_and_loses_nothing_else() {
        let text =
            r#"{"last":{"a":{"used":5,"state":"dreaming"},"b":{"used":6,"state":"finished"}},"new":1}"#;
        let m: Memory = serde_json::from_str(text).unwrap();
        assert_eq!(m.last("a"), Some(Last { used: 5, state: LastState::Unknown }));
        assert_eq!(m.last("b"), Some(Last { used: 6, state: LastState::Finished }));
    }

    #[test]
    fn a_conversation_is_resumed_only_when_it_is_known() {
        let of = |kind: Kind, conversation: Option<&str>| {
            Way::of(&Session { kind, conversation: conversation.map(Into::into), ..session("s", None) })
        };
        assert_eq!(of(Kind::Claude, Some("known")), Way::Resume);
        assert_eq!(of(Kind::Claude, None), Way::New);
        assert_eq!(of(Kind::PowerShell, Some("left from another kind")), Way::Shell);
        assert_eq!(of(Kind::Custom { program: "npm".into(), args: vec![] }, None), Way::Program);
    }

    #[test]
    fn projects_are_folders_and_the_last_used_comes_first() {
        let all = [
            session("old", Some(r"C:\client\api")),
            session("never", Some(r"C:\client\api")),
            session("other", Some(r"C:\perso\API")),
            session("new", Some("c:/Client/api/")),
            session("root", Some(r"C:\")),
            session("loose", None),
        ];
        let mut m = Memory::default();
        for (id, at) in [("old", 1), ("other", 5), ("new", 9), ("loose", 99)] {
            m.saw(id, LastState::Running, at);
        }
        let list: Vec<_> = projects(&all, &m)
            .into_iter()
            .map(|p| (p.name, p.sessions.iter().map(|s| s.name.as_str()).collect::<Vec<_>>()))
            .collect();
        let named = |n: &str| Some(n.to_owned());
        assert_eq!(
            list,
            [
                (named(r"Client\api"), vec!["new", "old", "never"]),
                (named(r"perso\API"), vec!["other"]),
                (named(r"C:\"), vec!["root"]),
                (None, vec!["loose"]),
            ]
        );
    }
}
