//! Bars: the toolbar in its states, and the room they make for the terminal in use.

use eframe::egui::Key;
use orbit::app::{HEADER, PAD};
use orbit::geometry::{Camera, point};
use orbit::settings::Action;

use super::{SCENE, Scene, four, grouped, on_screen};
use crate::stage::{Spot, Stage, Step};

/// So near that the terminal is under every bar.
fn near(one: usize) -> Vec<Step> {
    let zoom = |s: &mut Stage| s.app.trigger(Action::ZoomIn);
    vec![Step::run(move |s| s.focus(one)), Step::Still, Step::run(zoom), Step::run(zoom), Step::Still]
}

/// The line where the user types is at this height of the window.
fn typed_at(height: fn(&Stage) -> f64) -> Vec<Step> {
    let look = move |s: &mut Stage| {
        s.activate(2);
        let r = s.app.doc.current().session(&s.ids[2]).unwrap().rect;
        let text = s.app.terminal(&s.ids[2]).unwrap().screen_text();
        let below = HEADER + PAD + 17.0 * text.trim_end().lines().count() as f64;
        s.app.doc.current_mut().camera =
            Camera { origin: point(r.x - 20.0, r.y + below - height(s)), zoom: 1.0 };
    };
    vec![Step::run(look), Step::Still, Step::Rest(300)]
}

fn select(count: usize) -> Step {
    Step::run(move |s| s.app.select(s.ids[..count].to_vec()))
}

/// Distraction-free, in the terminal that waits for nothing.
fn alone() -> Vec<Step> {
    let mode = |s: &mut Stage| s.app.trigger(Action::FocusMode);
    vec![Step::run(move |s| s.activate(2)), Step::run(mode), Step::Still]
}

/// Distraction-free, with the pointer on an edge.
fn alone_at(y: f32) -> Vec<Step> {
    let mut steps = alone();
    steps.extend([Step::Point(Spot::Window(300.0, y)), Step::Rest(300)]);
    steps
}

fn leave_mode() -> Vec<Step> {
    vec![Step::run(|s| s.app.trigger(Action::FocusMode))]
}

pub const SCENES: &[Scene] = &[
    Scene { name: "focus-mode", build: four, show: |_| alone(), undo: leave_mode, ..SCENE },
    Scene {
        name: "focus-mode-top",
        build: four,
        show: |_| alone_at(2.0),
        undo: leave_mode,
        shows: "Storefront",
        ..SCENE
    },
    Scene {
        name: "focus-mode-bottom",
        build: four,
        // Past the bottom of every size, which counts as its edge.
        show: |_| alone_at(10_000.0),
        undo: leave_mode,
        shows: "Focus",
        ..SCENE
    },
    Scene { name: "corner-row", build: four, show: |_| near(0), shows: "Storefront", ..SCENE },
    Scene {
        name: "typed-under-bar",
        build: four,
        show: |_| typed_at(|_| 31.0),
        shows: "Storefront",
        ..SCENE
    },
    Scene {
        name: "typed-under-toolbar",
        build: four,
        show: |_| typed_at(|s| s.app.view_height() - 31.0),
        shows: "Storefront",
        ..SCENE
    },
    Scene { name: "toolbar", build: four, show: |_| on_screen(select(0)), shows: "Terminal", ..SCENE },
    Scene { name: "toolbar-one", build: four, show: |_| on_screen(select(1)), shows: "Focus", ..SCENE },
    Scene {
        name: "toolbar-more",
        build: four,
        show: |_| {
            let mut steps = on_screen(select(0));
            steps.push(Step::Click(Spot::RightOf("Note", 40.0)));
            steps
        },
        undo: || vec![Step::Press(Key::Escape)],
        shows: "Text",
        focused: true,
        ..SCENE
    },
    Scene {
        name: "toolbar-pan",
        build: four,
        show: |_| {
            let mut steps = on_screen(select(1));
            steps.push(Step::run(|s| s.app.trigger(Action::Pan)));
            steps
        },
        undo: || vec![Step::run(|s| s.app.trigger(Action::Select))],
        shows: "Focus",
        ..SCENE
    },
    Scene {
        name: "toolbar-arrange",
        build: four,
        show: |_| {
            let mut steps = on_screen(select(3));
            steps.push(Step::Click(Spot::Text("Arrange")));
            steps
        },
        undo: || vec![Step::Press(Key::Escape)],
        shows: "Balanced",
        focused: true,
        ..SCENE
    },
    Scene {
        name: "toolbar-group",
        build: grouped,
        show: |_| on_screen(Step::Click(Spot::Text("Services"))),
        shows: "Fit",
        ..SCENE
    },
    Scene {
        name: "corner-map",
        build: four,
        show: |_| {
            let mut steps = near(0);
            steps.push(Step::run(|s| s.app.trigger(Action::Minimap)));
            steps
        },
        undo: || vec![Step::run(|s| s.app.trigger(Action::Minimap))],
        shows: "Storefront",
        ..SCENE
    },
];
