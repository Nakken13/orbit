//! Creating, closing and restoring terminals.

use std::path::PathBuf;

use eframe::App as _;
use eframe::egui::{Key, Modifiers, ViewportCommand, ViewportEvent};
use orbit::app::status::Kind as Status;

use super::{CTRL, CTRL_SHIFT, Ui, fixture_runs};

#[test]
fn closing_asks_and_layout_survives_a_restart() {
    let mut ui = Ui::new();
    let id = ui.add("keep", &["echo", "K"], 100.0);
    let gone = ui.add("gone", &["echo", "G"], 600.0);
    ui.wait(&id, "echo K ready");
    ui.wait(&gone, "echo G ready");
    let pid = ui.app.terminal(&gone).unwrap().pty().pid();
    assert!(fixture_runs(pid));
    ui.click(ui.header(&gone));
    ui.key(Key::W, CTRL_SHIFT);
    assert!(ui.app.dialog_open() && ui.app.terminal(&gone).is_some());
    ui.key(Key::Escape, Modifiers::NONE);
    assert!(!ui.app.dialog_open() && ui.app.terminal(&gone).is_some());
    ui.key(Key::W, CTRL_SHIFT);
    ui.key(Key::Tab, Modifiers::NONE);
    ui.key(Key::Enter, Modifiers::NONE);
    if ui.app.dialog_open() {
        ui.key(Key::Tab, Modifiers::NONE);
        ui.key(Key::Enter, Modifiers::NONE);
    }
    assert!(ui.app.terminal(&gone).is_none(), "confirmed close removes the terminal");
    let rect = ui.rect(&id);
    let dir = ui.dir.clone();
    ui.app.on_exit(None);
    assert!(!fixture_runs(pid), "its process ended");
    let again = Ui::open(dir);
    let s = again.app.doc.current().session(&id).expect("restored");
    assert_eq!((s.rect, s.name.as_str()), (rect, "keep"));
    assert_eq!(again.app.status(s).kind, Status::Stopped, "nothing starts by itself");
    assert_eq!(again.app.doc.current().sessions.len(), 1);
}

#[test]
fn closing_a_minimized_window_brings_it_back_to_ask() {
    use ViewportCommand::{CancelClose, Focus, Minimized};
    let mut ui = Ui::new();
    let close = |ui: &mut Ui| ui.no_frame(true, vec![ViewportEvent::Close]);
    assert_eq!(close(&mut ui), [], "nothing runs, so nothing is lost");
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    // Canceled the first time.
    for answer in [&[Key::Enter][..], &[Key::Tab, Key::Enter]] {
        assert_eq!(close(&mut ui), [CancelClose, Minimized(false), Focus]);
        ui.settle();
        assert_eq!(ui.texts("Quit Orbit?").len(), 1);
        assert!(ui.rings()[0].contains(ui.texts("Cancel")[0]), "Enter would end the terminal");
        answer.iter().for_each(|k| ui.key(*k, Modifiers::NONE));
        assert!(!ui.app.dialog_open() && ui.app.terminal(&id).unwrap().pty().is_running());
    }
    assert_eq!(close(&mut ui), [], "the answer was to quit");
}

#[test]
fn closing_while_a_frame_is_late_asks_too() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    let asked = ui.no_frame(false, vec![ViewportEvent::Close]);
    assert_eq!(asked, [ViewportCommand::CancelClose], "the window is in view already");
    ui.settle();
    assert_eq!(ui.texts("Quit Orbit?").len(), 1);
}

#[test]
fn favorite_folders_survive_a_restart_and_fill_the_dialog() {
    let mut ui = Ui::new();
    let home = PathBuf::from(std::env::var_os("USERPROFILE").unwrap());
    // Name, folder, star: the dialog starts in the user folder.
    ui.key(Key::N, CTRL_SHIFT);
    ui.key(Key::Tab, Modifiers::NONE);
    ui.key(Key::Tab, Modifiers::NONE);
    ui.key(Key::Space, Modifiers::NONE);
    assert_eq!(ui.app.settings.favorites, std::slice::from_ref(&home));
    ui.key(Key::Escape, Modifiers::NONE);
    let dir = ui.dir.clone();
    ui.app.on_exit(None);

    let mut ui = Ui::open(dir);
    assert_eq!(ui.app.settings.favorites, std::slice::from_ref(&home));
    ui.key(Key::N, CTRL_SHIFT);
    ui.key(Key::Tab, Modifiers::NONE);
    ui.key(Key::A, CTRL);
    ui.text("nowhere");
    // The star is disabled for this text, and there are no recent folders: browse, then favorite.
    ui.key(Key::Tab, Modifiers::NONE);
    ui.key(Key::Tab, Modifiers::NONE);
    ui.key(Key::Space, Modifiers::NONE);
    // The favorite still has the keyboard, so Enter would press it again.
    ui.click_text("Open");
    assert!(!ui.app.dialog_open());
    let session = ui.app.doc.current().sessions.last().unwrap();
    assert_eq!(session.cwd, Some(home));
    // A program that is still starting when the test ends would stay behind.
    let id = session.id.clone();
    ui.until("the terminal to start", |a| a.terminal(&id).is_some());
}

mod inspector {
    use std::time::Duration;

    use eframe::egui::epaint::Shape;
    use eframe::egui::{self, Id, Key, LayerId, Modifiers, Order, Pos2, pos2, vec2};
    use orbit::app::Start;
    use orbit::app::status::Kind as Status;
    use orbit::geometry::{Camera, Rect, point};
    use orbit::model::{Kind, Session};
    use orbit::settings::Action;

    use super::super::{CTRL_SHIFT, Ui};

    const UNKNOWN: &str = "Not available";

    /// Where every session of these tests is.
    const PLACE: Rect = Rect { x: 100.0, y: 100.0, w: 816.0, h: 558.0 };

    fn area(ui: &Ui, order: Order, name: &str) -> Option<egui::Rect> {
        let id = Id::unique(name);
        ui.ctx.memory(|m| m.areas().is_visible(&LayerId::new(order, id)).then(|| m.area_rect(id)).flatten())
    }

    fn panel(ui: &Ui) -> Option<egui::Rect> {
        area(ui, Order::Middle, "inspector")
    }

    fn open(ui: &mut Ui) -> egui::Rect {
        ui.app.trigger(Action::Inspector);
        ui.settle();
        panel(ui).expect("the inspector is open")
    }

    /// Opens the inspector on a session that was never started.
    fn open_on(ui: &mut Ui, s: Session) {
        ui.app.select(vec![s.id.clone()]);
        ui.app.doc.current_mut().sessions.push(s);
        open(ui);
    }

    /// Texts of the panel with their places, from top to bottom and left to right.
    fn lines(ui: &Ui) -> Vec<(Pos2, String)> {
        let Some(panel) = panel(ui) else { return vec![] };
        let text = |(clip, s): (egui::Rect, &Shape)| match s {
            Shape::Text(t) => {
                let at = s.visual_bounding_rect().center();
                (clip.contains(at) && panel.contains(at)).then(|| (at, t.galley.text().to_owned()))
            }
            _ => None,
        };
        let mut all: Vec<_> = ui.flat().into_iter().filter_map(text).collect();
        all.sort_by(|(a, _), (b, _)| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        all
    }

    fn place(ui: &Ui, text: &str) -> Pos2 {
        let all = lines(ui);
        all.iter().find(|(_, t)| t == text).unwrap_or_else(|| panic!("no {text} in {all:?}")).0
    }

    /// What stands beside this label.
    fn value(ui: &Ui, label: &str) -> String {
        let at = place(ui, label);
        let all = lines(ui);
        let right = all.iter().filter(|(p, _)| (p.y - at.y).abs() < 4.0 && p.x > at.x);
        let nearest = right.min_by(|(a, _), (b, _)| a.x.total_cmp(&b.x));
        nearest.unwrap_or_else(|| panic!("nothing beside {label} in {all:?}")).1.clone()
    }

    fn shows(ui: &Ui, text: &str) -> bool {
        lines(ui).iter().any(|(_, t)| t.contains(text))
    }

    /// A session of the fixture that acts as Claude Code.
    fn claude(ui: &mut Ui, var: &str, what: &str) -> String {
        let mut s = Session::new(what, Kind::Claude, None, PLACE);
        s.env.insert(var.into(), what.into());
        ui.app.add_session(s, Start::Fresh)
    }

    fn becomes(ui: &mut Ui, id: &str, kind: Status) {
        ui.until("the state", |a| a.status(a.doc.current().session(id).unwrap()).kind == kind);
        ui.settle();
    }

    /// Waits for the camera, which moves in real time, and for the move that may follow.
    fn land(ui: &mut Ui) {
        for _ in 0..2 {
            ui.settle();
            ui.until("the camera", |a| !a.camera_flying());
        }
        ui.settle();
    }

    #[test]
    fn a_state_is_shown_with_its_reason_source_and_last_events() {
        let mut ui = Ui::new();
        let id = claude(&mut ui, "ORBIT_FIXTURE_SCENE", "permission");
        becomes(&mut ui, &id, Status::Permission);
        open(&mut ui);
        assert_eq!(value(&ui, "State"), "Permission");
        assert_eq!(value(&ui, "Reason"), "Permission for Bash");
        assert_eq!(value(&ui, "Source"), "Reported by Claude Code");
        assert_eq!(value(&ui, "Hooks"), "Events arrive");
        let (asked, sent) = (place(&ui, "Permission requested: Bash"), place(&ui, "Prompt submitted"));
        assert!(asked.y < sent.y, "the newest event is first");
        // Nobody tells Orbit what the answer was. A key sent before the request could be read is no answer.
        std::thread::sleep(Duration::from_millis(300));
        ui.key(Key::Enter, Modifiers::NONE);
        ui.settle();
        assert_eq!(value(&ui, "State"), "Working");
        assert_eq!(value(&ui, "Source"), "Inferred by Orbit");
        assert!(shows(&ui, "Permission answered: Bash (inferred)"), "{:?}", lines(&ui));
    }

    #[test]
    fn a_response_that_was_seen_is_a_conclusion_of_orbit() {
        let mut ui = Ui::new();
        let id = claude(&mut ui, "ORBIT_FIXTURE_SCENE", "done");
        becomes(&mut ui, &id, Status::Idle);
        open(&mut ui);
        assert_eq!(value(&ui, "State"), "Idle");
        assert_eq!(value(&ui, "Reason"), "Response seen");
        assert_eq!(value(&ui, "Source"), "Inferred by Orbit");
    }

    #[test]
    fn model_effort_and_conversation_are_those_that_claude_reported() {
        let mut ui = Ui::new();
        let id = claude(&mut ui, "ORBIT_FIXTURE_SCRIPT", "activity");
        becomes(&mut ui, &id, Status::Finished);
        open(&mut ui);
        assert_eq!(value(&ui, "Model"), "claude-opus-5-6");
        assert_eq!(value(&ui, "Effort"), "high");
        let conversation = ui.app.hub().unwrap().view(&id).unwrap().snapshot.session.unwrap();
        ui.click(place(&ui, "Conversation"));
        assert_eq!(ui.app.test_clipboard.as_ref(), Some(&conversation));
    }

    #[test]
    fn what_was_only_asked_for_at_launch_is_marked() {
        let mut ui = Ui::new();
        let mut s = Session::new("asked", Kind::Claude, None, PLACE);
        s.model = Some("opus".into());
        open_on(&mut ui, s);
        assert_eq!(value(&ui, "Model"), "opus (asked at launch)");
        assert_eq!(value(&ui, "Effort"), UNKNOWN);
        ui.click(place(&ui, "Model"));
        assert_eq!(ui.app.test_clipboard.as_deref(), Some("opus"), "without the note");
    }

    #[test]
    fn unknown_values_are_not_available_and_never_zero() {
        let mut ui = Ui::new();
        let s = Session::new("stopped", Kind::Claude, None, PLACE);
        open_on(&mut ui, s);
        assert_eq!(value(&ui, "State"), "Not running");
        for label in [
            "Started in",
            "Worktree",
            "Branch",
            "Conversation",
            "Model",
            "Effort",
            "Hooks",
            "Process ID",
            "Processes",
            "Memory",
            "Processor",
        ] {
            assert_eq!(value(&ui, label), UNKNOWN, "{label}");
        }
        assert!(lines(&ui).iter().all(|(_, t)| !t.contains('0')), "{:?}", lines(&ui));
        // Nothing to copy, open or start either.
        ui.app.test_clipboard = Some("before".into());
        ui.click(place(&ui, "Branch"));
        ui.click(place(&ui, "Open folder"));
        assert_eq!(ui.app.test_clipboard.as_deref(), Some("before"));
        assert!(ui.app.notices().is_empty(), "{:?}", ui.app.notices());
    }

    #[test]
    fn process_figures_are_measured_and_go_away_with_the_process() {
        let mut ui = Ui::new();
        let id = ui.add("tool", &["echo", "T"], 100.0);
        ui.wait(&id, "echo T ready");
        open(&mut ui);
        let pid = ui.app.terminal(&id).unwrap().pty().pid().to_string();
        assert_eq!(value(&ui, "Process ID"), pid);
        // One reading gives no processor load: that takes two.
        ui.until_drawn("the memory", |ui| value(ui, "Memory").ends_with("MB"));
        assert_eq!((value(&ui, "Processes").as_str(), value(&ui, "Processor").as_str()), ("1", UNKNOWN));
        ui.until_drawn("the processor load", |ui| value(ui, "Processor").ends_with('%'));
        // A program that is not Claude reports nothing, so nothing is said to be missing.
        assert!(!shows(&ui, "Hooks") && !shows(&ui, "Last events"));
        assert_eq!(value(&ui, "Source"), "Reported by Windows");

        ui.app.terminal(&id).unwrap().pty().kill_tree();
        ui.until("the end", |a| a.status(a.doc.current().session(&id).unwrap()).kind == Status::Exited);
        ui.settle();
        assert_eq!((value(&ui, "Process ID"), value(&ui, "Memory")), (UNKNOWN.into(), UNKNOWN.into()));
    }

    #[test]
    fn a_folder_shows_its_worktree_and_branch_and_every_value_can_be_copied() {
        let mut ui = Ui::new();
        let dir = ui.dir.join("storefront");
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/feat/checkout\n").unwrap();
        let kind = Kind::Custom { program: "none".into(), args: vec![] };
        let s = Session::new("shop", kind, Some(dir.clone()), PLACE);
        open_on(&mut ui, s);
        ui.until_drawn("the branch", |ui| value(ui, "Branch") == "feat/checkout");
        assert_eq!(value(&ui, "Worktree"), "Main working tree");
        assert!(value(&ui, "Started in").ends_with("storefront"), "the end of a path tells folders apart");
        for (label, copied) in [
            ("Branch", "feat/checkout".to_owned()),
            ("Worktree", dir.display().to_string()),
            ("Started in", dir.display().to_string()),
            ("State", "Not running".to_owned()),
        ] {
            ui.click(place(&ui, label));
            assert_eq!(ui.app.test_clipboard.as_ref(), Some(&copied), "{label}");
        }
        // The folder is gone: said, and nothing opens.
        std::fs::remove_dir_all(&dir).unwrap();
        ui.click(place(&ui, "Open folder"));
        ui.settle();
        assert_eq!(ui.app.notices().last().unwrap(), "This terminal has no folder to open");
        ui.click(place(&ui, "Open in VS Code"));
        ui.settle();
        assert!(!ui.app.notices().iter().any(|n| n.contains("VS Code")), "{:?}", ui.app.notices());
    }

    #[test]
    fn opening_leaves_the_keyboard_to_the_terminal_and_a_click_takes_it() {
        let mut ui = Ui::new();
        let id = ui.add("raw", &["raw"], 100.0);
        ui.wait(&id, "raw ready");
        open(&mut ui);
        ui.letter(Key::A, "a");
        ui.wait(&id, "61");
        // Escape belongs to the program while it has the keyboard.
        ui.key(Key::Escape, Modifiers::NONE);
        ui.wait(&id, "1b");
        assert!(panel(&ui).is_some());

        ui.click(place(&ui, "Process ID"));
        let before = ui.screen(&id);
        ui.letter(Key::B, "b");
        ui.key(Key::F2, Modifiers::NONE);
        assert!(!ui.app.dialog_open(), "nor do the keys of the canvas act");
        ui.key(Key::Escape, Modifiers::NONE);
        ui.settle();
        assert_eq!(panel(&ui), None);
        std::thread::sleep(Duration::from_millis(200));
        ui.frame(vec![]);
        assert_eq!(ui.screen(&id), before, "neither key reached the program");
        // The terminal that the click took the keyboard from has it again.
        ui.letter(Key::C, "c");
        ui.wait(&id, "63");
    }

    /// Windows with a terminal that fills them, so that it gets small beside the panel.
    const WIDE: [(egui::Vec2, (f64, f64)); 3] = [
        (vec2(1280.0, 720.0), (1300.0, 558.0)),
        (vec2(1366.0, 768.0), (1450.0, 558.0)),
        (vec2(1920.0, 1080.0), (2300.0, 900.0)),
    ];

    /// A program that prints its keys, in a terminal of this size that has the keyboard.
    fn typing(window: egui::Vec2, size: (f64, f64)) -> (Ui, String) {
        let mut ui = Ui::new();
        ui.size = window;
        let id = ui.add("raw", &["raw"], 100.0);
        ui.wait(&id, "raw ready");
        let rect = &mut ui.app.doc.current_mut().session_mut(&id).unwrap().rect;
        (rect.w, rect.h) = size;
        ui.app.focus_session(&id);
        land(&mut ui);
        (ui, id)
    }

    #[test]
    fn opening_leaves_the_keyboard_to_a_terminal_that_gets_small_beside_it() {
        for (window, size) in WIDE {
            let (mut ui, id) = typing(window, size);
            open(&mut ui);
            land(&mut ui);
            ui.letter(Key::A, "a");
            ui.wait(&id, "61");
            let (left, right) = (ui.at(&id, 0.0, 0.5), ui.at(&id, 1.0, 0.5));
            let panel = panel(&ui).unwrap();
            assert!(left.x >= 0.0 && right.x < panel.left(), "{left:?} {right:?} {panel:?}");
            // It can still be typed in after a look at something else.
            let camera = ui.app.doc.current().camera;
            ui.app.doc.current_mut().camera.origin.y += 5000.0;
            ui.settle();
            ui.app.doc.current_mut().camera = camera;
            ui.settle();
            ui.letter(Key::B, "b");
            ui.wait(&id, "62");
        }
    }

    #[test]
    fn a_wide_terminal_can_be_typed_in_when_it_is_focused_beside_the_panel() {
        for (window, size) in WIDE {
            let (mut ui, id) = typing(window, size);
            open(&mut ui);
            land(&mut ui);
            ui.app.focus_session(&id);
            land(&mut ui);
            ui.letter(Key::A, "a");
            ui.wait(&id, "61");
            // Also from far away, as from the list of what waits for an answer.
            ui.app.doc.current_mut().camera.zoom = 0.2;
            ui.settle();
            ui.app.focus_session(&id);
            land(&mut ui);
            ui.letter(Key::B, "b");
            ui.wait(&id, "62");
        }
    }

    #[test]
    fn opening_leaves_a_terminal_too_large_to_be_typed_in_whole_where_it_is() {
        let (mut ui, id) = typing(vec2(1280.0, 720.0), (1300.0, 6000.0));
        let rect = ui.rect(&id);
        let end = Camera { origin: point(rect.x, rect.bottom() - 700.0), zoom: 1.0 };
        ui.app.doc.current_mut().camera = end;
        ui.app.activate(Some(&id));
        ui.settle();
        open(&mut ui);
        land(&mut ui);
        assert_eq!(ui.app.doc.current().camera, end);
        ui.letter(Key::A, "a");
        ui.wait(&id, "61");
        // One that is out of sight is not covered either.
        ui.app.trigger(Action::Inspector);
        let away = Camera { origin: point(rect.x, rect.bottom() + 100.0), zoom: 1.0 };
        ui.app.doc.current_mut().camera = away;
        ui.settle();
        open(&mut ui);
        land(&mut ui);
        assert_eq!(ui.app.doc.current().camera, away);
    }

    #[test]
    fn a_click_in_the_panel_or_beside_it_takes_the_ring_from_the_other() {
        let mut ui = Ui::new();
        let id = ui.add("raw", &["raw"], 100.0);
        ui.wait(&id, "raw ready");
        open(&mut ui);
        ui.app.trigger(Action::FindInTerminal);
        ui.settle();
        assert!(ui.focus().is_some(), "the find bar has the keyboard");
        ui.click(place(&ui, "Process ID"));
        ui.key(Key::F2, Modifiers::NONE);
        assert!(!ui.app.dialog_open(), "the keyboard is in the panel");
        ui.key(Key::Escape, Modifiers::NONE);
        ui.settle();
        assert_eq!(panel(&ui), None);
        assert!(area(&ui, Order::Foreground, "find").is_some(), "one key closes one thing");
        ui.key(Key::Escape, Modifiers::NONE);

        // A bar takes it from the panel, without giving it to a terminal.
        ui.app.activate(None);
        ui.app.select(vec![id]);
        open(&mut ui);
        ui.tab_to("State");
        ui.click_text("CPU");
        ui.key(Key::Escape, Modifiers::NONE);
        ui.settle();
        assert!(panel(&ui).is_some(), "it has the keyboard no more");
    }

    #[test]
    fn escape_closes_it_when_tab_reached_it_and_a_dialog_closes_first() {
        let mut ui = Ui::new();
        let id = ui.add("tool", &["echo", "T"], 100.0);
        ui.wait(&id, "echo T ready");
        ui.app.select(vec![id]);
        open(&mut ui);
        ui.key(Key::Escape, Modifiers::NONE);
        ui.settle();
        assert!(panel(&ui).is_some(), "it has not the focus");
        ui.tab_to("State");
        ui.key(Key::Enter, Modifiers::NONE);
        assert_eq!(ui.app.test_clipboard.as_deref(), Some("Running"));
        ui.show(Action::Palette);
        ui.key(Key::Escape, Modifiers::NONE);
        ui.settle();
        assert!(!ui.app.dialog_open() && panel(&ui).is_some());
        ui.tab_to("State");
        ui.key(Key::Escape, Modifiers::NONE);
        ui.settle();
        assert_eq!(panel(&ui), None);
    }

    #[test]
    fn it_never_covers_the_active_terminal() {
        let mut ui = Ui::new();
        ui.size = vec2(1920.0, 1080.0);
        let left = ui.add("left", &["echo", "L"], 100.0);
        let right = ui.add("right", &["echo", "R"], 1500.0);
        ui.wait(&right, "echo R ready");
        ui.app.doc.current_mut().camera = Camera::default();
        ui.app.activate(Some(&right));
        land(&mut ui);
        let beside = |ui: &Ui, id: &str, panel: egui::Rect| {
            let (a, b) = (ui.at(id, 0.0, 0.0), ui.at(id, 1.0, 1.0));
            assert!(a.x >= 0.0 && b.x <= panel.left(), "{a:?} {b:?} {panel:?}");
        };
        let rect = open(&mut ui);
        land(&mut ui);
        beside(&ui, &right, rect);
        // Every other way to a terminal keeps clear of the panel too.
        ui.app.focus_session(&left);
        land(&mut ui);
        beside(&ui, &left, rect);
        ui.app.fit_all();
        land(&mut ui);
        beside(&ui, &right, rect);
        ui.app.doc.current_mut().camera = Camera::default();
        land(&mut ui);
        ui.click(pos2(1540.0, 120.0));
        land(&mut ui);
        beside(&ui, &right, rect);
        // A terminal that is in nobody's way stays where it is.
        ui.app.trigger(Action::Inspector);
        ui.app.doc.current_mut().camera = Camera::default();
        ui.app.activate(Some(&left));
        land(&mut ui);
        open(&mut ui);
        assert_eq!(ui.app.doc.current().camera, Camera::default());
    }

    #[test]
    fn it_keeps_clear_of_the_bars_at_every_size() {
        let mut ui = Ui::new();
        let id = ui.add("tool", &["echo", "T"], 100.0);
        ui.wait(&id, "echo T ready");
        open(&mut ui);
        for size in [vec2(1920.0, 1080.0), vec2(1366.0, 768.0), vec2(853.0, 480.0), vec2(640.0, 420.0)] {
            ui.size = size;
            ui.settle();
            let panel = panel(&ui).unwrap();
            assert!(egui::Rect::from_min_size(Pos2::ZERO, size).contains_rect(panel), "{size:?} {panel:?}");
            for bar in ["tools", "toolbar", "minimap", "load"] {
                if let Some(bar_rect) = area(&ui, Order::Middle, bar) {
                    assert!(!bar_rect.intersects(panel), "{bar} at {size:?}: {bar_rect:?} {panel:?}");
                }
            }
            assert!(shows(&ui, "State"), "{size:?}");
        }
    }

    #[test]
    fn the_bars_keep_the_room_of_the_whole_window() {
        let mut ui = Ui::new();
        let id = ui.add("tool", &["echo", "T"], 100.0);
        ui.wait(&id, "echo T ready");
        for width in [1366.0, 1100.0] {
            ui.size = vec2(width, 768.0);
            for _ in 0..2 {
                ui.app.trigger(Action::Inspector);
                ui.settle();
                let open = panel(&ui).is_some();
                assert_eq!(ui.texts("1 terminal").len(), 1, "words at {width}, inspector open: {open}");
                assert_eq!(ui.texts("CPU").len(), 1, "load at {width}, inspector open: {open}");
            }
        }
    }

    #[test]
    fn it_follows_the_selection() {
        let mut ui = Ui::new();
        let a = ui.add("first", &["echo", "A"], 100.0);
        let b = ui.add("second", &["echo", "B"], 600.0);
        ui.wait(&b, "echo B ready");
        open(&mut ui);
        assert!(shows(&ui, "second"));
        ui.app.select(vec![a.clone()]);
        ui.settle();
        assert!(shows(&ui, "first") && !shows(&ui, "second"));
        for none in [vec![a, b], vec![]] {
            ui.app.select(none);
            ui.settle();
            assert!(shows(&ui, "Select one terminal to see its details"));
            assert!(!shows(&ui, "State"));
        }
    }

    #[test]
    fn it_opens_from_the_keyboard_the_palette_and_the_menu_of_a_session() {
        let mut ui = Ui::new();
        let id = ui.add("tool", &["echo", "T"], 100.0);
        ui.wait(&id, "echo T ready");
        ui.key(Key::O, CTRL_SHIFT);
        ui.settle();
        assert!(panel(&ui).is_some());
        ui.key(Key::O, CTRL_SHIFT);
        ui.settle();
        assert_eq!(panel(&ui), None);

        ui.show(Action::Palette);
        ui.text("inspector");
        ui.key(Key::Enter, Modifiers::NONE);
        ui.settle();
        assert!(panel(&ui).is_some());
        ui.click(place(&ui, "tool"));
        ui.key(Key::Escape, Modifiers::NONE);
        ui.settle();
        assert_eq!(panel(&ui), None);

        ui.menu_at(ui.header(&id));
        ui.click_text("Inspector");
        assert!(panel(&ui).is_some());
    }

    #[test]
    fn only_whether_it_is_open_is_remembered() {
        // The settings of `Ui::new` are those of a version without the inspector.
        let mut ui = Ui::new();
        assert_eq!(panel(&ui), None);
        let id = ui.add("tool", &["echo", "T"], 100.0);
        ui.wait(&id, "echo T ready");
        open(&mut ui);
        let dir = ui.dir.clone();
        eframe::App::on_exit(&mut ui.app, None);
        let saved = std::fs::read_to_string(dir.join("settings.json")).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(saved["data"]["inspector"], serde_json::json!({ "open": true }));

        let mut again = Ui::open(dir);
        again.settle();
        assert!(panel(&again).is_some());
        assert!(shows(&again, "Select one terminal to see its details"));
    }

    #[test]
    fn it_costs_nothing_while_it_is_closed() {
        let mut ui = Ui::new();
        ui.app.settings.blocks.load.show_load = false;
        let id = ui.add("tool", &["echo", "T"], 100.0);
        ui.wait(&id, "echo T ready");
        ui.app.select(vec![id]);
        let rest = |ui: &mut Ui| {
            // Longer than any delay left by the terminal, the camera or saving.
            std::thread::sleep(Duration::from_millis(1500));
            ui.settle();
            ui.next_frame
        };
        assert!(rest(&mut ui) > Duration::from_secs(3600));
        open(&mut ui);
        let next = rest(&mut ui);
        assert!(next <= Duration::from_secs(2), "{next:?}");
        ui.app.trigger(Action::Inspector);
        assert!(rest(&mut ui) > Duration::from_secs(3600));
    }

    #[test]
    fn sections_that_do_not_exist_yet_leave_no_trace() {
        let mut ui = Ui::new();
        let id = claude(&mut ui, "ORBIT_FIXTURE_SCENE", "done");
        becomes(&mut ui, &id, Status::Finished);
        open(&mut ui);
        assert!(!shows(&ui, "Usage") && !shows(&ui, "Changes"), "{:?}", lines(&ui));
    }
}
