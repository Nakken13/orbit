//! Code snippets, web links and references to files and folders.

use std::path::{Path, PathBuf};

use eframe::egui::{Key, Modifiers};
use orbit::model::Template;
use orbit::objects::{Content, Link, Object, Snippet, Text};

use super::{FREE, choose};
use crate::canvas::objects::{double_click, double_click_on, says};
use crate::{CTRL, Rect, Ui};

fn text(t: &str) -> Text {
    Text::new(t).unwrap()
}

fn place(ui: &mut Ui, content: Content) -> String {
    let o = Object::new(content, Rect::new(300.0, 100.0, 360.0, 200.0));
    let id = o.id.clone();
    ui.app.doc.current_mut().add_object(o);
    ui.app.test_links = Some(Vec::new());
    ui.settle();
    id
}

fn web(title: &str, url: &str) -> Content {
    Content::Link(Link::Web { title: text(title), url: text(url) })
}

fn file(path: &Path) -> Content {
    Content::Link(Link::File { path: path.into() })
}

fn snippet(code: &str, language: &str) -> Content {
    Content::Snippet(Snippet { code: text(code), language: language.into() })
}

fn content(ui: &Ui, id: &str) -> Content {
    ui.app.doc.current().object(id).unwrap().content.clone()
}

fn opened(ui: &Ui) -> Vec<String> {
    ui.app.test_links.clone().unwrap()
}

/// Chooses an entry of the menu of an object.
fn entry(ui: &mut Ui, id: &str, what: &str) {
    ui.menu_at(ui.at(id, 0.5, 0.5));
    ui.click_text(what);
}

fn wait_opened(ui: &mut Ui, what: String) {
    let wanted = what.clone();
    ui.until_drawn(&what, move |ui| opened(ui).contains(&wanted));
}

fn made(ui: &mut Ui, offer: &str) -> String {
    double_click(ui, FREE);
    ui.settle();
    ui.click_text(offer);
    ui.app.edited().expect("something to write").to_owned()
}

#[test]
fn a_snippet_is_written_labelled_and_copied() {
    let mut ui = Ui::new();
    let id = made(&mut ui, "Code snippet");
    ui.text("fn main() {\n    run();\n}");
    ui.key(Key::Escape, Modifiers::NONE);
    ui.settle();
    assert_eq!(says(&ui, &id), "fn main() {\n    run();\n}");
    choose(&mut ui, &id, "Language", "Rust");
    assert_eq!(content(&ui, &id), snippet("fn main() {\n    run();\n}", "Rust"));
    ui.wait_text("Rust");
    entry(&mut ui, &id, "Copy code");
    assert_eq!(ui.app.test_clipboard.as_deref(), Some("fn main() {\n    run();\n}"));
}

#[test]
fn a_link_is_typed_as_a_title_and_an_address() {
    let mut ui = Ui::new();
    let id = made(&mut ui, "Web link");
    ui.text("Dev server\nlocalhost:3000/admin");
    ui.key(Key::Escape, Modifiers::NONE);
    ui.settle();
    assert_eq!(content(&ui, &id), web("Dev server", "localhost:3000/admin"));
    double_click_on(&mut ui, &id);
    assert_eq!(ui.app.edited(), Some(id.as_str()));
}

#[test]
fn only_web_addresses_open_in_the_browser() {
    for (url, goes) in [
        ("https://example.com/spec", Some("https://example.com/spec")),
        ("localhost:3000", Some("http://localhost:3000")),
        ("127.0.0.1:8080/a", Some("http://127.0.0.1:8080/a")),
        ("file:///C:/x.exe", None),
        (r"C:\x.exe", None),
        ("localhost.example.com", None),
    ] {
        let mut ui = Ui::new();
        let id = place(&mut ui, web("There", url));
        entry(&mut ui, &id, "Open link");
        assert_eq!(opened(&ui), goes.into_iter().map(String::from).collect::<Vec<_>>(), "{url}");
        if goes.is_none() {
            ui.wait_text("Only web links can be opened");
        }
    }
}

#[test]
fn a_file_opens_and_an_executable_is_only_shown() {
    let mut ui = Ui::new();
    for (name, what) in [("plan.txt", "open"), ("setup.exe", "show"), ("run.ps1", "show"), ("any", "show")] {
        let path = ui.dir.join(name);
        std::fs::write(&path, "x").unwrap();
        let id = place(&mut ui, file(&path));
        entry(&mut ui, &id, "Open");
        wait_opened(&mut ui, format!("{what} {}", path.display()));
        entry(&mut ui, &id, "Show in folder");
        wait_opened(&mut ui, format!("show {}", path.display()));
        entry(&mut ui, &id, "Copy path");
        assert_eq!(ui.app.test_clipboard, Some(path.display().to_string()));
        ui.app.doc.current_mut().objects.retain(|o| o.id != id);
    }
    let folder = ui.dir.clone();
    let id = place(&mut ui, file(&folder));
    entry(&mut ui, &id, "Open");
    wait_opened(&mut ui, format!("folder {}", folder.display()));
}

#[test]
fn a_missing_file_is_said_and_another_place_can_be_chosen() {
    let mut ui = Ui::new();
    let gone = ui.dir.join("gone.txt");
    let id = place(&mut ui, file(&gone));
    ui.wait_text("Not found");
    entry(&mut ui, &id, "Open");
    ui.wait_text("The file was not found");
    assert!(opened(&ui).is_empty());

    // What the file dialog sends back.
    let new = ui.dir.join("moved.txt");
    std::fs::write(&new, "x").unwrap();
    ui.app.point_reference(&id, new.clone());
    ui.settle();
    assert_eq!(content(&ui, &id), file(&new));
    ui.until_drawn("the file to be found", |ui| {
        ui.texts("Not found").is_empty() && ui.texts("Checking").is_empty()
    });
    ui.key(Key::Z, CTRL);
    assert_eq!(content(&ui, &id), file(&gone), "one step to undo");
}

#[test]
fn a_network_path_is_never_checked() {
    let mut ui = Ui::new();
    place(&mut ui, file(Path::new(r"\\server\share\a.txt")));
    ui.wait_text("Network path, not checked");
}

#[test]
fn all_three_stay_in_a_template_and_a_file_never_travels() {
    let mut ui = Ui::new();
    let path = PathBuf::from(r"C:\orbit-test\plan.txt");
    for c in [snippet("ls", "Shell"), web("Spec", "https://example.com"), file(&path)] {
        place(&mut ui, c);
    }
    let w = ui.app.doc.current().clone();
    let kept = Template::capture("t", &w);
    let again = kept.instantiate();
    let all = |w: &orbit::model::Workspace| -> Vec<Content> {
        w.objects.iter().map(|o| o.content.clone()).collect()
    };
    assert_eq!(all(&again), all(&w));
    let shared = Template::import(&kept.export().unwrap()).unwrap();
    assert_eq!(shared.template.objects.len(), 2);
    assert!(!kept.export().unwrap().contains("orbit-test"));
}

#[test]
fn an_address_alone_is_the_address() {
    let mut ui = Ui::new();
    let id = made(&mut ui, "Web link");
    ui.text("localhost:3000");
    ui.key(Key::Escape, Modifiers::NONE);
    ui.settle();
    assert_eq!(content(&ui, &id), web("", "localhost:3000"));
}

#[test]
fn what_comes_from_outside_is_limited_and_names_no_file() {
    let mut ui = Ui::new();
    let w = |c: Content| {
        let o = Object::new(c, Rect::new(0.0, 0.0, 300.0, 200.0));
        orbit::objects::clip::encode([&o].into_iter()).unwrap()
    };
    // A label longer than any that Orbit gives is not read as a label.
    ui.app.test_clipboard = Some(w(snippet("ls", &"x".repeat(100_000))));
    ui.key(Key::V, CTRL);
    assert!(ui.app.doc.current().objects.is_empty());
    ui.app.test_clipboard = Some(w(file(Path::new(r"C:\orbit-test\a.txt"))));
    ui.key(Key::V, CTRL);
    assert!(ui.app.doc.current().objects.is_empty());
    ui.wait_text("Linked files cannot be pasted");

    place(&mut ui, web("a\u{202e}b", "https://example.com/\u{202e}"));
    let kept = Template::capture("t", ui.app.doc.current());
    let read = Template::import(&kept.export().unwrap()).unwrap();
    assert_eq!(read.template.objects[0].content, web("ab", "https://example.com/"));
}
