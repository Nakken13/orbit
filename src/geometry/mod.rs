//! World-space geometry, camera and arrangement algorithms. World units are logical pixels at
//! 100 % zoom, in `f64` so far-away terminals do not lose precision.

mod arrange;
mod detail;
mod neighbour;
mod snap;

use serde::{Deserialize, Serialize};

pub use arrange::{
    Arrange, Axis, Block, GAP, Shape, arrange, arrange_blocks, free_slot, same_size, space_evenly,
};
pub use detail::{Card, Detail, Readable, detail};
pub use neighbour::{Direction, neighbour, reading_order};
pub use snap::{Guide, snap};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}
pub const fn point(x: f64, y: f64) -> Point {
    Point { x, y }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
    pub fn from_corners(a: Point, b: Point) -> Self {
        Self::new(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs())
    }
    pub fn right(&self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
    pub fn center(&self) -> Point {
        point(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }
    pub fn intersects(&self, o: &Self) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    pub fn translated(&self, dx: f64, dy: f64) -> Self {
        Self::new(self.x + dx, self.y + dy, self.w, self.h)
    }
    pub fn expanded(&self, by: f64) -> Self {
        Self::new(self.x - by, self.y - by, self.w + 2.0 * by, self.h + 2.0 * by)
    }
    /// With both axes exchanged, so that what works for rows works for columns.
    pub fn turned(&self) -> Self {
        Self::new(self.y, self.x, self.h, self.w)
    }
    pub fn is_valid(&self) -> bool {
        [self.x, self.y, self.w, self.h].iter().all(|v| v.is_finite() && v.abs() < 1e9)
            && self.w > 0.0
            && self.h > 0.0
    }
}
pub fn bounds(rects: impl IntoIterator<Item = Rect>) -> Option<Rect> {
    rects.into_iter().reduce(|a, b| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        Rect::new(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y)
    })
}
/// `rect` with one side or corner moved, in a size that fits. The opposite side stays.
pub fn stretch(rect: Rect, edge: (i8, i8), by: (f64, f64), fit: impl Fn(f64, f64) -> (f64, f64)) -> Rect {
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

pub const MIN_ZOOM: f64 = 0.05;
pub const MAX_ZOOM: f64 = 3.0;
/// Maps world to screen: `screen = (world - origin) * zoom`, relative to the canvas corner.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    pub origin: Point,
    pub zoom: f64,
}
impl Default for Camera {
    fn default() -> Self {
        Self { origin: point(0.0, 0.0), zoom: 1.0 }
    }
}
impl Camera {
    pub fn to_screen(&self, p: Point) -> Point {
        point((p.x - self.origin.x) * self.zoom, (p.y - self.origin.y) * self.zoom)
    }
    pub fn to_world(&self, s: Point) -> Point {
        point(s.x / self.zoom + self.origin.x, s.y / self.zoom + self.origin.y)
    }
    pub fn rect_to_screen(&self, r: Rect) -> Rect {
        let p = self.to_screen(point(r.x, r.y));
        Rect::new(p.x, p.y, r.w * self.zoom, r.h * self.zoom)
    }
    /// World area shown by a viewport of the given screen size.
    pub fn visible(&self, w: f64, h: f64) -> Rect {
        Rect::new(self.origin.x, self.origin.y, w / self.zoom, h / self.zoom)
    }
    pub fn pan(&mut self, dx: f64, dy: f64) {
        self.origin.x -= dx / self.zoom;
        self.origin.y -= dy / self.zoom;
    }
    /// Zooms while keeping the world point under `cursor` fixed on screen.
    pub fn zoom_at(&mut self, cursor: Point, factor: f64) {
        let anchor = self.to_world(cursor);
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        self.origin = point(anchor.x - cursor.x / self.zoom, anchor.y - cursor.y / self.zoom);
    }
    /// Camera centred on `target`, zoomed to fit but never beyond `max_zoom`.
    pub fn fitting(target: Rect, view: Rect, max_zoom: f64) -> Self {
        let zoom = (view.w / target.w.max(1.0))
            .min(view.h / target.h.max(1.0))
            .min(max_zoom)
            .clamp(MIN_ZOOM, MAX_ZOOM);
        let (c, v) = (target.center(), view.center());
        Self { origin: point(c.x - v.x / zoom, c.y - v.y / zoom), zoom }
    }
    /// This camera, moved as little as shows all of `target` in `view`. It zooms out only for a target that
    /// is larger than the view.
    pub fn showing(self, target: Rect, view: Rect) -> Self {
        let (s, mut to) = (self.rect_to_screen(target), self);
        // A rounding error is no reason to move.
        if s.w > view.w + 1.0 || s.h > view.h + 1.0 {
            return Self::fitting(target, view, self.zoom);
        }
        let by = |at: f64, size: f64, from: f64, room: f64| {
            let d = at.clamp(from, from + (room - size).max(0.0)) - at;
            if d.abs() > 1.0 { d } else { 0.0 }
        };
        to.pan(by(s.x, s.w, view.x, view.w), by(s.y, s.h, view.y, view.h));
        to
    }
    /// Like [`Self::fitting`] without zoom limits, for maps of the whole workspace.
    pub fn fitting_free(target: Rect, view: Rect) -> Self {
        let zoom = (view.w / target.w.max(1.0)).min(view.h / target.h.max(1.0));
        let (c, v) = (target.center(), view.center());
        Self { origin: point(c.x - v.x / zoom, c.y - v.y / zoom), zoom }
    }
    /// Interpolates so that the motion is uniform in perceived scale.
    pub fn lerp(a: Self, b: Self, t: f64, view: Point) -> Self {
        if t >= 1.0 {
            return b;
        }
        let zoom = (a.zoom.ln() + (b.zoom.ln() - a.zoom.ln()) * t).exp();
        // Position follows scale: at each instant the same screen point stays the fixed point.
        let k = if (b.zoom - a.zoom).abs() < 1e-9 * a.zoom {
            t
        } else {
            (1.0 / a.zoom - 1.0 / zoom) / (1.0 / a.zoom - 1.0 / b.zoom)
        };
        let mid = |c: &Self| c.to_world(point(view.x / 2.0, view.y / 2.0));
        let (ma, mb) = (mid(&a), mid(&b));
        let m = point(ma.x + (mb.x - ma.x) * k, ma.y + (mb.y - ma.y) * k);
        Self { origin: point(m.x - view.x / 2.0 / zoom, m.y - view.y / 2.0 / zoom), zoom }
    }
    pub fn is_valid(&self) -> bool {
        self.origin.x.is_finite() && self.origin.y.is_finite() && (MIN_ZOOM..=MAX_ZOOM).contains(&self.zoom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Point, b: Point) -> bool {
        (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6
    }

    #[test]
    fn world_and_screen_round_trip() {
        let c = Camera { origin: point(-1234.5, 98765.25), zoom: 0.37 };
        let p = point(42.125, -7.5);
        assert!(close(c.to_world(c.to_screen(p)), p));
    }

    #[test]
    fn zoom_keeps_the_cursor_anchored_without_drift() {
        let mut c = Camera { origin: point(5e6, -5e6), zoom: 1.0 };
        let cursor = point(713.0, 402.0);
        let anchor = c.to_world(cursor);
        for i in 0..10_000 {
            c.zoom_at(cursor, if i % 2 == 0 { 1.1 } else { 1.0 / 1.1 });
        }
        assert!((c.to_world(cursor).x - anchor.x).abs() < 1e-3);
        assert!((c.zoom - 1.0).abs() < 1e-9);
    }

    #[test]
    fn zoom_limits_hold_and_stay_anchored() {
        let mut c = Camera::default();
        let cursor = point(100.0, 50.0);
        let anchor = c.to_world(cursor);
        c.zoom_at(cursor, 1e9);
        assert_eq!(c.zoom, MAX_ZOOM);
        c.zoom_at(cursor, 1e-9);
        assert_eq!(c.zoom, MIN_ZOOM);
        assert!(close(c.to_world(cursor), anchor));
    }

    #[test]
    fn animation_ends_exactly_on_target() {
        let a = Camera { origin: point(10.0, 20.0), zoom: 0.1 };
        let b = Camera { origin: point(-500.0, 900.0), zoom: 2.0 };
        let v = point(1920.0, 1080.0);
        assert_eq!(Camera::lerp(a, b, 1.0, v), b);
        let start = Camera::lerp(a, b, 0.0, v);
        assert!(close(start.origin, a.origin) && (start.zoom - a.zoom).abs() < 1e-12);
        let half = Camera::lerp(a, b, 0.5, v);
        assert!(half.zoom > a.zoom && half.zoom < b.zoom && half.is_valid());
    }

    #[test]
    fn fitting_shows_everything() {
        let target = Rect::new(-100.0, 40.0, 5000.0, 900.0);
        let view = Rect::new(20.0, 60.0, 1200.0, 700.0);
        let s = Camera::fitting(target, view, 1.0).rect_to_screen(target);
        assert!(s.x >= 19.9 && s.right() <= 1220.1 && s.y >= 59.9 && s.bottom() <= 760.1);
    }
    #[test]
    fn showing_moves_no_more_than_needed() {
        let view = Rect::new(24.0, 64.0, 1000.0, 600.0);
        let c = Camera { origin: point(100.0, 50.0), zoom: 0.5 };
        let at = |x, y| c.showing(Rect::new(x, y, 760.0, 460.0), view);
        assert_eq!(at(400.0, 400.0), c, "in view already");
        let right = at(3000.0, 400.0);
        let s = right.rect_to_screen(Rect::new(3000.0, 400.0, 760.0, 460.0));
        assert!((s.right() - view.right()).abs() < 1e-6 && right.origin.y == c.origin.y && right.zoom == 0.5);
        let s = at(-900.0, -900.0).rect_to_screen(Rect::new(-900.0, -900.0, 760.0, 460.0));
        assert!((s.x - view.x).abs() < 1e-6 && (s.y - view.y).abs() < 1e-6);
        // Larger than the view.
        let wide = Rect::new(0.0, 0.0, 4000.0, 300.0);
        let to = c.showing(wide, view);
        assert!(to.zoom < 0.5 && (to.rect_to_screen(wide).w - view.w).abs() < 1e-6);
        assert_eq!(to.showing(wide, view), to);
    }
}
