//! Objects beside terminals: one selection, and edits of both together.

use eframe::egui::{Event, Modifiers, PointerButton, Pos2, Vec2, pos2, vec2};
use orbit::geometry::{Rect, point};
use orbit::model::Group;
use orbit::objects::{Content, Object, Text};
use orbit::settings::Action;

use crate::{CTRL, Ui};

pub fn note(ui: &mut Ui, text: &str, x: f64, y: f64) -> String {
    let content = Content::Text(Text::new(text).unwrap().into());
    let o = Object::new(content, Rect::new(x, y, 200.0, 120.0));
    let id = o.id.clone();
    ui.app.doc.current_mut().add_object(o);
    ui.frame(vec![]);
    id
}

pub fn act(ui: &mut Ui, action: Action) {
    ui.app.trigger(action);
    ui.frame(vec![]);
}

pub fn apart(rects: &[Rect]) -> bool {
    rects.iter().enumerate().all(|(i, a)| rects[i + 1..].iter().all(|b| !a.intersects(b)))
}

fn drag(ui: &mut Ui, from: Pos2, by: Vec2) {
    ui.drag(from, from + by, PointerButton::Primary);
}

fn shifted(from: Rect, to: Rect, by: Vec2) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() < 0.01;
    near(to.x - from.x, by.x.into())
        && near(to.y - from.y, by.y.into())
        && near(to.w, from.w)
        && near(to.h, from.h)
}

#[test]
fn a_mixed_selection_moves_together_and_undo_is_one_step() {
    let mut ui = Ui::new();
    let t = ui.add("t", &["idle"], 100.0);
    let (a, b) = (note(&mut ui, "a", 600.0, 100.0), note(&mut ui, "b", 900.0, 100.0));
    let before = [&t, &a, &b].map(|id| ui.rect(id));
    ui.app.select(vec![t.clone(), a.clone()]);
    let (from, by) = (ui.at(&a, 0.5, 0.5), vec2(30.0, 200.0));
    drag(&mut ui, from, by);
    assert!(shifted(before[0], ui.rect(&t), by), "the terminal");
    assert!(shifted(before[1], ui.rect(&a), by), "the object");
    assert_eq!(ui.rect(&b), before[2], "not selected");
    act(&mut ui, Action::Undo);
    assert_eq!([&t, &a, &b].map(|id| ui.rect(id)), before);
    act(&mut ui, Action::Redo);
    assert!(shifted(before[0], ui.rect(&t), by) && shifted(before[1], ui.rect(&a), by));
}

#[test]
fn a_terminal_takes_the_selected_objects_with_it() {
    let mut ui = Ui::new();
    let t = ui.add("t", &["idle"], 100.0);
    let a = note(&mut ui, "a", 600.0, 100.0);
    let before = ui.rect(&a);
    ui.app.select(vec![t.clone(), a.clone()]);
    let (from, by) = (ui.header(&t), vec2(30.0, 200.0));
    drag(&mut ui, from, by);
    assert!(shifted(before, ui.rect(&a), by));
}

#[test]
fn a_click_selects_an_object_and_a_drag_of_another_moves_that_one_only() {
    let mut ui = Ui::new();
    let (a, b) = (note(&mut ui, "a", 100.0, 200.0), note(&mut ui, "b", 500.0, 200.0));
    ui.click(ui.at(&a, 0.5, 0.5));
    assert_eq!(ui.app.selected(), [a.as_str()]);
    ui.modifiers = CTRL;
    ui.click(ui.at(&b, 0.5, 0.5));
    ui.modifiers = Modifiers::NONE;
    assert_eq!(ui.app.selected(), [a.clone(), b.clone()]);
    ui.click(ui.at(&b, 0.5, 0.5));
    assert_eq!(ui.app.selected(), [b.as_str()], "a plain click narrows the selection");
    let (from, was) = (ui.at(&a, 0.5, 0.5), ui.rect(&b));
    drag(&mut ui, from, vec2(0.0, 150.0));
    assert_eq!((ui.app.selected(), ui.rect(&b)), (&[a][..], was));
}

#[test]
fn the_pointer_reaches_what_is_on_top() {
    let mut ui = Ui::new();
    let t = ui.add("t", &["idle"], 100.0);
    // Over the lower right part of the terminal.
    let n = note(&mut ui, "n", 300.0, 250.0);
    let over = pos2(350.0, 300.0);
    ui.click(over);
    assert_eq!(ui.app.selected(), [n.as_str()]);
    // Pressing the terminal brings it to the front, over the object.
    ui.click(ui.at(&t, 0.2, 0.5));
    ui.click(over);
    assert_eq!(ui.app.selected(), [t]);
    ui.click(ui.at(&n, 0.9, 0.9));
    ui.click(over);
    assert_eq!(ui.app.selected(), [n]);
}

#[test]
fn a_marquee_takes_objects_too() {
    let mut ui = Ui::new();
    let t = ui.add("t", &["idle"], 200.0);
    let (a, _far) = (note(&mut ui, "a", 650.0, 150.0), note(&mut ui, "far", 1200.0, 600.0));
    ui.drag(pos2(150.0, 80.0), pos2(700.0, 400.0), PointerButton::Primary);
    let mut both = ui.app.selected().to_vec();
    both.sort();
    let mut expected = vec![t, a];
    expected.sort();
    assert_eq!(both, expected);
}

#[test]
fn a_dragged_group_takes_its_objects_with_it() {
    let mut ui = Ui::new();
    let n = note(&mut ui, "n", 300.0, 300.0);
    let w = ui.app.doc.current_mut();
    let g = Group::new("Ideas", w.objects[0].rect);
    w.objects[0].group = Some(g.id.clone());
    let title = pos2(g.rect.x as f32 + 100.0, g.rect.y as f32 + 15.0);
    w.groups.push(g);
    ui.frame(vec![]);
    let (before, by) = (ui.rect(&n), vec2(40.0, 200.0));
    drag(&mut ui, title, by);
    assert!(shifted(before, ui.rect(&n), by));
    act(&mut ui, Action::Undo);
    assert_eq!(ui.rect(&n), before);
}

#[test]
fn a_moving_frame_snaps_to_objects() {
    let mut ui = Ui::new();
    ui.app.settings.snapping = true;
    let (a, b) = (note(&mut ui, "a", 200.0, 100.0), note(&mut ui, "b", 700.0, 500.0));
    let from = ui.at(&b, 0.5, 0.5);
    drag(&mut ui, from, vec2(-496.0, 0.0));
    assert_eq!(ui.rect(&b).x, ui.rect(&a).x, "4 points beside the edge of the other");
}

#[test]
fn objects_without_terminals_are_not_an_empty_workspace() {
    let mut ui = Ui::new();
    ui.settle();
    assert_eq!(ui.texts("Open your first terminal").len(), 1);
    note(&mut ui, "a", 200.0, 100.0);
    ui.settle();
    assert_eq!(ui.texts("Open your first terminal").len(), 0);
}

/// Where the right edge of a frame is held.
fn right_edge(ui: &Ui, id: &str) -> Pos2 {
    ui.at(id, 1.0, 0.5) - vec2(1.0, 0.0)
}

#[test]
fn resizing_one_of_several_resizes_all_and_undo_is_one_step() {
    let mut ui = Ui::new();
    let t = ui.add("t", &["size", "30"], 100.0);
    ui.wait(&t, "size 40x12");
    let (a, b) = (note(&mut ui, "a", 600.0, 100.0), note(&mut ui, "b", 1000.0, 100.0));
    let before = [&t, &a, &b].map(|id| ui.rect(id));
    ui.app.select(vec![t.clone(), a.clone()]);
    let from = right_edge(&ui, &a);
    drag(&mut ui, from, vec2(80.0, 0.0));
    assert_eq!(ui.rect(&a), Rect { w: before[1].w + 80.0, ..before[1] });
    assert_eq!(ui.rect(&t), Rect { w: before[0].w + 80.0, ..before[0] }, "10 whole cells");
    assert_eq!(ui.rect(&b), before[2]);
    ui.wait(&t, "size 50x12");
    act(&mut ui, Action::Undo);
    assert_eq!([&t, &a, &b].map(|id| ui.rect(id)), before);
}

#[test]
fn an_object_keeps_a_smallest_size_and_its_other_edge() {
    let mut ui = Ui::new();
    let a = note(&mut ui, "a", 600.0, 300.0);
    let before = ui.rect(&a);
    let left = ui.at(&a, 0.0, 0.5) + vec2(1.0, 0.0);
    drag(&mut ui, left, vec2(900.0, 0.0));
    let after = ui.rect(&a);
    assert!(after.w >= 40.0 && after.w < before.w, "{after:?}");
    assert_eq!(after.right(), before.right());
}

#[test]
fn an_edge_brought_back_leaves_the_size_as_it_was() {
    let mut ui = Ui::new();
    let a = note(&mut ui, "a", 600.0, 300.0);
    let (before, from) = (ui.rect(&a), right_edge(&ui, &a));
    ui.button(from, PointerButton::Primary, true);
    ui.frame(vec![Event::PointerMoved(from + vec2(90.0, 0.0))]);
    assert_eq!(ui.rect(&a).w, before.w + 90.0);
    ui.frame(vec![Event::PointerMoved(from)]);
    ui.button(from, PointerButton::Primary, false);
    assert_eq!(ui.rect(&a), before);
}

#[test]
fn the_words_stay_where_they_are_when_the_edit_begins() {
    let mut ui = Ui::new();
    let a = note(&mut ui, "Some words", 600.0, 300.0);
    ui.settle();
    let before = ui.texts("Some words")[0];
    double_click_on(&mut ui, &a);
    ui.settle();
    assert_eq!(ui.app.edited(), Some(a.as_str()));
    let during = ui.texts("Some words")[0];
    assert!(before.distance(during) < 1.0, "from {before} to {during}");
}

/// A running terminal and two objects, all selected.
fn running_mix() -> (Ui, String, [String; 2]) {
    let mut ui = Ui::new();
    let t = ui.add("server", &["echo", "S"], 100.0);
    ui.wait(&t, "echo S ready");
    let notes = [note(&mut ui, "a", 600.0, 100.0), note(&mut ui, "b", 900.0, 100.0)];
    ui.app.select(vec![t.clone(), notes[0].clone(), notes[1].clone()]);
    (ui, t, notes)
}

#[test]
fn a_refused_deletion_of_a_mixed_selection_deletes_nothing() {
    let (mut ui, t, notes) = running_mix();
    let before = ui.app.doc.clone();
    ui.show(Action::CloseTerminal);
    assert_eq!(ui.texts("Close server and delete 2 objects?").len(), 1);
    ui.click_text("Cancel");
    assert!(!ui.app.dialog_open());
    assert_eq!(ui.app.doc, before);
    assert!(ui.app.terminal(&t).is_some_and(|t| t.pty().is_running()));
    assert_eq!(ui.app.selected().len(), 1 + notes.len());
}

#[test]
fn undo_of_a_mixed_deletion_brings_all_objects_back_in_one_step() {
    let (mut ui, t, notes) = running_mix();
    let sorted = |ui: &Ui| {
        let mut all = ui.app.doc.current().objects.clone();
        all.sort_by(|a, b| a.id.cmp(&b.id));
        all
    };
    let before = sorted(&ui);
    ui.show(Action::CloseTerminal);
    ui.click_text("Close and delete");
    let w = ui.app.doc.current();
    assert!(w.is_empty());
    assert!(ui.app.selected().is_empty());
    act(&mut ui, Action::Undo);
    assert_eq!(sorted(&ui), before);
    let w = ui.app.doc.current();
    assert!(w.session(&t).is_none(), "undo never starts a program again");
    assert!(notes.iter().all(|n| w.object(n).is_some()));
}

#[test]
fn objects_alone_are_deleted_without_a_question() {
    let mut ui = Ui::new();
    let (a, b) = (note(&mut ui, "a", 100.0, 200.0), note(&mut ui, "b", 500.0, 200.0));
    ui.app.select(vec![a.clone()]);
    act(&mut ui, Action::CloseTerminal);
    assert!(!ui.app.dialog_open());
    let w = ui.app.doc.current();
    assert!(w.object(&a).is_none() && w.object(&b).is_some());
    act(&mut ui, Action::Undo);
    assert!(ui.app.doc.current().object(&a).is_some());
    act(&mut ui, Action::Redo);
    assert!(ui.app.selected().is_empty() && ui.app.doc.current().object(&a).is_none());
}

#[test]
fn duplicates_of_a_mixed_selection_keep_its_arrangement() {
    let mut ui = Ui::new();
    let t = ui.add("t", &["idle"], 100.0);
    let a = note(&mut ui, "a", 600.0, 150.0);
    let (rt, ra) = (ui.rect(&t), ui.rect(&a));
    ui.app.select(vec![t.clone(), a.clone()]);
    act(&mut ui, Action::Duplicate);
    let w = ui.app.doc.current();
    assert_eq!((w.sessions.len(), w.objects.len()), (2, 2));
    let copies = ui.app.selected().to_vec();
    assert!(copies.len() == 2 && !copies.contains(&t) && !copies.contains(&a), "the copies are selected");
    let (nt, na) = (w.sessions.iter().find(|s| s.id != t).unwrap(), &w.objects[1]);
    assert_eq!((na.rect.x - nt.rect.x, na.rect.y - nt.rect.y), (ra.x - rt.x, ra.y - rt.y));
    assert_eq!(na.content, w.objects[0].content);
    assert!([rt, ra].iter().all(|r| !r.intersects(&nt.rect) && !r.intersects(&na.rect)));
    act(&mut ui, Action::Undo);
    let w = ui.app.doc.current();
    assert_eq!((w.sessions.len(), w.objects.len()), (2, 1), "undo ends no program");
}

/// Two terminals that are not running, two objects, and a group that holds only the second one.
fn with_a_group_of_objects() -> (Ui, [String; 2], [String; 2], String) {
    let mut ui = Ui::new();
    let mut shell = |x| ui.place("t", crate::tool(&["idle"]), None, Rect::new(x, 100.0, 340.0, 250.0));
    let shells = [shell(100.0), shell(500.0)];
    let notes = [note(&mut ui, "a", 100.0, 420.0), note(&mut ui, "b", 900.0, 420.0)];
    let w = ui.app.doc.current_mut();
    let g = Group::new("Ideas", w.objects[1].rect);
    let id = g.id.clone();
    w.objects[1].group = Some(id.clone());
    w.groups.push(g);
    ui.frame(vec![]);
    (ui, shells, notes, id)
}

#[test]
fn grouping_takes_objects_and_keeps_groups_that_hold_only_objects() {
    let (mut ui, shells, notes, ideas) = with_a_group_of_objects();
    ui.app.select(vec![shells[0].clone(), shells[1].clone(), notes[0].clone()]);
    act(&mut ui, Action::Group);
    let w = ui.app.doc.current();
    assert_eq!(w.groups.len(), 2);
    let new = w.groups.iter().find(|g| g.id != ideas).unwrap();
    assert_eq!(w.object(&notes[0]).unwrap().group.as_ref(), Some(&new.id));
    assert_eq!(w.object(&notes[1]).unwrap().group.as_ref(), Some(&ideas));
    let r = ui.rect(&notes[0]);
    assert!(new.rect.x < r.x && new.rect.bottom() > r.bottom(), "the frame surrounds the object");
    act(&mut ui, Action::Undo);
    let w = ui.app.doc.current();
    assert!(w.groups.len() == 1 && w.object(&notes[0]).unwrap().group.is_none());
}

#[test]
fn a_group_of_objects_is_duplicated_and_ungrouped_with_them() {
    let (mut ui, _, notes, ideas) = with_a_group_of_objects();
    let g = ui.app.doc.current().groups[0].rect;
    let title = pos2(g.x as f32 + 150.0, g.y as f32 + 15.0);
    ui.menu_at(title);
    ui.click_text("Duplicate configuration");
    let w = ui.app.doc.current();
    assert_eq!((w.groups.len(), w.objects.len()), (2, 3));
    let copy = &w.objects[2];
    assert_eq!(copy.group.as_ref(), Some(&w.groups[1].id));
    assert_ne!(copy.id, notes[1]);
    ui.app.doc.current_mut().camera = Default::default();
    ui.frame(vec![]);
    ui.menu_at(title);
    ui.click_text("Ungroup");
    let w = ui.app.doc.current();
    assert!(w.group(&ideas).is_none() && w.object(&notes[1]).unwrap().group.is_none());
}

#[test]
fn arranging_places_objects_beside_terminals() {
    let (mut ui, shells, notes, _) = with_a_group_of_objects();
    let apart = |ui: &Ui, ids: &[&String]| apart(&ids.iter().map(|id| ui.rect(id)).collect::<Vec<_>>());
    let all = [&shells[0], &shells[1], &notes[0], &notes[1]];
    // Everything on one pile, first chosen, then as the whole workspace.
    for chosen in [vec![shells[0].clone(), shells[1].clone(), notes[0].clone()], vec![]] {
        let w = ui.app.doc.current_mut();
        w.frames_mut().for_each(|(id, r, _)| {
            if *id != *notes[1] {
                (r.x, r.y) = (100.0, 100.0);
            }
        });
        let whole = chosen.is_empty();
        ui.app.select(chosen);
        act(&mut ui, Action::Arrange);
        assert!(apart(&ui, if whole { &all[..] } else { &all[..3] }), "whole workspace: {whole}");
    }
}

#[test]
fn the_menu_of_an_object_changes_its_height_and_deletes_it() {
    let mut ui = Ui::new();
    let (a, b) = (note(&mut ui, "a", 300.0, 300.0), note(&mut ui, "b", 400.0, 340.0));
    let top = |ui: &Ui| ui.app.doc.current().stack().last().unwrap().id().to_owned();
    assert_eq!(top(&ui), b);
    ui.menu_at(ui.at(&a, 0.1, 0.2));
    ui.click_text("Bring to front");
    assert_eq!(top(&ui), a);
    ui.menu_at(ui.at(&a, 0.1, 0.2));
    ui.click_text("Send to back");
    assert_eq!(top(&ui), b);
    ui.menu_at(ui.at(&a, 0.1, 0.2));
    ui.click_text("Delete");
    let w = ui.app.doc.current();
    assert!(w.object(&a).is_none() && w.object(&b).is_some());
}

#[test]
fn a_whole_selection_comes_to_the_front_in_its_order() {
    let mut ui = Ui::new();
    let [a, b, c] = [100.0, 400.0, 700.0].map(|x| note(&mut ui, "n", x, 300.0));
    ui.app.select(vec![b.clone(), a.clone()]);
    ui.menu_at(ui.at(&a, 0.5, 0.5));
    ui.click_text("Bring to front");
    let pile: Vec<String> = ui.app.doc.current().stack().iter().map(|i| i.id().to_owned()).collect();
    assert_eq!(pile, [c.clone(), a.clone(), b.clone()]);
    ui.menu_at(ui.at(&a, 0.5, 0.5));
    ui.click_text("Send to back");
    let pile: Vec<String> = ui.app.doc.current().stack().iter().map(|i| i.id().to_owned()).collect();
    assert_eq!(pile, [a, b, c]);
}

#[test]
fn actions_are_named_after_what_is_selected() {
    let mut ui = Ui::new();
    let t = ui.add("t", &["idle"], 100.0);
    let a = note(&mut ui, "a", 600.0, 300.0);
    for (chosen, name, other) in [(&t, "Close terminal", "Delete"), (&a, "Delete", "Close terminal")] {
        ui.app.select(vec![chosen.clone()]);
        ui.show(Action::Palette);
        ui.text(name);
        ui.settle();
        assert_eq!((ui.texts(name).len(), ui.texts(other).len()), (2, 0), "typed and found: {name}");
        ui.key(eframe::egui::Key::Escape, Modifiers::NONE);
    }
}

#[test]
fn deleting_a_workspace_counts_its_objects() {
    let mut ui = Ui::new();
    ui.app.doc.workspaces.push(orbit::model::Workspace::new("Other"));
    note(&mut ui, "a", 100.0, 300.0);
    note(&mut ui, "b", 400.0, 300.0);
    ui.click_text("Personal");
    ui.click_text("Delete workspace");
    ui.wait_text("0 terminals and 2 objects");
}

pub fn says(ui: &Ui, id: &str) -> String {
    match &ui.app.doc.current().object(id).unwrap().content {
        Content::Text(note) => note.text.as_str().to_owned(),
        Content::Checklist(list) => list.to_note().text.as_str().to_owned(),
        Content::Document(orbit::objects::Document::Own { text }) => text.as_str().to_owned(),
        Content::Document(doc) => doc.title().to_owned(),
        Content::Snippet(snippet) => snippet.code.as_str().to_owned(),
        Content::Link(link) => link.title().to_owned(),
        Content::Board(board) => board
            .columns()
            .iter()
            .map(|c| {
                let titles: Vec<_> = c.cards.iter().map(|c| c.title()).collect();
                format!("{}:{}", c.name.as_str(), titles.join(","))
            })
            .collect::<Vec<_>>()
            .join("|"),
        Content::Unknown(raw) => raw.json().to_owned(),
    }
}

pub fn double_click(ui: &mut Ui, at: Pos2) {
    ui.click(at);
    ui.button(at, PointerButton::Primary, true);
    ui.button(at, PointerButton::Primary, false);
}

pub fn double_click_on(ui: &mut Ui, id: &str) {
    double_click(ui, ui.at(id, 0.5, 0.5));
}

/// Copying objects and pasting them. `canvas::objects::clipboard` selects these tests.
mod clipboard {
    use eframe::egui::Key;

    use super::*;

    fn copied(ui: &mut Ui, ids: Vec<String>) -> String {
        ui.app.select(ids);
        ui.key(Key::C, CTRL);
        ui.app.test_clipboard.clone().unwrap()
    }

    #[test]
    fn copies_have_a_new_identity_and_the_same_arrangement() {
        let mut ui = Ui::new();
        let t = ui.add("secret name", &["idle"], 100.0);
        let (a, b) = (note(&mut ui, "first", 600.0, 100.0), note(&mut ui, "second", 900.0, 180.0));
        let text = copied(&mut ui, vec![t, a.clone(), b.clone()]);
        assert!(!text.contains("secret name") && !text.contains("orbit-fixture"), "no terminal in it");
        ui.key(Key::V, CTRL);
        let w = ui.app.doc.current();
        assert_eq!((w.sessions.len(), w.objects.len()), (1, 4));
        let new: Vec<&Object> = w.objects.iter().filter(|o| o.id != a && o.id != b).collect();
        assert_eq!((says(&ui, &new[0].id), says(&ui, &new[1].id)), ("first".into(), "second".into()));
        let apart = (new[1].rect.x - new[0].rect.x, new[1].rect.y - new[0].rect.y);
        assert_eq!(apart, (300.0, 80.0));
        assert_eq!(ui.app.selected(), [new[0].id.clone(), new[1].id.clone()]);
        act(&mut ui, Action::Undo);
        assert_eq!(ui.app.doc.current().objects.len(), 2, "one step");
    }

    #[test]
    fn pasting_twice_places_copies_side_by_side_and_a_held_key_pastes_once() {
        let mut ui = Ui::new();
        let a = note(&mut ui, "a", 600.0, 100.0);
        copied(&mut ui, vec![a]);
        ui.key(Key::V, CTRL);
        for _ in 0..4 {
            ui.frame(vec![crate::press(Key::V, true, CTRL)]);
        }
        let all: Vec<Rect> = ui.app.doc.current().objects.iter().map(|o| o.rect).collect();
        assert_eq!(all.len(), 3);
        assert!(apart(&all));
    }

    #[test]
    fn a_terminal_or_a_text_field_keeps_the_clipboard_for_itself() {
        let mut ui = Ui::new();
        let t = ui.add("t", &["raw"], 100.0);
        ui.wait(&t, "raw ready");
        let a = note(&mut ui, "a", 600.0, 100.0);
        copied(&mut ui, vec![a.clone()]);
        let objects = |ui: &Ui| ui.app.doc.current().objects.len();
        ui.app.activate(Some(&t));
        for m in [CTRL, crate::CTRL_SHIFT] {
            ui.key(Key::V, m);
            assert_eq!(objects(&ui), 1, "the terminal was active");
        }
        ui.app.activate(None);
        ui.app.select(vec![a.clone()]);
        double_click_on(&mut ui, &a);
        assert_eq!(ui.app.edited(), Some(a.as_str()));
        ui.app.test_clipboard = Some("plain".into());
        ui.key(Key::V, CTRL);
        ui.key(Key::V, crate::CTRL_SHIFT);
        assert_eq!(objects(&ui), 1, "a text was edited");
        assert!(says(&ui, &a).contains("plain"));
        ui.show(Action::Palette);
        ui.key(Key::V, CTRL);
        assert_eq!(objects(&ui), 1, "a dialog was open");
    }

    #[test]
    fn the_menus_copy_and_paste_on_the_canvas_beside_an_active_terminal() {
        let mut ui = Ui::new();
        let t = ui.add("t", &["raw"], 100.0);
        ui.wait(&t, "raw ready");
        let a = note(&mut ui, "a", 600.0, 100.0);
        let idle = ui.screen(&t);
        ui.app.activate(Some(&t));
        ui.menu_at(ui.at(&a, 0.5, 0.5));
        ui.click_text("Copy");
        ui.app.activate(Some(&t));
        ui.menu_at(pos2(1200.0, 700.0));
        ui.click_text("Paste");
        assert!(!ui.app.dialog_open(), "no question about lines for the terminal");
        assert_eq!((ui.app.doc.current().objects.len(), ui.screen(&t)), (2, idle));
    }

    #[test]
    fn a_copy_says_that_it_leaves_terminals_out() {
        let mut ui = Ui::new();
        let t = ui.add("t", &["idle"], 100.0);
        let a = note(&mut ui, "a", 600.0, 100.0);
        ui.app.test_clipboard = Some("before".into());
        assert_eq!(copied(&mut ui, vec![t.clone()]), "before");
        ui.wait_text("Terminals cannot be copied");
        assert!(copied(&mut ui, vec![t, a]).contains("orbit_objects"));
        ui.wait_text("Copied without the terminals");
    }

    #[test]
    fn a_damaged_or_foreign_copy_of_objects_changes_nothing() {
        let mut ui = Ui::new();
        let a = note(&mut ui, "a", 600.0, 100.0);
        let ours = copied(&mut ui, vec![a]);
        let before = ui.app.doc.clone();
        let place = r#"{"x":1e300,"y":0.0,"w":-5.0,"h":10.0}"#;
        let bad_rect = format!(
            r#"{{"orbit_objects":1,"objects":[{{"rect":{place},"content":{{"kind":"text","text":"x"}}}}]}}"#
        );
        let one = &ours[ours.find("[{").unwrap() + 1..ours.rfind(']').unwrap()];
        let many = format!(r#"{{"orbit_objects":1,"objects":[{}]}}"#, vec![one; 3000].join(","));
        let newer = ours.replacen("\"orbit_objects\":1", "\"orbit_objects\":99", 1);
        for text in ["", " \n", r#"{"orbit_objects":1}"#, &ours[..ours.len() - 2], &bad_rect, &many, &newer] {
            ui.app.test_clipboard = Some(text.to_owned());
            ui.key(Key::V, CTRL);
            assert_eq!(ui.app.doc, before, "{}", &text[..text.len().min(80)]);
        }
        ui.app.test_clipboard = Some(ours);
        ui.key(Key::V, CTRL);
        assert_eq!(ui.app.doc.current().objects.len(), 2, "the test text itself is good");
    }

    #[test]
    fn an_object_of_a_newer_orbit_survives_a_copy() {
        let mut ui = Ui::new();
        let json = r#"{"kind":"hologram","depth":3}"#;
        let content: Content = serde_json::from_str(json).unwrap();
        let o = Object::new(content, Rect::new(600.0, 100.0, 200.0, 120.0));
        let id = o.id.clone();
        ui.app.doc.current_mut().add_object(o);
        ui.frame(vec![]);
        copied(&mut ui, vec![id.clone()]);
        ui.key(Key::V, CTRL);
        let copy = ui.app.selected()[0].clone();
        assert_ne!(copy, id);
        assert_eq!(says(&ui, &copy), json);
        double_click_on(&mut ui, &copy);
        assert_eq!(ui.app.edited(), None, "nothing to edit in it");
        ui.frame(vec![Event::Text("x".into())]);
        assert_eq!(says(&ui, &copy), json);
    }
}

/// The menu of a double click on empty space. `canvas::objects::create` selects these tests.
mod create {
    use eframe::egui::Key;

    use super::*;

    // High enough for the menu to open below the click.
    const FREE: Pos2 = pos2(1100.0, 560.0);

    /// A terminal that no longer says "Opening", which would pass for the button "Open".
    fn ready(ui: &mut Ui) {
        let t = ui.add("t", &["echo", "A"], 100.0);
        ui.wait(&t, "echo A ready");
    }

    fn opened() -> Ui {
        let mut ui = Ui::new();
        ready(&mut ui);
        double_click(&mut ui, FREE);
        ui.settle();
        for entry in ["Terminal", "Claude", "Note"] {
            assert_eq!(ui.texts(entry).iter().filter(|p| p.distance(FREE) < 200.0).count(), 1, "{entry}");
        }
        ui
    }

    #[test]
    fn a_note_is_made_with_the_keyboard_where_the_click_was() {
        let mut ui = opened();
        assert!(ui.focus().is_some(), "the first entry has the keyboard");
        ui.key(Key::ArrowDown, Modifiers::NONE);
        ui.key(Key::ArrowDown, Modifiers::NONE);
        ui.key(Key::Enter, Modifiers::NONE);
        ui.settle();
        let w = ui.app.doc.current();
        assert_eq!(w.objects.len(), 1);
        let (id, r) = (w.objects[0].id.clone(), w.objects[0].rect);
        assert!(r.contains(point(FREE.x.into(), FREE.y.into())), "{r:?}");
        assert_eq!(ui.app.edited(), Some(id.as_str()));
        ui.text("idea");
        assert_eq!(says(&ui, &id), "idea");
        ui.key(Key::Escape, Modifiers::NONE);
        act(&mut ui, Action::Undo);
        assert_eq!(says(&ui, &id), "");
        act(&mut ui, Action::Undo);
        assert!(ui.app.doc.current().objects.is_empty());
    }

    #[test]
    fn a_terminal_opens_where_the_click_was() {
        let mut ui = opened();
        ui.app.settings.default_kind = orbit::model::Kind::Cmd;
        let entry =
            ui.texts("Terminal").into_iter().min_by(|a, b| a.distance(FREE).total_cmp(&b.distance(FREE)));
        ui.click(entry.unwrap());
        ui.settle();
        assert!(ui.app.dialog_open());
        ui.click_text("Open");
        let w = ui.app.doc.current();
        assert_eq!(w.sessions.len(), 2);
        let r = w.sessions.last().unwrap().rect;
        assert!(r.contains(point(FREE.x.into(), FREE.y.into())), "{r:?}");
    }

    #[test]
    fn what_is_made_in_a_group_belongs_to_it() {
        for entry in ["Terminal", "Note"] {
            let mut ui = Ui::new();
            ready(&mut ui);
            ui.app.settings.default_kind = orbit::model::Kind::Cmd;
            let g = Group::new("Release", Rect::new(700.0, 100.0, 800.0, 700.0));
            ui.app.doc.current_mut().groups.push(g.clone());
            double_click(&mut ui, FREE);
            ui.settle();
            let near = |p: &Pos2| p.distance(FREE) < 200.0;
            ui.click(ui.texts(entry).into_iter().find(near).unwrap());
            ui.settle();
            if entry == "Terminal" {
                ui.click_text("Open");
            }
            let w = ui.app.doc.current();
            let made = w.items().find(|i| i.group().is_some()).expect(entry);
            assert_eq!(made.group(), Some(g.id.as_str()), "{entry}");
            assert!(made.rect().contains(point(FREE.x.into(), FREE.y.into())), "{entry}");
        }
    }

    #[test]
    fn escape_and_a_click_elsewhere_close_the_menu() {
        for by_key in [true, false] {
            let mut ui = opened();
            if by_key {
                ui.key(Key::Escape, Modifiers::NONE);
            } else {
                ui.click(pos2(900.0, 850.0));
            }
            ui.settle();
            let near = |p: &Pos2| p.distance(FREE) < 200.0;
            assert!(!ui.texts("Note").iter().any(near), "the toolbar has one too");
            assert!(ui.app.doc.current().objects.is_empty() && !ui.app.dialog_open());
        }
    }
}
