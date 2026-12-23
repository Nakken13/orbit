//! Opens saved files of every state a user can have, through the storage code and the real window.
//! Uses its own data directories and never starts Claude Code.

mod files;
mod objects;
mod window;

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use orbit::persist::{self, Saved, Writer};

pub const WORKSPACES: &str = include_str!("workspaces.v1.json");
pub const SETTINGS: &str = include_str!("settings.v1.json");

/// Data directory removed at the end of the test.
pub struct Dir(pub PathBuf);

impl Dir {
    #[expect(clippy::new_without_default)]
    pub fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("orbit-persistence-{}", orbit::platform::uuid_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    pub fn write(&self, name: &str, text: impl AsRef<[u8]>) {
        std::fs::write(self.path(name), text).unwrap();
    }
    pub fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap()
    }
    /// Content of the file whose name starts with `prefix` and ends with a time.
    pub fn read_starting(&self, prefix: &str) -> Option<String> {
        self.names().into_iter().find(|n| n.starts_with(prefix)).map(|n| self.read(&n))
    }
    pub fn set_modified(&self, name: &str, time: SystemTime) {
        std::fs::File::options().write(true).open(self.path(name)).unwrap().set_modified(time).unwrap();
    }
    /// Sorted file names, without folders.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(&self.0)
            .unwrap()
            .flatten()
            .filter(|e| e.path().is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn save<T: Saved>(dir: &Dir, value: &T) {
    Writer::new::<T>(&dir.0).write(&persist::encode(value).unwrap()).unwrap();
}

/// Keeps a file open so that nobody else can read, replace or delete it.
pub fn lock(path: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).share_mode(0).open(path).unwrap()
}
