//! Persistent workspace document. Holds launch configuration and layout, never terminal content.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::geometry::{Camera, Point, Rect, bounds, free_slot};
use crate::objects::Object;
use crate::persist::{Saved, Step};
use crate::platform::{is_uuid, uuid_v4};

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
    /// Any of these programs will do. None for Claude Code, which has a search of its own.
    pub fn programs(&self) -> Vec<&str> {
        match self {
            Self::Claude => vec![],
            Self::PowerShell => vec!["pwsh", "powershell"],
            Self::Cmd => vec!["cmd"],
            Self::Custom { program, .. } => vec![program],
        }
    }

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
    /// Options for Claude Code that have no field of their own. Another program has its own in `kind`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// What this session is for, in a few words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Texts for the user to insert. Orbit never sends them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// Claude conversation reported by Claude itself, once it contains a turn.
    #[serde(default)]
    pub conversation: Option<String>,
    pub rect: Rect,
    #[serde(default)]
    pub group: Option<String>,
    /// Position in the pile shared with objects. `None` until placed: above everything else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<i64>,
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
            args: Vec::new(),
            role: None,
            instructions: None,
            prompt: None,
            conversation: None,
            rect,
            group: None,
            order: None,
            env: BTreeMap::new(),
        }
    }

    /// Same launch configuration under a new identity, without the conversation.
    pub fn duplicate(&self) -> Self {
        Self { id: uuid_v4(), conversation: None, order: None, ..self.clone() }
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
    /// The user chose its size: it grows with its members, but no longer shrinks to them. It also stays
    /// when it is empty.
    #[serde(default, skip_serializing_if = "is_false")]
    pub sized: bool,
    /// Without a background.
    #[serde(default, skip_serializing_if = "is_false")]
    pub clear: bool,
}

fn is_false(b: &bool) -> bool {
    !b
}

/// Space reserved above members for the group title.
pub const GROUP_TITLE: f64 = 36.0;
pub const GROUP_PAD: f64 = 20.0;
pub const COLLAPSED: (f64, f64) = (280.0, 76.0);
/// Smallest size that the user can give to a group. One around something small may be smaller.
pub const GROUP_MIN: (f64, f64) = (200.0, 120.0);

impl Group {
    pub fn new(name: impl Into<String>, members: Rect) -> Self {
        Self {
            id: uuid_v4(),
            name: name.into(),
            accent: None,
            dir: None,
            rect: Self::frame(members),
            collapsed: false,
            sized: false,
            clear: false,
        }
    }
    /// A place that is reserved, without members.
    pub fn empty(name: impl Into<String>, rect: Rect) -> Self {
        Self { rect, sized: true, ..Self::new(name, rect) }
    }
    pub fn frame(members: Rect) -> Rect {
        let r = members.expanded(GROUP_PAD);
        Rect::new(r.x, r.y - GROUP_TITLE, r.w, r.h + GROUP_TITLE)
    }
    /// Room for members, without the title and the edges.
    pub fn inside(&self) -> Rect {
        let r = self.rect.expanded(-GROUP_PAD);
        Rect::new(r.x, r.y + GROUP_TITLE, r.w, r.h - GROUP_TITLE)
    }
    /// Area currently occupied on the canvas.
    pub fn shown(&self) -> Rect {
        if self.collapsed { Rect::new(self.rect.x, self.rect.y, COLLAPSED.0, COLLAPSED.1) } else { self.rect }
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
    #[serde(default)]
    pub objects: Vec<Object>,
}

/// Anything that lies on the canvas at its own height.
#[derive(Clone, Copy, Debug)]
pub enum Item<'a> {
    Session(&'a Session),
    Object(&'a Object),
}

impl<'a> Item<'a> {
    pub fn id(&self) -> &'a str {
        match self {
            Self::Session(s) => &s.id,
            Self::Object(o) => &o.id,
        }
    }
    pub fn rect(&self) -> Rect {
        match self {
            Self::Session(s) => s.rect,
            Self::Object(o) => o.rect,
        }
    }
    pub fn group(&self) -> Option<&'a str> {
        match self {
            Self::Session(s) => s.group.as_deref(),
            Self::Object(o) => o.group.as_deref(),
        }
    }
    fn order(&self) -> i64 {
        match self {
            Self::Session(s) => s.order.unwrap_or(i64::MAX),
            Self::Object(o) => o.order,
        }
    }
}

/// What changes when sessions and objects are left where they are now.
#[derive(Debug, Default, PartialEq)]
pub struct Landing {
    /// Those that change group, with the new one.
    pub changes: Vec<(String, Option<String>)>,
    /// Groups that grow to hold them, with the new frame.
    pub frames: Vec<(String, Rect)>,
}

/// Geometry and membership of sessions, so undo can never touch a process or its input. Objects
/// are whole: nothing runs in them, so undo can bring them back.
#[derive(Clone, Debug)]
pub struct Layout {
    frames: Frames,
    objects: Vec<Object>,
}

#[derive(Clone, Debug, PartialEq)]
struct Frames {
    sessions: Vec<(String, Rect, Option<String>)>,
    groups: Vec<Group>,
}

/// The first of `base`, `base 2`, … that is not `taken`.
pub fn numbered(base: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_owned();
    }
    (2..).map(|i| format!("{base} {i}")).find(|n| !taken(n)).unwrap_or_default()
}

/// `a`, larger where that is needed to hold `b`. Exactly `a` when it already does: no rounding.
fn joined(a: Rect, b: Rect) -> Rect {
    let holds = b.x >= a.x && b.y >= a.y && b.right() <= a.right() && b.bottom() <= a.bottom();
    if holds { a } else { bounds([a, b]).unwrap_or(a) }
}

/// Start and end of a frame along one axis after its `edge` moved. It stops at the content and at the least
/// length, and the other end stays.
fn side((lo, hi): (f64, f64), edge: i8, by: f64, least: f64, content: Option<(f64, f64)>) -> (f64, f64) {
    let least = least.min(hi - lo);
    match edge {
        0 => (lo, hi),
        1.. => (lo, (hi + by).max(lo + least).max(content.map_or(f64::MIN, |c| c.1))),
        _ => ((lo + by).min(hi - least).min(content.map_or(f64::MAX, |c| c.0)), hi),
    }
}

impl Workspace {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: uuid_v4(),
            name: name.into(),
            camera: Camera::default(),
            sessions: Vec::new(),
            groups: Vec::new(),
            objects: Vec::new(),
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
    /// The smallest open group around a point.
    pub fn group_at(&self, p: Point) -> Option<&Group> {
        let around = self.groups.iter().filter(|g| !g.collapsed && g.rect.contains(p));
        around.min_by(|a, b| (a.rect.w * a.rect.h).total_cmp(&(b.rect.w * b.rect.h)))
    }
    pub fn group_mut(&mut self, id: &str) -> Option<&mut Group> {
        self.groups.iter_mut().find(|g| g.id == id)
    }
    /// Sessions of a group, without its objects.
    pub fn members<'a>(&'a self, group: &'a str) -> impl Iterator<Item = &'a Session> {
        self.sessions.iter().filter(move |s| s.group.as_deref() == Some(group))
    }
    pub fn is_hidden(&self, s: &Session) -> bool {
        self.is_collapsed(s.group.as_deref())
    }
    pub fn is_collapsed(&self, group: Option<&str>) -> bool {
        group.and_then(|g| self.group(g)).is_some_and(|g| g.collapsed)
    }

    /// Everything visible: groups, and sessions and objects outside collapsed groups.
    pub fn content(&self) -> Option<Rect> {
        bounds(self.groups.iter().map(Group::shown).chain(self.shown_items().map(|i| i.rect())))
    }

    pub fn layout(&self) -> Layout {
        let mut objects = self.objects.clone();
        // Ungrouping may leave the name of the group behind: recorded as the change that it is.
        for o in &mut objects {
            o.group.take_if(|g| self.group(g).is_none());
        }
        Layout { frames: self.frames(), objects }
    }

    fn frames(&self) -> Frames {
        let mut sessions: Vec<_> =
            self.sessions.iter().map(|s| (s.id.clone(), s.rect, s.group.clone())).collect();
        sessions.sort_by(|a, b| a.0.cmp(&b.0));
        Frames { sessions, groups: self.groups.clone() }
    }

    /// Restores positions and groups of sessions that still exist.
    fn apply(&mut self, frames: &Frames) {
        self.groups.clone_from(&frames.groups);
        for (id, rect, group) in &frames.sessions {
            if let Some(s) = self.session_mut(id) {
                s.rect = *rect;
                s.group.clone_from(group);
            }
        }
    }

    pub fn object(&self, id: &str) -> Option<&Object> {
        self.objects.iter().find(|o| o.id == id)
    }
    pub fn object_mut(&mut self, id: &str) -> Option<&mut Object> {
        self.objects.iter_mut().find(|o| o.id == id)
    }
    /// Adds an object above everything else.
    pub fn add_object(&mut self, mut o: Object) {
        o.order = self.place_sessions().saturating_add(1);
        self.objects.push(o);
    }

    /// Sessions and objects, in no useful order.
    pub fn items(&self) -> impl Iterator<Item = Item<'_>> {
        self.objects.iter().map(Item::Object).chain(self.sessions.iter().map(Item::Session))
    }
    /// Without what collapsed groups hide.
    pub fn shown_items(&self) -> impl Iterator<Item = Item<'_>> {
        self.items().filter(|i| !self.is_collapsed(i.group()))
    }
    /// Identity, frame and group of every session and object.
    pub fn frames_mut(&mut self) -> impl Iterator<Item = (&str, &mut Rect, &mut Option<String>)> {
        let sessions = self.sessions.iter_mut().map(|s| (s.id.as_str(), &mut s.rect, &mut s.group));
        sessions.chain(self.objects.iter_mut().map(|o| (o.id.as_str(), &mut o.rect, &mut o.group)))
    }

    /// A group that lost its members is not content. One that was made as a place is.
    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty() && self.objects.is_empty() && !self.groups.iter().any(|g| g.sized)
    }
    pub fn item(&self, id: &str) -> Option<Item<'_>> {
        self.items().find(|i| i.id() == id)
    }
    /// The highest session or object that is `wanted`.
    pub fn highest(&self, wanted: impl Fn(&Item<'_>) -> bool) -> Option<Item<'_>> {
        self.items().filter(wanted).max_by_key(Item::order)
    }

    /// Where something new would cover a session, an object or a group.
    pub fn taken(&self) -> Vec<Rect> {
        self.items().map(|i| i.rect()).chain(self.groups.iter().map(Group::shown)).collect()
    }

    /// Free place for something new near a point, and in the group around that point. Other groups are
    /// taken: they may be there to keep their place free.
    pub fn free_slot(&self, size: (f64, f64), near: Point) -> Rect {
        let groups = self.groups.iter().filter(|g| !g.rect.contains(near)).map(Group::shown);
        free_slot(size, near, &self.items().map(|i| i.rect()).chain(groups).collect::<Vec<_>>())
    }

    /// Sessions and objects, back to front.
    pub fn stack(&self) -> Vec<Item<'_>> {
        let mut items: Vec<_> = self.items().collect();
        items.sort_by_key(Item::order);
        items
    }

    /// Gives a place to sessions added since the last change of the pile, and returns the highest.
    /// Places that exist never change: the undo history remembers those of deleted objects.
    fn place_sessions(&mut self) -> i64 {
        let placed = self.sessions.iter().filter_map(|s| s.order);
        let mut top = placed.chain(self.objects.iter().map(|o| o.order)).max().unwrap_or(0);
        for s in self.sessions.iter_mut().filter(|s| s.order.is_none()) {
            top = top.saturating_add(1);
            s.order = Some(top);
        }
        top
    }

    /// Whether it was not at the top already.
    pub fn raise(&mut self, id: &str) -> bool {
        if self.stack().last().is_none_or(|i| i.id() == id) {
            return false;
        }
        let top = self.place_sessions();
        self.place(id, top.saturating_add(1));
        true
    }
    pub fn lower(&mut self, id: &str) {
        if self.stack().first().is_some_and(|i| i.id() == id) {
            return;
        }
        self.place_sessions();
        let bottom = self.stack().first().map_or(0, Item::order);
        self.place(id, bottom.saturating_sub(1));
    }
    fn place(&mut self, id: &str, order: i64) {
        if let Some(o) = self.object_mut(id) {
            o.order = order;
        } else if let Some(s) = self.session_mut(id) {
            s.order = Some(order);
            self.sort_sessions();
        }
    }
    /// The list of sessions is itself back to front.
    fn sort_sessions(&mut self) {
        self.sessions.sort_by_key(|s| Item::Session(s).order());
    }

    /// Moves a group together with its members.
    pub fn move_group(&mut self, id: &str, dx: f64, dy: f64) {
        if let Some(g) = self.group_mut(id) {
            g.rect = g.rect.translated(dx, dy);
        }
        for (_, rect, _) in self.frames_mut().filter(|(_, _, group)| group.as_deref() == Some(id)) {
            *rect = rect.translated(dx, dy);
        }
    }

    /// Smallest frame around the members of a group.
    fn wrap(&self, id: &str) -> Option<Rect> {
        bounds(self.items().filter(|i| i.group() == Some(id)).map(|i| i.rect())).map(Group::frame)
    }

    /// Wraps a group around its members. One with a chosen size only grows.
    pub fn fit_group(&mut self, id: &str) {
        if let Some(wrap) = self.wrap(id)
            && let Some(g) = self.group_mut(id)
        {
            g.rect = if g.sized { joined(g.rect, wrap) } else { wrap };
        }
    }

    /// Grows groups that do not hold these members whole.
    pub fn grow_groups_of<'a>(&mut self, members: impl IntoIterator<Item = &'a str>) {
        for id in members {
            let Some((group, rect)) = self.item(id).and_then(|i| Some((i.group()?.to_owned(), i.rect())))
            else {
                continue;
            };
            if let Some(g) = self.group_mut(&group) {
                g.rect = joined(g.rect, Group::frame(rect));
            }
        }
    }

    /// Moves one side or corner of a group, given as it was. It stops at the members.
    pub fn resize_group(&mut self, was: &Group, edge: (i8, i8), by: (f64, f64)) {
        let wrap = self.wrap(&was.id);
        let Some(g) = self.group_mut(&was.id) else { return };
        let r = was.rect;
        let across = side((r.x, r.right()), edge.0, by.0, GROUP_MIN.0, wrap.map(|w| (w.x, w.right())));
        let down = side((r.y, r.bottom()), edge.1, by.1, GROUP_MIN.1, wrap.map(|w| (w.y, w.bottom())));
        // Also when it comes back: a group that was not resized still wraps its members.
        let sides = [across.0 - r.x, across.1 - r.right(), down.0 - r.y, down.1 - r.bottom()];
        // Less is rounding.
        let moved = by != (0.0, 0.0) && sides.iter().any(|d| d.abs() > 0.01);
        g.sized = was.sized || moved;
        g.rect =
            if moved { Rect::new(across.0, down.0, across.1 - across.0, down.1 - down.0) } else { was.rect };
    }

    /// Each one belongs to the open group under its middle, which grows to hold it.
    pub fn landing<'a>(&self, ids: impl IntoIterator<Item = &'a str>) -> Landing {
        let mut landing = Landing::default();
        for i in ids.into_iter().filter_map(|id| self.item(id)) {
            let to = self.group_at(i.rect().center());
            if i.group() != to.map(|g| g.id.as_str()) {
                landing.changes.push((i.id().to_owned(), to.map(|g| g.id.clone())));
            }
            let Some(g) = to else { continue };
            let known = landing.frames.iter_mut().find(|(id, _)| *id == g.id);
            let around = joined(known.as_ref().map_or(g.rect, |k| k.1), Group::frame(i.rect()));
            match known {
                Some(k) => k.1 = around,
                None if around != g.rect => landing.frames.push((g.id.clone(), around)),
                None => {}
            }
        }
        landing
    }

    /// Leaves sessions and objects where they are now.
    pub fn settle<'a>(&mut self, ids: impl IntoIterator<Item = &'a str>) {
        let Landing { changes, frames } = self.landing(ids);
        for (id, _, group) in self.frames_mut() {
            if let Some((_, to)) = changes.iter().find(|(i, _)| i == id) {
                group.clone_from(to);
            }
        }
        for (id, rect) in frames {
            if let Some(g) = self.group_mut(&id) {
                g.rect = rect;
            }
        }
    }

    /// Name not yet used in this workspace: `base`, `base 2`, …
    pub fn unique_name(&self, base: &str) -> String {
        numbered(base, |n| self.sessions.iter().any(|s| s.name == n))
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
            s.group.take_if(|g| !groups.contains(g));
        }
        self.sort_sessions();
        for o in &mut self.objects {
            if !o.rect.is_valid() {
                o.rect = Rect::new(0.0, 0.0, 240.0, 160.0);
            }
            o.group.take_if(|g| !groups.contains(g));
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Template {
    pub name: String,
    pub sessions: Vec<Session>,
    pub groups: Vec<Group>,
    #[serde(default)]
    pub objects: Vec<Object>,
}

impl Template {
    /// Launch configurations and layout, without conversations or environment.
    pub fn capture(name: impl Into<String>, w: &Workspace) -> Self {
        let strip = |s: &Session| Session { conversation: None, env: BTreeMap::new(), ..s.clone() };
        Self {
            name: name.into(),
            sessions: w.sessions.iter().map(strip).collect(),
            groups: w.groups.clone(),
            objects: w.objects.clone(),
        }
    }

    /// New workspace with fresh identities. Nothing is started.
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
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub active: usize,
    pub workspaces: Vec<Workspace>,
    #[serde(default)]
    pub templates: Vec<Template>,
}

/// Version 1 to 2.
fn add_objects(mut data: Value) -> Option<Value> {
    for list in ["workspaces", "templates"] {
        let Some(list) = data.get_mut(list) else { continue };
        for w in list.as_array_mut()? {
            w.as_object_mut()?.entry("objects").or_insert_with(|| Value::Array(Vec::new()));
        }
    }
    Some(data)
}

impl Saved for Document {
    const FILE: &'static str = "workspaces.json";
    const STEPS: &'static [Step] = &[add_objects];

    fn sanitize(mut self) -> Self {
        let mut seen = HashSet::new();
        for w in &mut self.workspaces {
            w.sessions.retain(|s| is_uuid(&s.id) && seen.insert(s.id.clone()));
        }
        // After every session, so that an object never takes the place of a terminal.
        for w in &mut self.workspaces {
            for o in &mut w.objects {
                if !is_uuid(&o.id) || !seen.insert(o.id.clone()) {
                    o.id = uuid_v4();
                }
            }
            w.repair();
        }
        if self.workspaces.is_empty() {
            self.workspaces.push(Workspace::new("Personal"));
        }
        self.active = self.active.min(self.workspaces.len() - 1);
        self
    }
}

impl Default for Document {
    fn default() -> Self {
        Self { active: 0, workspaces: vec![Workspace::new("Personal")], templates: Vec::new() }
    }
}

impl Document {
    pub fn current(&self) -> &Workspace {
        &self.workspaces[self.active]
    }
    pub fn current_mut(&mut self) -> &mut Workspace {
        &mut self.workspaces[self.active]
    }
    pub fn locate(&self, session: &str) -> Option<(usize, &Session)> {
        self.workspaces.iter().enumerate().find_map(|(i, w)| Some((i, w.session(session)?)))
    }
    pub fn session_mut(&mut self, id: &str) -> Option<&mut Session> {
        self.workspaces.iter_mut().find_map(|w| w.session_mut(id))
    }
}

/// One object on both sides of an edit. `None` where it does not exist.
#[derive(Debug)]
struct Change {
    now: Option<Object>,
    then: Option<Object>,
}

impl Change {
    /// Objects that differ between the two layouts. The height does not count, as for sessions.
    fn all(then: Vec<Object>, now: &[Object]) -> Vec<Self> {
        let same = |a: &Object, b: &Object| a.rect == b.rect && a.group == b.group && a.content == b.content;
        let mut left: BTreeMap<&str, &Object> = now.iter().map(|o| (o.id.as_str(), o)).collect();
        let mut changes = Vec::new();
        for then in then {
            let now = left.remove(then.id.as_str());
            if !now.is_some_and(|now| same(&then, now)) {
                changes.push(Self { now: now.cloned(), then: Some(then) });
            }
        }
        changes.extend(left.into_values().map(|o| Self { now: Some(o.clone()), then: None }));
        changes
    }

    /// Goes back to `then` and returns the way forward. Only what the edit changed is touched, so
    /// that text typed since, or an object removed by other means, stays as it is.
    fn revert(self, w: &mut Workspace) -> Option<Self> {
        let id = self.now.as_ref().or(self.then.as_ref())?.id.clone();
        let current = w.object(&id).cloned();
        match (&self.now, &self.then) {
            (None, Some(then)) if current.is_none() => w.objects.push(then.clone()),
            (Some(_), None) => w.objects.retain(|o| o.id != id),
            (Some(now), Some(then)) => {
                if let Some(o) = w.object_mut(&id) {
                    if now.rect != then.rect {
                        o.rect = then.rect;
                    }
                    if now.group != then.group {
                        o.group.clone_from(&then.group);
                    }
                    if now.content != then.content {
                        o.content.clone_from(&then.content);
                        o.changed = then.changed;
                    }
                }
            }
            _ => {}
        }
        Some(Self { now: self.then, then: current })
    }
}

/// State to go back to.
struct Entry {
    /// `None` when the edit changed objects only: groups renamed since then stay as they are.
    frames: Option<Frames>,
    objects: Vec<Change>,
}

impl Entry {
    fn revert(self, w: &mut Workspace) -> Self {
        // The way forward must not remember groups that no longer exist.
        w.repair();
        let frames = self.frames.map(|then| {
            let now = w.frames();
            w.apply(&then);
            now
        });
        let objects = self.objects.into_iter().filter_map(|c| c.revert(w)).collect();
        w.repair();
        Self { frames, objects }
    }
}

/// Bounded undo history for layout edits.
#[derive(Default)]
pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
}

impl History {
    pub fn record(&mut self, before: Layout, after: &Layout) {
        let objects = Change::all(before.objects, &after.objects);
        let frames = (before.frames != after.frames).then_some(before.frames);
        if frames.is_some() || !objects.is_empty() {
            self.undo.push(Entry { frames, objects });
            self.redo.clear();
            if self.undo.len() > 100 {
                self.undo.remove(0);
            }
        }
    }
    pub fn undo(&mut self, w: &mut Workspace) -> bool {
        let Some(e) = self.undo.pop() else { return false };
        self.redo.push(e.revert(w));
        true
    }
    pub fn redo(&mut self, w: &mut Workspace) -> bool {
        let Some(e) = self.redo.pop() else { return false };
        self.undo.push(e.revert(w));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::point;
    use crate::objects::{Content, Text};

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
        w.settle([id.as_str()]);
        assert_eq!(w.sessions[2].group, None);
        w.sessions[2].rect.x = 50.0;
        w.settle([id.as_str()]);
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
    fn what_the_composer_adds_to_a_session_is_saved_only_when_it_is_there() {
        let old = r#"{"id":"0f8fad5b-d9cb-469f-a165-70867728950e","name":"api","kind":"claude","cwd":null,
            "startup":null,"model":"opus","effort":null,"conversation":null,
            "rect":{"x":0.0,"y":0.0,"w":700.0,"h":400.0},"group":null}"#;
        let mut s: Session = serde_json::from_str(old).unwrap();
        assert_eq!((s.model.as_deref(), s.args.len()), (Some("opus"), 0));
        let same: serde_json::Value = serde_json::from_str(old).unwrap();
        assert_eq!(serde_json::to_value(&s).unwrap(), same);

        s.args = vec!["--verbose".into()];
        s.role = Some("Reviewer".into());
        s.instructions = Some("Read the plan first.\nThen wait.".into());
        s.prompt = Some("Review the last commit".into());
        let read: Session = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(read, s);
        let copy = s.duplicate();
        assert_eq!((copy.args, copy.role, copy.prompt), (s.args, s.role, s.prompt));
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

    fn note(w: &mut Workspace, text: &str, x: f64) -> String {
        let o = Object::new(content(text), Rect::new(x, 0.0, 40.0, 40.0));
        let id = o.id.clone();
        w.add_object(o);
        id
    }

    fn content(text: &str) -> Content {
        Content::Text(Text::new(text).unwrap().into())
    }

    fn edit(w: &mut Workspace, h: &mut History, f: impl FnOnce(&mut Workspace)) {
        let before = w.layout();
        f(w);
        h.record(before, &w.layout());
    }

    /// Names of sessions and texts of objects, back to front.
    fn pile(w: &Workspace) -> String {
        let name = |i: &Item| match i {
            Item::Session(s) => s.name.clone(),
            Item::Object(Object { content: Content::Text(note), .. }) => note.text.as_str().to_owned(),
            Item::Object(_) => "?".into(),
        };
        w.stack().iter().map(name).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn objects_and_sessions_share_one_pile() {
        let mut w = workspace();
        let a = note(&mut w, "a", 0.0);
        let b = note(&mut w, "b", 0.0);
        assert_eq!(pile(&w), "s0 s1 s2 a b");
        let s1 = w.sessions[1].id.clone();
        w.raise(&s1);
        w.raise(&a);
        assert_eq!(pile(&w), "s0 s2 b s1 a");
        // The window adds a new terminal at the end of the list, without placing it.
        let mut new = w.sessions[0].duplicate();
        new.name = "new".into();
        w.sessions.push(new);
        assert_eq!(pile(&w), "s0 s2 b s1 a new");
        w.lower(&b);
        assert_eq!(pile(&w), "b s0 s2 s1 a new");
        w.lower(&s1);
        assert_eq!(pile(&w), "s1 b s0 s2 a new");
        let names: Vec<_> = w.sessions.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["s1", "s0", "s2", "new"], "the list follows the pile");
        w.sessions.retain(|s| s.name != "s0");
        assert_eq!(pile(&w), "s1 b s2 a new");
    }

    /// Every click raises: it must not change the file each time.
    #[test]
    fn raising_what_is_on_top_changes_nothing() {
        let mut w = workspace();
        let before = w.clone();
        let top = w.sessions[2].id.clone();
        w.raise(&top);
        assert_eq!(w, before);
        let a = note(&mut w, "a", 0.0);
        let before = w.clone();
        w.raise(&a);
        assert_eq!(w, before);
    }

    #[test]
    fn undo_and_redo_of_a_deleted_object() {
        let (mut w, mut h) = (workspace(), History::default());
        let a = note(&mut w, "a", 7.0);
        note(&mut w, "b", 0.0);
        w.object_mut(&a).unwrap().group = Some(w.groups[0].id.clone());
        let expected = w.object(&a).cloned();
        edit(&mut w, &mut h, |w| w.objects.retain(|o| o.id != a));
        let s0 = w.sessions[0].id.clone();
        w.raise(&s0);
        assert!(h.undo(&mut w));
        assert_eq!(w.object(&a).cloned(), expected);
        assert_eq!(pile(&w), "s1 s2 a b s0");
        assert!(h.redo(&mut w) && w.object(&a).is_none());
        assert!(h.undo(&mut w));
        assert_eq!(w.object(&a).cloned(), expected);
    }

    #[test]
    fn undo_of_a_creation_can_be_redone_with_the_text_typed_since() {
        let (mut w, mut h) = (workspace(), History::default());
        let mut a = String::new();
        edit(&mut w, &mut h, |w| a = note(w, "", 0.0));
        w.object_mut(&a).unwrap().set_content(content("typed"));
        assert!(h.undo(&mut w) && w.objects.is_empty());
        assert!(h.redo(&mut w));
        assert_eq!(w.object(&a).unwrap().content, content("typed"));
    }

    #[test]
    fn undo_of_a_move_keeps_the_text_typed_since() {
        let (mut w, mut h) = (workspace(), History::default());
        let a = note(&mut w, "old", 0.0);
        edit(&mut w, &mut h, |w| w.object_mut(&a).unwrap().rect.x = 500.0);
        w.object_mut(&a).unwrap().set_content(content("new"));
        assert!(h.undo(&mut w));
        let o = w.object(&a).unwrap();
        assert_eq!((o.rect.x, &o.content), (0.0, &content("new")));
    }

    #[test]
    fn a_recorded_text_edit_is_undone() {
        let (mut w, mut h) = (workspace(), History::default());
        let a = note(&mut w, "old", 0.0);
        edit(&mut w, &mut h, |w| w.object_mut(&a).unwrap().set_content(content("new")));
        assert!(h.undo(&mut w));
        assert_eq!(w.object(&a).unwrap().content, content("old"));
        assert!(h.redo(&mut w));
        assert_eq!(w.object(&a).unwrap().content, content("new"));
    }

    #[test]
    fn undo_leaves_objects_of_other_edits_alone() {
        let (mut w, mut h) = (workspace(), History::default());
        edit(&mut w, &mut h, |w| w.sessions[0].rect.x = 999.0);
        note(&mut w, "a", 0.0);
        assert!(h.undo(&mut w));
        assert_eq!(pile(&w), "s0 s1 s2 a");
    }

    #[test]
    fn undo_of_an_ungrouping_brings_objects_back_in() {
        let (mut w, mut h) = (workspace(), History::default());
        let a = note(&mut w, "a", 0.0);
        let g = w.groups[0].id.clone();
        w.object_mut(&a).unwrap().group = Some(g.clone());
        // As the window does it, knowing only sessions.
        edit(&mut w, &mut h, |w| w.groups.clear());
        edit(&mut w, &mut h, |w| w.sessions[2].rect.x = 999.0);
        assert!(h.undo(&mut w));
        assert_eq!(w.object(&a).unwrap().group, None);
        assert!(h.undo(&mut w));
        assert_eq!(w.object(&a).unwrap().group, Some(g));
    }

    #[test]
    fn an_ungrouping_can_be_undone_twice() {
        let (mut w, mut h) = (workspace(), History::default());
        let a = note(&mut w, "a", 0.0);
        let g = w.groups[0].id.clone();
        w.object_mut(&a).unwrap().group = Some(g.clone());
        edit(&mut w, &mut h, |w| w.groups.clear());
        assert!(h.undo(&mut w) && h.redo(&mut w));
        assert_eq!(w.object(&a).unwrap().group, None);
        assert!(h.undo(&mut w));
        assert_eq!(w.object(&a).unwrap().group, Some(g));
    }

    /// Renaming a group is not in the history, so undoing something else must not revert it.
    #[test]
    fn undo_of_an_object_edit_keeps_a_group_renamed_since() {
        let (mut w, mut h) = (workspace(), History::default());
        let a = note(&mut w, "a", 0.0);
        edit(&mut w, &mut h, |w| w.object_mut(&a).unwrap().rect.x = 500.0);
        w.groups[0].name = "renamed".into();
        assert!(h.undo(&mut w));
        assert_eq!((w.object(&a).unwrap().rect.x, w.groups[0].name.as_str()), (0.0, "renamed"));
        assert!(h.redo(&mut w));
        assert_eq!((w.object(&a).unwrap().rect.x, w.groups[0].name.as_str()), (500.0, "renamed"));
    }

    #[test]
    fn groups_hold_objects() {
        let mut w = workspace();
        let a = note(&mut w, "a", 150.0);
        let g = w.groups[0].id.clone();
        w.settle([a.as_str()]);
        assert_eq!(w.object(&a).unwrap().group.as_ref(), Some(&g));
        w.move_group(&g, 1000.0, 0.0);
        assert_eq!(w.object(&a).unwrap().rect.x, 1150.0);
        w.object_mut(&a).unwrap().rect.y = 400.0;
        w.fit_group(&g);
        assert_eq!(w.groups[0].rect.bottom(), 440.0 + GROUP_PAD);
        assert_eq!(w.content().unwrap().bottom(), 440.0 + GROUP_PAD);
        w.groups[0].collapsed = true;
        assert_eq!(w.content().unwrap().bottom(), 50.0, "the terminal outside the group");
    }

    #[test]
    fn objects_far_from_terminals_count_as_visible() {
        let mut w = workspace();
        note(&mut w, "a", 5000.0);
        assert_eq!(w.content().unwrap().right(), 5040.0);
    }

    #[test]
    fn templates_carry_objects() {
        let mut w = workspace();
        let a = note(&mut w, "a", 3.0);
        w.object_mut(&a).unwrap().group = Some(w.groups[0].id.clone());
        w.object_mut(&a).unwrap().created = 5;
        let top = w.sessions[2].id.clone();
        w.raise(&top);
        let new = Template::capture("t", &w).instantiate();
        assert_eq!(pile(&new), "s0 s1 a s2");
        let o = &new.objects[0];
        assert_eq!((o.rect, &o.content), (w.objects[0].rect, &w.objects[0].content));
        assert_eq!(o.group.as_ref(), Some(&new.groups[0].id));
        assert!(o.id != a && o.created > 5);
    }

    #[test]
    fn damaged_objects_are_repaired_not_dropped() {
        let mut w = workspace();
        for _ in 0..2 {
            note(&mut w, "a", 0.0);
        }
        w.objects[0].rect.w = f64::NAN;
        w.objects[1].group = Some("ghost".into());
        let d = Document { active: 0, workspaces: vec![w], templates: vec![] }.sanitize();
        let o = &d.current().objects;
        assert!(o.len() == 2 && o[0].rect.is_valid() && o[1].group.is_none());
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

    /// A group as version 1 wrote it, around one session.
    fn first_group() -> Workspace {
        serde_json::from_str(
            r#"{"id":"w","name":"w","groups":[{"id":"g","name":"Old","accent":2,"dir":null,
            "rect":{"x":-20.0,"y":-56.0,"w":130.0,"h":126.0},"collapsed":false}],"sessions":[{
            "id":"3d1f0a52-8f0e-4d7a-9a57-0c6b2f0f7a11","name":"s","kind":"power_shell","cwd":null,
            "rect":{"x":0.0,"y":0.0,"w":90.0,"h":50.0},"group":"g"}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn a_group_of_version_1_keeps_its_frame_and_still_wraps_its_members() {
        let mut w = first_group();
        assert_eq!(w.groups[0].rect, Rect::new(-20.0, -56.0, 130.0, 126.0));
        assert!(!w.groups[0].sized && !w.groups[0].clear);
        w.groups[0].rect = Rect::new(-500.0, -500.0, 2000.0, 2000.0);
        w.fit_group("g");
        assert_eq!(w.groups[0].rect, Group::frame(w.sessions[0].rect));
    }

    #[test]
    fn a_resized_group_never_becomes_smaller_than_its_content() {
        let mut w = workspace();
        let was = w.groups[0].clone();
        let content = Group::frame(Rect::new(0.0, 0.0, 190.0, 50.0));
        assert_eq!(was.rect, content);
        w.resize_group(&was, (1, 1), (300.0, 200.0));
        let large = Rect::new(content.x, content.y, content.w + 300.0, content.h + 200.0);
        assert_eq!((w.groups[0].rect, w.groups[0].sized), (large, true));
        // Every side stops where the content ends, and the opposite one stays.
        let was = w.groups[0].clone();
        w.resize_group(&was, (1, 1), (-5000.0, -5000.0));
        assert_eq!(w.groups[0].rect, content);
        w.resize_group(&was, (-1, -1), (5000.0, 5000.0));
        assert_eq!(w.groups[0].rect, large);
    }

    #[test]
    fn a_group_that_comes_back_to_its_size_is_as_before() {
        let mut w = workspace();
        let was = w.groups[0].clone();
        w.resize_group(&was, (-1, 0), (-80.0, 0.0));
        assert_eq!((w.groups[0].rect.x, w.groups[0].rect.right()), (was.rect.x - 80.0, was.rect.right()));
        w.resize_group(&was, (-1, 0), (0.0, 0.0));
        assert_eq!(w.groups[0], was);
        // Against its content it does not move either, so it still wraps.
        w.resize_group(&was, (-1, 0), (40.0, 0.0));
        assert_eq!(w.groups[0], was);
    }

    #[test]
    fn an_empty_group_has_a_least_size() {
        let mut w = Workspace::new("w");
        w.groups.push(Group::empty("Review", Rect::new(0.0, 0.0, 800.0, 600.0)));
        let was = w.groups[0].clone();
        w.resize_group(&was, (1, 1), (-5000.0, -5000.0));
        assert_eq!(w.groups[0].rect, Rect::new(0.0, 0.0, GROUP_MIN.0, GROUP_MIN.1));
        w.resize_group(&was, (-1, -1), (5000.0, 5000.0));
        assert_eq!((w.groups[0].rect.right(), w.groups[0].rect.bottom()), (800.0, 600.0));
        assert!(!w.is_empty(), "a place that was reserved is content");
    }

    #[test]
    fn a_group_with_a_chosen_size_only_grows() {
        let mut w = workspace();
        let was = w.groups[0].clone();
        w.resize_group(&was, (1, 1), (300.0, 200.0));
        let large = w.groups[0].rect;
        let g = was.id.as_str();
        w.fit_group(g);
        assert_eq!(w.groups[0].rect, large);
        w.sessions[0].rect.x = -400.0;
        w.fit_group(g);
        assert_eq!((w.groups[0].rect.x, w.groups[0].rect.right()), (-400.0 - GROUP_PAD, large.right()));
    }

    #[test]
    fn what_is_dropped_in_a_group_joins_it_and_fits_in() {
        let mut w = workspace();
        w.groups.push(Group::empty("Review", Rect::new(1000.0, 0.0, 400.0, 300.0)));
        let (id, review) = (w.sessions[2].id.clone(), w.groups[1].id.clone());
        w.sessions[2].rect = Rect::new(1330.0, 100.0, 90.0, 50.0);
        let landing = w.landing([id.as_str()]);
        let grown = Rect::new(1000.0, 0.0, 420.0 + GROUP_PAD, 300.0);
        assert_eq!(landing.changes, [(id.clone(), Some(review.clone()))]);
        assert_eq!(landing.frames, [(review.clone(), grown)]);
        assert_eq!((w.sessions[2].group.clone(), w.groups[1].rect.w), (None, 400.0), "only a look");
        w.settle([id.as_str()]);
        assert_eq!((w.sessions[2].group.clone(), w.groups[1].rect), (Some(review), grown));
        assert_eq!(w.landing([id.as_str()]), Landing::default(), "nothing is left to change");
        w.sessions[2].rect.x = 5000.0;
        w.settle([id.as_str()]);
        assert_eq!((w.sessions[2].group.clone(), w.groups[1].rect), (None, grown));
    }

    #[test]
    fn joining_and_leaving_are_undone_with_the_size_of_the_group() {
        let (mut w, mut h) = (workspace(), History::default());
        let (id, before) = (w.sessions[2].id.clone(), w.layout());
        edit(&mut w, &mut h, |w| {
            w.sessions[2].rect = Rect::new(150.0, 20.0, 90.0, 50.0);
            w.settle([id.as_str()]);
        });
        assert!(w.sessions[2].group.is_some() && w.groups[0].rect != before.frames.groups[0].rect);
        h.undo(&mut w);
        assert_eq!(w.layout().frames, before.frames);
    }

    #[test]
    fn a_free_place_is_not_in_a_group_unless_that_is_where_it_was_wanted() {
        let mut w = Workspace::new("w");
        let review = Rect::new(0.0, 100.0, 800.0, 600.0);
        w.groups.push(Group::empty("Review", review));
        let size = (300.0, 200.0);
        assert!(!w.free_slot(size, point(400.0, 50.0)).intersects(&review), "beside it");
        assert_eq!(w.free_slot(size, point(400.0, 400.0)), Rect::new(250.0, 300.0, 300.0, 200.0));
        w.groups[0].collapsed = true;
        let middle = Rect::new(5.0, 125.0, 790.0, 550.0);
        assert_eq!(
            w.free_slot((790.0, 550.0), point(400.0, 400.0)),
            middle,
            "collapsed, it has the same room"
        );
        w.groups[0].collapsed = false;
        // What does not fit any more in one group does not go to another one.
        w.sessions.push(Session::new("s", Kind::Cmd, None, Rect::new(0.0, -500.0, 800.0, 500.0)));
        w.groups.push(Group::empty("Full", Rect::new(-20.0, -556.0, 840.0, 576.0)));
        assert!(!w.free_slot((790.0, 500.0), point(400.0, -250.0)).intersects(&review));
    }

    #[test]
    fn rounding_is_not_a_size_that_the_user_chose() {
        let mut w = workspace();
        let mut was = w.groups[0].clone();
        was.rect.w -= 1e-9;
        w.resize_group(&was, (1, 0), (-50.0, 0.0));
        assert!(!w.groups[0].sized);
    }

    #[test]
    fn the_size_and_the_background_are_saved_and_kept_in_a_template() {
        let mut w = workspace();
        w.groups.push(Group { clear: true, ..Group::empty("Review", Rect::new(0.0, 900.0, 400.0, 300.0)) });
        let saved = serde_json::to_string(&w).unwrap();
        assert_eq!(serde_json::from_str::<Workspace>(&saved).unwrap(), w);
        assert_eq!(saved.matches("sized").count(), 1, "nothing is written for the other one");
        let new = Template::capture("t", &w).instantiate();
        let review = &new.groups[1];
        assert!(review.sized && review.clear && review.rect == w.groups[1].rect);
        assert!(!new.groups[0].sized && !new.groups[0].clear);
    }
}
