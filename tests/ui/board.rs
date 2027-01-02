//! Kanban boards: columns of cards that only the user moves.

use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2};
use orbit::geometry::{Camera, Rect};
use orbit::objects::board::{Card, Spot};
use orbit::objects::{Board, Content, Object, Text};
use orbit::settings::Action;

use crate::canvas::objects::{double_click, says};
use crate::{CTRL, Ui};

const ALT: Modifiers = Modifiers::ALT;

fn filled(cards: &[&[&str]]) -> Board {
    let mut b = Board::default();
    for (column, titles) in cards.iter().enumerate() {
        for t in *titles {
            b.insert(column, usize::MAX, Card { text: Text::new(t).unwrap() });
        }
    }
    b
}

fn add(ui: &mut Ui, board: Board, x: f64) -> String {
    let o = Object::new(Content::Board(board), Rect::new(x, 150.0, 600.0, 360.0));
    let id = o.id.clone();
    ui.app.doc.current_mut().add_object(o);
    ui.frame(vec![]);
    id
}

/// Opens the board as a double click beside its cards does.
fn open(ui: &mut Ui, id: &str) {
    double_click(ui, ui.at(id, 0.5, 0.92));
    ui.settle();
    assert_eq!(ui.app.edited(), Some(id));
}

fn act(ui: &mut Ui, action: Action) {
    ui.app.trigger(action);
    ui.frame(vec![]);
}

fn press(ui: &mut Ui, keys: &[(Key, Modifiers)]) {
    for (key, m) in keys {
        ui.key(*key, *m);
        ui.frame(vec![]);
    }
}

const DOWN: (Key, Modifiers) = (Key::ArrowDown, Modifiers::NONE);
const ENTER: (Key, Modifiers) = (Key::Enter, Modifiers::NONE);
const ESCAPE: (Key, Modifiers) = (Key::Escape, Modifiers::NONE);

/// Where the words are that were drawn last.
fn word(ui: &Ui, what: &str) -> Pos2 {
    *ui.texts(what).first().unwrap_or_else(|| panic!("no {what}"))
}

#[test]
fn the_menu_makes_a_board_with_three_columns() {
    let mut ui = Ui::new();
    add(&mut ui, Board::default(), 2000.0);
    double_click(&mut ui, pos2(500.0, 750.0));
    ui.settle();
    ui.click_text("Kanban board");
    let id = ui.app.edited().expect("open at once").to_owned();
    assert_eq!(says(&ui, &id), "To do:|Doing:|Done:");
}

#[test]
fn a_card_is_made_and_written_by_keyboard() {
    let mut ui = Ui::new();
    let id = add(&mut ui, Board::default(), 100.0);
    open(&mut ui, &id);
    press(&mut ui, &[(Key::Enter, CTRL)]);
    ui.text("Ship it");
    press(&mut ui, &[ENTER]);
    ui.text("- [ ] sign");
    press(&mut ui, &[(Key::Enter, CTRL), ESCAPE]);
    assert_eq!(says(&ui, &id), "To do:Ship it|Doing:|Done:");
    let Content::Board(b) = &ui.app.doc.current().object(&id).unwrap().content else { panic!() };
    assert_eq!(b.card(0, 0).unwrap().text.as_str(), "Ship it\n- [x] sign");
    assert_eq!(ui.app.edited(), Some(id.as_str()), "Escape left the card, not the board");
    press(&mut ui, &[ESCAPE]);
    assert_eq!(ui.app.edited(), None);
    act(&mut ui, Action::Undo);
    assert_eq!(says(&ui, &id), "To do:|Doing:|Done:");
}

#[test]
fn an_empty_new_card_is_not_kept() {
    let mut ui = Ui::new();
    let id = add(&mut ui, filled(&[&["a"]]), 100.0);
    open(&mut ui, &id);
    press(&mut ui, &[(Key::Enter, CTRL), ESCAPE]);
    assert_eq!(says(&ui, &id), "To do:a|Doing:|Done:");
}

#[test]
fn keys_move_a_card_and_each_move_can_be_undone() {
    let mut ui = Ui::new();
    let id = add(&mut ui, filled(&[&["a", "b"], &["c"]]), 100.0);
    open(&mut ui, &id);
    let start = says(&ui, &id);
    press(&mut ui, &[DOWN, (Key::ArrowDown, ALT)]);
    assert_eq!(says(&ui, &id), "To do:b,a|Doing:c|Done:");
    press(&mut ui, &[(Key::ArrowRight, ALT)]);
    assert_eq!(says(&ui, &id), "To do:b|Doing:c,a|Done:");
    press(&mut ui, &[(Key::ArrowUp, ALT)]);
    assert_eq!(says(&ui, &id), "To do:b|Doing:a,c|Done:");
    press(&mut ui, &[(Key::Z, CTRL), (Key::Z, CTRL), (Key::Z, CTRL)]);
    assert_eq!(says(&ui, &id), start);
    press(&mut ui, &[(Key::Y, CTRL)]);
    assert_eq!(says(&ui, &id), "To do:b,a|Doing:c|Done:");
}

#[test]
fn a_key_moves_a_card_to_the_board_beside() {
    let mut ui = Ui::new();
    let left = add(&mut ui, filled(&[&[], &[], &["a"]]), 100.0);
    let right = add(&mut ui, filled(&[&["b"]]), 800.0);
    open(&mut ui, &left);
    press(&mut ui, &[(Key::ArrowRight, Modifiers::NONE), (Key::ArrowRight, Modifiers::NONE), DOWN]);
    press(&mut ui, &[(Key::ArrowRight, ALT)]);
    ui.settle();
    assert_eq!(
        (says(&ui, &left).as_str(), says(&ui, &right).as_str()),
        ("To do:|Doing:|Done:", "To do:a,b|Doing:|Done:")
    );
    assert_eq!(ui.app.edited(), Some(right.as_str()), "the keyboard went with the card");
    press(&mut ui, &[(Key::ArrowLeft, ALT)]);
    ui.settle();
    assert_eq!(says(&ui, &left), "To do:|Doing:|Done:a");
    act(&mut ui, Action::Undo);
    act(&mut ui, Action::Undo);
    assert_eq!(says(&ui, &left), "To do:|Doing:|Done:a");
    assert_eq!(says(&ui, &right), "To do:b|Doing:|Done:");
}

#[test]
fn columns_are_added_renamed_and_reordered_by_keyboard() {
    let mut ui = Ui::new();
    let id = add(&mut ui, filled(&[&["a"]]), 100.0);
    open(&mut ui, &id);
    ui.text("+");
    ui.frame(vec![]);
    ui.text("Later");
    press(&mut ui, &[ENTER]);
    assert_eq!(says(&ui, &id), "To do:a|Doing:|Done:|Later:");
    press(&mut ui, &[(Key::ArrowLeft, ALT)]);
    assert_eq!(says(&ui, &id), "To do:a|Doing:|Later:|Done:");
    press(&mut ui, &[ENTER, (Key::A, CTRL)]);
    ui.text("Soon");
    press(&mut ui, &[ESCAPE]);
    assert_eq!(says(&ui, &id), "To do:a|Doing:|Soon:|Done:");
    press(&mut ui, &[(Key::Delete, Modifiers::NONE)]);
    assert_eq!(says(&ui, &id), "To do:a|Doing:|Done:", "empty, so nothing to ask");
}

#[test]
fn removing_a_column_with_cards_asks_where_to_put_them() {
    let mut ui = Ui::new();
    let id = add(&mut ui, filled(&[&["a", "b"]]), 100.0);
    open(&mut ui, &id);
    let start = says(&ui, &id);
    press(&mut ui, &[(Key::Delete, Modifiers::NONE)]);
    ui.settle();
    assert!(!ui.texts("Move 2 cards").is_empty(), "the question");
    press(&mut ui, &[ESCAPE]);
    assert_eq!((says(&ui, &id), ui.app.edited()), (start.clone(), Some(id.as_str())));
    press(&mut ui, &[(Key::Delete, Modifiers::NONE), (Key::ArrowRight, Modifiers::NONE), ENTER]);
    assert_eq!(says(&ui, &id), "Doing:|Done:a,b");
    press(&mut ui, &[(Key::Z, CTRL), (Key::Delete, Modifiers::NONE), (Key::Delete, Modifiers::NONE)]);
    assert_eq!(says(&ui, &id), "Doing:|Done:");
    press(&mut ui, &[(Key::Z, CTRL)]);
    assert_eq!(says(&ui, &id), start);
}

#[test]
fn delete_removes_the_card_that_has_the_keyboard() {
    let mut ui = Ui::new();
    let id = add(&mut ui, filled(&[&["a", "b"]]), 100.0);
    open(&mut ui, &id);
    press(&mut ui, &[DOWN, DOWN, (Key::Delete, Modifiers::NONE)]);
    assert_eq!(says(&ui, &id), "To do:a|Doing:|Done:");
    assert!(ui.app.doc.current().object(&id).is_some(), "the key was for the card, not the board");
}

#[test]
fn a_card_is_dragged_between_columns_and_boards_without_taking_the_keyboard() {
    let mut ui = Ui::new();
    let t = ui.add("t", &["raw"], 1500.0);
    ui.wait(&t, "raw ready");
    let left = add(&mut ui, filled(&[&["first", "second"], &["third"]]), 100.0);
    let right = add(&mut ui, filled(&[&["other"]]), 800.0);
    ui.app.activate(Some(&t));
    ui.settle();
    let (first, third) = (word(&ui, "first"), word(&ui, "third"));
    ui.drag(first, pos2(third.x, third.y + 60.0), PointerButton::Primary);
    ui.settle();
    assert_eq!(says(&ui, &left), "To do:second|Doing:third,first|Done:");
    assert_eq!(ui.app.edited(), None);
    let other = word(&ui, "other");
    ui.drag(word(&ui, "second"), pos2(other.x, other.y - 10.0), PointerButton::Primary);
    ui.settle();
    assert_eq!(says(&ui, &left), "To do:|Doing:third,first|Done:");
    assert_eq!(says(&ui, &right), "To do:second,other|Doing:|Done:");
    assert_eq!(ui.rect(&left).x, 100.0, "the board stayed");
    act(&mut ui, Action::Undo);
    assert_eq!(says(&ui, &right), "To do:other|Doing:|Done:");
    assert_eq!(says(&ui, &left), "To do:second|Doing:third,first|Done:");
}

#[test]
fn an_open_board_gives_and_takes_cards_by_drag() {
    let mut ui = Ui::new();
    let left = add(&mut ui, filled(&[&["first"]]), 100.0);
    let right = add(&mut ui, filled(&[&["other"]]), 800.0);
    open(&mut ui, &left);
    let other = word(&ui, "other");
    ui.drag(word(&ui, "first"), pos2(other.x, other.y + 60.0), PointerButton::Primary);
    ui.settle();
    assert_eq!(says(&ui, &right), "To do:other,first|Doing:|Done:");
    open(&mut ui, &right);
    // Opening it moved the view: back to where both show.
    ui.app.doc.current_mut().camera = Camera::default();
    ui.settle();
    let empty = word(&ui, "To do");
    ui.drag(word(&ui, "first"), pos2(empty.x, empty.y + 60.0), PointerButton::Primary);
    ui.settle();
    assert_eq!(says(&ui, &left), "To do:first|Doing:|Done:");
}

#[test]
fn far_away_only_counts_show() {
    let mut ui = Ui::new();
    add(&mut ui, filled(&[&["alpha", "beta"]]), 100.0);
    ui.app.doc.current_mut().camera.zoom = 0.3;
    ui.settle();
    assert!(ui.texts("alpha").is_empty());
    assert!(!ui.texts("2").is_empty());
}

#[test]
fn only_the_cards_in_view_are_drawn_and_the_rest_are_reached_by_wheel_and_keys() {
    let titles: Vec<String> = (0..500).map(|i| format!("card {i:03}")).collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let mut ui = Ui::new();
    let id = add(&mut ui, filled(&[&titles]), 100.0);
    ui.settle();
    assert!(ui.texts("card ").len() < 10);
    assert!(!ui.texts("more").is_empty());
    open(&mut ui, &id);
    let camera = ui.app.doc.current().camera;
    let at = word(&ui, "card 001");
    ui.frame(vec![Event::PointerMoved(at)]);
    ui.wheel(at, -20.0, Modifiers::NONE);
    ui.settle();
    assert!(ui.texts("card 000").is_empty(), "scrolled");
    assert_eq!(ui.app.doc.current().camera, camera, "the wheel was for the column");
    for _ in 0..12 {
        ui.key(Key::ArrowDown, Modifiers::NONE);
    }
    ui.settle();
    assert!(!ui.texts("card 011").is_empty(), "the view follows the keys");
    assert!(ui.texts("card ").len() < 10);
}

#[test]
fn a_spot_is_only_what_the_board_has() {
    assert_eq!(Board::default().clamp(Spot { column: 0, card: Some(3) }).card, None);
}

#[test]
fn a_card_let_go_on_nothing_does_not_jump_later() {
    let mut ui = Ui::new();
    let left = add(&mut ui, filled(&[&["first"]]), 100.0);
    let right = add(&mut ui, filled(&[&["other"]]), 800.0);
    ui.settle();
    ui.drag(word(&ui, "first"), pos2(700.0, 750.0), PointerButton::Primary);
    ui.settle();
    let empty = word(&ui, "other");
    ui.click(pos2(empty.x, empty.y + 150.0));
    ui.settle();
    assert_eq!(says(&ui, &left), "To do:first|Doing:|Done:");
    assert_eq!(says(&ui, &right), "To do:other|Doing:|Done:");
}

#[test]
fn a_card_dropped_on_a_scrolled_board_goes_where_it_was_let_go() {
    let titles: Vec<String> = (0..40).map(|i| format!("card {i:02}")).collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let mut ui = Ui::new();
    add(&mut ui, filled(&[&["held"]]), 100.0);
    let right = add(&mut ui, filled(&[&titles]), 800.0);
    open(&mut ui, &right);
    ui.app.doc.current_mut().camera = Camera::default();
    ui.settle();
    ui.wheel(word(&ui, "card 01"), -20.0, Modifiers::NONE);
    ui.settle();
    let under = word(&ui, "card 16");
    ui.drag(word(&ui, "held"), pos2(under.x, under.y - 5.0), PointerButton::Primary);
    ui.settle();
    assert!(says(&ui, &right).contains("card 15,held,card 16"), "{}", says(&ui, &right));
    assert!(!ui.texts("held").is_empty(), "and the view stays there");
}

#[test]
fn an_empty_new_card_is_not_kept_when_the_board_loses_the_keyboard() {
    let mut ui = Ui::new();
    let id = add(&mut ui, filled(&[&["a"]]), 100.0);
    open(&mut ui, &id);
    press(&mut ui, &[(Key::Enter, CTRL)]);
    ui.click(pos2(1100.0, 750.0));
    ui.settle();
    assert_eq!((says(&ui, &id).as_str(), ui.app.edited()), ("To do:a|Doing:|Done:", None));
}

#[test]
fn a_step_written_another_way_is_checked_not_doubled() {
    let mut ui = Ui::new();
    let id = add(&mut ui, filled(&[&["t\n  * [X] a"]]), 100.0);
    open(&mut ui, &id);
    press(&mut ui, &[DOWN, ENTER, (Key::Enter, CTRL), ESCAPE]);
    let Content::Board(b) = &ui.app.doc.current().object(&id).unwrap().content else { panic!() };
    assert_eq!(b.card(0, 0).unwrap().text.as_str(), "t\n  * [ ] a");
}

#[test]
fn undo_brings_back_a_card_that_a_key_sent_to_another_board() {
    let mut ui = Ui::new();
    let left = add(&mut ui, filled(&[&[], &[], &["a"]]), 100.0);
    let right = add(&mut ui, filled(&[&["b"]]), 800.0);
    open(&mut ui, &left);
    press(&mut ui, &[(Key::ArrowRight, Modifiers::NONE), (Key::ArrowRight, Modifiers::NONE), DOWN]);
    press(&mut ui, &[(Key::ArrowRight, ALT)]);
    ui.settle();
    press(&mut ui, &[(Key::Z, CTRL)]);
    ui.settle();
    assert_eq!(says(&ui, &left), "To do:|Doing:|Done:a");
    assert_eq!(says(&ui, &right), "To do:b|Doing:|Done:");
    assert_eq!(ui.app.edited(), Some(left.as_str()), "the keyboard went back with the card");
    press(&mut ui, &[(Key::Delete, Modifiers::NONE)]);
    assert_eq!(says(&ui, &left), "To do:|Doing:|Done:", "and is on it");
}

#[test]
fn a_head_too_narrow_for_buttons_has_none_to_press() {
    let mut board = filled(&[&["a"]]);
    while board.add_column("c").is_some() {}
    let mut ui = Ui::new();
    let id = add(&mut ui, board, 100.0);
    open(&mut ui, &id);
    let before = says(&ui, &id);
    // Where the buttons would be: the right end of the second head, which is empty.
    let head = ui.at(&id, 0.16, 0.055);
    ui.click(head);
    ui.settle();
    assert_eq!(says(&ui, &id), before);
}
