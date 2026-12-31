//! From one session or object to the next with the keyboard.

use crate::app::App;
use crate::geometry::{Direction, Rect, neighbour, reading_order};
use crate::model::{Item, Workspace};

#[derive(Clone, Copy)]
pub(in crate::app) enum Step {
    To(Direction),
    Next,
    Previous,
}

impl App {
    /// Selects the next one that way. A terminal gets the keyboard when it can be typed in where the
    /// camera goes; otherwise the canvas has it, and never something without a sign of it.
    pub(in crate::app) fn go(&mut self, step: Step) {
        let Some((id, rect)) = self.next(step) else { return };
        if self.type_in(&id, rect) {
            return;
        }
        self.free_keyboard();
        self.select_only(&id);
        self.raise(&id);
        self.bring_into_view(rect);
    }

    /// Selects the nearest one in a direction, or adds it. The canvas keeps the keyboard.
    pub(in crate::app) fn select_toward(&mut self, to: Direction, add: bool) {
        let Some((id, rect)) = self.next(Step::To(to)) else { return };
        self.free_keyboard();
        if add {
            self.selected_group = None;
            // The next step begins at the last one.
            self.selection.retain(|s| *s != id);
            self.selection.push(id);
        } else {
            self.select_only(&id);
            self.raise(&id);
        }
        self.bring_into_view(rect);
    }

    /// Gives the keyboard to the terminal or object that was selected last.
    pub(in crate::app) fn open_selected(&mut self) {
        let w = self.doc.current();
        // A terminal in a collapsed group can still be shown.
        let there = |i: &Item<'_>| matches!(i, Item::Session(_)) || !w.is_collapsed(i.group());
        let Some(i) = self.selection.last().and_then(|id| w.item(id)).filter(there) else {
            self.info("Select a terminal or an object first");
            return;
        };
        let (id, rect, object) = (i.id().to_owned(), i.rect(), matches!(i, Item::Object(_)));
        if !object {
            if !self.type_in(&id, rect) {
                self.focus_session(&id);
            }
        } else if self.can_edit(&id) {
            self.begin_edit(&id);
        } else {
            self.info("This object cannot be edited");
        }
    }

    /// Gives the keyboard to a terminal after the smallest move that shows it, if it can be typed in from
    /// there. Tells whether it did.
    fn type_in(&mut self, id: &str, rect: Rect) -> bool {
        let w = self.doc.current();
        let types = self.live.get(id).is_some_and(|l| l.running())
            && w.session(id).is_some_and(|s| !w.is_hidden(s))
            && self.readable_from(id, self.view_showing(rect));
        if types {
            self.select_only(id);
            self.give_keyboard(id);
            self.raise(id);
            self.bring_into_view(rect);
            self.judge_in_place(id);
        }
        types
    }

    fn next(&self, step: Step) -> Option<(String, Rect)> {
        let w = self.doc.current();
        let mut items: Vec<_> = w.items().filter(|i| !w.is_collapsed(i.group())).collect();
        // The order of the workspace changes each time that one comes to the front.
        items.sort_unstable_by(|a, b| a.id().cmp(b.id()));
        let rects: Vec<Rect> = items.iter().map(Item::rect).collect();
        let here = self.active.as_ref().or(self.selection.last());
        let here = here.and_then(|id| items.iter().position(|i| i.id() == id));
        let there = match (here, step) {
            (None, _) => self.nearest_to_view(&rects),
            (Some(i), Step::To(d)) => neighbour(&rects, i, d),
            (Some(i), Step::Next | Step::Previous) => {
                let order = whole_groups_in_order(w, &items);
                let by = if matches!(step, Step::Next) { 1 } else { order.len() - 1 };
                order.iter().position(|j| *j == i).map(|at| order[(at + by) % order.len()])
            }
        };
        there.map(|i| (items[i].id().to_owned(), rects[i]))
    }

    /// The one to begin with: nearest to the selected group, or to the middle of the view.
    fn nearest_to_view(&self, rects: &[Rect]) -> Option<usize> {
        let group = self.selected_group.as_ref().and_then(|g| self.doc.current().group(g));
        let from = group.map_or(self.heading().visible(self.view.w, self.view.h), |g| g.shown()).center();
        let far = |r: &Rect| (r.center().x - from.x).hypot(r.center().y - from.y);
        (0..rects.len()).min_by(|&a, &b| far(&rects[a]).total_cmp(&far(&rects[b])))
    }
}

/// Reading order in which a group is read to its end, at its own place among the others.
fn whole_groups_in_order(w: &Workspace, items: &[Item<'_>]) -> Vec<usize> {
    let read = |all: Vec<usize>| {
        let rects: Vec<Rect> = all.iter().map(|i| items[*i].rect()).collect();
        reading_order(&rects).into_iter().map(move |i| all[i]).collect::<Vec<_>>()
    };
    let within = |g: &str| (0..items.len()).filter(|i| items[*i].group() == Some(g)).collect();
    let groups = w.groups.iter().map(|g| (g.rect, read(within(&g.id))));
    // An object may still name a group that is gone.
    let loose = |i: &usize| items[*i].group().is_none_or(|g| w.group(g).is_none());
    let loose = (0..items.len()).filter(loose).map(|i| (items[i].rect(), vec![i]));
    let (places, blocks): (Vec<_>, Vec<_>) = groups.chain(loose).unzip();
    reading_order(&places).into_iter().flat_map(|b| blocks[b].iter().copied()).collect()
}
