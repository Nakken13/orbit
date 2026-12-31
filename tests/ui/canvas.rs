//! Camera, frames and gestures on the canvas.

mod keyboard;
pub mod objects;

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

/// Views, fitting and flights. `canvas::camera` selects these tests.
mod camera {
    use eframe::egui::{Event, MouseWheelSource, MouseWheelUnit, TouchPhase};
    use orbit::geometry::MAX_ZOOM;
    use orbit::model::Workspace;

    use super::*;
    use crate::CTRL_SHIFT;

    /// Clear of the bars, and of the invitation that an empty workspace shows in its middle.
    const FREE: Pos2 = pos2(800.0, 800.0);

    fn now(ui: &Ui) -> Camera {
        ui.app.doc.current().camera
    }

    fn go(ui: &mut Ui, action: Action) -> Camera {
        ui.app.trigger(action);
        ui.frame(vec![]);
        now(ui)
    }

    fn sees(ui: &Ui, r: Rect) -> bool {
        let s = now(ui).rect_to_screen(r);
        s.x >= 0.0 && s.y >= 0.0 && s.right() <= 1600.0 && s.bottom() <= 1000.0
    }

    fn press(button: PointerButton, pressed: bool) -> Vec<Event> {
        let modifiers = Modifiers::NONE;
        vec![Event::PointerMoved(FREE), Event::PointerButton { pos: FREE, button, pressed, modifiers }]
    }

    fn notch(lines: f32, modifiers: Modifiers) -> Vec<Event> {
        let (unit, delta, phase) = (MouseWheelUnit::Line, vec2(0.0, lines), TouchPhase::Move);
        let source = MouseWheelSource::Wheel;
        vec![Event::PointerMoved(FREE), Event::MouseWheel { unit, delta, modifiers, phase, source }]
    }

    /// A camera that has just left for a distant terminal, and where it goes.
    fn flying() -> (Ui, Camera) {
        let mut ui = Ui::new();
        ui.add("far", &["idle"], 20_000.0);
        let start = now(&ui);
        let to = go(&mut ui, Action::FitAll);
        assert_eq!(go(&mut ui, Action::Back), start);
        ui.app.settings.reduced_motion = false;
        ui.frame(vec![]);
        ui.app.fit_all();
        assert_eq!(now(&ui), start, "it has only just left");
        (ui, to)
    }

    fn rest(ui: &mut Ui) -> Camera {
        std::thread::sleep(Duration::from_millis(350));
        ui.frame(vec![]);
        now(ui)
    }

    #[test]
    fn back_then_forward_returns_to_the_same_view() {
        let mut ui = Ui::new();
        let a = ui.add("a", &["idle"], 100.0);
        let b = ui.add("b", &["idle"], 5000.0);
        ui.app.focus_session(&a);
        ui.frame(vec![]);
        let first = now(&ui);
        ui.app.focus_session(&b);
        ui.frame(vec![]);
        let second = now(&ui);
        assert_ne!(first, second);
        ui.key(Key::B, CTRL_SHIFT);
        assert_eq!(now(&ui), first);
        ui.key(Key::Y, CTRL_SHIFT);
        assert_eq!(now(&ui), second);
    }

    #[test]
    fn a_pan_by_hand_is_one_step_and_a_small_one_is_none() {
        let mut ui = Ui::new();
        let start = now(&ui);
        ui.drag(pos2(1200.0, 800.0), pos2(200.0, 800.0), PointerButton::Middle);
        let there = now(&ui);
        assert!((there.origin.x - start.origin.x - 1000.0).abs() < 0.01);
        assert_eq!(go(&mut ui, Action::Back), start);
        assert_eq!(go(&mut ui, Action::Back), start, "one step, not one per frame");
        assert_eq!(go(&mut ui, Action::Forward), there);
        ui.drag(FREE, FREE - vec2(100.0, 0.0), PointerButton::Middle);
        assert_ne!(now(&ui), there);
        assert_eq!(go(&mut ui, Action::Back), start, "the small move is not a step");
    }

    #[test]
    fn each_workspace_has_its_own_views() {
        let mut ui = Ui::new();
        ui.add("far", &["idle"], 20_000.0);
        let start = now(&ui);
        let fitted = go(&mut ui, Action::FitAll);
        let first = ui.app.view_token();
        ui.app.doc.workspaces.push(Workspace::new("Other"));
        ui.app.doc.active = 1;
        let second = ui.app.view_token();
        assert_eq!(go(&mut ui, Action::Back), Camera::default(), "nothing to return to here");
        ui.app.return_to(&first);
        ui.frame(vec![]);
        assert_eq!((ui.app.doc.active, now(&ui)), (0, fitted));
        assert_eq!(go(&mut ui, Action::Back), start);
        ui.app.return_to(&first);
        assert_eq!(now(&ui), fitted, "also within a workspace");
        ui.app.doc.workspaces.remove(1);
        ui.app.return_to(&second);
        ui.frame(vec![]);
        assert_eq!((ui.app.doc.active, now(&ui)), (0, fitted), "that workspace is gone");
    }

    #[test]
    fn fit_selection_shows_one_terminal_several_or_a_wide_group() {
        let mut ui = Ui::new();
        let a = ui.add("a", &["idle"], 100.0);
        let b = ui.add("b", &["idle"], 20_000.0);
        let (ra, rb) = (ui.rect(&a), ui.rect(&b));
        ui.app.select(vec![b.clone()]);
        ui.key(Key::L, CTRL_SHIFT);
        assert!(sees(&ui, rb) && !sees(&ui, ra) && now(&ui).zoom == 1.0);
        ui.app.select(vec![a, b]);
        go(&mut ui, Action::FitSelection);
        assert!(sees(&ui, ra) && sees(&ui, rb));

        go(&mut ui, Action::Group);
        let group = ui.app.doc.current().groups[0].rect;
        ui.app.doc.current_mut().camera = Camera::default();
        go(&mut ui, Action::FitSelection);
        assert!(sees(&ui, group), "the selected group");
        let title = now(&ui).rect_to_screen(group);
        ui.app.doc.current_mut().camera.zoom *= 0.8;
        ui.frame(vec![]);
        let title = pos2(title.x as f32 + 60.0, (title.y * 0.8) as f32 - 8.0);
        ui.menu_at(title);
        ui.click_text("Fit group");
        assert!(sees(&ui, group) && now(&ui).zoom > 0.07);
    }

    #[test]
    fn fitting_nothing_leaves_the_view_and_says_why() {
        let mut ui = Ui::new();
        let start = now(&ui);
        assert_eq!(go(&mut ui, Action::FitAll), start);
        assert!(ui.app.notices().is_empty());
        assert_eq!(go(&mut ui, Action::FitSelection), start);
        assert_eq!(ui.app.notices(), ["Select a terminal or a group first"]);
    }

    #[test]
    fn a_flight_arrives_and_then_asks_for_no_more_frames() {
        let (mut ui, to) = flying();
        ui.frame(vec![]);
        assert!(ui.app.camera_flying() && ui.next_frame.is_zero());
        assert_eq!(rest(&mut ui), to, "after 350 ms");
        std::thread::sleep(Duration::from_millis(100));
        // The interface itself asks for a few frames after a change.
        ui.settle();
        assert!(!ui.app.camera_flying() && !ui.next_frame.is_zero(), "{:?}", ui.next_frame);
    }

    #[test]
    fn reduced_motion_jumps_without_a_flight() {
        let (mut ui, to) = flying();
        ui.app.settings.reduced_motion = true;
        ui.app.doc.current_mut().camera = Camera::default();
        ui.frame(vec![]);
        assert_eq!(now(&ui), to, "a flight under way ends");
        go(&mut ui, Action::Back);
        ui.app.fit_all();
        assert_eq!(now(&ui), to, "before any frame");
    }

    #[test]
    fn a_press_or_the_wheel_stops_a_flight_where_it_is() {
        for events in [
            press(PointerButton::Middle, true),
            press(PointerButton::Primary, true),
            press(PointerButton::Secondary, true),
            notch(-1.0, Modifiers::NONE),
        ] {
            let (mut ui, to) = flying();
            ui.frame(events.clone());
            let stopped = now(&ui);
            assert_ne!(stopped, to);
            assert_eq!(rest(&mut ui), stopped, "{events:?}");
        }
    }

    #[test]
    fn dragging_and_the_minimap_stop_a_flight() {
        let (mut ui, to) = flying();
        ui.app.trigger(Action::Back);
        ui.frame(press(PointerButton::Middle, true));
        rest(&mut ui);
        ui.app.fit_all();
        ui.frame(vec![]);
        ui.frame(vec![Event::PointerMoved(FREE + vec2(10.0, 0.0))]);
        let stopped = now(&ui);
        assert_ne!(stopped, to);
        assert_eq!(rest(&mut ui), stopped, "a flight that began during a drag");

        let (mut ui, to) = flying();
        let map = pos2(1410.0, 835.0);
        ui.frame(vec![Event::PointerMoved(map)]);
        ui.button(map, PointerButton::Primary, true);
        ui.button(map, PointerButton::Primary, false);
        let stopped = now(&ui);
        assert_ne!(stopped, to);
        assert_eq!(rest(&mut ui), stopped, "the minimap");
    }

    #[test]
    fn a_stopped_flight_leaves_no_view_behind() {
        let (mut ui, _) = flying();
        ui.frame(notch(-1.0, Modifiers::NONE));
        ui.app.settings.reduced_motion = true;
        ui.frame(notch(-30.0, Modifiers::NONE));
        assert_ne!(now(&ui), Camera::default());
        assert_eq!(go(&mut ui, Action::Back), Camera::default(), "neither its goal nor where it stopped");
    }

    #[test]
    fn zooming_stops_a_flight_and_its_notches_add_up() {
        let mut ui = Ui::new();
        ui.frame(notch(2.0, CTRL));
        ui.frame(notch(2.0, CTRL));
        let expected = now(&ui);
        assert!(expected.zoom > 1.5);
        ui.app.doc.current_mut().camera = Camera::default();
        ui.app.settings.reduced_motion = false;
        ui.frame(notch(2.0, CTRL));
        ui.frame(notch(2.0, CTRL));
        assert!(now(&ui).zoom < expected.zoom, "it takes time");
        let end = rest(&mut ui);
        assert!((end.zoom - expected.zoom).abs() < 1e-9, "{end:?}");
        let (x, y) = (end.origin.x - expected.origin.x, end.origin.y - expected.origin.y);
        assert!(x.hypot(y) < 0.01, "about the pointer: {end:?}");

        let (mut ui, _) = flying();
        ui.frame(notch(1.0, CTRL));
        let stopped = now(&ui);
        let under = |c: Camera| c.to_world(point(FREE.x.into(), FREE.y.into()));
        let end = rest(&mut ui);
        let (a, b) = (under(stopped), under(end));
        assert!((a.x - b.x).hypot(a.y - b.y) < 0.01 && end.zoom > stopped.zoom, "from where it was");
    }

    #[test]
    fn a_workspace_left_during_a_flight_shows_where_it_went() {
        let (mut ui, to) = flying();
        ui.app.doc.workspaces.push(Workspace::new("Other"));
        ui.app.doc.active = 1;
        let other = ui.app.view_token();
        ui.app.doc.active = 0;
        let token = ui.app.view_token();
        ui.frame(vec![]);
        ui.app.return_to(&other);
        assert_eq!((ui.app.doc.active, ui.app.doc.workspaces[0].camera), (1, to));
        ui.app.settings.reduced_motion = true;
        ui.app.return_to(&token);
        assert_eq!(now(&ui), to, "a token taken during a flight holds its destination");
    }

    #[test]
    fn duplicating_several_terminals_is_one_step() {
        let mut ui = Ui::new();
        let ids = [ui.add("a", &["idle"], 100.0), ui.add("b", &["idle"], 1500.0)];
        let w = ui.app.doc.current_mut();
        w.sessions.iter_mut().for_each(|s| s.rect.w = 1200.0);
        w.camera.zoom = 0.3;
        ui.frame(vec![]);
        let start = now(&ui);
        ui.app.select(ids.to_vec());
        assert_ne!(go(&mut ui, Action::Duplicate), start, "the copies are too small to read from there");
        assert_eq!(ui.app.doc.current().sessions.len(), 4);
        assert_eq!(go(&mut ui, Action::Back), start, "the view of the first copy was never shown");
    }

    #[test]
    fn a_notch_beyond_the_zoom_limit_does_nothing() {
        let mut ui = Ui::new();
        ui.app.settings.reduced_motion = false;
        ui.app.doc.current_mut().camera.zoom = MAX_ZOOM;
        rest(&mut ui);
        ui.frame(notch(1.0, CTRL));
        assert!(!ui.app.camera_flying());
        ui.frame(notch(-1.0, CTRL));
        assert!(ui.app.camera_flying());
    }
}

/// Focusing a terminal where the camera already is. `canvas::focus` selects these tests.
mod focus {
    use eframe::egui::Shape;

    use super::*;

    /// A terminal that fills the window, left as a preview: its cells of 21 pixels are under the
    /// readable size that the user chose.
    fn left_in_place() -> (Ui, String) {
        let mut ui = Ui::new();
        ui.app.settings.blocks.readable.cell = 24.0;
        let id = ui.add("a", &["echo", "A"], 100.0);
        ui.wait(&id, "echo A ready");
        ui.app.focus_session(&id);
        ui.settle();
        ui.app.activate(None);
        ui.until("the camera to rest", |a| !a.camera_flying());
        ui.frame(vec![]);
        (ui, id)
    }

    fn takes(ui: &mut Ui, id: &str, line: &str) {
        ui.text(line);
        ui.key(Key::Enter, Modifiers::NONE);
        ui.wait(id, &format!("[A] {line}"));
    }

    #[test]
    fn a_terminal_focused_again_in_place_takes_typing() {
        for reduced in [true, false] {
            let (mut ui, id) = left_in_place();
            ui.app.settings.reduced_motion = reduced;
            let view = ui.app.view_token();
            ui.app.focus_session(&id);
            // However late the next frame comes.
            std::thread::sleep(Duration::from_millis(120));
            ui.frame(vec![]);
            takes(&mut ui, &id, "again");
            assert_eq!(ui.app.view_token(), view, "nothing moved");
        }
    }

    #[test]
    fn a_double_click_in_place_gives_the_keyboard() {
        let (mut ui, id) = left_in_place();
        let at = ui.at(&id, 0.5, 0.6);
        ui.click(at);
        ui.button(at, PointerButton::Primary, true);
        ui.button(at, PointerButton::Primary, false);
        ui.settle();
        takes(&mut ui, &id, "clicked");
    }

    /// The card has not been drawn again when the first letter comes.
    #[test]
    fn a_letter_right_after_the_focus_is_no_shortcut() {
        let (mut ui, id) = left_in_place();
        ui.app.settings.shortcuts.insert(Action::Rename, "R".into());
        ui.app.focus_session(&id);
        ui.letter(Key::R, "r");
        assert!(!ui.app.dialog_open(), "R renames on the canvas");
        takes(&mut ui, &id, "then");
    }

    /// An overview draws no cells of the terminal.
    #[test]
    fn a_focus_from_afar_changes_the_card_once_on_arrival() {
        let (mut ui, id) = left_in_place();
        ui.app.doc.current_mut().camera.zoom = 0.2;
        ui.frame(vec![]);
        ui.app.settings.reduced_motion = false;
        ui.app.focus_session(&id);
        let mut cells = vec![];
        ui.until_drawn("the end of the flight", |ui| {
            // The dots of the canvas are a mesh too, as wide as the window.
            let middle = ui.at(&id, 0.5, 0.5);
            let drawn = ui.flat().iter().any(|(clip, s)| {
                matches!(s, Shape::Mesh(_)) && clip.contains(middle) && clip.width() < 1000.0
            });
            assert!(!drawn || ui.app.doc.current().camera.zoom == 1.25, "on the way");
            cells.push(drawn);
            !ui.app.camera_flying()
        });
        assert!(cells.len() > 4, "the flight was seen");
        cells.dedup();
        assert_eq!(cells, [false, true]);
        // A preview has cells too, but takes no text.
        takes(&mut ui, &id, "arrived");
    }

    #[test]
    fn a_terminal_already_in_use_loses_no_letter() {
        let (mut ui, id) = left_in_place();
        ui.app.focus_session(&id);
        ui.settle();
        takes(&mut ui, &id, "first");
        ui.app.focus_session(&id);
        takes(&mut ui, &id, "second");
    }
}
