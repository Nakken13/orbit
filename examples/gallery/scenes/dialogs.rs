//! Dialogs, each question before something ends, and the find bar.

use eframe::egui::Key;
use orbit::geometry::Rect;
use orbit::model::{Kind, Session, Template};
use orbit::settings::Action;

use super::{
    Demo, Does, SCENE, Scene, TEN, fit_then, four, grid, grouped, on_screen, one, ten, two_workspaces,
};
use crate::stage::{Spot, Stage, Step};

const ENDED: [Demo; 4] = [
    ("Checkout flow", "storefront", "feat/checkout", Does::Work),
    ("Test run", "storefront", "main", Does::Exit),
    ("Dev server", "storefront", "main", Does::Shell),
    ("Build", "storefront", "main", Does::End),
];

/// Long enough for the second sample, which gives the processor load.
const SAMPLED: u64 = 2600;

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
        name: "resources",
        build: ten,
        show: |_| {
            let mut steps = vec![Step::run(|s| s.app.fit_all()), Step::Still, Step::Rest(SAMPLED)];
            steps.extend([Step::Click(Spot::Text("CPU")), Step::Still, Step::Rest(SAMPLED)]);
            steps
        },
        shows: "Resources",
        ..SCENE
    },
    Scene {
        name: "memory-warning",
        build: ten,
        show: |_| {
            let full = |s: &mut Stage| {
                let load = &mut s.app.settings.blocks.load;
                (load.warn_memory, load.warn_at) = (true, 1);
                s.app.fit_all();
            };
            vec![Step::run(full), Step::Still, Step::Rest(SAMPLED)]
        },
        undo: || {
            vec![Step::run(|s| {
                s.app.settings.blocks.load.warn_memory = false;
                s.app.dismiss_all();
            })]
        },
        shows: "Computer memory is at",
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
    Scene {
        name: "find-case",
        build: four,
        show: |_| {
            let mut steps = find("Tokenizer");
            steps.push(Step::Click(Spot::Text("Aa")));
            steps
        },
        shows: "No match",
        ..SCENE
    },
    Scene {
        name: "output-below",
        build: printing,
        show: |_| read_back(),
        shows: "New output below",
        ..SCENE
    },
    Scene {
        name: "menu-history",
        build: printing,
        show: |_| {
            let mut steps = read_back();
            steps.push(Step::Menu(Spot::Session(0, 0.3, 0.3)));
            steps
        },
        shows: "Clear history",
        ..SCENE
    },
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
    Scene {
        name: "insert",
        build: |s| grid(s, &TEN[6..7], 1),
        show: |_| insert("Write the release notes of version 1.4.\nKeep them under ten lines."),
        shows: "Insert into Release notes",
        ..SCENE
    },
    Scene {
        name: "insert-edited",
        build: |s| grid(s, &TEN[6..7], 1),
        show: |_| {
            let mut steps = insert("Write the release notes of version 1.4.");
            steps.push(Step::Click(Spot::Text("Write the release notes of version 1.4.")));
            steps.push(Step::Press(Key::End));
            steps.push(Step::Type(" Be short."));
            steps
        },
        shows: "Insert into Release notes",
        focused: true,
        ..SCENE
    },
    Scene {
        name: "insert-long",
        build: |s| grid(s, &TEN[6..7], 1),
        show: |_| {
            let line = |n| format!("{n}. Read src/checkout/step-{n}.ts and list what it exports.\n");
            insert((1..=200).map(line).collect::<String>())
        },
        shows: "Claude Code may show this text shortened",
        ..SCENE
    },
    Scene {
        name: "insert-permission",
        build: one,
        show: |_| insert("Run the tests again."),
        shows: "Checkout flow is waiting for a permission",
        ..SCENE
    },
    Scene {
        name: "insert-lines-refused",
        build: |s| grid(s, &TEN[2..3], 1),
        show: |_| insert("npm install\nnpm run build"),
        shows: "Dev server does not tell pasted text",
        ..SCENE
    },
    Scene {
        name: "insert-unsure",
        build: |s| grid(s, &TEN[6..7], 1),
        show: |_| {
            let mut steps = on_screen(Step::run(|s| {
                if let Some(hub) = s.app.hub() {
                    hub.remove(&s.ids[0]);
                }
                s.does[0] = Does::Unheard;
            }));
            steps.extend(insert("Run the tests again."));
            steps
        },
        shows: "Orbit cannot tell",
        ..SCENE
    },
];

fn insert(text: impl Into<String>) -> Vec<Step> {
    let text = text.into();
    on_screen(Step::run(move |s| {
        let id = s.ids[0].clone();
        s.app.insert(&id, &text, "From the prompt Release notes");
    }))
}

pub fn close(count: usize) -> Vec<Step> {
    on_screen(Step::run(move |s| {
        s.app.select(s.ids[..count].to_vec());
        s.app.trigger(Action::CloseTerminal);
    }))
}

/// One terminal whose program never stops printing.
fn printing(stage: &mut Stage) {
    let dir = stage.repo("storefront", "main");
    let args = ["tick", "60", "3600"].map(str::to_owned).to_vec();
    let program = Kind::Custom { program: crate::fixture(), args };
    let frame = Rect::new(0.0, 0.0, 816.0, 558.0);
    stage.add(Session::new("Build log", program, Some(dir), frame), Does::Shell);
}

/// Goes up in the history once there is one, and waits for what arrives below.
fn read_back() -> Vec<Step> {
    vec![
        Step::run(|s| s.focus(0)),
        Step::Rest(3000),
        Step::run(|s| s.app.terminal(&s.ids[0]).expect("it runs").scroll(12)),
        Step::Rest(500),
    ]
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
