//! Bars that make room for the terminal in use.

use orbit::app::{HEADER, PAD};
use orbit::geometry::{Camera, point};
use orbit::settings::Action;

use super::{SCENE, Scene, four};
use crate::stage::{Stage, Step};

/// So near that the terminal is under every bar.
fn near(one: usize) -> Vec<Step> {
    let zoom = |s: &mut Stage| s.app.trigger(Action::ZoomIn);
    vec![Step::run(move |s| s.focus(one)), Step::Still, Step::run(zoom), Step::run(zoom), Step::Still]
}

/// The line where the user types is under the bar at the top left, which has the same place at every size.
fn typed_under_bar() -> Vec<Step> {
    let look = |s: &mut Stage| {
        s.activate(2);
        let r = s.app.doc.current().session(&s.ids[2]).unwrap().rect;
        let text = s.app.terminal(&s.ids[2]).unwrap().screen_text();
        let below = HEADER + PAD + 17.0 * text.trim_end().lines().count() as f64;
        s.app.doc.current_mut().camera = Camera { origin: point(r.x - 20.0, r.y + below - 31.0), zoom: 1.0 };
    };
    vec![Step::run(look), Step::Still, Step::Rest(300)]
}

pub const SCENES: &[Scene] = &[
    Scene { name: "corner-row", build: four, show: |_| near(0), ..SCENE },
    Scene { name: "typed-under-bar", build: four, show: |_| typed_under_bar(), ..SCENE },
    Scene {
        name: "corner-map",
        build: four,
        show: |_| {
            let mut steps = near(0);
            steps.push(Step::run(|s| s.app.trigger(Action::Minimap)));
            steps
        },
        undo: || vec![Step::run(|s| s.app.trigger(Action::Minimap))],
        ..SCENE
    },
];
