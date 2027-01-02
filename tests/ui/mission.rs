//! Mission Control: every session in one list over the canvas.

use std::time::Duration;

use eframe::App as _;
use eframe::egui::epaint::Shape;
use eframe::egui::{Event, Key, Modifiers, Pos2, Rect, vec2};
use orbit::app::Start;
use orbit::app::status::Kind as Status;
use orbit::geometry::{Camera, Rect as World, point};
use orbit::model::{Kind, Session, Workspace};
use orbit::settings::Action;
use orbit::theme;

use super::{CTRL, CTRL_SHIFT, Ui};

/// Asks for a permission at `p` and for an answer at `q`, answers at `d`, and works at `w`.
const OBEYS: &str = r#"
{"hook": "SessionStart"}
{"hook": "UserPromptSubmit"}
{"print": "obeys\r\n"}
{"label": "next"}
{"key": {"p": "p", "q": "q", "d": "d", "w": "w"}}
{"label": "p"}
{"hook": "PermissionRequest", "tool_name": "Bash"}
{"goto": "next"}
{"label": "q"}
{"hook": "PreToolUse", "tool_name": "AskUserQuestion", "tool_use_id": "q1"}
{"goto": "next"}
{"label": "d"}
{"hook": "Stop"}
{"goto": "next"}
{"label": "w"}
{"hook": "UserPromptSubmit"}
{"goto": "next"}
"#;

impl Ui {
    /// A made-up Claude session in the current workspace, in the state of this scene.
    fn scene(&mut self, name: &str, scene: &str, state: Status) -> String {
        self.agent(name, "ORBIT_FIXTURE_SCENE", scene, state)
    }

    /// A session at work that does what [`OBEYS`] says.
    fn obedient(&mut self, name: &str) -> String {
        let file = self.dir.join("obeys.jsonl");
        std::fs::write(&file, OBEYS).unwrap();
        let id = self.agent(name, "ORBIT_FIXTURE_SCRIPT", file.to_str().unwrap(), Status::Working);
        self.wait(&id, "obeys");
        id
    }

    fn agent(&mut self, name: &str, variable: &str, value: &str, state: Status) -> String {
        let n = self.app.doc.current().sessions.len() as f64;
        let folder = self.dir.join("storefront");
        std::fs::create_dir_all(&folder).unwrap();
        let rect = World::new(n * 840.0, 0.0, 816.0, 558.0);
        let mut s = Session::new(name, Kind::Claude, Some(folder), rect);
        s.env.insert(variable.into(), value.into());
        let id = self.app.add_session(s, Start::Fresh);
        self.app.activate(None);
        self.app.select(vec![]);
        self.reaches(&id, state);
        id
    }

    fn state(&self, id: &str) -> orbit::app::status::Status {
        self.app.status(self.app.doc.locate(id).unwrap().1)
    }

    fn reaches(&mut self, id: &str, state: Status) {
        self.until(&format!("{state:?}"), |a| a.status(a.doc.locate(id).unwrap().1).kind == state);
    }

    fn tell(&mut self, id: &str, key: &str, state: Status) {
        self.app.terminal(id).unwrap().send(key.as_bytes()).unwrap();
        self.reaches(id, state);
        self.settle();
    }

    fn open_mission(&mut self) {
        self.key(Key::E, CTRL_SHIFT);
        self.settle();
        assert!(self.mission_open());
    }

    fn mission_open(&self) -> bool {
        self.texts("Mission Control").len() == 1
    }

    /// The panel of the list.
    fn mission_panel(&self) -> Rect {
        let title = self.texts("Mission Control")[0];
        let panel = |(_, s): (Rect, &Shape)| match s {
            Shape::Rect(r) if r.fill == theme::SURFACE && r.rect.contains(title) => Some(r.rect),
            _ => None,
        };
        self.flat().into_iter().filter_map(panel).next_back().expect("the list is open")
    }

    /// Texts of the list with the middle of each, without what is on the canvas behind it.
    fn listed(&self) -> Vec<(String, Pos2)> {
        let start = self.flat().iter().rposition(|(_, s)| match s {
            Shape::Text(t) => t.galley.text() == "Mission Control",
            _ => false,
        });
        let words = |(clip, s): (Rect, &Shape)| match s {
            Shape::Text(t) => Some((t.galley.text().to_owned(), s.visual_bounding_rect().center()))
                .filter(|t| clip.contains(t.1)),
            _ => None,
        };
        self.flat().into_iter().skip(start.expect("the list is open")).filter_map(words).collect()
    }

    /// Names of the rows from top to bottom, of these.
    fn rows(&self, names: &[&str]) -> Vec<String> {
        let details = self.mission_panel().bottom() - 70.0;
        let mut rows: Vec<_> = self.listed();
        rows.retain(|(t, at)| names.contains(&t.as_str()) && at.y < details);
        rows.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
        rows.into_iter().map(|r| r.0).collect()
    }

    fn row_at(&self, name: &str) -> Pos2 {
        self.listed().into_iter().find(|t| t.0 == name).unwrap_or_else(|| panic!("no row {name}")).1
    }

    fn says(&self, what: &str) -> bool {
        self.listed().iter().any(|t| t.0.contains(what))
    }

    /// The row that the keyboard acts on.
    fn chosen(&self, names: &[&str]) -> String {
        let on = |(clip, s): (Rect, &Shape)| match s {
            Shape::Rect(r) if r.stroke.color == theme::SELECTED && r.rect.height() == 30.0 => {
                Some(r.rect.intersect(clip))
            }
            _ => None,
        };
        let row = self.flat().into_iter().filter_map(on).next_back().expect("a chosen row");
        let inside = |t: &(String, Pos2)| names.contains(&t.0.as_str()) && row.contains(t.1);
        self.listed().into_iter().find(inside).expect("a name in the chosen row").0
    }

    fn choose(&mut self, name: &str, names: &[&str]) {
        for _ in 0..names.len() + 1 {
            if self.chosen(names) == name {
                return;
            }
            self.key(Key::ArrowDown, Modifiers::NONE);
            self.settle();
        }
        panic!("{name} is never chosen");
    }
}

#[test]
fn the_same_key_or_escape_returns_to_the_exact_view() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.activate(Some(&id));
    let camera = Camera { origin: point(-37.5, 21.25), zoom: 0.93 };
    ui.app.doc.current_mut().camera = camera;
    ui.settle();
    let view = ui.app.view_token();
    for (key, modifiers) in [(Key::E, CTRL_SHIFT), (Key::Escape, Modifiers::NONE)] {
        ui.open_mission();
        ui.text("nothing for the terminal");
        ui.key(Key::ArrowDown, Modifiers::NONE);
        ui.key(Key::K, CTRL);
        ui.key(Key::P, CTRL);
        ui.key(key, modifiers);
        ui.settle();
        assert!(!ui.mission_open() && !ui.app.dialog_open(), "{key:?}");
        assert_eq!((ui.app.view_token(), ui.app.doc.current().camera), (view.clone(), camera));
        assert_eq!(ui.app.selected(), std::slice::from_ref(&id));
    }
    assert!(!ui.screen(&id).contains('<') && !ui.screen(&id).contains("nothing"), "{}", ui.screen(&id));
    ui.text("z");
    ui.wait(&id, "<7a>");
}

#[test]
fn the_shortcut_can_be_changed() {
    let mut ui = Ui::new();
    ui.app.settings.shortcuts.insert(Action::MissionControl, "F9".into());
    ui.key(Key::E, CTRL_SHIFT);
    ui.settle();
    assert!(!ui.app.dialog_open());
    ui.key(Key::F9, Modifiers::NONE);
    ui.settle();
    assert!(ui.mission_open() && ui.says("There is no session yet"));
    ui.key(Key::F9, Modifiers::NONE);
    ui.settle();
    assert!(!ui.app.dialog_open());
}

/// Four states in two workspaces, and one that is not running.
const NAMES: [&str; 5] = ["Release notes", "Search index", "Checkout flow", "Token refresh", "Old review"];

fn five(ui: &mut Ui) -> Vec<String> {
    let mut ids =
        vec![ui.scene(NAMES[0], "done", Status::Finished), ui.scene(NAMES[1], "editing", Status::Working)];
    ui.app.doc.workspaces.push(Workspace::new("Second"));
    ui.app.doc.active = 1;
    ids.push(ui.scene(NAMES[2], "permission", Status::Permission));
    ids.push(ui.scene(NAMES[3], "error", Status::Error));
    let folder = Some(ui.dir.join("billing"));
    ids.push(ui.place(NAMES[4], Kind::Claude, folder, World::new(0.0, 900.0, 816.0, 558.0)));
    ui.app.doc.active = 0;
    ui.settle();
    ids
}

#[test]
fn every_session_of_every_workspace_has_one_row_by_need() {
    let mut ui = Ui::new();
    five(&mut ui);
    ui.open_mission();
    let order = ["Token refresh", "Checkout flow", "Release notes", "Search index", "Old review"];
    assert_eq!(ui.rows(&NAMES), order);
    assert_eq!(ui.chosen(&NAMES), "Token refresh");
    let row = |ui: &Ui, name: &str| -> Vec<String> {
        let y = ui.row_at(name).y;
        let mut all: Vec<_> = ui.listed().into_iter().filter(|t| (t.1.y - y).abs() < 6.0).collect();
        all.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
        all.into_iter().map(|t| t.0).collect()
    };
    let checkout = row(&ui, "Checkout flow");
    let told =
        ["Permission", "Checkout flow", "storefront", "Permission for Bash", "Permission requested: Bash"];
    assert_eq!(checkout[..5], told, "{checkout:?}");
    assert!(checkout[5].ends_with('s') || checkout[5].ends_with('m'), "{checkout:?}");
    assert!(row(&ui, "Search index").contains(&"Editing".to_owned()));
    assert_eq!(row(&ui, "Old review"), ["Not running", "Old review", "billing"]);
}

#[test]
fn filters_and_typing_narrow_the_list() {
    let mut ui = Ui::new();
    five(&mut ui);
    ui.open_mission();
    for (filter, rows) in [
        ("Working", &["Search index"][..]),
        ("Requires action", &["Token refresh", "Checkout flow"]),
        ("Questions", &[]),
        ("Response ready", &["Release notes"]),
        ("Errors", &["Token refresh"]),
        ("Unknown", &[]),
    ] {
        // Also a word of a row or of the details; the filters are above.
        let at = ui.listed().into_iter().filter(|t| t.0 == filter).min_by(|a, b| a.1.y.total_cmp(&b.1.y));
        ui.click(at.unwrap().1);
        ui.settle();
        assert_eq!(ui.rows(&NAMES), rows, "{filter}");
        assert_eq!(ui.says("No session matches"), rows.is_empty(), "{filter}");
    }
    let all = ui.listed().into_iter().find(|t| t.0 == "All").unwrap().1;
    ui.click(all);
    ui.settle();
    ui.text("STORE check");
    ui.settle();
    assert_eq!(ui.rows(&NAMES), ["Checkout flow"], "typing goes on after a click on a filter");
    ui.key(Key::A, CTRL);
    ui.text("billing");
    ui.settle();
    assert_eq!(ui.rows(&NAMES), ["Old review"]);
}

#[test]
fn the_order_stays_while_the_list_is_used() {
    let mut ui = Ui::new();
    let names = ["First", "Second", "Third"];
    let ids = names.map(|n| ui.obedient(n));
    ui.tell(&ids[0], "p", Status::Permission);
    ui.open_mission();
    let order = ui.rows(&names);
    assert_eq!(order, names);
    ui.choose("Second", &names);
    let before = ui.row_at("Third");
    ui.frame(vec![Event::PointerMoved(before)]);

    ui.tell(&ids[2], "q", Status::Question);
    assert_eq!((ui.rows(&names), ui.row_at("Third")), (order.clone(), before), "nothing moves");
    assert_eq!(ui.chosen(&names), "Second");
    assert!(ui.says("New: Third, Waiting for you"));
    assert!(ui.listed().iter().find(|t| t.0.starts_with("New:")).unwrap().1.y < ui.row_at("First").y);
    ui.tell(&ids[0], "w", Status::Working);
    assert_eq!(ui.rows(&names), order, "what is over stays in its place too");

    ui.key(Key::F5, Modifiers::NONE);
    ui.settle();
    // The first works since before the second.
    assert_eq!(ui.rows(&names), ["Third", "First", "Second"]);
    assert_eq!(ui.chosen(&names), "Second", "the choice stays on its session");
    assert!(!ui.says("New:"));
}

#[test]
fn acknowledge_and_snooze_silence_and_the_state_stays() {
    let mut ui = Ui::new();
    let names = ["First", "Second", "Third"];
    let ids = names.map(|n| ui.obedient(n));
    for id in &ids {
        ui.tell(id, "p", Status::Permission);
    }
    ui.open_mission();
    let left = |ui: &Ui, i: usize| ui.app.hub().unwrap().view(&ids[i]).unwrap().snoozed;
    ui.key(Key::K, CTRL);
    ui.settle();
    assert!(ui.state(&ids[0]).acknowledged);
    assert!(ui.says("Permission for Bash, acknowledged"));
    ui.choose("Second", &names);
    ui.key(Key::S, CTRL);
    let minutes = |d: Option<Duration>| d.unwrap().as_secs().div_ceil(60);
    assert_eq!(minutes(left(&ui, 1)), 10);
    ui.choose("Third", &names);
    ui.key(Key::H, CTRL);
    assert_eq!(minutes(left(&ui, 2)), 60);
    ui.settle();
    assert_eq!(ui.rows(&names), names);
    for id in &ids {
        let s = ui.state(id);
        assert!(s.kind == Status::Permission && !s.alerting());
    }
    assert_eq!(ui.listed().iter().filter(|t| t.0 == "Permission").count(), 3 + 1, "and the filter");

    // With the pointer, until the next request.
    ui.app.hub().unwrap().snooze(&ids[1], 0);
    let row = ui.row_at("Second");
    ui.frame(vec![Event::PointerMoved(row)]);
    ui.settle();
    let right = ui.mission_panel().right();
    ui.click(eframe::egui::pos2(right - 12.0 - 28.0 - 14.0, row.y));
    ui.settle();
    ui.click_text("Until it changes");
    assert!(ui.mission_open() && ui.state(&ids[1]).acknowledged);
    ui.tell(&ids[1], "w", Status::Working);
    ui.tell(&ids[1], "p", Status::Permission);
    assert!(ui.state(&ids[1]).alerting(), "a new request asks again");
}

/// A snooze outlives the state that it was asked for, so it would hide a request that comes later.
#[test]
fn a_session_that_asks_for_nothing_cannot_be_silenced_ahead() {
    let mut ui = Ui::new();
    let id = ui.obedient("Busy");
    ui.open_mission();
    for key in [Key::S, Key::H, Key::K] {
        ui.key(key, CTRL);
    }
    ui.tell(&id, "p", Status::Permission);
    assert!(ui.state(&id).alerting());
}

#[test]
fn another_workspace_keeps_a_way_back() {
    let mut ui = Ui::new();
    let ids = five(&mut ui);
    ui.app.doc.current_mut().camera = Camera { origin: point(-10.0, 33.0), zoom: 0.4 };
    ui.settle();
    let home = ui.app.view_token();
    let go = |ui: &mut Ui| {
        ui.open_mission();
        ui.choose("Checkout flow", &NAMES);
        ui.key(Key::Enter, Modifiers::NONE);
        ui.settle();
        assert!(!ui.app.dialog_open());
        assert_eq!((ui.app.doc.active, ui.app.selected()), (1, &ids[2..3]));
    };
    go(&mut ui);
    ui.key(Key::B, CTRL_SHIFT);
    assert_eq!(ui.app.view_token(), home);
    go(&mut ui);
    ui.click_text("Go back");
    assert_eq!(ui.app.view_token(), home);
    // The button beside the workspace does the same.
    go(&mut ui);
    ui.click(ui.bar("identity").right_center() - vec2(50.0, 0.0));
    ui.settle();
    assert_eq!(ui.app.view_token(), home);
    // After another move, back first undoes that move.
    go(&mut ui);
    let there = ui.app.view_token();
    ui.app.fit_all();
    ui.settle();
    ui.key(Key::B, CTRL_SHIFT);
    assert_eq!(ui.app.view_token(), there);
    ui.key(Key::B, CTRL_SHIFT);
    assert_eq!(ui.app.view_token(), home);
    // A small move is no step of its own.
    go(&mut ui);
    ui.app.doc.current_mut().camera.origin.x += 60.0;
    ui.key(Key::B, CTRL_SHIFT);
    assert_eq!(ui.app.view_token(), home);
    // The user takes hold of the camera before it arrives.
    ui.app.doc.workspaces[1].camera = Camera { origin: point(-9000.0, 4000.0), zoom: 0.3 };
    ui.open_mission();
    ui.choose("Checkout flow", &NAMES);
    ui.frame(vec![super::press(Key::Enter, true, Modifiers::NONE)]);
    ui.frame(vec![super::press(Key::Enter, false, Modifiers::NONE)]);
    assert!(ui.app.camera_flying());
    let middle = ui.window().center();
    ui.wheel(middle, 1.0, CTRL);
    ui.settle();
    assert_ne!(ui.app.view_token(), there);
    ui.key(Key::B, CTRL_SHIFT);
    assert_eq!(ui.app.view_token(), home);
    assert!(!ui.screen(&ids[2]).contains("<0d>"));
}

#[test]
fn a_visit_that_ended_is_not_undone_later() {
    let mut ui = Ui::new();
    five(&mut ui);
    ui.open_mission();
    ui.choose("Checkout flow", &NAMES);
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    let there = ui.app.view_token();
    ui.click_text("Go back");
    ui.settle();
    assert_eq!(ui.app.doc.active, 0);
    ui.app.return_to(&there);
    ui.settle();
    ui.key(Key::B, CTRL_SHIFT);
    assert_eq!(ui.app.doc.active, 1, "the user came here in another way");
}

/// A shortcut without Ctrl or Alt is also a letter of a name.
#[test]
fn letters_go_to_the_filter_even_when_they_are_shortcuts() {
    let mut ui = Ui::new();
    let id = ui.scene("Asks", "permission", Status::Permission);
    for (action, key) in [(Action::MissionControl, "M"), (Action::NextAttention, "N"), (Action::Queue, "Q")] {
        ui.app.settings.shortcuts.insert(action, key.into());
    }
    ui.letter(Key::M, "m");
    ui.settle();
    assert!(ui.mission_open());
    for (key, text) in [(Key::M, "m"), (Key::N, "n"), (Key::Q, "q")] {
        ui.letter(key, text);
    }
    ui.settle();
    assert!(ui.mission_open() && ui.says("mnq") && ui.says("No session matches"));
    assert!(ui.app.selected().is_empty(), "{id}");
}

/// Keys that arrive with the one that opens or leaves the list, as when a frame was late.
#[test]
fn keys_around_the_list_never_reach_the_terminal_before() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    let asks = ui.scene("Asks", "permission", Status::Permission);
    ui.app.activate(Some(&id));
    ui.settle();
    let press = |key, modifiers| super::press(key, true, modifiers);
    ui.modifiers = CTRL_SHIFT;
    ui.frame(vec![press(Key::E, CTRL_SHIFT), press(Key::A, Modifiers::NONE), Event::Text("a".into())]);
    ui.modifiers = Modifiers::NONE;
    ui.settle();
    assert!(ui.mission_open());
    ui.frame(vec![super::press(Key::E, false, CTRL_SHIFT), super::press(Key::A, false, Modifiers::NONE)]);
    assert!(ui.listed().iter().any(|t| t.0 == "a"), "typed in the filter");
    ui.modifiers = CTRL_SHIFT;
    ui.frame(vec![press(Key::J, CTRL_SHIFT)]);
    ui.modifiers = Modifiers::NONE;
    ui.frame(vec![press(Key::B, Modifiers::NONE), Event::Text("b".into())]);
    ui.settle();
    assert_eq!(ui.app.selected(), [asks]);
    ui.app.focus_session(&id);
    ui.settle();
    ui.text("z");
    ui.wait(&id, "<7a>");
    assert!(!ui.screen(&id).contains("<61>") && !ui.screen(&id).contains("<62>"), "{}", ui.screen(&id));
}

/// The list was asked for, and is not there yet.
#[test]
fn keys_wait_until_the_list_is_there() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.activate(Some(&id));
    ui.settle();
    let type_a = || vec![super::press(Key::A, true, Modifiers::NONE), Event::Text("a".into())];
    let release = || super::press(Key::A, false, Modifiers::NONE);
    let written = |ui: &Ui| ui.listed().iter().any(|t| t.0 == "a");
    // eframe skips the drawing of a frame that is late.
    let hook = |ui: &mut Ui, events| {
        let mut input = ui.input(events);
        ui.app.raw_input_hook(&ui.ctx.clone(), &mut input);
        assert!(input.events.is_empty(), "{:?}", input.events);
    };
    ui.modifiers = CTRL_SHIFT;
    hook(&mut ui, vec![super::press(Key::E, true, CTRL_SHIFT)]);
    ui.modifiers = Modifiers::NONE;
    hook(&mut ui, type_a());
    ui.settle();
    assert!(ui.mission_open());
    ui.frame(vec![super::press(Key::E, false, CTRL_SHIFT), release()]);
    assert!(written(&ui), "typed in the filter");
    ui.key(Key::Escape, Modifiers::NONE);
    // The palette closes before the list opens.
    ui.show(Action::Palette);
    ui.text("mission");
    ui.settle();
    ui.frame(vec![super::press(Key::Enter, true, Modifiers::NONE)]);
    ui.frame(type_a());
    ui.settle();
    ui.frame(vec![super::press(Key::Enter, false, Modifiers::NONE), release()]);
    assert!(ui.mission_open() && written(&ui));
    ui.key(Key::Escape, Modifiers::NONE);
    ui.settle();
    ui.text("z");
    ui.wait(&id, "<7a>");
    assert!(!ui.screen(&id).contains("<61>"), "{}", ui.screen(&id));
}

#[test]
fn what_is_typed_after_enter_does_not_change_where_it_goes() {
    let mut ui = Ui::new();
    let ids = ["Alpha", "Beta"].map(|n| ui.place(n, Kind::Claude, None, World::new(0.0, 0.0, 816.0, 558.0)));
    ui.open_mission();
    ui.choose("Beta", &["Alpha", "Beta"]);
    let press = |key| super::press(key, true, Modifiers::NONE);
    ui.frame(vec![press(Key::Enter), press(Key::ArrowDown), press(Key::L), Event::Text("l".into())]);
    ui.settle();
    assert!(!ui.app.dialog_open());
    assert_eq!(ui.app.selected(), &ids[1..]);
}

/// As when a frame was late.
#[test]
fn enter_goes_to_what_was_typed_in_the_same_frame() {
    let mut ui = Ui::new();
    let ids = ["Alpha", "Beta"].map(|n| ui.place(n, Kind::Claude, None, World::new(0.0, 0.0, 816.0, 558.0)));
    ui.open_mission();
    ui.frame(vec![Event::Text("beta".into()), super::press(Key::Enter, true, Modifiers::NONE)]);
    ui.frame(vec![super::press(Key::Enter, false, Modifiers::NONE)]);
    ui.settle();
    assert!(!ui.app.dialog_open());
    assert_eq!(ui.app.selected(), &ids[1..]);
}

#[test]
fn fifteen_sessions_fit_a_small_screen() {
    let mut ui = Ui::new();
    ui.size = vec2(1366.0, 768.0);
    let names: Vec<String> = (10..25).map(|n| format!("Session {n}")).collect();
    for (i, name) in names.iter().enumerate() {
        ui.place(name, Kind::Claude, None, World::new(i as f64 * 840.0, 0.0, 816.0, 558.0));
    }
    ui.open_mission();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    assert_eq!(ui.rows(&names), names);
    let panel = ui.mission_panel();
    assert!(ui.window().contains_rect(panel), "{panel:?}");
    // A lower window shows fewer, and the arrows reach them all.
    ui.size = vec2(911.0, 512.0);
    ui.settle();
    assert!(ui.rows(&names).len() < 15 && ui.window().contains_rect(ui.mission_panel()));
    ui.key(Key::ArrowUp, Modifiers::NONE);
    ui.settle();
    assert_eq!(ui.chosen(&names), "Session 24");
    ui.size = vec2(640.0, 420.0);
    ui.settle();
    assert!(ui.window().contains_rect(ui.mission_panel()), "{:?}", ui.mission_panel());
}

#[test]
fn a_silent_session_is_never_shown_as_blocked() {
    let mut ui = Ui::new();
    let names = ["Quiet", "Asks"];
    let quiet = ui.scene("Quiet", "working", Status::Working);
    ui.scene("Asks", "permission", Status::Permission);
    ui.open_mission();
    assert_eq!(ui.state(&quiet).kind, Status::Working);
    let action = ui.listed().into_iter().find(|t| t.0 == "Requires action").unwrap().1;
    ui.click(action);
    ui.settle();
    assert_eq!(ui.rows(&names), ["Asks"]);
    assert!(!ui.listed().iter().any(|t| t.0.to_lowercase().contains("blocked")));
}

/// The terminal in use counts as seen, but not while the list covers it.
#[test]
fn a_response_behind_the_list_is_not_seen_yet() {
    let mut ui = Ui::new();
    let id = ui.obedient("Busy");
    ui.app.focus_session(&id);
    ui.settle();
    ui.open_mission();
    ui.tell(&id, "d", Status::Finished);
    ui.settle();
    assert_eq!(ui.state(&id).kind, Status::Finished);
    assert!(ui.says("New: Busy, Response ready"));
    ui.key(Key::Escape, Modifiers::NONE);
    ui.reaches(&id, Status::Idle);
}

#[test]
fn peek_shows_a_terminal_and_changes_nothing() {
    let mut ui = Ui::new();
    let names = ["Answered", "Typed in"];
    let done = ui.obedient("Answered");
    ui.tell(&done, "d", Status::Finished);
    let raw = ui.add("Typed in", &["raw"], 9000.0);
    ui.wait(&raw, "raw ready");
    ui.app.activate(Some(&raw));
    ui.settle();
    let view = ui.app.view_token();
    ui.open_mission();
    let glyphs = |ui: &Ui| {
        let panel = ui.mission_panel();
        let text = |(clip, s): &(Rect, &Shape)| match s {
            Shape::Mesh(m) => panel.contains_rect(*clip) && m.vertices.len() > 8,
            _ => false,
        };
        ui.flat().iter().filter(|s| text(s)).count()
    };
    assert_eq!(glyphs(&ui), 0);
    ui.key(Key::P, CTRL);
    ui.settle();
    assert_eq!(glyphs(&ui), 1);
    assert_eq!(ui.rows(&names), names, "the list stays beside it");
    assert_eq!((ui.app.view_token(), ui.state(&done).kind), (view.clone(), Status::Finished), "not seen");
    ui.choose("Typed in", &names);
    assert_eq!(glyphs(&ui), 1);
    ui.key(Key::P, CTRL);
    ui.settle();
    assert_eq!(glyphs(&ui), 0);
    ui.key(Key::Escape, Modifiers::NONE);
    ui.settle();
    assert_eq!(ui.app.view_token(), view);
    assert!(!ui.screen(&raw).contains('<'), "{}", ui.screen(&raw));
}

#[test]
fn the_inspector_opens_on_a_session_of_another_workspace() {
    let mut ui = Ui::new();
    let ids = five(&mut ui);
    for open in [false, true] {
        ui.app.doc.active = 0;
        assert_eq!(ui.app.settings.blocks.inspector.open, open);
        ui.open_mission();
        ui.choose("Checkout flow", &NAMES);
        ui.key(Key::O, CTRL);
        ui.settle();
        assert!(!ui.app.dialog_open() && ui.app.settings.blocks.inspector.open);
        assert_eq!((ui.app.doc.active, ui.app.selected()), (1, &ids[2..3]));
        let card = ui.app.doc.current().camera.rect_to_screen(ui.rect(&ids[2]));
        let panel = f64::from(ui.size.x) - 320.0;
        assert!(card.x >= 0.0 && card.right() < panel, "{card:?} beside the panel at {panel}");
    }
}

#[test]
fn the_inspector_shows_a_session_of_a_collapsed_group() {
    let mut ui = Ui::new();
    let ids = ["One", "Two"].map(|n| ui.scene(n, "editing", Status::Working));
    ui.app.select(ids.to_vec());
    ui.app.trigger(Action::Group);
    ui.frame(vec![]);
    ui.app.doc.current_mut().groups[0].collapsed = true;
    ui.settle();
    ui.open_mission();
    ui.choose("Two", &["One", "Two"]);
    ui.key(Key::O, CTRL);
    ui.settle();
    assert!(!ui.app.dialog_open() && !ui.app.doc.current().groups[0].collapsed);
    assert_eq!(ui.app.selected(), &ids[1..]);
}

#[test]
fn the_details_follow_what_moved_last() {
    let mut ui = Ui::new();
    five(&mut ui);
    ui.open_mission();
    let details = |ui: &Ui| {
        let top = ui.mission_panel().bottom() - 70.0;
        ui.listed().into_iter().find(|t| t.1.y > top && NAMES.contains(&t.0.as_str())).unwrap().0
    };
    let at = ui.row_at("Search index");
    ui.frame(vec![Event::PointerMoved(at)]);
    ui.settle();
    assert_eq!(details(&ui), "Search index");
    ui.key(Key::ArrowDown, Modifiers::NONE);
    ui.settle();
    assert_eq!(details(&ui), ui.chosen(&NAMES));
    ui.frame(vec![Event::PointerMoved(at + vec2(3.0, 0.0))]);
    ui.settle();
    assert_eq!(details(&ui), "Search index");
}

#[test]
fn a_state_that_orbit_concluded_is_marked_and_explained() {
    let mut ui = Ui::new();
    let id = ui.obedient("Guessed");
    ui.tell(&id, "p", Status::Permission);
    ui.open_mission();
    assert!(!ui.says("inferred") && ui.says("Reported by Claude Code"));
    // A key pressed right after the request does not count as an answer.
    std::thread::sleep(Duration::from_millis(400));
    ui.app.hub().unwrap().user_answered(&id);
    ui.reaches(&id, Status::Working);
    ui.settle();
    assert!(ui.listed().iter().any(|t| t.0 == "(inferred)"));
    assert!(ui.says("Orbit concluded it from other events"));
}

#[test]
fn the_shortcuts_of_the_queue_keep_working() {
    let mut ui = Ui::new();
    let id = ui.scene("Asks", "permission", Status::Permission);
    let on_card = ui.texts("Permission for Bash").len();
    ui.open_mission();
    ui.key(Key::U, CTRL_SHIFT);
    ui.settle();
    assert!(!ui.app.dialog_open());
    assert_eq!(ui.texts("Permission for Bash").len(), on_card + 1, "the queue is open");
    // It stays when it was already open behind the list.
    ui.open_mission();
    ui.key(Key::U, CTRL_SHIFT);
    ui.settle();
    assert!(!ui.app.dialog_open());
    assert_eq!(ui.texts("Permission for Bash").len(), on_card + 1);
    ui.key(Key::U, CTRL_SHIFT);
    ui.open_mission();
    ui.key(Key::J, CTRL_SHIFT);
    ui.settle();
    assert!(!ui.app.dialog_open());
    assert_eq!(ui.app.selected(), [id]);
}

#[test]
fn durations_ask_for_one_frame_per_second_and_only_while_open() {
    let mut ui = Ui::new();
    ui.app.settings.blocks.load.show_load = false;
    let id = ui.scene("Asks", "permission", Status::Permission);
    // On the canvas nothing shows its age.
    ui.app.doc.current_mut().camera = Camera { origin: point(90_000.0, 0.0), zoom: 1.0 };
    let rest = |ui: &mut Ui| {
        std::thread::sleep(Duration::from_millis(1400));
        ui.settle();
        (0..5)
            .map(|_| {
                std::thread::sleep(ui.next_frame.min(Duration::from_millis(1100)));
                ui.frame(vec![]);
                ui.next_frame
            })
            .collect::<Vec<_>>()
    };
    let closed = rest(&mut ui);
    assert!(closed.iter().all(|d| *d > Duration::from_secs(30)), "{closed:?}");
    ui.open_mission();
    let open = rest(&mut ui);
    let near = |d: &Duration| *d > Duration::from_millis(500) && *d <= Duration::from_millis(1001);
    assert!(open.iter().filter(|d| near(d)).count() >= 4, "{open:?}");
    ui.key(Key::Escape, Modifiers::NONE);
    let closed = rest(&mut ui);
    assert!(closed.iter().all(|d| *d > Duration::from_secs(30)), "{closed:?}");
    assert!(ui.state(&id).alerting());
}

#[test]
fn texts_are_readable_and_tab_reaches_every_control() {
    let mut ui = Ui::new();
    let ids = five(&mut ui);
    ui.app.hub().unwrap().acknowledge(&ids[2]);
    ui.open_mission();
    let row = ui.row_at("Checkout flow");
    ui.frame(vec![Event::PointerMoved(row)]);
    ui.settle();
    ui.check_texts("mission", "Mission Control");
    let panel = ui.mission_panel();
    let mut reached = 0;
    for _ in 0..40 {
        ui.key(Key::Tab, Modifiers::NONE);
        let (_, control, rings) = ui.focus().expect("a control");
        assert!(panel.contains_rect(control) && rings.iter().any(|r| control.expand(1.0).contains_rect(*r)));
        reached += 1;
    }
    assert_eq!(reached, 40);
    ui.tab_to("Release notes");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    assert_eq!(ui.app.selected(), &ids[..1], "Enter opens the row with the ring");
}

/// One intervention after another, started with Ctrl+Shift+I.
mod intervention {
    use super::*;

    const DONE: &str = r#"
{"hook": "SessionStart"}
{"hook": "UserPromptSubmit"}
{"hook": "Stop"}
{"print": "waits\r\n"}
{"key": {"\r": "go"}}
{"label": "go"}
{"hook": "UserPromptSubmit"}
{"print": "went\r\n"}
"#;

    const FAILED: &str = r#"
{"hook": "SessionStart"}
{"hook": "UserPromptSubmit"}
{"hook": "StopFailure", "error": "authentication_failed"}
{"print": "waits\r\n"}
{"key": {"\r": "go"}}
{"label": "go"}
{"hook": "UserPromptSubmit"}
{"print": "went\r\n"}
"#;

    impl Ui {
        fn waiting(&mut self, name: &str, script: &str, state: Status) -> String {
            let value = if script.starts_with('\n') {
                let file = self.dir.join(format!("{name}.jsonl"));
                std::fs::write(&file, script).unwrap();
                file.display().to_string()
            } else {
                script.to_owned()
            };
            self.agent(name, "ORBIT_FIXTURE_SCRIPT", &value, state)
        }

        fn intervene(&mut self) {
            self.key(Key::I, CTRL_SHIFT);
            self.settle();
        }

        fn on(&self, id: &str) -> bool {
            self.app.selected() == [id]
        }

        fn arrives(&mut self, id: &str) {
            let id = id.to_owned();
            self.until_drawn("the next session", |ui| ui.on(&id));
        }

        /// Frames for this long, at the pace of the clock.
        fn pass(&mut self, time: Duration) {
            let end = std::time::Instant::now() + time;
            while std::time::Instant::now() < end {
                self.frame(vec![]);
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        /// Text anywhere in the window.
        fn shows(&self, what: &str) -> bool {
            !self.texts(what).is_empty()
        }

        fn press_in_bar(&mut self, label: &str) {
            self.click_text(label);
        }
    }

    #[test]
    fn the_four_requests_are_handled_by_need_and_the_view_comes_back() {
        let mut ui = Ui::new();
        let done = ui.waiting("Release notes", DONE, Status::Finished);
        let question = ui.waiting("Search index", "question", Status::Question);
        ui.app.doc.workspaces.push(Workspace::new("Second"));
        ui.app.doc.active = 1;
        let permission = ui.waiting("Checkout flow", "permission", Status::Permission);
        let error = ui.waiting("Token refresh", FAILED, Status::Error);
        ui.app.doc.active = 0;
        let camera = Camera { origin: point(-37.5, 21.25), zoom: 0.93 };
        ui.app.doc.current_mut().camera = camera;
        ui.settle();
        let view = ui.app.view_token();

        ui.intervene();
        assert!(ui.on(&error) && ui.shows("1 of 4"));
        ui.key(Key::Enter, Modifiers::NONE);
        ui.until_drawn("resolved", |ui| ui.shows("Resolved"));
        ui.arrives(&permission);
        assert!(ui.shows("2 of 4"));
        // Going back to one that is resolved stays there.
        ui.press_in_bar("Previous");
        ui.pass(Duration::from_millis(2500));
        assert!(ui.on(&error));
        ui.press_in_bar("Next");
        assert!(ui.on(&permission));
        ui.pass(Duration::from_millis(350));
        ui.letter(Key::Num1, "1");
        ui.arrives(&question);
        ui.pass(Duration::from_millis(350));
        ui.letter(Key::Num1, "1");
        ui.arrives(&done);
        // A response that was only looked at is not resolved.
        ui.pass(Duration::from_millis(3000));
        assert!(ui.on(&done) && !ui.shows("Resolved"));
        ui.press_in_bar("Finish");
        assert_eq!(ui.app.view_token(), view);
        assert!(!ui.shows("Finish"));
    }

    #[test]
    fn it_waits_while_the_user_types_and_holds_keys_after_a_move() {
        let mut ui = Ui::new();
        let first = ui.waiting("First", "permission", Status::Permission);
        let second = ui.waiting("Second", "question", Status::Question);
        ui.intervene();
        assert!(ui.on(&first));
        ui.pass(Duration::from_millis(350));
        let typed = std::time::Instant::now();
        ui.letter(Key::Num1, "1");
        ui.arrives(&second);
        assert!(typed.elapsed() >= Duration::from_secs(2), "{:?}", typed.elapsed());
        // In the first 300 ms nothing reaches the new terminal: this would answer its question.
        ui.letter(Key::Num1, "1");
        ui.pass(Duration::from_millis(600));
        assert_eq!(ui.state(&second).kind, Status::Question);
        ui.letter(Key::Num1, "1");
        ui.reaches(&second, Status::Finished);
    }

    /// Two requests, the mode on the first one.
    fn two(ui: &mut Ui) -> String {
        let first = ui.waiting("First", "permission", Status::Permission);
        ui.waiting("Second", "question", Status::Question);
        ui.intervene();
        ui.pass(Duration::from_millis(350));
        first
    }

    #[test]
    fn it_stays_while_a_text_is_not_sent() {
        let mut ui = Ui::new();
        let first = two(&mut ui);
        ui.letter(Key::Num1, "1");
        ui.letter(Key::X, "x");
        ui.pass(Duration::from_millis(3500));
        assert!(ui.on(&first) && ui.shows("Resolved"));
    }

    #[test]
    fn it_stays_while_the_user_searches() {
        let mut ui = Ui::new();
        let first = two(&mut ui);
        ui.letter(Key::Num1, "1");
        ui.key(Key::H, CTRL_SHIFT);
        ui.pass(Duration::from_millis(3500));
        assert!(ui.on(&first) && ui.shows("Resolved"));
    }

    #[test]
    fn a_session_that_closes_does_not_take_a_user_who_is_elsewhere() {
        let mut ui = Ui::new();
        let other = ui.add("raw", &["raw"], 100.0);
        ui.wait(&other, "raw ready");
        let first = two(&mut ui);
        ui.app.activate(Some(&other));
        ui.app.discard(&first);
        ui.pass(Duration::from_millis(2500));
        assert!(ui.on(&other) && ui.shows("First was closed"));
    }

    #[test]
    fn next_skip_and_previous_move_by_hand_and_no_byte_is_sent() {
        let mut ui = Ui::new();
        let a = ui.add("raw", &["raw"], 100.0);
        ui.wait(&a, "raw ready");
        let first = ui.waiting("First", "permission", Status::Permission);
        let second = ui.waiting("Second", "permission", Status::Permission);
        let third = ui.waiting("Third", "permission", Status::Permission);
        ui.app.activate(Some(&a));
        ui.settle();
        ui.intervene();
        assert!(ui.on(&first) && ui.shows("1 of 3"));
        ui.press_in_bar("Skip");
        assert!(ui.on(&second) && ui.shows("1 of 3"), "the skipped one went to the end");
        ui.press_in_bar("Next");
        assert!(ui.on(&third) && ui.shows("2 of 3"));
        ui.press_in_bar("Previous");
        assert!(ui.on(&second) && ui.shows("1 of 3"));
        // Neither an acknowledgement nor silence moves on.
        ui.app.hub().unwrap().acknowledge(&second);
        ui.pass(Duration::from_millis(1500));
        assert!(ui.on(&second));
        ui.press_in_bar("Finish");
        assert!(ui.on(&a));
        assert!(!ui.screen(&a).contains('<'), "{}", ui.screen(&a));
        for id in [&first, &second, &third] {
            assert_eq!(ui.state(id).kind, Status::Permission);
        }
    }

    #[test]
    fn new_requests_are_added_at_the_end_and_closed_sessions_are_passed_over() {
        let mut ui = Ui::new();
        let first = ui.waiting("First", "permission", Status::Permission);
        let second = ui.waiting("Second", "question", Status::Question);
        ui.intervene();
        let late = ui.waiting("Late", "permission", Status::Permission);
        // Adding it did not take the user away from the request.
        ui.app.activate(Some(&first));
        ui.settle();
        assert!(ui.shows("1 of 3"));
        ui.app.discard(&second);
        ui.settle();
        assert!(ui.shows("1 of 2") && ui.shows("Second was closed"));
        ui.app.discard(&first);
        ui.arrives(&late);
        assert!(ui.shows("First was closed"));
    }

    #[test]
    fn escape_goes_to_the_terminal_and_finishes_only_outside_it() {
        let mut ui = Ui::new();
        let first = ui.waiting("First", "permission", Status::Permission);
        ui.app.activate(None);
        ui.settle();
        ui.intervene();
        ui.pass(Duration::from_millis(350));
        ui.key(Key::Escape, Modifiers::NONE);
        ui.reaches(&first, Status::Ready);
        assert!(ui.shows("Finish"), "Escape was for the program");
        // Tab is for the program too while its terminal has the keyboard.
        ui.app.activate(None);
        ui.settle();
        ui.tab_to("Finish");
        ui.key(Key::Escape, Modifiers::NONE);
        ui.settle();
        assert!(!ui.shows("Finish"));
    }

    #[test]
    fn it_starts_from_mission_control_and_says_when_nothing_waits() {
        let mut ui = Ui::new();
        ui.intervene();
        assert!(ui.shows("Nothing needs your attention") && !ui.shows("Finish"));
        let first = ui.waiting("First", "permission", Status::Permission);
        ui.open_mission();
        ui.click_text("Intervene");
        assert!(!ui.app.dialog_open() && ui.on(&first) && ui.shows("1 of 1"));
        ui.intervene();
        assert!(!ui.shows("1 of 1"), "the shortcut ends the mode too");
    }
}
