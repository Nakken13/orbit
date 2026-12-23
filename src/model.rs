//! Persistent workspace document. Holds launch configuration and layout, never terminal content.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::geometry::{Camera, Rect, bounds};
use crate::platform::uuid_v4;

pub const VERSION: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Claude,
    PowerShell,
    Cmd,
    /// Another local program: an executable and its arguments, never a shell string.
    Custom {
        program: String,
        args: Vec<String>,
    },
}

impl Kind {
    pub fn label(&self) -> &str {
        match self {
            Self::Claude => "Claude Code",
            Self::PowerShell => "PowerShell",
            Self::Cmd => "Command Prompt",
            Self::Custom { program, .. } => program,
        }
    }
    pub fn is_claude(&self) -> bool {
        *self == Self::Claude
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: Kind,
    #[serde(default)]
    pub cwd: Option<PathBuf>,
    /// Command typed once after a shell starts. Explicit configuration, not recorded input.
    #[serde(default)]
    pub startup: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    /// Claude conversation reported by Claude itself, once it contains a turn.
    #[serde(default)]
    pub conversation: Option<String>,
    pub rect: Rect,
    #[serde(default)]
    pub group: Option<String>,
    /// Environment overrides can hold secrets, so they live in memory only.
    #[serde(skip)]
    pub env: BTreeMap<String, String>,
}

impl Session {
    pub fn new(name: impl Into<String>, kind: Kind, cwd: Option<PathBuf>, rect: Rect) -> Self {
        Self {
            id: uuid_v4(),
            name: name.into(),
            kind,
            cwd,
            startup: None,
            model: None,
            effort: None,
            conversation: None,
            rect,
            group: None,
            env: BTreeMap::new(),
        }
    }

    /// Same launch configuration under a new identity, without the conversation.
    pub fn duplicate(&self) -> Self {
        Self {
            id: uuid_v4(),
            conversation: None,
            ..self.clone()
        }
    }

    /// Folder name shown as the project.
    pub fn project(&self) -> Option<String> {
        Some(self.cwd.as_ref()?.file_name()?.to_string_lossy().into_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
    /// Index into the muted accent palette.
    #[serde(default)]
    pub accent: Option<u8>,
    #[serde(default)]
    pub dir: Option<PathBuf>,
    pub rect: Rect,
    #[serde(default)]
    pub collapsed: bool,
}

/// Space reserved above members for the group title.
pub const GROUP_TITLE: f64 = 36.0;
pub const GROUP_PAD: f64 = 20.0;
pub const COLLAPSED: (f64, f64) = (280.0, 76.0);

impl Group {
    pub fn new(name: impl Into<String>, members: Rect) -> Self {
        Self {
            id: uuid_v4(),
            name: name.into(),
            accent: None,
            dir: None,
            rect: Self::frame(members),
            collapsed: false,
        }
    }
    pub fn frame(members: Rect) -> Rect {
        let r = members.expanded(GROUP_PAD);
        Rect::new(r.x, r.y - GROUP_TITLE, r.w, r.h + GROUP_TITLE)
    }
    /// Area currently occupied on the canvas.
    pub fn shown(&self) -> Rect {
        if self.collapsed {
            Rect::new(self.rect.x, self.rect.y, COLLAPSED.0, COLLAPSED.1)
        } else {
            self.rect
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub camera: Camera,
    /// Back to front.
    #[serde(default)]
    pub sessions: Vec<Session>,
    #[serde(default)]
    pub groups: Vec<Group>,
}

/// Geometry and membership only, so undo can never touch a process or its input.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    sessions: Vec<(String, Rect, Option<String>)>,
    groups: Vec<Group>,
}

impl Workspace {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: uuid_v4(),
            name: name.into(),
            camera: Camera::default(),
            sessions: Vec::new(),
            groups: Vec::new(),
        }
    }

    pub fn session(&self, id: &str) -> Option<&Session> {
        self.sessions.iter().find(|s| s.id == id)
    }
    pub fn session_mut(&mut self, id: &str) -> Option<&mut Session> {
        self.sessions.iter_mut().find(|s| s.id == id)
    }
    pub fn group(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }
    pub fn group_mut(&mut self, id: &str) -> Option<&mut Group> {
        self.groups.iter_mut().find(|g| g.id == id)
    }
    pub fn members<'a>(&'a self, group: &'a str) -> impl Iterator<Item = &'a Session> {
        self.sessions.iter().filter(move |s| s.group.as_deref() == Some(group))
    }
    pub fn is_hidden(&self, s: &Session) -> bool {
        s.group.as_deref().and_then(|g| self.group(g)).is_some_and(|g| g.collapsed)
    }

    /// Everything visible: groups and sessions outside collapsed groups.
    pub fn content(&self) -> Option<Rect> {
        bounds(
            self.groups.iter().map(Group::shown).chain(
                self.sessions.iter().filter(|s| !self.is_hidden(s)).map(|s| s.rect),
            ),
        )
    }

    pub fn layout(&self) -> Layout {
        let mut sessions: Vec<_> =
            self.sessions.iter().map(|s| (s.id.clone(), s.rect, s.group.clone())).collect();
        sessions.sort_by(|a, b| a.0.cmp(&b.0));
        Layout { sessions, groups: self.groups.clone() }
    }

    /// Restores positions and groups of sessions that still exist.
    pub fn apply(&mut self, layout: &Layout) {
        self.groups.clone_from(&layout.groups);
        for (id, rect, group) in &layout.sessions {
            if let Some(s) = self.session_mut(id) {
                s.rect = *rect;
                s.group.clone_from(group);
            }
        }
        self.repair();
    }

    pub fn raise(&mut self, id: &str) {
        if let Some(i) = self.sessions.iter().position(|s| s.id == id) {
            let s = self.sessions.remove(i);
            self.sessions.push(s);
        }
    }
    pub fn lower(&mut self, id: &str) {
        if let Some(i) = self.sessions.iter().position(|s| s.id == id) {
            let s = self.sessions.remove(i);
            self.sessions.insert(0, s);
        }
    }

    /// Moves a group together with its members.
    pub fn move_group(&mut self, id: &str, dx: f64, dy: f64) {
        if let Some(g) = self.group_mut(id) {
            g.rect = g.rect.translated(dx, dy);
        }
        for s in self.sessions.iter_mut().filter(|s| s.group.as_deref() == Some(id)) {
            s.rect = s.rect.translated(dx, dy);
        }
    }

    pub fn fit_group(&mut self, id: &str) {
        if let Some(b) = bounds(self.members(id).map(|s| s.rect))
            && let Some(g) = self.group_mut(id)
        {
            g.rect = Group::frame(b);
        }
    }

    /// Assigns a session to the expanded group under its centre, if any.
    pub fn regroup(&mut self, id: &str) {
        let Some(center) = self.session(id).map(|s| s.rect.center()) else { return };
        let target = self
            .groups
            .iter()
            .filter(|g| !g.collapsed && g.rect.contains(center))
            .min_by(|a, b| (a.rect.w * a.rect.h).total_cmp(&(b.rect.w * b.rect.h)))
            .map(|g| g.id.clone());
        if let Some(s) = self.session_mut(id) {
            s.group = target;
        }
    }

    /// Name not yet used in this workspace: `base`, `base 2`, …
    pub fn unique_name(&self, base: &str) -> String {
        let taken: HashSet<&str> = self.sessions.iter().map(|s| s.name.as_str()).collect();
        if !taken.contains(base) {
            return base.to_owned();
        }
        (2..)
            .map(|i| format!("{base} {i}"))
            .find(|n| !taken.contains(n.as_str()))
            .unwrap_or_default()
    }

    /// Restores invariants after loading or undoing.
    fn repair(&mut self) {
        if !self.camera.is_valid() {
            self.camera = Camera::default();
        }
        self.groups.retain(|g| g.rect.is_valid());
        let groups: HashSet<String> = self.groups.iter().map(|g| g.id.clone()).collect();
        for s in &mut self.sessions {
            if !s.rect.is_valid() {
                s.rect = Rect::new(0.0, 0.0, 760.0, 480.0);
            }
            if s.group.as_ref().is_some_and(|g| !groups.contains(g)) {
                s.group = None;
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Template {
    pub name: String,
    pub sessions: Vec<Session>,
    pub groups: Vec<Group>,
}

impl Template {
    /// Launch configurations and layout, without conversations or environment.
    pub fn capture(name: impl Into<String>, w: &Workspace) -> Self {
        let strip = |s: &Session| Session {
            conversation: None,
            env: BTreeMap::new(),
            ..s.clone()
        };
        Self {
            name: name.into(),
            sessions: w.sessions.iter().map(strip).collect(),
            groups: w.groups.clone(),
        }
    }

    /// New workspace with fresh identities. Nothing is started.
    pub fn instantiate(&self) -> Workspace {
        let mut w = Workspace::new(self.name.clone());
        let ids: BTreeMap<&str, String> =
            self.groups.iter().map(|g| (g.id.as_str(), uuid_v4())).collect();
        w.groups = self
            .groups
            .iter()
            .map(|g| Group { id: ids[g.id.as_str()].clone(), ..g.clone() })
            .collect();
        w.sessions = self
            .sessions
            .iter()
            .map(|s| Session {
                group: s.group.as_deref().and_then(|g| ids.get(g).cloned()),
                ..s.duplicate()
            })
            .collect();
        w
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub active: usize,
    pub workspaces: Vec<Workspace>,
    #[serde(default)]
    pub templates: Vec<Template>,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            active: 0,
            workspaces: vec![Workspace::new("Personal")],
            templates: Vec::new(),
        }
    }
}

impl Document {
    /// Makes any deserialized document safe to use.
    pub fn sanitize(mut self) -> Self {
        let mut seen = HashSet::new();
        for w in &mut self.workspaces {
            w.sessions.retain(|s| crate::platform::is_uuid(&s.id) && seen.insert(s.id.clone()));
            w.repair();
        }
        if self.workspaces.is_empty() {
            self.workspaces.push(Workspace::new("Personal"));
        }
        self.active = self.active.min(self.workspaces.len() - 1);
        self
    }
    pub fn current(&self) -> &Workspace {
        &self.workspaces[self.active]
    }
    pub fn current_mut(&mut self) -> &mut Workspace {
        &mut self.workspaces[self.active]
    }
    pub fn locate(&self, session: &str) -> Option<(usize, &Session)> {
        self.workspaces
            .iter()
            .enumerate()
            .find_map(|(i, w)| Some((i, w.session(session)?)))
    }
    pub fn session_mut(&mut self, id: &str) -> Option<&mut Session> {
        self.workspaces.iter_mut().find_map(|w| w.session_mut(id))
    }
}

/// Bounded undo history for layout edits.
#[derive(Default)]
pub struct History {
    undo: Vec<Layout>,
    redo: Vec<Layout>,
}

impl History {
    pub fn record(&mut self, before: Layout, after: &Layout) {
        if before != *after {
            self.undo.push(before);
            self.redo.clear();
            if self.undo.len() > 100 {
                self.undo.remove(0);
            }
        }
    }
    pub fn undo(&mut self, w: &mut Workspace) -> bool {
        let Some(l) = self.undo.pop() else { return false };
        self.redo.push(w.layout());
        w.apply(&l);
        true
    }
    pub fn redo(&mut self, w: &mut Workspace) -> bool {
        let Some(l) = self.redo.pop() else { return false };
        self.undo.push(w.layout());
        w.apply(&l);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace() -> Workspace {
        let mut w = Workspace::new("w");
        for i in 0..3 {
            let r = Rect::new(f64::from(i) * 100.0, 0.0, 90.0, 50.0);
            w.sessions.push(Session::new(format!("s{i}"), Kind::PowerShell, None, r));
        }
        let g = Group::new("g", bounds(w.sessions[..2].iter().map(|s| s.rect)).unwrap());
        w.sessions[0].group = Some(g.id.clone());
        w.sessions[1].group = Some(g.id.clone());
        w.groups.push(g);
        w
    }

    #[test]
    fn group_moves_with_members_only() {
        let mut w = workspace();
        let g = w.groups[0].id.clone();
        w.move_group(&g, 10.0, 5.0);
        assert_eq!((w.sessions[0].rect.x, w.sessions[1].rect.x, w.sessions[2].rect.x), (10.0, 110.0, 200.0));
    }

    #[test]
    fn regroup_follows_position() {
        let mut w = workspace();
        let id = w.sessions[2].id.clone();
        w.regroup(&id);
        assert_eq!(w.sessions[2].group, None);
        w.sessions[2].rect.x = 50.0;
        w.regroup(&id);
        assert_eq!(w.sessions[2].group, Some(w.groups[0].id.clone()));
    }

    #[test]
    fn undo_covers_layout_and_skips_closed_sessions() {
        let mut w = workspace();
        let mut h = History::default();
        let before = w.layout();
        w.sessions[0].rect.x = 999.0;
        w.groups.clear();
        h.record(before, &w.layout());
        let closed = w.sessions.remove(1);
        assert!(h.undo(&mut w));
        assert_eq!(w.sessions[0].rect.x, 0.0);
        assert_eq!(w.groups.len(), 1);
        assert!(w.session(&closed.id).is_none(), "undo never revives a terminal");
        assert!(h.redo(&mut w) && w.sessions[0].rect.x == 999.0 && !h.redo(&mut w));
    }

    #[test]
    fn secrets_and_runtime_data_are_not_serialized() {
        let mut w = workspace();
        w.sessions[0].env.insert("API_KEY".into(), "hunter2".into());
        let d = Document { workspaces: vec![w], ..Document::default() };
        assert!(!serde_json::to_string(&d).unwrap().contains("hunter2"));
    }

    #[test]
    fn damaged_documents_are_repaired() {
        let mut w = workspace();
        w.sessions[0].rect.w = -5.0;
        w.sessions[1].id = "../evil".into();
        w.sessions[2].group = Some("ghost".into());
        w.camera.zoom = 0.0;
        let d = Document { active: 9, workspaces: vec![w], templates: vec![] }.sanitize();
        let w = d.current();
        assert_eq!(w.sessions.len(), 2);
        assert!(w.sessions[0].rect.is_valid() && w.sessions[1].group.is_none() && w.camera.is_valid());
        let empty = Document { active: 3, workspaces: vec![], templates: vec![] }.sanitize();
        assert_eq!(empty.current().name, "Personal");
    }

    #[test]
    fn templates_get_fresh_identities() {
        let mut w = workspace();
        w.sessions[0].conversation = Some(uuid_v4());
        let t = Template::capture("t", &w);
        let (a, b) = (t.instantiate(), t.instantiate());
        assert_ne!(a.sessions[0].id, b.sessions[0].id);
        assert_ne!(a.groups[0].id, w.groups[0].id);
        assert_eq!(a.sessions[0].group.as_ref(), Some(&a.groups[0].id));
        assert!(a.sessions[0].conversation.is_none());
    }
}
