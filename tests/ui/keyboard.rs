//! Who receives keys, and the clipboard.

use std::time::Duration;

use eframe::egui::{Key, Modifiers, PointerButton, pos2};
use orbit::app::{HEADER, PAD};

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
