//! Passing notices. Lasting ones are the scenes `newer` and `locked`.

use orbit::settings::Action;

use super::{Does, SCENE, Scene, checkout, fit_then, grid, on_screen};
use crate::stage::Step;

pub const SCENES: &[Scene] = &[
    Scene {
        name: "notice",
        build: |s| grid(s, &[("Release notes", "docs", "main", Does::Wait)], 1),
        show: |_| fit_then(Action::NextAttention),
        shows: "Nothing needs your attention",
        ..SCENE
    },
    Scene {
        name: "notice-error",
        build: |s| checkout(s, Does::Exit),
        show: |_| {
            on_screen(Step::run(|s| {
                s.app.test_clipboard = Some("npm test".into());
                s.activate(0);
                s.app.trigger(Action::Paste);
            }))
        },
        shows: "The terminal did not accept the text",
        ..SCENE
    },
];
