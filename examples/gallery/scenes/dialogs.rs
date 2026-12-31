//! Dialogs, each question before something ends, and the find bar.

use orbit::model::Template;
use orbit::settings::Action;

use super::{
    Demo, Does, SCENE, Scene, TEN, fit_then, four, grid, grouped, on_screen, one, ten, two_workspaces,
};
use crate::stage::{Spot, Step};

const ENDED: [Demo; 4] = [
    ("Checkout flow", "storefront", "feat/checkout", Does::Work),
    ("Test run", "storefront", "main", Does::Exit),
    ("Dev server", "storefront", "main", Does::Shell),
    ("Build", "storefront", "main", Does::End),
];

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
        name: "palette",
        build: ten,
        show: |_| fit_then(Action::Palette),
        shows: "Search sessions and commands",
        ..SCENE
    },
    Scene {
        name: "palette-groups",
        build: grouped,
        show: |_| {
            let mut steps = fit_then(Action::Palette);
            steps.push(Step::Type("go to"));
            steps
        },
        shows: "Go to Services",
        ..SCENE
    },
    Scene { name: "find", build: four, show: |_| find("tokenizer"), shows: "tokenizer", ..SCENE },
    Scene { name: "find-nothing", build: four, show: |_| find("missing words"), shows: "No match", ..SCENE },
    Scene { name: "confirm-close", build: four, show: |_| close(1), shows: "Close Checkout flow?", ..SCENE },
    Scene {
        name: "confirm-close-several",
        build: four,
        show: |_| close(4),
        shows: "Close 4 terminals?",
        ..SCENE
    },
    Scene {
        name: "confirm-restart",
        build: four,
        show: |_| {
            let mut steps = on_screen(Step::Menu(Spot::Session(0, 0.3, 0.3)));
            steps.push(Step::Click(Spot::Text("Restart")));
            steps
        },
        shows: "Restart Checkout flow?",
        ..SCENE
    },
    Scene {
        name: "confirm-close-ended",
        build: |s| grid(s, &ENDED, 2),
        show: |_| {
            let mut steps = on_screen(Step::Menu(Spot::World(-100.0, 570.0)));
            steps.push(Step::Click(Spot::Text("Close ended terminals")));
            steps
        },
        shows: "Close 2 ended terminals?",
        ..SCENE
    },
    Scene {
        name: "duplicate-with-changes",
        build: four,
        show: |_| {
            let mut steps = on_screen(Step::Menu(Spot::Session(0, 0.3, 0.3)));
            steps.push(Step::Click(Spot::Text("Duplicate with changes")));
            steps
        },
        shows: "Conversation",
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
        shows: "End all processes of Checkout flow?",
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
        shows: "Delete workspace Storefront?",
        ..SCENE
    },
    Scene {
        name: "confirm-delete-template",
        build: |s| {
            four(s);
            s.app.doc.templates = vec![Template::capture("Storefront at work", s.app.doc.current())];
        },
        show: |_| {
            let mut steps = on_screen(Step::Click(Spot::Text("Storefront")));
            steps.push(Step::Click(Spot::Text("Templates")));
            // Beside Import and the copy button.
            steps.push(Step::Click(Spot::RightOf("Import", 100.0)));
            steps.push(Step::Click(Spot::Text("Delete")));
            steps
        },
        shows: "Delete template Storefront at work?",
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
