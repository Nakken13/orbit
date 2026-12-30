//! Notices. Problems found while Orbit opens are the scenes `newer` and `locked`.

use std::os::windows::fs::OpenOptionsExt;

use orbit::app::{HEADER, PAD};
use orbit::settings::Action;

use super::{Does, SCENE, Scene, checkout, fit_then, four, grid, on_screen, one};
use crate::stage::{Stage, Step};

const SHORT: &str = "The terminal is not accepting input";
const LONG: &str = "fatal: a branch named 'feat/checkout' already exists. Choose another name, or open the \
                    worktree that has it";

pub const SCENES: &[Scene] = &[
    Scene {
        name: "notice",
        build: |s| grid(s, &[("Release notes", "docs", "main", Does::Wait)], 1),
        show: |_| fit_then(Action::NextAttention),
        shows: "Nothing needs your attention",
        undo: dismiss,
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
        undo: dismiss,
        ..SCENE
    },
    Scene {
        name: "notice-cut",
        build: four,
        show: |_| {
            on_screen(Step::run(|s| {
                let file =
                    |n| format!("error: unable to create file src/checkout/step-{n}.ts: Filename too long\n");
                s.app.error((1..200).map(file).collect::<String>());
            }))
        },
        shows: "error: unable to create file",
        undo: dismiss,
        ..SCENE
    },
    Scene {
        name: "notices",
        build: four,
        show: |_| {
            let mut steps = on_screen(Step::run(fail_to_save));
            steps.extend([Step::Rest(FAILED), Step::run(errors)]);
            steps
        },
        shows: "Could not save settings.json",
        undo: dismiss,
        ..SCENE
    },
    Scene {
        name: "notices-waiting",
        build: four,
        show: |_| {
            on_screen(Step::run(|s| {
                errors(s);
                s.app.error("VS Code was not found");
                s.app.error("The link could not be opened");
                s.app.info("Template saved");
            }))
        },
        shows: "2 more",
        undo: dismiss,
        ..SCENE
    },
    Scene {
        name: "notices-typing",
        build: one,
        show: |_| {
            vec![Step::run(|s| s.focus(0)), Step::Still, Step::run(type_at_the_bottom), Step::run(errors)]
        },
        shows: SHORT,
        undo: dismiss,
        ..SCENE
    },
];

/// Said three times, and a long one.
fn errors(s: &mut Stage) {
    (0..3).for_each(|_| s.app.error(SHORT));
    s.app.error(LONG);
}

/// Longer than Orbit waits for a program that holds a file.
const FAILED: u64 = 1000;

fn fail_to_save(s: &mut Stage) {
    // Held as another program would, until the gallery ends.
    let mut file = std::fs::File::options();
    file.write(true).create(true).truncate(false).share_mode(0);
    if let Ok(held) = file.open(s.data().join("settings.json")) {
        std::mem::forget(held);
    }
    // The action turns it on again, and saves.
    s.app.settings.show_minimap = false;
    s.app.trigger(Action::Minimap);
}

/// Moves the view so that the cursor is where notices usually are.
fn type_at_the_bottom(s: &mut Stage) {
    let w = s.app.doc.current();
    // The session is in the middle of the window, whatever its size.
    let (view, r) = (w.camera, w.session(&s.ids[0]).unwrap().rect);
    let height = 2.0 * (r.center().y - view.origin.y);
    let line = s.app.terminal(&s.ids[0]).unwrap().with(|t| t.grid().cursor.point.line.0);
    let typing = r.y + HEADER + PAD + f64::from(line) * 17.0;
    s.app.doc.current_mut().camera.origin.y = typing - height + 80.0 / view.zoom;
}

fn dismiss() -> Vec<Step> {
    vec![Step::run(|s| s.app.dismiss_all())]
}
