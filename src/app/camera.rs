//! Camera movement: flights, zoom, history and what to show.

mod trail;

use std::time::{Duration, Instant};

use eframe::egui;

use super::{App, canvas};
use crate::geometry::{self as geo, Camera, Card, Point, bounds, point};
use crate::model;
use crate::theme::motion;
pub(super) use trail::{Trail, Way};

/// One movement of the camera at a time. Input of the user stops it where it is.
pub(super) struct Flight {
    from: Camera,
    to: Camera,
    start: Instant,
    seconds: f32,
    /// A zoom by hand: the next notch adds to it.
    zoom: bool,
}

/// A view to come back to.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewToken {
    workspace: String,
    camera: Camera,
}

/// Where a visit to another workspace began and arrived. The trails know only their own workspace.
pub(super) struct WayBack {
    pub from: ViewToken,
    pub to: ViewToken,
}

impl App {
    #[doc(hidden)]
    pub fn camera_flying(&self) -> bool {
        self.flight.is_some() || self.camera_moved.elapsed() < Duration::from_millis(90)
    }

    fn view_size(&self) -> Point {
        point(self.view.w, self.view.h)
    }

    /// Card of a terminal in use, as it would be at this zoom.
    pub(super) fn card_at(&self, s: &model::Session, zoom: f64) -> Card {
        Card {
            w: s.rect.w * zoom,
            h: s.rect.h * zoom,
            cell: f64::from(self.cell.y) * zoom,
            scale: self.ctx.pixels_per_point().into(),
            in_use: true,
        }
    }

    /// Where the camera goes, or where it is. The middle of a flight is not a view to return to.
    pub(super) fn heading(&self) -> Camera {
        self.flight.as_ref().map_or(self.doc.current().camera, |f| f.to)
    }

    pub fn view_token(&self) -> ViewToken {
        ViewToken { workspace: self.doc.current().id.clone(), camera: self.heading() }
    }

    /// Where the last visit came from, while the user is still where it arrived, apart from a move too
    /// small to be a step.
    fn way_home(&self) -> Option<&ViewToken> {
        let WayBack { from, to } = self.way_back.as_ref()?;
        let here =
            to.workspace == self.doc.current().id && !trail::far(to.camera, self.heading(), self.view_size());
        let exists = self.doc.workspaces.iter().any(|w| w.id == from.workspace);
        (here && exists).then_some(from)
    }

    /// Does nothing when the workspace no longer exists.
    pub fn return_to(&mut self, token: &ViewToken) {
        if let Some(i) = self.doc.workspaces.iter().position(|w| w.id == token.workspace) {
            self.switch_workspace(i);
            self.fly_to(token.camera);
        }
    }

    /// Area not covered by the floating bars.
    fn free_view(&self) -> geo::Rect {
        self.free_area()
    }

    fn trail(&mut self) -> &mut Trail {
        let at = self.heading();
        self.trails.entry(self.doc.current().id.clone()).or_insert_with(|| Trail::new(at))
    }

    /// Called before each move by the user. `held` while the button that began it is down.
    pub(super) fn moves_by_hand(&mut self, held: bool) {
        let (at, view) = (self.heading(), self.view_size());
        self.trail().moved(Instant::now(), at, view, held);
    }

    pub(super) fn stop_flight(&mut self) {
        let goal = self.view_token();
        if self.flight.take().is_some() {
            let here = self.view_token();
            // A visit that was going there has arrived.
            if let Some(w) = self.way_back.as_mut().filter(|w| w.to == goal) {
                w.to = here;
            }
            let (at, view) = (self.heading(), self.view_size());
            self.trail().interrupted(Instant::now(), at, view);
            self.touch();
        }
    }

    pub(super) fn fly_to(&mut self, to: Camera) {
        let (from, view) = (self.heading(), self.view_size());
        if from != to {
            self.trail().flown(from, to, view);
            self.animate_to(to, false);
        }
    }

    fn animate_to(&mut self, to: Camera, zoom: bool) {
        let from = self.doc.current().camera;
        if self.reduced_motion() {
            self.flight = None;
            self.doc.current_mut().camera = to;
            self.camera_moved = Instant::now();
        } else {
            let seconds = motion::flight(trail::distance(from, to, self.view_size()));
            self.flight = Some(Flight { from, to, start: Instant::now(), seconds, zoom });
        }
        self.touch();
        self.ctx.request_repaint();
    }

    pub(super) fn travel(&mut self, way: Way) {
        if way == Way::Back
            && let Some(home) = self.way_home().cloned()
        {
            self.return_to(&home);
            return;
        }
        let (at, view) = (self.heading(), self.view_size());
        if let Some(to) = self.trail().travel(way, at, view) {
            self.animate_to(to, false);
        }
    }

    pub(super) fn can_travel(&self, way: Way) -> bool {
        let trail = self.trails.get(&self.doc.current().id);
        way == Way::Back && self.way_home().is_some()
            || trail.is_some_and(|t| t.can_travel(way, self.heading(), self.view_size()))
    }

    fn fit(&mut self, r: geo::Rect, margin: f64) {
        self.fly_to(Camera::fitting(r.expanded(margin), self.free_view(), 1.0));
    }

    pub fn fit_all(&mut self) {
        if let Some(to) = self.view_of_all(self.doc.current()) {
            self.fly_to(to);
        }
    }

    /// Where Fit all goes.
    pub(super) fn view_of_all(&self, w: &model::Workspace) -> Option<Camera> {
        Some(Camera::fitting(w.content()?.expanded(24.0), self.free_view(), 1.0))
    }

    /// Fills the window with one terminal. Its grid is unchanged, so the program is undisturbed.
    pub fn focus_session(&mut self, id: &str) {
        let Some(rect) = self.uncover(id) else { return };
        self.type_from(id, Camera::fitting(rect, self.free_view(), 1.25));
    }

    /// Shows the workspace of a session, with its group open. Returns its place.
    pub(super) fn uncover(&mut self, id: &str) -> Option<geo::Rect> {
        let (ws, s) = self.doc.locate(id)?;
        let (rect, group) = (s.rect, s.group.clone());
        self.switch_workspace(ws);
        if let Some(g) = group.and_then(|g| self.doc.current_mut().group_mut(&g).map(|g| &mut g.collapsed)) {
            *g = false;
        }
        Some(rect)
    }

    /// Selects a terminal and gives it the keyboard, in the view `to`.
    pub(super) fn type_from(&mut self, id: &str, to: Camera) {
        self.select_only(id);
        self.give_keyboard(id);
        self.raise(id);
        self.fly_to(to);
        // The camera was already there, or jumped: no end of a flight will judge this card again. It
        // counts as new, and the canvas does not get what is typed before the next frame.
        if self.flight.is_none()
            && let Some(l) = self.live.get_mut(id)
            && l.detail != Some(geo::Detail::Interactive)
        {
            l.detail = None;
            self.camera_moved = Instant::now();
            self.ctx.request_repaint();
        }
    }

    pub(super) fn fit_group(&mut self, id: &str) {
        if let Some(r) = self.doc.current().group(id).map(model::Group::shown) {
            self.fit(r, 16.0);
        }
    }

    /// Shows the selected group, terminals and objects, without giving them the keyboard.
    pub(super) fn fit_selection(&mut self) {
        let w = self.doc.current();
        if let Some(g) = self.selected_group.clone().filter(|g| w.group(g).is_some()) {
            self.fit_group(&g);
            return;
        }
        let chosen = w.shown_items().filter(|i| self.selection.iter().any(|id| id == i.id()));
        match bounds(chosen.map(|i| i.rect())) {
            Some(b) => self.fit(b, 24.0),
            None => self.info("Select a terminal or a group first"),
        }
    }

    pub(super) fn reveal(&mut self, id: &str) {
        if let Some(r) = self.doc.current().item(id).map(|i| i.rect()) {
            self.reveal_area(r);
        }
    }

    /// The nearest view, from where the camera goes, that shows all of an area.
    pub(super) fn view_showing(&self, r: geo::Rect) -> Camera {
        self.heading().showing(r, self.free_view())
    }

    pub(super) fn bring_into_view(&mut self, r: geo::Rect) {
        self.fly_to(self.view_showing(r));
    }

    /// Moves the camera only when the area is not comfortably visible.
    pub(super) fn reveal_area(&mut self, r: geo::Rect) {
        let camera = self.heading();
        if self.view_showing(r) != camera || camera.zoom < 0.75 {
            self.fit(r, 0.0);
        }
    }

    pub(super) fn switch_workspace(&mut self, index: usize) {
        if index != self.doc.active && index < self.doc.workspaces.len() {
            self.end_edit();
            if let Some(f) = self.flight.take() {
                self.doc.current_mut().camera = f.to;
            }
            self.doc.active = index;
            self.keep_view();
            self.way_back = None;
            self.selection.clear();
            self.selected_group = None;
            self.active = None;
            self.find = None;
            self.canvas = canvas::State::default();
            self.touch();
        }
    }

    pub(super) fn step_camera(&mut self) {
        if let Some(f) = &self.flight {
            let t = motion::progress(f.start.elapsed(), f.seconds, self.reduced_motion());
            let eased = 1.0 - (1.0 - f64::from(t)).powi(3);
            self.doc.current_mut().camera = Camera::lerp(f.from, f.to, eased, self.view_size());
            if t >= 1.0 {
                self.flight = None;
                // A save on the way kept a view from the middle. The same when it is stopped.
                self.touch();
            }
            self.camera_moved = Instant::now();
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
        if self.flight.as_ref().is_some_and(|f| !f.zoom) {
            self.stop_flight();
        }
        self.moves_by_hand(false);
        let goal = (self.heading().zoom * factor).clamp(geo::MIN_ZOOM, geo::MAX_ZOOM);
        let mut to = self.doc.current().camera;
        if goal == to.zoom && self.flight.is_none() {
            return;
        }
        to.zoom_at(point(at.x.into(), at.y.into()), goal / to.zoom);
        self.animate_to(to, true);
    }
}
