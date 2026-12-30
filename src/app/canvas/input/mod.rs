//! Pointer input on the canvas: hit testing and gestures.

mod layout;
mod terminal;

use std::time::{Duration, Instant};

use eframe::egui::{self, CursorIcon, Event, Modifiers, MouseWheelUnit, PointerButton, Pos2, Ui, Vec2, vec2};

use super::{Menu, world};
use crate::app::App;
use crate::geometry::{self as geo, Detail};
use crate::model;
use crate::terminal::input::{MouseEvent, encode_mouse};
use layout::{CtrlClick, Move};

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

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Hit {
    Canvas,
    Header(String),
    Body(String),
    Edge(String, (i8, i8)),
    GroupTitle(String),
}

impl App {
    pub(super) fn hit(&self, p: Pos2) -> Hit {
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

    pub(super) fn open_menu_at(&mut self, p: Pos2) {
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
                    self.fit_group(&id);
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

fn edge_cursor(e: (i8, i8)) -> CursorIcon {
    match e {
        (0, _) => CursorIcon::ResizeVertical,
        (_, 0) => CursorIcon::ResizeHorizontal,
        (a, b) if a == b => CursorIcon::ResizeNwSe,
        _ => CursorIcon::ResizeNeSw,
    }
}
