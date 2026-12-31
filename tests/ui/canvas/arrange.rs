//! Arrangements of a selection, a group and the whole workspace, and the guides of a move.

use std::path::PathBuf;

use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};
use orbit::geometry::{Arrange, Camera, GAP, Rect, arrange, bounds};
use orbit::model::{Group, Kind};
use orbit::settings::Action;
use orbit::theme;

use super::objects::note;
use crate::{CTRL_SHIFT, Shape, Ui};

/// Terminals of 100 x 30 cells.
const CARD: (f64, f64) = (816.0, 558.0);

fn act(ui: &mut Ui, action: Action) {
    ui.app.trigger(action);
    ui.frame(vec![]);
}

fn small(ui: &mut Ui, name: &str, x: f64, y: f64) -> String {
    ui.place(name, Kind::PowerShell, None, Rect::new(x, y, 300.0, 200.0))
}

fn rects(ui: &Ui, ids: &[String]) -> Vec<Rect> {
    ids.iter().map(|id| ui.rect(id)).collect()
}

fn apart(rects: &[Rect]) -> bool {
    rects.iter().enumerate().all(|(i, a)| rects[i + 1..].iter().all(|b| !a.intersects(b)))
}

fn group(ui: &mut Ui, name: &str, ids: &[String]) -> String {
    let g = Group::new(name, bounds(rects(ui, ids)).unwrap());
    let id = g.id.clone();
    let w = ui.app.doc.current_mut();
    w.groups.push(g);
    for (_, _, group) in w.frames_mut().filter(|(i, ..)| ids.iter().any(|id| id == i)) {
        *group = Some(id.clone());
    }
    id
}

fn frames(ui: &Ui) -> Vec<Rect> {
    ui.app.doc.current().groups.iter().map(Group::shown).collect()
}

/// Opens the menu of the first one, with all of them selected, and a menu inside it.
fn open(ui: &mut Ui, ids: &[String], inner: &str) {
    ui.app.select(ids.to_vec());
    ui.frame(vec![]);
    ui.menu_at(ui.at(&ids[0], 0.5, 0.5));
    ui.click_text(inner);
}

fn choose(ui: &mut Ui, ids: &[String], how: &str) {
    open(ui, ids, "Arrange selection");
    ui.click_text(how);
}

fn close_menu(ui: &mut Ui) {
    for _ in 0..3 {
        ui.key(Key::Escape, Modifiers::NONE);
    }
    ui.settle();
}

/// Outlines of a result that is only shown.
fn outlines(ui: &Ui) -> Vec<eframe::egui::Rect> {
    let outline = |(_, s): (eframe::egui::Rect, &Shape)| match s {
        Shape::Rect(r) if r.stroke.color == theme::SELECTED && r.fill == theme::RAISED => Some(r.rect),
        _ => None,
    };
    ui.flat().into_iter().filter_map(outline).collect()
}

#[test]
fn three_groups_fill_the_window_and_undo_restores_them() {
    let mut ui = Ui::new();
    ui.size = vec2(1920.0, 1080.0);
    let mut all = Vec::new();
    for (g, n) in [3, 3, 4].into_iter().enumerate() {
        let at = |k: usize| {
            let (x, y) = ((k % 2) as f64 * (CARD.0 + GAP), (k / 2) as f64 * (CARD.1 + GAP));
            Rect::new(g as f64 * 1790.0 + x, y, CARD.0, CARD.1)
        };
        let ids: Vec<_> =
            (0..n).map(|k| ui.place(&format!("{g}{k}"), Kind::PowerShell, None, at(k))).collect();
        group(&mut ui, &format!("Group {g}"), &ids);
        all.extend(ids);
    }
    let before = (rects(&ui, &all), frames(&ui));
    act(&mut ui, Action::FitAll);
    assert!(ui.app.doc.current().camera.zoom < 0.4);
    act(&mut ui, Action::Arrange);
    let zoom = ui.app.doc.current().camera.zoom;
    assert!(zoom >= 0.45, "{zoom}");
    assert!(apart(&rects(&ui, &all)) && apart(&frames(&ui)));
    assert!(rects(&ui, &all).iter().all(|r| (r.w, r.h) == CARD));
    for g in &ui.app.doc.current().groups {
        let members = bounds(ui.app.doc.current().members(&g.id).map(|s| s.rect)).unwrap();
        assert_eq!(g.rect, Group::frame(members));
    }
    act(&mut ui, Action::Undo);
    assert_eq!((rects(&ui, &all), frames(&ui)), before);
}

#[test]
fn the_shortcut_keeps_its_result_for_a_selection() {
    let mut ui = Ui::new();
    let ids: Vec<_> =
        (0..5).map(|i| small(&mut ui, &format!("t{i}"), f64::from(i) * 330.0, f64::from(i) * 9.0)).collect();
    let before = rects(&ui, &ids);
    ui.app.select(ids.clone());
    ui.key(Key::A, CTRL_SHIFT);
    assert_eq!(rects(&ui, &ids), arrange(&before, Arrange::Balanced, 1.6));
    act(&mut ui, Action::Undo);
    assert_eq!(rects(&ui, &ids), before);
}

#[test]
fn a_result_is_shown_before_it_is_applied() {
    let mut ui = Ui::new();
    let ids = [
        small(&mut ui, "a", 100.0, 100.0),
        small(&mut ui, "b", 150.0, 420.0),
        small(&mut ui, "c", 600.0, 350.0),
    ];
    let before = rects(&ui, &ids);
    open(&mut ui, &ids, "Arrange selection");
    assert_eq!(outlines(&ui), []);
    let row = ui.texts("Row")[0];
    ui.frame(vec![Event::PointerMoved(row)]);
    ui.settle();
    let shown = outlines(&ui);
    assert_eq!(shown.len(), 3);
    assert_eq!(rects(&ui, &ids), before, "only shown");
    ui.click(row);
    ui.settle();
    assert_eq!(outlines(&ui), [], "it is real now");
    let after = rects(&ui, &ids);
    assert_ne!(after, before);
    let camera = ui.app.doc.current().camera;
    for r in after {
        let r = camera.rect_to_screen(r);
        let at = pos2(r.x as f32, r.y as f32);
        assert!(shown.iter().any(|s| s.min.distance(at) < 1.0), "{r:?} was not shown in {shown:?}");
    }
    act(&mut ui, Action::Undo);
    assert_eq!(rects(&ui, &ids), before, "one step");
}

#[test]
fn a_result_that_was_only_shown_leaves_nothing() {
    let mut ui = Ui::new();
    let ids = [small(&mut ui, "a", 100.0, 100.0), small(&mut ui, "b", 150.0, 420.0)];
    let before = rects(&ui, &ids);
    open(&mut ui, &ids, "Arrange selection");
    let row = ui.texts("Row")[0];
    ui.frame(vec![Event::PointerMoved(row)]);
    ui.frame(vec![]);
    assert_eq!(outlines(&ui).len(), 2);
    // Away from the menu: the frame that notices it asks for the one that no longer shows it.
    ui.frame(vec![Event::PointerMoved(pos2(1500.0, 900.0))]);
    assert!(ui.next_frame.is_zero());
    ui.frame(vec![]);
    assert_eq!(outlines(&ui), []);
    close_menu(&mut ui);
    assert_eq!(rects(&ui, &ids), before);
    act(&mut ui, Action::Undo);
    assert_eq!(rects(&ui, &ids), before);
}

#[test]
fn the_same_gap_and_the_same_size() {
    let mut ui = Ui::new();
    let ids = [
        small(&mut ui, "a", 100.0, 100.0),
        small(&mut ui, "b", 420.0, 120.0),
        small(&mut ui, "c", 1100.0, 90.0),
    ];
    choose(&mut ui, &ids, "Same gaps across");
    let r = rects(&ui, &ids);
    assert_eq!((r[0].x, r[1].x, r[2].x), (100.0, 600.0, 1100.0));
    assert_eq!((r[0].y, r[1].y, r[2].y), (100.0, 120.0, 90.0));

    // Two frames have one gap only.
    open(&mut ui, &ids[..2], "Arrange selection");
    let at = ui.texts("Same gaps across")[0];
    ui.click(at);
    close_menu(&mut ui);
    assert_eq!(rects(&ui, &ids), r);
}

#[test]
fn the_same_size_reaches_the_program() {
    let mut ui = Ui::new();
    let a = ui.add("a", &["size", "30"], 100.0);
    ui.wait(&a, "size 40x12");
    let mut wide = ui.rect(&a).translated(400.0, 0.0);
    (wide.w, wide.h) = (wide.w + 80.0, wide.h + 34.0);
    let b = ui.place("b", Kind::PowerShell, None, wide);
    let n = note(&mut ui, "n", 100.0, 600.0);
    let ids = [b, a.clone(), n];
    let before = rects(&ui, &ids);
    choose(&mut ui, &ids, "Same size");
    let after = rects(&ui, &ids);
    assert!(after.iter().all(|r| (r.w, r.h) == (wide.w, wide.h)));
    assert!(apart(&after));
    ui.wait(&a, "size 50x14");
    act(&mut ui, Action::Undo);
    assert_eq!(rects(&ui, &ids), before);
}

#[test]
fn a_selection_is_not_placed_over_others() {
    let mut ui = Ui::new();
    // Two columns, of which the left one becomes a row.
    let left: Vec<_> =
        (0..3).map(|i| small(&mut ui, &format!("l{i}"), 100.0, 100.0 + f64::from(i) * 224.0)).collect();
    let right: Vec<_> =
        (0..3).map(|i| small(&mut ui, &format!("r{i}"), 424.0, 100.0 + f64::from(i) * 224.0)).collect();
    let stays = rects(&ui, &right);
    choose(&mut ui, &left, "Row");
    assert_eq!(rects(&ui, &right), stays);
    let row = rects(&ui, &left);
    assert!(row[0].y == row[2].y && row[2].x - row[0].x == 648.0, "{row:?}");
    assert!(apart(&[row, stays].concat()));
}

#[test]
fn a_group_that_grows_is_not_placed_over_others() {
    let mut ui = Ui::new();
    let members: Vec<_> =
        (0..3).map(|i| small(&mut ui, &format!("m{i}"), 100.0, 100.0 + f64::from(i) * 224.0)).collect();
    let g = group(&mut ui, "Services", &members);
    let other = small(&mut ui, "other", 460.0, 100.0);
    ui.frame(vec![]);
    let title = ui.texts("Services")[0];
    ui.menu_at(title);
    ui.click_text("Arrange members");
    ui.click_text("Row");
    let frame = ui.app.doc.current().group(&g).unwrap().rect;
    assert!(!frame.intersects(&ui.rect(&other)));
    let row = rects(&ui, &members);
    assert!(row[0].y == row[2].y && row[2].x - row[0].x == 648.0, "{row:?}");
    assert_eq!(frame, Group::frame(bounds(row).unwrap()));
}

#[test]
fn projects_stay_together() {
    let mut ui = Ui::new();
    let project = |i: usize| ["shop", "api", "docs"][i % 3];
    let ids: Vec<_> = (0..9)
        .map(|i| {
            let rect = Rect::new((i % 3) as f64 * 324.0, (i / 3) as f64 * 224.0, 300.0, 200.0);
            let folder = PathBuf::from("C:/work").join(project(i));
            ui.place(&format!("t{i}"), Kind::PowerShell, Some(folder), rect)
        })
        .collect();
    ui.frame(vec![]);
    ui.menu_at(pos2(1400.0, 850.0));
    ui.click_text("Arrange all");
    ui.click_text("By project");
    let r = rects(&ui, &ids);
    assert!(apart(&r));
    let area = |p: usize| bounds((0..9).filter(|i| i % 3 == p).map(|i| r[i])).unwrap();
    let areas = [area(0), area(1), area(2)];
    assert!(apart(&areas), "{areas:?}");
    // In alphabetical order: api, docs, shop.
    assert!((areas[1].x, areas[1].y) == (0.0, 0.0));
    assert!(r.iter().all(|r| ui.sees(*r)));
}

#[test]
fn everything_arranged_is_shown_as_the_view_will_be() {
    let mut ui = Ui::new();
    let ids: Vec<_> = (0..10)
        .map(|i| {
            let rect = Rect::new(i as f64 * (CARD.0 + GAP), 0.0, CARD.0, CARD.1);
            let folder = PathBuf::from("C:/work").join(["shop", "api"][i % 2]);
            ui.place(&format!("t{i}"), Kind::PowerShell, Some(folder), rect)
        })
        .collect();
    ui.app.doc.current_mut().camera = Camera::default();
    ui.frame(vec![]);
    ui.menu_at(pos2(500.0, 800.0));
    ui.click_text("Arrange all");
    let entry = ui.texts("By project")[0];
    ui.frame(vec![Event::PointerMoved(entry)]);
    ui.settle();
    let shown = outlines(&ui);
    assert_eq!((shown.len(), ui.app.doc.current().camera), (10, Camera::default()));
    ui.click(entry);
    ui.settle();
    let camera = ui.app.doc.current().camera;
    for r in rects(&ui, &ids) {
        let r = camera.rect_to_screen(r);
        let at = pos2(r.x as f32, r.y as f32);
        assert!(shown.iter().any(|s| s.min.distance(at) < 1.0), "{r:?} was not shown in {shown:?}");
    }
}

#[test]
fn a_click_ends_the_preview_at_once() {
    let mut ui = Ui::new();
    let ids = [small(&mut ui, "a", 100.0, 100.0), small(&mut ui, "b", 150.0, 420.0)];
    open(&mut ui, &ids, "Arrange selection");
    let row = ui.texts("Row")[0];
    ui.click(row);
    ui.frame(vec![]);
    assert_eq!(outlines(&ui), []);
}

#[test]
fn the_preview_follows_the_pointer_or_the_keyboard_whichever_came_last() {
    let mut ui = Ui::new();
    let ids = [small(&mut ui, "a", 100.0, 100.0), small(&mut ui, "b", 150.0, 420.0)];
    open(&mut ui, &ids, "Arrange selection");
    // Side by side, or one above the other.
    let beside = |ui: &Ui| {
        let o = outlines(ui);
        assert_eq!(o.len(), 2);
        (o[0].min.y - o[1].min.y).abs() < 1.0
    };
    let (row, column) = (ui.texts("Row")[0], ui.texts("Column")[0]);
    ui.tab_to("Column");
    ui.settle();
    assert!(!beside(&ui));
    ui.frame(vec![Event::PointerMoved(row)]);
    ui.settle();
    assert!(beside(&ui), "the pointer came last");
    ui.tab_to("Column");
    ui.settle();
    assert!(!beside(&ui), "the keyboard came last");
    ui.frame(vec![Event::PointerMoved(column)]);
    ui.tab_to("Row");
    ui.settle();
    assert!(beside(&ui));
}

#[test]
fn an_arrangement_across_groups_changes_members_like_a_drag() {
    let mut ui = Ui::new();
    let a = [small(&mut ui, "a0", 100.0, 100.0), small(&mut ui, "a1", 424.0, 100.0)];
    let b = [small(&mut ui, "b0", 100.0, 600.0), small(&mut ui, "b1", 424.0, 600.0)];
    let loose = small(&mut ui, "loose", 1100.0, 110.0);
    let (ga, _) = (group(&mut ui, "A", &a), group(&mut ui, "B", &b));
    let group_of = |ui: &Ui, id: &str| ui.app.doc.current().item(id).unwrap().group().map(str::to_owned);
    let ids = [a[0].clone(), loose.clone(), b[0].clone()];
    let state = |ui: &Ui| (rects(ui, &ids), ids.each_ref().map(|id| group_of(ui, id)));
    let before = state(&ui);
    ui.app.doc.current_mut().session_mut(&a[1]).unwrap().rect.y = 1200.0;
    choose(&mut ui, &ids, "Row");
    let w = ui.app.doc.current();
    for id in &ids {
        let i = w.item(id).unwrap();
        let around = w.group_at(i.rect().center()).map(|g| g.id.clone());
        assert_eq!(i.group().map(str::to_owned), around, "{id}");
    }
    assert_eq!(group_of(&ui, &loose), Some(ga), "it is inside the frame now");
    act(&mut ui, Action::Undo);
    assert_eq!(state(&ui), before);
}

#[test]
fn what_is_out_of_the_view_that_the_camera_flies_to_is_marked() {
    let mut ui = Ui::new();
    let at = |i: usize| Rect::new(i as f64 * 1000.0, i as f64 * 100.0, CARD.0, CARD.1);
    let ids: Vec<_> = (0..6).map(|i| ui.place(&format!("t{i}"), Kind::PowerShell, None, at(i))).collect();
    act(&mut ui, Action::FitAll);
    ui.app.settings.reduced_motion = true;
    ui.settle();
    ui.app.settings.reduced_motion = false;
    ui.app.focus_session(&ids[0]);
    ui.app.select(ids.clone());
    ui.app.trigger(Action::Arrange);
    ui.frame(vec![]);
    assert!(ui.app.marked().contains(&ids[5]), "{:?}", ui.app.marked());
    assert!(ui.sees(ui.rect(&ids[5])));
    assert_eq!(mark_at(&ui), None, "not over what is still on the screen");
}

#[test]
fn a_group_stays_whole_among_the_states() {
    let mut ui = Ui::new();
    let runs = ui.add("runs", &["idle"], 100.0);
    let stopped = [small(&mut ui, "s0", 600.0, 100.0), small(&mut ui, "s1", 100.0, 500.0)];
    let members = [small(&mut ui, "m0", 1000.0, 100.0), small(&mut ui, "m1", 1000.0, 324.0)];
    group(&mut ui, "Group", &members);
    ui.wait(&runs, "");
    let apart_by = |ui: &Ui| ui.rect(&members[1]).y - ui.rect(&members[0]).y;
    let before = apart_by(&ui);
    ui.frame(vec![]);
    ui.menu_at(pos2(800.0, 850.0));
    ui.click_text("Arrange all");
    ui.click_text("By state");
    assert_eq!(apart_by(&ui), before);
    let resting = bounds(rects(&ui, &stopped).into_iter().chain(frames(&ui))).unwrap();
    assert!(!resting.intersects(&ui.rect(&runs)));
}

#[test]
fn what_an_arrangement_moves_out_of_view_is_marked() {
    let mut ui = Ui::new();
    let ids: Vec<_> =
        (0..6).map(|i| small(&mut ui, &format!("t{i}"), f64::from(i % 3) * 324.0, 100.0)).collect();
    for (i, id) in ids.iter().enumerate() {
        ui.app.doc.current_mut().session_mut(id).unwrap().rect.y += (i / 3) as f64 * 224.0;
    }
    ui.app.doc.current_mut().camera = Camera::default();
    choose(&mut ui, &ids, "Row");
    let hidden: Vec<Rect> = rects(&ui, &ids).into_iter().filter(|r| r.x > 1600.0).collect();
    assert_eq!(hidden.len(), 1);
    let mark = ui.app.marked().to_vec();
    assert_eq!(mark, [ids[5].clone()]);
    // On the right side, where it went.
    let at = mark_at(&ui).expect("a mark");
    assert!(at.x > 1500.0 && at.y > 60.0 && at.y < 500.0, "{at}");
    ui.click(at);
    ui.settle();
    assert!(ui.sees(hidden[0]));
    assert_eq!((mark_at(&ui), ui.app.selected()), (None, &ids[..]));
    // Seen once: it is no longer marked when the user leaves it.
    ui.app.doc.current_mut().camera = Camera::default();
    ui.frame(vec![]);
    assert_eq!(mark_at(&ui), None);
}

/// Middle of the only mark of something out of view.
fn mark_at(ui: &Ui) -> Option<Pos2> {
    let mark = |(_, s): (eframe::egui::Rect, &Shape)| match s {
        Shape::Rect(r) if r.stroke.color == theme::SELECTED && r.rect.width() < 60.0 => Some(r.rect.center()),
        _ => None,
    };
    ui.flat().into_iter().find_map(mark)
}

#[test]
fn equal_gaps_show_their_value_during_a_move() {
    let mut ui = Ui::new();
    ui.app.settings.snapping = true;
    small(&mut ui, "a", 100.0, 200.0);
    small(&mut ui, "b", 461.0, 200.0);
    let c = small(&mut ui, "c", 900.0, 230.0);
    ui.frame(vec![]);
    let from = ui.header(&c);
    std::thread::sleep(std::time::Duration::from_millis(420));
    ui.button(from, PointerButton::Primary, true);
    // Three units short of the gap of 61 between the others.
    for x in [-30.0, -81.0] {
        ui.frame(vec![Event::PointerMoved(from + vec2(x, 0.0))]);
    }
    ui.frame(vec![]);
    assert_eq!(ui.rect(&c).x, 822.0);
    assert_eq!(ui.texts("61").len(), 2);
    ui.button(from + vec2(-81.0, 0.0), PointerButton::Primary, false);
    ui.frame(vec![]);
    assert_eq!(ui.texts("61").len(), 0);
}
