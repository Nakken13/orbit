//! Placing frames without overlap.

use super::neighbour::rows;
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

/// Frames that stay together.
pub struct Block {
    pub rects: Vec<Rect>,
    /// What is drawn around an area of frames, as a group does.
    pub frame: fn(Rect) -> Rect,
    pub shape: Shape,
}

/// What may change inside a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Nothing.
    Fixed,
    /// The number of columns, when everything can then be shown clearly larger.
    Kept,
    /// The number of columns.
    Free,
}

/// How much larger everything must become before a block of `Shape::Kept` changes.
const WORTH: f64 = 1.1;

/// Rows of `cols` frames, each as high as its highest one.
fn in_columns(rects: &[Rect], cols: usize) -> Vec<Rect> {
    let mut out = Vec::with_capacity(rects.len());
    let mut y = 0.0;
    for row in rects.chunks(cols) {
        let mut x = 0.0;
        for r in row {
            out.push(Rect::new(x, y, r.w, r.h));
            x += r.w + GAP;
        }
        y += row.iter().map(|r| r.h).fold(0.0, f64::max) + GAP;
    }
    out
}

/// One way to draw a block, with its frame.
struct Drawn {
    rects: Vec<Rect>,
    frame: Rect,
}

/// Blocks side by side in rows, in their order and from the same top left corner, so that all of them are
/// shown as large as possible in a view with this aspect ratio.
pub fn arrange_blocks(blocks: &[Block], gap: f64, aspect: f64) -> Vec<Vec<Rect>> {
    let draw = |b: &Block, rects: Vec<Rect>| {
        let frame = (b.frame)(bounds(rects.iter().copied()).unwrap_or_default());
        Drawn { rects, frame }
    };
    let ways = |b: &Block, shape: Shape| {
        let now = (shape != Shape::Free).then(|| b.rects.clone());
        let columns = if shape == Shape::Fixed { 0 } else { b.rects.len() };
        now.into_iter().chain((1..=columns).map(|c| in_columns(&b.rects, c))).map(|r| draw(b, r)).collect()
    };
    let kept = |s: Shape| if s == Shape::Kept { Shape::Fixed } else { s };
    let mut all: Vec<Vec<Drawn>> = blocks.iter().map(|b| ways(b, kept(b.shape))).collect();
    let Some(mut best) = pack(&all, gap, aspect) else { return Vec::new() };
    if blocks.iter().any(|b| b.shape == Shape::Kept) {
        let after = blocks.iter().map(|b| ways(b, b.shape)).collect::<Vec<_>>();
        if let Some(new) = pack(&after, gap, aspect).filter(|new| new.size * WORTH < best.size) {
            (all, best) = (after, new);
        }
    }
    let start = bounds(blocks.iter().map(|b| (b.frame)(bounds(b.rects.iter().copied()).unwrap_or_default())))
        .unwrap_or_default();
    let place = |(ways, (way, at)): (&Vec<Drawn>, (usize, Point))| {
        let d = &ways[way];
        let (dx, dy) = (start.x + at.x - d.frame.x, start.y + at.y - d.frame.y);
        d.rects.iter().map(|r| r.translated(dx, dy)).collect()
    };
    all.iter().zip(best.places).map(place).collect()
}

struct Packed {
    /// Height of the view that shows all of it.
    size: f64,
    /// The way to draw each block, and its corner.
    places: Vec<(usize, Point)>,
}

fn pack(blocks: &[Vec<Drawn>], gap: f64, aspect: f64) -> Option<Packed> {
    let mut heights: Vec<f64> = blocks.iter().flatten().map(|d| d.frame.h).collect();
    heights.sort_by(f64::total_cmp);
    heights.dedup();
    let mut best: Option<Packed> = None;
    for limit in heights {
        // The narrowest way that is no higher than its row may be, or the lowest one.
        let rank = |d: &Drawn| (d.frame.h > limit, if d.frame.h > limit { d.frame.h } else { d.frame.w });
        let narrowest = |ways: &Vec<Drawn>| {
            let ranked = ways.iter().map(rank).enumerate();
            ranked.min_by(|(_, a), (_, b)| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))).map_or(0, |(i, _)| i)
        };
        let ways: Vec<usize> = blocks.iter().map(narrowest).collect();
        let sizes: Vec<Rect> = blocks.iter().zip(&ways).map(|(b, w)| b[*w].frame).collect();
        let mut low = sizes.iter().map(|r| r.w).fold(0.0, f64::max);
        let mut high = sizes.iter().map(|r| r.w + gap).sum::<f64>();
        // Wider rows make it lower: the best width is where both sides of the view are filled.
        for _ in 0..20 {
            let width = f64::midpoint(low, high);
            let (places, w, h) = in_rows(&sizes, width, gap);
            let size = h.max(w / aspect);
            if best.as_ref().is_none_or(|b| size < b.size) {
                best = Some(Packed { size, places: ways.iter().copied().zip(places).collect() });
            }
            if h > width / aspect { low = width } else { high = width }
        }
    }
    best
}

/// Corners of `sizes` in rows of this width, then the width and height of all.
fn in_rows(sizes: &[Rect], width: f64, gap: f64) -> (Vec<Point>, f64, f64) {
    let mut places = Vec::with_capacity(sizes.len());
    let (mut x, mut y, mut high, mut wide) = (0.0, 0.0, 0.0_f64, 0.0_f64);
    for r in sizes {
        if x > 0.0 && x + r.w > width {
            (x, y, high) = (0.0, y + high + gap, 0.0);
        }
        places.push(Point { x, y });
        (wide, high) = (wide.max(x + r.w), high.max(r.h));
        x += r.w + gap;
    }
    (places, wide, y + high)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

/// The same gap between the frames of each row, or of each column. The first and the last frame stay, unless
/// there is no room between them. A row that would then cover something else is left as it is.
pub fn space_evenly(rects: &[Rect], axis: Axis) -> Vec<Rect> {
    if axis == Axis::Vertical {
        let turned: Vec<_> = rects.iter().map(Rect::turned).collect();
        return space_evenly(&turned, Axis::Horizontal).iter().map(Rect::turned).collect();
    }
    let mut out = rects.to_vec();
    for mut line in lines(rects) {
        line.sort_by(|&a, &b| rects[a].x.total_cmp(&rects[b].x));
        let Some(area) = bounds(line.iter().map(|&i| rects[i])).filter(|_| line.len() > 1) else { continue };
        let room = area.w - line.iter().map(|&i| rects[i].w).sum::<f64>();
        let gap = if room < 0.0 { GAP } else { room / (line.len() - 1) as f64 };
        let before = out.clone();
        let mut x = area.x;
        for &i in &line {
            out[i].x = x;
            x += out[i].w + gap;
        }
        let covers = |i: usize, j: usize| out[i].intersects(&out[j]) && !before[i].intersects(&before[j]);
        if line.iter().any(|&i| (0..out.len()).any(|j| i != j && covers(i, j))) {
            out = before;
        }
    }
    out
}

/// Rows in which each frame is beside every other one: the middle of one of the two faces the other.
fn lines(rects: &[Rect]) -> Vec<Vec<usize>> {
    let faces = |a: &Rect, b: &Rect| (b.y..=b.bottom()).contains(&a.center().y);
    let mut order: Vec<usize> = (0..rects.len()).collect();
    order.sort_by(|&a, &b| rects[a].y.total_cmp(&rects[b].y));
    let mut lines: Vec<Vec<usize>> = Vec::new();
    for i in order {
        let beside = |j: &usize| faces(&rects[i], &rects[*j]) || faces(&rects[*j], &rects[i]);
        match lines.iter_mut().find(|line| line.iter().all(beside)) {
            Some(line) => line.push(i),
            None => lines.push(vec![i]),
        }
    }
    lines
}

/// All frames in one size. They stay where they are, or are moved apart when they would overlap.
pub fn same_size(rects: &[Rect], (w, h): (f64, f64)) -> Vec<Rect> {
    let mut out: Vec<Rect> = rects.iter().map(|r| Rect { w, h, ..*r }).collect();
    if !out.iter().enumerate().any(|(i, a)| out[i + 1..].iter().any(|b| a.intersects(b))) {
        return out;
    }
    let mut top = f64::NEG_INFINITY;
    for row in rows(rects) {
        let mut left = f64::NEG_INFINITY;
        for &i in &row {
            (out[i].x, out[i].y) = (out[i].x.max(left), out[i].y.max(top));
            left = out[i].right() + GAP;
        }
        top = row.iter().map(|&i| out[i].bottom()).fold(top, f64::max) + GAP;
    }
    out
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

    /// Terminals of 100 x 30 cells.
    const CARD: (f64, f64) = (816.0, 558.0);

    /// `n` cards in `cols` columns.
    fn cards(n: usize, cols: usize) -> Vec<Rect> {
        let at = |i: usize| ((i % cols) as f64 * (CARD.0 + GAP), (i / cols) as f64 * (CARD.1 + GAP));
        (0..n).map(|i| Rect::new(at(i).0, at(i).1, CARD.0, CARD.1)).collect()
    }

    /// With a title, like a group.
    fn framed(r: Rect) -> Rect {
        Rect::new(r.x - 20.0, r.y - 56.0, r.w + 40.0, r.h + 76.0)
    }

    fn free_of_overlap(rects: &[Rect]) -> bool {
        rects.iter().enumerate().all(|(i, a)| rects[i + 1..].iter().all(|b| !a.intersects(b)))
    }

    fn sizes(rects: &[Rect]) -> Vec<(f64, f64)> {
        rects.iter().map(|r| (r.w, r.h)).collect()
    }

    /// Of what is shown, once all of it is in a window of 1896 x 968 points.
    fn zoom(blocks: &[Vec<Rect>]) -> f64 {
        let all = bounds(blocks.iter().map(|b| framed(bounds(b.iter().copied()).unwrap()))).unwrap();
        (1896.0 / (all.w + 48.0)).min(968.0 / (all.h + 48.0))
    }

    #[test]
    fn groups_take_the_shape_of_the_window() {
        let block = |n| Block { rects: cards(n, 2), frame: framed, shape: Shape::Kept };
        let blocks = [block(3), block(3), block(4)];
        let out = arrange_blocks(&blocks, GAP, 1896.0 / 968.0);
        assert!(zoom(&out) >= 0.45, "{}", zoom(&out));
        for (block, out) in blocks.iter().zip(&out) {
            assert_eq!(sizes(out), sizes(&block.rects));
            assert!(free_of_overlap(out));
        }
        let frames: Vec<_> = out.iter().map(|b| framed(bounds(b.iter().copied()).unwrap())).collect();
        assert!(free_of_overlap(&frames));
    }

    #[test]
    fn a_group_that_fits_well_keeps_its_shape() {
        let block = |n, cols| Block { rects: cards(n, cols), frame: framed, shape: Shape::Kept };
        let blocks = [block(4, 2), block(4, 2)];
        for (block, out) in blocks.iter().zip(arrange_blocks(&blocks, GAP, 2.8)) {
            let (dx, dy) = (out[0].x - block.rects[0].x, out[0].y - block.rects[0].y);
            assert_eq!(out, block.rects.iter().map(|r| r.translated(dx, dy)).collect::<Vec<_>>());
        }
    }

    #[test]
    fn a_fixed_block_never_changes_its_shape() {
        let blocks = [Block { rects: cards(6, 1), frame: framed, shape: Shape::Fixed }];
        assert_eq!(arrange_blocks(&blocks, GAP, 3.0), [cards(6, 1)]);
    }

    #[test]
    fn blocks_of_many_sizes_never_overlap() {
        let mixed = |n: usize, by: f64| -> Vec<Rect> {
            let size = |i: usize| (200.0 + (i * 7 % 5) as f64 * by, 150.0 + (i * 3 % 4) as f64 * by);
            (0..n).map(|i| Rect::new(9.0, 9.0, size(i).0, size(i).1)).collect()
        };
        let same: fn(Rect) -> Rect = |r| r;
        for n in 1..12 {
            let blocks: Vec<_> = (0..n)
                .map(|i| Block { rects: mixed(1 + i * 5 % 7, 90.0), frame: same, shape: Shape::Free })
                .collect();
            for aspect in [0.3, 1.0, 1.8, 6.0] {
                let out = arrange_blocks(&blocks, 3.0 * GAP, aspect).concat();
                assert!(free_of_overlap(&out), "{n} {aspect}");
                assert_eq!(
                    sizes(&out),
                    sizes(&blocks.iter().flat_map(|b| b.rects.clone()).collect::<Vec<_>>())
                );
            }
        }
        assert!(arrange_blocks(&[], GAP, 1.0).is_empty());
    }

    #[test]
    fn a_row_gets_equal_gaps_between_its_ends() {
        let row = [
            Rect::new(0.0, 0.0, 100.0, 80.0),
            Rect::new(500.0, 20.0, 100.0, 80.0),
            Rect::new(110.0, 10.0, 60.0, 80.0),
        ];
        let out = space_evenly(&row, Axis::Horizontal);
        assert_eq!((out[0], out[1]), (row[0], row[1]));
        assert_eq!(out[2], Rect::new(270.0, 10.0, 60.0, 80.0));
        let turned = row.map(|r| r.turned());
        let down: Vec<_> = out.iter().map(Rect::turned).collect();
        assert_eq!(space_evenly(&turned, Axis::Vertical), down);
    }

    #[test]
    fn each_row_is_spaced_by_itself() {
        let mut rects = cards(6, 3);
        rects[1].x += 300.0;
        rects[2].x += 900.0;
        rects[4].x -= 10.0;
        let out = space_evenly(&rects, Axis::Horizontal);
        let gaps = |i: usize| (out[i + 1].x - out[i].right(), out[i + 2].x - out[i + 1].right());
        assert_eq!(gaps(0), (474.0, 474.0));
        assert_eq!(gaps(3), (GAP, GAP));
        assert!(out.iter().zip(&rects).all(|(a, b)| a.y == b.y));
    }

    #[test]
    fn what_is_beside_a_tall_frame_does_not_become_one_row() {
        let (w, h) = CARD;
        let tall = Rect::new(0.0, 0.0, w, 2.0 * h + GAP);
        let beside = [tall, Rect::new(w + GAP, 0.0, w, h), Rect::new(w + GAP, h + GAP, w, h)];
        assert_eq!(space_evenly(&beside, Axis::Horizontal), beside);
        let turned = beside.map(|r| r.turned());
        assert_eq!(space_evenly(&turned, Axis::Vertical), turned);
    }

    #[test]
    fn a_frame_that_reaches_into_the_next_row_does_not_join_both() {
        let mut rects = cards(6, 3);
        rects[2].x += 600.0;
        rects[2].h += GAP + 10.0;
        let out = space_evenly(&rects, Axis::Horizontal);
        assert_eq!(out[1].x - out[0].right(), out[2].x - out[1].right());
        assert_eq!(out[3..], rects[3..]);
    }

    #[test]
    fn a_row_may_be_aligned_in_the_middle() {
        let row = [
            Rect::new(0.0, 0.0, 100.0, 400.0),
            Rect::new(130.0, 150.0, 100.0, 100.0),
            Rect::new(500.0, 0.0, 100.0, 400.0),
        ];
        assert_eq!(space_evenly(&row, Axis::Horizontal)[1].x, 250.0);
    }

    #[test]
    fn equal_gaps_never_cover_anything() {
        for (n, cols) in [(7, 2), (9, 3), (10, 4), (12, 5)] {
            let mut rects = cards(n, 1);
            for (i, r) in rects.iter_mut().enumerate() {
                (r.w, r.h) = ([816.0, 300.0, 1500.0][i % 3], [558.0, 1140.0, 200.0][(i / 2) % 3]);
            }
            let rects = in_columns(&rects, cols);
            for axis in [Axis::Horizontal, Axis::Vertical] {
                assert!(free_of_overlap(&space_evenly(&rects, axis)), "{n} in {cols}, {axis:?}");
            }
        }
    }

    #[test]
    fn frames_without_room_between_the_ends_are_moved_apart() {
        let pile: Vec<_> = (0..4).map(|i| Rect::new(f64::from(i) * 30.0, 0.0, 200.0, 100.0)).collect();
        let out = space_evenly(&pile, Axis::Horizontal);
        assert!(free_of_overlap(&out));
        assert_eq!(out[0], pile[0]);
        assert_eq!(out[3].x, 3.0 * (200.0 + GAP));
    }

    #[test]
    fn frames_of_one_size_stay_where_they_have_room() {
        let far = [Rect::new(0.0, 0.0, 100.0, 50.0), Rect::new(900.0, 0.0, 300.0, 200.0)];
        let out = same_size(&far, (300.0, 200.0));
        assert_eq!(out, [Rect::new(0.0, 0.0, 300.0, 200.0), far[1]]);
    }

    #[test]
    fn frames_of_one_size_are_moved_apart_when_they_would_overlap() {
        let small: Vec<_> = (0..9)
            .map(|i| Rect::new(f64::from(i % 3) * 124.0, f64::from(i / 3) * 74.0, 100.0, 50.0))
            .collect();
        let out = same_size(&small, (300.0, 200.0));
        assert!(free_of_overlap(&out));
        assert_eq!(out[0], Rect::new(0.0, 0.0, 300.0, 200.0));
        assert_eq!(out[8], Rect::new(648.0, 448.0, 300.0, 200.0));
    }

    /// Run by hand in a release build, like the one of the guides.
    #[test]
    #[ignore = "a measurement"]
    fn cost_of_200_frames_in_blocks() {
        for n in [1, 10, 40] {
            let block = |_| Block { rects: cards(200 / n, 3), frame: framed, shape: Shape::Kept };
            let blocks: Vec<_> = (0..n).map(block).collect();
            let start = std::time::Instant::now();
            for _ in 0..20 {
                std::hint::black_box(arrange_blocks(&blocks, GAP, 1.8));
            }
            println!("{n} blocks: {:.0} us", start.elapsed().as_secs_f64() * 1e6 / 20.0);
        }
    }
}
