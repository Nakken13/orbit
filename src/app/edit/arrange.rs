//! Arrangements of a selection, a group or the whole workspace, applied as one step of the history.

use std::collections::{BTreeMap, HashMap, HashSet};

use eframe::egui::Ui;

use crate::app::App;
use crate::app::controls::Entry;
use crate::geometry::{self as geo, Arrange, Axis, Block, GAP, Rect, Shape, bounds, free_slot};
use crate::model::{Group, Item, Session, Workspace};
use crate::settings::Action;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum How {
    Place(Arrange),
    ByProject,
    ByState,
    Space(Axis),
    SameSize,
}

/// What an arrangement moves.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::app) enum Scope {
    /// Groups as blocks, and everything that is in none.
    All,
    Group(String),
    Items(Vec<String>),
}

impl Scope {
    pub(in crate::app) fn holds(&self, i: &Item<'_>) -> bool {
        match self {
            Self::All => true,
            Self::Group(g) => i.group() == Some(g),
            Self::Items(ids) => ids.iter().any(|id| id == i.id()),
        }
    }
}

const PLACES: [(&str, How); 6] = [
    ("Balanced", How::Place(Arrange::Balanced)),
    ("Grid", How::Place(Arrange::Grid)),
    ("Row", How::Place(Arrange::Horizontal)),
    ("Column", How::Place(Arrange::Vertical)),
    ("By project", How::ByProject),
    ("By state", How::ByState),
];

const GAPS: [(&str, Axis); 2] = [("Same gaps across", Axis::Horizontal), ("Same gaps down", Axis::Vertical)];

/// Between projects or states, clearly more than between their terminals.
const APART: f64 = 3.0 * GAP;

/// Rank, then name.
type Key = (u8, String);

/// Something that moves as a whole.
enum Unit {
    Item(String),
    Group(String),
}

impl App {
    /// The selected group or items, or everything when fewer than two are selected.
    pub(in crate::app) fn arranged(&self) -> Scope {
        let group = self.selected_group.as_ref().filter(|g| self.doc.current().group(g).is_some());
        match group {
            Some(g) => Scope::Group(g.clone()),
            None if self.selection.len() < 2 => Scope::All,
            None => Scope::Items(self.selection.clone()),
        }
    }

    pub(in crate::app) fn arrange(&mut self, how: Arrange) {
        self.apply_arrangement(How::Place(how), &self.arranged());
    }

    pub(in crate::app) fn arrange_entries(&mut self, ui: &mut Ui, scope: &Scope) {
        let (mut chosen, mut pointed, mut focused) = (None, None, None);
        let mut entry = |app: &mut Self, ui: &mut Ui, label: &str, how: How, blocked: Option<&str>| {
            let keys = app.settings.shortcut(Action::Arrange);
            let keys = keys.filter(|_| how == How::Place(Arrange::Balanced) && *scope == app.arranged());
            let r = Entry::new(label).shortcut(keys.map(|s| s.to_string())).blocked(blocked).show(ui);
            if blocked.is_none() {
                pointed = r.hovered().then_some(how).or(pointed);
                focused = r.has_focus().then_some(how).or(focused);
            }
            if r.clicked() {
                chosen = Some(how);
            }
        };
        for (label, how) in PLACES {
            entry(self, ui, label, how, None);
        }
        if *scope != Scope::All {
            let n = self.doc.current().items().filter(|i| scope.holds(i)).count();
            ui.separator();
            for (label, axis) in GAPS {
                entry(self, ui, label, How::Space(axis), (n < 3).then_some("Needs three or more"));
            }
            entry(self, ui, "Same size", How::SameSize, (n < 2).then_some("Needs two or more"));
        }
        self.offer_arrangement(pointed, focused, scope);
        if let Some(how) = chosen {
            if *scope == Scope::All {
                self.selection.clear();
                self.selected_group = None;
            }
            self.apply_arrangement(how, scope);
        }
    }

    fn apply_arrangement(&mut self, how: How, scope: &Scope) {
        self.withdraw_arrangement();
        // What was typed in an object is a step of its own.
        self.end_edit();
        let new = self.result(how, scope);
        // An arrangement changes no order.
        let both = self.doc.current().items().zip(new.items());
        let moved = both.filter(|(old, i)| old.rect() != i.rect() && !new.is_collapsed(i.group()));
        let moved: Vec<(String, Rect)> = moved.map(|(_, i)| (i.id().to_owned(), i.rect())).collect();
        self.edit_layout(|w| *w = new);
        if how == How::SameSize {
            self.sync_grids();
        }
        if *scope == Scope::All {
            self.fit_all();
            return;
        }
        let view = self.heading().visible(self.view.w, self.view.h);
        let away = moved.into_iter().filter(|(_, r)| !r.intersects(&view));
        self.canvas.arranging.away = away.map(|(id, _)| id).collect();
    }

    /// The workspace as an arrangement would leave it.
    pub(in crate::app) fn result(&self, how: How, scope: &Scope) -> Workspace {
        let mut w = self.doc.current().clone();
        if *scope == Scope::All {
            self.arrange_all(&mut w, how);
        } else {
            let ids = w.items().filter(|i| scope.holds(i)).map(|i| i.id().to_owned()).collect();
            self.arrange_items(&mut w, how, &ids);
        }
        w
    }

    fn arrange_all(&self, w: &mut Workspace, how: How) {
        if how == How::Place(Arrange::Balanced) && !w.groups.is_empty() {
            self.balance_groups(w);
            return;
        }
        let groups = w.groups.iter().map(|g| (Unit::Group(g.id.clone()), g.shown()));
        let loose = w.sessions.iter().map(Item::Session).chain(w.objects.iter().map(Item::Object));
        let loose = loose.filter(|i| i.group().is_none()).map(|i| (Unit::Item(i.id().to_owned()), i.rect()));
        let (units, rects): (Vec<_>, Vec<_>) = groups.chain(loose).unzip();
        let placed = self.placed(w, how, &units, &rects);
        let mut items = HashMap::new();
        for ((unit, old), new) in units.into_iter().zip(rects).zip(placed) {
            match unit {
                Unit::Group(id) => w.move_group(&id, new.x - old.x, new.y - old.y),
                Unit::Item(id) => drop(items.insert(id, new)),
            }
        }
        put(w, &items);
    }

    /// Everything as large as the window allows. Groups may change their columns for that.
    fn balance_groups(&self, w: &mut Workspace) {
        let same: fn(Rect) -> Rect = |r| r;
        let mut blocks = Vec::new();
        let mut members = Vec::new();
        for g in &w.groups {
            let (ids, rects) = in_order(w, |i| i.group() == Some(&g.id));
            if g.collapsed || g.sized || ids.is_empty() {
                blocks.push(Block { rects: vec![g.shown()], frame: same, shape: Shape::Fixed });
                members.push(Err((g.id.clone(), g.shown())));
            } else {
                blocks.push(Block { rects, frame: Group::frame, shape: Shape::Kept });
                members.push(Ok(ids));
            }
        }
        let (ids, rects) = in_order(w, |i| i.group().is_none());
        if !ids.is_empty() {
            blocks.push(Block { rects, frame: same, shape: Shape::Free });
            members.push(Ok(ids));
        }
        for (block, rects) in members.into_iter().zip(geo::arrange_blocks(&blocks, GAP, self.proportions())) {
            match block {
                Ok(ids) => put(w, &ids.into_iter().zip(rects).collect()),
                Err((id, old)) => w.move_group(&id, rects[0].x - old.x, rects[0].y - old.y),
            }
        }
        let open: Vec<_> = w.groups.iter().filter(|g| !g.collapsed).map(|g| g.id.clone()).collect();
        open.iter().for_each(|g| w.fit_group(g));
    }

    fn arrange_items(&self, w: &mut Workspace, how: How, ids: &HashSet<String>) {
        // Reading order keeps the arrangement predictable.
        let (order, old) = in_order(w, |i| ids.contains(i.id()));
        let units: Vec<_> = order.iter().cloned().map(Unit::Item).collect();
        let mut new = self.placed(w, how, &units, &old);
        let groups = w.items().filter(|i| ids.contains(i.id())).map(|i| i.group());
        let groups: HashSet<Option<&str>> = groups.collect();
        let one = groups.iter().next().filter(|_| groups.len() == 1);
        let within: Option<String> = one.copied().flatten().map(str::to_owned);
        // First beside the rest of the group, then the group as a whole beside everything else.
        let others = w.shown_items().filter(|i| !ids.contains(i.id()));
        let mut stays: Vec<Rect> = match &within {
            Some(g) => others.filter(|i| i.group() == Some(g)).map(|i| i.rect()).collect(),
            None => others.map(|i| i.rect()).collect(),
        };
        if within.is_none() {
            let holds = |g: &&Group| w.items().any(|i| i.group() == Some(&g.id) && ids.contains(i.id()));
            stays.extend(w.groups.iter().filter(|g| !holds(g)).map(Group::shown));
        }
        if let Some((dx, dy)) = way_out(&old, &new, &stays) {
            new.iter_mut().for_each(|r| *r = r.translated(dx, dy));
        }
        put(w, &order.iter().cloned().zip(new).collect());
        let Some(g) = within else {
            // Like after a drag, each one belongs to the group it is in now.
            let moved =
                order.iter().zip(&old).filter(|(id, old)| w.item(id).is_some_and(|i| i.rect() != **old));
            let moved: HashSet<&str> = moved.map(|(id, _)| id.as_str()).collect();
            w.settle(|id| moved.contains(id));
            return;
        };
        let frame = |w: &Workspace| w.group(&g).map(Group::shown).unwrap_or_default();
        let before = frame(w);
        w.fit_group(&g);
        let items = w.shown_items().filter(|i| i.group() != Some(&g)).map(|i| i.rect());
        let frames = w.groups.iter().filter(|o| o.id != g).map(Group::shown);
        let stays: Vec<Rect> = items.chain(frames).collect();
        if let Some((dx, dy)) = way_out(&[before], &[frame(w)], &stays) {
            w.move_group(&g, dx, dy);
        }
    }

    fn placed(&self, w: &Workspace, how: How, units: &[Unit], rects: &[Rect]) -> Vec<Rect> {
        match how {
            How::Place(how) => geo::arrange(rects, how, self.view.w / self.view.h.max(1.0)),
            How::Space(axis) => geo::space_evenly(rects, axis),
            How::SameSize => {
                let session = |u: &Unit| matches!(u, Unit::Item(id) if w.session(id).is_some());
                let sessions = units.iter().zip(rects).filter(|(u, _)| session(u)).map(|(_, r)| *r);
                // The grid of a terminal fills its frame, which the size of an object may not allow.
                let mut models: Vec<Rect> = sessions.collect();
                if models.is_empty() {
                    models = rects.to_vec();
                }
                let most = |side: fn(&Rect) -> f64| models.iter().map(side).fold(0.0, f64::max);
                geo::same_size(rects, (most(|r| r.w), most(|r| r.h)))
            }
            How::ByProject => self.clustered(rects, units, |u| project(w, u)),
            How::ByState => self.clustered(rects, units, |u| self.state(w, u)),
        }
    }

    /// One block for all with the same key, in the order of the keys.
    fn clustered(&self, rects: &[Rect], units: &[Unit], key: impl Fn(&Unit) -> Key) -> Vec<Rect> {
        let mut clusters: BTreeMap<Key, Vec<usize>> = BTreeMap::new();
        for i in geo::reading_order(rects) {
            clusters.entry(key(&units[i])).or_default().push(i);
        }
        let block = |members: &Vec<usize>| Block {
            rects: members.iter().map(|&i| rects[i]).collect(),
            frame: |r| r,
            shape: Shape::Free,
        };
        let blocks: Vec<_> = clusters.values().map(block).collect();
        let mut out = rects.to_vec();
        for (members, placed) in
            clusters.values().zip(geo::arrange_blocks(&blocks, APART, self.proportions()))
        {
            members.iter().zip(placed).for_each(|(&i, r)| out[i] = r);
        }
        out
    }

    /// A group has the most urgent state of its terminals.
    fn state(&self, w: &Workspace, unit: &Unit) -> Key {
        let key = |s: &Session| {
            let kind = self.status(s).kind;
            let rank = kind.priority().unwrap_or(if kind.stands_out() { 10 } else { 11 });
            (rank, kind.label().to_owned())
        };
        let found = match unit {
            Unit::Item(id) => w.session(id).map(key),
            Unit::Group(id) => w.members(id).map(key).min(),
        };
        found.unwrap_or((12, String::new()))
    }

    /// Of the part of the window that shows everything.
    fn proportions(&self) -> f64 {
        let free = self.free_area();
        free.w / free.h.max(1.0)
    }
}

/// Sessions and objects that are `wanted`, in reading order.
fn in_order(w: &Workspace, wanted: impl Fn(&Item<'_>) -> bool) -> (Vec<String>, Vec<Rect>) {
    let all: Vec<_> = w.items().filter(wanted).map(|i| (i.id().to_owned(), i.rect())).collect();
    let rects: Vec<Rect> = all.iter().map(|i| i.1).collect();
    geo::reading_order(&rects).into_iter().map(|i| all[i].clone()).unzip()
}

fn put(w: &mut Workspace, placed: &HashMap<String, Rect>) {
    for (id, rect, _) in w.frames_mut() {
        if let Some(r) = placed.get(id) {
            *rect = *r;
        }
    }
}

/// How far to the nearest free place, when frames would cover one of `stays` that they did not cover before.
fn way_out(old: &[Rect], new: &[Rect], stays: &[Rect]) -> Option<(f64, f64)> {
    let covers = |(old, new): (&Rect, &Rect)| stays.iter().any(|s| new.intersects(s) && !old.intersects(s));
    if !old.iter().zip(new).any(covers) {
        return None;
    }
    let area = bounds(new.iter().copied())?;
    let free = free_slot((area.w, area.h), area.center(), stays);
    Some((free.x - area.x, free.y - area.y))
}

/// Folder of a session, or the one that most sessions of a group have. What has none comes last.
fn project(w: &Workspace, unit: &Unit) -> Key {
    let found = match unit {
        Unit::Item(id) => w.session(id).and_then(Session::project),
        Unit::Group(id) => {
            let mut times: BTreeMap<String, usize> = BTreeMap::new();
            w.members(id).filter_map(Session::project).for_each(|p| *times.entry(p).or_default() += 1);
            // The first name among equals.
            times.into_iter().rev().max_by_key(|(_, n)| *n).map(|(name, _)| name)
        }
    };
    found.map_or((1, String::new()), |name| (0, name.to_lowercase()))
}
