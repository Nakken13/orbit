//! Camera, frames and gestures on the canvas.

use std::time::Duration;

use eframe::egui::{Key, Modifiers, PointerButton, Pos2, pos2, vec2};
use orbit::geometry::{Camera, Rect, point};
use orbit::settings::Action;

use super::{CTRL, Ui};

#[test]
fn camera_changes_never_resize_the_program() {
    let mut ui = Ui::new();
    let id = ui.add("size", &["size", "30"], 100.0);
    ui.wait(&id, "size 40x12");
    let start = ui.app.doc.current().camera;
    let p = pos2(1200.0, 700.0);
    let anchor = start.to_world(point(1200.0, 700.0));
    for lines in [-1.0, -3.0, -5.0, 4.0, 9.0] {
        ui.wheel(p, lines, CTRL);
        let c = ui.app.doc.current().camera;
        let q = c.to_screen(anchor);
        assert!((q.x - 1200.0).abs() < 0.01 && (q.y - 700.0).abs() < 0.01, "zoom keeps the cursor fixed");
    }
    assert_ne!(ui.app.doc.current().camera.zoom, 1.0);
    ui.drag(pos2(1400.0, 900.0), pos2(1300.0, 850.0), PointerButton::Middle);
    ui.app.fit_all();
    ui.frame(vec![]);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(ui.screen(&id).matches("size ").count(), 1);
    ui.app.doc.current_mut().camera = Camera::default();
    let r = ui.rect(&id);
    let corner = pos2(r.right() as f32, r.bottom() as f32);
    ui.drag(corner, corner + vec2(80.0, 34.0), PointerButton::Primary);
    ui.wait(&id, "size 50x14");
}

#[test]
fn frames_move_and_undo_restores_layout_only() {
    let mut ui = Ui::new();
    let a = ui.add("a", &["echo", "A"], 100.0);
    let b = ui.add("b", &["echo", "B"], 600.0);
    ui.wait(&a, "echo A ready");
    ui.wait(&b, "echo B ready");
    let (ra, rb) = (ui.rect(&a), ui.rect(&b));
    let from = ui.header(&a);
    ui.drag(from, from + vec2(30.0, 200.0), PointerButton::Primary);
    let moved = ui.rect(&a);
    assert!((moved.x - ra.x - 30.0).abs() < 0.01 && (moved.y - ra.y - 200.0).abs() < 0.01);
    assert_eq!(ui.rect(&b), rb);
    ui.text("kept");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&a, "[A] kept");
    ui.app.trigger(Action::Undo);
    ui.frame(vec![]);
    assert_eq!(ui.rect(&a), ra);
    assert_eq!(ui.screen(&a).matches("[A] kept").count(), 1, "undo never replays input");
}

#[test]
fn ctrl_drag_moves_a_terminal_from_its_body() {
    let mut ui = Ui::new();
    let a = ui.add("a", &["raw"], 100.0);
    let b = ui.add("b", &["echo", "B"], 600.0);
    ui.wait(&a, "raw ready");
    ui.wait(&b, "echo B ready");
    let (ra, rb) = (ui.rect(&a), ui.rect(&b));
    let by = vec2(30.0, 200.0);
    let ctrl_drag = |ui: &mut Ui, from: Pos2| {
        ui.modifiers = CTRL;
        ui.drag(from, from + by, PointerButton::Primary);
        ui.modifiers = Modifiers::NONE;
    };
    let shifted = |r: Rect, now: Rect| {
        (now.x - r.x - 30.0).abs() < 0.01
            && (now.y - r.y - 200.0).abs() < 0.01
            && (now.w, now.h) == (r.w, r.h)
    };
    let from = ui.at(&a, 0.5, 0.6);
    ctrl_drag(&mut ui, from);
    assert!(shifted(ra, ui.rect(&a)));
    assert_eq!(ui.rect(&b), rb);
    // Nothing was selected as text: Ctrl+C still interrupts, in the terminal that moved.
    ui.key(Key::C, CTRL);
    ui.wait(&a, "<03>");
    ui.app.trigger(Action::Undo);
    ui.frame(vec![]);
    assert_eq!(ui.rect(&a), ra);

    // Without movement, Ctrl+click on a header still adds to the selection, which moves together.
    ui.click(ui.header(&a));
    ui.modifiers = CTRL;
    ui.click(ui.header(&b));
    ui.modifiers = Modifiers::NONE;
    assert_eq!((ui.rect(&a), ui.rect(&b)), (ra, rb));
    let from = ui.at(&b, 0.5, 0.6);
    ctrl_drag(&mut ui, from);
    assert!(shifted(ra, ui.rect(&a)) && shifted(rb, ui.rect(&b)));

    // Without movement, Ctrl+click on a body still activates that terminal.
    ui.modifiers = CTRL;
    ui.click(ui.at(&b, 0.5, 0.6));
    ui.modifiers = Modifiers::NONE;
    ui.text("hi");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&b, "[B] hi");
}

#[test]
fn wheel_scrolls_the_active_terminal_and_pans_elsewhere() {
    let mut ui = Ui::new();
    let id = ui.add("flood", &["flood", "300", "hold"], 100.0);
    ui.wait(&id, "flood done");
    ui.click(ui.at(&id, 0.5, 0.6));
    let p = ui.at(&id, 0.5, 0.6);
    let camera = ui.app.doc.current().camera;
    ui.wheel(p, 4.0, Modifiers::NONE);
    let offset = |ui: &Ui| ui.app.terminal(&id).unwrap().with(|t| t.grid().display_offset());
    assert_eq!(offset(&ui), 12);
    assert_eq!(ui.app.doc.current().camera, camera);
    ui.wheel(pos2(1300.0, 800.0), -2.0, Modifiers::NONE);
    assert_eq!(offset(&ui), 12);
    assert!(ui.app.doc.current().camera.origin.y > camera.origin.y);
}
