//! User preferences.

mod shortcuts;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use crate::app::canvas::peek::PeekKey;
use crate::model::Kind;
use crate::persist::{Saved, Step};
pub use shortcuts::{Action, Context, Owner, Shortcut};

/// Windows paths ignore case, and separators may be mixed or trailing.
fn same_folder(a: &Path, b: &Path) -> bool {
    let key = |p: &Path| p.components().collect::<PathBuf>().to_string_lossy().to_lowercase();
    key(a) == key(b)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub font_size: f32,
    pub font_family: Option<String>,
    pub scrollback: usize,
    pub zoom_sensitivity: f32,
    pub reduced_motion: bool,
    pub snapping: bool,
    pub show_grid: bool,
    pub show_minimap: bool,
    pub notify_actions: bool,
    pub notify_finished: bool,
    pub terminal_clipboard: bool,
    pub git_dirty: bool,
    pub claude_path: Option<String>,
    pub default_kind: Kind,
    /// Reopen every session when Orbit starts. Off: sessions wait for an explicit click.
    pub reopen_sessions: bool,
    #[serde(deserialize_with = "shortcuts::known_actions")]
    pub shortcuts: BTreeMap<Action, String>,
    /// Project folders offered in the new terminal dialog, in the order they were added.
    pub favorites: Vec<PathBuf>,
    #[serde(flatten)]
    pub blocks: Blocks,
}

/// Preferences that features declare in their own modules, one line each. A block needs a default
/// for every value, `#[serde(default)]`, and must accept any value it can read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Blocks {
    // Flattened because 0.1 wrote its value among the general ones. A new block has its own name.
    #[serde(flatten)]
    pub load: crate::app::chrome::monitor::LoadBar,
    pub readable: crate::geometry::Readable,
    pub inspector: crate::app::inspector::Preferences,
    pub launch: crate::launch::Limits,
    pub peek: crate::app::canvas::peek::Preferences,
    pub timeline: crate::timeline::Preferences,
}

impl Saved for Settings {
    const FILE: &'static str = "settings.json";
    const STEPS: &'static [Step] = &[];

    fn sanitize(mut self) -> Self {
        let clean = |v: f32, d: f32, lo, hi| if v.is_finite() { v.clamp(lo, hi) } else { d };
        self.font_size = clean(self.font_size, 14.0, 8.0, 28.0);
        self.zoom_sensitivity = clean(self.zoom_sensitivity, 1.0, 0.2, 4.0);
        self.scrollback = self.scrollback.clamp(100, 50_000);
        self.shortcuts.retain(|_, s| s.is_empty() || Shortcut::parse(s).is_some());
        self.favorites.retain(|d| d.is_absolute());
        self
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            font_size: 14.0,
            font_family: None,
            scrollback: 3000,
            zoom_sensitivity: 1.0,
            reduced_motion: false,
            snapping: true,
            show_grid: true,
            show_minimap: true,
            notify_actions: true,
            notify_finished: true,
            terminal_clipboard: true,
            git_dirty: false,
            claude_path: None,
            default_kind: Kind::Claude,
            reopen_sessions: false,
            shortcuts: BTreeMap::new(),
            favorites: Vec::new(),
            blocks: Blocks::default(),
        }
    }
}

impl Settings {
    pub fn is_favorite(&self, dir: &Path) -> bool {
        self.favorites.iter().any(|f| same_folder(f, dir))
    }

    /// Adds `dir` to the favorites, or removes it when it is already one.
    pub fn toggle_favorite(&mut self, dir: &Path) {
        if self.is_favorite(dir) {
            self.favorites.retain(|f| !same_folder(f, dir));
        } else {
            // Collecting the components drops trailing and mixed separators.
            self.favorites.push(dir.components().collect());
        }
    }

    /// Folder name, preceded by its parent when another favorite has the same name.
    pub fn favorite_label(&self, dir: &Path) -> String {
        let Some(name) = dir.file_name() else { return dir.display().to_string() };
        let twin = |f: &&PathBuf| f.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name));
        let parent = dir.parent().and_then(Path::file_name);
        match parent.filter(|_| self.favorites.iter().filter(twin).count() > 1) {
            Some(p) => Path::new(p).join(name).display().to_string(),
            None => name.to_string_lossy().into_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorites_ignore_path_spelling_and_tell_twins_apart() {
        let mut s = Settings::default();
        s.toggle_favorite(Path::new(r"C:\client\api\"));
        assert!(s.is_favorite(Path::new("c:/Client/API")));
        assert_eq!(s.favorite_label(&s.favorites[0]), "api");
        s.toggle_favorite(Path::new(r"C:\perso\api"));
        assert_eq!(s.favorite_label(&s.favorites[0]), r"client\api");
        assert_eq!(s.favorite_label(Path::new(r"C:\")), r"C:\");
        s.toggle_favorite(Path::new("c:/client/api"));
        assert_eq!(s.favorites, [PathBuf::from(r"C:\perso\api")]);
    }
}
