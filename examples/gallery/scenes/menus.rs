//! Menus and tooltips.

use super::{SCENE, Scene, four, grouped, on_screen, two_workspaces};
use crate::stage::{Spot, Step};

pub const SCENES: &[Scene] = &[
    Scene {
        name: "menu-canvas",
        build: four,
        // Beside the frames: from afar the gap between them is as narrow as their edges.
        show: |_| on_screen(Step::Menu(Spot::World(-100.0, 570.0))),
        shows: "Arrange all",
        ..SCENE
    },
    Scene {
        name: "menu-session",
        build: four,
        show: |_| on_screen(Step::Menu(Spot::Session(0, 0.3, 0.3))),
        shows: "Find in terminal",
        ..SCENE
    },
    Scene {
        name: "menu-group",
        build: grouped,
        show: |_| on_screen(Step::Menu(Spot::Text("Services"))),
        shows: "Ungroup",
        ..SCENE
    },
    Scene {
        // The pointer is on an entry, whose result is over the canvas.
        name: "arrange-all",
        build: grouped,
        show: |_| {
            let mut steps = on_screen(Step::Menu(Spot::World(2600.0, 1300.0)));
            steps.extend([Step::Click(Spot::Text("Arrange all")), Step::Point(Spot::Text("Balanced"))]);
            steps
        },
        shows: "By project",
        ..SCENE
    },
    Scene {
        name: "arrange-selection",
        build: four,
        show: |_| {
            let mut steps = on_screen(Step::run(|s| s.app.select(s.ids[..3].to_vec())));
            steps.push(Step::Menu(Spot::Session(0, 0.3, 0.3)));
            steps.extend([Step::Click(Spot::Text("Arrange selection")), Step::Point(Spot::Text("Column"))]);
            steps
        },
        shows: "Same size",
        ..SCENE
    },
    Scene {
        name: "menu-workspace",
        build: two_workspaces,
        show: |_| on_screen(Step::Click(Spot::Text("Storefront"))),
        shows: "Rename workspace",
        ..SCENE
    },
    Scene {
        name: "tooltip",
        build: four,
        show: |_| {
            // The buttons that appear under the pointer move the text aside.
            let mut steps = on_screen(Step::Point(Spot::Session(0, 0.5, 0.6)));
            steps.push(Step::Point(Spot::Text("Permission  42s")));
            steps
        },
        shows: "Permission for Bash",
        ..SCENE
    },
];
