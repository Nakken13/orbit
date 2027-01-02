//! What Orbit shows when it opens: nothing yet, stopped sessions, problems with saved files.

use std::os::windows::fs::OpenOptionsExt;
use std::time::{Duration, SystemTime};

use orbit::geometry::Rect;
use orbit::model::{Document, Kind, Session};
use orbit::persist;
use orbit::platform::uuid_v4;
use orbit::recovery::{LastState, Marker, Memory, Process, Running, now, write_note};
use orbit::settings::{Action, Settings};

use super::{SCENE, Scene, on_screen, stopped};
use crate::stage::{Spot, Step};

const LAYOUT: &str = include_str!("../../../tests/persistence/workspaces.v1.json");

pub const SCENES: &[Scene] = &[
    Scene { name: "empty", shows: "Claude Code 2.1.356 found", ..SCENE },
    Scene {
        name: "empty-old",
        files: |dir| claude(dir, Some("2.1.100")),
        shows: "Claude Code 2.1.100",
        ..SCENE
    },
    Scene {
        name: "empty-unknown",
        files: |dir| claude(dir, Some("hello")),
        shows: "Claude Code did not tell",
        ..SCENE
    },
    Scene {
        name: "empty-missing",
        files: |dir| claude(dir, None),
        shows: "Claude Code was not found",
        ..SCENE
    },
    Scene { name: "empty-later", files: known_user, shows: "Open a terminal", ..SCENE },
    Scene {
        name: "gestures",
        files: known_user,
        show: |_| ask_for_gestures(),
        undo: first_shortcut,
        shows: "Got it",
        ..SCENE
    },
    Scene {
        name: "gestures-over",
        files: known_user,
        build: |s| stopped(s, 4, 2),
        show: |_| ask_for_gestures(),
        undo: first_shortcut,
        shows: "Got it",
        ..SCENE
    },
    Scene {
        name: "restore",
        build: |s| {
            stopped(s, 4, 2);
            // Every second one has a conversation to resume.
            for id in s.ids.clone().iter().step_by(2) {
                s.app.doc.current_mut().session_mut(id).unwrap().conversation = Some(uuid_v4());
            }
        },
        shows: "Not running",
        ..SCENE
    },
    Scene { name: "reopen", files: |dir| yesterday(dir, true), shows: "Reopen 5", ..SCENE },
    Scene { name: "reopen-first", files: |dir| yesterday(dir, false), shows: "Choose", ..SCENE },
    Scene {
        name: "reopen-list",
        files: |dir| yesterday(dir, true),
        show: |_| on_screen(Step::Click(Spot::Window(60.0, 76.0))),
        shows: "All terminals",
        ..SCENE
    },
    Scene {
        name: "reopen-list-first",
        files: |dir| yesterday(dir, false),
        show: |_| on_screen(Step::Click(Spot::Text("Choose"))),
        shows: "All terminals",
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
        name: "damaged-copies",
        files: |dir| {
            for n in 1..=3 {
                let copy = dir.join(format!("workspaces.bak{n}.json"));
                std::fs::write(&copy, LAYOUT).unwrap();
                let age = Duration::from_secs(n * 86_400 + 43_200);
                let file = std::fs::File::options().write(true).open(copy).unwrap();
                file.set_modified(SystemTime::now() - age).unwrap();
            }
            std::fs::write(dir.join("workspaces.json"), "{").unwrap();
            None
        },
        stays: true,
        shows: "Restore your workspaces?",
        ..SCENE
    },
    Scene {
        name: "crashed",
        files: crashed,
        show: |_| on_screen(Step::Click(Spot::Window(60.0, 76.0))),
        shows: "All terminals",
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

/// Yesterday, with five terminals running when Orbit was stopped. One program of theirs still runs: this one.
fn crashed(dir: &std::path::Path) -> Option<std::fs::File> {
    yesterday(dir, true);
    let persist::Loaded::Ok(doc) = persist::load::<Document>(dir) else { unreachable!() };
    let gone = Process { pid: std::process::id(), started: 1 };
    let running = |(i, s): (usize, &Session)| {
        let processes = if i == 2 { vec![Process::own()] } else { Vec::new() };
        Running { id: s.id.clone(), processes }
    };
    let sessions = doc.current().sessions.iter().enumerate().take(5).map(running).collect();
    let marker = Marker { orbit: gone, sessions };
    std::fs::write(dir.join("running.json"), serde_json::to_vec(&marker).unwrap()).unwrap();
    write_note(dir, gone, Some("src/app/mod.rs:1:1")).unwrap();
    None
}

/// Claude Code is a program that says this version, or is not there.
fn claude(dir: &std::path::Path, version: Option<&str>) -> Option<std::fs::File> {
    let file = dir.join("claude.cmd");
    if let Some(version) = version {
        std::fs::write(&file, format!("@echo {version}\r\n")).unwrap();
    }
    let settings = Settings { claude_path: Some(file.display().to_string()), ..Settings::default() };
    std::fs::write(dir.join("settings.json"), persist::encode(&settings).unwrap()).unwrap();
    None
}

/// Someone who has used Orbit before.
fn known_user(dir: &std::path::Path) -> Option<std::fs::File> {
    std::fs::write(dir.join("workspaces.json"), persist::encode(&Document::default()).unwrap()).unwrap();
    None
}

fn ask_for_gestures() -> Vec<Step> {
    let mut steps = shortcuts();
    steps.extend([Step::Point(Spot::Text("New terminal")), Step::Wheel(-200.0), Step::Rest(800)]);
    steps.push(Step::Click(Spot::Text("Show the first gestures")));
    steps
}

fn shortcuts() -> Vec<Step> {
    let mut steps = on_screen(Step::run(|s| s.app.trigger(Action::Settings)));
    steps.push(Step::Click(Spot::Text("Shortcuts")));
    steps
}

/// The list keeps its place for the next capture, which looks for its first row.
fn first_shortcut() -> Vec<Step> {
    let mut steps = shortcuts();
    steps.extend([Step::Point(Spot::Text("Look while holding")), Step::Wheel(200.0), Step::Rest(800)]);
    steps
}

/// Twelve sessions in three projects, left as they were on other days. With what Orbit remembers of them, or
/// without, as after an update.
fn yesterday(dir: &std::path::Path, remembered: bool) -> Option<std::fs::File> {
    use LastState as S;
    const ALL: [(&str, &str, Kind, S, u64); 12] = [
        ("Checkout flow", "storefront", Kind::Claude, S::Finished, 1),
        ("Search index", "storefront", Kind::Claude, S::Working, 1),
        ("Dev server", "storefront", Kind::PowerShell, S::Running, 1),
        ("Type cleanup of the listing pages and their tests", "storefront", Kind::Claude, S::Idle, 4),
        ("Session expiry", "auth-service", Kind::Claude, S::Question, 2),
        ("Token refresh", "auth-service", Kind::Claude, S::Error, 2),
        ("Shell", "auth-service", Kind::Cmd, S::Exited, 3),
        ("Audit", "auth-service", Kind::Claude, S::Ready, 6),
        ("Billing webhooks", "billing", Kind::Claude, S::Limited, 5),
        ("Migration", "billing", Kind::Claude, S::Permission, 5),
        ("Invoices", "billing", Kind::Claude, S::Unknown, 8),
        ("Logs", "billing", Kind::PowerShell, S::Running, 12),
    ];
    let (mut doc, mut memory) = (Document::default(), Memory::default());
    let mut picked = std::collections::HashSet::new();
    for (i, (name, project, kind, state, days)) in ALL.into_iter().enumerate() {
        let folder = dir.join(project);
        std::fs::create_dir_all(&folder).unwrap();
        let (x, y) = ((i % 4) as f64 * 840.0, (i / 4) as f64 * 582.0);
        let mut s = Session::new(name, kind, Some(folder), Rect::new(x, y, 816.0, 558.0));
        s.conversation = (s.kind == Kind::Claude && state != S::Ready).then(uuid_v4);
        // Half a day away from a change of the number on screen.
        memory.saw(&s.id, state, now() - days * 86_400_000 - 43_200_000);
        if [0, 1, 2, 3, 5].contains(&i) {
            picked.insert(s.id.clone());
        }
        doc.current_mut().sessions.push(s);
    }
    doc.current_mut().name = "Storefront".into();
    memory.choose(picked.iter().map(String::as_str), &picked);
    std::fs::write(dir.join("workspaces.json"), persist::encode(&doc).unwrap()).unwrap();
    if remembered {
        std::fs::write(dir.join("reopen.json"), persist::encode(&memory).unwrap()).unwrap();
    }
    None
}
