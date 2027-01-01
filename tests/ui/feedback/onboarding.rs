//! The first screen: what was found of Claude Code, three ways to start, and the gestures shown once.

use std::path::{Path, PathBuf};

use eframe::App as _;
use eframe::egui::{Key, Modifiers, vec2};
use orbit::model::{Document, Kind};
use orbit::persist;
use orbit::settings::Action;

use super::super::canvas::objects::note;
use super::super::{CTRL, Ui, fixture, tool};

const FIRST: &str = "Open your first terminal";
const GESTURES: [&str; 3] = ["Move around", "Zoom at the pointer", "Move a terminal"];
const SHOW_AGAIN: &str = "Show the first gestures";

/// Names this program as Claude Code in the settings of a folder.
fn name_claude(dir: &Path, claude: &Path) {
    let settings =
        serde_json::json!({ "version": 1, "data": { "claude_path": claude, "reduced_motion": true }});
    std::fs::write(dir.join("settings.json"), settings.to_string()).unwrap();
}

fn without_claude() -> Ui {
    let dir = Ui::folder();
    name_claude(&dir, &dir.join("nowhere.exe"));
    let mut ui = Ui::open(dir);
    ui.wait_text("Claude Code was not found");
    ui
}

/// Claude Code is a program that answers `--version` with this line, after this command.
fn claude_that_says(before: &str, line: &str) -> Ui {
    let dir = Ui::folder();
    let file = dir.join("claude.cmd");
    std::fs::write(&file, format!("@echo off\r\n{before}\r\necho {line}\r\n")).unwrap();
    name_claude(&dir, &file);
    Ui::open(dir)
}

/// The next start of Orbit in the same folder.
fn again(mut ui: Ui) -> Ui {
    let dir = ui.dir.clone();
    ui.app.on_exit(None);
    ui.dir = dir.join("nothing");
    let mut ui = Ui::open(dir);
    ui.settle();
    ui
}

/// Someone who has used Orbit before and has an empty workspace.
fn known_user() -> Ui {
    let dir = Ui::folder();
    std::fs::write(dir.join("workspaces.json"), persist::encode(&Document::default()).unwrap()).unwrap();
    let mut ui = Ui::open(dir);
    ui.settle();
    ui
}

fn shows_gestures(ui: &Ui) -> bool {
    let seen = GESTURES.map(|g| ui.texts(g).len());
    assert!(seen == [0; 3] || seen == [1; 3], "{seen:?}");
    seen == [1; 3]
}

#[test]
fn a_found_claude_is_named_with_its_version_beside_three_starts() {
    let mut ui = Ui::new();
    ui.wait_text("Claude Code 2.1.356 found");
    assert_eq!(ui.texts(FIRST).len(), 1);
    for start in ["Claude session", "Several sessions"] {
        assert_eq!(ui.texts(start).len(), 1, "{start}");
    }
    ui.click_text("Several sessions");
    assert_eq!(ui.texts("Prepare several terminals").len(), 1);
}

#[test]
fn the_first_frame_does_not_wait_for_the_version() {
    // About two seconds.
    let mut ui = claude_that_says("ping -n 3 127.0.0.1 >nul", "2.1.356");
    ui.frame(vec![]);
    assert_eq!(ui.texts(FIRST).len(), 1);
    assert_eq!(ui.texts("Looking for Claude Code").len(), 1);
    ui.wait_text("Claude Code 2.1.356 found");
}

#[test]
fn an_old_claude_says_how_to_update_and_can_be_checked_again() {
    let mut ui = claude_that_says("", "2.1.100");
    ui.wait_text("Claude Code 2.1.100 is too old");
    std::fs::write(ui.dir.join("claude.cmd"), "@echo 2.1.356\r\n").unwrap();
    ui.click_text("Check again");
    ui.wait_text("Claude Code 2.1.356 found");
    assert!(ui.texts("Check again").is_empty());
}

#[test]
fn a_claude_without_a_version_is_not_called_old() {
    let mut ui = claude_that_says("", "hello");
    ui.wait_text("did not tell its version");
    assert!(ui.texts("too old").is_empty());
    assert_eq!(ui.texts("Check again").len(), 1);
}

#[test]
fn without_claude_plain_terminals_work_and_its_place_can_be_set() {
    let mut ui = without_claude();
    ui.app.settings.default_kind = tool(&["raw"]);
    ui.click_text("Claude session");
    assert!(!ui.app.dialog_open(), "it cannot start");

    ui.click_text("Set its location");
    assert_eq!(ui.texts("Location").len(), 1);
    ui.key(Key::Escape, Modifiers::NONE);

    ui.click_text("Plain terminal");
    ui.click_text("Open");
    let s = &ui.app.doc.current().sessions[0];
    assert_eq!(s.cwd, std::env::var_os("USERPROFILE").map(PathBuf::from), "without a folder of its own");
    let id = s.id.clone();
    ui.wait(&id, "raw ready");
}

#[test]
fn the_location_that_was_typed_is_used_without_another_click() {
    let mut ui = without_claude();
    // 1366x768 at 150%, where the field is far down the page.
    ui.size = vec2(911.0, 512.0);
    ui.click_text("Set its location");
    assert_eq!(ui.texts("Location").len(), 1, "in view");
    // The field has the keyboard.
    ui.key(Key::A, CTRL);
    ui.text(&fixture());
    ui.click_text("Done");
    ui.wait_text("Claude Code 2.1.356 found");
}

#[test]
fn several_plain_terminals_need_no_folder_either() {
    let mut ui = without_claude();
    ui.app.settings.default_kind = tool(&["raw"]);
    ui.click_text("Several sessions");
    assert!(ui.texts("Choose a folder").is_empty());
    ui.key(Key::Enter, CTRL);
    ui.until("the terminal", |a| !a.doc.current().sessions.is_empty());
    let s = &ui.app.doc.current().sessions[0];
    assert_eq!(s.cwd, std::env::var_os("USERPROFILE").map(PathBuf::from));
    let id = s.id.clone();
    ui.wait(&id, "raw ready");
}

#[test]
fn a_terminal_without_a_folder_gets_the_name_that_was_suggested() {
    let mut ui = Ui::new();
    ui.app.settings.default_kind = Kind::PowerShell;
    ui.show(Action::NewShell);
    assert_eq!(ui.texts("PowerShell").len(), 2, "the type and the name");
    // Its program, which would be the name, is not known yet.
    let before = ui.texts("Terminal").len();
    ui.click_text("Other");
    assert_eq!(ui.texts("Terminal").len(), before + 1);
}

#[test]
fn a_new_user_reaches_a_claude_session_in_two_clicks_and_a_folder() {
    let mut ui = Ui::new();
    ui.wait_text("found");
    ui.click_text("Claude session");
    ui.click_text("Open");
    assert_eq!(ui.texts("Choose a folder").len(), 1, "no folder is suggested, and it is asked for");
    assert!(ui.app.doc.current().is_empty());

    // From the name to the folder. Typed here, because the window of Windows cannot be driven.
    let dir = ui.dir.clone();
    ui.key(Key::Tab, Modifiers::NONE);
    ui.text(&dir.display().to_string());
    ui.click_text("Open");
    let s = &ui.app.doc.current().sessions[0];
    assert_eq!((&s.kind, s.cwd.as_ref()), (&Kind::Claude, Some(&dir)));
    let id = s.id.clone();
    ui.until("the session to run", |a| a.terminal(&id).is_some_and(|t| t.pty().is_running()));
}

#[test]
fn a_folder_is_suggested_from_the_recent_ones_then_the_favorites() {
    let mut ui = Ui::new();
    let (favorite, recent) = (ui.dir.join("favorite"), ui.dir.join("recent"));
    ui.app.settings.favorites = vec![favorite.clone()];
    let suggested = |ui: &mut Ui| {
        ui.show(Action::NewClaude);
        // A field shows only the end of a path that is too long for it.
        let found = [r"\favorite", r"\recent"].map(|end| !ui.texts(end).is_empty());
        ui.key(Key::Escape, Modifiers::NONE);
        found
    };
    assert_eq!(suggested(&mut ui), [true, false]);
    let place = orbit::geometry::Rect::new(100.0, 100.0, 400.0, 300.0);
    ui.place("old", Kind::Cmd, Some(recent.clone()), place);
    ui.app.doc.workspaces.push(orbit::model::Workspace::new("Other"));
    ui.app.doc.active = 1;
    assert_eq!(suggested(&mut ui), [false, true]);
}

#[test]
fn someone_who_knows_orbit_gets_no_first_screen() {
    let mut ui = known_user();
    ui.wait_text("found");
    assert!(ui.texts(FIRST).is_empty());
    assert!(!shows_gestures(&ui));
    assert_eq!(ui.texts("Claude session").len(), 1, "the starts stay");
}

#[test]
fn the_gestures_are_shown_until_something_is_on_the_canvas_and_never_again() {
    let mut ui = Ui::new();
    ui.settle();
    assert!(shows_gestures(&ui));
    let id = note(&mut ui, "a", 200.0, 100.0);
    ui.settle();
    assert!(!shows_gestures(&ui));
    ui.app.select(vec![id]);
    ui.app.trigger(Action::CloseTerminal);
    ui.settle();
    assert!(ui.app.doc.current().is_empty());
    assert!(!shows_gestures(&ui), "after the first object is gone");
}

#[test]
fn the_gestures_do_not_come_back_at_the_next_start() {
    let mut ui = Ui::new();
    ui.settle();
    assert!(shows_gestures(&ui));
    assert!(!shows_gestures(&again(ui)));
}

#[test]
fn settings_show_the_gestures_again_until_they_are_dismissed() {
    let mut ui = known_user();
    for on_canvas in [false, true] {
        if on_canvas {
            note(&mut ui, "a", 200.0, 100.0);
        }
        // The second time they are there already.
        for time in 1..=2 {
            ui.show(Action::Settings);
            ui.click_text("Shortcuts");
            let list = ui.window().center();
            ui.wheel(list, -200.0, Modifiers::NONE);
            ui.click_text(SHOW_AGAIN);
            assert!(!ui.app.dialog_open(), "the settings would cover them, time {time}");
            assert!(shows_gestures(&ui), "{on_canvas}");
        }
        ui.show(Action::Settings);
        ui.key(Key::Escape, Modifiers::NONE);
        assert!(shows_gestures(&ui), "nobody dismissed them");
        ui.click_text("Got it");
        assert!(!shows_gestures(&ui));
    }
}

#[test]
fn the_first_screen_fits_the_smallest_window() {
    let mut old = claude_that_says("", "2.1.100");
    old.wait_text("too old");
    for mut ui in [without_claude(), old] {
        ui.size = vec2(640.0, 420.0);
        ui.settle();
        let screen = ui.bar("empty");
        for bar in ["identity", "tools", "toolbar"] {
            assert!(!screen.intersects(ui.bar(bar)), "{bar}: {screen:?}");
        }
        assert!(ui.window().contains_rect(screen), "{screen:?}");
        assert!(shows_gestures(&ui));
    }
}
