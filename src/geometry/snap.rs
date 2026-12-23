//! Aligning a moving frame with its neighbours.

use super::Rect;
use super::arrange::GAP;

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

    #[test]
    fn snapping_aligns_edges_and_gaps() {
        let other = Rect::new(0.0, 0.0, 100.0, 100.0);
        let (dx, dy, guides) = snap(Rect::new(121.0, 3.0, 100.0, 100.0), &[other], 6.0);
        assert_eq!((dx, dy), (3.0, -3.0));
        assert_eq!(guides.len(), 2);
        assert_eq!(snap(Rect::new(300.0, 300.0, 50.0, 50.0), &[other], 6.0).2, []);
    }
}
