//! Moving and resizing frames.

use std::time::{Duration, Instant};

use eframe::egui::{CursorIcon, Modifiers, Pos2, Ui};

use super::Gesture;
use crate::app::{App, HEADER, MIN_SIZE, PAD};
use crate::geometry::{self as geo, Guide, snap};
use crate::model;

pub(in crate::app::canvas) struct Move {
    start: geo::Point,
    /// Original rectangles of everything that moves.
    pub(super) sessions: Vec<(String, geo::Rect)>,
    pub(super) group: Option<(String, geo::Rect)>,
    pub(super) before: model::Layout,
    pub(in crate::app::canvas) guides: Vec<Guide>,
    pub(super) moved: bool,
    /// Ctrl was held: what to do on release if the pointer never moved.
    pub(super) click: Option<CtrlClick>,
}

/// A Ctrl press on a terminal, either the start of a move or a click with its own meaning.
pub(super) struct CtrlClick {
    pub(super) id: String,
    pub(super) header: bool,
    pub(super) at: Pos2,
    pub(super) clicks: u8,
    pub(super) modifiers: Modifiers,
}

impl App {
    /// Activates a terminal that is about to move, keeping a selection it belongs to.
    pub(super) fn grab(&mut self, id: &str) {
        if !self.selection.iter().any(|s| s == id) {
            self.select_only(id);
        }
        self.selected_group = None;
        self.active = Some(id.to_owned());
        self.raise(id);
    }

    /// Terminals that move with `id`: the whole selection when it is part of it.
    pub(super) fn moving_with(&self, id: &str) -> Vec<(String, geo::Rect)> {
        let selected = self.selection.iter().any(|s| s == id);
        self.doc
            .current()
            .sessions
            .iter()
            .filter(|s| if selected { self.selection.contains(&s.id) } else { s.id == id })
            .map(|s| (s.id.clone(), s.rect))
            .collect()
    }

    pub(super) fn raise(&mut self, id: &str) {
        if self.doc.current().sessions.last().is_some_and(|s| s.id != id) {
            self.doc.current_mut().raise(id);
            self.touch();
        }
    }

    pub(super) fn begin_move(
        &mut self,
        start: geo::Point,
        sessions: Vec<(String, geo::Rect)>,
        group: Option<(String, geo::Rect)>,
    ) {
        let before = self.doc.current().layout();
        self.canvas.gesture = Gesture::Move(Move {
            start,
            sessions,
            group,
            before,
            guides: Vec::new(),
            moved: false,
            click: None,
        });
    }

    pub(super) fn drag_move(&mut self, ui: &Ui, mut mv: Move, at: geo::Point, m: Modifiers) -> Move {
        let zoom = self.doc.current().camera.zoom;
        let (mut dx, mut dy) = (at.x - mv.start.x, at.y - mv.start.y);
        // A small dead zone keeps clicks from nudging the layout.
        if !mv.moved && dx.hypot(dy) * zoom < 4.0 {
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
        let moving = mv.group.as_ref().map(|g| g.1).or_else(|| geo::bounds(mv.sessions.iter().map(|s| s.1)));
        if self.settings.snapping
            && !m.alt
            && let Some(b) = moving
        {
            let w = self.doc.current();
            let others: Vec<_> = w
                .sessions
                .iter()
                .filter(|s| !w.is_hidden(s) && !mv.sessions.iter().any(|x| x.0 == s.id))
                .map(|s| s.rect)
                .collect();
            let (sx, sy, guides) = snap(b.translated(dx, dy), &others, 7.0 / zoom);
            (dx, dy) = (dx + sx, dy + sy);
            mv.guides = guides;
        }
        let w = self.doc.current_mut();
        for (id, r) in &mv.sessions {
            if let Some(s) = w.session_mut(id) {
                s.rect = r.translated(dx, dy);
            }
        }
        if let Some((id, r)) = &mv.group
            && let Some(g) = w.group_mut(id)
        {
            g.rect = r.translated(dx, dy);
        }
        mv
    }

    pub(super) fn drag_resize(&mut self, id: &str, edge: (i8, i8), rect: geo::Rect, by: (f64, f64)) {
        let (cw, ch) = (f64::from(self.cell.x), f64::from(self.cell.y));
        // Whole cells, so the grid always fills its frame.
        let fit = |size: f64, chrome: f64, cell: f64, min: f64| {
            (((size.max(min) - chrome) / cell).round() * cell + chrome).max(chrome + cell)
        };
        let mut r = rect;
        if edge.0 != 0 {
            r.w = fit(rect.w + by.0 * f64::from(edge.0), 2.0 * PAD, cw, MIN_SIZE.0);
        }
        if edge.1 != 0 {
            r.h = fit(rect.h + by.1 * f64::from(edge.1), 2.0 * PAD + HEADER, ch, MIN_SIZE.1);
        }
        if edge.0 < 0 {
            r.x = rect.right() - r.w;
        }
        if edge.1 < 0 {
            r.y = rect.bottom() - r.h;
        }
        if let Some(s) = self.doc.current_mut().session_mut(id) {
            s.rect = r;
        }
        let grid = self.grid_for(&r);
        if let Some(l) = self.live.get_mut(id)
            && let Some(t) = &l.term
            && l.last_resize.elapsed() > Duration::from_millis(80)
        {
            // Programs redraw everything on each resize; do not flood them during the drag.
            l.last_resize = Instant::now();
            t.resize(grid);
        }
    }
}
