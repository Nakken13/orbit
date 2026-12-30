//! What Orbit shows when it opens: nothing yet, stopped sessions, problems with saved files.

use std::os::windows::fs::OpenOptionsExt;
use std::time::{Duration, SystemTime};

use orbit::platform::uuid_v4;

use super::{Does, SCENE, Scene, TEN, grid};

const LAYOUT: &str = include_str!("../../../tests/persistence/workspaces.v1.json");

pub const SCENES: &[Scene] = &[
    Scene { name: "empty", shows: "Open your first terminal", ..SCENE },
    Scene {
        name: "restore",
        build: |s| {
            grid(s, &TEN[..4].iter().map(|d| (d.0, d.1, d.2, Does::Nothing)).collect::<Vec<_>>(), 2);
            // Every second one has a conversation to resume.
            for id in s.ids.clone().iter().step_by(2) {
                s.app.doc.current_mut().session_mut(id).unwrap().conversation = Some(uuid_v4());
            }
        },
        shows: "Not running",
        ..SCENE
    },
    Scene {
        name: "damaged",
        files: |dir| {
            let copy = dir.join("workspaces.bak1.json");
            std::fs::write(&copy, LAYOUT).unwrap();
            // The question tells the age of the copy; days do not change during a capture.
            let age = Duration::from_secs(5 * 86_400 + 43_200);
            let file = std::fs::File::options().write(true).open(copy).unwrap();
            file.set_modified(SystemTime::now() - age).unwrap();
            std::fs::write(dir.join("workspaces.json"), "{").unwrap();
            None
        },
        stays: true,
        shows: "Restore your workspaces?",
        ..SCENE
    },
    Scene {
        name: "newer",
        files: |dir| {
            std::fs::write(dir.join("workspaces.json"), r#"{"version":9,"data":{}}"#).unwrap();
            None
        },
        shows: "Saved by a newer Orbit",
        ..SCENE
    },
    Scene {
        name: "locked",
        files: |dir| {
            // Held open for the whole capture, as another program would.
            let mut file = std::fs::File::options();
            file.write(true).create(true).truncate(true).share_mode(0);
            Some(file.open(dir.join("workspaces.json")).unwrap())
        },
        shows: "Changes to workspaces.json will not be saved",
        ..SCENE
    },
];
