//! Objects beside terminals: in groups, selected, edited, and what makes or deletes them.

use orbit::geometry::{Camera, Rect, point};
use orbit::model::Group;
use orbit::objects::{Content, Object, Text};
use orbit::settings::Action;

use super::{SCENE, Scene, four, on_screen};
use crate::stage::{Spot, Stage, Step};

const PLAN: &str = "Release plan\n\n1. Merge the checkout flow once its tests pass.\n2. Freeze the search index.\n3. Tell support about the new address form before Friday.";
const NOTES: [&str; 3] = [
    "Postal codes come from the shared service. Do not validate them twice.",
    "Überprüfen: déjà vu, naïve, 日本語, emoji 🚀",
    "",
];

/// Where the objects begin, right of the terminals.
const X: f64 = 1760.0;

fn text(text: &str, rect: Rect) -> Object {
    Object::new(Content::Text { text: Text::new(text).expect("short") }, rect)
}

fn board(s: &mut Stage) {
    four(s);
    let w = s.app.doc.current_mut();
    w.add_object(text(PLAN, Rect::new(X, 0.0, 380.0, 220.0)));
    let g = Group::new("Decisions", Rect::new(X + 20.0, 320.0, 340.0, 420.0));
    for (i, note) in NOTES.iter().enumerate() {
        let mut o = text(note, Rect::new(X + 20.0, 320.0 + i as f64 * 140.0, 340.0, 120.0));
        o.group = Some(g.id.clone());
        w.add_object(o);
    }
    w.fit_group(&g.id);
    w.groups.push(g);
    let later = r#"{"kind":"hologram"}"#;
    let later = serde_json::from_str(later).expect("any kind is kept");
    w.add_object(Object::new(later, Rect::new(X, 800.0, 380.0, 60.0)));
}

/// At full size, with the plan and the group in view.
fn near(s: &mut Stage) {
    s.app.doc.current_mut().camera = Camera { origin: point(X - 500.0, -120.0), zoom: 1.0 };
}

const PLAN_AT: Spot = Spot::World(X + 190.0, 180.0);

pub const SCENES: &[Scene] = &[
    Scene { name: "objects", build: board, shows: "Decisions", ..SCENE },
    Scene {
        name: "objects-near",
        build: board,
        show: |_| vec![Step::run(near)],
        shows: "Release plan",
        ..SCENE
    },
    Scene {
        name: "objects-selected",
        build: board,
        show: |_| {
            vec![Step::run(|s| {
                s.app.fit_all();
                let objects = s.app.doc.current().objects.iter().take(2).map(|o| o.id.clone());
                let mixed = objects.chain([s.ids[1].clone()]).collect();
                s.app.select(mixed);
            })]
        },
        shows: "3 selected",
        ..SCENE
    },
    Scene {
        name: "object-edit",
        build: board,
        show: |_| vec![Step::run(near), Step::Still, Step::Double(PLAN_AT), Step::Rest(300)],
        shows: "Release plan",
        focused: true,
        ..SCENE
    },
    Scene {
        name: "object-menu",
        build: board,
        show: |_| vec![Step::run(near), Step::Still, Step::Menu(PLAN_AT)],
        shows: "Bring to front",
        ..SCENE
    },
    Scene {
        name: "create-menu",
        build: board,
        show: |_| vec![Step::run(near), Step::Still, Step::Double(Spot::World(X - 60.0, 250.0))],
        shows: "Note",
        focused: true,
        ..SCENE
    },
    Scene {
        name: "delete-mixed",
        build: board,
        show: |_| {
            on_screen(Step::run(|s| {
                let objects = s.app.doc.current().objects.iter().take(2).map(|o| o.id.clone());
                let mixed = objects.chain(s.ids[..2].iter().cloned()).collect();
                s.app.select(mixed);
                s.app.trigger(Action::CloseTerminal);
            }))
        },
        shows: "Close 2 terminals and delete 2 objects?",
        ..SCENE
    },
];
