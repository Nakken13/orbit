//! Pointer input on the canvas: hit testing and gestures.

mod layout;
mod navigate;
mod terminal;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, CursorIcon, Event, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, Ui, Vec2, vec2,
};

use super::{Create, Menu, Tool, world};
use crate::app::App;
use crate::geometry::{self as geo, Detail};
use crate::model::{self, Item};
use crate::terminal::input::{MouseEvent, encode_mouse};
use layout::{CtrlClick, Held, Move};
pub(in crate::app) use navigate::Step;

/// How far the pointer goes on the screen before a press becomes a drag.
const DEAD: f64 = 4.0;

#[derive(Default)]
pub(super) enum Gesture {
    #[default]
    None,
    Pan,
    Marquee {
        from: geo::Point,
        keep: Vec<String>,
    },
    Move(Move),
    Resize {
        /// The one under the pointer.
        id: String,
        edge: (i8, i8),
        start: geo::Point,
        /// Original frames of all that are resized.
        frames: HashMap<String, geo::Rect>,
        before: model::Layout,
    },
    ResizeGroup {
        /// The group as it was.
        was: Box<model::Group>,
        edge: (i8, i8),
        start: geo::Point,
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

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Hit {
    Canvas,
    Header(String),
    Body(String),
    Edge(String, (i8, i8)),
    Object(String),
    GroupTitle(String),
    GroupEdge(String, (i8, i8)),
}

/// Side or corner of a frame under a point near its border.
fn edge_at(r: Rect, p: Pos2) -> Option<(i8, i8)> {
    let within = |by: f32, v: f32, lo: f32, hi: f32| i8::from(v > hi - by) - i8::from(v < lo + by);
    let side = (within(5.0, p.x, r.left(), r.right()), within(5.0, p.y, r.top(), r.bottom()));
    let corner = (within(14.0, p.x, r.left(), r.right()), within(14.0, p.y, r.top(), r.bottom()));
    match side {
        (0, 0) => None,
        (0, y) => Some((corner.0, y)),
        (x, 0) => Some((x, corner.1)),
        both => Some(both),
    }
}

/// Resizing needs a frame large enough to aim at its edges.
fn has_edges(i: &Item<'_>, r: Rect) -> bool {
    match i {
        Item::Session(_) => r.width() > 120.0,
        Item::Object(_) => r.width().min(r.height()) > 40.0,
    }
}

impl App {
    pub(super) fn hit(&self, p: Pos2) -> Hit {
        let (w, screen) = (self.doc.current(), self.to_screen(self.doc.current().camera));
        if let Some((g, _)) = self.enlarged().into_iter().find(|(_, r)| r.contains(p)) {
            return Hit::GroupTitle(g.id.clone());
        }
        let top = w.highest(|i| {
            let r = screen(i.rect());
            (r.contains(p) || (r.expand(5.0).contains(p) && has_edges(i, r))) && !w.is_collapsed(i.group())
        });
        if let Some(i) = top {
            let (id, r) = (i.id().to_owned(), screen(i.rect()));
            if let Some(edge) = edge_at(r, p).filter(|_| has_edges(&i, r)) {
                return Hit::Edge(id, edge);
            }
            return match i {
                Item::Object(_) => Hit::Object(id),
                Item::Session(_) if p.y < r.top() + self.header_height(self.detail_of(&id)) => {
                    Hit::Header(id)
                }
                Item::Session(_) => Hit::Body(id),
            };
        }
        let hit = self.in_place().rev().find_map(|g| {
            let (r, title) = (screen(g.rect), self.group_title_rect(g).contains(p));
            // From afar the title is above the frame, and reaches into the area of its edge.
            let edge = !g.collapsed && r.size().min_elem() > 40.0 && !(title && p.y < r.top());
            match edge_at(r, p).filter(|_| edge && r.expand(5.0).contains(p)) {
                Some(edge) => Some(Hit::GroupEdge(g.id.clone(), edge)),
                None => title.then(|| Hit::GroupTitle(g.id.clone())),
            }
        });
        hit.unwrap_or(Hit::Canvas)
    }

    pub(in crate::app) fn item_under(&self, p: Pos2) -> Option<String> {
        match self.hit(p) {
            Hit::Header(id) | Hit::Body(id) | Hit::Edge(id, _) | Hit::Object(id) => Some(id),
            Hit::GroupTitle(_) | Hit::GroupEdge(..) | Hit::Canvas => None,
        }
    }

    pub(super) fn open_menu_at(&mut self, p: Pos2) {
        self.canvas.menu = match self.hit(p) {
            Hit::Canvas => Menu::Canvas,
            Hit::GroupTitle(g) | Hit::GroupEdge(g, _) => {
                self.selection.clear();
                self.selected_group = Some(g.clone());
                Menu::Group(g)
            }
            Hit::Header(id) | Hit::Body(id) | Hit::Object(id) | Hit::Edge(id, _) => {
                if !self.selection.contains(&id) {
                    self.select_only(&id);
                }
                self.menu_of(id)
            }
        };
    }

    /// Menu of a session or an object. An object takes the keyboard from the terminal in use.
    pub(in crate::app) fn menu_of(&mut self, id: String) -> Menu {
        if self.hold_object(&id) { Menu::Object(id) } else { Menu::Session(id) }
    }

    pub(super) fn gestures(&mut self, ui: &Ui, response: &egui::Response) {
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
                    self.stop_flight();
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
        if self.canvas.buttons.iter().chain(&self.canvas.editor).any(|r| r.contains(p)) {
            return;
        }
        ui.ctx().memory_mut(|mem| {
            if let Some(f) = mem.focused() {
                mem.surrender_focus(f);
            }
        });
        let keyboard_in_terminal = self.keyboard_target(ui.ctx()).is_some();
        let pans = self.canvas.tool == Tool::Pan || (space && !keyboard_in_terminal);
        if button == PointerButton::Middle || (button == PointerButton::Primary && pans) {
            self.moves_by_hand(false);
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
            hit @ (Hit::Header(_) | Hit::Body(_) | Hit::Object(_)) if m.ctrl && !m.shift => {
                let selects = !matches!(hit, Hit::Body(_));
                let (Hit::Header(id) | Hit::Body(id) | Hit::Object(id)) = hit else { return };
                self.begin_move(at, Held::Item(id.clone()), self.held_with(&id));
                if let Gesture::Move(mv) = &mut self.canvas.gesture {
                    mv.click = Some(CtrlClick { id, selects, at: p, clicks, modifiers: m });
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
                self.select_group(&id);
                if clicks == 2 {
                    self.fit_group(&id);
                    return;
                }
                let w = self.doc.current();
                let Some(rect) = w.group(&id).map(|g| g.rect) else { return };
                let members = w.items().filter(|i| i.group() == Some(&id));
                let frames = members.map(|i| (i.id().to_owned(), i.rect())).collect();
                self.begin_move(at, Held::Group(id, rect), frames);
            }
            Hit::GroupEdge(id, edge) => {
                self.select_group(&id);
                let w = self.doc.current();
                let Some(was) = w.group(&id).cloned().map(Box::new) else { return };
                self.canvas.gesture = Gesture::ResizeGroup { was, edge, start: at, before: w.layout() };
            }
            Hit::Edge(id, edge) => {
                self.hold_object(&id);
                if !self.selection.contains(&id) {
                    self.select_only(&id);
                }
                let (frames, before) = (self.held_with(&id), self.doc.current().layout());
                self.canvas.gesture = Gesture::Resize { id, edge, start: at, frames, before };
            }
            Hit::Header(id) | Hit::Object(id) if toggle => self.toggle_selected(id),
            Hit::Header(id) if clicks == 2 => self.focus_session(&id),
            Hit::Object(id) if clicks == 2 => self.begin_edit(&id),
            Hit::Header(id) | Hit::Object(id) => self.drag_from(&id, p),
            Hit::Body(id) => self.press_body(&id, p, clicks, m),
        }
    }

    /// Starts to move a card or an object that was pressed at `from`.
    pub(super) fn drag_from(&mut self, id: &str, from: Pos2) {
        self.grab(id);
        let start = self.doc.current().camera.to_world(world(from));
        self.begin_move(start, Held::Item(id.to_owned()), self.held_with(id));
    }

    fn toggle_selected(&mut self, id: String) {
        self.selected_group = None;
        if let Some(i) = self.selection.iter().position(|s| *s == id) {
            self.selection.remove(i);
            // The keys are for what is still selected.
            self.active.take_if(|a| *a == id);
        } else {
            self.selection.push(id);
        }
    }

    fn drag(&mut self, ui: &Ui, p: Pos2, m: Modifiers) {
        let delta = ui.input(|i| i.pointer.delta());
        if delta != Vec2::ZERO && !matches!(self.canvas.gesture, Gesture::None) {
            self.stop_flight();
        }
        let camera = self.doc.current().camera;
        let at = camera.to_world(world(p));
        let gesture = std::mem::take(&mut self.canvas.gesture);
        self.canvas.gesture = match gesture {
            Gesture::None => Gesture::None,
            Gesture::Pan => {
                if delta != Vec2::ZERO {
                    self.moves_by_hand(true);
                    self.doc.current_mut().camera.pan(delta.x.into(), delta.y.into());
                    self.touch();
                }
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                Gesture::Pan
            }
            Gesture::Marquee { from, keep } => {
                let area = geo::Rect::from_corners(from, at);
                if area.w * camera.zoom > DEAD || area.h * camera.zoom > DEAD {
                    let w = self.doc.current();
                    let caught = w.shown_items().filter(|i| i.rect().intersects(&area));
                    let kept: HashSet<&str> = keep.iter().map(String::as_str).collect();
                    let new = caught.map(|i| i.id()).filter(|id| !kept.contains(id)).map(str::to_owned);
                    self.selection = keep.iter().cloned().chain(new).collect();
                }
                Gesture::Marquee { from, keep }
            }
            Gesture::Move(mv) => Gesture::Move(self.drag_move(ui, mv, at, m)),
            Gesture::Resize { id, edge, start, frames, before } => {
                self.drag_resize(&frames, edge, (at.x - start.x, at.y - start.y));
                ui.ctx().set_cursor_icon(edge_cursor(edge));
                Gesture::Resize { id, edge, start, frames, before }
            }
            Gesture::ResizeGroup { was, edge, start, before } => {
                let by = (at.x - start.x, at.y - start.y);
                // A click that slips is not a size.
                let by = if by.0.hypot(by.1) * camera.zoom < DEAD { (0.0, 0.0) } else { by };
                self.doc.current_mut().resize_group(&was, edge, by);
                ui.ctx().set_cursor_icon(edge_cursor(edge));
                Gesture::ResizeGroup { was, edge, start, before }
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

    fn release(&mut self, p: Pos2, button: PointerButton, m: Modifiers) {
        match std::mem::take(&mut self.canvas.gesture) {
            Gesture::Move(mv) if button == PointerButton::Primary => {
                if let Some(c) = mv.click {
                    if c.selects {
                        self.toggle_selected(c.id);
                    } else {
                        // Replays the click, so links open and programs still receive it.
                        self.press_body(&c.id, c.at, c.clicks, c.modifiers);
                        self.release(p, button, c.modifiers);
                    }
                    return;
                }
                match &mv.held {
                    // A plain click on one of several selected frames narrows the selection to it.
                    Held::Item(id) if !mv.moved => self.select_only(id),
                    Held::Item(_) => {
                        let w = self.doc.current_mut();
                        w.settle(|id| mv.frames.contains_key(id));
                    }
                    Held::Group(..) => {}
                }
                if !mv.moved {
                    return;
                }
                self.record(mv.before);
            }
            Gesture::Resize { id, frames, before, .. } if button == PointerButton::Primary => {
                if self.doc.current().item(&id).map(|i| i.rect()) == frames.get(&id).copied() {
                    self.select_only(&id);
                } else {
                    self.doc.current_mut().grow_groups_of(frames.keys().map(String::as_str));
                }
                self.follow_frames(&frames, Duration::ZERO);
                self.record(before);
            }
            Gesture::ResizeGroup { before, .. } if button == PointerButton::Primary => self.record(before),
            Gesture::Report { id, button: b } => {
                if let (Some((col, row, _)), Some(t)) = (self.cell_at(&id, p), self.terminal(&id))
                    && let Some(bytes) = encode_mouse(MouseEvent::Release(b), col, row, m, t.mode())
                {
                    self.send(&id, &bytes);
                }
            }
            Gesture::Marquee { .. } if button == PointerButton::Primary => {
                let double = |(_, at, n): (Instant, Pos2, u8)| n == 2 && at.distance(p) < 5.0;
                if self.canvas.clicks.is_some_and(double) {
                    self.canvas.create = Some(Create { at: p, opens: true });
                }
            }
            Gesture::Pan if matches!(button, PointerButton::Middle | PointerButton::Primary) => {}
            g @ (Gesture::Move(_) | Gesture::Resize { .. } | Gesture::ResizeGroup { .. } | Gesture::Pan) => {
                self.canvas.gesture = g
            }
            _ => {}
        }
    }

    fn hover(&mut self, ui: &Ui, p: Pos2, m: Modifiers, space: bool) {
        if !matches!(self.canvas.gesture, Gesture::None) {
            return;
        }
        let hit = self.hit(p);
        let icon = match &hit {
            _ if self.canvas.buttons.iter().any(|r| r.contains(p)) => return,
            _ if self.canvas.tool == Tool::Pan => CursorIcon::Grab,
            Hit::Edge(_, e) | Hit::GroupEdge(_, e) => edge_cursor(*e),
            Hit::Body(id) if self.detail_of(id) == Detail::Interactive && self.terminal(id).is_some() => {
                let looking = self.canvas.peek.held();
                if self.active.as_ref() == Some(id)
                    && (looking || !m.shift && self.keyboard_target(ui.ctx()).is_some())
                {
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
            Hit::Header(_) | Hit::Body(_) | Hit::Object(_) if m.ctrl && !m.shift => CursorIcon::Grab,
            _ => CursorIcon::Default,
        };
        ui.ctx().set_cursor_icon(icon);
    }

    fn wheel(&mut self, p: Pos2, unit: MouseWheelUnit, delta: Vec2, m: Modifiers) {
        let notches = notches(unit, delta);
        if m.ctrl {
            let speed = 0.18 * self.settings.zoom_sensitivity;
            self.zoom_toward(p, f64::from((notches.y * speed).clamp(-1.5, 1.5)).exp());
            return;
        }
        if self.canvas.editor.is_some_and(|r| r.contains(p)) {
            return;
        }
        if let Hit::Object(id) | Hit::Edge(id, _) = self.hit(p)
            && self.scroll_document(&id, notches.y)
        {
            return;
        }
        self.stop_flight();
        if let Hit::Body(id) = self.hit(p)
            && self.active.as_ref() == Some(&id)
            && self.detail_of(&id) == Detail::Interactive
            && self.terminal(&id).is_some()
        {
            self.wheel_terminal(&id, p, notches.y, m);
            return;
        }
        let d = if m.shift && notches.x == 0.0 { vec2(notches.y, 0.0) } else { notches } * 60.0;
        self.moves_by_hand(false);
        self.doc.current_mut().camera.pan(d.x.into(), d.y.into());
        self.touch();
        self.ctx.request_repaint();
    }
}

/// A wheel detent is one line event, or about 50 points on precise devices.
pub(super) fn notches(unit: MouseWheelUnit, delta: Vec2) -> Vec2 {
    match unit {
        MouseWheelUnit::Line => delta,
        MouseWheelUnit::Point => delta / 50.0,
        MouseWheelUnit::Page => delta * 5.0,
    }
}

fn edge_cursor(e: (i8, i8)) -> CursorIcon {
    match e {
        (0, _) => CursorIcon::ResizeVertical,
        (_, 0) => CursorIcon::ResizeHorizontal,
        (a, b) if a == b => CursorIcon::ResizeNwSe,
        _ => CursorIcon::ResizeNeSw,
    }
}
