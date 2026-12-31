//! Preparing several terminals, and what the inspector keeps of it.

use eframe::egui::Key;
use orbit::settings::Action;

use super::{Does, SCENE, Scene, checkout, fit_then, on_screen, one};
use crate::stage::{Spot, Stage, Step};

const RULES: &str = "Work in small commits. Run the tests of the package before each one.";
const REQUEST: &str = "Move the cart totals to the server and keep the tests green.";

pub const SCENES: &[Scene] = &[
    Scene {
        name: "compose",
        build: folders,
        show: |_| fit_then(Action::Compose),
        shows: "Launch 1",
        ..SCENE
    },
    Scene { name: "compose-five", build: folders, show: |_| five(), shows: "Launch 5", undo: again, ..SCENE },
    Scene {
        name: "compose-places",
        build: folders,
        show: |_| {
            // Beside the list in a high window, and instead of it in a low one.
            let mut steps = five();
            steps.push(Step::Click(Spot::Text("Positions")));
            steps
        },
        shows: "Reset",
        undo: again,
        ..SCENE
    },
    Scene {
        name: "compose-shared",
        build: folders,
        show: |_| {
            let mut steps = open();
            steps.extend(add("Same folder", "API tests"));
            steps
        },
        shows: "Use a worktree",
        undo: again,
        ..SCENE
    },
    Scene {
        name: "compose-problems",
        build: folders,
        show: |_| {
            let mut steps = open();
            steps.extend(add("docs", "Guide"));
            // From the name to the arguments, which a low window shows only then.
            steps.extend((0..12).map(|_| Step::Press(Key::Tab)));
            steps.push(Step::Type("--print \"Fix the tests\""));
            steps
        },
        shows: "Launch 1 of 2",
        undo: again,
        ..SCENE
    },
    Scene {
        name: "compose-copied",
        build: folders,
        show: |_| {
            let mut steps = five();
            steps.push(Step::Press(Key::Tab));
            steps.push(Step::Type("Writer"));
            steps.push(Step::Press(Key::Tab));
            steps.push(Step::Press(Key::Enter));
            steps.push(Step::Click(Spot::Text("All other entries")));
            steps
        },
        shows: "Role copied to 4 entries",
        undo: again,
        ..SCENE
    },
    Scene {
        name: "new-existing",
        build: folders,
        show: |_| {
            let mut steps = fit_then(Action::NewTerminal);
            steps.push(Step::Click(Spot::Text("Choose existing")));
            steps
        },
        shows: "Prepare several",
        ..SCENE
    },
    Scene {
        name: "compose-environment",
        build: folders,
        show: |_| {
            let mut steps = fit_then(Action::NewTerminal);
            steps.push(Step::Click(Spot::Text("PowerShell")));
            steps.push(Step::Click(Spot::Text("More options")));
            steps.push(Step::Click(Spot::Text("NAME=value, one per line")));
            steps.push(Step::Type("API_URL=http://localhost:4000"));
            steps.push(Step::Click(Spot::Text("Prepare several")));
            // From the name to the last control, for a low window.
            steps.extend((0..14).map(|_| Step::Press(Key::Tab)));
            steps
        },
        shows: "Leave out",
        undo: again,
        ..SCENE
    },
    Scene {
        name: "inspector-texts",
        build: |s| {
            checkout(s, Does::Work);
            let session = &mut s.app.doc.current_mut().sessions[0];
            session.role = Some("Writer".into());
            session.instructions = Some(RULES.into());
            session.prompt = Some(REQUEST.into());
        },
        show: |_| {
            let mut steps = vec![Step::run(|s| s.app.trigger(Action::Inspector)), Step::run(|s| s.focus(0))];
            steps.extend([Step::Still, Step::Rest(2600)]);
            steps
        },
        shows: "Role",
        undo: || vec![Step::run(|s| s.app.trigger(Action::Inspector))],
        ..SCENE
    },
];

/// One terminal that runs, and other projects among the favorites.
fn folders(stage: &mut Stage) {
    one(stage);
    let names = ["auth-service", "listing-api", "docs"];
    stage.app.settings.favorites = names.map(|name| stage.repo(name, "main")).to_vec();
}

fn open() -> Vec<Step> {
    let mut steps = on_screen(Step::run(|s| s.app.trigger(Action::Compose)));
    steps.push(Step::Rest(400));
    steps
}

fn add(folder: &'static str, name: &'static str) -> Vec<Step> {
    vec![Step::Click(Spot::Text("Add")), Step::Click(Spot::Text(folder)), Step::Type(name), Step::Rest(400)]
}

fn five() -> Vec<Step> {
    let mut steps = open();
    for (folder, name) in [
        ("auth-service", "Token refresh"),
        ("auth-service", "Token tests"),
        ("listing-api", "Search"),
        ("docs", "Guide"),
    ] {
        steps.extend(add(folder, name));
    }
    steps
}

/// The entries wait for their launch, and would still be there in the next size.
fn again() -> Vec<Step> {
    let mut steps = vec![Step::run(|s| s.app.trigger(Action::Compose)), Step::Rest(100)];
    steps.push(Step::Click(Spot::Text("Start over")));
    steps.push(Step::Press(Key::Escape));
    steps
}
