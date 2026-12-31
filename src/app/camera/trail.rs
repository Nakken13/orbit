//! Views to go back and forward to, for one workspace.

use std::time::{Duration, Instant};

use crate::geometry::{Camera, Point, point};

const LIMIT: usize = 50;
/// Moves by hand that follow each other within this time are one.
const PAUSE: Duration = Duration::from_millis(500);
/// A shorter move is not a step: a quarter of the window, or a zoom by about 1.3.
const SMALL: f64 = 0.25;

#[derive(Clone, Copy, PartialEq)]
pub enum Way {
    Back,
    Forward,
}

pub struct Trail {
    steps: Steps,
    /// The steps before the last flight, to take back when the user stops it.
    before: Option<Steps>,
    /// Last move by hand, while it may still go on.
    by_hand: Option<Instant>,
}

#[derive(Clone)]
struct Steps {
    back: Vec<Camera>,
    forward: Vec<Camera>,
    /// Last view that counts as visited. Small moves leave it behind, so that they add up.
    rest: Camera,
}

/// How far apart two views are: windows between their centres, and the logarithm of the zoom.
pub fn distance(a: Camera, b: Camera, view: Point) -> f64 {
    let middle = |c: Camera| c.to_world(point(view.x / 2.0, view.y / 2.0));
    let (from, to) = (middle(a), middle(b));
    // Seen from the wider of the two views, so that the way back is as long.
    let zoom = a.zoom.min(b.zoom);
    let x = (to.x - from.x) * zoom / view.x.max(1.0);
    let y = (to.y - from.y) * zoom / view.y.max(1.0);
    x.hypot(y).hypot((b.zoom / a.zoom).ln())
}

/// Whether going from one view to the other is a step.
pub fn far(a: Camera, b: Camera, view: Point) -> bool {
    distance(a, b, view) >= SMALL
}

fn push(views: &mut Vec<Camera>, view: Camera) {
    if views.len() == LIMIT {
        views.remove(0);
    }
    views.push(view);
}

/// Takes the newest view that differs from the current one, with those after it.
fn pop(views: &mut Vec<Camera>, at: Camera, view: Point) -> Option<Camera> {
    let i = views.iter().rposition(|v| far(*v, at, view))?;
    views.drain(i..).next()
}

impl Trail {
    pub fn new(at: Camera) -> Self {
        let steps = Steps { back: Vec::new(), forward: Vec::new(), rest: at };
        Self { steps, before: None, by_hand: None }
    }

    /// Records the moves by hand made so far. Called late, at the next move, so that no timer is needed.
    fn settle(&mut self, at: Camera, view: Point) {
        self.by_hand = None;
        let s = &mut self.steps;
        if far(s.rest, at, view) {
            push(&mut s.back, s.rest);
            s.forward.clear();
            s.rest = at;
        }
    }

    /// The user is about to move the camera from `at`. A gesture that is `held` never ends in a pause.
    pub fn moved(&mut self, now: Instant, at: Camera, view: Point, held: bool) {
        let goes_on = held || self.by_hand.is_some_and(|t| now.saturating_duration_since(t) < PAUSE);
        if !goes_on {
            self.settle(at, view);
        }
        self.before = None;
        self.by_hand = Some(now);
    }

    /// The user stopped the last flight at this view. One that was about to end has arrived.
    pub fn interrupted(&mut self, now: Instant, at: Camera, view: Point) {
        let before = self.before.take();
        if let Some(steps) = before
            && far(self.steps.rest, at, view)
        {
            self.steps = steps;
        }
        self.by_hand = Some(now);
    }

    /// The camera is about to fly.
    pub fn flown(&mut self, from: Camera, to: Camera, view: Point) {
        self.settle(from, view);
        self.before = Some(self.steps.clone());
        if far(from, to, view) {
            let s = &mut self.steps;
            push(&mut s.back, from);
            s.forward.clear();
            s.rest = to;
        }
    }

    /// Takes the next view that way. The current one is kept the other way.
    pub fn travel(&mut self, way: Way, at: Camera, view: Point) -> Option<Camera> {
        self.settle(at, view);
        let before = self.steps.clone();
        let Steps { back, forward, rest } = &mut self.steps;
        let (ahead, behind) = match way {
            Way::Back => (back, forward),
            Way::Forward => (forward, back),
        };
        let to = pop(ahead, at, view)?;
        push(behind, at);
        *rest = to;
        self.before = Some(before);
        Some(to)
    }

    pub fn can_travel(&self, way: Way, at: Camera, view: Point) -> bool {
        let moved = far(self.steps.rest, at, view);
        let any = |views: &[Camera]| views.iter().any(|v| far(*v, at, view));
        match way {
            Way::Back => moved || any(&self.steps.back),
            Way::Forward => !moved && any(&self.steps.forward),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Way::{Back, Forward};
    use super::*;

    const VIEW: Point = point(1000.0, 500.0);

    /// A view this many windows to the right.
    fn at(windows: f64) -> Camera {
        Camera { origin: point(windows * VIEW.x, 0.0), zoom: 1.0 }
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// Goes back as far as possible.
    fn all_back(t: &mut Trail, mut from: Camera) -> Vec<Camera> {
        let mut seen = Vec::new();
        loop {
            let can = t.can_travel(Back, from, VIEW);
            let to = t.travel(Back, from, VIEW);
            assert_eq!(can, to.is_some(), "the button tells what happens");
            let Some(to) = to else { return seen };
            seen.push(to);
            from = to;
        }
    }

    #[test]
    fn distance_counts_windows_and_zoom_alike_in_both_directions() {
        let zoomed = |zoom| Camera { origin: point(0.0, 0.0), zoom };
        assert_eq!(distance(at(0.0), at(3.0), VIEW), 3.0);
        assert_eq!(distance(at(0.0), Camera { origin: point(0.0, 500.0), zoom: 1.0 }, VIEW), 1.0);
        let mut twice = at(2.0);
        twice.zoom_at(point(500.0, 250.0), 2.0);
        assert!((distance(at(2.0), twice, VIEW) - 2f64.ln()).abs() < 1e-9, "only the zoom changed");
        let (out, back) = (distance(at(3.0), zoomed(0.1), VIEW), distance(zoomed(0.1), at(3.0), VIEW));
        assert!((out - back).abs() < 1e-9);
        assert!(distance(at(0.0), at(1.0), point(0.0, 0.0)).is_finite());
    }

    #[test]
    fn moves_by_hand_in_a_row_are_one_step() {
        let (mut t, start) = (Trail::new(at(0.0)), Instant::now());
        for i in 0..20 {
            t.moved(start + ms(400 * i), at(i as f64), VIEW, false);
        }
        assert_eq!(all_back(&mut t, at(20.0)), [at(0.0)]);
    }

    #[test]
    fn a_pause_between_moves_by_hand_makes_two_steps() {
        let (mut t, start) = (Trail::new(at(0.0)), Instant::now());
        t.moved(start, at(0.0), VIEW, false);
        t.moved(start + ms(600), at(1.0), VIEW, false);
        assert_eq!(all_back(&mut t, at(2.0)), [at(1.0), at(0.0)]);
    }

    #[test]
    fn a_pause_while_the_button_is_held_does_not_end_the_move() {
        let (mut t, start) = (Trail::new(at(0.0)), Instant::now());
        t.moved(start, at(0.0), VIEW, false);
        t.moved(start + ms(3000), at(1.0), VIEW, true);
        t.moved(start + ms(3100), at(2.0), VIEW, false);
        assert_eq!(all_back(&mut t, at(3.0)), [at(0.0)]);
    }

    #[test]
    fn small_moves_are_ignored_until_they_add_up() {
        let (mut t, start) = (Trail::new(at(0.0)), Instant::now());
        t.moved(start, at(0.0), VIEW, false);
        assert!(!t.can_travel(Back, at(0.1), VIEW) && t.travel(Back, at(0.1), VIEW).is_none());
        t.moved(start + ms(1000), at(0.1), VIEW, false);
        t.moved(start + ms(2000), at(0.2), VIEW, false);
        assert_eq!(all_back(&mut t, at(0.3)), [at(0.0)]);
    }

    #[test]
    fn back_then_forward_returns_to_the_exact_view() {
        let mut t = Trail::new(at(0.0));
        t.flown(at(0.0), at(1.0), VIEW);
        t.flown(at(1.0), at(2.0), VIEW);
        assert!(!t.can_travel(Forward, at(2.0), VIEW));
        assert_eq!(t.travel(Back, at(2.1), VIEW), Some(at(1.0)), "after a small move");
        assert_eq!(t.travel(Back, at(1.0), VIEW), Some(at(0.0)));
        assert!(t.can_travel(Forward, at(0.0), VIEW));
        assert_eq!(t.travel(Forward, at(0.0), VIEW), Some(at(1.0)));
        assert_eq!(t.travel(Forward, at(1.0), VIEW), Some(at(2.1)));
        assert_eq!(t.travel(Forward, at(2.1), VIEW), None);
        assert_eq!(all_back(&mut t, at(2.1)), [at(1.0), at(0.0)]);
    }

    #[test]
    fn a_new_move_drops_the_views_ahead_and_a_small_one_does_not() {
        let mut t = Trail::new(at(0.0));
        t.flown(at(0.0), at(1.0), VIEW);
        t.travel(Back, at(1.0), VIEW);
        t.flown(at(0.0), at(0.1), VIEW);
        assert!(t.can_travel(Forward, at(0.1), VIEW));
        t.moved(Instant::now(), at(0.1), VIEW, false);
        assert!(!t.can_travel(Forward, at(5.0), VIEW), "at once, before the move is recorded");
        assert_eq!(t.travel(Forward, at(5.0), VIEW), None);
        assert_eq!(all_back(&mut t, at(5.0)), [at(0.0)]);

        let mut t = Trail::new(at(0.0));
        t.flown(at(0.0), at(1.0), VIEW);
        t.travel(Back, at(1.0), VIEW);
        t.flown(at(0.0), at(-1.0), VIEW);
        assert!(!t.can_travel(Forward, at(-1.0), VIEW));
    }

    #[test]
    fn a_view_like_the_current_one_is_skipped() {
        let (mut t, now) = (Trail::new(at(0.0)), Instant::now());
        t.flown(at(0.0), at(0.3), VIEW);
        t.moved(now, at(0.3), VIEW, false);
        assert!(!t.can_travel(Back, at(0.15), VIEW), "near both");
        assert_eq!(t.travel(Back, at(0.15), VIEW), None);
        assert_eq!(all_back(&mut t, at(2.0)), [at(0.3), at(0.0)], "and kept for later");
    }

    #[test]
    fn a_flight_leaves_the_view_that_the_user_had_set() {
        let (mut t, now) = (Trail::new(at(0.0)), Instant::now());
        t.moved(now, at(0.0), VIEW, false);
        t.flown(at(2.0), at(5.0), VIEW);
        assert_eq!(all_back(&mut t, at(5.0)), [at(2.0), at(0.0)]);
    }

    #[test]
    fn a_flight_cut_short_counts_as_a_move_by_hand() {
        let now = Instant::now();
        let flown = || {
            let mut t = Trail::new(at(0.0));
            t.flown(at(0.0), at(5.0), VIEW);
            t
        };
        let mut t = flown();
        t.interrupted(now, at(2.0), VIEW);
        t.moved(now + ms(10), at(2.0), VIEW, false);
        assert_eq!(all_back(&mut t, at(3.0)), [at(0.0)], "neither where it went nor where it was stopped");

        let mut t = flown();
        t.travel(Back, at(5.0), VIEW);
        t.interrupted(now, at(4.9), VIEW);
        assert_eq!(all_back(&mut t, at(4.9)), [at(0.0)], "the view is still there to go back to");

        let mut t = flown();
        t.moved(now, at(5.0), VIEW, false);
        t.interrupted(now + ms(10), at(5.5), VIEW);
        assert_eq!(all_back(&mut t, at(9.0)), [at(5.0), at(0.0)], "a zoom by hand, stopped after a flight");
    }

    #[test]
    fn a_flight_stopped_beside_its_goal_has_arrived() {
        let mut t = Trail::new(at(0.0));
        t.flown(at(0.0), at(1.0), VIEW);
        t.flown(at(1.0), at(2.0), VIEW);
        t.travel(Back, at(2.0), VIEW);
        t.interrupted(Instant::now(), at(1.1), VIEW);
        assert!(t.can_travel(Forward, at(1.1), VIEW));
        assert_eq!(
            t.travel(Back, at(1.1), VIEW),
            Some(at(0.0)),
            "further back, not to where the flight began"
        );
    }

    #[test]
    fn a_step_that_finds_nothing_leaves_the_flight_under_way_open() {
        let mut t = Trail::new(at(0.0));
        t.flown(at(0.0), at(5.0), VIEW);
        assert_eq!(t.travel(Forward, at(5.0), VIEW), None);
        t.interrupted(Instant::now(), at(2.0), VIEW);
        assert_eq!(all_back(&mut t, at(2.0)), [at(0.0)]);

        let mut t = Trail::new(at(0.0));
        t.flown(at(0.0), at(5.0), VIEW);
        t.travel(Back, at(5.0), VIEW);
        assert_eq!(t.travel(Back, at(0.0), VIEW), None);
        t.interrupted(Instant::now(), at(3.0), VIEW);
        assert_eq!(all_back(&mut t, at(3.0)), [at(5.0), at(0.0)]);
    }

    #[test]
    fn the_oldest_views_are_forgotten() {
        let mut t = Trail::new(at(0.0));
        for i in 0..80 {
            t.flown(at(f64::from(i)), at(f64::from(i + 1)), VIEW);
        }
        let seen = all_back(&mut t, at(80.0));
        assert_eq!((seen.len(), seen[0], seen[49]), (LIMIT, at(79.0), at(30.0)));
    }
}
