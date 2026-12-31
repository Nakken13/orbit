//! Moving and resizing frames.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use eframe::egui::{CursorIcon, Modifiers, Pos2, Ui};

use super::{DEAD, Gesture};
use crate::app::objects::face;
use crate::app::{App, HEADER, MIN_SIZE, PAD};
use crate::geometry::{self as geo, Guide, snap};
use crate::model;

pub(in crate::app::canvas) struct Move {
    start: geo::Point,
    pub(super) held: Held,
    /// Original frames of all sessions and objects that move, and the area of the whole.
    pub(super) frames: HashMap<String, geo::Rect>,
    area: Option<geo::Rect>,
    /// Frames that stay, to snap to. Known from the first movement on.
    still: Option<Vec<geo::Rect>>,
    pub(super) before: model::Layout,
    pub(in crate::app::canvas) guides: Vec<Guide>,
    pub(super) moved: bool,
    /// Ctrl was held: what to do on release if the pointer never moved.
    pub(super) click: Option<CtrlClick>,
}

/// What the pointer took hold of.
#[derive(Clone)]
pub(super) enum Held {
    Item(String),
    Group(String, geo::Rect),
}

/// A Ctrl press on a terminal or an object, either the start of a move or a click with its own meaning.
pub(super) struct CtrlClick {
    pub(super) id: String,
    /// The click adds to the selection, or takes from it. Otherwise it is for the terminal.
    pub(super) selects: bool,
    pub(super) at: Pos2,
    pub(super) clicks: u8,
    pub(super) modifiers: Modifiers,
}

impl Move {
    /// The frame of what is held, and what changes if it is dropped here. A group joins no other.
    pub(in crate::app::canvas) fn landing(
        &self,
        w: &model::Workspace,
    ) -> Option<(geo::Rect, model::Landing)> {
        let Held::Item(id) = &self.held else { return None };
        let held = w.item(id).filter(|_| self.moved)?.rect();
        Some((held, w.landing(self.frames.keys().map(String::as_str))))
    }
}

impl App {
    /// Selects what is about to move, keeping a selection it belongs to. A terminal gets the keyboard.
    pub(super) fn grab(&mut self, id: &str) {
        if !self.selection.iter().any(|s| s == id) {
            self.select_only(id);
        }
        self.selected_group = None;
        if !self.hold_object(id) {
            self.give_keyboard(id);
        }
        self.raise(id);
    }

    /// Frames that change with that of `id`: the whole selection when it is part of it.
    pub(in crate::app) fn held_with(&self, id: &str) -> HashMap<String, geo::Rect> {
        let selected = self.selection.iter().any(|s| s == id);
        let all: HashSet<&str> =
            if selected { self.selection.iter().map(String::as_str).collect() } else { [id].into() };
        let items = self.doc.current().items().filter(|i| all.contains(i.id()));
        items.map(|i| (i.id().to_owned(), i.rect())).collect()
    }

    pub(in crate::app) fn raise(&mut self, id: &str) {
        if self.doc.current_mut().raise(id) {
            self.touch();
        }
    }

    pub(super) fn begin_move(&mut self, start: geo::Point, held: Held, frames: HashMap<String, geo::Rect>) {
        let area = match &held {
            Held::Group(_, r) => Some(*r),
            Held::Item(_) => geo::bounds(frames.values().copied()),
        };
        self.canvas.gesture = Gesture::Move(Move {
            start,
            held,
            frames,
            area,
            still: None,
            before: self.doc.current().layout(),
            guides: Vec::new(),
            moved: false,
            click: None,
        });
    }

    pub(super) fn drag_move(&mut self, ui: &Ui, mut mv: Move, at: geo::Point, m: Modifiers) -> Move {
        let zoom = self.doc.current().camera.zoom;
        let (mut dx, mut dy) = (at.x - mv.start.x, at.y - mv.start.y);
        // A small dead zone keeps clicks from nudging the layout.
        if !mv.moved && dx.hypot(dy) * zoom < DEAD {
            return mv;
        }
        if let Some(c) = mv.click.take() {
            self.grab(&c.id);
            // Like a header drag, undo restores positions and leaves the terminal in front.
            mv.before = self.doc.current().layout();
        }
        mv.moved = true;
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        mv.guides.clear();
        if self.settings.snapping
            && !m.alt
            && let Some(area) = mv.area
        {
            let (w, frames) = (self.doc.current(), &mv.frames);
            let still = mv.still.get_or_insert_with(|| {
                let still = |i: &model::Item<'_>| !frames.contains_key(i.id()) && !w.is_collapsed(i.group());
                w.items().filter(still).map(|i| i.rect()).collect()
            });
            let (sx, sy, guides) = snap(area.translated(dx, dy), still, 7.0 / zoom);
            (dx, dy) = (dx + sx, dy + sy);
            mv.guides = guides;
        }
        let w = self.doc.current_mut();
        for (id, rect, _) in w.frames_mut() {
            if let Some(r) = mv.frames.get(id) {
                *rect = r.translated(dx, dy);
            }
        }
        if let Held::Group(id, r) = &mv.held
            && let Some(g) = w.group_mut(id)
        {
            g.rect = r.translated(dx, dy);
        }
        mv
    }

    /// Moves the same edge of all `frames`, given as they were, by the same distance.
    pub(super) fn drag_resize(
        &mut self,
        frames: &HashMap<String, geo::Rect>,
        edge: (i8, i8),
        by: (f64, f64),
    ) {
        let (cw, ch) = (f64::from(self.cell.x), f64::from(self.cell.y));
        // Whole cells, so the grid always fills its frame.
        let fit = |size: f64, chrome: f64, cell: f64, min: f64| {
            (((size.max(min) - chrome) / cell).round() * cell + chrome).max(chrome + cell)
        };
        let cells = |w, h| (fit(w, 2.0 * PAD, cw, MIN_SIZE.0), fit(h, 2.0 * PAD + HEADER, ch, MIN_SIZE.1));
        let w = self.doc.current_mut();
        for o in &mut w.objects {
            if let Some(r) = frames.get(&o.id) {
                let min = face(&o.content).min_size();
                o.rect = stretch(*r, edge, by, |w, h| (w.max(min.0), h.max(min.1)));
            }
        }
        for s in &mut w.sessions {
            if let Some(r) = frames.get(&s.id) {
                s.rect = stretch(*r, edge, by, cells);
            }
        }
        self.follow_frames(frames, Duration::from_millis(80));
    }

    /// Gives terminals the grid of their frame, unless they got one within `pause`: programs redraw
    /// everything on each resize, and must not be flooded during a drag.
    pub(super) fn follow_frames(&mut self, frames: &HashMap<String, geo::Rect>, pause: Duration) {
        let sessions = self.doc.current().sessions.iter().filter(|s| frames.contains_key(&s.id));
        let grids: Vec<_> = sessions.map(|s| (s.id.clone(), self.grid_for(&s.rect))).collect();
        for (id, grid) in grids {
            if let Some(l) = self.live.get_mut(&id)
                && let Some(t) = &l.term
                && l.last_resize.elapsed() >= pause
            {
                l.last_resize = Instant::now();
                t.resize(grid);
            }
        }
    }
}

/// `rect` with one side or corner moved, in a size that fits. The opposite side stays.
fn stretch(
    rect: geo::Rect,
    edge: (i8, i8),
    by: (f64, f64),
    fit: impl Fn(f64, f64) -> (f64, f64),
) -> geo::Rect {
    if by == (0.0, 0.0) {
        // Also when it comes back: a size that does not fit whole cells stays as it was.
        return rect;
    }
    let (w, h) = fit(rect.w + by.0 * f64::from(edge.0), rect.h + by.1 * f64::from(edge.1));
    let mut r = rect;
    if edge.0 != 0 {
        r.w = w;
    }
    if edge.1 != 0 {
        r.h = h;
    }
    if edge.0 < 0 {
        r.x = rect.right() - w;
    }
    if edge.1 < 0 {
        r.y = rect.bottom() - h;
    }
    r
}
