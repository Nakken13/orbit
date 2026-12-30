//! Level of detail of a frame, from its size on screen.

use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

/// How much of a terminal is worth drawing at its current on-screen size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Detail {
    Overview,
    Preview,
    Interactive,
}

/// What the user can read, chosen in the settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Readable {
    /// Height of a text cell in physical pixels.
    pub cell: f32,
}
impl Default for Readable {
    fn default() -> Self {
        Self { cell: 11.0 }
    }
}
impl Readable {
    pub const RANGE: RangeInclusive<f32> = 8.0..=24.0;

    /// The file may contain any number.
    pub fn pixels(&self) -> f64 {
        self.cell.clamp(*Self::RANGE.start(), *Self::RANGE.end()).into()
    }
}
/// A card on screen. Lengths are in points.
#[derive(Clone, Copy, Debug)]
pub struct Card {
    pub w: f64,
    pub h: f64,
    /// Height of a text cell.
    pub cell: f64,
    /// Physical pixels in a point.
    pub scale: f64,
    /// The user types in it or has just brought it into view: small text will do.
    pub in_use: bool,
}
/// Share of a limit at which a level is left again, so that a small movement around the limit does
/// not make a card flicker.
const LEAVE: f64 = 10.0 / 11.0;
/// Height of a cell, in physical pixels, from which a terminal in use is interactive.
const SMALLEST: f64 = 8.0;
/// A preview has text of a fixed size. With smaller cells than this the card is so small, for what
/// its terminal contains, that an overview says more.
const PREVIEW_CELL: f64 = 6.0;
const PREVIEW: (f64, f64) = (170.0, 80.0);

/// Picks the level of a card. `readable` is in physical pixels, which is what makes text sharp
/// enough to read. Previews and overviews have text of a fixed size in points.
pub fn detail(card: Card, readable: f64, previous: Option<Detail>) -> Detail {
    use Detail::*;
    let Card { w, h, cell, scale, in_use } = card;
    let readable = if in_use { readable.min(SMALLEST) } else { readable };
    let margin = |level| if previous >= Some(level) { LEAVE } else { 1.0 };
    let kept = margin(Preview);
    if cell * scale >= readable * margin(Interactive) {
        Interactive
    } else if cell >= PREVIEW_CELL * kept && w >= PREVIEW.0 * kept && h >= PREVIEW.1 * kept {
        Preview
    } else {
        Overview
    }
}

#[cfg(test)]
mod tests {
    use super::Detail::*;
    use super::*;

    /// A terminal of 100x30 cells of 8x17 points.
    fn at(zoom: f64, scale: f64, previous: Option<Detail>) -> Detail {
        let card = Card { w: 816.0 * zoom, h: 558.0 * zoom, cell: 17.0 * zoom, scale, in_use: false };
        detail(card, 11.0, previous)
    }

    fn card(cell: f64, w: f64, h: f64) -> Card {
        Card { w, h, cell, scale: 1.0, in_use: false }
    }

    #[test]
    fn the_level_follows_zoom_size_and_scale() {
        // Zoom, display scale, level.
        for (zoom, scale, level) in [
            (0.17, 1.0, Overview),
            (0.34, 1.0, Overview),
            (0.36, 1.0, Preview),
            (0.64, 1.0, Preview),
            (0.65, 1.0, Interactive),
            (3.0, 1.0, Interactive),
            (0.34, 1.5, Overview),
            (0.36, 1.5, Preview),
            (0.43, 1.5, Preview),
            (0.44, 1.5, Interactive),
            // Real text can be read before a preview would have room.
            (0.32, 2.0, Overview),
            (0.33, 2.0, Interactive),
        ] {
            assert_eq!(at(zoom, scale, None), level, "zoom {zoom}, scale {scale}");
        }
        // Height of a cell, size of the card, level.
        for (cell, w, h, level) in [
            (10.9, 900.0, 500.0, Preview),
            (11.0, 900.0, 500.0, Interactive),
            (11.0, 100.0, 60.0, Interactive),
            (10.0, 169.0, 500.0, Overview),
            (10.0, 900.0, 79.0, Overview),
            (10.0, 170.0, 80.0, Preview),
            (5.9, 900.0, 500.0, Overview),
        ] {
            assert_eq!(detail(card(cell, w, h), 11.0, None), level, "cell {cell}, card {w}x{h}");
        }
    }

    #[test]
    fn zooming_slowly_around_a_limit_changes_the_level_once() {
        let steps =
            |from: i32, to: i32| (0..=(to - from).abs()).map(move |i| from + i * (to - from).signum());
        // In thousandths: out and in across every limit, with a hand that trembles by 2%.
        let all = vec![Overview, Preview, Interactive];
        for (scale, up) in
            [(1.0, all.clone()), (1.25, all.clone()), (1.5, all), (2.0, vec![Overview, Interactive])]
        {
            let down = up.iter().rev().copied().collect();
            for (from, to, levels) in [(900, 100, down), (100, 900, up)] {
                let mut seen = vec![at(f64::from(from) / 1000.0, scale, None)];
                for zoom in steps(from, to) {
                    for tremble in [0.98, 1.02, 1.0] {
                        let last = seen.last().copied();
                        seen.push(at(f64::from(zoom) / 1000.0 * tremble, scale, last));
                    }
                }
                seen.dedup();
                assert_eq!(seen, levels, "from {from} to {to}, scale {scale}");
            }
        }
        // The size of the card has a margin too.
        let sized = |w: f64, previous| detail(card(9.0, w, 200.0), 11.0, Some(previous));
        assert_eq!((sized(165.0, Preview), sized(165.0, Overview)), (Preview, Overview));
        assert_eq!((sized(150.0, Preview), sized(171.0, Overview)), (Overview, Preview));
    }

    #[test]
    fn a_terminal_in_use_is_interactive_with_smaller_text() {
        for readable in [8.0, 11.0, 24.0] {
            let level = |cell: f64, previous| {
                detail(Card { in_use: true, ..card(cell, 400.0, 300.0) }, readable, Some(previous))
            };
            assert_eq!(level(8.0, Preview), Interactive);
            assert_eq!(level(7.9, Preview), Preview);
            assert_eq!(level(7.3, Interactive), Interactive);
            assert_eq!(level(7.2, Interactive), Preview);
        }
        assert_eq!(detail(card(8.0, 400.0, 300.0), 11.0, Some(Interactive)), Preview, "not in use");
    }
}
