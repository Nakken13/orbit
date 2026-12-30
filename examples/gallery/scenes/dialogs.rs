//! Dialogs, each question before something ends, and the find bar.

use orbit::settings::Action;

use super::{SCENE, Scene, TEN, fit_then, four, grid, on_screen, one, ten, two_workspaces};
use crate::stage::{Spot, Step};

pub const SCENES: &[Scene] = &[
    Scene {
        name: "new",
        build: |s| {
            one(s);
            let folders = ["storefront", "auth-service", "listing-api", "docs", "billing"];
            s.app.settings.favorites = folders.map(|name| s.repo(name, "main")).to_vec();
        },
        show: |_| fit_then(Action::NewTerminal),
        shows: "Conversation",
        ..SCENE
    },
    Scene {
        name: "settings",
        build: ten,
        show: |_| fit_then(Action::Settings),
        shows: "Zoom speed",
        ..SCENE
    },
    Scene {
        name: "settings-terminal",
        build: ten,
        show: |_| {
            let mut steps = fit_then(Action::Settings);
            steps.push(Step::Click(Spot::Text("Terminal")));
            steps
        },
        shows: "Readable from",
        ..SCENE
    },
    Scene {
        name: "palette",
        build: ten,
        show: |_| fit_then(Action::Palette),
        shows: "Search sessions and commands",
        ..SCENE
    },
    Scene { name: "find", build: four, show: |_| find("tokenizer"), shows: "tokenizer", ..SCENE },
    Scene { name: "find-nothing", build: four, show: |_| find("missing words"), shows: "No match", ..SCENE },
    Scene { name: "confirm-close", build: four, show: |_| close(1), shows: "Close this terminal?", ..SCENE },
    Scene {
        name: "confirm-close-several",
        build: four,
        show: |_| close(4),
        shows: "Close 4 terminals?",
        ..SCENE
    },
    Scene {
        name: "confirm-end",
        build: four,
        show: |_| {
            let mut steps = on_screen(Step::Menu(Spot::Session(0, 0.3, 0.3)));
            steps.push(Step::Click(Spot::Text("End all its processes")));
            steps
        },
        shows: "End all its processes?",
        ..SCENE
    },
    Scene {
        name: "confirm-quit",
        // One session: the application lists several in an order that changes between runs.
        build: one,
        show: |_| on_screen(Step::CloseWindow),
        shows: "Quit Orbit?",
        ..SCENE
    },
    Scene {
        name: "confirm-delete-workspace",
        build: two_workspaces,
        show: |_| {
            let mut steps = on_screen(Step::Click(Spot::Text("Storefront")));
            steps.push(Step::Click(Spot::Text("Delete workspace")));
            steps
        },
        shows: "Delete Storefront?",
        ..SCENE
    },
    Scene {
        name: "confirm-paste",
        build: |s| grid(s, &TEN[2..3], 1),
        show: |_| {
            on_screen(Step::run(|s| {
                s.app.test_clipboard = Some("npm install\nnpm run build\nnpm run db:migrate\n".into());
                s.activate(0);
                s.app.trigger(Action::Paste);
            }))
        },
        shows: "Paste 3 lines?",
        ..SCENE
    },
];

pub fn close(count: usize) -> Vec<Step> {
    on_screen(Step::run(move |s| {
        s.app.select(s.ids[..count].to_vec());
        s.app.trigger(Action::CloseTerminal);
    }))
}

fn find(text: &'static str) -> Vec<Step> {
    vec![
        Step::run(|s| s.focus(1)),
        Step::Still,
        Step::run(|s| s.app.trigger(Action::FindInTerminal)),
        Step::Rest(200),
        Step::Type(text),
    ]
}
