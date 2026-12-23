//! The infinite canvas: hit testing, gestures and drawing of groups and terminal frames.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point as Cell, Side};
use alacritty_terminal::selection::SelectionType;
use alacritty_terminal::term::TermMode;
use eframe::egui::{
    self, Align2, Color32, CursorIcon, Event, Modifiers, MouseWheelUnit, Painter, PointerButton, Pos2, Rect,
    Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use super::status::{Kind as StatusKind, Status};
use super::widgets::{elided, measure, quantize, status_pill, text};
use super::{App, HEADER, MIN_SIZE, PAD, Start};
use crate::geometry::{self as geo, Detail, Guide, detail, point, snap};
use crate::icons::{self, Icon};
use crate::model::{self, GROUP_TITLE, Session};
use crate::terminal::NEVER;
use crate::terminal::input::{MouseEvent, encode_mouse};
use crate::terminal::render::{CursorLook, Spec, cell_size, last_content_row};
use crate::theme;

#[derive(Default)]
pub struct State {
    gesture: Gesture,
    clicks: Option<(Instant, Pos2, u8)>,
    /// Areas of buttons drawn inside frames last pass; presses there are not canvas gestures.
    buttons: Vec<Rect>,
    /// Cell last reported to a program that tracks pointer motion.
    reported: Option<(usize, usize)>,
    pub menu: Menu,
}

#[derive(Clone, Default, PartialEq)]
pub enum Menu {
    #[default]
    Canvas,
    Session(String),
    Group(String),
}

#[derive(Default)]
enum Gesture {
    #[default]
    None,
    Pan,
    Marquee {
        from: geo::Point,
        keep: Vec<String>,
    },
    Move(Move),
    Resize {
        id: String,
        edge: (i8, i8),
        start: geo::Point,
        rect: geo::Rect,
        before: model::Layout,
    },
    Text {
        id: String,
    },
    Report {
        id: String,
        button: u8,
    },
}

struct Move {
    start: geo::Point,
    /// Original rectangles of everything that moves.
    sessions: Vec<(String, geo::Rect)>,
    group: Option<(String, geo::Rect)>,
    before: model::Layout,
    guides: Vec<Guide>,
    moved: bool,
    /// Ctrl was held: what to do on release if the pointer never moved.
    click: Option<CtrlClick>,
}

/// A Ctrl press on a terminal, either the start of a move or a click with its own meaning.
struct CtrlClick {
    id: String,
    header: bool,
    at: Pos2,
    clicks: u8,
    modifiers: Modifiers,
}

#[derive(Clone, Debug, PartialEq)]
enum Hit {
    Canvas,
    Header(String),
    Body(String),
    Edge(String, (i8, i8)),
    GroupTitle(String),
}

fn to_egui(r: geo::Rect) -> Rect {
    Rect::from_min_size(pos2(r.x as f32, r.y as f32), vec2(r.w as f32, r.h as f32))
}

fn world(p: Pos2) -> geo::Point {
    point(p.x.into(), p.y.into())
}

impl App {
    fn screen_rect(&self, r: geo::Rect) -> Rect {
        let ppp = self.ctx.pixels_per_point();
        let snap = |v: f32| (v * ppp).round() / ppp;
        let r = to_egui(self.doc.current().camera.rect_to_screen(r));
        Rect::from_min_max(pos2(snap(r.min.x), snap(r.min.y)), pos2(snap(r.max.x), snap(r.max.y)))
    }

    fn zoom(&self) -> f32 {
        self.doc.current().camera.zoom as f32
    }

    fn detail_of(&self, id: &str) -> Detail {
        self.live.get(id).and_then(|l| l.detail).unwrap_or_else(|| {
            let z = self.doc.current().camera.zoom;
            let r = self.doc.current().session(id).map_or(geo::Rect::default(), |s| s.rect);
            detail(z, r.w * z, r.h * z, None)
        })
    }

    fn header_height(&self, d: Detail) -> f32 {
        match d {
            Detail::Interactive => HEADER as f32 * self.zoom(),
            Detail::Preview => 26.0,
            Detail::Overview => f32::MAX,
        }
    }

    fn group_title_rect(&self, g: &model::Group) -> Rect {
        let r = self.screen_rect(g.shown());
        let h = if g.collapsed { r.height() } else { GROUP_TITLE as f32 * self.zoom() };
        if h < 22.0 {
            // Too small to hold text: the title sits on top of the frame instead.
            return Rect::from_min_max(pos2(r.left(), r.top() - 22.0), pos2(r.right(), r.top()));
        }
        Rect::from_min_size(r.min, vec2(r.width(), h))
    }

    fn hit(&self, p: Pos2) -> Hit {
        let w = self.doc.current();
        for s in w.sessions.iter().rev().filter(|s| !w.is_hidden(s)) {
            let r = self.screen_rect(s.rect);
            if !r.expand(5.0).contains(p) {
                continue;
            }
            // Resizing needs a frame large enough to aim at its edges.
            if r.width() > 120.0 {
                let side = |v: f32, lo: f32, hi: f32| i8::from(v > hi - 5.0) - i8::from(v < lo + 5.0);
                let corner = |v: f32, lo: f32, hi: f32| i8::from(v > hi - 14.0) - i8::from(v < lo + 14.0);
                let mut edge = (side(p.x, r.left(), r.right()), side(p.y, r.top(), r.bottom()));
                if edge.0 != 0 || edge.1 != 0 {
                    if edge.0 == 0 {
                        edge.0 = corner(p.x, r.left(), r.right());
                    }
                    if edge.1 == 0 {
                        edge.1 = corner(p.y, r.top(), r.bottom());
                    }
                    return Hit::Edge(s.id.clone(), edge);
                }
            }
            if r.contains(p) {
                let header = self.header_height(self.detail_of(&s.id));
                return if p.y < r.top() + header {
                    Hit::Header(s.id.clone())
                } else {
                    Hit::Body(s.id.clone())
                };
            }
        }
        w.groups
            .iter()
            .rev()
            .find(|g| self.group_title_rect(g).contains(p))
            .map_or(Hit::Canvas, |g| Hit::GroupTitle(g.id.clone()))
    }

    /// Terminal cell under a screen position: viewport column and row, and the half of the cell.
    fn cell_at(&self, id: &str, p: Pos2) -> Option<(usize, usize, Side)> {
        let s = self.doc.current().session(id)?;
        let size = self.terminal(id)?.size();
        let origin = self.content_origin(s);
        let cell = self.cell * self.zoom();
        let (x, y) = ((p.x - origin.x) / cell.x, (p.y - origin.y) / cell.y);
        let col = x.floor().clamp(0.0, f32::from(size.cols) - 1.0);
        let row = y.floor().clamp(0.0, f32::from(size.rows) - 1.0);
        let side = if x - col < 0.5 { Side::Left } else { Side::Right };
        Some((col as usize, row as usize, side))
    }

    fn content_origin(&self, s: &Session) -> Pos2 {
        let r = self.screen_rect(s.rect);
        let ppp = self.ctx.pixels_per_point();
        let z = self.zoom();
        let snap = |v: f32| (v * ppp).round() / ppp;
        pos2(snap(r.left() + PAD as f32 * z), snap(r.top() + (HEADER + PAD) as f32 * z))
    }

    // ---- Interaction ----------------------------------------------------------------------------

    pub(super) fn draw_canvas(&mut self, ui: &mut Ui) {
        let area = ui.max_rect();
        let response = ui.interact(area, ui.scope_id().with("canvas"), Sense::click_and_drag());
        self.gestures(ui, &response);
        self.paint(ui, area);
        if response.secondary_clicked()
            && let Some(p) = response.interact_pointer_pos()
        {
            self.open_menu_at(p);
        }
        response.context_menu(|ui| self.context_menu(ui));
    }

    fn open_menu_at(&mut self, p: Pos2) {
        self.canvas.menu = match self.hit(p) {
            Hit::Canvas => Menu::Canvas,
            Hit::GroupTitle(g) => {
                self.selection.clear();
                self.selected_group = Some(g.clone());
                Menu::Group(g)
            }
            Hit::Header(id) | Hit::Body(id) | Hit::Edge(id, _) => {
                if !self.selection.contains(&id) {
                    self.select_only(&id);
                }
                Menu::Session(id)
            }
        };
    }

    fn gestures(&mut self, ui: &Ui, response: &egui::Response) {
        let (pointer, events, modifiers, space) = ui.input(|i| {
            let relevant: Vec<Event> = i
                .events
                .iter()
                .filter(|e| {
                    matches!(e, Event::PointerButton { .. } | Event::MouseWheel { .. } | Event::Zoom(_))
                })
                .cloned()
                .collect();
            (i.pointer.latest_pos(), relevant, i.modifiers, i.key_down(egui::Key::Space))
        });
        let over = response.contains_pointer();
        for e in events {
            match e {
                Event::PointerButton { pos, button, pressed: true, modifiers } if over => {
                    self.press(ui, pos, button, modifiers, space);
                }
                Event::PointerButton { pos, button, pressed: false, modifiers } => {
                    self.release(pos, button, modifiers);
                }
                Event::MouseWheel { unit, delta, modifiers, .. } if over => {
                    self.wheel(pointer.unwrap_or_default(), unit, delta, modifiers);
                }
                Event::Zoom(f) if over => self.zoom_toward(pointer.unwrap_or_default(), f.into()),
                _ => {}
            }
        }
        if let Some(p) = pointer {
            self.drag(ui, p, modifiers);
            if over {
                self.hover(ui, p, modifiers, space);
            }
        }
    }

    fn press(&mut self, ui: &Ui, p: Pos2, button: PointerButton, m: Modifiers, space: bool) {
        if self.canvas.buttons.iter().any(|r| r.contains(p)) {
            return;
        }
        ui.ctx().memory_mut(|mem| {
            if let Some(f) = mem.focused() {
                mem.surrender_focus(f);
            }
        });
        let keyboard_in_terminal = self.keyboard_target(ui.ctx()).is_some();
        if button == PointerButton::Middle
            || (button == PointerButton::Primary && space && !keyboard_in_terminal)
        {
            self.flight = None;
            self.zoom_goal = None;
            self.canvas.gesture = Gesture::Pan;
            return;
        }
        if button != PointerButton::Primary {
            return;
        }
        let clicks = match self.canvas.clicks {
            Some((t, at, n)) if t.elapsed() < Duration::from_millis(400) && at.distance(p) < 5.0 => n % 3 + 1,
            _ => 1,
        };
        self.canvas.clicks = Some((Instant::now(), p, clicks));
        let at = self.doc.current().camera.to_world(world(p));
        let toggle = m.shift || m.ctrl;
        match self.hit(p) {
            hit @ (Hit::Header(_) | Hit::Body(_)) if m.ctrl && !m.shift => {
                let header = matches!(hit, Hit::Header(_));
                let (Hit::Header(id) | Hit::Body(id)) = hit else { return };
                let sessions = self.moving_with(&id);
                self.begin_move(at, sessions, None);
                if let Gesture::Move(mv) = &mut self.canvas.gesture {
                    mv.click = Some(CtrlClick { id, header, at: p, clicks, modifiers: m });
                }
            }
            Hit::Canvas => {
                self.active = None;
                self.selected_group = None;
                if !toggle {
                    self.selection.clear();
                }
                self.canvas.gesture = Gesture::Marquee { from: at, keep: self.selection.clone() };
            }
            Hit::GroupTitle(id) => {
                self.active = None;
                self.selection.clear();
                self.selected_group = Some(id.clone());
                if clicks == 2 {
                    self.focus_group(&id);
                    return;
                }
                let w = self.doc.current();
                let sessions = w.members(&id).map(|s| (s.id.clone(), s.rect)).collect();
                let group = w.group(&id).map(|g| (id, g.rect));
                self.begin_move(at, sessions, group);
            }
            Hit::Edge(id, edge) => {
                self.select_only(&id);
                let w = self.doc.current();
                if let Some(rect) = w.session(&id).map(|s| s.rect) {
                    let before = w.layout();
                    self.canvas.gesture = Gesture::Resize { id, edge, start: at, rect, before };
                }
            }
            Hit::Header(id) => {
                if toggle {
                    self.toggle_selected(id);
                    return;
                }
                if clicks == 2 {
                    self.focus_session(&id);
                    return;
                }
                self.grab(&id);
                let sessions = self.moving_with(&id);
                self.begin_move(at, sessions, None);
            }
            Hit::Body(id) => self.press_body(&id, p, clicks, m),
        }
    }

    fn toggle_selected(&mut self, id: String) {
        if let Some(i) = self.selection.iter().position(|s| *s == id) {
            self.selection.remove(i);
        } else {
            self.selection.push(id);
        }
    }

    /// Activates a terminal that is about to move, keeping a selection it belongs to.
    fn grab(&mut self, id: &str) {
        if !self.selection.iter().any(|s| s == id) {
            self.select_only(id);
        }
        self.selected_group = None;
        self.active = Some(id.to_owned());
        self.raise(id);
    }

    /// Terminals that move with `id`: the whole selection when it is part of it.
    fn moving_with(&self, id: &str) -> Vec<(String, geo::Rect)> {
        let selected = self.selection.iter().any(|s| s == id);
        self.doc
            .current()
            .sessions
            .iter()
            .filter(|s| if selected { self.selection.contains(&s.id) } else { s.id == id })
            .map(|s| (s.id.clone(), s.rect))
            .collect()
    }

    fn raise(&mut self, id: &str) {
        if self.doc.current().sessions.last().is_some_and(|s| s.id != id) {
            self.doc.current_mut().raise(id);
            self.touch();
        }
    }

    fn begin_move(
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

    fn press_body(&mut self, id: &str, p: Pos2, clicks: u8, m: Modifiers) {
        let was_active = self.active.as_deref() == Some(id);
        if self.detail_of(id) != Detail::Interactive {
            if clicks == 2 {
                self.focus_session(id);
                return;
            }
            self.active = Some(id.to_owned());
            self.select_only(id);
            self.raise(id);
            return;
        }
        self.active = Some(id.to_owned());
        self.select_only(id);
        self.raise(id);
        let Some((col, row, side)) = self.cell_at(id, p) else { return };
        if m.ctrl && self.open_link(id, col, row) {
            return;
        }
        let Some(t) = self.terminal(id) else { return };
        let mode = t.mode();
        // The first click only activates, so it cannot press something inside the program.
        // Shift always selects text, even when the program tracks the mouse.
        if was_active && !m.shift && mode.intersects(TermMode::MOUSE_MODE) && t.pty().is_running() {
            if let Some(b) = encode_mouse(MouseEvent::Press(0), col, row, m, mode) {
                self.send(id, &b);
            }
            self.canvas.reported = Some((col, row));
            self.canvas.gesture = Gesture::Report { id: id.to_owned(), button: 0 };
            return;
        }
        if mode.intersects(TermMode::MOUSE_MODE) && !m.shift {
            return;
        }
        let kind = match clicks {
            1 => SelectionType::Simple,
            2 => SelectionType::Semantic,
            _ => SelectionType::Lines,
        };
        let at = grid_point(t, col, row);
        t.start_selection(kind, at, side);
        self.canvas.gesture = Gesture::Text { id: id.to_owned() };
    }

    fn drag(&mut self, ui: &Ui, p: Pos2, m: Modifiers) {
        let delta = ui.input(|i| i.pointer.delta());
        let camera = self.doc.current().camera;
        let at = camera.to_world(world(p));
        let gesture = std::mem::take(&mut self.canvas.gesture);
        self.canvas.gesture = match gesture {
            Gesture::None => Gesture::None,
            Gesture::Pan => {
                if delta != Vec2::ZERO {
                    self.doc.current_mut().camera.pan(delta.x.into(), delta.y.into());
                    self.touch();
                }
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                Gesture::Pan
            }
            Gesture::Marquee { from, keep } => {
                let area = geo::Rect::from_corners(from, at);
                if area.w * camera.zoom > 4.0 || area.h * camera.zoom > 4.0 {
                    let w = self.doc.current();
                    let mut chosen = keep.clone();
                    chosen.extend(
                        w.sessions
                            .iter()
                            .filter(|s| !w.is_hidden(s) && s.rect.intersects(&area) && !keep.contains(&s.id))
                            .map(|s| s.id.clone()),
                    );
                    self.selection = chosen;
                }
                Gesture::Marquee { from, keep }
            }
            Gesture::Move(mv) => Gesture::Move(self.drag_move(ui, mv, at, m)),
            Gesture::Resize { id, edge, start, rect, before } => {
                self.drag_resize(&id, edge, rect, (at.x - start.x, at.y - start.y));
                ui.ctx().set_cursor_icon(edge_cursor(edge));
                Gesture::Resize { id, edge, start, rect, before }
            }
            Gesture::Text { id } => {
                self.drag_text(ui, &id, p);
                Gesture::Text { id }
            }
            Gesture::Report { id, button } => {
                self.report_motion(&id, p, MouseEvent::Drag(button), m);
                Gesture::Report { id, button }
            }
        };
    }

    fn drag_move(&mut self, ui: &Ui, mut mv: Move, at: geo::Point, m: Modifiers) -> Move {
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

    fn drag_resize(&mut self, id: &str, edge: (i8, i8), rect: geo::Rect, by: (f64, f64)) {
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

    fn drag_text(&mut self, ui: &Ui, id: &str, p: Pos2) {
        let Some((col, row, side)) = self.cell_at(id, p) else { return };
        let Some(s) = self.doc.current().session(id) else { return };
        let body = self.screen_rect(s.rect);
        let top = self.content_origin(s).y;
        let Some(t) = self.terminal(id) else { return };
        if ui.input(|i| i.pointer.delta()) != Vec2::ZERO {
            t.update_selection(grid_point(t, col, row), side);
        }
        // Dragging past an edge scrolls.
        let lines = if p.y < top { 1 } else { -i32::from(p.y > body.bottom()) };
        if lines != 0 {
            t.scroll(lines);
            t.update_selection(grid_point(t, col, row), side);
            ui.ctx().request_repaint_after(Duration::from_millis(40));
        }
    }

    fn release(&mut self, p: Pos2, button: PointerButton, m: Modifiers) {
        match std::mem::take(&mut self.canvas.gesture) {
            Gesture::Move(mv) if button == PointerButton::Primary => {
                if let Some(c) = mv.click {
                    if c.header {
                        self.toggle_selected(c.id);
                    } else {
                        // Replays the click, so links open and programs still receive it.
                        self.press_body(&c.id, c.at, c.clicks, c.modifiers);
                        self.release(p, button, c.modifiers);
                    }
                    return;
                }
                if !mv.moved {
                    // A plain click on one of several selected frames narrows the selection to it.
                    if mv.group.is_none()
                        && self.selection.len() > 1
                        && let Some(id) = self.active.clone()
                    {
                        self.select_only(&id);
                    }
                    return;
                }
                if mv.group.is_none() {
                    let ids: Vec<_> = mv.sessions.iter().map(|s| s.0.clone()).collect();
                    let w = self.doc.current_mut();
                    for id in ids {
                        w.regroup(&id);
                    }
                }
                self.record(mv.before);
            }
            Gesture::Resize { id, before, .. } if button == PointerButton::Primary => {
                let grid = self.doc.current().session(&id).map(|s| self.grid_for(&s.rect));
                if let (Some(t), Some(g)) = (self.terminal(&id), grid) {
                    t.resize(g);
                }
                self.record(before);
            }
            Gesture::Report { id, button: b } => {
                if let (Some((col, row, _)), Some(t)) = (self.cell_at(&id, p), self.terminal(&id))
                    && let Some(bytes) = encode_mouse(MouseEvent::Release(b), col, row, m, t.mode())
                {
                    self.send(&id, &bytes);
                }
            }
            Gesture::Pan if matches!(button, PointerButton::Middle | PointerButton::Primary) => {}
            g @ (Gesture::Move(_) | Gesture::Resize { .. } | Gesture::Pan) => self.canvas.gesture = g,
            _ => {}
        }
    }

    fn report_motion(&mut self, id: &str, p: Pos2, e: MouseEvent, m: Modifiers) {
        let Some((col, row, _)) = self.cell_at(id, p) else { return };
        if self.canvas.reported == Some((col, row)) {
            return;
        }
        self.canvas.reported = Some((col, row));
        if let Some(b) = self.terminal(id).and_then(|t| encode_mouse(e, col, row, m, t.mode()))
            && let Some(t) = self.terminal(id)
        {
            // Motion must not reset the scroll position the way typing does.
            let _ = t.pty().write(&b);
        }
    }

    fn hover(&mut self, ui: &Ui, p: Pos2, m: Modifiers, space: bool) {
        if !matches!(self.canvas.gesture, Gesture::None) {
            return;
        }
        let hit = self.hit(p);
        let icon = match &hit {
            _ if self.canvas.buttons.iter().any(|r| r.contains(p)) => return,
            Hit::Edge(_, e) => edge_cursor(*e),
            Hit::Body(id) if self.detail_of(id) == Detail::Interactive && self.terminal(id).is_some() => {
                if self.active.as_ref() == Some(id) && !m.shift && self.keyboard_target(ui.ctx()).is_some() {
                    self.report_motion(&id.clone(), p, MouseEvent::Move, m);
                }
                let link =
                    m.ctrl && self.cell_at(id, p).is_some_and(|(c, r, _)| self.link_at(id, c, r).is_some());
                match (link, m.ctrl && !m.shift) {
                    (true, _) => CursorIcon::PointingHand,
                    (_, true) => CursorIcon::Grab,
                    _ => CursorIcon::Text,
                }
            }
            Hit::Canvas if space => CursorIcon::Grab,
            Hit::Header(_) | Hit::Body(_) if m.ctrl && !m.shift => CursorIcon::Grab,
            _ => CursorIcon::Default,
        };
        ui.ctx().set_cursor_icon(icon);
    }

    fn wheel(&mut self, p: Pos2, unit: MouseWheelUnit, delta: Vec2, m: Modifiers) {
        // Notches: a wheel detent is one line event, or about 50 points on precise devices.
        let notches = match unit {
            MouseWheelUnit::Line => delta,
            MouseWheelUnit::Point => delta / 50.0,
            MouseWheelUnit::Page => delta * 5.0,
        };
        if m.ctrl {
            let speed = 0.18 * self.settings.zoom_sensitivity;
            self.zoom_toward(p, f64::from((notches.y * speed).clamp(-1.5, 1.5)).exp());
            return;
        }
        if let Hit::Body(id) = self.hit(p)
            && self.active.as_ref() == Some(&id)
            && self.detail_of(&id) == Detail::Interactive
            && self.terminal(&id).is_some()
        {
            self.wheel_terminal(&id, p, notches.y, m);
            return;
        }
        let d = if m.shift && notches.x == 0.0 { vec2(notches.y, 0.0) } else { notches } * 60.0;
        self.flight = None;
        self.zoom_goal = None;
        self.doc.current_mut().camera.pan(d.x.into(), d.y.into());
        self.touch();
        self.ctx.request_repaint();
    }

    fn wheel_terminal(&mut self, id: &str, p: Pos2, notches: f32, m: Modifiers) {
        let Some(live) = self.live.get_mut(id) else { return };
        let Some(t) = &live.term else { return };
        let mode = t.mode();
        let to_program = !m.shift && t.pty().is_running();
        let mouse = to_program && mode.intersects(TermMode::MOUSE_MODE);
        let arrows = to_program && !mouse && mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL);
        live.wheel += if mouse { notches } else { notches * 3.0 };
        let steps = live.wheel.trunc();
        live.wheel -= steps;
        let steps = (steps as i32).clamp(-50, 50);
        if steps == 0 {
            return;
        }
        if mouse {
            let e = if steps > 0 { MouseEvent::WheelUp } else { MouseEvent::WheelDown };
            if let Some((col, row, _)) = self.cell_at(id, p)
                && let Some(b) = encode_mouse(e, col, row, m, mode)
            {
                self.send(id, &b.repeat(steps.unsigned_abs() as usize));
            }
        } else if arrows {
            let app = mode.contains(TermMode::APP_CURSOR);
            let key: &[u8] = match (steps > 0, app) {
                (true, true) => b"\x1bOA",
                (true, false) => b"\x1b[A",
                (false, true) => b"\x1bOB",
                (false, false) => b"\x1b[B",
            };
            self.send(id, &key.repeat(steps.unsigned_abs() as usize));
        } else {
            t.scroll(steps);
        }
    }

    /// Web address under a cell: an explicit terminal hyperlink, or plain text that looks like one.
    fn link_at(&self, id: &str, col: usize, row: usize) -> Option<String> {
        let t = self.terminal(id)?;
        let url = t.with(|term| {
            let at = Line(row as i32 - term.grid().display_offset() as i32);
            let line = &term.grid()[at];
            if let Some(h) = line[Column(col)].hyperlink() {
                return Some(h.uri().to_owned());
            }
            let chars: Vec<char> = (0..term.columns()).map(|c| line[Column(c)].c).collect();
            let end = |c: char| c.is_whitespace() || c == '\0' || "\"'<>`|".contains(c);
            if end(chars[col]) {
                return None;
            }
            let start = chars[..col].iter().rposition(|c| end(*c)).map_or(0, |i| i + 1);
            let stop = chars[col..].iter().position(|c| end(*c)).map_or(chars.len(), |i| col + i);
            let word: String = chars[start..stop].iter().collect();
            let from = word.find("https://").or_else(|| word.find("http://"))?;
            Some(word[from..].trim_end_matches(['.', ',', ';', ':', ')', ']', '}', '!', '?']).to_owned())
        })?;
        crate::platform::shell::is_safe_url(&url).then_some(url)
    }

    fn open_link(&mut self, id: &str, col: usize, row: usize) -> bool {
        let Some(url) = self.link_at(id, col, row) else { return false };
        if !crate::platform::shell::open_url(&url) {
            self.error("The link could not be opened");
        }
        true
    }

    // ---- Painting -------------------------------------------------------------------------------

    fn paint(&mut self, ui: &mut Ui, area: Rect) {
        let p = ui.painter_at(area);
        p.rect_filled(area, 0.0, theme::CANVAS);
        if self.settings.show_grid {
            self.paint_grid(&p, area);
        }
        self.canvas.buttons.clear();
        let now = self.now_ms();
        let groups: Vec<_> = self.doc.current().groups.clone();
        for g in &groups {
            self.paint_group(&p, area, g, now);
        }
        let sharing = self.shared_worktrees();
        // Cloning a few small records keeps drawing free to update runtime state.
        let sessions: Vec<Session> = {
            let w = self.doc.current();
            w.sessions.iter().filter(|s| !w.is_hidden(s)).cloned().collect()
        };
        let mut shown = Vec::with_capacity(sessions.len());
        let mut waiting = None::<u64>;
        for s in &sessions {
            let status = self.status(s);
            if let (Some(since), true) =
                (status.since_ms, status.needs_attention() || status.kind == StatusKind::Working)
            {
                let age = now.saturating_sub(since);
                waiting = Some(waiting.map_or(age, |w| w.min(age)));
            }
            let r = self.screen_rect(s.rect);
            if r.expand(12.0).intersects(area) {
                shown.push(s.id.clone());
                self.paint_session(ui, &p, area, s, r, &status, now, sharing.contains_key(&s.id));
            }
        }
        for (id, l) in &mut self.live {
            if !shown.contains(id) {
                if let Some(t) = &l.term {
                    t.set_cadence(NEVER);
                }
                l.mesh.clear();
                l.detail = None;
            }
        }
        if let Some(age) = waiting {
            // Waiting times are shown in seconds for a minute, then in minutes.
            let next = if age < 60_000 { 1000 - age % 1000 } else { 15_000 };
            ui.ctx().request_repaint_after(Duration::from_millis(next));
        }
        self.paint_gesture(&p, area);
    }

    /// Dots whose world spacing doubles as the camera zooms out, so density stays calm.
    fn paint_grid(&self, p: &Painter, area: Rect) {
        let camera = self.doc.current().camera;
        let mut step = 24.0;
        while step * camera.zoom < 22.0 {
            step *= 2.0;
        }
        let gap = (step * camera.zoom) as f32;
        let ppp = p.ctx().pixels_per_point();
        let snap = |v: f32| (v * ppp).round() / ppp;
        let phase = |o: f64| (-(o / step).fract() * step * camera.zoom).rem_euclid(step * camera.zoom) as f32;
        let (x0, y0) = (phase(camera.origin.x), phase(camera.origin.y));
        let size = (1.0f32).max((ppp).round() / ppp);
        let mut mesh = egui::Mesh::default();
        let mut y = y0;
        while y < area.height() {
            let mut x = x0;
            while x < area.width() {
                let min = pos2(snap(area.left() + x), snap(area.top() + y));
                mesh.add_colored_rect(Rect::from_min_size(min, Vec2::splat(size)), theme::DOTS);
                x += gap;
            }
            y += gap;
        }
        p.add(Shape::mesh(mesh));
    }

    fn paint_group(&self, p: &Painter, area: Rect, g: &model::Group, now: u64) {
        let r = self.screen_rect(g.shown());
        if !r.expand(24.0).intersects(area) {
            return;
        }
        let z = self.zoom();
        let accent =
            g.accent.map_or(theme::SECONDARY, |a| theme::ACCENTS[usize::from(a) % theme::ACCENTS.len()]);
        let selected = self.selected_group.as_ref() == Some(&g.id);
        let radius = (12.0 * z).clamp(4.0, 12.0);
        p.rect_filled(r, radius, theme::alpha(accent, if g.collapsed { 0.10 } else { 0.05 }));
        let line = if selected {
            Stroke::new(1.5, theme::FOCUS)
        } else {
            Stroke::new(1.0, theme::alpha(accent, 0.45))
        };
        p.rect_stroke(r, radius, line, StrokeKind::Inside);
        let title = self.group_title_rect(g);
        let font = theme::semibold(quantize((14.0 * z).clamp(11.0, 20.0)));
        let y = if g.collapsed { title.top() + title.height() * 0.32 } else { title.center().y };
        let x = r.left() + (14.0 * z).clamp(6.0, 14.0);
        let w = self.doc.current();
        let members: Vec<&Session> = w.members(&g.id).collect();
        let mut counts: Vec<(StatusKind, usize)> = Vec::new();
        for s in &members {
            let k = self.status(s).kind;
            if k.priority().is_some() || k == StatusKind::Working {
                match counts.iter_mut().find(|c| c.0 == k) {
                    Some(c) => c.1 += 1,
                    None => counts.push((k, 1)),
                }
            }
        }
        counts.sort_by_key(|c| c.0.priority().unwrap_or(9));
        let used = text(p, pos2(x, y), &g.name, font, theme::TEXT, r.width() * 0.6 - 10.0);
        let small = theme::ui_font(quantize((12.0 * z).clamp(10.0, 14.0)));
        let count = format!("{} terminal{}", members.len(), if members.len() == 1 { "" } else { "s" });
        let mut left = if g.collapsed {
            x
        } else {
            let at = x + used + 10.0;
            at + text(p, pos2(at, y), &count, small.clone(), theme::MUTED, r.right() - at - 8.0) + 12.0
        };
        let y = if g.collapsed { title.top() + title.height() * 0.7 } else { y };
        let _ = now;
        for (k, n) in counts {
            let label = n.to_string();
            let width = 16.0 + measure(p, &label, small.clone());
            if left + width > r.right() - 8.0 {
                break;
            }
            icons::draw(
                p,
                k.icon(),
                Rect::from_center_size(pos2(left + 6.0, y), Vec2::splat(12.0)),
                k.color(),
            );
            left += 15.0;
            left += text(p, pos2(left, y), &label, small.clone(), k.color(), 40.0) + 10.0;
        }
        if g.collapsed && left < x + 1.0 {
            text(p, pos2(x, y), &count, small, theme::MUTED, r.width() - 24.0);
        }
    }

    /// Sessions whose agent shares a Git working tree with another running agent.
    pub(super) fn shared_worktrees(&self) -> HashMap<String, usize> {
        let mut by_tree: HashMap<PathBuf, Vec<String>> = HashMap::new();
        for s in self.doc.workspaces.iter().flat_map(|w| &w.sessions).filter(|s| s.kind.is_claude()) {
            if self.live.get(&s.id).is_some_and(super::Live::running)
                && let Some(info) = s.cwd.as_ref().and_then(|d| self.git.get(d))
            {
                by_tree.entry(info.worktree).or_default().push(s.id.clone());
            }
        }
        by_tree
            .into_values()
            .filter(|v| v.len() > 1)
            .flat_map(|v| {
                let n = v.len();
                v.into_iter().map(move |id| (id, n))
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_session(
        &mut self,
        ui: &mut Ui,
        p: &Painter,
        area: Rect,
        s: &Session,
        r: Rect,
        status: &Status,
        now: u64,
        shared: bool,
    ) {
        let z = self.zoom();
        let level = detail(
            z.into(),
            r.width().into(),
            r.height().into(),
            self.live.get(&s.id).and_then(|l| l.detail),
        );
        let active = self.active.as_ref() == Some(&s.id);
        let selected = self.selection.contains(&s.id);
        let pointer = ui.input(|i| i.pointer.latest_pos());
        let on_top =
            |p: Pos2| matches!(self.hit(p), Hit::Header(id) | Hit::Body(id) | Hit::Edge(id, _) if id == s.id);
        let hovered = pointer.is_some_and(|q| r.contains(q) && on_top(q))
            && ui.ctx().layer_id_at(pointer.unwrap()) == Some(ui.layer_id());
        if let Some(l) = self.live.get_mut(&s.id) {
            l.detail = Some(level);
            if let Some(t) = &l.term {
                t.set_cadence(match level {
                    Detail::Interactive if active => 4,
                    Detail::Interactive => 33,
                    Detail::Preview => 250,
                    Detail::Overview => NEVER,
                });
            }
        }
        let radius = (9.0 * z).clamp(3.0, 10.0);
        p.rect_filled(r, radius, theme::TERMINAL);
        match level {
            Detail::Overview => self.paint_overview(p, s, r, status, now),
            _ => {
                let h = self.header_height(level);
                self.paint_header(ui, p, s, r, h, status, now, hovered, active, shared);
                self.paint_content(ui, p, area, s, r, h, level, status, active);
            }
        }
        if level == Detail::Overview
            && let Some(l) = self.live.get_mut(&s.id)
        {
            l.mesh.clear();
        }
        self.paint_border(ui, p, s, r, radius, status, active, selected, hovered);
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_border(
        &mut self,
        ui: &Ui,
        p: &Painter,
        s: &Session,
        r: Rect,
        radius: f32,
        status: &Status,
        active: bool,
        selected: bool,
        hovered: bool,
    ) {
        let border = if status.alerting() || status.kind == StatusKind::Failed {
            Stroke::new(2.0, status.kind.color())
        } else if status.needs_attention() {
            Stroke::new(1.0, theme::alpha(status.kind.color(), 0.5))
        } else if active {
            Stroke::new(1.5, theme::FOCUS)
        } else if hovered {
            Stroke::new(1.0, theme::BORDER_HOVER)
        } else {
            Stroke::new(1.0, theme::BORDER)
        };
        p.rect_stroke(r, radius, border, StrokeKind::Inside);
        if selected && (self.selection.len() > 1 || status.needs_attention() || !active) {
            p.rect_stroke(r.expand(3.0), radius + 3.0, Stroke::new(1.5, theme::FOCUS), StrokeKind::Inside);
        }
        // One quiet pulse when something new needs attention, then only the steady border.
        if let Some(l) = self.live.get_mut(&s.id)
            && let Some(start) = l.pulse
        {
            let t = start.elapsed().as_secs_f32() / 0.9;
            if t >= 1.0 || !status.alerting() || self.settings.reduced_motion {
                l.pulse = None;
            } else {
                let grow = 14.0 * (1.0 - (1.0 - t).powi(3));
                let line = Stroke::new(2.0, theme::alpha(status.kind.color(), 0.6 * (1.0 - t)));
                p.rect_stroke(r.expand(grow), radius + grow, line, StrokeKind::Middle);
                ui.ctx().request_repaint();
            }
        }
    }

    fn paint_overview(&self, p: &Painter, s: &Session, r: Rect, status: &Status, now: u64) {
        if status.needs_attention() {
            p.rect_filled(
                r.shrink(1.0),
                4.0,
                theme::alpha(status.kind.color(), if status.alerting() { 0.12 } else { 0.05 }),
            );
        }
        let color = status.kind.color();
        let inner = r.shrink((r.width() * 0.06).clamp(3.0, 14.0));
        if r.width() < 64.0 || r.height() < 34.0 {
            let size = inner.width().min(inner.height()).clamp(6.0, 18.0);
            icons::draw(p, status.kind.icon(), Rect::from_center_size(r.center(), Vec2::splat(size)), color);
            return;
        }
        let p = p.with_clip_rect(r.intersect(p.clip_rect()));
        let title = quantize((r.width() * 0.075).clamp(11.0, 17.0));
        let small = quantize((title * 0.82).clamp(10.0, 13.0));
        let line = title * 1.5;
        let mut rows: Vec<(String, egui::FontId, Color32, bool)> =
            vec![(s.name.clone(), theme::semibold(title), theme::TEXT, false)];
        let mut label = status.kind.label().to_owned();
        if let Some(since) = status.since_ms.filter(|_| status.needs_attention()) {
            label = format!("{label}  {}", super::status::elapsed(now.saturating_sub(since)));
        }
        rows.push((label, theme::ui_font(small), color, true));
        let project = match (s.project(), s.cwd.as_ref().and_then(|d| self.git.get(d))) {
            (Some(p), Some(g)) => Some(format!("{p} · {}", g.branch)),
            (p, _) => p,
        };
        if let Some(p) = project.filter(|p| *p != s.name) {
            rows.insert(1, (p, theme::ui_font(small), theme::SECONDARY, false));
        }
        while rows.len() > 2 && rows.len() as f32 * line > inner.height() {
            rows.remove(1);
        }
        if rows.len() as f32 * line > inner.height() + 6.0 {
            rows.remove(0);
        }
        let mut y = r.center().y - (rows.len() as f32 - 1.0) * line / 2.0;
        for (t, font, c, icon) in rows {
            let mut x = inner.left();
            if icon {
                icons::draw(
                    &p,
                    status.kind.icon(),
                    Rect::from_center_size(pos2(x + small / 2.0, y), Vec2::splat(small)),
                    color,
                );
                x += small + 5.0;
            }
            text(&p, pos2(x, y), &t, font, c, inner.right() - x);
            y += line;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_header(
        &mut self,
        ui: &mut Ui,
        p: &Painter,
        s: &Session,
        r: Rect,
        h: f32,
        status: &Status,
        now: u64,
        hovered: bool,
        active: bool,
        shared: bool,
    ) {
        let scale = (h / HEADER as f32).clamp(0.8, 1.6);
        let header = Rect::from_min_size(r.min, vec2(r.width(), h));
        let radius = (9.0 * self.zoom()).clamp(3.0, 10.0) as u8;
        let corners = egui::CornerRadius { nw: radius, ne: radius, sw: 0, se: 0 };
        p.rect_filled(header, corners, if active { theme::RAISED } else { theme::HEADER });
        p.hline(header.x_range(), header.bottom(), Stroke::new(1.0, theme::BORDER));
        let p = p.with_clip_rect(header.intersect(p.clip_rect()));
        let y = header.center().y;
        let mut right = header.right() - 10.0 * scale;
        if hovered {
            let size = 22.0 * scale;
            for (icon, tip) in [(Icon::Close, "Close terminal"), (Icon::More, "More actions")] {
                let b = Rect::from_center_size(pos2(right - size / 2.0 + 4.0, y), Vec2::splat(size));
                let resp = self.frame_button(ui, b, &s.id, tip);
                let tint = if resp.hovered() { theme::TEXT } else { theme::SECONDARY };
                if resp.hovered() {
                    p.rect_filled(b, 5.0, theme::HOVER);
                }
                icons::draw(&p, icon, b.shrink(4.0 * scale), tint);
                if resp.clicked() {
                    if icon == Icon::Close {
                        self.request_close(vec![s.id.clone()]);
                    } else {
                        self.canvas.menu = Menu::Session(s.id.clone());
                        self.select_only(&s.id);
                    }
                }
                if icon == Icon::More {
                    egui::Popup::menu(&resp).show(|ui| self.context_menu(ui));
                }
                resp.on_hover_text(tip);
                right -= size + 2.0;
            }
            right -= 4.0;
        }
        let used = status_pill(
            &p,
            pos2(right, y),
            status,
            now,
            scale,
            (header.width() * 0.45).min(right - header.left() - 60.0),
        );
        let pill =
            Rect::from_min_max(pos2(right - used, header.top() + 2.0), pos2(right, header.bottom() - 2.0));
        if used > 0.0 {
            let id = ui.scope_id().with(("status", &s.id));
            ui.interact(pill.intersect(p.clip_rect()), id, Sense::hover()).on_hover_text(status.describe());
        }
        right -= used + 12.0;
        if shared {
            let b = Rect::from_center_size(pos2(right - 7.0, y), Vec2::splat(14.0 * scale));
            icons::draw(&p, Icon::Layers, b, theme::WAITING);
            ui.interact(b, ui.scope_id().with(("shared", &s.id)), Sense::hover()).on_hover_text(
                "Another agent is working in the same Git working tree. Their edits can collide.",
            );
            right -= 24.0;
        }
        let mut x = header.left() + 10.0 * scale;
        let icon = if s.kind.is_claude() { Icon::Claude } else { Icon::Shell };
        icons::draw(
            &p,
            icon,
            Rect::from_center_size(pos2(x + 7.0 * scale, y), Vec2::splat(14.0 * scale)),
            theme::SECONDARY,
        );
        x += 21.0 * scale;
        let size = quantize(13.0 * scale);
        x += text(&p, pos2(x, y), &s.name, theme::semibold(size), theme::TEXT, right - x) + 8.0;
        let git = s.cwd.as_ref().and_then(|d| self.git.get(d));
        let mut detail = s.project().filter(|p| *p != s.name).unwrap_or_default();
        if let Some(g) = git {
            if !detail.is_empty() {
                detail.push_str(" · ");
            }
            detail.push_str(&g.branch);
            if g.dirty == Some(true) {
                detail.push_str(" *");
            }
        }
        if right - x > 40.0 {
            text(&p, pos2(x, y), &detail, theme::ui_font(quantize(12.0 * scale)), theme::MUTED, right - x);
        }
    }

    /// Clickable area inside a frame, inactive while another frame covers it.
    fn frame_button(&mut self, ui: &Ui, rect: Rect, session: &str, name: &str) -> egui::Response {
        let covered = !matches!(self.hit(rect.center()), Hit::Header(id) | Hit::Body(id) | Hit::Edge(id, _) if id == session);
        let sense = if covered { Sense::hover() } else { Sense::click() };
        if !covered {
            self.canvas.buttons.push(rect);
        }
        let r = ui.interact(rect, ui.scope_id().with((session, name)), sense);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !covered, name));
        r
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_content(
        &mut self,
        ui: &mut Ui,
        p: &Painter,
        area: Rect,
        s: &Session,
        r: Rect,
        header: f32,
        level: Detail,
        status: &Status,
        active: bool,
    ) {
        let body = Rect::from_min_max(pos2(r.left() + 1.0, r.top() + header + 1.0), r.max - Vec2::splat(1.0));
        if self.terminal(&s.id).is_none() {
            self.paint_placeholder(ui, p, s, body, status);
            return;
        }
        let ended = status.kind == StatusKind::Exited && !self.live[&s.id].running();
        let ppp = p.ctx().pixels_per_point();
        let z = self.zoom();
        let snap = |v: f32| (v * ppp).round() / ppp;
        let keyboard = active && self.keyboard_target(ui.ctx()).is_some() && ui.input(|i| i.focused);
        let clip = p.with_clip_rect(body.intersect(area));
        let origin;
        let live = self.live.get_mut(&s.id).expect("checked above");
        let term = live.term.as_ref().expect("checked above");
        let grid = term.size();
        let spec = if level == Detail::Interactive {
            origin = pos2(snap(r.left() + PAD as f32 * z), snap(r.top() + (HEADER + PAD) as f32 * z));
            let cursor = match (ended, keyboard) {
                (true, _) => CursorLook::None,
                (_, true) => CursorLook::Solid,
                _ => CursorLook::Hollow,
            };
            Spec::new(self.cell * z, self.ratio, ppp, grid.rows.into(), grid.cols.into(), cursor)
        } else {
            // Readable excerpt: the newest lines at a fixed, legible size.
            let inner = body.shrink2(vec2(8.0, 6.0));
            let cell = cell_size(11.0, self.ratio).max(self.cell * z);
            let rows = ((inner.height() / cell.y) as usize).clamp(1, grid.rows.into());
            let cols = ((inner.width() / cell.x).ceil() as usize).clamp(1, grid.cols.into());
            origin = pos2(snap(inner.left()), snap(inner.top()));
            let mut spec = Spec::new(cell, self.ratio, ppp, rows, cols, CursorLook::None);
            spec.first = (term.with(|t| last_content_row(t)) + 1).saturating_sub(rows);
            spec
        };
        let moving = level == Detail::Interactive
            && (self.flight.is_some()
                || self.zoom_goal.is_some()
                || self.camera_moved.elapsed() < Duration::from_millis(90));
        let generation = term.generation();
        let mesh = live.mesh.get(origin, generation, spec, moving, &mut self.glyphs, &self.ctx, term);
        clip.add(Shape::Mesh(mesh));
        let (offset, history) = term.with(|t| (t.grid().display_offset(), t.grid().history_size()));
        if offset > 0 {
            scroll_mark(&clip, body, offset, history, grid.rows.into());
        }
        if keyboard {
            self.place_ime(ui, s, body);
        }
        if ended {
            self.paint_ended(ui, p, s, body, status);
        }
    }

    /// Tells the input method where the cursor is, which also enables composition.
    fn place_ime(&self, ui: &Ui, s: &Session, body: Rect) {
        let Some(t) = self.terminal(&s.id) else { return };
        let at = t.with(|t| t.grid().cursor.point);
        let cell = self.cell * self.zoom();
        let min = self.content_origin(s) + vec2(at.column.0 as f32 * cell.x, at.line.0 as f32 * cell.y);
        ui.ctx().output_mut(|o| {
            o.ime = Some(egui::output::IMEOutput {
                purpose: egui::IMEPurpose::Terminal,
                rect: body,
                cursor_rect: Rect::from_min_size(min, cell),
                should_interrupt_composition: false,
            });
        });
    }

    fn paint_placeholder(&mut self, ui: &mut Ui, p: &Painter, s: &Session, body: Rect, status: &Status) {
        let p = p.with_clip_rect(body.intersect(p.clip_rect()));
        let c = body.center();
        let width = body.width() - 32.0;
        let line = |y: f32, t: &str, size: f32, color| {
            let g = elided(&p, t, theme::ui_font(size), color, width);
            p.galley(pos2(c.x - g.size().x / 2.0, y - g.size().y / 2.0), g, color);
        };
        match status.kind {
            StatusKind::Launching => {
                line(c.y, &format!("Opening {}", s.kind.label()), 13.0, theme::SECONDARY)
            }
            StatusKind::Failed => {
                line(c.y - 26.0, "This terminal could not start", 14.0, theme::TEXT);
                line(c.y - 4.0, &status.reason, 12.5, theme::SECONDARY);
                let missing = s.kind.is_claude() && matches!(self.cli, super::CliState::Missing);
                let buttons: &[&str] = if missing { &["Try again", "Settings"] } else { &["Try again"] };
                self.button_row(ui, s, pos2(c.x, c.y + 30.0), buttons);
            }
            _ => {
                line(c.y - 24.0, "Not running", 14.0, theme::TEXT);
                if let Some(d) = &s.cwd {
                    line(c.y - 3.0, &d.display().to_string(), 12.0, theme::MUTED);
                }
                let buttons: &[&str] = if s.kind.is_claude() && s.conversation.is_some() {
                    &["Resume conversation", "Start new"]
                } else {
                    &["Start"]
                };
                self.button_row(ui, s, pos2(c.x, c.y + 28.0), buttons);
            }
        }
    }

    fn paint_ended(&mut self, ui: &mut Ui, p: &Painter, s: &Session, body: Rect, status: &Status) {
        let bar = Rect::from_min_max(pos2(body.left(), body.bottom() - 44.0), body.max);
        if bar.top() < body.top() {
            return;
        }
        p.rect_filled(bar, 0.0, theme::HEADER);
        p.hline(bar.x_range(), bar.top(), Stroke::new(1.0, theme::BORDER));
        text(
            p,
            pos2(bar.left() + 14.0, bar.center().y),
            &status.describe(),
            theme::ui_font(13.0),
            theme::SECONDARY,
            bar.width() * 0.4,
        );
        let resume = s.kind.is_claude() && s.conversation.is_some();
        let buttons: &[&str] = if resume { &["Resume conversation", "Start new"] } else { &["Restart"] };
        let gaps = 8.0 * (buttons.len() - 1) as f32;
        let row = buttons.iter().map(|l| measure(p, l, theme::ui_font(13.0)) + 26.0).sum::<f32>() + gaps;
        self.button_row(ui, s, pos2(bar.right() - 10.0 - row / 2.0, bar.center().y), buttons);
    }

    /// Centred row of text buttons inside a frame.
    fn button_row(&mut self, ui: &mut Ui, s: &Session, center: Pos2, labels: &[&'static str]) {
        let font = theme::ui_font(13.0);
        let p = ui.painter().clone();
        let widths: Vec<f32> = labels.iter().map(|l| measure(&p, l, font.clone()) + 26.0).collect();
        let total: f32 = widths.iter().sum::<f32>() + 8.0 * (labels.len() as f32 - 1.0);
        let mut x = center.x - total / 2.0;
        for (i, (label, w)) in labels.iter().zip(widths).enumerate() {
            let r = Rect::from_min_size(pos2(x, center.y - 15.0), vec2(w, 30.0));
            x += w + 8.0;
            let resp = self.frame_button(ui, r, &s.id, label);
            let (fill, ink) =
                if i == 0 { (theme::TEXT, theme::CANVAS) } else { (theme::RAISED, theme::TEXT) };
            p.rect_filled(r, 6.0, if resp.hovered() { fill.gamma_multiply(0.88) } else { fill });
            if i > 0 {
                p.rect_stroke(r, 6.0, Stroke::new(1.0, theme::BORDER_HOVER), StrokeKind::Inside);
            }
            p.text(r.center(), Align2::CENTER_CENTER, label, font.clone(), ink);
            if resp.clicked() {
                self.active = Some(s.id.clone());
                match *label {
                    "Resume conversation" => self.start(&s.id, Start::Resume),
                    "Settings" => self.actions.push(crate::settings::Action::Settings),
                    "Try again" => {
                        if s.kind.is_claude() {
                            self.find_cli();
                        }
                        self.start(
                            &s.id,
                            if s.conversation.is_some() { Start::Resume } else { Start::Fresh },
                        );
                    }
                    _ => self.start(&s.id, Start::Fresh),
                }
                self.ctx.request_repaint();
            }
        }
    }

    fn paint_gesture(&self, p: &Painter, area: Rect) {
        let camera = self.doc.current().camera;
        match &self.canvas.gesture {
            Gesture::Marquee { from, .. } => {
                if let Some(q) = p.ctx().input(|i| i.pointer.latest_pos()) {
                    let r = Rect::from_two_pos(
                        {
                            let s = camera.to_screen(*from);
                            pos2(s.x as f32, s.y as f32)
                        },
                        q,
                    );
                    if r.width() > 3.0 || r.height() > 3.0 {
                        p.rect(
                            r,
                            2.0,
                            theme::alpha(theme::FOCUS, 0.10),
                            Stroke::new(1.0, theme::FOCUS),
                            StrokeKind::Inside,
                        );
                    }
                }
            }
            Gesture::Move(mv) => {
                let line = Stroke::new(1.0, theme::alpha(theme::FINISHED, 0.8));
                for g in &mv.guides {
                    match g {
                        Guide::Vertical(x) => {
                            p.vline(camera.to_screen(point(*x, 0.0)).x as f32, area.y_range(), line);
                        }
                        Guide::Horizontal(y) => {
                            p.hline(area.x_range(), camera.to_screen(point(0.0, *y)).y as f32, line);
                        }
                    }
                }
            }
            Gesture::Resize { id, .. } => {
                if let Some(s) = self.doc.current().session(id) {
                    let g = self.grid_for(&s.rect);
                    let r = self.screen_rect(s.rect);
                    let at = r.center();
                    let box_ = Rect::from_center_size(at, vec2(96.0, 30.0));
                    p.rect(
                        box_,
                        6.0,
                        theme::RAISED,
                        Stroke::new(1.0, theme::BORDER_HOVER),
                        StrokeKind::Inside,
                    );
                    p.text(
                        at,
                        Align2::CENTER_CENTER,
                        format!("{} × {}", g.cols, g.rows),
                        theme::ui_font(13.0),
                        theme::TEXT,
                    );
                }
            }
            _ => {}
        }
    }
}

fn grid_point(t: &crate::terminal::Terminal, col: usize, row: usize) -> Cell {
    let offset = t.with(|t| t.grid().display_offset());
    Cell::new(Line(row as i32 - offset as i32), Column(col))
}

fn edge_cursor(e: (i8, i8)) -> CursorIcon {
    match e {
        (0, _) => CursorIcon::ResizeVertical,
        (_, 0) => CursorIcon::ResizeHorizontal,
        (a, b) if a == b => CursorIcon::ResizeNwSe,
        _ => CursorIcon::ResizeNeSw,
    }
}

/// Position in the scrollback, shown only while looking at history.
fn scroll_mark(p: &Painter, body: Rect, offset: usize, history: usize, rows: usize) {
    let total = (history + rows) as f32;
    let height = (body.height() * rows as f32 / total).max(18.0);
    let top = body.top() + (body.height() - height) * (1.0 - offset as f32 / history.max(1) as f32);
    let r = Rect::from_min_size(pos2(body.right() - 6.0, top), vec2(3.0, height));
    p.rect_filled(r, 1.5, theme::BORDER_HOVER);
}
