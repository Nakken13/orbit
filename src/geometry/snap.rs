//! Aligning a moving frame with its neighbours.

use super::arrange::GAP;
use super::{Point, Rect, point};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Guide {
    Vertical(f64),
    Horizontal(f64),
    /// One of several equal gaps, from one frame to the next.
    Gap(Point, Point),
}

/// Gaps that differ by less are equal: positions are the result of sums.
const EQUAL: f64 = 0.5;

/// The frames beside a moving one in its row, from the nearest one outwards.
struct Row {
    before: Vec<Rect>,
    after: Vec<Rect>,
}

impl Row {
    /// Frames that lie one behind the other, without those that overlap.
    fn new(moving: &Rect, others: &[Rect]) -> Self {
        let beside = |o: &&Rect| o.y < moving.bottom() && moving.y < o.bottom();
        let middle = moving.center().x;
        let next = |last: f64, back: bool| {
            let row = others.iter().filter(beside);
            if back {
                row.filter(|o| o.right() <= last).max_by(|a, b| a.right().total_cmp(&b.right()))
            } else {
                row.filter(|o| o.x >= last).min_by(|a, b| a.x.total_cmp(&b.x))
            }
        };
        // Two gaps set a rhythm. More are only shown.
        let walk = |back: bool| {
            let far = |r: &&Rect| next(if back { r.x } else { r.right() }, back);
            std::iter::successors(next(middle, back), far).take(4).copied().collect()
        };
        Self { before: walk(true), after: walk(false) }
    }

    /// Where the moving frame would begin to have the same gap as others.
    fn starts(&self, width: f64) -> impl Iterator<Item = f64> {
        let (b, a) = (&self.before, &self.after);
        let middle = match (b.first(), a.first()) {
            (Some(b), Some(a)) if a.x - b.right() > width => Some((b.right() + a.x - width) / 2.0),
            _ => None,
        };
        let after = (b.len() > 1).then(|| b[0].right() + b[0].x - b[1].right());
        let before = (a.len() > 1).then(|| a[0].x - (a[1].x - a[0].right()) - width);
        middle.into_iter().chain(after).chain(before)
    }

    /// The gaps beside `moving` that have an equal, with that one.
    fn equal_gaps(&self, moving: &Rect) -> Vec<Guide> {
        let row: Vec<&Rect> = self.before.iter().rev().chain([moving]).chain(&self.after).collect();
        let at = self.before.len();
        let gap = |i: usize| row[i + 1].x - row[i].right();
        let same = |i: usize, j: usize| (gap(i) - gap(j)).abs() < EQUAL;
        let last = row.len() - 1;
        let mut shown = vec![false; last];
        for own in [at.checked_sub(1), (at < last).then_some(at)].into_iter().flatten() {
            if gap(own) < EQUAL {
                continue;
            }
            let from = (0..own).rev().take_while(|i| same(*i, own)).last().unwrap_or(own);
            let to = (own + 1..last).take_while(|i| same(*i, own)).last().unwrap_or(own);
            if from < to {
                shown[from..=to].fill(true);
            }
        }
        let line = |i: usize| {
            let (a, b) = (row[i], row[i + 1]);
            // Beside both frames when they overlap in height. Each one overlaps the moving frame.
            let y = f64::midpoint(a.y.max(b.y), a.bottom().min(b.bottom()));
            Guide::Gap(point(a.right(), y), point(b.x, y))
        };
        (0..last).filter(|i| shown[*i]).map(line).collect()
    }
}

fn turned(g: Guide) -> Guide {
    match g {
        Guide::Vertical(v) => Guide::Horizontal(v),
        Guide::Horizontal(v) => Guide::Vertical(v),
        Guide::Gap(a, b) => Guide::Gap(point(a.y, a.x), point(b.y, b.x)),
    }
}

/// Offset that aligns `moving` with neighbours (edges, centres, the standard gap or the gap of others), if
/// any is within `tolerance` world units.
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
    let sideways: Vec<Rect> = others.iter().map(Rect::turned).collect();
    for x in Row::new(&moving, others).starts(moving.w) {
        consider(&mut best_x, x - moving.x, x);
    }
    for y in Row::new(&moving.turned(), &sideways).starts(moving.h) {
        consider(&mut best_y, y - moving.y, y);
    }
    let (dx, dy) = (best_x.map_or(0.0, |b| b.0), best_y.map_or(0.0, |b| b.0));
    let at = moving.translated(dx, dy);
    let across = Row::new(&at, others).equal_gaps(&at);
    let down = Row::new(&at.turned(), &sideways).equal_gaps(&at.turned());
    let guides = best_x
        .map(|(_, l)| Guide::Vertical(l))
        .into_iter()
        .chain(best_y.map(|(_, l)| Guide::Horizontal(l)))
        .chain(across)
        .chain(down.into_iter().map(turned))
        .collect();
    (dx, dy, guides)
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

    fn gaps(guides: &[Guide]) -> Vec<f64> {
        let gap = |g: &Guide| match g {
            Guide::Gap(a, b) => Some((b.x - a.x).hypot(b.y - a.y)),
            _ => None,
        };
        guides.iter().filter_map(gap).collect()
    }

    /// A row of 100 x 100 frames that begin there.
    fn row(starts: &[f64]) -> Vec<Rect> {
        starts.iter().map(|x| Rect::new(*x, 0.0, 100.0, 100.0)).collect()
    }

    #[test]
    fn a_frame_snaps_to_the_middle_between_two() {
        let (dx, _, guides) = snap(Rect::new(204.0, 7.0, 100.0, 90.0), &row(&[0.0, 400.0]), 6.0);
        assert_eq!(dx, -4.0);
        assert_eq!(gaps(&guides), [100.0, 100.0]);
    }

    #[test]
    fn a_frame_snaps_to_the_rhythm_of_its_row() {
        // The gap of 50 goes on, on either side.
        let (dx, _, guides) = snap(Rect::new(303.0, 7.0, 90.0, 90.0), &row(&[0.0, 150.0]), 6.0);
        assert_eq!(dx, -3.0);
        assert_eq!(gaps(&guides), [50.0, 50.0]);
        let (dx, _, guides) = snap(Rect::new(-143.0, 7.0, 90.0, 90.0), &row(&[0.0, 150.0]), 6.0);
        assert_eq!(dx, 3.0);
        assert_eq!(gaps(&guides), [50.0, 50.0]);
    }

    #[test]
    fn equal_gaps_are_shown_down_a_column_too() {
        let column: Vec<_> = row(&[0.0, 150.0, 300.0]).iter().map(Rect::turned).collect();
        let (_, dy, guides) = snap(Rect::new(7.0, 452.0, 90.0, 90.0), &column, 6.0);
        assert_eq!(dy, -2.0);
        assert_eq!(gaps(&guides), [50.0, 50.0, 50.0]);
        let across = |g: &Guide| matches!(g, Guide::Gap(a, b) if a.x == b.x && a.y < b.y);
        assert_eq!(guides.iter().filter(|g| across(g)).count(), 3);
    }

    #[test]
    fn a_gap_without_an_equal_is_not_shown() {
        let (.., guides) = snap(Rect::new(520.0, 7.0, 90.0, 90.0), &row(&[0.0, 150.0]), 6.0);
        assert!(gaps(&guides).is_empty());
        // Beside the row, not in it.
        let (.., guides) = snap(Rect::new(300.0, 130.0, 90.0, 90.0), &row(&[0.0, 150.0]), 6.0);
        assert!(gaps(&guides).is_empty());
    }

    /// Run by hand in a release build: `cargo test --release --lib snap:: -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement"]
    fn cost_of_the_guides_among_200_frames() {
        let others: Vec<_> = (0..200)
            .map(|i| Rect::new(f64::from(i % 20) * 840.0, f64::from(i / 20) * 582.0, 816.0, 558.0))
            .collect();
        let start = std::time::Instant::now();
        let n = 2000;
        for i in 0..n {
            let moving = Rect::new(4200.0 + f64::from(i % 50), 2330.0 + f64::from(i % 30), 816.0, 558.0);
            std::hint::black_box(snap(moving, &others, 14.0));
        }
        println!("{:.1} us for each frame", start.elapsed().as_secs_f64() * 1e6 / f64::from(n));
    }
}
