//! Edits of the layout, with undo.

use super::{App, Start};
use crate::geometry::{self as geo, bounds, free_slot};
use crate::model::{self, Group, Session};

impl App {
    pub(super) fn select_only(&mut self, id: &str) {
        self.selection = vec![id.to_owned()];
        self.selected_group = None;
    }

    /// Applies a layout edit and records it for undo.
    pub(super) fn edit_layout(&mut self, f: impl FnOnce(&mut model::Workspace)) {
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

    pub(super) fn arrange(&mut self, how: geo::Arrange) {
        let aspect = self.view.w / self.view.h.max(1.0);
        let (selection, group) = (self.selection.clone(), self.selected_group.clone());
        self.edit_layout(|w| {
            let mut ids: Vec<String> = match &group {
                Some(g) => w.members(g).map(|s| s.id.clone()).collect(),
                None if selection.len() > 1 => selection,
                // Whole workspace: groups move as blocks, everything else individually.
                None => Vec::new(),
            };
            if ids.is_empty() {
                arrange_workspace(w, how, aspect);
                return;
            }
            // Reading order keeps the arrangement predictable.
            ids.sort_by(|a, b| {
                let key =
                    |i: &String| w.session(i).map_or((0.0, 0.0), |s| ((s.rect.y / 80.0).round(), s.rect.x));
                key(a).partial_cmp(&key(b)).unwrap_or(std::cmp::Ordering::Equal)
            });
            let rects: Vec<_> = ids.iter().filter_map(|i| w.session(i)).map(|s| s.rect).collect();
            for (id, r) in ids.iter().zip(geo::arrange(&rects, how, aspect)) {
                if let Some(s) = w.session_mut(id) {
                    s.rect = r;
                }
            }
            if let Some(g) = &group {
                w.fit_group(g);
            }
        });
        if self.selection.len() < 2 && self.selected_group.is_none() {
            self.fit_all();
        }
    }

    pub(super) fn align(&mut self, f: impl Fn(&mut geo::Rect, &geo::Rect)) {
        let ids = self.selection.clone();
        self.edit_layout(|w| {
            let Some(b) = bounds(ids.iter().filter_map(|i| w.session(i)).map(|s| s.rect)) else { return };
            for i in &ids {
                if let Some(s) = w.session_mut(i) {
                    f(&mut s.rect, &b);
                }
            }
        });
    }

    pub(super) fn group_selection(&mut self) {
        let ids = self.selection.clone();
        let mut created = None;
        self.edit_layout(|w| {
            let members = ids.iter().filter_map(|i| w.session(i));
            let project = members.clone().find_map(Session::project);
            if let Some(b) = bounds(members.map(|s| s.rect)) {
                let g = model::Group::new(project.unwrap_or_else(|| "Group".into()), b);
                for i in &ids {
                    if let Some(s) = w.session_mut(i) {
                        s.group = Some(g.id.clone());
                    }
                }
                created = Some(g.id.clone());
                w.groups.push(g);
                let used: Vec<String> = w.sessions.iter().filter_map(|s| s.group.clone()).collect();
                w.groups.retain(|g| used.contains(&g.id));
            }
        });
        if created.is_some() {
            self.selection.clear();
            self.selected_group = created;
        }
    }

    pub(super) fn duplicate(&mut self, ids: &[String]) {
        let mut last = None;
        for id in ids {
            let Some(s) = self.doc.current().session(id) else { continue };
            let mut copy = s.duplicate();
            let base = copy.name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end().to_owned();
            copy.name = self.doc.current().unique_name(if base.is_empty() { "Terminal" } else { &base });
            let taken: Vec<_> = self.doc.current().sessions.iter().map(|s| s.rect).collect();
            copy.rect = free_slot((s.rect.w, s.rect.h), s.rect.center(), &taken);
            let (id, group) = (copy.id.clone(), copy.group.clone());
            self.doc.current_mut().sessions.push(copy);
            self.start(&id, Start::Fresh);
            if let Some(g) = group {
                self.doc.current_mut().fit_group(&g);
            }
            last = Some(id);
        }
        // Once: the history would keep the view of every copy.
        if let Some(id) = last {
            self.select_only(&id);
            self.give_keyboard(&id);
            self.reveal(&id);
            self.touch();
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
            w.groups.push(copy);
        });
        self.fit_all();
    }
}

fn arrange_workspace(w: &mut model::Workspace, how: geo::Arrange, aspect: f64) {
    let groups: Vec<_> = w.groups.iter().map(|g| (g.id.clone(), g.shown())).collect();
    let loose: Vec<_> =
        w.sessions.iter().filter(|s| s.group.is_none()).map(|s| (s.id.clone(), s.rect)).collect();
    let rects: Vec<_> = groups.iter().chain(&loose).map(|x| x.1).collect();
    let placed = geo::arrange(&rects, how, aspect);
    for (i, (id, old)) in groups.iter().chain(&loose).enumerate() {
        let (dx, dy) = (placed[i].x - old.x, placed[i].y - old.y);
        if i < groups.len() {
            w.move_group(id, dx, dy);
        } else if let Some(s) = w.session_mut(id) {
            s.rect = s.rect.translated(dx, dy);
        }
    }
}
