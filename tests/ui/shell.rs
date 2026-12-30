//! Attention queue and minimap.

use std::time::{Duration, Instant};

use eframe::egui::{Event, Key, Modifiers, PointerButton, pos2};
use orbit::app::Start;
use orbit::app::status::Kind as Status;
use orbit::geometry::Rect;
use orbit::model::{Kind, Session};
use orbit::settings::Action;

use super::{CTRL_SHIFT, Ui};

#[test]
fn attention_queue_navigates_and_acknowledges() {
    let mut ui = Ui::new();
    let mut ids = Vec::new();
    for (i, scene) in ["done", "question", "permission", "working"].iter().enumerate() {
        let rect = Rect::new(f64::from(i as u32) * 900.0, 0.0, 816.0, 558.0);
        let mut s = Session::new(*scene, Kind::Claude, None, rect);
        s.env.insert("ORBIT_FIXTURE_SCENE".into(), (*scene).into());
        ids.push(ui.app.add_session(s, Start::Fresh));
    }
    ui.app.activate(None);
    ui.until("every session to report its state", |a| {
        let kinds: Vec<_> = a.doc.current().sessions.iter().map(|s| a.status(s).kind).collect();
        kinds == [Status::Finished, Status::Question, Status::Permission, Status::Working]
    });
    let order: Vec<_> = ui.app.queue().iter().map(|a| a.name.clone()).collect();
    assert_eq!(order, ["permission", "question", "done"]);
    // Navigation goes to the most urgent session, then walks the queue.
    ui.key(Key::J, CTRL_SHIFT);
    let visible = |ui: &Ui, id: &str| {
        let r = ui.app.doc.current().camera.rect_to_screen(ui.rect(id));
        r.x >= 0.0 && r.right() <= 1600.0
    };
    assert!(visible(&ui, &ids[2]));
    ui.key(Key::J, CTRL_SHIFT);
    assert!(visible(&ui, &ids[1]));
    // Acknowledging silences the alert, but the permission is still pending.
    ui.app.hub().unwrap().acknowledge(&ids[2]);
    let s = ui.app.status(ui.app.doc.current().session(&ids[2]).unwrap());
    assert!(s.kind == Status::Permission && s.acknowledged && !s.alerting());
    // A conversation with a turn is remembered for resuming.
    ui.frame(vec![]);
    assert!(ui.app.doc.current().session(&ids[3]).unwrap().conversation.is_some());
}

#[test]
fn minimap_follows_the_pointer_at_a_constant_scale() {
    let mut ui = Ui::new();
    ui.add("one", &["idle"], 100.0);
    ui.frame(vec![]);
    let start = ui.app.doc.current().camera;

    // Near the corner of the map, so that the view leaves the area it showed.
    let mut p = pos2(1410.0, 835.0);
    ui.frame(vec![Event::PointerMoved(p)]);
    ui.button(p, PointerButton::Primary, true);
    let pressed = ui.app.doc.current().camera.origin;
    assert_ne!(pressed, start.origin, "the press lands on the minimap");
    for _ in 0..5 {
        ui.frame(vec![]);
    }
    assert_eq!(ui.app.doc.current().camera.origin, pressed, "a still pointer keeps the view still");

    let mut last = pressed.x;
    let mut steps = Vec::new();
    for _ in 0..5 {
        p.x += 10.0;
        ui.frame(vec![Event::PointerMoved(p)]);
        let x = ui.app.doc.current().camera.origin.x;
        steps.push(x - last);
        last = x;
    }
    assert!(steps[0] > 0.0 && steps.iter().all(|s| (s - steps[0]).abs() < 1e-3), "{steps:?}");

    ui.button(p, PointerButton::Primary, false);
    ui.frame(vec![]);
    assert_eq!(ui.app.doc.current().camera.origin.x, last, "releasing does not move the view");
    ui.app.trigger(Action::Back);
    ui.frame(vec![]);
    assert_eq!(ui.app.doc.current().camera, start, "back returns to the view before the press");
}

#[test]
fn the_load_bar_can_be_hidden_in_settings() {
    let mut ui = Ui::new();
    ui.settle();
    assert_eq!(ui.texts("CPU").len(), 1);
    ui.app.trigger(Action::Settings);
    ui.click_text("Show CPU, memory and GPU load");
    ui.key(Key::Escape, Modifiers::NONE);
    ui.settle();
    assert!(!ui.app.dialog_open() && ui.texts("CPU").is_empty());
}

#[test]
fn the_shortcut_of_the_minimap_does_not_stop_the_window() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    // The font must be measured again before the terminal is drawn, or its glyphs are enormous.
    let start = Instant::now();
    ui.key(Key::M, CTRL_SHIFT);
    assert!(start.elapsed() < Duration::from_secs(4), "{:?}", start.elapsed());
}
