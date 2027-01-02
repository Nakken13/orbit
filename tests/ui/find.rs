//! The find bar, and reading the history of a terminal.

use alacritty_terminal::grid::Dimensions;

use super::*;

const FIND: Action = Action::FindInTerminal;

fn flood() -> (Ui, String) {
    let mut ui = Ui::new();
    let id = ui.add("flood", &["flood", "300", "hold"], 100.0);
    ui.wait(&id, "flood done");
    ui.app.activate(Some(&id));
    (ui, id)
}

/// Rectangles of this color, as the meshes of the terminals show the matches.
fn tinted(ui: &Ui, color: egui::Color32) -> bool {
    ui.flat().into_iter().any(|(_, s)| match s {
        Shape::Mesh(m) => m.vertices.iter().any(|v| v.color == color),
        _ => false,
    })
}

#[test]
fn the_bar_numbers_the_match_among_all_and_marks_those_in_view() {
    let (mut ui, id) = flood();
    ui.app.trigger(FIND);
    ui.settle();
    ui.text("quick");
    ui.wait_text("1 of 300");
    assert!(tinted(&ui, theme::MATCH_CURRENT) && tinted(&ui, theme::MATCH));
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait_text("2 of 300");
    assert!(!ui.screen(&id).contains("quickq"), "typing stays in the field");

    ui.key(Key::Escape, Modifiers::NONE);
    ui.settle();
    assert!(ui.texts("of 300").is_empty());
    assert!(!tinted(&ui, theme::MATCH), "nothing is marked once the bar is closed");
}

#[test]
fn match_case_is_a_choice_of_the_bar() {
    let (mut ui, _) = flood();
    ui.app.trigger(FIND);
    ui.settle();
    ui.text("Quick");
    ui.wait_text("1 of 300");
    ui.click_text("Aa");
    ui.wait_text("No match");
}

#[test]
fn asking_again_keeps_the_query_and_escape_gives_the_keyboard_back() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.activate(Some(&id));
    ui.app.trigger(FIND);
    ui.settle();
    ui.text("zebra");
    ui.app.trigger(FIND);
    ui.settle();
    assert_eq!(ui.texts("zebra").len(), 1);
    assert!(!ui.screen(&id).contains('z'), "nothing reached the program");
    ui.key(Key::Escape, Modifiers::NONE);
    ui.settle();
    ui.text("k");
    ui.wait(&id, "<6b>");
}

#[test]
fn output_below_is_said_and_a_click_or_a_key_goes_down() {
    let mut ui = Ui::new();
    let id = ui.add("tick", &["tick", "20", "60"], 100.0);
    ui.wait(&id, "step 40 ");
    ui.app.activate(Some(&id));
    ui.settle();
    assert!(ui.texts("New output below").is_empty());
    ui.app.terminal(&id).unwrap().scroll(10);
    ui.wait_text("New output below");
    ui.click_text("New output below");
    assert_eq!(ui.offset(&id), 0);
    assert!(ui.texts("New output below").is_empty());

    ui.app.terminal(&id).unwrap().scroll(10);
    ui.wait_text("New output below");
    ui.key(Key::End, CTRL);
    assert_eq!(ui.offset(&id), 0);
}

#[test]
fn the_menu_of_a_terminal_clears_its_history() {
    let (mut ui, id) = flood();
    let history = |ui: &Ui| ui.app.terminal(&id).unwrap().with(|t| t.grid().history_size());
    assert!(history(&ui) > 200);
    ui.menu_at(ui.at(&id, 0.5, 0.6));
    ui.click_text("Clear history");
    assert_eq!(history(&ui), 0);
    assert!(ui.screen(&id).contains("flood done"));
}
