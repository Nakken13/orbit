//! Who receives keys, and the clipboard.

use std::time::Duration;

use eframe::egui::{Key, Modifiers, PointerButton, pos2};
use orbit::app::{HEADER, PAD};
use orbit::settings::{Action, Shortcut};

use super::{CTRL, CTRL_SHIFT, Ui};

#[test]
fn keys_reach_only_the_active_terminal() {
    let mut ui = Ui::new();
    let a = ui.add("a", &["echo", "A"], 100.0);
    let b = ui.add("b", &["echo", "B"], 600.0);
    ui.wait(&a, "echo A ready");
    ui.wait(&b, "echo B ready");
    ui.click(ui.at(&a, 0.5, 0.6));
    ui.text("one");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&a, "[A] one");
    ui.click(ui.at(&b, 0.5, 0.6));
    ui.text("two");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&b, "[B] two");
    assert!(!ui.screen(&a).contains("two") && !ui.screen(&b).contains("one"));
    // The empty canvas owns no terminal.
    ui.click(pos2(1300.0, 800.0));
    ui.text("lost");
    ui.key(Key::Enter, Modifiers::NONE);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!ui.screen(&a).contains("lost") && !ui.screen(&b).contains("lost"));
}

#[test]
fn control_keys_reach_programs_and_shortcuts_do_not() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.click(ui.at(&id, 0.5, 0.6));
    for (k, m, expect) in [
        (Key::C, CTRL, "<03>"),
        (Key::D, CTRL, "<04>"),
        (Key::R, CTRL, "<12>"),
        (Key::L, CTRL, "<0c>"),
        (Key::Escape, Modifiers::NONE, "<1b>"),
        (Key::Tab, Modifiers::NONE, "<09>"),
        (Key::ArrowUp, Modifiers::NONE, "<1b><5b><41>"),
    ] {
        ui.key(k, m);
        ui.wait(&id, expect);
    }
    let before = ui.screen(&id);
    ui.key(Key::K, CTRL_SHIFT);
    assert!(ui.app.dialog_open(), "the palette opens from inside a terminal");
    ui.text("zz");
    ui.key(Key::Escape, Modifiers::NONE);
    assert!(!ui.app.dialog_open());
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(ui.screen(&id), before, "keys typed in a dialog never leak into the terminal");
}

#[test]
fn selection_copies_and_ctrl_c_then_interrupts() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    let r = ui.rect(&id);
    let y = (r.y + HEADER + PAD) as f32 + 8.0;
    let x = (r.x + PAD) as f32;
    ui.drag(pos2(x + 1.0, y), pos2(x + 8.0 * 3.0 - 1.0, y), PointerButton::Primary);
    ui.key(Key::C, CTRL);
    assert_eq!(ui.app.test_clipboard.as_deref(), Some("raw"));
    assert!(!ui.screen(&id).contains("<03>"));
    ui.key(Key::C, CTRL);
    ui.wait(&id, "<03>");
}

#[test]
fn risky_paste_asks_first() {
    let mut ui = Ui::new();
    let id = ui.add("echo", &["echo", "E"], 100.0);
    ui.wait(&id, "echo E ready");
    ui.click(ui.at(&id, 0.5, 0.6));
    ui.app.test_clipboard = Some("safe\n".into());
    ui.key(Key::V, CTRL);
    ui.wait(&id, "safe");
    std::thread::sleep(Duration::from_millis(200));
    assert!(!ui.screen(&id).contains("[E] safe"), "a trailing line break does not run the command");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&id, "[E] safe");
    ui.app.test_clipboard = Some("first\nsecond\n".into());
    ui.key(Key::V, CTRL);
    assert!(ui.app.dialog_open());
    ui.key(Key::Escape, Modifiers::NONE);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!ui.app.dialog_open() && !ui.screen(&id).contains("first"));
}

#[test]
fn a_canvas_key_reaches_the_program_of_an_active_terminal() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.settings.shortcuts.insert(Action::Rename, "R".into());
    ui.click(ui.at(&id, 0.5, 0.6));
    ui.letter(Key::R, "r");
    ui.wait(&id, "<72>");
    assert!(!ui.app.dialog_open());

    ui.click(pos2(1300.0, 800.0));
    ui.app.select(vec![id.clone()]);
    ui.letter(Key::R, "r");
    assert!(ui.app.dialog_open(), "the canvas has the keyboard");
    ui.text(" two");
    ui.key(Key::Enter, Modifiers::NONE);
    assert!(!ui.app.dialog_open());
    assert_eq!(ui.app.doc.current().session(&id).unwrap().name, "raw two");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(ui.screen(&id).matches("<72>").count(), 1, "the program got only the first key");
}

#[test]
fn a_canvas_key_does_nothing_in_a_text_field_or_an_ended_terminal() {
    let mut ui = Ui::new();
    let id = ui.add("ended", &["exit", "0"], 100.0);
    ui.until("the end", |a| a.terminal(&id).is_some_and(|t| !t.pty().is_running()));
    ui.app.settings.shortcuts.insert(Action::Rename, "R".into());
    ui.click(ui.at(&id, 0.5, 0.3));
    ui.letter(Key::R, "r");
    assert!(!ui.app.dialog_open(), "someone may still be typing into the terminal that just ended");

    // Too small to type in, an active terminal leaves the keyboard to the canvas.
    ui.app.doc.current_mut().camera.zoom = 0.2;
    ui.frame(vec![]);
    ui.letter(Key::R, "r");
    assert!(ui.app.dialog_open());
    ui.letter(Key::R, "r");
    ui.key(Key::Enter, Modifiers::NONE);
    assert_eq!(ui.app.doc.current().session(&id).unwrap().name, "endedr", "a text field keeps its letters");
}

#[test]
fn a_canvas_key_does_nothing_while_the_camera_goes_to_the_active_terminal() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.settings.shortcuts.insert(Action::Rename, "R".into());
    ui.app.settings.reduced_motion = false;
    ui.app.activate(None);
    ui.app.doc.current_mut().camera.zoom = 0.2;
    ui.frame(vec![]);
    ui.app.focus_session(&id);
    ui.letter(Key::R, "r");
    assert!(ui.app.camera_flying() && !ui.app.dialog_open());

    ui.until("the end of the flight", |a| !a.camera_flying());
    ui.app.doc.current_mut().camera.zoom = 0.2;
    ui.frame(vec![]);
    ui.app.trigger(Action::ZoomIn);
    ui.frame(vec![]);
    ui.letter(Key::R, "r");
    assert!(!ui.app.dialog_open(), "zooming in");
}

#[test]
fn a_canvas_key_does_nothing_while_a_menu_is_open() {
    let mut ui = Ui::new();
    let at = pos2(1300.0, 800.0);
    ui.button(at, PointerButton::Secondary, true);
    ui.button(at, PointerButton::Secondary, false);
    ui.settle();
    assert_eq!(ui.texts("Arrange all").len(), 1);
    ui.key(Key::F2, Modifiers::NONE);
    assert!(ui.app.notices().is_empty());
}

#[test]
fn renaming_asks_for_one_target() {
    let mut ui = Ui::new();
    let a = ui.add("a", &["echo", "A"], 100.0);
    let b = ui.add("b", &["echo", "B"], 600.0);
    ui.click(pos2(1300.0, 800.0));
    ui.key(Key::F2, Modifiers::NONE);
    assert!(!ui.app.dialog_open());
    assert_eq!(ui.app.notices(), ["Select one terminal or group to rename"]);
    let one = a.clone();
    ui.app.select(vec![a, b]);
    ui.key(Key::F2, Modifiers::NONE);
    assert!(!ui.app.dialog_open());
    ui.app.trigger(Action::Group);
    ui.frame(vec![]);
    ui.key(Key::F2, Modifiers::NONE);
    assert!(ui.app.dialog_open());
    ui.text("s of today");
    ui.key(Key::Enter, Modifiers::NONE);
    assert!(ui.app.doc.current().groups[0].name.ends_with("s of today"));
    // A terminal added to a selected group makes two targets.
    let title = ui.app.doc.current().groups[0].rect;
    ui.app.select(Vec::new());
    ui.click(pos2(title.x as f32 + 20.0, title.y as f32 + 10.0));
    ui.key(Key::F2, Modifiers::NONE);
    assert!(ui.app.dialog_open(), "the group alone");
    ui.key(Key::Escape, Modifiers::NONE);
    ui.app.select(vec![one]);
    ui.key(Key::F2, Modifiers::NONE);
    assert!(!ui.app.dialog_open());
}

#[test]
fn settings_name_the_action_that_has_a_key_and_restore_one_default() {
    let mut ui = Ui::new();
    let custom = |ui: &Ui, a| ui.app.settings.shortcuts.get(&a).cloned();
    ui.app.settings.shortcuts.insert(Action::NewTerminal, "Ctrl+Shift+T".into());
    ui.app.settings.shortcuts.insert(Action::Palette, "F2".into());
    ui.app.trigger(Action::Settings);
    ui.frame(vec![]);
    ui.click_text("Shortcuts");
    assert_eq!(ui.texts("Restore").len(), 2, "one for each changed action");
    let list = ui.texts("Command palette")[0];
    ui.wheel(list, -30.0, Modifiers::NONE);
    ui.settle();
    assert_eq!(ui.texts("F2 belongs to Command palette").len(), 1);

    ui.wheel(list, 60.0, Modifiers::NONE);
    ui.settle();
    let palette = ui.texts("Command palette")[0];
    let restore = ui.texts("Restore").into_iter().find(|p| (p.y - palette.y).abs() < 6.0).unwrap();
    ui.click(restore);
    assert_eq!(custom(&ui, Action::Palette), None);
    assert_eq!(custom(&ui, Action::NewTerminal).as_deref(), Some("Ctrl+Shift+T"));
    assert_eq!(ui.app.settings.shortcut(Action::Rename), Shortcut::parse("F2"));
    assert!(ui.texts("belongs to").is_empty());
}

#[test]
fn choosing_a_shortcut_refuses_one_in_use_and_escape_only_cancels() {
    let mut ui = Ui::new();
    ui.app.trigger(Action::Settings);
    ui.frame(vec![]);
    ui.click_text("Shortcuts");
    ui.click_text("Ctrl+Shift+K");
    ui.key(Key::N, CTRL_SHIFT);
    assert!(ui.app.settings.shortcuts.is_empty());
    assert_eq!(ui.texts("Ctrl+Shift+N belongs to New terminal").len(), 1);
    ui.key(Key::Escape, Modifiers::NONE);
    assert!(!ui.app.dialog_open());
    ui.app.trigger(Action::Settings);
    ui.click_text("Shortcuts");
    assert!(ui.texts("belongs to").is_empty(), "the refusal is over");
    ui.click_text("Ctrl+Shift+K");
    assert_eq!(ui.texts("Press keys").len(), 1);
    ui.key(Key::Escape, Modifiers::NONE);
    assert!(ui.app.dialog_open() && ui.texts("Press keys").is_empty());
    ui.click_text("Ctrl+Shift+K");
    ui.key(Key::P, CTRL_SHIFT);
    assert_eq!(ui.app.settings.shortcuts.get(&Action::Palette).map(String::as_str), Some("Ctrl+Shift+P"));
    // Leaving the tab gives up a choice.
    ui.click_text("Ctrl+Shift+P");
    ui.click_text("General");
    ui.click_text("Shortcuts");
    assert!(ui.texts("Press keys").is_empty());
    // Its own default is not a customisation.
    ui.click_text("Ctrl+Shift+P");
    ui.key(Key::K, CTRL_SHIFT);
    assert!(ui.app.settings.shortcuts.is_empty());
}
