//! Level of detail of a frame, from its size on screen.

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
