//! Changing the name in the header, and who has the keyboard then.

use super::*;

fn name(ui: &Ui, id: &str) -> String {
    ui.app.doc.current().session(id).unwrap().name.clone()
}

fn on_name(ui: &Ui, id: &str) -> egui::Pos2 {
    let name = name(ui, id);
    let word = words(ui, id).into_iter().find(|w| w.0 == name);
    word.expect("the name is drawn").1.center()
}

/// Starts to change the name.
fn edit(ui: &mut Ui, id: &str) {
    let at = on_name(ui, id);
    double_click(ui, at);
}

fn double_click(ui: &mut Ui, at: egui::Pos2) {
    ui.click(at);
    ui.button(at, PointerButton::Primary, true);
    ui.button(at, PointerButton::Primary, false);
    ui.frame(vec![]);
}

fn terminal(ui: &mut Ui, name: &str) -> String {
    let id = ui.add(name, &["echo", "A"], 100.0);
    ui.wait(&id, "echo A ready");
    look(ui, 1.0);
    id
}

#[test]
fn enter_accepts_and_nothing_reaches_the_program() {
    let mut ui = Ui::new();
    let id = terminal(&mut ui, "server");
    let (camera, rect) = (ui.app.doc.current().camera, ui.rect(&id));
    edit(&mut ui, &id);
    // The old name is selected, so that typing replaces it.
    assert!(ui.focus().is_some(), "the field has the keyboard");
    for c in ["n", "e", "w"] {
        ui.text(c);
    }
    assert_eq!(name(&ui, &id), "server", "not before Enter");
    ui.key(Key::Enter, Modifiers::NONE);
    assert_eq!(name(&ui, &id), "new");
    assert_eq!((ui.app.doc.current().camera, ui.rect(&id)), (camera, rect));
    // The terminal has the keyboard again.
    ui.text("typed");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&id, "[A] typed");
    assert!(!ui.screen(&id).contains("new"), "{}", ui.screen(&id));
}

#[test]
fn escape_keeps_the_old_name() {
    let mut ui = Ui::new();
    let id = terminal(&mut ui, "server");
    edit(&mut ui, &id);
    ui.text("other");
    assert!(!ui.texts("other").is_empty());
    ui.key(Key::Escape, Modifiers::NONE);
    assert_eq!(name(&ui, &id), "server");
    ui.text("typed");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&id, "[A] typed");
    assert_eq!(name(&ui, &id), "server");
}

#[test]
fn a_click_elsewhere_accepts_and_an_empty_name_does_not_count() {
    let mut ui = Ui::new();
    let id = terminal(&mut ui, "server");
    edit(&mut ui, &id);
    ui.text("other");
    ui.click(ui.at(&id, 0.5, 0.6));
    assert_eq!(name(&ui, &id), "other");
    edit(&mut ui, &id);
    ui.text("  ");
    ui.key(Key::Enter, Modifiers::NONE);
    assert_eq!(name(&ui, &id), "other");
}

/// The program has the keyboard again, and `lost` never reached it.
fn reached_only_by(ui: &mut Ui, id: &str, line: &str, lost: &[&str]) {
    ui.text(line);
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(id, &format!("[A] {line}"));
    let screen = ui.screen(id);
    assert!(!lost.iter().any(|l| screen.contains(l)), "{screen}");
}

#[test]
fn another_window_in_between_does_not_end_it() {
    let mut ui = Ui::new();
    let id = terminal(&mut ui, "server");
    edit(&mut ui, &id);
    ui.text("check");
    ui.refocus();
    assert_eq!(name(&ui, &id), "server");
    ui.text("out");
    ui.key(Key::Enter, Modifiers::NONE);
    assert_eq!(name(&ui, &id), "checkout");
    reached_only_by(&mut ui, &id, "typed", &["check", "out"]);
}

#[test]
fn a_dialog_ends_it_and_takes_the_keyboard() {
    let mut ui = Ui::new();
    let id = terminal(&mut ui, "server");
    edit(&mut ui, &id);
    ui.text("other");
    ui.key(Key::K, CTRL_SHIFT);
    ui.settle();
    assert_eq!(name(&ui, &id), "other");
    ui.text("wanted");
    ui.frame(vec![]);
    assert!(!ui.texts("wanted").is_empty(), "typed in the palette");
    ui.key(Key::Escape, Modifiers::NONE);
    ui.settle();
    assert_eq!(name(&ui, &id), "other");
    reached_only_by(&mut ui, &id, "typed", &["other", "wanted"]);
}

#[test]
fn tab_accepts_and_goes_to_a_control() {
    let mut ui = Ui::new();
    let id = terminal(&mut ui, "server");
    edit(&mut ui, &id);
    ui.text("other");
    ui.key(Key::Tab, Modifiers::NONE);
    ui.text("lost");
    assert_eq!(name(&ui, &id), "other");
    ui.click(ui.at(&id, 0.5, 0.6));
    reached_only_by(&mut ui, &id, "typed", &["other", "lost"]);
}

#[test]
fn the_name_can_be_finished_after_the_program_has_ended() {
    let mut ui = Ui::new();
    let id = terminal(&mut ui, "server");
    edit(&mut ui, &id);
    ui.text("oth");
    ui.app.terminal(&id).unwrap().send(b"exit\r").unwrap();
    ui.until("the end", |a| a.status(a.doc.current().session(&id).unwrap()).kind == Status::Exited);
    ui.text("er");
    ui.key(Key::Enter, Modifiers::NONE);
    assert_eq!(name(&ui, &id), "other");
    assert!(!ui.screen(&id).contains("oth"));
}

#[test]
fn a_card_that_goes_away_leaves_the_keyboard() {
    let mut ui = Ui::new();
    let id = terminal(&mut ui, "server");
    let other = ui.add("worker", &["echo", "A"], 500.0);
    ui.wait(&other, "echo A ready");
    look(&mut ui, 1.0);
    edit(&mut ui, &id);
    ui.text("other");
    ui.app.discard(&id);
    ui.frame(vec![]);
    ui.frame(vec![]);
    assert!(ui.focus().is_none());
    assert_eq!(name(&ui, &other), "worker");
    ui.click(ui.at(&other, 0.5, 0.6));
    reached_only_by(&mut ui, &other, "typed", &["other"]);
}

#[test]
fn a_second_name_ends_the_first_and_starts_from_its_own() {
    let mut ui = Ui::new();
    let id = terminal(&mut ui, "server");
    let second = ui.add("worker", &["echo", "B"], 500.0);
    ui.wait(&second, "echo B ready");
    look(&mut ui, 1.0);
    edit(&mut ui, &id);
    ui.text("other");
    edit(&mut ui, &second);
    assert_eq!(name(&ui, &id), "other");
    // Nothing to undo yet: the history of the first name is not part of this one.
    ui.key(Key::Z, CTRL);
    ui.key(Key::End, Modifiers::NONE);
    ui.text("s");
    ui.key(Key::Enter, Modifiers::NONE);
    assert_eq!((name(&ui, &id).as_str(), name(&ui, &second).as_str()), ("other", "workers"));
    ui.click(ui.at(&id, 0.5, 0.6));
    reached_only_by(&mut ui, &id, "typed", &["other", "workers"]);
    let screen = ui.screen(&second);
    assert_eq!(screen.trim(), "echo B ready");
}

#[test]
fn a_second_press_that_moves_away_moves_the_card() {
    let mut ui = Ui::new();
    let id = terminal(&mut ui, "server");
    let (from, before) = (on_name(&ui, &id), ui.rect(&id));
    ui.click(from);
    ui.button(from, PointerButton::Primary, true);
    // Still a double click.
    ui.frame(vec![Event::PointerMoved(from + vec2(3.0, 2.0))]);
    assert_eq!(ui.rect(&id), before);
    for i in 1..=6 {
        ui.frame(vec![Event::PointerMoved(from + vec2(20.0, 10.0) * i as f32)]);
    }
    ui.button(from + vec2(120.0, 60.0), PointerButton::Primary, false);
    ui.frame(vec![]);
    let after = ui.rect(&id);
    let near = |a: f64, b: f64| (a - b).abs() < 0.01;
    assert!(near(after.x - before.x, 120.0) && near(after.y - before.y, 60.0), "{before:?} {after:?}");
    reached_only_by(&mut ui, &id, "typed", &[]);
    assert_eq!(name(&ui, &id), "server");
    ui.app.trigger(orbit::settings::Action::Undo);
    ui.frame(vec![]);
    assert_eq!(ui.rect(&id), before);
}

/// The late frame holds the whole second drag: neither a name nor a move that never ends.
#[test]
fn a_second_press_released_far_away_in_one_frame_leaves_nothing_held() {
    let mut ui = Ui::new();
    let id = terminal(&mut ui, "server");
    let (from, before) = (on_name(&ui, &id), ui.rect(&id));
    ui.click(from);
    let (button, modifiers) = (PointerButton::Primary, Modifiers::NONE);
    let to = from + vec2(120.0, 60.0);
    let event = |pos, pressed| Event::PointerButton { pos, button, pressed, modifiers };
    ui.frame(vec![event(from, true), Event::PointerMoved(to), event(to, false)]);
    ui.frame(vec![Event::PointerMoved(to + vec2(50.0, 50.0))]);
    assert_eq!((ui.rect(&id), name(&ui, &id).as_str()), (before, "server"));
}

/// A late frame holds the release and what the pointer did after it.
#[test]
fn a_double_click_counts_where_the_button_was_released() {
    let mut ui = Ui::new();
    let id = terminal(&mut ui, "server");
    let at = on_name(&ui, &id);
    ui.click(at);
    ui.button(at, PointerButton::Primary, true);
    let (button, modifiers) = (PointerButton::Primary, Modifiers::NONE);
    let release = Event::PointerButton { pos: at, button, pressed: false, modifiers };
    ui.frame(vec![release, Event::PointerMoved(at + vec2(90.0, 90.0))]);
    ui.text("other");
    ui.key(Key::Enter, Modifiers::NONE);
    assert_eq!(name(&ui, &id), "other");
}

#[test]
fn leaving_the_view_ends_it_and_keeps_what_was_typed() {
    let mut ui = Ui::new();
    let id = terminal(&mut ui, "server");
    edit(&mut ui, &id);
    ui.text("other");
    look(&mut ui, 0.2);
    ui.frame(vec![]);
    assert_eq!(name(&ui, &id), "other");
    look(&mut ui, 1.0);
    ui.text("typed");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&id, "[A] typed");
}

#[test]
fn a_click_in_the_field_moves_its_cursor_only() {
    let mut ui = Ui::new();
    let id = terminal(&mut ui, "server");
    let at = on_name(&ui, &id);
    double_click(&mut ui, at);
    ui.click(at);
    ui.text("X");
    ui.key(Key::Enter, Modifiers::NONE);
    let new = name(&ui, &id);
    assert!(new.len() == 7 && new.contains('X'), "{new}");
}

#[test]
fn the_rest_of_the_header_still_moves_and_focuses() {
    let mut ui = Ui::new();
    let id = terminal(&mut ui, "server");
    let (from, before) = (on_name(&ui, &id), ui.rect(&id));
    ui.drag(from, from + vec2(120.0, 40.0), PointerButton::Primary);
    assert_eq!(ui.rect(&id).x, before.x + 120.0, "a drag by the name moves the card");
    // Later than a double click.
    std::thread::sleep(std::time::Duration::from_millis(420));
    let from = on_name(&ui, &id);
    ui.click(from);
    ui.drag(from, from - vec2(120.0, 40.0), PointerButton::Primary);
    assert_eq!(ui.rect(&id).x, before.x, "also after a click");
    assert_eq!(name(&ui, &id), "server");
    let free = pos2(on_name(&ui, &id).x + 80.0, bar(&ui, &id).center().y);
    double_click(&mut ui, free);
    ui.settle();
    assert_eq!(ui.app.doc.current().camera.zoom, 1.25, "beside the name it focuses");
}
