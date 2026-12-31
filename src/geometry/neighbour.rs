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

/// The frame to go to from `rects[from]`.
///
/// Around the middle of a frame each direction has a quarter of the plane, and the nearest middle in it
/// wins. The quarters leave no gap and distances add up along the axes, so each step towards a frame comes
/// closer to it: every frame can be reached from every other one. When its quarter is empty, a direction
/// takes the nearest frame that lies across, such as a wide one above a row.
///
/// Frames with the same middle follow each other to the right, in the order of `rects`.
pub fn neighbour(rects: &[Rect], from: usize, to: Direction) -> Option<usize> {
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
        let across = match to {
            Left | Right => start.y < r.bottom() && r.y < start.bottom(),
            Up | Down => start.x < r.right() && r.x < start.right(),
        };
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
    let mut left: Vec<usize> = (0..rects.len()).collect();
    left.sort_by(|&a, &b| rects[a].y.total_cmp(&rects[b].y));
    let mut order = Vec::with_capacity(rects.len());
    while let Some(first) = left.first().map(|&i| rects[i]) {
        let beside = |i: &usize| rects[*i].y <= first.y + first.h.min(rects[*i].h) / 2.0;
        let (mut row, rest): (Vec<_>, Vec<_>) = left.into_iter().partition(beside);
        row.sort_by(|&a, &b| rects[a].x.total_cmp(&rects[b].x));
        order.append(&mut row);
        left = rest;
    }
    order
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

    #[test]
    fn every_frame_can_be_reached_in_irregular_layouts() {
        let mut seed = 7;
        for round in 0..4000 {
            // Few places, so that frames often overlap, lie exactly on a diagonal or on one another.
            let n = 2 + random(&mut seed, 8) as usize;
            let rects: Vec<Rect> = (0..n)
                .map(|_| {
                    let mut pick = |below, by: f64| random(&mut seed, below) * by;
                    let (x, y) = (pick(5, 80.0), pick(5, 50.0));
                    Rect::new(x, y, 40.0 + pick(3, 80.0), 25.0 + pick(3, 50.0))
                })
                .collect();
            for from in 0..n {
                assert!(steps(&rects, from).iter().all(Option::is_some), "{round}, from {from}: {rects:?}");
                for d in ALL {
                    let path = std::iter::successors(Some(from), |i| neighbour(&rects, *i, d));
                    assert!(
                        path.take(n + 1).count() <= n,
                        "{round}, {d:?} from {from} goes round: {rects:?}"
                    );
                }
            }
        }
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
