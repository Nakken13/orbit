//! Templates: the terminals, groups and objects of a workspace, to be opened again elsewhere.

mod file;

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Group, Kind, Session, Workspace};
use crate::geometry::Rect;
use crate::objects::{Content, Object, Text};
use crate::platform::uuid_v4;
pub use file::{Imported, MAX_FILE};

/// What a template takes from a workspace besides terminals and groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keep {
    pub objects: bool,
    pub folders: bool,
    /// With the effort.
    pub models: bool,
    /// With the prompts.
    pub instructions: bool,
}

impl Default for Keep {
    fn default() -> Self {
        Self { objects: true, folders: true, models: true, instructions: true }
    }
}

impl Keep {
    fn all(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Template {
    pub name: String,
    pub sessions: Vec<Session>,
    pub groups: Vec<Group>,
    #[serde(default)]
    pub objects: Vec<Object>,
    /// The same choice counts when it is updated.
    #[serde(default, skip_serializing_if = "Keep::all")]
    pub keep: Keep,
}

/// What a base folder does for a template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Folders {
    /// Nothing: there is no folder to choose, or they have nothing in common.
    Fixed,
    /// It takes the place of this one, which holds all of them.
    Under(PathBuf),
    /// It is needed: the template does not say where it belongs.
    Asked,
}

/// The folder that holds all of these. A drive or a share alone is none.
fn common<'a>(mut dirs: impl Iterator<Item = &'a PathBuf>) -> Option<PathBuf> {
    // One folder has one name here, whatever the letters its path is written in.
    let same = |a: &Component, b: &Component| {
        a.as_os_str().to_string_lossy().to_lowercase() == b.as_os_str().to_string_lossy().to_lowercase()
    };
    let mut root: Vec<Component> = dirs.next()?.components().collect();
    for dir in dirs {
        let shared = root.iter().zip(dir.components()).take_while(|(a, b)| same(a, b)).count();
        root.truncate(shared);
    }
    let holds = root.iter().any(|c| matches!(c, Component::Normal(_)));
    holds.then(|| root.into_iter().collect())
}

/// What comes after the first `skip` parts of a folder, below another one.
fn moved(dir: &Path, skip: usize, base: &Path) -> PathBuf {
    let mut to = base.to_owned();
    to.extend(dir.components().skip(skip).filter(|c| matches!(c, Component::Normal(_))));
    to
}

impl Template {
    /// Launch configurations and layout, without conversations or environment.
    pub fn capture(name: impl Into<String>, w: &Workspace) -> Self {
        Self::capture_only(name, w, Keep::default())
    }

    pub fn capture_only(name: impl Into<String>, w: &Workspace, keep: Keep) -> Self {
        let strip = |s: &Session| Session {
            conversation: None,
            env: BTreeMap::new(),
            cwd: s.cwd.clone().filter(|_| keep.folders),
            model: s.model.clone().filter(|_| keep.models),
            effort: s.effort.clone().filter(|_| keep.models),
            instructions: s.instructions.clone().filter(|_| keep.instructions),
            prompt: s.prompt.clone().filter(|_| keep.instructions),
            ..s.clone()
        };
        let group = |g: &Group| Group { dir: g.dir.clone().filter(|_| keep.folders), ..g.clone() };
        Self {
            name: name.into(),
            sessions: w.sessions.iter().map(strip).collect(),
            groups: w.groups.iter().map(group).collect(),
            objects: if keep.objects { w.objects.clone() } else { Vec::new() },
            keep,
        }
    }

    fn dirs(&self) -> impl Iterator<Item = &PathBuf> {
        let groups = self.groups.iter().filter_map(|g| g.dir.as_ref());
        self.sessions.iter().filter_map(|s| s.cwd.as_ref()).chain(groups)
    }

    /// No folder is known: they were left out, and all terminals go to the base folder.
    fn homeless(&self) -> bool {
        self.dirs().next().is_none()
    }

    pub fn folders(&self) -> Folders {
        if self.homeless() {
            return if self.sessions.is_empty() { Folders::Fixed } else { Folders::Asked };
        }
        if self.dirs().any(|d| d.is_relative()) {
            return Folders::Asked;
        }
        common(self.dirs()).map_or(Folders::Fixed, Folders::Under)
    }

    /// Gives the folder that a saved one becomes in this base folder.
    fn mover<'a>(&self, base: &'a Path) -> impl Fn(&PathBuf) -> PathBuf + use<'a> {
        let folders = self.folders();
        move |dir| match &folders {
            Folders::Under(root) => moved(dir, root.components().count(), base),
            Folders::Asked if dir.is_relative() => moved(dir, 0, base),
            _ => dir.clone(),
        }
    }

    /// Folder of each terminal in this base folder.
    pub fn folders_in(&self, base: &Path) -> Vec<Option<PathBuf>> {
        let (to, homeless) = (self.mover(base), self.homeless());
        let dir = |s: &Session| s.cwd.as_ref().map(&to).or_else(|| homeless.then(|| base.to_owned()));
        self.sessions.iter().map(dir).collect()
    }

    /// Every folder that is used in this base folder, also by a group, once each.
    pub fn used_in(&self, base: &Path) -> Vec<PathBuf> {
        let groups = self.groups.iter().filter_map(|g| g.dir.as_ref()).map(self.mover(base));
        let mut all: Vec<PathBuf> = Vec::new();
        for dir in self.folders_in(base).into_iter().flatten().chain(groups) {
            if !all.contains(&dir) {
                all.push(dir);
            }
        }
        all
    }

    /// New workspace with fresh identities and the folders as saved. Nothing is started.
    pub fn instantiate(&self) -> Workspace {
        let mut w = Workspace::new(self.name.clone());
        let ids: BTreeMap<&str, String> = self.groups.iter().map(|g| (g.id.as_str(), uuid_v4())).collect();
        w.groups =
            self.groups.iter().map(|g| Group { id: ids[g.id.as_str()].clone(), ..g.clone() }).collect();
        let group = |old: &Option<String>| old.as_deref().and_then(|g| ids.get(g).cloned());
        w.sessions = self
            .sessions
            .iter()
            .map(|s| Session { group: group(&s.group), order: s.order, ..s.duplicate() })
            .collect();
        w.objects = self.objects.iter().map(|o| Object { group: group(&o.group), ..o.duplicate() }).collect();
        w
    }

    /// The same in another base folder.
    pub fn open_in(&self, base: &Path) -> Workspace {
        let mut w = self.instantiate();
        let to = self.mover(base);
        for (s, dir) in w.sessions.iter_mut().zip(self.folders_in(base)) {
            s.cwd = dir;
        }
        for g in &mut w.groups {
            g.dir = g.dir.as_ref().map(&to);
        }
        w
    }

    /// The one that comes with Orbit.
    pub fn example() -> Self {
        const NAME: &str = "Project team";
        const ROLES: [(&str, &str); 5] = [
            (
                "Architecture",
                "Decide the structure and write the decisions down. Leave the code to the others.",
            ),
            ("Backend", "Work on the server and its data. Agree on every interface with Frontend first."),
            ("Frontend", "Work on what the user sees. Agree on every interface with Backend first."),
            ("Testing", "Write and run tests for the work of the others. Report problems, do not fix them."),
            ("Integration", "Bring finished work together, run all checks and keep the project working."),
        ];
        const NOTE: &str = "Project team\n\nOne terminal per role. The instructions of each one are in the \
            inspector, for you to insert.\n\nChange this note into the plan of your project.";
        let (wide, high, gap) = (760.0, 480.0, 24.0);
        let at =
            |i: usize| Rect::new((i % 3) as f64 * (wide + gap), (i / 3) as f64 * (high + gap), wide, high);
        let mut w = Workspace::new(NAME);
        for (i, (role, text)) in ROLES.into_iter().enumerate() {
            let mut s = Session::new(role, Kind::Claude, None, at(i));
            (s.role, s.instructions) = (Some(role.into()), Some(text.into()));
            w.sessions.push(s);
        }
        if let Some(text) = Text::new(NOTE) {
            w.add_object(Object::new(Content::Text(text.into()), at(ROLES.len())));
        }
        Self::capture(NAME, &w)
    }
}

#[cfg(test)]
mod tests;
