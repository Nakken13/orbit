//! From one frame to the next, by direction or in reading order.

use super::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// Terminals are wider than high: a step down counts as much as a longer one to the side.
const TALL: f64 = 1.6;

/// A frame as seen while going in a direction.
struct Seen {
    /// Where it begins and ends in the direction.
    near: f64,
    far: f64,
    /// Its extent across the direction.
    side: (f64, f64),
}

impl Seen {
    fn new(r: &Rect, to: Direction) -> Self {
        let (across, down) = ((r.x, r.right()), (r.y, r.bottom()));
        let ((near, far), side) = match to {
            Direction::Right => (across, down),
            Direction::Left => ((-across.1, -across.0), down),
            Direction::Down => (down, across),
            Direction::Up => ((-down.1, -down.0), across),
        };
        Self { near, far, side }
    }

    /// Whether the middle of another frame is in front of it.
    fn faces(&self, other: &Self) -> bool {
        (self.side.0..=self.side.1).contains(&((other.side.0 + other.side.1) / 2.0))
    }
}

/// The frame to go to from `rects[from]`.
///
/// Around the middle of a frame each direction has a quarter of the plane, and the nearest middle in it
/// wins. The quarters leave no gap and distances add up along the axes, so each step towards a frame comes
/// closer to it. When its quarter is empty, a direction takes the nearest frame that lies across.
///
/// The middle of a wide frame may be far to the side. When it lies in between and faces both ends of the
/// step, the step stops there. In a few mixed layouts a frame can then be reached in reading order only.
///
/// Frames with the same middle follow each other to the right, in the order of `rects`.
pub fn neighbour(rects: &[Rect], from: usize, to: Direction) -> Option<usize> {
    let end = nearest(rects, from, to)?;
    let seen = |i: usize| Seen::new(&rects[i], to);
    let (a, b) = (seen(from), seen(end));
    let between = |s: &Seen| s.near >= a.far && s.far <= b.near && s.faces(&a) && s.faces(&b);
    let stops = (0..rects.len()).map(|i| (seen(i).near, i)).filter(|(_, i)| between(&seen(*i)));
    Some(stops.min_by(|a, b| a.0.total_cmp(&b.0)).map_or(end, |(_, i)| i))
}

fn nearest(rects: &[Rect], from: usize, to: Direction) -> Option<usize> {
    use Direction::*;
    let start = rects.get(from)?;
    let forward = matches!(to, Right | Down);
    let rank = |(i, r): (usize, &Rect)| {
        let (a, b) = (start.center(), r.center());
        let (dx, dy) = (b.x - a.x, (b.y - a.y) * TALL);
        // Distance in the direction, and to its right hand side.
        let (ahead, aside) = match to {
            Right => (dx, dy),
            Left => (-dx, -dy),
            Down => (dy, -dx),
            Up => (-dy, dx),
        };
        let (s, o) = (Seen::new(start, to).side, Seen::new(r, to).side);
        let across = s.0 < o.1 && o.0 < s.1;
        let same = (dx, dy) == (0.0, 0.0);
        let quarter = if same {
            matches!(to, Left | Right) && i != from && (i > from) == forward
        } else {
            -ahead < aside && aside <= ahead
        };
        let order = if forward { i } else { rects.len() - i };
        (quarter || (ahead > 0.0 && across)).then_some((!quarter, ahead + aside.abs(), order, i))
    };
    let ranked = rects.iter().enumerate().filter_map(rank);
    let nearest = ranked.min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
    nearest.map(|(.., i)| i)
}

/// Rows from top to bottom, each from left to right. A row holds the frames that begin beside the upper
/// half of its highest one. Frames in the same place keep their order.
pub fn reading_order(rects: &[Rect]) -> Vec<usize> {
    rows(rects).concat()
}

pub(super) fn rows(rects: &[Rect]) -> Vec<Vec<usize>> {
    let mut left: Vec<usize> = (0..rects.len()).collect();
    left.sort_by(|&a, &b| rects[a].y.total_cmp(&rects[b].y));
    let mut rows = Vec::new();
    while let Some(first) = left.first().map(|&i| rects[i]) {
        let beside = |i: &usize| rects[*i].y <= first.y + first.h.min(rects[*i].h) / 2.0;
        let (mut row, rest): (Vec<_>, Vec<_>) = left.into_iter().partition(beside);
        row.sort_by(|&a, &b| rects[a].x.total_cmp(&rects[b].x));
        rows.push(row);
        left = rest;
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::Direction::*;
    use super::*;

    const ALL: [Direction; 4] = [Left, Right, Up, Down];

    fn grid(cols: usize, rows: usize) -> Vec<Rect> {
        let at = |i: usize| Rect::new((i % cols) as f64 * 784.0, (i / cols) as f64 * 484.0, 760.0, 460.0);
        (0..cols * rows).map(at).collect()
    }

    /// Fewest steps from `from` to each frame.
    fn steps(rects: &[Rect], from: usize) -> Vec<Option<usize>> {
        let mut found = vec![None; rects.len()];
        found[from] = Some(0);
        let mut next = std::collections::VecDeque::from([from]);
        while let Some(i) = next.pop_front() {
            for to in ALL.into_iter().filter_map(|d| neighbour(rects, i, d)) {
                if found[to].is_none() {
                    found[to] = found[i].map(|n| n + 1);
                    next.push_back(to);
                }
            }
        }
        found
    }

    /// Repeatable, and different each time it is called.
    fn random(seed: &mut u64, below: u64) -> f64 {
        *seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((*seed >> 33) % below) as f64
    }

    #[test]
    fn a_grid_of_sixteen_takes_at_most_six_steps() {
        let rects = grid(4, 4);
        for from in 0..16 {
            assert!(steps(&rects, from).iter().all(|n| n.is_some_and(|n| n <= 6)), "from {from}");
        }
        assert_eq!(ALL.map(|d| neighbour(&rects, 5, d)), [Some(4), Some(6), Some(1), Some(9)]);
        assert_eq!(ALL.map(|d| neighbour(&rects, 0, d)), [None, Some(1), None, Some(4)]);
    }

    /// Few places, so that frames often overlap, lie exactly on a diagonal or on one another.
    fn scattered(seed: &mut u64) -> Vec<Rect> {
        let n = 2 + random(seed, 8) as usize;
        let mut pick = |below, by: f64| random(seed, below) * by;
        let one = |_| {
            let (x, y) = (pick(5, 80.0), pick(5, 50.0));
            Rect::new(x, y, 40.0 + pick(3, 80.0), 25.0 + pick(3, 50.0))
        };
        (0..n).map(one).collect()
    }

    /// Rows of frames of very different sizes.
    fn rows(seed: &mut u64) -> Vec<Rect> {
        let (mut rects, mut y) = (Vec::new(), 0.0);
        for _ in 0..2 + random(seed, 3) as usize {
            let (mut x, h) = (0.0, [200.0, 460.0, 900.0][random(seed, 3) as usize]);
            for _ in 0..1 + random(seed, 4) as usize {
                let w = [240.0, 760.0, 1200.0, 2328.0][random(seed, 4) as usize];
                rects.push(Rect::new(x, y, w, h));
                x += w + 24.0;
            }
            y += h + 24.0;
        }
        rects
    }

    #[test]
    fn no_irregular_layout_is_a_trap() {
        let mut seed = 7;
        let mut cut_off = 0;
        for round in 0..6000 {
            let rects = if round % 2 == 0 { scattered(&mut seed) } else { rows(&mut seed) };
            let n = rects.len();
            for from in 0..n {
                let reached = steps(&rects, from).iter().flatten().count();
                assert!(reached > 2 || reached == n, "{round}, from {from}: {rects:?}");
                cut_off += usize::from(reached < n);
                for d in ALL {
                    let path = std::iter::successors(Some(from), |i| neighbour(&rects, *i, d));
                    assert!(
                        path.take(n + 1).count() <= n,
                        "{round}, {d:?} from {from} goes round: {rects:?}"
                    );
                }
            }
        }
        assert!(cut_off < 100, "{cut_off} starts of about 35000 do not reach every frame");
    }

    #[test]
    fn a_step_never_jumps_over_a_wide_frame() {
        let mut rects = grid(3, 3);
        rects.drain(4..6);
        rects[3].w = 2328.0;
        // Three, one as wide as all of them, and three more.
        assert_eq!([0, 1, 2, 3].map(|i| neighbour(&rects, i, Down)), [Some(3), Some(3), Some(3), Some(5)]);
        assert_eq!([4, 5, 6, 3].map(|i| neighbour(&rects, i, Up)), [Some(3), Some(3), Some(3), Some(1)]);
        assert!((0..7).all(|i| steps(&rects, i).iter().all(Option::is_some)));
    }

    #[test]
    fn a_wide_frame_above_a_row_is_up_from_all_of_it() {
        let mut rects = grid(4, 1);
        rects.push(Rect::new(0.0, -224.0, 3112.0, 200.0));
        assert_eq!([0, 1, 2, 3].map(|i| neighbour(&rects, i, Up)), [Some(4); 4]);
        assert_eq!(neighbour(&rects, 0, Left), None);
    }

    #[test]
    fn a_wider_frame_below_is_not_to_the_right() {
        let rects = [Rect::new(0.0, 0.0, 760.0, 460.0), Rect::new(0.0, 484.0, 900.0, 460.0)];
        assert_eq!(ALL.map(|d| neighbour(&rects, 0, d)), [None, None, None, Some(1)]);
    }

    #[test]
    fn frames_are_read_in_rows() {
        let mut rects = grid(3, 2);
        rects.swap(0, 5);
        assert_eq!(reading_order(&rects), [5, 1, 2, 3, 4, 0]);
        // Rows need not be exact, and a high frame does not take the rows beside it into its own.
        let rects = [
            Rect::new(784.0, 484.0, 760.0, 460.0),
            Rect::new(784.0, 60.0, 240.0, 160.0),
            Rect::new(0.0, 0.0, 760.0, 944.0),
            Rect::new(1040.0, -10.0, 760.0, 460.0),
        ];
        assert_eq!(reading_order(&rects), [2, 1, 3, 0]);
        assert!(reading_order(&[]).is_empty());
    }
}
