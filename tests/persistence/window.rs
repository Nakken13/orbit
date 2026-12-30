use std::time::{Duration, Instant};

use eframe::App as _;
use eframe::egui::{self, Event, Key, Modifiers, Pos2, vec2};
use orbit::app::App;
use orbit::app::status::Kind as Status;
use orbit::settings::Action;
use serde_json::json;

use super::{Dir, SETTINGS, WORKSPACES, lock};

/// The real application on a data directory, without a window.
pub struct Window<'a> {
    ctx: egui::Context,
    pub app: App,
    frame: eframe::Frame,
    dir: &'a Dir,
}

impl<'a> Window<'a> {
    pub fn open(dir: &'a Dir) -> Self {
        if !dir.path("settings.json").exists() {
            // Keeps Orbit from looking for the real Claude Code.
            let data = json!({ "claude_path": env!("CARGO_BIN_EXE_orbit-fixture"),
                "notify_actions": false, "notify_finished": false });
            dir.write("settings.json", json!({ "version": 1, "data": data }).to_string());
        }
        let ctx = egui::Context::default();
        let mut app = App::with_dir(&ctx, dir.0.clone());
        app.test_clipboard = Some(String::new());
        let mut w = Self { ctx, app, frame: eframe::Frame::_new_kittest(), dir };
        w.step(vec![]);
        w
    }

    pub fn step(&mut self, events: Vec<Event>) {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 1000.0))),
            focused: true,
            events,
            ..Default::default()
        };
        self.app.raw_input_hook(&self.ctx, &mut input);
        let (app, frame) = (&mut self.app, &mut self.frame);
        let mut output = self.ctx.run_ui(input, |ui| app.ui(ui, frame));
        output.textures_delta.clear();
    }

    fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            let modifiers = Modifiers::NONE;
            self.step(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }]);
        }
        self.step(vec![]);
    }

    pub fn close(mut self) {
        self.app.on_exit(None);
    }

    fn until_file(&mut self, what: &str, f: impl Fn(&Dir) -> bool) {
        let start = Instant::now();
        while !f(self.dir) {
            assert!(start.elapsed() < Duration::from_secs(10), "timed out: {what}");
            std::thread::sleep(Duration::from_millis(20));
            self.step(vec![]);
        }
    }
}

fn damaged() -> Dir {
    let dir = Dir::new();
    dir.write("workspaces.json", "{ cut");
    dir.write("workspaces.bak1.json", WORKSPACES);
    dir
}

#[test]
fn a_version_1_folder_opens_and_closes_with_everything_it_holds() {
    let dir = Dir::new();
    dir.write("workspaces.json", WORKSPACES);
    let w = Window::open(&dir);
    assert_eq!(w.app.doc.current().name, "Client");
    assert!(w.app.notices().is_empty() && !w.app.dialog_open());
    w.close();
    let read = |t: &str| serde_json::from_str::<serde_json::Value>(t).unwrap();
    let mut expected = read(WORKSPACES);
    expected["version"] = json!(2);
    for list in ["workspaces", "templates"] {
        for w in expected["data"][list].as_array_mut().unwrap() {
            w["objects"] = json!([]);
        }
    }
    assert_eq!(read(&dir.read("workspaces.json")), expected);
    assert_eq!(dir.read("workspaces.v1.json"), WORKSPACES);
}

#[test]
fn restoring_a_backup_brings_the_workspaces_back() {
    let dir = damaged();
    let mut w = Window::open(&dir);
    assert!(w.app.dialog_open());
    // Neither Escape nor a stray Enter answers the question.
    w.key(Key::Escape);
    w.key(Key::Enter);
    assert!(w.app.dialog_open());
    w.key(Key::Tab);
    w.key(Key::Enter);
    assert!(!w.app.dialog_open());
    assert_eq!(w.app.doc.current().name, "Client");
    w.until_file("the restored file", |d| d.read("workspaces.json").contains("Client"));
    assert_eq!(dir.read_starting("workspaces.corrupt-").as_deref(), Some("{ cut"));
    w.close();
}

#[test]
fn starting_empty_keeps_the_damaged_file_and_the_backup() {
    let dir = damaged();
    let mut w = Window::open(&dir);
    w.key(Key::Tab);
    w.key(Key::Tab);
    w.key(Key::Enter);
    assert!(!w.app.dialog_open());
    assert_eq!(w.app.doc.current().name, "Personal");
    w.close();
    assert_eq!(dir.read_starting("workspaces.corrupt-").as_deref(), Some("{ cut"));
    assert_eq!(dir.read_starting("workspaces.kept-").as_deref(), Some(WORKSPACES), "not rotated out");
    assert!(dir.read("workspaces.json").contains("Personal"));
}

#[test]
fn leaving_without_an_answer_asks_again() {
    let dir = damaged();
    Window::open(&dir).close();
    assert_eq!(dir.read("workspaces.json"), "{ cut");
    assert!(dir.read_starting("workspaces.corrupt-").is_none());
    let w = Window::open(&dir);
    assert!(w.app.dialog_open());
    w.close();
}

#[test]
fn an_unreadable_file_is_named_and_survives_the_session() {
    let dir = Dir::new();
    dir.write("workspaces.json", WORKSPACES);
    let held = lock(&dir.path("workspaces.json"));
    let mut w = Window::open(&dir);
    assert!(w.app.notices().iter().any(|n| n.contains("workspaces.json")), "{:?}", w.app.notices());
    // Readable again: what is in memory was still never this file.
    drop(held);
    w.app.doc.current_mut().name = "Empty".into();
    w.step(vec![]);
    w.close();
    assert_eq!(dir.read("workspaces.json"), WORKSPACES);
}

/// Dragging a slider saves in every frame, and each try waits for the program holding the file.
#[test]
fn saves_of_a_locked_file_do_not_pile_up() {
    let dir = Dir::new();
    let mut w = Window::open(&dir);
    let held = lock(&dir.path("settings.json"));
    for _ in 0..41 {
        w.app.trigger(Action::Minimap);
    }
    w.step(vec![]);
    let start = Instant::now();
    w.close();
    assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
    drop(held);
}

/// Without settings Orbit looks for Claude Code by itself, so these tests run where there is none.
fn without_claude(test: &str) {
    let empty = Dir::new();
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("window::{test}"), "--ignored"])
        .env("PATH", "")
        .env("USERPROFILE", &empty.0)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && text.contains("1 passed"), "{text}");
}

#[test]
fn problems_with_both_files_are_both_handled() {
    without_claude("both_damaged");
    without_claude("both_damaged_with_backups");
    without_claude("newer_settings_and_a_damaged_document");
}

#[test]
#[ignore = "started by problems_with_both_files_are_both_handled"]
fn both_damaged() {
    let dir = Dir::new();
    dir.write("workspaces.json", "{ cut");
    dir.write("settings.json", "{ cut too");
    let w = Window::open(&dir);
    let told = w.app.notices().join("\n");
    assert!(told.contains("workspaces.corrupt-") && told.contains("settings.corrupt-"), "{told}");
    w.close();
}

#[test]
#[ignore = "started by problems_with_both_files_are_both_handled"]
fn both_damaged_with_backups() {
    let dir = damaged();
    dir.write("settings.json", "{ cut too");
    dir.write("settings.bak1.json", SETTINGS);
    let mut w = Window::open(&dir);
    for _ in 0..2 {
        assert!(w.app.dialog_open());
        w.key(Key::Tab);
        w.key(Key::Enter);
    }
    assert!(!w.app.dialog_open());
    assert_eq!(w.app.settings.favorites.len(), 2);
    assert_eq!(w.app.doc.current().name, "Client");
    // These settings reopen every session, once a thread has looked for its folder.
    let start = Instant::now();
    while w.app.status(&w.app.doc.current().sessions[0]).kind == Status::Stopped {
        assert!(start.elapsed() < Duration::from_secs(10), "{:?}", w.app.launches());
        std::thread::sleep(Duration::from_millis(10));
        w.step(vec![]);
    }
    w.close();
    assert!(dir.read("settings.json").contains("Cascadia Mono"));
    assert!(dir.read("workspaces.json").contains("Client"));
}

/// Nothing is written beside files of a newer Orbit, even after an answer.
#[test]
#[ignore = "started by problems_with_both_files_are_both_handled"]
fn newer_settings_and_a_damaged_document() {
    let dir = damaged();
    dir.write("settings.json", json!({ "version": 9, "data": {} }).to_string());
    let mut w = Window::open(&dir);
    w.key(Key::Tab);
    w.key(Key::Enter);
    assert_eq!(w.app.doc.current().name, "Client");
    assert!(w.app.notices().iter().any(|n| n.contains("newer Orbit")), "{:?}", w.app.notices());
    w.close();
    assert_eq!(dir.read("workspaces.json"), "{ cut");
    assert!(dir.read_starting("workspaces.corrupt-").is_none());
}
