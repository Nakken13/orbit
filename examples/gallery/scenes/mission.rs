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
        name: "intervention",
        build: fifteen,
        show: |_| vec![Step::run(|s| s.app.trigger(Action::Intervene)), Step::Rest(500)],
        shows: "Finish",
        undo: || vec![Step::run(|s| s.app.trigger(Action::Intervene))],
        ..SCENE
    },
    Scene {
        name: "intervention-resolved",
        build: answerable,
        show: |_| {
            vec![
                Step::run(|s| s.app.trigger(Action::Intervene)),
                Step::Rest(500),
                Step::run(approve),
                Step::Rest(200),
            ]
        },
        shows: "Resolved",
        undo: || vec![Step::run(|s| s.app.trigger(Action::Intervene)), Step::run(ask_again), Step::Rest(500)],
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

/// One request that the fixture can take an answer to, and another after it.
fn answerable(s: &mut Stage) {
    let demos = [
        ("Checkout flow", "storefront", "feat/checkout", Does::Permission),
        ("Login limits", "auth-service", "feat/limits", Does::Question),
    ];
    grid(s, &demos, 2);
    let first = &mut s.app.doc.current_mut().sessions[0];
    let script = first.cwd.clone().unwrap_or_default().join("ask-again.jsonl");
    std::fs::write(&script, ASKS_AGAIN).expect("the folder of the scene");
    first.env.insert("ORBIT_FIXTURE_SCRIPT".into(), script.display().to_string());
}

/// Asks, takes 1 as the answer, and asks again on 2, so that the scene can be shown twice.
const ASKS_AGAIN: &str = r#"
{"hook": "SessionStart"}
{"hook": "UserPromptSubmit"}
{"label": "ask"}
{"print": "\\u001b[2J\\u001b[HBash command\r\n1. Yes\r\n"}
{"hook": "PreToolUse", "tool_name": "Bash", "tool_use_id": "1"}
{"hook": "PermissionRequest", "tool_name": "Bash"}
{"key": {"1": "yes"}}
{"label": "yes"}
{"hook": "PostToolUse", "tool_name": "Bash", "tool_use_id": "1"}
{"key": {"2": "ask"}}
"#;

fn approve(s: &mut Stage) {
    press(s, b"1", Does::Work);
}

fn ask_again(s: &mut Stage) {
    press(s, b"2", Does::Permission);
}

fn press(s: &mut Stage, key: &[u8], then: Does) {
    if let Some(t) = s.app.terminal(&s.ids[0]) {
        let _ = t.send(key);
    }
    s.does[0] = then;
}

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
