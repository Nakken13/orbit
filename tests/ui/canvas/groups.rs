//! Groups that are resized, empty, joined, left and collapsed.

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};
use orbit::app::status::Kind as Status;
use orbit::geometry::{Camera, Rect, bounds, point};
use orbit::model::{Group, Kind, Workspace};
use orbit::settings::Action;
use orbit::theme;

use super::objects::{act, double_click, note};
use crate::{Shape, Ui};

/// Clear of the bars and of what these tests place.
const FREE: Pos2 = pos2(1100.0, 760.0);

fn small(ui: &mut Ui, name: &str, x: f64, y: f64) -> String {
    ui.place(name, Kind::PowerShell, None, Rect::new(x, y, 300.0, 200.0))
}

/// A group around some, or an empty one at `rect`.
fn review(ui: &mut Ui, rect: Rect, members: &[&String]) -> String {
    let w = ui.app.doc.current_mut();
    let g = match bounds(members.iter().filter_map(|id| w.item(id)).map(|i| i.rect())) {
        Some(b) => Group::new("Review", b),
        None => Group::empty("Review", rect),
    };
    let id = g.id.clone();
    w.groups.push(g);
    for (_, _, group) in w.frames_mut().filter(|(i, ..)| members.iter().any(|m| m == i)) {
        *group = Some(id.clone());
    }
    ui.frame(vec![]);
    id
}

fn frame(ui: &Ui, id: &str) -> Rect {
    ui.app.doc.current().group(id).unwrap().rect
}

fn group_of(ui: &Ui, id: &str) -> Option<String> {
    ui.app.doc.current().item(id).unwrap().group().map(str::to_owned)
}

fn on_screen(ui: &Ui, x: f64, y: f64) -> Pos2 {
    let p = ui.app.doc.current().camera.to_screen(point(x, y));
    pos2(p.x as f32, p.y as f32)
}

/// Presses at `from` and goes to `to` without letting go.
fn hold(ui: &mut Ui, from: Pos2, to: Pos2) {
    std::thread::sleep(std::time::Duration::from_millis(420));
    ui.frame(vec![Event::PointerMoved(from)]);
    ui.button(from, PointerButton::Primary, true);
    for i in 1..=4 {
        ui.frame(vec![Event::PointerMoved(from + (to - from) * (i as f32 / 4.0))]);
    }
}

/// Outlines in the color and width of a selected frame.
fn outlined(ui: &Ui, r: Rect) -> bool {
    let to = ui.app.doc.current().camera.rect_to_screen(r);
    let to = egui::Rect::from_min_size(pos2(to.x as f32, to.y as f32), vec2(to.w as f32, to.h as f32));
    ui.flat().iter().any(|(_, s)| {
        matches!(s, Shape::Rect(s) if s.stroke.color == theme::SELECTED && s.stroke.width >= 2.0
            && s.rect.min.distance(to.min) < 1.5 && s.rect.max.distance(to.max) < 1.5)
    })
}

#[test]
fn an_edge_resizes_a_group_as_far_as_its_content() {
    let mut ui = Ui::new();
    let a = small(&mut ui, "a", 300.0, 200.0);
    let g = review(&mut ui, Rect::default(), &[&a]);
    let (before, terminal) = (frame(&ui, &g), ui.rect(&a));
    let corner = |ui: &Ui| on_screen(ui, frame(ui, &g).right() - 1.0, frame(ui, &g).bottom() - 1.0);
    let from = corner(&ui);
    ui.drag(from, from + vec2(300.0, 200.0), PointerButton::Primary);
    let large = frame(&ui, &g);
    assert!((large.w - before.w - 300.0).abs() < 0.01 && (large.h - before.h - 200.0).abs() < 0.01);
    assert_eq!((large.x, large.y, ui.rect(&a)), (before.x, before.y, terminal));
    let from = corner(&ui);
    ui.drag(from, pos2(20.0, 80.0), PointerButton::Primary);
    assert_eq!(frame(&ui, &g), before, "it stops at its content");
    act(&mut ui, Action::Undo);
    assert_eq!(frame(&ui, &g), large);
    act(&mut ui, Action::Undo);
    assert_eq!(frame(&ui, &g), before);
}

#[test]
fn a_group_grows_with_a_member_that_is_resized() {
    let mut ui = Ui::new();
    let a = small(&mut ui, "a", 300.0, 200.0);
    let g = review(&mut ui, Rect::default(), &[&a]);
    let r = ui.rect(&a);
    let from = on_screen(&ui, r.right() - 1.0, r.bottom() - 1.0);
    ui.drag(from, from + vec2(240.0, 170.0), PointerButton::Primary);
    assert!(ui.rect(&a).w > r.w + 200.0);
    assert_eq!(frame(&ui, &g), Group::frame(ui.rect(&a)));
    act(&mut ui, Action::Undo);
    assert_eq!((ui.rect(&a), frame(&ui, &g)), (r, Group::frame(r)));
}

#[test]
fn an_empty_group_is_made_named_and_kept() {
    let mut ui = Ui::new();
    let ids = [small(&mut ui, "a", 100.0, 100.0), small(&mut ui, "b", 100.0, 400.0)];
    double_click(&mut ui, FREE);
    ui.settle();
    ui.click_text("Empty group");
    assert!(ui.app.dialog_open(), "it asks for the name");
    ui.key(Key::A, crate::CTRL);
    ui.text("Review");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    let w = ui.app.doc.current();
    let g = w.groups[0].clone();
    assert_eq!((w.groups.len(), g.name.as_str()), (1, "Review"));
    assert!(ids.iter().all(|id| !w.item(id).unwrap().rect().intersects(&g.rect)), "on a free place");
    assert_eq!(ui.texts("Empty").len(), 1);
    // Grouping others removes groups that lost their members, but not a place that was reserved.
    ui.app.select(ids.to_vec());
    act(&mut ui, Action::Group);
    assert_eq!(ui.app.doc.current().groups.len(), 2);
    assert!(ui.app.doc.current().group(&g.id).is_some());
}

#[test]
fn an_empty_group_is_removed_from_its_menu() {
    let mut ui = Ui::new();
    let g = review(&mut ui, Rect::new(300.0, 200.0, 700.0, 500.0), &[]);
    ui.menu_at(on_screen(&ui, 340.0, 218.0));
    ui.click_text("Remove group");
    assert!(ui.app.doc.current().groups.is_empty());
    act(&mut ui, Action::Undo);
    assert!(ui.app.doc.current().group(&g).is_some());
}

#[test]
fn the_background_of_a_group_can_be_turned_off() {
    let mut ui = Ui::new();
    let g = review(&mut ui, Rect::new(300.0, 200.0, 700.0, 500.0), &[]);
    let tint = theme::alpha(theme::SECONDARY, theme::GROUP_TINT);
    let tinted = |ui: &Ui| ui.filled(tint).len();
    assert_eq!(tinted(&ui), 1);
    ui.menu_at(on_screen(&ui, 340.0, 218.0));
    ui.click_text("Background");
    assert!(ui.app.doc.current().group(&g).unwrap().clear);
    assert_eq!(tinted(&ui), 0);
    act(&mut ui, Action::Undo);
    assert_eq!(tinted(&ui), 1);
}

#[test]
fn a_drop_inside_joins_the_group_and_says_so_before() {
    let mut ui = Ui::new();
    let a = small(&mut ui, "a", 100.0, 200.0);
    let g = review(&mut ui, Rect::new(700.0, 200.0, 600.0, 500.0), &[]);
    let (from, before) = (ui.header(&a), frame(&ui, &g));
    // Its middle is inside, its right side is not yet.
    let to = from + vec2(1000.0, 100.0);
    hold(&mut ui, from, to);
    assert_eq!(ui.texts("Joins Review").len(), 1);
    let grown = Rect::new(700.0, 200.0, 720.0, 500.0);
    assert!(outlined(&ui, grown), "the frame as it will be");
    assert_eq!((group_of(&ui, &a), frame(&ui, &g)), (None, before), "only once it is dropped");
    ui.button(to, PointerButton::Primary, false);
    ui.frame(vec![]);
    assert_eq!((group_of(&ui, &a), frame(&ui, &g)), (Some(g.clone()), grown));
    assert!(ui.texts("Joins Review").is_empty());
    act(&mut ui, Action::Undo);
    assert_eq!((group_of(&ui, &a), frame(&ui, &g), ui.rect(&a).x), (None, before, 100.0));
    act(&mut ui, Action::Redo);
    assert_eq!((group_of(&ui, &a), frame(&ui, &g)), (Some(g), grown));
}

#[test]
fn a_member_dragged_out_leaves_the_group_and_says_so_before() {
    let mut ui = Ui::new();
    let a = small(&mut ui, "a", 100.0, 200.0);
    let n = note(&mut ui, "Plan", 420.0, 200.0);
    let g = review(&mut ui, Rect::default(), &[&a, &n]);
    let (from, before) = (ui.header(&a), frame(&ui, &g));
    hold(&mut ui, from, from + vec2(20.0, 10.0));
    assert!(ui.texts("Leaves").is_empty() && ui.texts("Joins").is_empty(), "it stays in its group");
    let to = from + vec2(800.0, 300.0);
    ui.frame(vec![Event::PointerMoved(to)]);
    assert_eq!(ui.texts("Leaves Review").len(), 1);
    ui.button(to, PointerButton::Primary, false);
    ui.frame(vec![]);
    assert_eq!((group_of(&ui, &a), group_of(&ui, &n)), (None, Some(g.clone())));
    assert_eq!(frame(&ui, &g), before);
    act(&mut ui, Action::Undo);
    assert_eq!(group_of(&ui, &a), Some(g));
}

#[test]
fn several_that_change_together_are_counted() {
    let mut ui = Ui::new();
    let ids = [small(&mut ui, "a", 100.0, 200.0), small(&mut ui, "b", 100.0, 420.0)];
    let g = review(&mut ui, Rect::new(700.0, 150.0, 700.0, 600.0), &[]);
    ui.app.select(ids.to_vec());
    ui.frame(vec![]);
    let from = ui.header(&ids[0]);
    let to = from + vec2(800.0, 20.0);
    hold(&mut ui, from, to);
    assert_eq!(ui.texts("2 join Review").len(), 1);
    ui.button(to, PointerButton::Primary, false);
    assert!(ids.iter().all(|id| group_of(&ui, id).as_ref() == Some(&g)));
}

#[test]
fn a_collapsed_group_stays_readable_from_afar_and_keeps_its_programs() {
    let mut ui = Ui::new();
    let ids = ui.scenes(&[("question", Status::Question), ("working", Status::Working)]);
    let g = review(&mut ui, Rect::default(), &[&ids[0], &ids[1]]);
    act(&mut ui, Action::FitAll);
    // The first row of what the user placed beside it does not cover it either.
    let at = frame(&ui, &g);
    small(&mut ui, "beside", at.x + 300.0, at.y);
    ui.app.doc.current_mut().group_mut(&g).unwrap().collapsed = true;
    ui.app.doc.current_mut().camera = Camera { origin: point(at.x - 3000.0, at.y - 3000.0), zoom: 0.1 };
    ui.settle();
    for words in ["Review", "2 terminals", "1 waiting"] {
        assert_eq!(ui.texts(words).iter().filter(|p| p.y > 280.0).count(), 1, "{words}");
    }
    let running = |ui: &Ui| ids.iter().all(|id| ui.app.terminal(id).is_some());
    assert!(running(&ui), "hidden, not stopped");
    // All of what is seen of it can be pressed: 160 to the right is far outside 28.
    ui.menu_at(pos2(300.0 + 160.0, 310.0));
    ui.click_text("Expand");
    assert!(!ui.app.doc.current().group(&g).unwrap().collapsed && running(&ui));
}

#[test]
fn a_collapsed_group_at_full_size_is_where_it_was() {
    let mut ui = Ui::new();
    let g = review(&mut ui, Rect::new(300.0, 200.0, 700.0, 500.0), &[]);
    ui.app.doc.current_mut().group_mut(&g).unwrap().collapsed = true;
    ui.settle();
    let tint = theme::alpha(theme::SECONDARY, theme::COLLAPSED_TINT);
    assert_eq!(ui.filled(tint), [egui::Rect::from_min_size(pos2(300.0, 200.0), vec2(280.0, 76.0))]);
}

#[test]
fn the_palette_goes_to_a_group_of_any_workspace() {
    let mut ui = Ui::new();
    let g = review(&mut ui, Rect::new(9000.0, 9000.0, 700.0, 500.0), &[]);
    ui.app.doc.workspaces.push(Workspace::new("Other"));
    ui.app.doc.active = 1;
    act(&mut ui, Action::Palette);
    ui.text("Review");
    ui.settle();
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    assert_eq!(ui.app.doc.active, 0);
    assert!(ui.sees(frame(&ui, &g)));
    // It is selected: the actions of the canvas are for it.
    act(&mut ui, Action::Rename);
    assert!(ui.app.dialog_open());
}

#[test]
fn a_new_terminal_in_an_empty_group_fits_without_making_it_larger() {
    let mut ui = Ui::new();
    double_click(&mut ui, FREE);
    ui.settle();
    ui.click_text("Empty group");
    ui.click_text("Save");
    let g = ui.app.doc.current().groups[0].clone();
    ui.app.settings.default_kind = Kind::Cmd;
    let title = on_screen(&ui, g.rect.x + 40.0, g.rect.y + 18.0);
    ui.menu_at(title);
    ui.click_text("New terminal in this group");
    ui.click_text("Open");
    let w = ui.app.doc.current();
    assert_eq!(w.sessions[0].group.as_ref(), Some(&g.id));
    assert_eq!(w.groups[0].rect, g.rect);
}

/// Boxes of collapsed groups without a color of their own.
fn boxes(ui: &Ui) -> Vec<egui::Rect> {
    ui.filled(theme::alpha(theme::SECONDARY, theme::COLLAPSED_TINT))
}

#[test]
fn collapsed_groups_never_hide_each_other() {
    let mut ui = Ui::new();
    let ids = ui.scenes(&[("permission", Status::Permission), ("question", Status::Question)]);
    // As an arrangement in a column leaves them, then in a row.
    for (dx, dy) in [(0.0, 100.0), (304.0, 0.0)] {
        let w = ui.app.doc.current_mut();
        w.groups.clear();
        for (i, id) in ids.iter().enumerate() {
            let at = Rect::new(dx * i as f64, dy * i as f64, 900.0, 700.0);
            let g = Group { collapsed: true, ..Group::empty(format!("G{i}"), at) };
            w.session_mut(id).unwrap().group = Some(g.id.clone());
            w.groups.push(g);
        }
        w.camera = Camera { origin: point(-2000.0, -2000.0), zoom: 0.2 };
        ui.settle();
        let drawn = boxes(&ui);
        assert_eq!(drawn.len(), 2);
        assert!(!drawn[0].intersects(drawn[1]), "{drawn:?}");
        // Each one is pressed where it is drawn.
        for (i, words) in ["1 permission", "1 waiting"].into_iter().enumerate() {
            let at = ui.texts(words).into_iter().find(|p| p.y > 200.0).expect(words);
            ui.menu_at(at);
            ui.key(Key::Escape, Modifiers::NONE);
            ui.settle();
            act(&mut ui, Action::Rename);
            ui.settle();
            assert!(!ui.texts(&format!("G{i}")).is_empty() && ui.app.dialog_open());
            ui.key(Key::A, crate::CTRL);
            ui.text(&format!("Pressed {i}"));
            ui.key(Key::Enter, Modifiers::NONE);
            ui.settle();
            assert_eq!(ui.app.doc.current().groups[i].name, format!("Pressed {i}"));
        }
    }
}

#[test]
fn a_box_in_view_gets_no_mark_at_the_edge() {
    let mut ui = Ui::new();
    let ids = ui.scenes(&[("question", Status::Question)]);
    let g = review(&mut ui, Rect::default(), &[&ids[0]]);
    let at = frame(&ui, &g);
    ui.app.doc.current_mut().group_mut(&g).unwrap().collapsed = true;
    // Its own place is 28 wide and just out of view on the left; the box reaches 128 into it.
    ui.app.doc.current_mut().camera = Camera { origin: point(at.x + 400.0, at.y - 4000.0), zoom: 0.1 };
    ui.settle();
    assert!(boxes(&ui)[0].right() > 100.0);
    assert!(ui.mark(0).is_none());
    ui.app.doc.current_mut().camera.origin.x += 3000.0;
    ui.settle();
    assert!(ui.mark(0).is_some(), "now all of it is out of view");
}

#[test]
fn a_copy_does_not_go_to_a_place_that_is_reserved() {
    let mut ui = Ui::new();
    let a = small(&mut ui, "a", 300.0, 100.0);
    let g = review(&mut ui, Rect::new(250.0, 320.0, 900.0, 500.0), &[]);
    ui.app.select(vec![a.clone()]);
    act(&mut ui, Action::Duplicate);
    let w = ui.app.doc.current();
    let copy = w.sessions.iter().find(|s| s.id != a).unwrap();
    assert!(!copy.rect.intersects(&w.group(&g).unwrap().rect), "{:?}", copy.rect);
}

#[test]
fn a_click_that_slips_does_not_resize_a_group() {
    let mut ui = Ui::new();
    let a = small(&mut ui, "a", 300.0, 200.0);
    let g = review(&mut ui, Rect::default(), &[&a]);
    let before = ui.app.doc.current().group(&g).unwrap().clone();
    let from = on_screen(&ui, before.rect.right() - 1.0, before.rect.y + 150.0);
    ui.drag(from, from + vec2(2.0, 1.0), PointerButton::Primary);
    assert_eq!(*ui.app.doc.current().group(&g).unwrap(), before);
}

#[test]
fn from_afar_the_title_moves_a_group_and_its_edge_resizes_it() {
    let mut ui = Ui::new();
    let g = review(&mut ui, Rect::new(1000.0, 1000.0, 1000.0, 800.0), &[]);
    ui.app.doc.current_mut().camera.zoom = 0.3;
    ui.settle();
    let before = frame(&ui, &g);
    // Two above the frame: the end of the title, and within reach of the edge.
    let title = on_screen(&ui, before.x, before.y) + vec2(60.0, -2.0);
    ui.drag(title, title + vec2(60.0, 60.0), PointerButton::Primary);
    let moved = frame(&ui, &g);
    assert!((moved.w, moved.h) == (before.w, before.h) && moved.x > before.x + 100.0);
    let edge = on_screen(&ui, moved.right(), moved.center().y);
    ui.drag(edge, edge + vec2(60.0, 0.0), PointerButton::Primary);
    let wide = frame(&ui, &g);
    assert!(wide.w > moved.w + 100.0 && (wide.x, wide.h) == (moved.x, moved.h));
}

#[test]
fn a_copy_of_a_group_keeps_its_size_and_background() {
    let mut ui = Ui::new();
    let g = review(&mut ui, Rect::new(300.0, 200.0, 700.0, 500.0), &[]);
    ui.app.doc.current_mut().group_mut(&g).unwrap().clear = true;
    ui.frame(vec![]);
    ui.menu_at(on_screen(&ui, 340.0, 218.0));
    ui.click_text("Duplicate configuration");
    let copy = ui.app.doc.current().groups[1].clone();
    assert!(copy.sized && copy.clear && (copy.rect.w, copy.rect.h) == (700.0, 500.0));
}

/// Collapsed groups in one place, so that all but the first go down.
fn pile(ui: &mut Ui, n: usize, at: f64) {
    let g = Group { collapsed: true, ..Group::empty("Pile", Rect::new(at, at, 900.0, 700.0)) };
    let groups = (0..n).map(|i| Group { id: format!("g{i}"), ..g.clone() });
    ui.app.doc.current_mut().groups.extend(groups);
}

#[test]
fn a_box_that_goes_out_of_view_is_marked_at_the_edge_where_it_went() {
    let mut ui = Ui::new();
    let ids = ui.scenes(&[("question", Status::Question)]);
    pile(&mut ui, 30, 0.0);
    let w = ui.app.doc.current_mut();
    w.session_mut(&ids[0]).unwrap().group = Some("g29".into());
    w.camera = Camera { origin: point(-7000.0, -3000.0), zoom: 0.1 };
    ui.settle();
    let mark = ui.mark(0).expect("the last one is below the window");
    assert!(mark.center().y > 850.0, "{mark:?}");
}

#[test]
fn groups_at_absurd_places_do_not_stop_the_window() {
    let mut ui = Ui::new();
    pile(&mut ui, 2, 1e9);
    ui.app.doc.current_mut().camera.zoom = 0.2;
    ui.settle();
}
