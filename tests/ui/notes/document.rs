//! Markdown documents.

use std::path::PathBuf;

use eframe::egui::{Event, Key, Modifiers, Pos2};
use orbit::objects::{Content, Document, Object, Text};

use super::{FREE, add, plain};
use crate::canvas::objects::{double_click, double_click_on, says};
use crate::{CTRL, Rect, Ui};

const SAMPLE: &str = include_str!("../../fixtures/sample.md");

fn place(ui: &mut Ui, doc: Document) -> String {
    let o = Object::new(Content::Document(doc), Rect::new(300.0, 100.0, 420.0, 600.0));
    let id = o.id.clone();
    ui.app.doc.current_mut().add_object(o);
    ui.settle();
    id
}

fn own(text: &str) -> Document {
    Document::Own { text: Text::new(text).unwrap() }
}

fn file(ui: &Ui, text: &str) -> PathBuf {
    let path = ui.dir.join("plan.md");
    std::fs::write(&path, text).unwrap();
    path
}

fn shows(ui: &Ui, what: &str) -> bool {
    !ui.texts(what).is_empty()
}

fn ctrl_click(ui: &mut Ui, at: Pos2) {
    ui.frame(vec![Event::ModifiersChanged(CTRL)]);
    ui.modifiers = CTRL;
    ui.click(at);
    ui.modifiers = Modifiers::NONE;
    ui.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    ui.settle();
}

#[test]
fn a_document_is_written_in_markdown_and_read_as_a_page() {
    let mut ui = Ui::new();
    add(&mut ui, plain("there"), Rect::new(20.0, 800.0, 100.0, 60.0));
    double_click(&mut ui, FREE);
    ui.settle();
    ui.click_text("Document");
    let id = ui.app.edited().expect("a document to write").to_owned();
    ui.text("# Handoff\n\nSome **words**");
    assert_eq!(says(&ui, &id), "# Handoff\n\nSome **words**");
    ui.key(Key::Escape, Modifiers::NONE);
    ui.settle();
    assert!(shows(&ui, "Handoff") && shows(&ui, "Some words"));
    assert!(!shows(&ui, "# Handoff") && !shows(&ui, "**"));
    double_click_on(&mut ui, &id);
    assert_eq!(ui.app.edited(), Some(id.as_str()));
}

#[test]
fn every_element_shows_and_html_stays_text() {
    let mut ui = Ui::new();
    place(&mut ui, own(SAMPLE));
    for what in [
        "Release plan",
        "version two",
        "specification",
        "Renderer",
        "A quote",
        "fn main() {}",
        "Images",
        "Image: logo",
        "<script>alert(1)</script>",
        "<b>HTML</b>",
    ] {
        assert!(shows(&ui, what), "{what}");
    }
}

#[test]
fn a_linked_file_is_shown_and_never_written() {
    let mut ui = Ui::new();
    let path = file(&ui, "# From disk");
    let id = place(&mut ui, Document::File { file: path.clone() });
    ui.wait_text("From disk");
    double_click_on(&mut ui, &id);
    ui.text("x");
    assert_eq!(ui.app.edited(), None);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "# From disk");

    std::fs::write(&path, "# Changed").unwrap();
    ui.menu_at(ui.at(&id, 0.5, 0.5));
    ui.click_text("Reload the file");
    ui.wait_text("Changed");

    std::fs::remove_file(&path).unwrap();
    ui.menu_at(ui.at(&id, 0.5, 0.5));
    ui.click_text("Reload the file");
    ui.wait_text("The file was not found");
}

#[test]
fn a_link_opens_only_with_ctrl() {
    let mut ui = Ui::new();
    ui.app.test_links = Some(Vec::new());
    place(&mut ui, own("[spec](https://example.com/spec)\n\n[run](file:///C:/x.exe)"));
    let spec = ui.texts("spec")[0];
    ui.click(spec);
    assert_eq!(ui.app.test_links, Some(vec![]));
    ctrl_click(&mut ui, spec);
    assert_eq!(ui.app.test_links, Some(vec!["https://example.com/spec".to_owned()]));
    let run = ui.texts("run")[0];
    ctrl_click(&mut ui, run);
    ui.wait_text("Only web links can be opened");
    assert_eq!(ui.app.test_links.as_ref().map(Vec::len), Some(1));
}

#[test]
fn a_large_file_is_read_aside_and_only_what_is_in_view_is_laid_out() {
    let mut ui = Ui::new();
    let mut text = String::from("# Start\n\n");
    for n in 0..20_000 {
        text.push_str(&format!("Line {n} of a long document, with some words.\n\n"));
    }
    assert!(text.len() > 900_000);
    let path = file(&ui, &text);
    let o =
        Object::new(Content::Document(Document::File { file: path }), Rect::new(300.0, 100.0, 420.0, 600.0));
    let id = o.id.clone();
    ui.app.doc.current_mut().add_object(o);
    ui.frame(vec![]);
    assert!(shows(&ui, "Reading"), "the first frame does not wait for the file");
    ui.wait_text("Start");
    assert!(!shows(&ui, "Line 500 "));

    // The wheel scrolls the selected document, and the canvas stays where it is.
    let p = ui.at(&id, 0.5, 0.5);
    ui.click(p);
    let camera = ui.app.doc.current().camera;
    for _ in 0..10 {
        ui.wheel(p, -1.0, Modifiers::NONE);
    }
    assert_eq!(ui.app.doc.current().camera, camera);
    assert!(!shows(&ui, "Start") && shows(&ui, "Line 1"));
    for _ in 0..40 {
        ui.wheel(p, 1.0, Modifiers::NONE);
    }
    assert!(shows(&ui, "Start"), "not above the beginning");
}

#[test]
fn a_paste_never_chooses_which_file_is_read() {
    let mut ui = Ui::new();
    let path = file(&ui, "# Mine");
    let paste = |ui: &mut Ui, file: &PathBuf| {
        let doc = Content::Document(Document::File { file: file.clone() });
        let o = Object::new(doc, Rect::new(0.0, 0.0, 300.0, 200.0));
        ui.app.test_clipboard = orbit::objects::clip::encode([&o].into_iter());
        ui.key(Key::V, CTRL);
    };
    // Any program can write such a text there.
    let secret = ui.dir.join("secret.env");
    paste(&mut ui, &secret);
    assert!(ui.app.doc.current().objects.is_empty());
    ui.wait_text("Linked files cannot be pasted");
    // One that is already on a canvas can be copied.
    place(&mut ui, Document::File { file: path.clone() });
    paste(&mut ui, &path);
    assert_eq!(ui.app.doc.current().objects.len(), 2);
}

#[test]
fn the_wheel_stops_where_the_page_ends() {
    let mut ui = Ui::new();
    let short = place(&mut ui, own("# Top\n\nlast"));
    let p = ui.at(&short, 0.5, 0.5);
    ui.click(p);
    let before = ui.texts("Top");
    ui.wheel(p, -5.0, Modifiers::NONE);
    assert_eq!(ui.texts("Top"), before, "all of it shows already");

    let mut ui = Ui::new();
    let lines: String = (0..100).map(|n| format!("row {n}.\n\n")).collect();
    let long = place(&mut ui, own(&lines));
    let p = ui.at(&long, 0.5, 0.5);
    ui.click(p);
    for _ in 0..80 {
        ui.wheel(p, -3.0, Modifiers::NONE);
    }
    let bottom = ui.at(&long, 0.5, 1.0).y;
    let last = ui.texts("row 99.")[0].y;
    assert!(bottom - last < 60.0, "the last line stays at the bottom: {}", bottom - last);
}
