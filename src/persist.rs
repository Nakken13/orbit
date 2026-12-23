//! Versioned JSON persistence with atomic replacement.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Orbit's data directory: `ORBIT_DATA_DIR`, else `%APPDATA%\Orbit`.
pub fn data_dir() -> PathBuf {
    std::env::var_os("ORBIT_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Orbit")))
        .unwrap_or_else(|| std::env::temp_dir().join("Orbit"))
}

/// Replaces `path` so that a crash leaves either the old or the new content, never a mix.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", std::process::id()));
    let tmp = PathBuf::from(tmp);
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        // On Windows this maps to MoveFileEx with REPLACE_EXISTING.
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[derive(Serialize, Deserialize)]
struct Envelope<T> {
    version: u32,
    data: T,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Loaded<T> {
    Missing,
    Ok(T),
    /// The file was unreadable. It was preserved under the returned name.
    Recovered(PathBuf),
    /// Written by a newer Orbit. It is left untouched and must not be overwritten.
    TooNew(u32),
}

pub fn encode<T: Serialize>(version: u32, data: &T) -> io::Result<Vec<u8>> {
    Ok(serde_json::to_vec_pretty(&Envelope { version, data })?)
}

pub fn save<T: Serialize>(path: &Path, version: u32, data: &T) -> io::Result<()> {
    write_atomic(path, &encode(version, data)?)
}

/// Loads a document, upgrading older versions step by step with `migrate(from, value)`.
pub fn load<T: DeserializeOwned>(
    path: &Path,
    version: u32,
    migrate: impl Fn(u32, serde_json::Value) -> Option<serde_json::Value>,
) -> Loaded<T> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(_) => return Loaded::Missing,
    };
    let parsed = serde_json::from_slice::<Envelope<serde_json::Value>>(&bytes).ok();
    if let Some(e) = &parsed
        && e.version > version
    {
        return Loaded::TooNew(e.version);
    }
    let data = parsed.and_then(|e| {
        (e.version..version).try_fold(e.data, |value, from| migrate(from, value))
    });
    match data.and_then(|d| serde_json::from_value(d).ok()) {
        Some(d) => Loaded::Ok(d),
        None => {
            let backup = path.with_extension(format!("corrupt-{}.json", crate::platform::filetime_now()));
            let _ = std::fs::rename(path, &backup);
            Loaded::Recovered(backup)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        std::env::temp_dir().join(format!("orbit-persist-{}", crate::platform::uuid_v4()))
    }

    #[test]
    fn saves_replace_atomically() {
        let dir = temp();
        let file = dir.join("a.json");
        save(&file, 1, &vec![1, 2]).unwrap();
        save(&file, 1, &vec![3]).unwrap();
        assert_eq!(load::<Vec<i32>>(&file, 1, |_, v| Some(v)), Loaded::Ok(vec![3]));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no temporary files left");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn migrates_and_refuses_newer_files() {
        let dir = temp();
        let file = dir.join("a.json");
        save(&file, 1, &5).unwrap();
        let up = |from: u32, v: serde_json::Value| Some(serde_json::json!(v.as_i64()? * 10 + i64::from(from)));
        assert_eq!(load::<i64>(&file, 3, up), Loaded::Ok(512));
        save(&file, 9, &5).unwrap();
        assert_eq!(load::<i64>(&file, 3, up), Loaded::TooNew(9));
        assert!(file.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn corrupted_files_are_kept_aside() {
        let dir = temp();
        let file = dir.join("a.json");
        write_atomic(&file, b"{ not json").unwrap();
        let Loaded::Recovered(backup) = load::<i64>(&file, 1, |_, v| Some(v)) else { panic!() };
        assert_eq!(std::fs::read(backup).unwrap(), b"{ not json");
        assert_eq!(load::<i64>(&file, 1, |_, v| Some(v)), Loaded::Missing);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
