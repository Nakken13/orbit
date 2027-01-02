//! Versioned JSON persistence with atomic replacement, upgrades and backups.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_json::value::RawValue;

/// Orbit's data directory: `ORBIT_DATA_DIR`, else `%APPDATA%\Orbit`.
pub fn data_dir() -> PathBuf {
    std::env::var_os("ORBIT_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Orbit")))
        .unwrap_or_else(|| std::env::temp_dir().join("Orbit"))
}

/// Replaces `path` so that a crash leaves either the old or the new content, never a mix.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    replace(path, |tmp| {
        let mut f = File::create(tmp)?;
        checkpoint();
        f.write_all(bytes)?;
        f.sync_all()
    })
}

/// Copies a file with its modification time, under the same guarantee as [`write_atomic`].
fn copy_atomic(from: &Path, to: &Path) -> io::Result<()> {
    replace(to, |tmp| {
        std::fs::copy(from, tmp)?;
        checkpoint();
        File::options().write(true).open(tmp)?.sync_all()
    })
}

fn replace(path: &Path, fill: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", std::process::id()));
    let tmp = PathBuf::from(tmp);
    checkpoint();
    // On Windows the rename maps to MoveFileEx with REPLACE_EXISTING.
    let result = fill(&tmp).and_then(|()| {
        checkpoint();
        std::fs::rename(&tmp, path)
    });
    checkpoint();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// The file that a copy was meant for, when a crash left one while [`write_atomic`] ran.
pub(crate) fn leftover_of(name: &str) -> Option<&str> {
    Some(name.strip_suffix(".tmp")?.rsplit_once('.')?.0)
}

/// Marks the moments between two changes on disk, where tests stop the program.
fn checkpoint() {
    #[cfg(test)]
    tests::checkpoint();
}

/// Upgrades the data of one version to the next. `None` when the data is not what it should be.
pub type Step = fn(Value) -> Option<Value>;

/// A document with its own file in the data directory.
pub trait Saved: Serialize + DeserializeOwned {
    const FILE: &'static str;
    /// The first step upgrades version 1 to 2, the next one 2 to 3. Released steps never change.
    const STEPS: &'static [Step];
    /// Follows from the steps, so the version cannot change without one.
    const VERSION: u32 = 1 + Self::STEPS.len() as u32;

    /// Makes any well formed content safe to use. Applied to everything that is loaded.
    fn sanitize(self) -> Self {
        self
    }
}

#[derive(Serialize, Deserialize)]
struct Envelope<T> {
    version: u32,
    data: T,
}

#[derive(Debug, PartialEq)]
pub enum Loaded<T> {
    Missing,
    Ok(T),
    /// The file is damaged and still in place. This is the newest good backup.
    Damaged(Backup<T>),
    /// The file was damaged, without any good backup. It was preserved under the returned name.
    Recovered(PathBuf),
    /// Written by a newer Orbit. It is left untouched and must not be overwritten.
    TooNew(u32),
    /// The file is there but cannot be used now, for this reason. It must not be overwritten.
    Unreadable(String),
}

#[derive(Debug, PartialEq)]
pub struct Backup<T> {
    pub data: T,
    /// When this content was written.
    pub saved: SystemTime,
    pub path: PathBuf,
}

pub fn encode<T: Saved>(data: &T) -> io::Result<Vec<u8>> {
    Ok(serde_json::to_vec_pretty(&Envelope { version: T::VERSION, data })?)
}

enum Content<T> {
    Good(u32, T),
    Damaged,
    /// Well formed and of an older version, but a step refused it: our mistake, not damage.
    NotUpgraded(u32),
    TooNew(u32),
}

fn decode<T: Saved>(bytes: &[u8]) -> Content<T> {
    let Ok(e) = serde_json::from_slice::<Envelope<&RawValue>>(bytes) else { return Content::Damaged };
    if e.version > T::VERSION {
        return Content::TooNew(e.version);
    }
    if e.version == T::VERSION {
        // Read from the text itself: a tree of values would reorder and round what is kept as is.
        return serde_json::from_str(e.data.get()).map_or(Content::Damaged, |d| Content::Good(e.version, d));
    }
    let Some(done) = e.version.checked_sub(1) else { return Content::Damaged };
    let Ok(data) = serde_json::from_str::<Value>(e.data.get()) else { return Content::Damaged };
    let data = T::STEPS[done as usize..].iter().try_fold(data, |value, step| step(value));
    match data.and_then(|d| serde_json::from_value(d).ok()) {
        Some(d) => Content::Good(e.version, d),
        None => Content::NotUpgraded(e.version),
    }
}

fn read(path: &Path) -> io::Result<Vec<u8>> {
    patiently(|| std::fs::read(path))
}

/// Waits up to 0.6 s for a program that holds a file, such as an antivirus or a backup tool.
pub(crate) fn patiently<T>(mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    // Windows gives the first one when a file that is held would be replaced.
    const ACCESS_DENIED: i32 = 5;
    const SHARING_VIOLATION: i32 = 32;
    for wait in [10, 20, 40, 80, 160, 320] {
        match f() {
            Err(e) if matches!(e.raw_os_error(), Some(ACCESS_DENIED | SHARING_VIOLATION)) => {
                std::thread::sleep(Duration::from_millis(wait));
            }
            done => return done,
        }
    }
    f()
}

/// Number of earlier saves kept beside each file.
const BACKUPS: u32 = 3;

fn backup_path(path: &Path, n: u32) -> PathBuf {
    path.with_extension(format!("bak{n}.json"))
}

/// Name that no later save reuses.
fn stamped(path: &Path, what: &str) -> PathBuf {
    path.with_extension(format!("{what}-{}.json", crate::platform::filetime_now()))
}

/// `Err` with the path of a copy that cannot be used now but may be good later.
fn backup<T: Saved>(path: &Path, n: u32) -> Result<Option<Backup<T>>, PathBuf> {
    let path = backup_path(path, n);
    let saved = std::fs::metadata(&path).and_then(|m| m.modified());
    match read(&path).map(|b| decode::<T>(&b)) {
        Ok(Content::Good(_, data)) => {
            let saved = saved.unwrap_or(SystemTime::UNIX_EPOCH);
            Ok(Some(Backup { data: data.sanitize(), saved, path }))
        }
        Ok(Content::Damaged) => Ok(None),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) | Ok(Content::NotUpgraded(_) | Content::TooNew(_)) => Err(path),
    }
}

/// `Err` when there is no good backup but one that may be good later.
fn newest_backup<T: Saved>(path: &Path) -> Result<Option<Backup<T>>, String> {
    let mut doubt = None;
    for n in 1..=BACKUPS {
        match backup(path, n) {
            Ok(Some(b)) => return Ok(Some(b)),
            Ok(None) => {}
            Err(copy) => {
                let name = copy.file_name().unwrap_or_default().to_string_lossy().into_owned();
                doubt.get_or_insert(format!("it is damaged and its copy {name} cannot be used now"));
            }
        }
    }
    doubt.map_or(Ok(None), Err)
}

/// Every earlier save that can be read now, the newest first.
pub fn backups<T: Saved>(dir: &Path) -> Vec<Backup<T>> {
    let path = dir.join(T::FILE);
    (1..=BACKUPS).filter_map(|n| backup(&path, n).ok().flatten()).collect()
}

/// Loads a document, upgrading older versions step by step in memory.
pub fn load<T: Saved>(dir: &Path) -> Loaded<T> {
    let path = dir.join(T::FILE);
    let bytes = match read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Loaded::Missing,
        Err(e) => return Loaded::Unreadable(e.to_string()),
    };
    match decode::<T>(&bytes) {
        Content::Good(_, d) => Loaded::Ok(d.sanitize()),
        Content::TooNew(v) => Loaded::TooNew(v),
        Content::NotUpgraded(v) => Loaded::Unreadable(format!("its version {v} data could not be upgraded")),
        Content::Damaged => {
            match newest_backup(&path) {
                Ok(Some(b)) => return Loaded::Damaged(b),
                Ok(None) => {}
                Err(why) => return Loaded::Unreadable(why),
            }
            let aside = stamped(&path, "corrupt");
            match std::fs::rename(&path, &aside) {
                Ok(()) => Loaded::Recovered(aside),
                Err(e) => Loaded::Unreadable(format!("it is damaged and could not be set aside: {e}")),
            }
        }
    }
}

/// Writes one document. The first change of a session keeps a copy of what it replaces.
pub struct Writer {
    pub file: &'static str,
    path: PathBuf,
    keep: fn(&Path, &[u8]) -> io::Result<()>,
    last: Vec<u8>,
    kept: bool,
}

impl Writer {
    pub fn new<T: Saved>(dir: &Path) -> Self {
        Self { file: T::FILE, path: dir.join(T::FILE), keep: keep::<T>, last: Vec::new(), kept: false }
    }

    pub fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.last == bytes {
            return Ok(());
        }
        if !self.kept {
            match read(&self.path) {
                Ok(old) if old == bytes => {
                    self.last = old;
                    return Ok(());
                }
                Ok(old) => (self.keep)(&self.path, &old)?,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
            self.kept = true;
        }
        write_atomic(&self.path, bytes)?;
        self.last = bytes.to_vec();
        Ok(())
    }

    /// Copies a backup that the user declined to a name that later saves do not rotate out.
    pub fn keep_declined(&self, backup: &Path) -> io::Result<()> {
        copy_atomic(backup, &stamped(&self.path, "kept"))
    }
}

/// Copies the current file before it is replaced. An error means that it must stay.
fn keep<T: Saved>(path: &Path, old: &[u8]) -> io::Result<()> {
    match decode::<T>(old) {
        Content::TooNew(_) => Err(io::Error::other("it was saved by a newer Orbit")),
        Content::NotUpgraded(_) => Err(io::Error::other("its older data could not be upgraded")),
        Content::Damaged => copy_atomic(path, &stamped(path, "corrupt")),
        Content::Good(version, _) => {
            if version < T::VERSION {
                keep_original(path, version, old)?;
            }
            // Losing a backup is better than refusing to save.
            let _ = rotate(path, old);
            Ok(())
        }
    }
}

/// `workspaces.v1.json`, or a name with the time when another file already has that one.
fn keep_original(path: &Path, version: u32, old: &[u8]) -> io::Result<()> {
    let to = path.with_extension(format!("v{version}.json"));
    match std::fs::read(&to) {
        Ok(kept) if kept == old => Ok(()),
        Ok(_) => copy_atomic(path, &stamped(path, &format!("v{version}"))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => copy_atomic(path, &to),
        Err(e) => Err(e),
    }
}

fn rotate(path: &Path, old: &[u8]) -> io::Result<()> {
    let newest = backup_path(path, 1);
    if std::fs::read(&newest).is_ok_and(|b| b == old) {
        return Ok(());
    }
    // Moves only what is in the way: a rotation cut short leaves a gap.
    let gap = (1..BACKUPS).find(|n| !backup_path(path, *n).exists()).unwrap_or(BACKUPS);
    for n in (1..gap).rev() {
        checkpoint();
        std::fs::rename(backup_path(path, n), backup_path(path, n + 1))?;
    }
    copy_atomic(path, &newest)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use super::*;

    thread_local! {
        static STOP_IN: Cell<Option<u32>> = const { Cell::new(None) };
    }

    /// Unwinding skips every cleanup of the storage code, as the end of the process would.
    pub fn checkpoint() {
        if let Some(n) = STOP_IN.get() {
            STOP_IN.set(n.checked_sub(1));
            if n == 0 {
                std::panic::resume_unwind(Box::new("stopped"));
            }
        }
    }

    /// Runs `f` once per checkpoint, stopped there, on a directory made by `setup`.
    fn stopped_everywhere(setup: impl Fn(&Path), f: impl Fn(&Path), check: impl Fn(&Path, u32)) -> u32 {
        for n in 0.. {
            let dir = temp();
            setup(&dir);
            STOP_IN.set(Some(n));
            let finished = catch_unwind(AssertUnwindSafe(|| f(&dir))).is_ok();
            STOP_IN.set(None);
            check(&dir, n);
            std::fs::remove_dir_all(dir).unwrap();
            if finished {
                return n;
            }
        }
        unreachable!()
    }

    #[test]
    fn a_copy_left_by_a_crash_is_recognised() {
        let left = Cell::new(0);
        stopped_everywhere(
            |_| {},
            |dir| write_atomic(&dir.join("2027-01.jsonl"), b"{}").unwrap(),
            |dir, n| {
                std::fs::create_dir_all(dir).unwrap();
                for file in std::fs::read_dir(dir).unwrap() {
                    let name = file.unwrap().file_name().into_string().unwrap();
                    if name != "2027-01.jsonl" {
                        assert_eq!(leftover_of(&name), Some("2027-01.jsonl"), "stop {n}: {name}");
                        left.set(left.get() + 1);
                    }
                }
            },
        );
        assert!(left.get() > 0);
        assert_eq!(leftover_of("2027-01.jsonl"), None);
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Old(i64);
    impl Saved for Old {
        const FILE: &'static str = "a.json";
        const STEPS: &'static [Step] = &[];
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct New(i64);
    impl Saved for New {
        const FILE: &'static str = "a.json";
        const STEPS: &'static [Step] = &[|v| Some(Value::from(v.as_i64()? * 10))];
    }

    fn temp() -> PathBuf {
        std::env::temp_dir().join(format!("orbit-persist-{}", crate::platform::uuid_v4()))
    }

    fn save<T: Saved>(dir: &Path, data: &T) {
        Writer::new::<T>(dir).write(&encode(data).unwrap()).unwrap();
    }

    fn v1_with_backups(dir: &Path) {
        for i in 1..=5 {
            save(dir, &Old(i));
        }
    }

    #[test]
    fn saves_replace_atomically() {
        let dir = temp();
        let mut w = Writer::new::<Old>(&dir);
        w.write(&encode(&Old(1)).unwrap()).unwrap();
        w.write(&encode(&Old(2)).unwrap()).unwrap();
        assert_eq!(load(&dir), Loaded::Ok(Old(2)));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no temporary files left");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn versions_outside_the_known_range_are_not_data() {
        let dir = temp();
        write_atomic(&dir.join("a.json"), br#"{"version":0,"data":5}"#).unwrap();
        assert!(matches!(load::<New>(&dir), Loaded::Recovered(_)));
        write_atomic(&dir.join("a.json"), br#"{"version":3,"data":5}"#).unwrap();
        assert_eq!(load::<New>(&dir), Loaded::TooNew(3));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn corrupted_files_without_a_backup_are_kept_aside() {
        let dir = temp();
        write_atomic(&dir.join("a.json"), b"{ not json").unwrap();
        let Loaded::Recovered(aside) = load::<Old>(&dir) else { panic!() };
        assert_eq!(std::fs::read(aside).unwrap(), b"{ not json");
        assert_eq!(load::<Old>(&dir), Loaded::Missing);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_upgrade_stopped_anywhere_loses_nothing() {
        let original = encode(&Old(5)).unwrap();
        let points = stopped_everywhere(
            v1_with_backups,
            |dir| save(dir, &New(50)),
            |dir, n| {
                // The old value upgrades to the new one, so both files give the same document.
                assert_eq!(load(dir), Loaded::Ok(New(50)), "stop {n}");
                let file = std::fs::read(dir.join("a.json")).unwrap();
                if file != original {
                    assert_eq!(std::fs::read(dir.join("a.v1.json")).unwrap(), original, "stop {n}");
                }
                assert!(newest_backup::<New>(&dir.join("a.json")).unwrap().is_some(), "stop {n}");
                // The next start finishes the work.
                save(dir, &New(51));
                assert_eq!(load(dir), Loaded::Ok(New(51)), "stop {n}");
                assert_eq!(std::fs::read(dir.join("a.v1.json")).unwrap(), original, "stop {n}");
            },
        );
        // Three files are written and two backups move.
        assert_eq!(points, 3 * 4 + 2);
    }

    #[test]
    fn replacing_a_damaged_file_stopped_anywhere_keeps_it_and_its_backup() {
        let points = stopped_everywhere(
            |dir| {
                v1_with_backups(dir);
                std::fs::write(dir.join("a.json"), "{ cut").unwrap();
            },
            |dir| save(dir, &Old(4)),
            |dir, n| match load(dir) {
                Loaded::Damaged(b) => assert_eq!(b.data, Old(4), "stop {n}"),
                other => {
                    assert_eq!(other, Loaded::Ok(Old(4)), "stop {n}");
                    let aside = std::fs::read_dir(dir).unwrap().flatten().any(|e| {
                        e.file_name().to_string_lossy().starts_with("a.corrupt-")
                            && std::fs::read(e.path()).unwrap() == b"{ cut"
                    });
                    assert!(aside, "stop {n}");
                }
            },
        );
        assert_eq!(points, 2 * 4);
    }
}
