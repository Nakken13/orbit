//! The inspector beside sessions in different states.

use orbit::settings::Action;

use super::{Does, SCENE, Scene, checkout, four};
use crate::stage::{Spot, Stage, Step};

/// Long enough for the second sample, which gives the processor load.
const SAMPLED: u64 = 2600;

fn open(select: impl FnOnce(&mut Stage) + 'static) -> Vec<Step> {
    vec![Step::run(|s| s.app.trigger(Action::Inspector)), Step::run(select), Step::Still, Step::Rest(SAMPLED)]
}

const INSPECTOR: Scene =
    Scene { undo: || vec![Step::run(|s| s.app.trigger(Action::Inspector))], shows: "State", ..SCENE };

pub const SCENES: &[Scene] = &[
    Scene { name: "inspector", build: four, show: |_| open(|s| s.focus(0)), ..INSPECTOR },
    Scene { name: "inspector-shell", build: four, show: |_| open(|s| s.focus(2)), ..INSPECTOR },
    Scene {
        name: "inspector-unknown",
        build: |s| checkout(s, Does::Nothing),
        show: |_| {
            open(|s| {
                s.app.doc.current_mut().sessions[0].cwd = None;
                s.app.fit_all();
                s.app.select(s.ids.clone());
            })
        },
        ..INSPECTOR
    },
    Scene {
        name: "inspector-copy",
        build: four,
        show: |_| {
            let mut steps = open(|s| s.focus(0));
            steps.push(Step::Point(Spot::Text("Branch")));
            steps
        },
        shows: "main\nClick to copy",
        ..INSPECTOR
    },
    Scene {
        name: "inspector-several",
        build: four,
        show: |_| {
            open(|s| {
                s.app.fit_all();
                s.app.select(s.ids[..2].to_vec());
            })
        },
        shows: "Select one terminal to see its details",
        ..INSPECTOR
    },
];
