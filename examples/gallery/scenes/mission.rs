//! Mission Control: every session in one list over the canvas.

use eframe::egui::Key;
use orbit::app::Start;
use orbit::model::Workspace;
use orbit::settings::Action;

use super::canvas::FIFTEEN;
use super::{Does, SCENE, Scene, fit_then, grid};
use crate::stage::{Spot, Stage, Step};

pub const SCENES: &[Scene] = &[
    Scene { name: "mission", build: fifteen, show: |_| open(vec![]), shows: "Mission Control", ..SCENE },
    Scene {
        name: "mission-hover",
        build: fifteen,
        show: |_| open(vec![Step::Point(Spot::Text("Login limits"))]),
        shows: "Mission Control",
        ..SCENE
    },
    Scene {
        name: "mission-peek",
        build: fifteen,
        show: |_| open(vec![Step::Click(Spot::Text("Peek")), Step::Press(Key::ArrowDown), Step::Rest(300)]),
        shows: "Mission Control",
        ..SCENE
    },
    Scene {
        name: "mission-search",
        build: fifteen,
        show: |_| open(vec![Step::Type("auth")]),
        shows: "Mission Control",
        ..SCENE
    },
    // A request came after the list was opened, and another was silenced.
    Scene {
        name: "mission-news",
        build: fifteen,
        show: |_| {
            let mut steps = vec![Step::run(take_one_out)];
            steps.extend(open(vec![
                Step::run(bring_it_back),
                Step::Point(Spot::Text("New: Migration, Permission")),
            ]));
            steps
        },
        shows: "New:",
        ..SCENE
    },
    // The user answered in the terminal, and no event said so.
    Scene {
        name: "mission-inferred",
        build: fifteen,
        show: |_| {
            let mut steps = vec![Step::run(answer), Step::Rest(300)];
            steps.extend(open(vec![Step::Type("storefront"), Step::Point(Spot::Text("Checkout flow"))]));
            steps
        },
        shows: "(inferred)",
        ..SCENE
    },
    Scene {
        name: "mission-none",
        build: |s| s.app.doc.workspaces.push(Workspace::new("Personal")),
        show: |_| vec![Step::run(|s| s.app.trigger(Action::MissionControl))],
        shows: "There is no session yet",
        ..SCENE
    },
];

fn fifteen(s: &mut Stage) {
    let mut demos = FIFTEEN;
    demos[8].3 = Does::Exit;
    grid(s, &demos, 5);
}

fn open(then: Vec<Step>) -> Vec<Step> {
    let mut steps = fit_then(Action::MissionControl);
    steps.push(Step::Rest(100));
    steps.extend(then);
    steps
}

fn answer(s: &mut Stage) {
    if let Some(h) = s.app.hub() {
        h.user_answered(&s.ids[0]);
    }
    s.does[0] = Does::Work;
}

fn take_one_out(s: &mut Stage) {
    let id = &s.ids[11];
    s.kept = s.app.doc.current().sessions.iter().filter(|x| x.id == *id).cloned().collect();
    s.app.discard(id);
    if let Some(h) = s.app.hub() {
        h.acknowledge(&s.ids[0]);
        h.snooze(&s.ids[14], 3_600_000);
    }
}

fn bring_it_back(s: &mut Stage) {
    s.app.doc.current_mut().sessions.append(&mut s.kept);
    s.app.start(&s.ids[11], Start::Fresh);
}
