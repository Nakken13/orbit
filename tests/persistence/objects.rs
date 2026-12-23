use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::{Duration, Instant};

use orbit::geometry::Rect;
use orbit::model::{Document, Kind, Session, Workspace};
use orbit::objects::{Content, MAX_TEXT, Object, Text};
use orbit::persist::{self, Loaded};
use orbit::settings::Action;
use serde_json::{Value, json};

use super::window::Window;
use super::{Dir, WORKSPACES, save};

/// Counts what each thread keeps, so that tests running beside it do not disturb the figure.
struct Counting;

thread_local! {
    static KEPT: Cell<isize> = const { Cell::new(0) };
}

fn count(bytes: isize) {
    let _ = KEPT.try_with(|k| k.set(k.get() + bytes));
}

// SAFETY: every call goes unchanged to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size() as isize);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        count(-(layout.size() as isize));
        unsafe { System.dealloc(p, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn load(dir: &Dir) -> Document {
    match persist::load::<Document>(&dir.0) {
        Loaded::Ok(doc) => doc,
        other => panic!("{other:?}"),
    }
}

fn text(s: &str) -> Content {
    Content::Text { text: Text::new(s).unwrap() }
}

/// One saved object with this content, written as is.
fn object(id: &str, content: &str) -> String {
    format!(
        r#"{{"id":"{id}","rect":{{"x":1.0,"y":2.0,"w":30.0,"h":40.0}},"group":null,"order":1,"created":5,"changed":6,"content":{content}}}"#
    )
}

/// Version 2 file with one workspace and one template that hold these objects.
fn file(objects: &[String]) -> String {
    let objects = objects.join(",");
    let camera = r#"{"origin":{"x":0.0,"y":0.0},"zoom":1.0}"#;
    format!(
        r#"{{"version":2,"data":{{"active":0,"workspaces":[{{"id":"w","name":"w","camera":{camera},"sessions":[],"groups":[],"objects":[{objects}]}}],"templates":[{{"name":"t","sessions":[],"groups":[],"objects":[{objects}]}}]}}}}"#
    )
}

const ID: &str = "7d0c2f7e-1b52-4e0b-9d8e-000000000001";

/// Key order, number forms, spacing and escapes that a round trip through a JSON tree would change.
const FUTURE: &str = r#"{"zeta":1.50, "kind":"hologram",  "alpha":[1e2,123456789012345678901234567890],"deep":{"é":"\u00e9\/"}}"#;

#[test]
fn version_1_opens_without_objects_and_saves_as_version_2() {
    let dir = Dir::new();
    dir.write("workspaces.json", WORKSPACES);
    let doc = load(&dir);
    assert!(doc.workspaces.iter().all(|w| w.objects.is_empty()));
    save(&dir, &doc);

    let saved: Value = serde_json::from_str(&dir.read("workspaces.json")).unwrap();
    assert_eq!(saved["version"], 2);
    for at in ["/data/workspaces/0/objects", "/data/workspaces/1/objects", "/data/templates/0/objects"] {
        assert_eq!(saved.pointer(at), Some(&json!([])), "{at}");
    }
    assert_eq!(dir.read("workspaces.v1.json"), WORKSPACES);
    assert_eq!(load(&dir), doc);
}

#[test]
fn an_unknown_kind_survives_load_move_and_save_unchanged() {
    let dir = Dir::new();
    dir.write("workspaces.json", file(&[object(ID, FUTURE)]));
    let mut doc = load(&dir);
    let o = &mut doc.workspaces[0].objects[0];
    assert!(matches!(&o.content, Content::Unknown(raw) if raw.json() == FUTURE), "{o:?}");
    o.rect.x = 700.0;
    save(&dir, &doc);

    let saved = dir.read("workspaces.json");
    assert_eq!(saved.matches(FUTURE).count(), 2, "in the workspace and in the template: {saved}");
    let again = load(&dir);
    assert_eq!(again.workspaces[0].objects[0].rect.x, 700.0);
    assert_eq!(again, doc);
}

/// A later build may store a known kind in a form that this one cannot read, or a longer text.
#[test]
fn content_that_does_not_fit_its_kind_is_kept_and_does_not_damage_the_file() {
    let long = format!(r#"{{"kind":"text","text":"{}"}}"#, "x".repeat(MAX_TEXT + 1));
    for content in [r#"{"kind":"text","text":{"rich":true}}"#, r#"{"kind":7}"#, "null", long.as_str()] {
        let dir = Dir::new();
        dir.write("workspaces.json", file(&[object(ID, content)]));
        let doc = load(&dir);
        save(&dir, &doc);
        assert_eq!(load(&dir), doc);
        let Content::Unknown(raw) = &doc.workspaces[0].objects[0].content else { panic!("{content:.40}") };
        assert_eq!(raw.json(), content);
    }
}

#[test]
fn a_text_object_comes_back_as_it_was() {
    let dir = Dir::new();
    let mut doc = Document::default();
    let mut o = Object::new(text("ligne 1\n\"été\" 🚀"), Rect::new(-5.0, 6.5, 200.0, 100.0));
    o.order = -3;
    assert!(o.created > 1_700_000_000_000 && o.changed == o.created, "milliseconds since 1970");
    doc.workspaces[0].objects.push(o);
    save(&dir, &doc);
    assert_eq!(load(&dir), doc);
}

#[test]
fn a_note_between_two_terminals_is_still_between_them_after_a_restart() {
    let dir = Dir::new();
    let mut doc = Document::default();
    let w = &mut doc.workspaces[0];
    let rect = Rect::new(0.0, 0.0, 100.0, 100.0);
    let (below, above) =
        (Session::new("below", Kind::Cmd, None, rect), Session::new("above", Kind::Cmd, None, rect));
    let note = Object::new(text("note"), rect);
    let expected = [below.id.clone(), note.id.clone(), above.id.clone()];
    w.sessions.push(below);
    w.add_object(note);
    w.sessions.push(above);
    // Gives every session its place.
    w.lower(&expected[1]);
    w.lower(&expected[0]);
    save(&dir, &doc);
    let doc = load(&dir);
    assert_eq!(doc.workspaces[0].stack().iter().map(|i| i.id()).collect::<Vec<_>>(), expected);
}

#[test]
fn text_is_limited_to_64_kb_in_utf_8() {
    assert!(Text::new(&"é".repeat(32 * 1024)).is_some());
    assert!(Text::new(&"é".repeat(32 * 1024 + 1)).is_none());
}

#[test]
fn objects_with_a_bad_or_repeated_id_get_a_new_one() {
    let dir = Dir::new();
    let written = [object(ID, FUTURE), object(ID, FUTURE), object("../evil", FUTURE)];
    dir.write("workspaces.json", file(&written));
    let doc = load(&dir);
    let mut ids: Vec<_> = doc.workspaces[0].objects.iter().map(|o| o.id.as_str()).collect();
    assert_eq!((ids.len(), ids[0]), (3, ID), "nothing is dropped");
    assert!(ids.iter().all(|id| orbit::platform::is_uuid(id)));
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 3);
}

/// The other way round would lose a terminal because of a note.
#[test]
fn a_session_keeps_its_id_against_an_object() {
    let mut value: Value = serde_json::from_str(&file(&[object(ID, FUTURE)])).unwrap();
    let mut other = json!(Workspace::new("other"));
    let rect = json!({ "x": 0.0, "y": 0.0, "w": 10.0, "h": 10.0 });
    other["sessions"] = json!([{ "id": ID, "name": "s", "rect": rect }]);
    value["data"]["workspaces"].as_array_mut().unwrap().push(other);
    let dir = Dir::new();
    dir.write("workspaces.json", value.to_string());
    let doc = load(&dir);
    assert_eq!(doc.workspaces[1].sessions[0].id, ID);
    assert_ne!(doc.workspaces[0].objects[0].id, ID);
}

#[test]
fn closing_every_terminal_keeps_the_objects() {
    let dir = Dir::new();
    dir.write("workspaces.json", WORKSPACES);
    let mut doc = load(&dir);
    doc.active = 0;
    let w = &mut doc.workspaces[0];
    let mut o = Object::new(text("still here"), Rect::new(10.0, 10.0, 100.0, 100.0));
    o.group = Some(w.groups[0].id.clone());
    w.objects.push(o);
    let expected = w.objects.clone();
    save(&dir, &doc);

    let mut w = Window::open(&dir);
    let ids: Vec<_> = w.app.doc.current().sessions.iter().map(|s| s.id.clone()).collect();
    assert!(!ids.is_empty());
    w.app.select(ids);
    w.app.trigger(Action::CloseTerminal);
    w.step(vec![]);
    assert!(w.app.doc.current().sessions.is_empty());
    w.close();
    assert_eq!(load(&dir).workspaces[0].objects, expected);
}

#[test]
fn a_thousand_text_objects_load_in_under_50_ms_and_5_mb() {
    let dir = Dir::new();
    let mut doc = Document::default();
    for i in 0..1000 {
        let rect = Rect::new(f64::from(i) * 300.0, 0.0, 280.0, 200.0);
        doc.workspaces[0].objects.push(Object::new(text(&format!("{i:04} ").repeat(200)), rect));
    }
    save(&dir, &doc);
    let mut best = Duration::MAX;
    let mut kept = 0;
    for _ in 0..5 {
        let before = KEPT.get();
        let start = Instant::now();
        let loaded = persist::load::<Document>(&dir.0);
        best = best.min(start.elapsed());
        kept = KEPT.get() - before;
        assert!(matches!(loaded, Loaded::Ok(d) if d.workspaces[0].objects.len() == 1000));
    }
    println!("1000 text objects of 1000 bytes: {best:?}, {} KB kept", kept / 1024);
    assert!(best < Duration::from_millis(50), "{best:?}");
    assert!(kept < 5 * 1024 * 1024, "{kept} bytes");
}
