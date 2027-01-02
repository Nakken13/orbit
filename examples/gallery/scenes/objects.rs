//! Objects beside terminals: in groups, selected, edited, and what makes or deletes them.

use eframe::egui::Key;
use orbit::geometry::{Camera, Rect, point};
use orbit::model::Group;
use orbit::objects::board::Card;
use orbit::objects::{Board, Checklist, Content, Document, Link, Note, Object, Snippet, Text, TextSize};
use orbit::settings::Action;

use super::{SCENE, Scene, four, on_screen};
use crate::stage::{Spot, Stage, Step};

const PLAN: &str = "Release plan

1. Merge the checkout flow once its tests pass.
2. Freeze the search index.
3. Tell support about the new address form before Friday.";
const NOTES: [&str; 3] = [
    "Postal codes come from the shared service. Do not validate them twice.",
    "Überprüfen: déjà vu, naïve, 日本語, emoji 🚀",
    "",
];

/// Where the objects begin, right of the terminals.
const X: f64 = 1760.0;

fn text(text: &str, rect: Rect) -> Object {
    Object::new(Content::Text(Text::new(text).expect("short").into()), rect)
}

fn board(s: &mut Stage) {
    four(s);
    let w = s.app.doc.current_mut();
    w.add_object(text(PLAN, Rect::new(X, 0.0, 380.0, 220.0)));
    let g = Group::new("Decisions", Rect::new(X + 20.0, 320.0, 340.0, 420.0));
    for (i, note) in NOTES.iter().enumerate() {
        let mut o = text(note, Rect::new(X + 20.0, 320.0 + i as f64 * 140.0, 340.0, 120.0));
        if let Content::Text(note) = &mut o.content {
            note.accent = Some(2);
        }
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

/// Every color and size, below plain texts of the three sizes.
fn notes(s: &mut Stage) {
    let w = s.app.doc.current_mut();
    let mut add = |note: Note, x: usize, y: f64| {
        let r = Rect::new(x as f64 * 260.0, y, 240.0, 160.0);
        w.add_object(Object::new(Content::Text(note), r));
    };
    let plain = |t: &str| Note::from(Text::new(t).expect("short"));
    for (i, (size, _)) in TextSize::ALL.into_iter().enumerate() {
        add(Note { size, ..plain("Decisions\nWhat we agreed on, and why.") }, i, 0.0);
    }
    for i in 0..6 {
        let words = plain(
            ["Release plan\n\nMerge the checkout flow once its tests pass.", NOTES[0], NOTES[1]][i % 3],
        );
        let note = Note { size: TextSize::ALL[i / 3].0, accent: Some(i as u8), ..words };
        add(note, i % 3, 180.0 + (i / 3) as f64 * 180.0);
    }
}

fn notes_from(zoom: f64) -> Vec<Step> {
    vec![Step::run(move |s| {
        let camera = Camera { origin: point(-120.0 / zoom, -90.0 / zoom), zoom };
        s.app.doc.current_mut().camera = camera;
    })]
}

const STEPS: &str = "Release
- [x] Merge the checkout flow
- [x] Freeze the search index
- [ ] Tell support about the new address form before Friday, with the two pictures
- [ ] Überprüfen: déjà vu, 日本語
- [ ] Tag the build";

/// Plain and colored, in the three sizes, then none and all done, without a title, and longer than its frame.
fn checklists(s: &mut Stage) {
    let w = s.app.doc.current_mut();
    let list = |text: &str| Note::from(Text::new(text).expect("short"));
    let long = format!("Everything{}", "\n- [ ] One more step".repeat(30));
    let all = [
        list(STEPS),
        Note { accent: Some(2), ..list(STEPS) },
        Note { accent: Some(4), size: TextSize::Medium, ..list(STEPS) },
        Note { accent: Some(0), ..list("Not begun\n- [ ] Read the task\n- [ ] Write a test") },
        Note { accent: Some(3), size: TextSize::Large, ..list("Done\n- [x] Read\n- [x] Test") },
        Note { accent: Some(5), ..list("- [x] Without a title\n- [ ] Second step") },
        list(&long),
        Note { accent: Some(1), ..list("Only a title") },
        list(""),
    ];
    for (i, note) in all.iter().enumerate() {
        let r = Rect::new((i % 3) as f64 * 260.0, (i / 3) as f64 * 220.0, 240.0, 200.0);
        let list = Checklist::from_note(note).expect("short");
        w.add_object(Object::new(Content::Checklist(list), r));
    }
}

fn checklists_and(steps: Vec<Step>) -> Vec<Step> {
    notes_from(1.0).into_iter().chain([Step::Still]).chain(steps).collect()
}

/// On the second one, right of its words and on its third box.
const LIST_AT: Spot = Spot::World(480.0, 150.0);
const BOX_AT: Spot = Spot::World(274.0, 69.0);

/// On the first colored note.
const NOTE_AT: Spot = Spot::World(120.0, 300.0);

const PLAN_AT: Spot = Spot::World(X + 190.0, 180.0);

const PAGE: &str = include_str!("../../../tests/fixtures/sample.md");

/// Every element of a page, one that is written, and a file that is gone.
fn documents(s: &mut Stage) {
    let w = s.app.doc.current_mut();
    let mut add = |doc: Document, rect: Rect| {
        w.add_object(Object::new(Content::Document(doc), rect));
    };
    let own = |text: &str| Document::Own { text: Text::new(text).expect("short") };
    add(own(PAGE), Rect::new(0.0, 0.0, 420.0, 640.0));
    add(own("## Handoff\n\nWhat is done, and what is **left**."), Rect::new(460.0, 0.0, 320.0, 200.0));
    // Not a path of anybody.
    let gone = Document::File { file: r"C:\orbit-gallery\gone.md".into() };
    add(gone, Rect::new(460.0, 240.0, 320.0, 140.0));
}

const LINK_AT: Spot = Spot::World(117.0, 118.0);
const HANDOFF_AT: Spot = Spot::World(620.0, 120.0);
const GONE_AT: Spot = Spot::World(620.0, 340.0);

fn documents_and(steps: Vec<Step>) -> Vec<Step> {
    notes_from(1.0).into_iter().chain([Step::Still, Step::Rest(300)]).chain(steps).collect()
}

/// A snippet, a link, an empty one, and references to a file that is there, one that is gone and one of a
/// server.
fn references(s: &mut Stage) {
    // On every Windows, and about nobody.
    let file = std::path::PathBuf::from(r"C:\Windows\win.ini");
    let w = s.app.doc.current_mut();
    let mut add = |content: Content, rect: Rect| {
        w.add_object(Object::new(content, rect));
    };
    let text = |t: &str| Text::new(t).expect("short");
    let code = text("fn main() {\n    let total = items.iter().map(|i| i.price).sum::<u32>();\n}");
    add(Content::Snippet(Snippet { code, language: "Rust".into() }), Rect::new(0.0, 0.0, 420.0, 200.0));
    let web = |title: &str, url: &str| Content::Link(Link::Web { title: text(title), url: text(url) });
    add(web("Dev server", "localhost:3000/admin"), Rect::new(460.0, 0.0, 280.0, 96.0));
    add(web("", ""), Rect::new(460.0, 120.0, 280.0, 96.0));
    let path = |p: std::path::PathBuf| Content::Link(Link::File { path: p });
    add(path(file), Rect::new(0.0, 240.0, 300.0, 96.0));
    // Not paths of anybody.
    add(path(r"C:\orbit-gallery\gone.txt".into()), Rect::new(320.0, 240.0, 300.0, 96.0));
    add(path(r"\\orbit-gallery\share\plan.txt".into()), Rect::new(0.0, 360.0, 300.0, 96.0));
}

const SNIPPET_AT: Spot = Spot::World(200.0, 120.0);
const GONE_FILE_AT: Spot = Spot::World(420.0, 300.0);

fn references_and(steps: Vec<Step>) -> Vec<Step> {
    notes_from(1.0).into_iter().chain([Step::Still, Step::Rest(300)]).chain(steps).collect()
}

/// A board in use, and one with a column that holds more than shows.
fn kanban(s: &mut Stage) {
    let w = s.app.doc.current_mut();
    let filled = |columns: [&[&str]; 3]| {
        let mut board = Board::default();
        for (column, cards) in columns.into_iter().enumerate() {
            for card in cards {
                let text = Text::new(card).expect("short");
                board.insert(column, usize::MAX, Card { text });
            }
        }
        Content::Board(board)
    };
    let work = filled([
        &[
            "Freeze the search index\nBefore the sale begins.",
            "Überprüfen: 日本語, emoji 🚀",
            "A title that is much too long for the width of one column of this board",
        ],
        &["Merge the checkout flow\n- [x] Tests pass\n- [x] Review\n- [ ] Merge"],
        &["Tell support\nThe new address form ships Friday.\n- [x] Write the note"],
    ]);
    w.add_object(Object::new(work, Rect::new(0.0, 0.0, 600.0, 360.0)));
    let many: Vec<String> = (1..=40).map(|i| format!("Step {i}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let long = filled([&many, &[], &[""]]);
    w.add_object(Object::new(long, Rect::new(640.0, 0.0, 480.0, 300.0)));
}

/// On the empty part of the middle column of the first board.
const BOARD_AT: Spot = Spot::World(300.0, 250.0);

fn kanban_and(steps: Vec<Step>) -> Vec<Step> {
    notes_from(1.0).into_iter().chain([Step::Still, Step::Rest(300)]).chain(steps).collect()
}

fn kanban_open(steps: Vec<Step>) -> Vec<Step> {
    let open = [Step::Twice(BOARD_AT), Step::Rest(300)];
    kanban_and(open.into_iter().chain(steps).collect())
}

pub const SCENES: &[Scene] = &[
    Scene { name: "board", build: kanban, show: |_| kanban_and(vec![]), shows: "To do", ..SCENE },
    Scene { name: "board-far", build: kanban, show: |_| notes_from(0.3), shows: "40", ..SCENE },
    Scene {
        name: "board-open",
        build: kanban,
        show: |_| kanban_open(vec![Step::Press(Key::ArrowDown), Step::Rest(300)]),
        shows: "Enter opens",
        focused: true,
        ..SCENE
    },
    Scene {
        name: "board-card",
        build: kanban,
        show: |_| kanban_open(vec![Step::Press(Key::ArrowDown), Step::Press(Key::Enter), Step::Rest(300)]),
        shows: "Card title",
        focused: true,
        ..SCENE
    },
    Scene {
        name: "board-remove",
        build: kanban,
        show: |_| kanban_open(vec![Step::Press(Key::Delete), Step::Rest(300)]),
        shows: "Move 3 cards",
        focused: true,
        ..SCENE
    },
    Scene {
        name: "references",
        build: references,
        show: |_| references_and(vec![]),
        shows: "Dev server",
        ..SCENE
    },
    Scene { name: "references-far", build: references, show: |_| notes_from(0.3), shows: "Dev", ..SCENE },
    Scene {
        name: "reference-pointed",
        build: references,
        show: |_| references_and(vec![Step::Point(GONE_FILE_AT), Step::Rest(300)]),
        shows: "Not found",
        ..SCENE
    },
    Scene {
        name: "reference-menu",
        build: references,
        show: |_| references_and(vec![Step::Menu(GONE_FILE_AT)]),
        shows: "Copy path",
        ..SCENE
    },
    Scene {
        name: "snippet-edit",
        build: references,
        show: |_| references_and(vec![Step::Twice(SNIPPET_AT), Step::Rest(300)]),
        shows: "fn main",
        focused: true,
        ..SCENE
    },
    Scene {
        name: "link-edit",
        build: references,
        show: |_| references_and(vec![Step::Twice(Spot::World(600.0, 180.0)), Step::Rest(300)]),
        shows: "Title, then the address",
        focused: true,
        ..SCENE
    },
    Scene {
        name: "reference-offers",
        build: references,
        show: |_| references_and(vec![Step::Twice(Spot::World(600.0, 500.0)), Step::Rest(300)]),
        shows: "Web link",
        ..SCENE
    },
    Scene {
        name: "snippet-menu",
        build: references,
        show: |_| references_and(vec![Step::Menu(SNIPPET_AT)]),
        shows: "Copy code",
        ..SCENE
    },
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
        show: |_| vec![Step::run(near), Step::Still, Step::Twice(PLAN_AT), Step::Rest(300)],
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
        show: |_| vec![Step::run(near), Step::Still, Step::Twice(Spot::World(X - 60.0, 250.0))],
        shows: "Note",
        focused: true,
        ..SCENE
    },
    Scene { name: "notes", build: notes, show: |_| notes_from(1.0), shows: "Release plan", ..SCENE },
    Scene { name: "notes-line", build: notes, show: |_| notes_from(0.4), shows: "Release plan", ..SCENE },
    Scene { name: "notes-far", build: notes, show: |_| notes_from(0.2), shows: "Release", ..SCENE },
    Scene {
        name: "note-edit",
        build: notes,
        show: |_| {
            let mut steps = notes_from(1.0);
            steps.extend([Step::Still, Step::Twice(NOTE_AT), Step::Rest(300)]);
            steps
        },
        shows: "Release plan",
        focused: true,
        ..SCENE
    },
    Scene {
        name: "note-color",
        build: notes,
        show: |_| {
            let mut steps = notes_from(1.0);
            steps.extend([Step::Still, Step::Menu(NOTE_AT), Step::Click(Spot::Text("Color"))]);
            steps
        },
        shows: "No color",
        ..SCENE
    },
    Scene { name: "checklists", build: checklists, show: |_| notes_from(1.0), shows: "Release", ..SCENE },
    Scene { name: "checklists-line", build: checklists, show: |_| notes_from(0.4), shows: "2 of 5", ..SCENE },
    Scene { name: "checklists-far", build: checklists, show: |_| notes_from(0.2), shows: "Release", ..SCENE },
    Scene {
        name: "checklist-point",
        build: checklists,
        show: |_| checklists_and(vec![Step::Point(BOX_AT), Step::Rest(300)]),
        shows: "Not begun",
        ..SCENE
    },
    Scene {
        name: "checklist-edit",
        build: checklists,
        show: |_| checklists_and(vec![Step::Twice(LIST_AT), Step::Rest(300)]),
        shows: "Not begun",
        focused: true,
        ..SCENE
    },
    Scene {
        name: "checklist-new",
        build: checklists,
        show: |_| {
            checklists_and(vec![
                Step::Twice(Spot::World(900.0, 100.0)),
                Step::Click(Spot::Text("Checklist")),
                Step::Rest(300),
            ])
        },
        shows: "Checklist",
        focused: true,
        ..SCENE
    },
    Scene {
        name: "checklist-menu",
        build: checklists,
        show: |_| checklists_and(vec![Step::Menu(LIST_AT)]),
        shows: "Turn into a note",
        ..SCENE
    },
    Scene {
        name: "documents",
        build: documents,
        show: |_| documents_and(vec![]),
        shows: "Release plan",
        ..SCENE
    },
    Scene { name: "documents-far", build: documents, show: |_| notes_from(0.3), shows: "Release", ..SCENE },
    Scene {
        name: "document-edit",
        build: documents,
        show: |_| documents_and(vec![Step::Twice(HANDOFF_AT), Step::Rest(300)]),
        shows: "Release plan",
        focused: true,
        ..SCENE
    },
    Scene {
        name: "document-menu",
        build: documents,
        show: |_| documents_and(vec![Step::Menu(GONE_AT)]),
        shows: "Reload the file",
        ..SCENE
    },
    Scene {
        name: "document-link",
        build: documents,
        show: |_| documents_and(vec![Step::Point(LINK_AT), Step::Rest(300)]),
        shows: "Release plan",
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
