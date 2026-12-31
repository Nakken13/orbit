//! From one terminal or object to the next without a mouse.

use std::time::Duration;

use eframe::egui::{Key, Modifiers};
use orbit::app::{HEADER, PAD, Start};
use orbit::geometry::{Camera, Rect, point};
use orbit::model::{Group, Session};
use orbit::settings::Action;

use super::objects::{note, says};
use crate::{CTRL, CTRL_SHIFT, Ui, tool};

const NONE: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers::SHIFT;
/// Of a terminal with 40 x 12 cells.
const SIZE: (f64, f64) = (320.0 + 2.0 * PAD, 204.0 + 2.0 * PAD + HEADER);
const KEYS: [Key; 4] = [Key::Home, Key::End, Key::PageUp, Key::PageDown];

fn place(col: usize, row: usize) -> Rect {
    let (x, y) = (col as f64 * (SIZE.0 + 24.0), row as f64 * (SIZE.1 + 24.0));
    Rect::new(100.0 + x, 100.0 + y, SIZE.0, SIZE.1)
}

/// A running terminal that repeats each line after its name.
fn echo(ui: &mut Ui, name: &str, rect: Rect) -> String {
    let id = ui.app.add_session(Session::new(name, tool(&["echo", name]), None, rect), Start::Fresh);
    ui.app.activate(None);
    ui.app.doc.current_mut().camera = Camera::default();
    id
}

/// Rows of running terminals, named from A on.
fn echoes(cols: usize, rows: usize) -> (Ui, Vec<String>) {
    let mut ui = Ui::new();
    let name = |i: usize| char::from(b'A' + i as u8).to_string();
    let ids: Vec<_> = (0..cols * rows).map(|i| echo(&mut ui, &name(i), place(i % cols, i / cols))).collect();
    for (i, id) in ids.iter().enumerate() {
        ui.wait(id, &format!("echo {} ready", name(i)));
    }
    (ui, ids)
}

/// Types a line, which must arrive in this terminal.
fn types(ui: &mut Ui, id: &str, name: &str, line: &str) {
    ui.text(line);
    ui.key(Key::Enter, NONE);
    ui.wait(id, &format!("[{name}] {line}"));
}

fn sees(ui: &Ui, id: &str) -> bool {
    let s = ui.app.doc.current().camera.rect_to_screen(ui.rect(id));
    s.x >= 0.0 && s.y >= 0.0 && s.right() <= 1600.0 && s.bottom() <= 1000.0
}

#[test]
fn the_neighbour_of_a_terminal_in_use_gets_the_keyboard() {
    let (mut ui, ids) = echoes(2, 2);
    ui.app.activate(Some(&ids[0]));
    ui.settle();
    types(&mut ui, &ids[0], "A", "first");
    for (key, i, name) in
        [(Key::End, 1, "B"), (Key::PageDown, 3, "D"), (Key::Home, 2, "C"), (Key::PageUp, 0, "A")]
    {
        ui.key(key, CTRL_SHIFT);
        assert_eq!(ui.app.selected(), [ids[i].as_str()]);
        assert_eq!(ui.texts("Typing").len(), 1, "the sign of the keyboard is on {name}");
        types(&mut ui, &ids[i], name, "moved");
    }
    let all: String = ids.iter().map(|id| ui.screen(id)).collect();
    assert_eq!(all.matches("] moved").count(), 4, "each line arrived once");
    // There is nothing further to the left: the keyboard stays.
    ui.key(Key::Home, CTRL_SHIFT);
    types(&mut ui, &ids[0], "A", "still");
}

#[test]
fn every_terminal_of_a_grid_is_six_keys_away_at_most() {
    let mut ui = Ui::new();
    let ids: Vec<String> =
        (0..16).map(|i| ui.place("t", tool(&["idle"]), None, place(i % 4, i / 4))).collect();
    ui.frame(vec![]);
    for (from, to) in [(0, 15), (15, 0), (3, 12), (12, 3), (5, 10), (9, 2)] {
        ui.app.select(vec![ids[from].clone()]);
        let (dx, dy) = ((to % 4) as i32 - (from % 4) as i32, (to / 4) as i32 - (from / 4) as i32);
        let keys = [(-dx, KEYS[0]), (dx, KEYS[1]), (-dy, KEYS[2]), (dy, KEYS[3])];
        let mut pressed = 0;
        for (n, key) in keys {
            for _ in 0..n.max(0) {
                ui.key(key, CTRL_SHIFT);
                pressed += 1;
            }
        }
        assert!(pressed <= 6 && ui.app.selected() == [ids[to].as_str()], "{from} to {to}");
        assert!(sees(&ui, &ids[to]));
    }
}

#[test]
fn a_neighbour_that_cannot_be_typed_in_is_only_selected() {
    let (mut ui, ids) = echoes(1, 1);
    let words = note(&mut ui, "words", 500.0, 160.0);
    let stopped = ui.place("stopped", tool(&["idle"]), None, place(2, 0));
    ui.app.activate(Some(&ids[0]));
    ui.settle();
    for id in [&words, &stopped] {
        ui.key(Key::End, CTRL_SHIFT);
        assert_eq!(ui.app.selected(), [id.as_str()]);
        assert!(ui.texts("Typing").is_empty());
        ui.text("lost");
    }
    assert_eq!(says(&ui, &words), "words");
    assert!(ui.app.terminal(&stopped).is_none(), "it was not started");
    std::thread::sleep(Duration::from_millis(200));
    assert!(!ui.screen(&ids[0]).contains("lost"));
    ui.key(Key::Home, CTRL_SHIFT);
    ui.key(Key::Home, CTRL_SHIFT);
    types(&mut ui, &ids[0], "A", "back");
}

#[test]
fn a_terminal_too_small_to_read_does_not_get_the_keyboard() {
    let (mut ui, ids) = echoes(2, 1);
    // Clear of the bars.
    ui.app.doc.current_mut().camera = Camera { origin: point(-2000.0, -1500.0), zoom: 0.2 };
    ui.frame(vec![]);
    ui.app.select(vec![ids[0].clone()]);
    let view = ui.app.view_token();
    ui.key(Key::End, CTRL_SHIFT);
    assert_eq!((ui.app.selected(), ui.app.view_token()), ([ids[1].clone()].as_slice(), view));
    ui.text("lost");
    ui.key(Key::ArrowLeft, NONE);
    assert_eq!(ui.app.selected(), [ids[0].as_str()], "the canvas has the keyboard");
    std::thread::sleep(Duration::from_millis(200));
    assert!(!ui.screen(&ids[1]).contains("lost"));
}

#[test]
fn a_step_closes_an_open_menu_and_leaves_its_terminal() {
    for action in [Action::GoRight, Action::GoNext] {
        let (mut ui, ids) = echoes(2, 1);
        ui.menu_at(ui.header(&ids[0]));
        assert_eq!(ui.texts("Select all").len(), 1);
        ui.app.trigger(action);
        ui.settle();
        assert!(ui.texts("Select all").is_empty());
        types(&mut ui, &ids[1], "B", "here");
        assert!(!ui.screen(&ids[0]).contains("here"));
    }
}

#[test]
fn enter_shows_a_terminal_that_a_collapsed_group_hides() {
    let (mut ui, ids) = echoes(1, 1);
    let words = note(&mut ui, "words", 500.0, 160.0);
    ui.app.select(vec![ids[0].clone(), words.clone()]);
    ui.app.trigger(Action::Group);
    ui.frame(vec![]);
    ui.app.doc.current_mut().groups[0].collapsed = true;
    ui.app.select(vec![words]);
    ui.key(Key::Enter, NONE);
    assert_eq!((ui.app.edited(), ui.app.notices().len()), (None, 1));
    ui.app.select(vec![ids[0].clone()]);
    ui.key(Key::Enter, NONE);
    assert!(!ui.app.doc.current().groups[0].collapsed);
    types(&mut ui, &ids[0], "A", "shown");
}

/// At this zoom a terminal is a preview until it is in use.
#[test]
fn a_preview_that_gets_the_keyboard_takes_the_first_letter() {
    for (reduced, x) in [(true, 1.0), (true, 9.0), (false, 1.0), (false, 9.0)] {
        let (mut ui, ids) = echoes(2, 1);
        ui.app.doc.current_mut().session_mut(&ids[1]).unwrap().rect.x *= x;
        ui.app.doc.current_mut().camera = Camera { origin: point(-100.0, -200.0), zoom: 0.55 };
        ui.app.select(vec![ids[0].clone()]);
        std::thread::sleep(Duration::from_millis(100));
        ui.settle();
        ui.app.settings.reduced_motion = reduced;
        ui.frame(vec![]);
        ui.key(Key::End, CTRL_SHIFT);
        ui.until("the camera to rest", |a| !a.camera_flying());
        ui.frame(vec![]);
        assert_eq!(ui.app.doc.current().camera.zoom, 0.55);
        types(&mut ui, &ids[1], "B", "whole");
    }
}

#[test]
fn the_camera_moves_only_as_far_as_the_target_needs() {
    let mut ui = Ui::new();
    let a = ui.place("a", tool(&["idle"]), None, place(0, 0));
    let b = ui.place("b", tool(&["idle"]), None, place(1, 0));
    let c = ui.place("c", tool(&["idle"]), None, Rect::new(1500.0, 100.0, SIZE.0, SIZE.1));
    ui.app.select(vec![a]);
    ui.frame(vec![]);
    let start = ui.app.doc.current().camera;
    ui.key(Key::ArrowRight, NONE);
    assert_eq!((ui.app.selected(), ui.app.doc.current().camera), ([b].as_slice(), start), "in view already");
    ui.key(Key::ArrowRight, NONE);
    let now = ui.app.doc.current().camera;
    assert_eq!((ui.app.selected(), now.zoom, now.origin.y), ([c.clone()].as_slice(), 1.0, start.origin.y));
    let right = now.rect_to_screen(ui.rect(&c)).right();
    assert!((1500.0..1600.0).contains(&right), "just in view: {right}");
}

#[test]
fn arrows_select_on_the_canvas_and_shift_adds() {
    let (mut ui, ids) = echoes(2, 2);
    ui.app.select(vec![ids[0].clone()]);
    ui.key(Key::ArrowRight, NONE);
    assert_eq!(ui.app.selected(), [ids[1].as_str()]);
    assert!(ui.texts("Typing").is_empty(), "arrows leave the keyboard on the canvas");
    ui.key(Key::ArrowDown, SHIFT);
    ui.key(Key::ArrowLeft, SHIFT);
    assert_eq!(ui.app.selected(), [&ids[1], &ids[3], &ids[2]].map(String::as_str));
    // One that is selected already stays so, and is where the next step begins.
    ui.key(Key::ArrowRight, SHIFT);
    assert_eq!(ui.app.selected(), [&ids[1], &ids[2], &ids[3]].map(String::as_str));
    ui.key(Key::ArrowUp, NONE);
    assert_eq!(ui.app.selected(), [ids[1].as_str()]);
}

#[test]
fn arrows_belong_to_the_terminal_in_use() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    let other = ui.place("other", tool(&["idle"]), None, place(1, 0));
    ui.wait(&id, "raw ready");
    ui.app.activate(Some(&id));
    ui.settle();
    ui.key(Key::ArrowRight, NONE);
    ui.wait(&id, "<1b><5b><43>");
    assert_eq!(ui.app.selected(), [id.as_str()]);
    ui.key(Key::End, CTRL_SHIFT);
    assert_eq!(ui.app.selected(), [other.as_str()]);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(ui.screen(&id).matches("<1b>").count(), 1, "the program does not see the shortcut");
}

#[test]
fn enter_types_in_a_terminal_and_edits_an_object() {
    let (mut ui, ids) = echoes(1, 1);
    let words = note(&mut ui, "words", 500.0, 160.0);
    ui.key(Key::Enter, NONE);
    assert_eq!(ui.app.notices(), ["Select a terminal or an object first"]);
    ui.app.select(vec![ids[0].clone()]);
    let view = ui.app.view_token();
    ui.key(Key::Enter, NONE);
    assert_eq!(ui.app.view_token(), view, "it can be read where it is");
    types(&mut ui, &ids[0], "A", "in place");
    assert_eq!(ui.screen(&ids[0]).matches("[A]").count(), 1, "the program did not get the first Enter");

    ui.app.select(vec![ids[0].clone()]);
    ui.frame(vec![]);
    ui.key(Key::ArrowRight, NONE);
    ui.key(Key::Enter, NONE);
    assert_eq!(ui.app.edited(), Some(words.as_str()));
    ui.key(Key::End, CTRL);
    ui.text(" more");
    assert_eq!(says(&ui, &words), "words more");
    // In a text these keys select, and what is typed next replaces it.
    ui.key(Key::Home, CTRL_SHIFT);
    ui.text("other");
    assert_eq!((ui.app.edited(), says(&ui, &words).as_str()), (Some(words.as_str()), "other"));
    // Leaving with the keyboard ends the edit, which stays one step.
    ui.key(Key::Space, CTRL_SHIFT);
    assert_eq!(ui.app.edited(), None);
    types(&mut ui, &ids[0], "A", "left");
    assert_eq!(says(&ui, &words), "other");
    ui.app.trigger(Action::Undo);
    ui.frame(vec![]);
    assert_eq!(says(&ui, &words), "words");
}

#[test]
fn enter_on_a_terminal_too_small_to_read_goes_to_it() {
    let (mut ui, ids) = echoes(2, 1);
    ui.app.doc.current_mut().camera.zoom = 0.2;
    ui.app.select(vec![ids[1].clone()]);
    ui.frame(vec![]);
    ui.key(Key::Enter, NONE);
    ui.settle();
    assert!(ui.app.doc.current().camera.zoom > 1.0 && sees(&ui, &ids[1]));
    types(&mut ui, &ids[1], "B", "near");
}

#[test]
fn reading_order_goes_through_a_group_before_it_leaves() {
    let mut ui = Ui::new();
    let mut add = |name: &str, col, row| ui.place(name, tool(&["idle"]), None, place(col, row));
    // The group has the first two columns, and a loose terminal stands beside each of its rows.
    let [a, b, c, d] = [add("a", 0, 0), add("b", 1, 0), add("c", 0, 1), add("d", 1, 1)];
    let [e, f] = [add("e", 3, 0), add("f", 3, 1)];
    let w = ui.app.doc.current_mut();
    let g = Group::new("Group", Rect::new(0.0, 0.0, 1.0, 1.0));
    for id in [&a, &b, &c, &d] {
        w.session_mut(id).unwrap().group = Some(g.id.clone());
    }
    let group = g.id.clone();
    w.groups.push(g);
    w.fit_group(&group);
    ui.app.select(vec![a.clone()]);
    ui.frame(vec![]);
    let order = [&b, &c, &d, &e, &f, &a];
    for id in order {
        ui.key(Key::Space, CTRL_SHIFT);
        assert_eq!(ui.app.selected(), [id.as_str()]);
    }
    for id in order.iter().rev().skip(1) {
        ui.key(Key::Backspace, CTRL_SHIFT);
        assert_eq!(ui.app.selected(), [id.as_str()]);
    }
    // What a collapsed group hides is left out.
    ui.app.doc.current_mut().groups[0].collapsed = true;
    ui.app.select(vec![e.clone()]);
    ui.key(Key::Space, CTRL_SHIFT);
    ui.key(Key::Space, CTRL_SHIFT);
    assert_eq!(ui.app.selected(), [e.as_str()]);
}

#[test]
fn frames_in_the_same_place_follow_each_other() {
    let mut ui = Ui::new();
    let ids: Vec<String> = (0..3).map(|_| ui.place("t", tool(&["idle"]), None, place(0, 0))).collect();
    for key in [Key::Space, Key::End] {
        ui.app.select(vec![ids.iter().min().unwrap().clone()]);
        ui.frame(vec![]);
        let mut seen = vec![ui.app.selected()[0].clone()];
        for _ in 0..2 {
            ui.key(key, CTRL_SHIFT);
            let now = ui.app.selected()[0].clone();
            let top = ui.app.under(ui.at(&now, 0.5, 0.5));
            assert_eq!(top.as_ref(), Some(&now), "it is in front");
            assert!(!seen.contains(&now), "{key:?}");
            seen.push(now);
        }
    }
}

#[test]
fn the_first_step_takes_what_is_nearest_to_the_middle_of_the_view() {
    let mut ui = Ui::new();
    let far = ui.place("far", tool(&["idle"]), None, place(0, 0));
    let near = ui.place("near", tool(&["idle"]), None, Rect::new(700.0, 400.0, SIZE.0, SIZE.1));
    ui.frame(vec![]);
    for (key, m) in [(Key::ArrowLeft, NONE), (Key::ArrowDown, SHIFT), (Key::Home, CTRL_SHIFT)] {
        ui.app.select(Vec::new());
        ui.key(key, m);
        assert_eq!(ui.app.selected(), [near.as_str()], "{key:?}");
    }
    ui.key(Key::ArrowLeft, NONE);
    assert_eq!(ui.app.selected(), [far.as_str()]);
    // An empty canvas has nowhere to go.
    ui.app.doc.current_mut().sessions.clear();
    ui.app.select(Vec::new());
    for (key, m) in [(Key::ArrowLeft, NONE), (Key::Home, CTRL_SHIFT), (Key::Space, CTRL_SHIFT)] {
        ui.key(key, m);
    }
    assert!(ui.app.selected().is_empty() && ui.app.notices().is_empty());
}

#[test]
fn a_step_during_a_flight_goes_on_from_its_target() {
    let (mut ui, ids) = echoes(3, 1);
    ui.app.doc.current_mut().sessions.iter_mut().for_each(|s| s.rect.x *= 5.0);
    ui.app.doc.current_mut().camera.origin = point(400.0, 0.0);
    ui.app.activate(Some(&ids[0]));
    ui.settle();
    ui.app.settings.reduced_motion = false;
    ui.frame(vec![]);
    ui.app.trigger(Action::GoRight);
    ui.frame(vec![]);
    assert!(ui.app.camera_flying());
    ui.app.trigger(Action::GoRight);
    ui.until("the camera to rest", |a| !a.camera_flying());
    ui.settle();
    assert!(ui.app.selected() == [ids[2].as_str()] && sees(&ui, &ids[2]));
    types(&mut ui, &ids[2], "C", "arrived");
}
