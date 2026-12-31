//! The infinite canvas: shared state, coordinates and the order of drawing.

mod card;
mod frames;
mod input;
pub(crate) mod peek;

use std::collections::HashSet;
use std::time::Instant;

use eframe::egui::{
    self, CursorIcon, Event, Painter, PointerButton, Pos2, Rect, Response, Sense, Shape, Ui, Vec2, pos2, vec2,
};

use super::App;
use super::controls::{context_menu, menu_at};
use crate::geometry::{self as geo, point};
use crate::git::conflicts::Conflicts;
use crate::model::{Item, Session};
use crate::objects::Object;
use crate::terminal::NEVER;
use crate::theme::{self, radius};
use input::Gesture;
pub(super) use input::Step;

/// What the main button of the pointer does on the canvas.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tool {
    #[default]
    Select,
    /// Moves the view, wherever it is pressed.
    Pan,
}

#[derive(Default)]
pub struct State {
    pub tool: Tool,
    gesture: Gesture,
    clicks: Option<(Instant, Pos2, u8)>,
    /// Areas of buttons drawn inside frames last pass; presses there are not canvas gestures.
    buttons: Vec<Rect>,
    /// Cell last reported to a program that tracks pointer motion.
    reported: Option<(usize, usize)>,
    rename: card::Rename,
    previews: card::Previews,
    pressed: Option<card::Pressed>,
    conflicts: Conflicts,
    pub menu: Menu,
    /// Where the click was that opened it.
    pub clicked: geo::Point,
    /// Where the edited object was drawn last; presses and the wheel there are for its text.
    editor: Option<Rect>,
    create: Option<Create>,
    peek: peek::Peek,
}

/// The menu of a double click on empty space.
struct Create {
    at: Pos2,
    opens: bool,
}

#[derive(Clone, Default, PartialEq)]
pub enum Menu {
    #[default]
    Canvas,
    Session(String),
    Object(String),
    Group(String),
}

/// Copy of what is drawn, which leaves drawing free to update runtime state.
enum Shown {
    Session(Box<Session>),
    Object { object: Object, selected: bool },
}

fn to_egui(r: geo::Rect) -> Rect {
    Rect::from_min_size(pos2(r.x as f32, r.y as f32), vec2(r.w as f32, r.h as f32))
}

fn world(p: Pos2) -> geo::Point {
    point(p.x.into(), p.y.into())
}

/// The middle button always moves the view. This gives the main one the same effect.
fn pan_with_main_button(ui: &Ui) {
    ui.input_mut(|i| {
        for e in &mut i.events {
            if let Event::PointerButton { button: button @ PointerButton::Primary, pressed: true, .. } = e {
                *button = PointerButton::Middle;
            }
        }
    });
}

impl App {
    pub(super) fn screen_rect(&self, r: geo::Rect) -> Rect {
        self.to_screen()(r)
    }

    /// Places many frames on whole pixels of the screen.
    fn to_screen(&self) -> impl Fn(geo::Rect) -> Rect + use<> {
        let (camera, ppp) = (self.doc.current().camera, self.ctx.pixels_per_point());
        move |r| {
            let snap = |v: f32| (v * ppp).round() / ppp;
            let r = to_egui(camera.rect_to_screen(r));
            Rect::from_min_max(pos2(snap(r.min.x), snap(r.min.y)), pos2(snap(r.max.x), snap(r.max.y)))
        }
    }

    fn zoom(&self) -> f32 {
        self.doc.current().camera.zoom as f32
    }

    pub(super) fn draw_canvas(&mut self, ui: &mut Ui) {
        let area = ui.max_rect();
        // Not focusable, so Tab goes from control to control and skips the canvas.
        let response = ui.interact(area, ui.scope_id().with("canvas"), Sense::CLICK | Sense::DRAG);
        let pans = self.canvas.tool == Tool::Pan && response.contains_pointer();
        if pans {
            pan_with_main_button(ui);
        }
        self.gestures(ui, &response);
        if pans {
            self.show_pan(ui, &response);
        }
        self.paint(ui, area);
        if response.secondary_clicked()
            && let Some(p) = response.interact_pointer_pos()
        {
            self.canvas.clicked = self.doc.current().camera.to_world(world(p));
            self.open_menu_at(p);
        }
        context_menu(&response, |ui| self.context_menu(ui));
        if let Some(Create { at, opens }) = self.canvas.create.take() {
            let place = self.doc.current().camera.to_world(world(at));
            if menu_at(&response, at, opens, |ui| self.create_menu(ui, place, opens)) {
                self.canvas.create = Some(Create { at, opens: false });
            }
        }
    }

    fn show_pan(&self, ui: &Ui, canvas: &Response) {
        let on_button = |p: Pos2| self.canvas.buttons.iter().any(|r| r.contains(p));
        let free = canvas.hover_pos().is_some_and(|p| !on_button(p));
        if free && matches!(self.canvas.gesture, Gesture::None) {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
    }

    fn paint(&mut self, ui: &mut Ui, area: Rect) {
        let p = ui.painter_at(area);
        p.rect_filled(area, 0.0, theme::CANVAS);
        if self.settings.show_grid {
            self.paint_grid(&p, area);
        }
        self.canvas.buttons.clear();
        self.canvas.editor = None;
        let now = self.now_ms();
        let groups: Vec<_> = self.doc.current().groups.clone();
        for g in &groups {
            self.paint_group(&p, area, g, now);
            // Collapsed, it stands for its sessions.
            let r = self.screen_rect(g.shown());
            let out = |s: &Session| self.filtered_out(&self.status(s));
            let seen = g.collapsed && self.filter.is_some() && r.intersects(area);
            if seen && self.doc.current().members(&g.id).all(out) {
                p.rect_filled(r, radius::zoomed(radius::DIALOG, self.zoom()), theme::VEIL);
            }
        }
        self.find_conflicts();
        let mut shown = Vec::new();
        let pointed = self.pointed_object(ui);
        for i in self.visible(area) {
            let s = match i {
                Shown::Session(s) => s,
                Shown::Object { object: o, selected } => {
                    self.paint_object(ui, &p, &o, pointed.as_ref() == Some(&o.id), selected);
                    if self.filter.is_some() && self.editing.as_ref().is_none_or(|e| e.id != o.id) {
                        p.rect_filled(self.screen_rect(o.rect), radius::CONTROL, theme::VEIL);
                    }
                    continue;
                }
            };
            let status = self.status(&s);
            let r = self.screen_rect(s.rect);
            if r.expand(12.0).intersects(area) {
                shown.push(s.id.clone());
                self.paint_session(ui, &p, area, &s, r, &status, now);
                if self.filtered_out(&status) {
                    let radius = radius::zoomed(radius::PANEL, self.zoom());
                    p.rect_filled(r, radius, theme::VEIL);
                }
            }
        }
        self.end_hidden_rename();
        self.go_where_pressed(ui, &shown);
        if self.canvas.editor.is_none() {
            // Its object is gone, or hidden in a collapsed group.
            self.end_edit();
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
        self.canvas.previews.retain(|run| self.live.values().any(|l| l.run == run));
        self.paint_gesture(&p, area);
    }

    /// Back to front. Objects out of view are left out; sessions there still have a status to follow.
    fn visible(&self, area: Rect) -> Vec<Shown> {
        let (w, screen) = (self.doc.current(), self.to_screen());
        let items = w.stack().into_iter().filter(|i| !w.is_collapsed(i.group()));
        let selected: HashSet<&String> = self.selection.iter().collect();
        let copy = |i: Item<'_>| match i {
            Item::Session(s) => Some(Shown::Session(Box::new(s.clone()))),
            Item::Object(o) => {
                // An edit goes on out of view, like typing in a document that is scrolled.
                let edited = self.editing.as_ref().is_some_and(|e| e.id == o.id);
                let seen = edited || screen(o.rect).expand(12.0).intersects(area);
                seen.then(|| Shown::Object { object: o.clone(), selected: selected.contains(&o.id) })
            }
        };
        items.filter_map(copy).collect()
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
}
