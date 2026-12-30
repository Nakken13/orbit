//! Several terminals that start one after the other, and the offer of a template.

use orbit::model::{Kind, Template};

use super::{Does, SCENE, Scene, fit, stopped};
use crate::stage::{Spot, Stage, Step};

/// The line under the name of the workspace.
const LINE: Spot = Spot::Window(60.0, 76.0);
const SILENT: &str = r#"{"print": "\r\n  Loading\r\n"}"#;

pub const SCENES: &[Scene] = &[
    Scene { name: "launch", build: eight, show: |_| launch(EIGHT), shows: "Cancel", ..SCENE },
    Scene {
        name: "launch-list",
        build: eight,
        show: |_| {
            let mut steps = launch(EIGHT);
            steps.push(Step::Click(LINE));
            steps
        },
        shows: "Queued",
        ..SCENE
    },
    Scene {
        name: "launch-failed",
        build: |s| {
            stopped(s, 4, 2);
            for i in [1, 2] {
                lose_folder(s, i);
            }
        },
        show: |_| {
            let mut steps = launch(&[Does::Work, Does::Missing, Does::Missing, Does::Work]);
            steps.push(Step::Click(LINE));
            steps
        },
        shows: "Started",
        ..SCENE
    },
    Scene {
        name: "template-offer",
        build: |s| {
            stopped(s, 4, 2);
            let w = s.app.doc.current_mut();
            let npm = ["run", "dev", "--", "--port", "4000"].map(str::to_owned).to_vec();
            w.sessions[2].kind = Kind::Custom { program: "npm".into(), args: npm };
            w.sessions[3].kind = Kind::PowerShell;
            w.sessions[3].startup = Some("cargo test --workspace --no-fail-fast".into());
            let template = Template::capture("Client project", w);
            s.app.doc.templates.push(template);
        },
        show: |_| {
            let back = |s: &mut Stage| {
                s.app.doc.active = 0;
                s.app.doc.workspaces.truncate(1);
            };
            let mut steps = vec![Step::run(back)];
            let path = ["Storefront", "New from template", "Client project"];
            steps.extend(path.map(|t| Step::Click(Spot::Text(t))));
            steps.extend([Step::Still, Step::Click(LINE)]);
            steps
        },
        shows: "npm run dev -- --port 4000",
        ..SCENE
    },
];

fn lose_folder(s: &mut Stage, i: usize) {
    s.app.doc.current_mut().sessions[i].cwd =
        Some(r"C:\work\listing-api-of-the-previous-client\services".into());
}

const EIGHT: &[Does] = &[
    Does::Work,
    Does::Work,
    Does::Missing,
    Does::Silent,
    Does::Silent,
    Does::Nothing,
    Does::Nothing,
    Does::Nothing,
];

/// Two that are ready, one without its folder, two that say nothing, three that wait for them.
fn eight(s: &mut Stage) {
    stopped(s, 8, 4);
    lose_folder(s, 2);
    let script = std::env::temp_dir().join("orbit-gallery-silent.jsonl");
    std::fs::write(&script, SILENT).unwrap();
    for session in &mut s.app.doc.current_mut().sessions[3..5] {
        session.env.insert("ORBIT_FIXTURE_SCRIPT".into(), script.display().to_string());
    }
    s.app.settings.blocks.launch.patience_s = 60;
}

/// From the beginning for every capture: a silent program counts as started after a while.
fn launch(end: &'static [Does]) -> Vec<Step> {
    let stop = |s: &mut Stage| {
        let mut sessions = s.app.doc.current().sessions.clone();
        // Given by the capture before, it would change the buttons.
        sessions.iter_mut().for_each(|x| x.conversation = None);
        sessions.iter().for_each(|x| s.app.discard(&x.id));
        s.kept = sessions;
    };
    let start = move |s: &mut Stage| {
        s.app.doc.current_mut().sessions = std::mem::take(&mut s.kept);
        s.app.start_several(s.ids.clone());
        s.does = end.to_vec();
    };
    let mut steps = vec![Step::run(stop), Step::Rest(100), Step::run(start), Step::Rest(2500)];
    steps.extend(fit());
    steps
}
