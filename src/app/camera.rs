//! Camera movement: animation, zoom, history and what to show.

use std::time::{Duration, Instant};

use eframe::egui;

use super::{App, Flight, canvas};
use crate::geometry::{self as geo, Camera, point};
use crate::model;

impl App {
    #[doc(hidden)]
    pub fn camera_flying(&self) -> bool {
        self.moving()
    }

    fn moving(&self) -> bool {
        self.flight.is_some()
            || self.zoom_goal.is_some()
            || self.camera_moved.elapsed() < Duration::from_millis(90)
    }

    /// Area not covered by the floating bars.
    fn free_view(&self) -> geo::Rect {
        geo::Rect::new(24.0, 64.0, (self.view.w - 48.0).max(100.0), (self.view.h - 64.0 - 60.0).max(100.0))
    }

    fn fly_to(&mut self, to: Camera) {
        let from = self.doc.current().camera;
        if from == to {
            return;
        }
        let ws = self.doc.current().id.clone();
        self.back.push((ws, from));
        if self.back.len() > 50 {
            self.back.remove(0);
        }
        self.animate_to(to);
    }

    fn animate_to(&mut self, to: Camera) {
        self.zoom_goal = None;
        self.flight = Some(Flight { from: self.doc.current().camera, to, start: Instant::now() });
        self.touch();
        self.ctx.request_repaint();
    }

    pub(super) fn go_back(&mut self) {
        let ws = self.doc.current().id.clone();
        if let Some(i) = self.back.iter().rposition(|(w, _)| *w == ws) {
            let (_, camera) = self.back.remove(i);
            self.animate_to(camera);
        }
    }

    pub fn fit_all(&mut self) {
        if let Some(b) = self.doc.current().content() {
            self.fly_to(Camera::fitting(b.expanded(24.0), self.free_view(), 1.0));
        }
    }

    /// Fills the window with one terminal. Its grid is unchanged, so the program is undisturbed.
    pub fn focus_session(&mut self, id: &str) {
        let Some((ws, s)) = self.doc.locate(id) else { return };
        let (rect, group) = (s.rect, s.group.clone());
        self.switch_workspace(ws);
        if let Some(g) = group.and_then(|g| self.doc.current_mut().group_mut(&g).map(|g| &mut g.collapsed)) {
            *g = false;
        }
        self.select_only(id);
        self.active = Some(id.to_owned());
        self.doc.current_mut().raise(id);
        self.fly_to(Camera::fitting(rect, self.free_view(), 1.25));
    }

    pub(super) fn focus_group(&mut self, id: &str) {
        if let Some(r) = self.doc.current().group(id).map(model::Group::shown) {
            self.fly_to(Camera::fitting(r.expanded(16.0), self.free_view(), 1.0));
        }
    }

    /// Moves the camera only when the session is not comfortably visible.
    pub(super) fn reveal(&mut self, id: &str) {
        let Some(r) = self.doc.current().session(id).map(|s| s.rect) else { return };
        let camera = self.doc.current().camera;
        let s = camera.rect_to_screen(r);
        let f = self.free_view();
        let inside = s.x >= f.x - 1.0
            && s.y >= f.y - 1.0
            && s.right() <= f.right() + 1.0
            && s.bottom() <= f.bottom() + 1.0;
        if !inside || camera.zoom < 0.75 {
            self.fly_to(Camera::fitting(r, f, 1.0));
        }
    }

    pub(super) fn switch_workspace(&mut self, index: usize) {
        if index != self.doc.active && index < self.doc.workspaces.len() {
            self.doc.active = index;
            self.flight = None;
            self.zoom_goal = None;
            self.selection.clear();
            self.selected_group = None;
            self.active = None;
            self.find = None;
            self.canvas = canvas::State::default();
            self.touch();
        }
    }

    pub(super) fn step_camera(&mut self, dt: f32) {
        let view = point(self.view.w, self.view.h);
        if let Some(f) = &self.flight {
            let duration = if self.settings.reduced_motion { 0.0 } else { 0.22 };
            let t = if duration == 0.0 { 1.0 } else { f.start.elapsed().as_secs_f64() / duration };
            let eased = 1.0 - (1.0 - t.min(1.0)).powi(3);
            self.doc.current_mut().camera = Camera::lerp(f.from, f.to, eased, view);
            if t >= 1.0 {
                self.flight = None;
            }
            self.camera_moved = Instant::now();
            self.ctx.request_repaint();
        }
        if let Some((at, goal)) = self.zoom_goal {
            let camera = &mut self.doc.current_mut().camera;
            let left = (goal / camera.zoom).ln();
            let done = left.abs() < 0.002;
            let k = if done { 1.0 } else { 1.0 - (-f64::from(dt.min(0.05)) * 26.0).exp() };
            camera.zoom_at(point(at.x.into(), at.y.into()), (left * k).exp());
            if done {
                self.zoom_goal = None;
            }
            self.camera_moved = Instant::now();
            self.touch();
            self.ctx.request_repaint();
        }
        let settle = Duration::from_millis(95);
        if self.camera_moved.elapsed() < settle {
            // One more frame to redraw text sharply at the final scale.
            self.ctx.request_repaint_after(settle);
        }
    }

    pub(super) fn zoom_by(&mut self, factor: f64) {
        let center = egui::pos2(self.view.w as f32 / 2.0, self.view.h as f32 / 2.0);
        self.zoom_toward(center, factor);
    }

    pub(super) fn zoom_toward(&mut self, at: egui::Pos2, factor: f64) {
        let current = self.zoom_goal.map_or(self.doc.current().camera.zoom, |g| g.1);
        let goal = (current * factor).clamp(geo::MIN_ZOOM, geo::MAX_ZOOM);
        self.flight = None;
        if self.settings.reduced_motion {
            let c = &mut self.doc.current_mut().camera;
            c.zoom_at(point(at.x.into(), at.y.into()), goal / c.zoom);
            self.camera_moved = Instant::now();
            self.touch();
        } else {
            self.zoom_goal = Some((at, goal));
        }
        self.ctx.request_repaint();
    }
}
