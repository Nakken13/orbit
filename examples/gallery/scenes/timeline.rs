//! The history of events, with made-up events for the sessions of the scene and for one that is gone.

use std::fmt::Write as _;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::egui::Key;
use orbit::settings::Action;

use super::{SCENE, Scene, fit_then, four};
use crate::stage::{Spot, Stage, Step};

pub const SCENES: &[Scene] = &[
    Scene { name: "history", build: filled, show: |_| open(vec![]), shows: "Since then", ..SCENE },
    Scene {
        name: "history-clear",
        build: filled,
        show: |_| open(vec![Step::Click(Spot::Text("Clear history")), Step::Rest(200)]),
        shows: "Clear everything",
        ..SCENE
    },
    Scene {
        name: "history-nothing",
        build: filled,
        show: |_| open(vec![Step::Type("zzz"), Step::Rest(200)]),
        shows: "Nothing matches",
        ..SCENE
    },
    Scene {
        name: "history-empty",
        build: four,
        show: |_| open(vec![]),
        shows: "Nothing recorded yet",
        ..SCENE
    },
    Scene {
        name: "history-off",
        build: four,
        show: |_| open(vec![Step::Click(Spot::Text("Record history")), Step::Rest(200)]),
        shows: "History is off",
        undo: || vec![Step::run(|s| s.app.settings.blocks.timeline.enabled = true)],
        ..SCENE
    },
];

fn filled(s: &mut Stage) {
    four(s);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    // Minutes ago, type, session (4 is one that is gone), project, what else.
    let events: &[(u64, &str, usize, &str, &str)] = &[
        (95, "session_started", 4, "listing-api", ""),
        (93, "failed", 4, "listing-api", ""),
        (58, "prompt_submitted", 0, "storefront", ""),
        (57, "tool_started", 0, "storefront", r#","tool":"Read""#),
        (55, "tool_started", 0, "storefront", r#","tool":"Edit""#),
        (53, "tool_started", 0, "storefront", r#","tool":"Bash""#),
        (30, "response_finished", 3, "auth-service", ""),
        (9, "permission_requested", 0, "storefront", r#","tool":"Bash""#),
        (8, "permission_resolved", 0, "storefront", r#","inferred":true"#),
        (6, "question_asked", 1, "storefront", ""),
        (4, "limit_reached", 3, "auth-service", ""),
        (2, "response_finished", 1, "storefront", ""),
    ];
    let dir = s.data().join("timeline");
    std::fs::create_dir_all(&dir).expect("the data folder of the scene");
    for &(minutes, kind, session, project, rest) in events {
        let at = now - minutes * 60_000;
        let id = s.ids.get(session).map_or("gone", String::as_str);
        let month = orbit::usage::date::name((at / 86_400_000) as u32);
        let mut line = String::new();
        let _ =
            writeln!(line, r#"{{"at":{at},"type":"{kind}","session":"{id}","project":"{project}"{rest}}}"#);
        let path = dir.join(format!("{}.jsonl", &month[..7]));
        let mut all = std::fs::read_to_string(&path).unwrap_or_default();
        all.push_str(&line);
        std::fs::write(path, all).expect("the history of the scene");
    }
}

/// As after a quarter of an hour away.
fn open(then: Vec<Step>) -> Vec<Step> {
    let mut steps = vec![
        Step::run(|s| s.app.rest(Duration::from_secs(15 * 60))),
        Step::Press(Key::Escape),
        Step::Rest(100),
    ];
    steps.extend(fit_then(Action::Timeline));
    steps.push(Step::Rest(300));
    steps.extend(then);
    steps
}
