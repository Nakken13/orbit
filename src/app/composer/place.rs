//! Places on the canvas for terminals that do not exist yet.

use crate::geometry::{Arrange, GAP, Point, Rect, arrange, bounds, free_slot};

/// One place for each entry, none over another or over what is `taken`. Those without a wish stay together
/// in a grid near `near`.
pub fn places(
    size: (f64, f64),
    wishes: &[Option<Point>],
    near: Point,
    taken: &[Rect],
    aspect: f64,
) -> Vec<Rect> {
    let mut taken = taken.to_vec();
    let mut place = |size, near| {
        let r = free_slot(size, near, &taken);
        taken.push(r);
        r
    };
    let granted: Vec<Option<Rect>> = wishes.iter().map(|w| Some(place(size, (*w)?))).collect();
    let rest = granted.iter().filter(|r| r.is_none()).count();
    let grid = arrange(&vec![Rect::new(0.0, 0.0, size.0, size.1); rest], Arrange::Balanced, aspect);
    let corner = bounds(grid.iter().copied()).map(|b| place((b.w, b.h), near)).unwrap_or_default();
    let mut grid = grid.into_iter().map(|r| r.translated(corner.x, corner.y));
    granted.into_iter().filter_map(|r| r.or_else(|| grid.next())).collect()
}

/// The next free place in a direction, for a move with the keyboard. `all` are the current places.
pub fn next_to(all: &[Rect], i: usize, (dx, dy): (f64, f64), taken: &[Rect]) -> Option<Rect> {
    /// Further than anyone would press an arrow for one move.
    const STEPS: u32 = 100;
    let from = all.get(i)?;
    let others = || all.iter().enumerate().filter(|(o, _)| *o != i).map(|(_, r)| r).chain(taken);
    (1..=STEPS)
        .map(|n| from.translated(dx * f64::from(n) * (from.w + GAP), dy * f64::from(n) * (from.h + GAP)))
        .find(|r| !others().any(|o| o.expanded(GAP / 2.0).intersects(r)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::point;

    const SIZE: (f64, f64) = (700.0, 400.0);

    fn apart(all: &[Rect], taken: &[Rect]) {
        for (i, a) in all.iter().enumerate() {
            assert_eq!((a.w, a.h), SIZE);
            assert!(all[i + 1..].iter().chain(taken).all(|b| !a.intersects(b)), "{all:?}");
        }
    }

    #[test]
    fn terminals_without_a_wish_form_a_grid_beside_what_is_there() {
        let taken = [Rect::new(0.0, 0.0, 800.0, 500.0), Rect::new(900.0, 0.0, 300.0, 300.0)];
        let all = places(SIZE, &[None; 5], point(400.0, 250.0), &taken, 16.0 / 9.0);
        assert_eq!(all.len(), 5);
        apart(&all, &taken);
        let area = bounds(all.iter().copied()).unwrap();
        assert!(area.w <= 3.0 * SIZE.0 + 2.0 * GAP && area.h <= 3.0 * SIZE.1 + 2.0 * GAP, "{area:?}");
        assert!(all[0].x < all[1].x && all[0].y == all[1].y, "in the order of the list");
    }

    #[test]
    fn a_wish_is_granted_when_it_is_free_and_moved_when_it_is_not() {
        let taken = [Rect::new(0.0, 0.0, 800.0, 500.0)];
        let (free, over) = (point(5000.0, 5000.0), point(400.0, 250.0));
        let wishes = [None, Some(free), Some(over), Some(free), None];
        let all = places(SIZE, &wishes, point(5000.0, 5000.0), &taken, 1.6);
        apart(&all, &taken);
        assert_eq!(all[1].center(), free);
        assert!((all[2].center().x - over.x).abs() < 1600.0 && (all[2].center().y - over.y).abs() < 1000.0);
    }

    #[test]
    fn a_wish_at_a_granted_place_is_granted_again() {
        let taken = [Rect::new(0.0, 0.0, 800.0, 500.0)];
        let all = places(SIZE, &[None; 4], point(0.0, 0.0), &taken, 1.6);
        let wishes: Vec<_> = all.iter().map(|r| Some(r.center())).collect();
        assert_eq!(places(SIZE, &wishes, point(9000.0, 0.0), &taken, 1.6), all);
    }

    #[test]
    fn the_keyboard_moves_past_what_is_in_the_way() {
        let taken = [Rect::new(724.0, 0.0, 700.0, 400.0)];
        let all = [Rect::new(0.0, 0.0, 700.0, 400.0), Rect::new(0.0, 424.0, 700.0, 400.0)];
        let right = next_to(&all, 0, (1.0, 0.0), &taken).unwrap();
        assert_eq!((right.x, right.y), (1448.0, 0.0));
        let down = next_to(&all, 0, (0.0, 1.0), &taken).unwrap();
        assert_eq!((down.x, down.y), (0.0, 848.0));
        let left = next_to(&all, 0, (-1.0, 0.0), &taken).unwrap();
        assert_eq!((left.x, left.y), (-724.0, 0.0));
    }
}
