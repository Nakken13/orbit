//! Distraction-free mode: one terminal, no bars, one discreet sign for what needs the user.

use std::time::Duration;

use eframe::App as _;
use eframe::egui::{Event, Id, Key, Modifiers, Order, Pos2, pos2, vec2};
use orbit::app::Start;
use orbit::app::status::Kind as Status;
use orbit::geometry::{Camera, Rect, point};
use orbit::model::{Kind, Session, Workspace};
use orbit::settings::Action;

use super::super::canvas::objects::note;
use super::super::{CTRL_SHIFT, Ui};
use super::BARS;

impl Ui {
    fn bars_shown(&self) -> Vec<&'static str> {
        BARS.into_iter().filter(|b| self.area(Order::Middle, Id::unique(*b)).is_some()).collect()
    }

    fn sign(&self) -> Option<eframe::egui::Rect> {
        self.area(Order::Middle, Id::unique("focus-sign"))
    }

    fn point_at(&mut self, p: Pos2) {
        self.frame(vec![Event::PointerMoved(p)]);
        self.settle();
    }

    fn enter_focus(&mut self) {
        self.key(Key::X, CTRL_SHIFT);
        self.settle();
    }
}

fn pair() -> (Ui, String, String) {
    let mut ui = Ui::new();
    let one = ui.add("one", &["idle"], 100.0);
    let two = ui.add("two", &["idle"], 900.0);
    ui.app.activate(Some(&one));
    ui.settle();
    (ui, one, two)
}

#[test]
fn hides_the_bars_and_dims_the_rest_then_restores_the_view() {
    let (mut ui, one, _) = pair();
    let n = ui.app.doc.current().sessions.len();
    let camera = ui.app.doc.current().camera;
    let shapes = ui.flat().len();
    ui.enter_focus();
    assert_eq!(ui.bars_shown(), [""; 0]);
    assert_eq!(ui.dimmed(), ["two"]);
    assert!(ui.sees(ui.rect(&one)));
    assert_ne!(ui.app.doc.current().camera, camera);
    assert!(ui.flat().len() < shapes, "draws less than normal mode");
    assert_eq!(ui.app.doc.current().sessions.len(), n);

    ui.enter_focus();
    assert_eq!(ui.bars_shown(), BARS);
    assert!(ui.dimmed().is_empty());
    assert_eq!(ui.app.doc.current().camera, camera);
}

#[test]
fn a_note_beside_the_terminal_is_dimmed_too() {
    let (mut ui, one, _) = pair();
    let id = note(&mut ui, "beside", 100.0, 600.0);
    ui.app.activate(Some(&one));
    ui.enter_focus();
    assert!(ui.veiled(ui.rect(&id)));
}

#[test]
fn nothing_happens_without_a_chosen_terminal() {
    let (mut ui, ..) = pair();
    ui.app.activate(None);
    ui.settle();
    ui.enter_focus();
    assert_eq!(ui.bars_shown(), BARS);
    assert_eq!(ui.app.notices(), ["Select a terminal first"]);
}

#[test]
fn the_pointer_near_an_edge_brings_its_bars_back() {
    let (mut ui, ..) = pair();
    ui.enter_focus();
    ui.point_at(pos2(800.0, 2.0));
    assert_eq!(ui.bars_shown(), ["identity", "attention", "tools"]);
    // It stays while the pointer is on the bar.
    let tools = ui.bar("tools").center();
    ui.point_at(tools);
    assert_eq!(ui.bars_shown(), ["identity", "attention", "tools"]);
    ui.point_at(pos2(800.0, 500.0));
    assert_eq!(ui.bars_shown(), [""; 0]);
    ui.point_at(pos2(800.0, 998.0));
    assert_eq!(ui.bars_shown(), ["toolbar", "minimap"]);
}

#[test]
fn one_discreet_sign_appears_with_a_request_and_leads_to_it() {
    let (mut ui, ..) = pair();
    ui.enter_focus();
    assert!(ui.sign().is_none());
    let mut s = Session::new("asks", Kind::Claude, None, Rect::new(5000.0, 5000.0, 816.0, 558.0));
    s.env.insert("ORBIT_FIXTURE_SCENE".into(), "permission".into());
    let id = ui.app.add_session(s, Start::Fresh);
    ui.until("the permission", |a| {
        a.doc.current().session(&id).is_some_and(|s| a.status(s).kind == Status::Permission)
    });
    ui.settle();
    let sign = ui.sign().expect("a sign");
    assert!(sign.width() < 80.0 && sign.height() < 40.0, "{sign:?}");
    assert!(ui.mark(0).is_none(), "one sign only");
    ui.click(sign.center());
    ui.settle();
    assert!(ui.sees(ui.rect(&id)));
    assert_eq!(ui.bars_shown(), [""; 0], "the mode goes on");
    assert!(!ui.veiled(ui.rect(&id)));
}

#[test]
fn escape_reaches_the_program_and_the_shortcut_leaves() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.activate(Some(&id));
    ui.enter_focus();
    let before = ui.screen(&id);
    ui.key(Key::Escape, Modifiers::NONE);
    ui.until("the program to get Escape", |a| a.terminal(&id).unwrap().screen_text() != before);
    assert_eq!(ui.bars_shown(), [""; 0]);
    ui.enter_focus();
    assert!(!ui.bars_shown().is_empty());
}

#[test]
fn closing_the_terminal_leaves_the_mode() {
    let (mut ui, one, two) = pair();
    ui.enter_focus();
    ui.app.discard(&one);
    ui.app.discard(&two);
    ui.settle();
    assert!(ui.bars_shown().contains(&"identity"));
}

#[test]
fn the_mode_does_not_survive_a_restart() {
    let (mut ui, ..) = pair();
    let camera = ui.app.doc.current().camera;
    ui.app.trigger(Action::FocusMode);
    ui.settle();
    ui.app.on_exit(None);
    let dir = ui.dir.clone();
    ui.dir = Ui::folder();
    drop(ui);
    let ui = Ui::open(dir);
    assert_eq!(ui.app.doc.current().camera, camera);
    assert!(ui.bars_shown().contains(&"identity"));
}

#[test]
fn an_autosave_keeps_the_view_from_before() {
    let (mut ui, ..) = pair();
    let camera = ui.app.doc.current().camera;
    ui.enter_focus();
    std::thread::sleep(Duration::from_millis(1400));
    ui.settle();
    // The thread that saves has its own pace.
    std::thread::sleep(Duration::from_millis(500));
    let copy = Ui::folder();
    for f in std::fs::read_dir(&ui.dir).unwrap().flatten().filter(|f| f.path().is_file()) {
        std::fs::copy(f.path(), copy.join(f.file_name())).unwrap();
    }
    assert_eq!(Ui::open(copy).app.doc.current().camera, camera);
}

#[test]
fn a_filter_is_set_aside_so_that_escape_reaches_the_program() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.activate(Some(&id));
    ui.app.test_counts = Some(3);
    ui.app.filter = Some(Status::Question);
    ui.settle();
    ui.enter_focus();
    assert_eq!(ui.app.filter, None);
    let before = ui.screen(&id);
    ui.key(Key::Escape, Modifiers::NONE);
    ui.until("the program to get Escape", |a| a.terminal(&id).unwrap().screen_text() != before);
    ui.enter_focus();
    assert_eq!(ui.app.filter, Some(Status::Question));
}

#[test]
fn the_inspector_stays_as_it_was_and_the_terminal_is_in_the_middle() {
    let (mut ui, one, _) = pair();
    ui.app.trigger(Action::Inspector);
    ui.settle();
    ui.enter_focus();
    let middle = ui.at(&one, 0.5, 0.5).x;
    assert!((middle - ui.size.x / 2.0).abs() < 2.0, "{middle}");
    ui.app.trigger(Action::Inspector);
    ui.settle();
    assert!(ui.app.settings.blocks.inspector.open, "asking for what was open does not close it");
    assert!(ui.bars_shown().contains(&"identity"));
}

#[test]
fn asking_for_the_minimap_in_the_mode_does_not_switch_it_off() {
    let (mut ui, ..) = pair();
    ui.enter_focus();
    ui.app.trigger(Action::Minimap);
    ui.settle();
    assert!(ui.app.settings.show_minimap);
    assert!(ui.bars_shown().contains(&"minimap"));
}

#[test]
fn going_to_another_workspace_keeps_the_view_asked_for() {
    let (mut ui, ..) = pair();
    let camera = ui.app.doc.current().camera;
    let mut other = Workspace::new("other");
    other.camera = Camera { origin: point(300.0, 200.0), zoom: 0.5 };
    ui.app.doc.workspaces.push(other);
    ui.app.doc.active = 1;
    let token = ui.app.view_token();
    // Its saved view is not the one asked for.
    ui.app.doc.current_mut().camera = Camera::default();
    ui.app.doc.active = 0;
    ui.enter_focus();
    ui.app.return_to(&token);
    ui.settle();
    assert_eq!(ui.app.doc.current().camera, Camera { origin: point(300.0, 200.0), zoom: 0.5 });
    assert!(ui.bars_shown().contains(&"identity"));
    assert_eq!(ui.app.doc.workspaces[0].camera, camera);
}

#[test]
fn coming_back_to_a_workspace_by_hand_finds_its_view_from_before() {
    let (mut ui, one, _) = pair();
    let camera = ui.app.doc.current().camera;
    ui.app.doc.current_mut().name = "first".into();
    ui.app.doc.workspaces.push(Workspace::new("other"));
    ui.app.doc.active = 1;
    let there = ui.add("there", &["idle"], 100.0);
    ui.app.doc.active = 0;
    ui.app.activate(Some(&one));
    ui.enter_focus();
    assert_ne!(ui.app.doc.current().camera, camera);
    ui.app.focus_session(&there);
    ui.settle();
    assert_eq!((ui.app.doc.active, ui.bars_shown().len()), (1, 0), "the mode goes on there");
    ui.point_at(pos2(800.0, 2.0));
    let selector = ui.bar("identity").left_center() + vec2(30.0, 0.0);
    ui.click(selector);
    ui.settle();
    ui.click_text("first");
    assert_eq!(ui.app.doc.active, 0);
    assert_eq!(ui.app.doc.current().camera, camera);
}
