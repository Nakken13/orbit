//! The infinite canvas: shared state, coordinates and the order of drawing.

mod card;
mod frames;
mod input;

use std::time::{Duration, Instant};

use eframe::egui::{self, Painter, Pos2, Rect, Sense, Shape, Ui, Vec2, pos2, vec2};

use super::App;
use super::status::Kind as StatusKind;
use crate::geometry::{self as geo, point};
use crate::model::Session;
use crate::terminal::NEVER;
use crate::theme;
use input::Gesture;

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
}
