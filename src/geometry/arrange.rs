//! Placing frames without overlap.

use super::{Point, Rect, bounds};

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::point;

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
}
