//! Edits of the layout, with undo.

use std::collections::{HashMap, HashSet};

use super::{App, Start};
use crate::geometry::{self as geo, Rect, bounds};
use crate::model::{self, Group, Item, Session, Workspace};
use crate::objects::Object;

impl App {
    pub(super) fn select_only(&mut self, id: &str) {
        self.selection = vec![id.to_owned()];
        self.selected_group = None;
    }

    /// Selects copies that were just made. None of them gets the keyboard.
    pub(super) fn select_copies(&mut self, ids: Vec<String>) {
        self.selection = ids;
        self.selected_group = None;
        self.active = None;
    }

    /// Applies a layout edit and records it for undo. What was typed in an object is a step of its own,
    /// before this one.
    pub(super) fn edit_layout(&mut self, f: impl FnOnce(&mut model::Workspace)) {
        self.end_edit();
        let before = self.doc.current().layout();
        f(self.doc.current_mut());
        self.record(before);
    }

    pub(super) fn record(&mut self, before: model::Layout) {
        let w = self.doc.current();
        let (id, after) = (w.id.clone(), w.layout());
        self.history.entry(id).or_default().record(before, &after);
        self.touch();
    }

    /// The terminal in use, or the first one that is selected.
    pub(super) fn chosen_terminal(&self) -> Option<String> {
        let w = self.doc.current();
        let selected = self.selection.iter().find(|id| w.session(id).is_some());
        self.active.as_ref().or(selected).cloned()
    }

    /// Places the selected group or items, or the whole workspace when fewer than two are selected.
    pub(super) fn arrange(&mut self, how: geo::Arrange) {
        let aspect = self.view.w / self.view.h.max(1.0);
        let group = self.selected_group.clone().filter(|g| self.doc.current().group(g).is_some());
        if group.is_none() && self.selection.len() < 2 {
            self.edit_layout(|w| arrange_workspace(w, how, aspect));
            self.fit_all();
            return;
        }
        let selection: HashSet<String> = self.selection.iter().cloned().collect();
        self.edit_layout(|w| {
            let chosen = w.items().filter(|i| match &group {
                Some(g) => i.group() == Some(g),
                None => selection.contains(i.id()),
            });
            let mut frames: Vec<_> = chosen.map(|i| (i.id().to_owned(), i.rect())).collect();
            // Reading order keeps the arrangement predictable.
            let key = |r: &Rect| ((r.y / 80.0).round(), r.x);
            frames.sort_by(|a, b| key(&a.1).partial_cmp(&key(&b.1)).unwrap_or(std::cmp::Ordering::Equal));
            let (ids, rects): (Vec<_>, Vec<_>) = frames.into_iter().unzip();
            let placed: HashMap<_, _> = ids.into_iter().zip(geo::arrange(&rects, how, aspect)).collect();
            for (id, rect, _) in w.frames_mut() {
                if let Some(r) = placed.get(id) {
                    *rect = *r;
                }
            }
            if let Some(g) = &group {
                w.fit_group(g);
            }
        });
    }

    pub(super) fn align(&mut self, f: impl Fn(&mut Rect, &Rect)) {
        let ids: HashSet<String> = self.selection.iter().cloned().collect();
        self.edit_layout(|w| {
            let chosen = w.items().filter(|i| ids.contains(i.id()));
            let Some(b) = bounds(chosen.map(|i| i.rect())) else { return };
            for (_, rect, _) in w.frames_mut().filter(|(id, ..)| ids.contains(*id)) {
                f(rect, &b);
            }
        });
    }

    /// Moves `id`, and the selection when it is part of it, over or under everything else.
    pub(super) fn restack(&mut self, id: &str, front: bool) {
        let all = self.held_with(id);
        let w = self.doc.current_mut();
        let ids: Vec<_> =
            w.stack().iter().map(|i| i.id().to_owned()).filter(|i| all.contains_key(i)).collect();
        // The last one ends up furthest, which keeps their own order.
        if front {
            for id in &ids {
                w.raise(id);
            }
        } else {
            ids.iter().rev().for_each(|id| w.lower(id));
        }
        self.touch();
    }

    pub(super) fn group_selection(&mut self) {
        let ids: HashSet<String> = self.selection.iter().cloned().collect();
        let mut created = None;
        self.edit_layout(|w| {
            let project = w.sessions.iter().filter(|s| ids.contains(&s.id)).find_map(Session::project);
            let chosen = w.items().filter(|i| ids.contains(i.id()));
            let Some(b) = bounds(chosen.map(|i| i.rect())) else { return };
            let g = Group::new(project.unwrap_or_else(|| "Group".into()), b);
            for (_, _, group) in w.frames_mut().filter(|(id, ..)| ids.contains(*id)) {
                *group = Some(g.id.clone());
            }
            created = Some(g.id.clone());
            w.groups.push(g);
            let used: HashSet<String> = w.items().filter_map(|i| i.group().map(Into::into)).collect();
            w.groups.retain(|g| used.contains(&g.id));
        });
        if created.is_some() {
            self.selection.clear();
            self.selected_group = created;
        }
    }

    pub(super) fn ungroup(&mut self, id: &str) {
        self.edit_layout(|w| {
            for (_, _, group) in w.frames_mut() {
                group.take_if(|g| g == id);
            }
            w.groups.retain(|g| g.id != id);
        });
        self.selected_group = None;
    }

    /// Copies sessions and objects to the nearest free place, arranged as they are. The new sessions
    /// are started. Undo removes the new objects only: it never ends a program.
    pub(super) fn duplicate(&mut self, ids: &[String]) {
        let w = self.doc.current();
        let chosen: Vec<_> = w.stack().into_iter().filter(|i| ids.iter().any(|id| id == i.id())).collect();
        let Some(area) = bounds(chosen.iter().map(Item::rect)) else { return };
        let to = w.free_slot((area.w, area.h), area.center());
        let (dx, dy) = (to.x - area.x, to.y - area.y);
        let mut sessions = Vec::new();
        let mut objects = Vec::new();
        for i in chosen {
            match i {
                Item::Session(s) => {
                    sessions.push(Session { rect: s.rect.translated(dx, dy), ..s.duplicate() })
                }
                Item::Object(o) => objects.push(Object { rect: o.rect.translated(dx, dy), ..o.duplicate() }),
            }
        }
        let keyboard = sessions.last().filter(|_| objects.is_empty()).map(|s| s.id.clone());
        let copies = sessions.iter().map(|s| &s.id).chain(objects.iter().map(|o| &o.id)).cloned().collect();
        for mut copy in sessions {
            let w = self.doc.current_mut();
            let base = copy.name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
            copy.name = w.unique_name(if base.is_empty() { "Terminal" } else { base });
            let (id, group) = (copy.id.clone(), copy.group.clone());
            w.sessions.push(copy);
            if let Some(g) = group {
                w.fit_group(&g);
            }
            self.start(&id, Start::Fresh);
        }
        if !objects.is_empty() {
            self.add_objects(objects);
        }
        self.select_copies(copies);
        if let Some(id) = keyboard {
            self.give_keyboard(&id);
        }
        // Once: the history would keep the view of every copy.
        self.reveal_area(to);
        self.touch();
    }

    /// Puts new objects above everything else, the last one highest. One without a group joins the group
    /// that it lies in.
    pub(super) fn add_objects(&mut self, objects: Vec<Object>) {
        self.edit_layout(|w| {
            let mut groups = HashSet::new();
            for mut o in objects {
                o.group = o.group.or_else(|| w.group_at(o.rect.center()).map(|g| g.id.clone()));
                groups.extend(o.group.clone());
                w.add_object(o);
            }
            groups.iter().for_each(|g| w.fit_group(g));
        });
    }

    /// Removes sessions and objects. Undo brings the objects back, in one step.
    pub(super) fn delete(&mut self, ids: &[String]) {
        let w = self.doc.current();
        let (objects, sessions): (HashSet<&String>, HashSet<&String>) =
            ids.iter().partition(|id| w.object(id).is_some());
        sessions.iter().for_each(|id| self.remove_session(id));
        if !objects.is_empty() {
            self.edit_layout(|w| w.objects.retain(|o| !objects.contains(&o.id)));
            self.selection.retain(|id| !objects.contains(id));
        }
    }

    pub(super) fn toggle_group(&mut self, id: &str) {
        self.edit_layout(|w| {
            if let Some(g) = w.group_mut(id) {
                g.collapsed = !g.collapsed;
            }
        });
        // A hidden terminal must not keep the keyboard.
        if let Some(a) = self.active.clone()
            && self.doc.current().session(&a).is_some_and(|s| self.doc.current().is_hidden(s))
        {
            self.active = None;
        }
    }

    /// Copies members and layout next to the original. The copies are not started.
    pub(super) fn duplicate_group(&mut self, g: &Group) {
        self.edit_layout(|w| {
            let area = w.content().unwrap_or(g.rect);
            let dx = area.right() + 2.0 * geo::GAP - g.rect.x;
            let mut copy = Group::new(format!("{} copy", g.name), g.rect);
            copy.rect = g.rect.translated(dx, 0.0);
            (copy.accent, copy.dir) = (g.accent, g.dir.clone());
            let members: Vec<_> = w.members(&g.id).map(crate::model::Session::duplicate).collect();
            for mut s in members {
                s.rect = s.rect.translated(dx, 0.0);
                s.group = Some(copy.id.clone());
                s.name = w.unique_name(&s.name);
                w.sessions.push(s);
            }
            let objects = w.objects.iter().filter(|o| o.group.as_ref() == Some(&g.id));
            let place = |o: &Object| Object {
                rect: o.rect.translated(dx, 0.0),
                group: Some(copy.id.clone()),
                ..o.duplicate()
            };
            let objects: Vec<_> = objects.map(place).collect();
            w.objects.extend(objects);
            w.groups.push(copy);
        });
        self.fit_all();
    }
}

/// Groups move as blocks, everything else individually.
fn arrange_workspace(w: &mut Workspace, how: geo::Arrange, aspect: f64) {
    let groups: Vec<_> = w.groups.iter().map(|g| (g.id.clone(), g.shown())).collect();
    let sessions = w.sessions.iter().map(Item::Session).chain(w.objects.iter().map(Item::Object));
    let loose: Vec<_> =
        sessions.filter(|i| i.group().is_none()).map(|i| (i.id().to_owned(), i.rect())).collect();
    let rects: Vec<_> = groups.iter().chain(&loose).map(|x| x.1).collect();
    let mut placed = geo::arrange(&rects, how, aspect).into_iter();
    for ((id, old), new) in groups.iter().zip(&mut placed) {
        w.move_group(id, new.x - old.x, new.y - old.y);
    }
    let placed: HashMap<_, _> = loose.into_iter().map(|(id, _)| id).zip(placed).collect();
    for (id, rect, _) in w.frames_mut() {
        if let Some(r) = placed.get(id) {
            *rect = *r;
        }
    }
}
