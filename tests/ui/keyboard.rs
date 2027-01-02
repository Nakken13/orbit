//! Who receives keys, and the clipboard.

use std::time::Duration;

use eframe::App as _;
use eframe::egui::{Event, Key, Modifiers, PointerButton, pos2};
use orbit::app::{HEADER, PAD};
use orbit::settings::{Action, Shortcut};

use super::{CTRL, CTRL_SHIFT, Ui, press};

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
fn a_terminal_larger_than_the_view_opens_where_it_can_be_read() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    let s = ui.app.doc.current_mut().sessions.iter_mut().find(|s| s.id == id).unwrap();
    (s.rect.w, s.rect.h) = (9000.0, 2000.0);
    ui.settle();
    let before = ui.app.doc.current().camera;
    ui.click(pos2(5.0, 890.0));
    ui.app.select(vec![id.clone()]);
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    assert_eq!(ui.app.doc.current().camera, before);
    ui.text("r");
    ui.wait(&id, "<72>");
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
    ui.key(Key::Tab, Modifiers::NONE);
    assert!(ui.app.camera_flying() && !ui.app.dialog_open());
    assert!(ui.rings().is_empty(), "Tab was typed ahead");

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
    ui.menu_at(at);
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
    for _ in 0..20 {
        if ui.texts("F2 belongs to Command palette").is_empty() {
            ui.wheel(list, -2.0, Modifiers::NONE);
            ui.settle();
        }
    }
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

#[test]
fn keys_typed_into_a_terminal_that_has_just_ended_press_nothing() {
    let mut ui = Ui::new();
    let id = ui.add("echo", &["echo", "E"], 100.0);
    ui.wait(&id, "echo E ready");
    ui.click(ui.at(&id, 0.5, 0.6));
    ui.text("exit");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.until("the end", |a| a.terminal(&id).is_some_and(|t| !t.pty().is_running()));
    ui.settle();
    // The pointer is over the frame, so its buttons are there to be pressed.
    for key in [Key::Tab, Key::Enter, Key::Tab, Key::Space, Key::Tab, Key::Enter] {
        ui.key(key, Modifiers::NONE);
        assert!(ui.rings().is_empty(), "{key:?}");
    }
    ui.settle();
    assert_eq!(ui.app.doc.current().sessions.len(), 1, "closed without a question");
    assert!(!ui.app.terminal(&id).unwrap().pty().is_running(), "started again");
    // Once the user has left it, Tab goes from control to control.
    ui.click(pos2(1300.0, 800.0));
    ui.key(Key::Tab, Modifiers::NONE);
    assert_eq!(ui.rings().len(), 1);
}

#[test]
fn a_held_key_stays_with_what_it_was_pressed_for() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    let name = |ui: &Ui| ui.app.doc.current().session(&id).unwrap().name.clone();
    ui.app.activate(None);
    ui.show(Action::Palette);
    ui.text("raw");
    ui.settle();
    for _ in 0..6 {
        ui.frame(vec![press(Key::Enter, true, Modifiers::NONE)]);
    }
    std::thread::sleep(Duration::from_millis(200));
    ui.settle();
    assert!(!ui.app.dialog_open() && !ui.screen(&id).contains("<0d>"), "{}", ui.screen(&id));
    ui.frame(vec![press(Key::Enter, false, Modifiers::NONE)]);
    // The terminal had the keyboard at the release, but the next Enter is a new one everywhere.
    ui.show(Action::Rename);
    ui.text("2");
    ui.key(Key::Enter, Modifiers::NONE);
    assert!(!ui.app.dialog_open() && name(&ui) == "raw2", "{}", name(&ui));
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&id, "<0d>");

    // The other way round.
    let a = || vec![press(Key::A, true, Modifiers::NONE), Event::Text("a".into())];
    ui.app.activate(Some(&id));
    ui.frame(a());
    ui.wait(&id, "<61>");
    ui.show(Action::Rename);
    (0..3).for_each(|_| ui.frame(a()));
    ui.frame(vec![press(Key::A, false, Modifiers::NONE)]);
    ui.key(Key::Enter, Modifiers::NONE);
    assert_eq!(name(&ui), "raw2", "a letter meant for the terminal");

    // The same for a key of which Windows does not say where it is.
    let enter = |pressed| Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    for name_so_far in ["raw23", "raw233"] {
        ui.show(Action::Rename);
        ui.text("3");
        ui.frame(vec![enter(true)]);
        assert!(!ui.app.dialog_open() && name(&ui) == name_so_far, "{}", name(&ui));
        ui.frame(vec![enter(true)]);
        ui.frame(vec![enter(false)]);
    }

    // Windows does not report the release when another window takes the keyboard.
    ui.app.activate(Some(&id));
    ui.frame(vec![press(Key::B, true, Modifiers::NONE), Event::Text("b".into())]);
    ui.refocus();
    ui.show(Action::Rename);
    ui.frame(vec![press(Key::B, true, Modifiers::NONE), Event::Text("b".into())]);
    ui.key(Key::Enter, Modifiers::NONE);
    assert_eq!(name(&ui), "raw233b");
}

/// Gives output that should not come the time to come.
fn wait_for_nothing(ui: &mut Ui) {
    std::thread::sleep(Duration::from_millis(250));
    ui.settle();
}

#[test]
fn a_key_that_orbit_used_does_not_reach_the_terminal_while_it_stays_down() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.click(ui.at(&id, 0.5, 0.6));
    for action in [Action::Queue, Action::FindInTerminal] {
        ui.app.trigger(action);
        ui.settle();
        // The find bar is open, but the terminal has the keyboard.
        ui.app.activate(Some(&id));
        (0..4).for_each(|_| ui.frame(vec![press(Key::Escape, true, Modifiers::NONE)]));
        ui.frame(vec![press(Key::Escape, false, Modifiers::NONE)]);
        assert!(ui.texts("No session needs your attention").is_empty() && ui.rings().is_empty());
    }
    let r = ui.rect(&id);
    let left = pos2((r.x + PAD) as f32, (r.y + HEADER + PAD) as f32 + 8.0);
    ui.drag(left, pos2(left.x + 23.0, left.y), PointerButton::Primary);
    (0..4).for_each(|_| ui.frame(vec![press(Key::C, true, CTRL)]));
    ui.frame(vec![press(Key::C, false, CTRL)]);
    assert_eq!(ui.app.test_clipboard.as_deref(), Some("raw"));
    wait_for_nothing(&mut ui);
    assert!(!ui.screen(&id).contains('<'), "{}", ui.screen(&id));
    // A new press is for the program.
    ui.key(Key::C, CTRL);
    ui.wait(&id, "<03>");
    ui.key(Key::Escape, Modifiers::NONE);
    ui.wait(&id, "<1b>");
}

#[test]
fn a_key_counts_once_when_the_window_could_not_be_drawn_in_between() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    // eframe asks what to do with its input, keeps it, and asks again with what came since.
    let late = |ui: &mut Ui, first: Vec<Event>, then: Vec<Event>| {
        let mut input = ui.input(first);
        ui.app.raw_input_hook(&ui.ctx, &mut input);
        ui.app.raw_input_hook(&ui.ctx, &mut input);
        input.events.extend(then);
        ui.draw(input);
    };
    ui.show(Action::Settings);
    late(&mut ui, vec![press(Key::Enter, true, Modifiers::NONE)], vec![]);
    ui.frame(vec![press(Key::Enter, false, Modifiers::NONE)]);
    assert!(!ui.app.dialog_open(), "Done");

    ui.app.activate(Some(&id));
    let typed = |k, t: &str| vec![press(k, true, Modifiers::NONE), Event::Text(t.into())];
    late(&mut ui, typed(Key::A, "a"), typed(Key::B, "b"));
    ui.wait(&id, "<62>");
    wait_for_nothing(&mut ui);
    let screen = ui.screen(&id);
    assert!(screen.matches("<61>").count() == 1 && screen.matches("<62>").count() == 1, "{screen}");
}

#[test]
fn a_dialog_open_over_a_terminal_keeps_the_keyboard() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.show(Action::Rename);
    // A click on a notification of Windows does this at any moment.
    ui.app.focus_session(&id);
    ui.settle();
    ui.text("2");
    ui.key(Key::Enter, Modifiers::NONE);
    assert_eq!(ui.app.doc.current().session(&id).unwrap().name, "raw2");
}

#[test]
fn held_down_zoom_and_paste_repeat_and_space_does_not() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.activate(None);
    let mut zoom = ui.app.doc.current().camera.zoom;
    for held in 1..4 {
        ui.frame(vec![press(Key::ArrowDown, true, CTRL_SHIFT)]);
        ui.frame(vec![]);
        let now = ui.app.doc.current().camera.zoom;
        assert!(now < zoom, "after {held}: {now}");
        zoom = now;
    }
    ui.frame(vec![press(Key::ArrowDown, false, CTRL_SHIFT)]);

    ui.show(Action::Settings);
    ui.tab_to("Show the dot grid");
    let grid = ui.app.settings.show_grid;
    for held in 1..4 {
        ui.frame(vec![press(Key::Space, true, Modifiers::NONE), Event::Text(" ".into())]);
        ui.frame(vec![]);
        assert_eq!(ui.app.settings.show_grid, !grid, "after {held}");
    }
    ui.frame(vec![press(Key::Space, false, Modifiers::NONE)]);
    ui.key(Key::Escape, Modifiers::NONE);

    ui.app.doc.current_mut().camera = Default::default();
    ui.app.activate(Some(&id));
    ui.settle();
    ui.app.test_clipboard = Some("x".into());
    (0..3).for_each(|_| ui.frame(vec![press(Key::V, true, CTRL)]));
    ui.until("three pastes", |a| a.terminal(&id).unwrap().screen_text().matches("<78>").count() == 3);
}

#[test]
fn a_shortcut_held_down_acts_once() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.settings.shortcuts.insert(Action::Queue, "F9".into());
    ui.app.activate(None);
    for held in 1..5 {
        ui.frame(vec![press(Key::F9, true, Modifiers::NONE)]);
        ui.frame(vec![]);
        assert_eq!(ui.texts("No session needs your attention").len(), 1, "after {held}");
    }
}

#[test]
fn a_button_with_the_ring_keeps_enter_from_the_active_terminal() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.click(ui.at(&id, 0.5, 0.6));
    ui.app.trigger(Action::FindInTerminal);
    ui.settle();
    ui.text("nothing like it");
    ui.wait_text("No match");
    // Match case, the next match, then the button that closes.
    for _ in 0..3 {
        ui.key(Key::Tab, Modifiers::NONE);
        assert_eq!(ui.rings().len(), 1);
        ui.key(Key::Enter, Modifiers::NONE);
    }
    std::thread::sleep(Duration::from_millis(200));
    ui.settle();
    assert!(!ui.screen(&id).contains("<0d>"), "{}", ui.screen(&id));
    assert!(ui.texts("No match").is_empty() && ui.rings().is_empty(), "the last button closes the bar");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&id, "<0d>");
}

#[test]
fn the_first_key_after_a_bar_or_dialog_is_gone_is_for_the_terminal() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.click(ui.at(&id, 0.5, 0.6));
    // The last control of each closes it.
    let cases = [
        (Action::FindInTerminal, 3, Key::Enter, "g"),
        (Action::FindInTerminal, 0, Key::Escape, "h"),
        (Action::Rename, 1, Key::Enter, "i"),
        (Action::Rename, 0, Key::Escape, "j"),
    ];
    for (action, tabs, close, letter) in cases {
        ui.app.trigger(action);
        ui.settle();
        (0..tabs).for_each(|_| ui.key(Key::Tab, Modifiers::NONE));
        assert_eq!(ui.rings().len(), 1, "{action:?}");
        ui.frame(vec![press(close, true, Modifiers::NONE)]);
        ui.frame(vec![Event::Text(letter.into())]);
        ui.frame(vec![press(close, false, Modifiers::NONE)]);
        assert!(ui.rings().is_empty(), "{action:?} {close:?}");
        ui.wait(&id, &format!("<{:02x}>", letter.as_bytes()[0]));
    }
    ui.menu_at(ui.at(&id, 0.5, 0.6));
    ui.tab_to("Select all");
    ui.frame(vec![press(Key::Enter, true, Modifiers::NONE)]);
    ui.frame(vec![Event::Text("k".into())]);
    ui.wait(&id, "<6b>");
}

/// Who gets a key when objects can be edited too. `keyboard::owner` selects these tests.
mod owner {
    use eframe::egui::ImeEvent;
    use orbit::geometry::{Camera, point};
    use orbit::model::{Group, Workspace};
    use orbit::objects::Content;

    use super::*;
    use crate::canvas::objects::{double_click, double_click_on, note, says};

    fn button(pos: eframe::egui::Pos2, pressed: bool) -> Event {
        let (button, modifiers) = (PointerButton::Primary, Modifiers::NONE);
        Event::PointerButton { pos, button, pressed, modifiers }
    }

    /// A terminal that shows every byte, and an object that was moved: that is the step to undo.
    fn both() -> (Ui, String, String) {
        let mut ui = Ui::new();
        let t = ui.add("t", &["raw"], 100.0);
        ui.wait(&t, "raw ready");
        let n = note(&mut ui, "", 700.0, 200.0);
        let from = ui.at(&n, 0.5, 0.5);
        ui.drag(from, from + eframe::egui::vec2(0.0, 100.0), PointerButton::Primary);
        assert_eq!(moved(&ui, &n), 100.0);
        (ui, t, n)
    }

    fn moved(ui: &Ui, n: &str) -> f64 {
        ui.app.doc.current().object(n).unwrap().rect.y - 200.0
    }

    #[test]
    fn a_key_reaches_exactly_one_owner() {
        let (mut ui, t, n) = both();
        let idle = ui.screen(&t);

        // The canvas: a letter is for no one, and Ctrl+Z is the undo of the layout.
        ui.letter(Key::K, "k");
        assert_eq!((says(&ui, &n), ui.screen(&t)), (String::new(), idle.clone()));
        ui.key(Key::Z, CTRL);
        assert_eq!(moved(&ui, &n), 0.0);
        ui.key(Key::Y, CTRL);
        assert_eq!(moved(&ui, &n), 100.0);

        // The object.
        double_click_on(&mut ui, &n);
        assert_eq!(ui.app.edited(), Some(n.as_str()));
        ui.letter(Key::K, "k");
        ui.key(Key::Enter, Modifiers::NONE);
        ui.text("é");
        assert_eq!((says(&ui, &n), ui.screen(&t)), ("k\né".to_owned(), idle.clone()));
        ui.key(Key::Z, CTRL);
        assert_eq!(moved(&ui, &n), 100.0, "Ctrl+Z is for the text");

        // The terminal.
        let text = says(&ui, &n);
        ui.click(ui.at(&t, 0.5, 0.6));
        assert_eq!(ui.app.edited(), None);
        ui.letter(Key::K, "k");
        ui.wait(&t, "<6b>");
        ui.key(Key::Z, CTRL);
        // To a program in a console, it is the end of the input.
        ui.until("the program to end", |a| !a.terminal(&t).unwrap().pty().is_running());
        assert_eq!((says(&ui, &n), moved(&ui, &n)), (text, 100.0));
    }

    /// Copies the object, then leaves the terminal active where it cannot be typed in.
    fn out_of_reach(origin: f64, zoom: f64) -> (Ui, String, String) {
        let (mut ui, t, n) = both();
        ui.app.select(vec![n.clone()]);
        ui.key(Key::C, CTRL);
        ui.app.activate(Some(&t));
        ui.until("the camera to rest", |a| !a.camera_flying());
        ui.app.doc.current_mut().camera = Camera { origin: point(origin, origin), zoom };
        ui.settle();
        (ui, t, n)
    }

    #[test]
    fn a_terminal_that_cannot_be_typed_in_gets_no_paste() {
        for (origin, zoom) in [(5000.0, 1.0), (0.0, 0.2)] {
            for m in [CTRL, crate::CTRL_SHIFT] {
                let (mut ui, t, _) = out_of_reach(origin, zoom);
                let idle = ui.screen(&t);
                ui.key(Key::V, m);
                for _ in 0..3 {
                    ui.frame(vec![crate::press(Key::V, true, m)]);
                }
                assert!(!ui.app.dialog_open(), "no question about the lines");
                assert_eq!(ui.app.doc.current().objects.len(), 3, "one more for each press of the key");
                wait_for_nothing(&mut ui);
                assert_eq!(ui.screen(&t), idle);
            }
        }
    }

    #[test]
    fn the_menu_of_a_small_terminal_pastes_into_it() {
        let (mut ui, t, _) = out_of_reach(0.0, 0.3);
        ui.app.test_clipboard = Some("k".into());
        ui.menu_at(ui.at(&t, 0.5, 0.5));
        ui.click_text("Paste");
        ui.wait(&t, "<6b>");
    }

    #[test]
    fn an_object_taken_by_its_edge_takes_the_keyboard_from_the_terminal() {
        let (mut ui, t, n) = both();
        let idle = ui.screen(&t);
        ui.app.activate(Some(&t));
        let edge = ui.at(&n, 1.0, 0.5);
        ui.drag(edge, edge + eframe::egui::vec2(40.0, 0.0), PointerButton::Primary);
        assert_eq!(ui.app.selected(), [n.as_str()]);
        ui.key(Key::C, CTRL);
        assert!(ui.app.test_clipboard.as_ref().unwrap().contains("orbit_objects"));
        wait_for_nothing(&mut ui);
        assert_eq!(ui.screen(&t), idle, "Ctrl+C would end its program");
    }

    #[test]
    fn a_terminal_taken_out_of_the_selection_loses_the_keyboard() {
        for m in [CTRL, Modifiers::SHIFT] {
            let (mut ui, t, n) = both();
            let idle = ui.screen(&t);
            ui.app.activate(Some(&t));
            ui.modifiers = m;
            ui.click(ui.at(&n, 0.5, 0.5));
            assert_eq!(ui.app.selected().len(), 2);
            ui.click(ui.header(&t));
            assert_eq!(ui.app.selected(), [n.as_str()]);
            ui.key(Key::C, CTRL);
            assert!(ui.app.test_clipboard.as_ref().unwrap().contains("orbit_objects"));
            wait_for_nothing(&mut ui);
            assert_eq!(ui.screen(&t), idle);
        }
    }

    #[test]
    fn the_shortcuts_of_copy_and_paste_work_in_an_edited_object() {
        let (mut ui, _, n) = both();
        double_click_on(&mut ui, &n);
        ui.text("word");
        ui.key(Key::A, CTRL);
        ui.key(Key::C, crate::CTRL_SHIFT);
        assert_eq!(ui.app.test_clipboard.as_deref(), Some("word"));
        ui.key(Key::End, Modifiers::NONE);
        ui.key(Key::V, crate::CTRL_SHIFT);
        assert_eq!(says(&ui, &n), "wordword");
    }

    #[test]
    fn typing_and_a_click_in_one_frame_keep_their_order() {
        let (mut ui, t, n) = both();
        double_click_on(&mut ui, &n);
        let pos = ui.at(&t, 0.5, 0.6);
        let text = |t: &str| Event::Text(t.into());
        ui.frame(vec![
            text("before"),
            Event::PointerMoved(pos),
            button(pos, true),
            button(pos, false),
            text("k"),
        ]);
        ui.settle();
        assert_eq!((ui.app.edited(), says(&ui, &n)), (None, "before".to_owned()));
        ui.wait(&t, "<6b>");
    }

    fn composing(text: &str) -> Event {
        Event::Ime(ImeEvent::Preedit { text: text.into(), active_range_chars: None })
    }

    /// What Windows sends at the end of a word: winit empties the composition first.
    fn composed(text: &str) -> Vec<Event> {
        vec![composing(""), Event::Ime(ImeEvent::Commit(text.into()))]
    }

    /// The input method may hand over a word after a click has moved the keyboard.
    #[test]
    fn a_composed_word_goes_where_it_was_begun() {
        let (mut ui, t, n) = both();
        let idle = ui.screen(&t);
        double_click_on(&mut ui, &n);
        ui.frame(vec![composing("k")]);
        ui.click(ui.at(&t, 0.5, 0.6));
        ui.frame(composed("k"));
        wait_for_nothing(&mut ui);
        assert_eq!((says(&ui, &n), ui.screen(&t)), ("k".to_owned(), idle), "begun in the object");
        ui.frame(vec![composing("k")]);
        double_click_on(&mut ui, &n);
        ui.frame(composed("k"));
        ui.wait(&t, "<6b>");
        assert_eq!(says(&ui, &n), "k", "begun in the terminal");
    }

    #[test]
    fn a_word_begun_in_a_text_field_stays_out_of_the_terminals() {
        let mut ui = Ui::new();
        let t = ui.add("server", &["raw"], 100.0);
        ui.wait(&t, "raw ready");
        let idle = ui.screen(&t);
        let name = ui.texts("server")[0];
        double_click(&mut ui, name);
        ui.frame(vec![]);
        assert!(ui.ctx.text_edit_focused(), "the name is changed in place");
        ui.frame(vec![composing("k")]);
        ui.click(ui.at(&t, 0.5, 0.6));
        ui.frame(composed("k"));
        wait_for_nothing(&mut ui);
        assert_eq!(ui.screen(&t), idle);
        ui.text("a");
        ui.wait(&t, "<61>");
    }

    #[test]
    fn a_word_that_was_given_up_does_not_mislead_the_next_one() {
        let (mut ui, t, n) = both();
        double_click_on(&mut ui, &n);
        ui.frame(vec![composing("k")]);
        ui.frame(vec![composing("")]);
        ui.click(ui.at(&t, 0.5, 0.6));
        // The emoji panel hands over a sign without composing it.
        ui.frame(composed("a"));
        ui.wait(&t, "<61>");
        // An input method that is cut short may say nothing about it.
        double_click_on(&mut ui, &n);
        ui.frame(vec![composing("k")]);
        ui.click(ui.at(&t, 0.5, 0.6));
        std::thread::sleep(Duration::from_millis(1100));
        ui.frame(composed("b"));
        ui.wait(&t, "<62>");
        ui.frame(vec![composing("c")]);
        ui.frame(composed("c"));
        ui.wait(&t, "<63>");
    }

    #[test]
    fn a_word_is_not_composed_in_two_terminals() {
        let mut ui = Ui::new();
        let a = ui.add("a", &["raw"], 100.0);
        let b = ui.add("b", &["raw"], 600.0);
        ui.wait(&a, "raw ready");
        ui.wait(&b, "raw ready");
        ui.click(ui.at(&a, 0.5, 0.6));
        ui.frame(vec![composing("k")]);
        assert!(!ui.interrupts_composition);
        ui.button(ui.at(&b, 0.5, 0.6), PointerButton::Primary, true);
        assert!(ui.interrupts_composition);
        ui.frame(vec![]);
        assert!(!ui.interrupts_composition, "once");
    }

    #[test]
    fn typing_and_a_click_keep_their_order_when_the_window_could_not_be_drawn() {
        let (mut ui, t, n) = both();
        double_click_on(&mut ui, &n);
        let pos = ui.at(&t, 0.5, 0.6);
        let mut input = ui.input(vec![Event::Text("before".into())]);
        ui.app.raw_input_hook(&ui.ctx, &mut input);
        for e in [Event::PointerMoved(pos), button(pos, true), button(pos, false), Event::Text("k".into())] {
            input.events.push(e);
            ui.app.raw_input_hook(&ui.ctx, &mut input);
        }
        ui.draw(input);
        ui.settle();
        assert_eq!((ui.app.edited(), says(&ui, &n)), (None, "before".to_owned()));
        ui.wait(&t, "<6b>");
        wait_for_nothing(&mut ui);
        assert_eq!(ui.screen(&t).matches("<6b>").count(), 1);
    }

    #[test]
    fn a_terminal_that_the_camera_leaves_gets_no_paste() {
        let (mut ui, t, _) = out_of_reach(9000.0, 1.0);
        let away = ui.app.view_token();
        let idle = ui.screen(&t);
        ui.app.doc.current_mut().camera = Camera::default();
        ui.settle();
        ui.until("the camera to rest", |a| !a.camera_flying());
        ui.app.activate(Some(&t));
        ui.app.return_to(&away);
        ui.frame(vec![]);
        assert!(ui.app.camera_flying());
        ui.key(Key::V, crate::CTRL_SHIFT);
        wait_for_nothing(&mut ui);
        assert_eq!((ui.app.dialog_open(), ui.screen(&t)), (false, idle));
        assert_eq!(ui.app.doc.current().objects.len(), 1, "nor on the canvas, like any key during a flight");
    }

    #[test]
    fn an_edit_is_one_step_and_escape_leaves_it() {
        let (mut ui, t, n) = both();
        let idle = ui.screen(&t);
        double_click_on(&mut ui, &n);
        for l in ["a", "b", "c"] {
            ui.text(l);
        }
        ui.key(Key::Escape, Modifiers::NONE);
        assert_eq!((ui.app.edited(), ui.app.selected()), (None, &[n.clone()][..]));
        assert_eq!(says(&ui, &n), "abc");
        ui.text("d");
        assert_eq!((says(&ui, &n), ui.screen(&t)), ("abc".to_owned(), idle));
        ui.key(Key::Z, CTRL);
        assert_eq!((says(&ui, &n), moved(&ui, &n)), (String::new(), 100.0));
        ui.key(Key::Z, CTRL);
        assert_eq!(moved(&ui, &n), 0.0);
        ui.key(Key::Y, CTRL);
        ui.key(Key::Y, CTRL);
        assert_eq!((says(&ui, &n), moved(&ui, &n)), ("abc".to_owned(), 100.0));
    }

    /// Each of these gives the keyboard to something else, or takes the object away.
    #[test]
    fn an_edit_ends_with_everything_that_takes_the_keyboard() {
        type Step = fn(&mut Ui, &str, &str);
        let steps: [(&str, Step); 8] = [
            ("a click on empty space", |ui, _, _| ui.click(eframe::egui::pos2(1300.0, 800.0))),
            ("a terminal focused by its name", |ui, t, _| ui.app.focus_session(t)),
            ("a dialog", |ui, _, _| ui.show(Action::Palette)),
            ("another workspace", |ui, _, _| {
                ui.app.doc.workspaces.push(Workspace::new("Other"));
                ui.click_text("Personal");
                ui.click_text("Other");
            }),
            ("its group collapses", |ui, _, n| {
                let w = ui.app.doc.current_mut();
                let mut g = Group::new("g", w.object(n).unwrap().rect);
                g.collapsed = true;
                w.object_mut(n).unwrap().group = Some(g.id.clone());
                w.groups.push(g);
            }),
            ("it is deleted", |ui, _, _| ui.app.trigger(Action::CloseTerminal)),
            ("a copy of it", |ui, _, _| ui.app.trigger(Action::Duplicate)),
            ("undo", |ui, _, _| ui.app.trigger(Action::Undo)),
        ];
        for (what, step) in steps {
            let (mut ui, t, n) = both();
            double_click_on(&mut ui, &n);
            ui.text("kept");
            assert_eq!(ui.app.edited(), Some(n.as_str()));
            step(&mut ui, &t, &n);
            ui.settle();
            assert_eq!(ui.app.edited(), None, "{what}");
            ui.text("x");
            let all = ui.app.doc.workspaces.iter().flat_map(|w| &w.objects);
            for o in all {
                let Content::Text(note) = &o.content else { unreachable!() };
                let text = note.text.as_str();
                assert!(["", "kept"].contains(&text), "{what}: {text}");
            }
        }
    }

    #[test]
    fn an_edit_goes_on_while_the_view_moves() {
        let (mut ui, _, n) = both();
        double_click_on(&mut ui, &n);
        ui.app.doc.current_mut().camera.pan(-5000.0, 0.0);
        ui.settle();
        ui.text("far");
        assert_eq!((ui.app.edited(), says(&ui, &n)), (Some(n.as_str()), "far".to_owned()));
        ui.key(Key::ArrowUp, CTRL_SHIFT);
        ui.text("!");
        assert_eq!(says(&ui, &n), "far!");
    }

    /// The key that starts an edit, or one held while the owner changes, does not type.
    #[test]
    fn a_key_held_while_the_owner_changes_types_nowhere_else() {
        let (mut ui, t, n) = both();
        let held = || vec![press(Key::K, true, Modifiers::NONE), Event::Text("k".into())];
        ui.frame(held());
        double_click_on(&mut ui, &n);
        ui.frame(held());
        assert_eq!(says(&ui, &n), "", "pressed on the canvas");
        ui.frame(vec![press(Key::K, false, Modifiers::NONE)]);
        ui.frame(held());
        assert_eq!(says(&ui, &n), "k");
        let idle = ui.screen(&t);
        ui.app.focus_session(&t);
        ui.settle();
        ui.frame(held());
        ui.frame(held());
        std::thread::sleep(std::time::Duration::from_millis(150));
        ui.frame(vec![]);
        assert_eq!((says(&ui, &n), ui.screen(&t)), ("k".to_owned(), idle), "pressed in the object");
    }
}
