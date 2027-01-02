//! The file tree of a session's folder.

use std::path::PathBuf;

use orbit::platform::uuid_v4;

use super::{SCENE, Scene, on_screen, stopped};
use crate::stage::{Spot, Stage, Step};

pub const SCENES: &[Scene] = &[
    Scene { name: "files", build, show: |_| open(false), undo: close, shows: "main.rs", ..SCENE },
    Scene { name: "files-menu", build, show: |_| open(true), undo: close, shows: "Insert path", ..SCENE },
];

/// A small project in the temporary folder, as the folder of the first of two stopped sessions.
fn build(stage: &mut Stage) {
    stopped(stage, 2, 2);
    let dir: PathBuf = std::env::temp_dir().join(format!("orbit-gallery-{}", uuid_v4())).join("orbit");
    for sub in [".git", "src", "src/app", "docs", "target"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::write(dir.join(".gitignore"), "target/\n").unwrap();
    for file in ["Cargo.toml", "README.md", "src/lib.rs", "src/main.rs"] {
        std::fs::write(dir.join(file), "").unwrap();
    }
    let id = stage.ids[0].clone();
    stage.app.doc.current_mut().session_mut(&id).unwrap().cwd = Some(dir);
}

fn open(menu: bool) -> Vec<Step> {
    let mut steps = on_screen(Step::run(|s| {
        let id = s.ids[0].clone();
        s.app.open_files(&id);
    }));
    steps.extend([Step::Rest(500), Step::Click(Spot::Text("src")), Step::Rest(500)]);
    if menu {
        steps.extend([Step::Menu(Spot::Text("main.rs")), Step::Rest(200)]);
    }
    steps
}

fn close() -> Vec<Step> {
    vec![Step::run(|s| s.app.close_files())]
}
