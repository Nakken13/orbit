//! World-space geometry, camera and arrangement algorithms. World units are logical pixels at
//! 100 % zoom, in `f64` so far-away terminals do not lose precision.

use serde::{Deserialize, Serialize};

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
        self.origin.x.is_finite()
            && self.origin.y.is_finite()
            && (MIN_ZOOM..=MAX_ZOOM).contains(&self.zoom)
    }
}

/// How much of a terminal is worth drawing at its current on-screen size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail {
    Overview,
    Preview,
    Interactive,
}

/// Picks the presentation mode. `previous` widens the band around each threshold so small camera
/// movements cannot make a terminal flicker between modes.
pub fn detail(zoom: f64, screen_w: f64, screen_h: f64, previous: Option<Detail>) -> Detail {
    use Detail::*;
    const BAND: f64 = 0.03;
    let shift = |mode_above: bool| if mode_above { -BAND } else { BAND };
    let interactive = 0.75 + previous.map_or(0.0, |p| shift(p == Interactive));
    let preview = 0.35 + previous.map_or(0.0, |p| shift(p != Overview));
    if zoom >= interactive {
        Interactive
    } else if zoom >= preview && screen_w >= 170.0 && screen_h >= 80.0 {
        Preview
    } else {
        Overview
    }
}

pub const GAP: f64 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrange {
    Grid,
    Horizontal,
    Vertical,
    /// Chooses the column count that best matches the window's aspect ratio.
    Balanced,
}

/// New positions for `rects`, keeping their order, sizes and overall top-left corner.
pub fn arrange(rects: &[Rect], how: Arrange, aspect: f64) -> Vec<Rect> {
    let Some(area) = bounds(rects.iter().copied()) else { return Vec::new() };
    let n = rects.len();
    let w = rects.iter().map(|r| r.w).fold(0.0, f64::max);
    let h = rects.iter().map(|r| r.h).fold(0.0, f64::max);
    let cols = match how {
        Arrange::Horizontal => n,
        Arrange::Vertical => 1,
        Arrange::Grid => (n as f64).sqrt().ceil() as usize,
        Arrange::Balanced => {
            let score = |c: usize| {
                let rows = n.div_ceil(c);
                let shape = (c as f64 * (w + GAP) - GAP) / (rows as f64 * (h + GAP) - GAP);
                (shape / aspect).ln().abs() + 0.05 * (c * rows - n) as f64
            };
            (1..=n).min_by(|&a, &b| score(a).total_cmp(&score(b))).unwrap_or(1)
        }
    };
    rects
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let (c, row) = (i % cols, i / cols);
            Rect::new(area.x + c as f64 * (w + GAP), area.y + row as f64 * (h + GAP), r.w, r.h)
        })
        .collect()
}

/// First free slot for a new terminal, near `near`.
pub fn free_slot(size: (f64, f64), near: Point, taken: &[Rect]) -> Rect {
    let base = Rect::new(near.x - size.0 / 2.0, near.y - size.1 / 2.0, size.0, size.1);
    let free = |r: &Rect| !taken.iter().any(|t| t.expanded(GAP / 2.0).intersects(r));
    if free(&base) {
        return base;
    }
    // Slots flush with existing terminals keep the canvas tidy.
    taken
        .iter()
        .flat_map(|t| {
            [
                Rect::new(t.right() + GAP, t.y, size.0, size.1),
                Rect::new(t.x, t.bottom() + GAP, size.0, size.1),
                Rect::new(t.x - GAP - size.0, t.y, size.0, size.1),
                Rect::new(t.x, t.y - GAP - size.1, size.0, size.1),
            ]
        })
        .filter(free)
        .min_by(|a, b| {
            let d = |r: &Rect| (r.center().x - near.x).hypot((r.center().y - near.y) * 1.3);
            d(a).total_cmp(&d(b))
        })
        .unwrap_or(base)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Guide {
    Vertical(f64),
    Horizontal(f64),
}

/// Offset that aligns `moving` with neighbours (edges, centres or the standard gap), if any is
/// within `tolerance` world units.
pub fn snap(moving: Rect, others: &[Rect], tolerance: f64) -> (f64, f64, Vec<Guide>) {
    let mut best_x: Option<(f64, f64)> = None;
    let mut best_y: Option<(f64, f64)> = None;
    let consider = |best: &mut Option<(f64, f64)>, delta: f64, line: f64| {
        if delta.abs() <= tolerance && best.is_none_or(|(d, _)| delta.abs() < d.abs()) {
            *best = Some((delta, line));
        }
    };
    for o in others {
        for (from, to) in [
            (moving.x, o.x),
            (moving.right(), o.right()),
            (moving.center().x, o.center().x),
            (moving.x, o.right() + GAP),
            (moving.right(), o.x - GAP),
        ] {
            consider(&mut best_x, to - from, to);
        }
        for (from, to) in [
            (moving.y, o.y),
            (moving.bottom(), o.bottom()),
            (moving.center().y, o.center().y),
            (moving.y, o.bottom() + GAP),
            (moving.bottom(), o.y - GAP),
        ] {
            consider(&mut best_y, to - from, to);
        }
    }
    let guides = best_x
        .map(|(_, l)| Guide::Vertical(l))
        .into_iter()
        .chain(best_y.map(|(_, l)| Guide::Horizontal(l)))
        .collect();
    (best_x.map_or(0.0, |b| b.0), best_y.map_or(0.0, |b| b.0), guides)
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
    fn detail_has_hysteresis() {
        use Detail::*;
        let d = |z, p| detail(z, 900.0 * z, 500.0 * z, p);
        assert_eq!(d(0.1, None), Overview);
        assert_eq!(d(0.5, None), Preview);
        assert_eq!(d(1.0, None), Interactive);
        assert_eq!(d(0.74, Some(Interactive)), Interactive);
        assert_eq!(d(0.76, Some(Preview)), Preview);
        assert_eq!(d(0.34, Some(Preview)), Preview);
        assert_eq!(d(0.36, Some(Overview)), Overview);
        assert_eq!(detail(0.6, 120.0, 60.0, None), Overview, "too small to preview");
    }

    #[test]
    fn arrangements_never_overlap_or_resize() {
        let rects: Vec<Rect> = (0..11)
            .map(|i| Rect::new(f64::from(i) * 3.0, 0.0, 700.0 + f64::from(i % 3) * 90.0, 420.0))
            .collect();
        for how in [Arrange::Grid, Arrange::Horizontal, Arrange::Vertical, Arrange::Balanced] {
            let out = arrange(&rects, how, 16.0 / 9.0);
            assert_eq!(out.len(), rects.len());
            for (i, a) in out.iter().enumerate() {
                assert_eq!((a.w, a.h), (rects[i].w, rects[i].h));
                assert!(out[i + 1..].iter().all(|b| !a.intersects(b)), "{how:?}");
            }
        }
        assert!(arrange(&[], Arrange::Grid, 1.0).is_empty());
    }

    #[test]
    fn new_terminals_land_in_free_space() {
        let mut taken = Vec::new();
        for _ in 0..20 {
            let r = free_slot((760.0, 460.0), point(0.0, 0.0), &taken);
            assert!(taken.iter().all(|t: &Rect| !t.intersects(&r)));
            taken.push(r);
        }
    }

    #[test]
    fn snapping_aligns_edges_and_gaps() {
        let other = Rect::new(0.0, 0.0, 100.0, 100.0);
        let (dx, dy, guides) = snap(Rect::new(121.0, 3.0, 100.0, 100.0), &[other], 6.0);
        assert_eq!((dx, dy), (3.0, -3.0));
        assert_eq!(guides.len(), 2);
        assert_eq!(snap(Rect::new(300.0, 300.0, 50.0, 50.0), &[other], 6.0).2, []);
    }
}
