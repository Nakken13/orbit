//! Choosing which terminals to reopen.

use std::path::{Path, PathBuf};
use std::time::Duration;

use eframe::App as _;
use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2};
use orbit::app::App;
use orbit::app::status::Kind as Status;
use orbit::geometry::{Rect, point};
use orbit::launch::State;
use orbit::model::{Document, Kind, Session, Workspace};
use orbit::persist;
use orbit::settings::Action;

use super::{Ui, fixture_runs, tool};

const NAMES: [&str; 12] = [
    "alfa", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india", "juliett", "kilo",
    "lima",
];
const PROJECTS: [&str; 3] = ["auth", "billing", "storefront"];

/// Under the bar; the cards are at the right of it.
fn in_list(ui: &Ui, what: &str) -> Vec<Pos2> {
    ui.texts(what).into_iter().filter(|p| p.x < 440.0 && p.y > 96.0).collect()
}

fn pick(ui: &mut Ui, what: &str) {
    ui.settle();
    let at = in_list(ui, what);
    assert_eq!(at.len(), 1, "{what}");
    ui.click(at[0]);
    ui.settle();
}

/// The button of the open list, not a name in it.
fn press_reopen(ui: &mut Ui, n: usize) {
    pick(ui, &format!("Reopen {n}"));
}

fn session(i: usize, kind: Kind, cwd: Option<PathBuf>) -> Session {
    let (col, row) = ((i % 4) as f64, (i / 4) as f64);
    Session::new(NAMES[i], kind, cwd, Rect::new(col * 360.0, row * 280.0, 336.0, 252.0))
}

fn save(dir: &Path, workspaces: Vec<Vec<Session>>) {
    let workspaces = workspaces
        .into_iter()
        .map(|sessions| {
            let mut w = Workspace::new("Client");
            w.camera.origin = point(-450.0, -100.0);
            w.sessions = sessions;
            w
        })
        .collect();
    let doc = Document { workspaces, ..Document::default() };
    std::fs::write(dir.join("workspaces.json"), persist::encode(&doc).unwrap()).unwrap();
}

fn open(dir: PathBuf) -> Ui {
    let mut ui = Ui::open(dir);
    ui.settle();
    ui
}

/// Closes Orbit and keeps its folder.
fn closed(mut ui: Ui) -> PathBuf {
    let dir = ui.dir.clone();
    ui.app.on_exit(None);
    ui.dir = dir.join("nothing");
    dir
}

/// Orbit as it opens in the morning.
fn opened(sessions: Vec<Session>) -> Ui {
    let dir = Ui::folder();
    save(&dir, vec![sessions]);
    open(dir)
}

/// Twelve sessions, four in each project.
fn morning() -> Ui {
    let dir = Ui::folder();
    let folder = |i: usize| {
        let d = dir.join(PROJECTS[i / 4]);
        std::fs::create_dir_all(&d).unwrap();
        d
    };
    save(&dir, vec![(0..12).map(|i| session(i, tool(&["echo", "E"]), Some(folder(i)))).collect()]);
    open(dir)
}

fn id(a: &App, name: &str) -> String {
    a.doc.current().sessions.iter().find(|s| s.name == name).unwrap().id.clone()
}

/// Names of the sessions that are not stopped.
fn started(a: &App) -> Vec<&str> {
    let all = a.doc.current().sessions.iter();
    let mut names: Vec<_> =
        all.filter(|s| a.status(s).kind != Status::Stopped).map(|s| s.name.as_str()).collect();
    names.sort_unstable();
    names
}

fn launched(ui: &mut Ui, n: usize) {
    ui.until("the end of the launch", |a| {
        started(a).len() == n && a.launches().iter().all(|l| l.1 == State::Started)
    });
}

/// Closes Orbit and opens it again on the same files.
fn again(ui: Ui) -> Ui {
    open(closed(ui))
}

#[test]
fn five_of_twelve_sessions_start_after_four_clicks() {
    let mut ui = morning();
    assert_eq!(ui.texts("12 not running").len(), 1);
    assert!(ui.focus().is_none(), "the user may be typing");
    assert!(started(&ui.app).is_empty() && ui.app.launches().is_empty(), "nothing starts by itself");
    ui.click_text("Choose");
    pick(&mut ui, "auth");
    pick(&mut ui, "golf");
    press_reopen(&mut ui, 5);
    launched(&mut ui, 5);
    assert_eq!(started(&ui.app), ["alfa", "bravo", "charlie", "delta", "golf"]);
    ui.app.discard(&id(&ui.app, "alfa"));
    ui.until("the end of the line", |a| a.launches().is_empty());
    ui.settle();
    assert!(ui.texts("not running").is_empty(), "the user has chosen, so the rest is not offered again");
    assert_eq!(started(&ui.app).len(), 4, "and it stays as it is");
}

#[test]
fn the_choice_is_offered_the_next_time_in_one_click() {
    let mut ui = morning();
    ui.click_text("Choose");
    pick(&mut ui, "billing");
    pick(&mut ui, "alfa");
    pick(&mut ui, "hotel");
    press_reopen(&mut ui, 4);
    launched(&mut ui, 4);
    let pid = ui.app.terminal(&id(&ui.app, "alfa")).unwrap().pty().pid();
    let mut ui = again(ui);
    assert!(!fixture_runs(pid) && started(&ui.app).is_empty());
    assert_eq!(ui.texts("12 not running").len(), 1);
    ui.click_text("Reopen 4");
    launched(&mut ui, 4);
    assert_eq!(started(&ui.app), ["alfa", "echo", "foxtrot", "golf"]);
}

#[test]
fn all_can_be_selected_and_a_project_that_is_half_selected_becomes_whole() {
    let mut ui = morning();
    ui.click_text("Choose");
    pick(&mut ui, "All terminals");
    assert_eq!(in_list(&ui, "Reopen 12").len(), 1);
    pick(&mut ui, "alfa");
    assert_eq!(in_list(&ui, "3 of 4").len(), 1);
    pick(&mut ui, "auth");
    assert_eq!(in_list(&ui, "Reopen 12").len(), 1);
    pick(&mut ui, "auth");
    assert_eq!(in_list(&ui, "Reopen 8").len(), 1);
    pick(&mut ui, "All terminals");
    pick(&mut ui, "All terminals");
    // Nothing is selected, and the button does nothing.
    pick(&mut ui, "Reopen");
    assert!(started(&ui.app).is_empty() && ui.app.launches().is_empty());
    assert_eq!(in_list(&ui, "All terminals").len(), 1, "the list is still open");
}

#[test]
fn each_session_says_what_reopening_gives() {
    let resumed =
        Session { conversation: Some(orbit::platform::uuid_v4()), ..session(0, Kind::Claude, None) };
    let mut ui = opened(vec![
        resumed,
        session(1, Kind::Claude, None),
        session(2, Kind::PowerShell, None),
        session(3, tool(&["raw"]), None),
        Session { startup: Some("npm run dev".into()), ..session(4, Kind::Cmd, None) },
        Session { startup: Some("  ".into()), ..session(5, Kind::Cmd, None) },
    ]);
    ui.click_text("Choose");
    for (name, words) in [
        ("alfa", "Resume conversation"),
        ("bravo", "New conversation"),
        ("charlie", "New shell, empty history"),
        ("delta", "Start program"),
        ("echo", "New shell, runs its command"),
        ("foxtrot", "New shell, empty history"),
    ] {
        let name = in_list(&ui, name);
        assert_eq!(name.len(), 1, "{name:?}");
        let same_row = in_list(&ui, words).iter().filter(|p| (name[0].y - p.y).abs() < 8.0).count();
        assert_eq!(same_row, 1, "{words}");
    }
    assert_eq!(in_list(&ui, "No folder").len(), 1);
    assert_eq!(in_list(&ui, "Last state not available").len(), 6);
    for wrong in ["attach", "reconnect", "still running"] {
        assert!(ui.texts(wrong).is_empty(), "{wrong}");
    }
}

#[test]
fn the_last_state_and_use_come_from_the_time_before() {
    let mut ui = opened(vec![session(0, Kind::Claude, None), session(1, tool(&["echo", "E"]), None)]);
    let script = ui.dir.join("script.jsonl");
    let hooks = r#"{"hook": "SessionStart"}
{"hook": "UserPromptSubmit"}
{"hook": "Stop"}"#;
    std::fs::write(&script, hooks).unwrap();
    let alfa = id(&ui.app, "alfa");
    let env = &mut ui.app.doc.current_mut().session_mut(&alfa).unwrap().env;
    env.insert("ORBIT_FIXTURE_SCRIPT".into(), script.display().to_string());
    ui.app.start_several(vec![alfa.clone()]);
    ui.until("the response", |a| a.status(a.doc.current().session(&alfa).unwrap()).kind == Status::Finished);
    let mut ui = again(ui);
    ui.click_text("Choose");
    assert_eq!(in_list(&ui, "Last state Response ready, used ").len(), 1);
    assert_eq!(in_list(&ui, "Resume conversation").len(), 1, "it had a turn");
    assert_eq!(in_list(&ui, "Last state not available").len(), 1);
    assert!(ui.next_frame <= Duration::from_secs(1), "nothing else would draw the next second");
}

#[test]
fn starting_a_terminal_counts_as_a_use_although_its_state_is_the_same() {
    let mut ui = opened(vec![session(0, tool(&["echo", "E"]), None)]);
    ui.click_text("Choose");
    pick(&mut ui, "alfa");
    press_reopen(&mut ui, 1);
    launched(&mut ui, 1);
    let dir = closed(ui);
    // As if that was long ago.
    let file = dir.join("reopen.json");
    let mut saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let last = saved["data"]["last"].as_object_mut().unwrap().values_mut().next().unwrap();
    last["used"] = 1000.into();
    std::fs::write(&file, saved.to_string()).unwrap();
    let mut ui = open(dir);
    ui.click_text("Reopen 1");
    launched(&mut ui, 1);
    let mut ui = again(ui);
    ui.click(ui.texts("1 not running")[0]);
    ui.settle();
    let line = ui.texts("Last state Running, used ");
    assert_eq!(line.len(), 1);
    assert!(ui.texts("s ago").iter().any(|p| p.distance(line[0]) < 1.0), "seconds, not years");
}

#[test]
fn quick_clicks_on_choose_do_not_dismiss() {
    let mut ui = morning();
    // However slow the computer is.
    ui.ctx.options_mut(|o| o.input_options.max_double_click_delay = 60.0);
    let at = ui.texts("Choose")[0];
    ui.click(at);
    for _ in 0..2 {
        ui.button(at, PointerButton::Primary, true);
        ui.button(at, PointerButton::Primary, false);
    }
    ui.settle();
    assert_eq!(ui.texts("12 not running").len(), 1);
    assert_eq!(in_list(&ui, "alfa").len(), 1, "the list stays open");
}

#[test]
fn dismissing_leaves_the_buttons_in_the_terminals_until_the_next_time() {
    let mut ui = opened(vec![session(0, tool(&["echo", "E"]), None), session(1, Kind::Claude, None)]);
    ui.tab_to("Choose");
    ui.key(Key::Tab, Modifiers::NONE);
    ui.key(Key::Space, Modifiers::NONE);
    ui.settle();
    assert!(ui.texts("2 not running").is_empty() && ui.app.launches().is_empty());
    let start = ui.texts("Start");
    assert_eq!(start.len(), 2);
    ui.click(start[0]);
    ui.until("a program", |a| a.doc.current().sessions.iter().any(|s| a.terminal(&s.id).is_some()));
    let ui = again(ui);
    assert_eq!(ui.texts("2 not running").len(), 1);
}

#[test]
fn a_session_started_from_its_card_leaves_the_list() {
    let mut ui = morning();
    ui.click_text("Choose");
    pick(&mut ui, "auth");
    let alfa = id(&ui.app, "alfa");
    ui.app.start(&alfa, orbit::app::Start::Fresh);
    ui.settle();
    assert_eq!(ui.texts("11 not running").len(), 1);
    assert!(in_list(&ui, "alfa").is_empty());
    assert_eq!(in_list(&ui, "Reopen 3").len(), 1);
}

#[test]
fn escape_and_the_attention_queue_close_the_list_and_keep_the_bar() {
    let mut ui = morning();
    ui.click_text("Choose");
    pick(&mut ui, "alfa");
    ui.key(Key::Escape, Modifiers::NONE);
    ui.settle();
    assert!(in_list(&ui, "All terminals").is_empty());
    assert_eq!(ui.texts("Reopen 1").len(), 1, "the selection is kept");
    ui.click_text("12 not running");
    assert_eq!(in_list(&ui, "All terminals").len(), 1);
    ui.app.trigger(Action::Queue);
    ui.settle();
    assert!(in_list(&ui, "All terminals").is_empty());
    ui.click_text("12 not running");
    assert!(ui.texts("No session needs your attention").is_empty());
    assert!(started(&ui.app).is_empty());
}

#[test]
fn escape_closes_the_list_before_the_filter() {
    let mut ui = morning();
    ui.app.test_counts = Some(3);
    ui.click_text("Choose");
    ui.app.filter = Some(Status::Question);
    ui.settle();
    assert_eq!(in_list(&ui, "All terminals").len(), 1);
    ui.key(Key::Escape, Modifiers::NONE);
    ui.settle();
    assert!(in_list(&ui, "All terminals").is_empty());
    assert_eq!(ui.app.filter, Some(Status::Question));
    ui.key(Key::Escape, Modifiers::NONE);
    assert_eq!(ui.app.filter, None);
}

#[test]
fn escape_closes_the_list_before_it_reaches_the_terminal() {
    let mut ui = opened(vec![session(0, tool(&["echo", "E"]), None), session(1, tool(&["raw"]), None)]);
    let raw = id(&ui.app, "bravo");
    ui.app.start(&raw, orbit::app::Start::Fresh);
    ui.wait(&raw, "raw ready");
    ui.app.activate(Some(&raw));
    ui.click_text("1 not running");
    assert_eq!(in_list(&ui, "All terminals").len(), 1);
    ui.app.activate(Some(&raw));
    ui.key(Key::Escape, Modifiers::NONE);
    ui.settle();
    assert!(in_list(&ui, "All terminals").is_empty());
    assert!(!ui.screen(&raw).contains('<'), "this program shows every byte it receives");
    ui.key(Key::Escape, Modifiers::NONE);
    ui.wait(&raw, "<");
}

#[test]
fn each_workspace_offers_its_own_sessions() {
    let dir = Ui::folder();
    let two = |from: usize| (from..from + 2).map(|i| session(i, tool(&["echo", "E"]), None)).collect();
    save(&dir, vec![two(0), two(2), vec![]]);
    let mut ui = Ui::open(dir);
    ui.click_text("Choose");
    pick(&mut ui, "All terminals");
    press_reopen(&mut ui, 2);
    launched(&mut ui, 2);
    ui.app.doc.active = 2;
    ui.settle();
    assert!(ui.texts("not running").is_empty());
    ui.app.doc.active = 1;
    ui.until("the end of the line", |a| a.launches().is_empty());
    ui.settle();
    assert_eq!(ui.texts("2 not running").len(), 1);
    assert!(started(&ui.app).is_empty());
}

#[test]
fn starting_every_terminal_leaves_nothing_to_offer() {
    let dir = Ui::folder();
    save(&dir, vec![(0..3).map(|i| session(i, tool(&["echo", "E"]), None)).collect()]);
    let file = dir.join("settings.json");
    let mut settings: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    settings["data"]["reopen_sessions"] = true.into();
    std::fs::write(&file, settings.to_string()).unwrap();
    let mut ui = Ui::open(dir);
    assert_eq!(ui.app.launches().len(), 3);
    let mut offered = false;
    ui.until_drawn("the end of the launch", |ui| {
        offered |= !ui.texts("not running").is_empty();
        ui.app.launches().is_empty()
    });
    assert!(!offered);
    assert_eq!(started(&ui.app).len(), 3);
}

#[test]
fn a_pointer_beside_the_bar_reaches_the_canvas() {
    let mut ui = morning();
    let before = ui.app.doc.current().camera.origin.x;
    ui.drag(pos2(420.0, 76.0), pos2(300.0, 76.0), eframe::egui::PointerButton::Middle);
    ui.frame(vec![Event::PointerMoved(pos2(800.0, 900.0))]);
    assert!((ui.app.doc.current().camera.origin.x - before).abs() > 50.0);
    assert_eq!(ui.texts("12 not running").len(), 1);
}

mod memory {
    use super::*;

    const FILE: &str = "reopen.json";

    fn with_file(text: &str) -> Ui {
        let dir = Ui::folder();
        save(&dir, vec![vec![session(0, tool(&["echo", "E"]), None)]]);
        std::fs::write(dir.join(FILE), text).unwrap();
        open(dir)
    }

    /// Makes a choice, which asks for a save, and closes Orbit.
    fn choose_and_close(ui: &mut Ui) -> String {
        ui.click_text("Choose");
        pick(ui, "alfa");
        press_reopen(ui, 1);
        ui.until("its program", |a| started(a).len() == 1);
        ui.app.on_exit(None);
        std::fs::read_to_string(ui.dir.join(FILE)).unwrap()
    }

    #[test]
    fn a_damaged_file_asks_nothing_and_is_replaced() {
        let mut ui = with_file("{ cut");
        assert!(!ui.app.dialog_open());
        assert!(choose_and_close(&mut ui).contains("chosen"));
    }

    #[test]
    fn a_file_of_a_newer_orbit_is_left_alone() {
        let newer = r#"{"version":9,"data":{}}"#;
        let mut ui = with_file(newer);
        assert!(!ui.app.dialog_open());
        assert!(ui.app.notices().iter().any(|n| n.contains("reopen")), "{:?}", ui.app.notices());
        assert_eq!(choose_and_close(&mut ui), newer);
        assert_eq!(ui.app.notices().len(), 1, "said once");
    }

    #[test]
    fn a_failed_save_can_be_tried_again() {
        let mut ui = with_file(r#"{"version":1,"data":{}}"#);
        let file = ui.dir.join(FILE);
        // A folder in its place cannot be replaced by a file.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        ui.click_text("Choose");
        pick(&mut ui, "alfa");
        press_reopen(&mut ui, 1);
        ui.wait_text("Could not save reopen.json");
        std::fs::remove_dir(&file).unwrap();
        ui.until("its program", |a| started(a).len() == 1);
        ui.click_text("Try again");
        ui.until_drawn("the file", |_| file.is_file());
        assert!(std::fs::read_to_string(file).unwrap().contains("chosen"));
    }

    #[test]
    fn it_survives_the_question_about_damaged_workspaces() {
        let mut ui = morning();
        ui.click_text("Choose");
        pick(&mut ui, "billing");
        press_reopen(&mut ui, 4);
        launched(&mut ui, 4);
        let dir = closed(ui);
        std::fs::copy(dir.join("workspaces.json"), dir.join("workspaces.bak1.json")).unwrap();
        std::fs::write(dir.join("workspaces.json"), "{ cut").unwrap();
        // Closed without an answer.
        let mut ui = again(Ui::open(dir));
        assert!(ui.app.dialog_open() && ui.texts("not running").is_empty());
        let restore = ui.texts("Restore").into_iter().max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
        ui.click(restore);
        ui.settle();
        assert_eq!(ui.texts("12 not running").len(), 1);
        assert_eq!(ui.texts("Reopen 4").len(), 1);
    }

    #[test]
    fn sessions_that_were_deleted_are_forgotten() {
        let mut ui = morning();
        ui.click_text("Choose");
        pick(&mut ui, "alfa");
        press_reopen(&mut ui, 1);
        ui.until("its program", |a| started(a).len() == 1);
        let alfa = id(&ui.app, "alfa");
        ui.until_drawn("the save", |ui| {
            std::fs::read_to_string(ui.dir.join(FILE)).is_ok_and(|t| t.matches(&alfa).count() == 2)
        });
        ui.app.discard(&alfa);
        ui.app.on_exit(None);
        assert!(!std::fs::read_to_string(ui.dir.join(FILE)).unwrap().contains(&alfa));
    }
}

mod crash {
    use std::process::{Child, Command, Stdio};

    use orbit::platform::process::started as process_started;
    use orbit::recovery::{Marker, Process, Running, write_note};

    use super::*;

    const MARKER: &str = "running.json";

    fn marker(dir: &Path) -> Option<Marker> {
        serde_json::from_slice(&std::fs::read(dir.join(MARKER)).ok()?).ok()
    }

    fn put(dir: &Path, marker: &Marker) {
        std::fs::write(dir.join(MARKER), serde_json::to_vec(marker).unwrap()).unwrap();
    }

    /// An Orbit that is gone: its number may now belong to anyone.
    fn gone() -> Process {
        Process { pid: std::process::id(), started: 1 }
    }

    /// What a kill leaves: the files as they are while Orbit runs, with the marker of a process that is gone.
    fn killed(mut ui: Ui, running: usize) -> PathBuf {
        ui.until_drawn("the marker", |ui| marker(&ui.dir).is_some_and(|m| m.sessions.len() == running));
        let dir = Ui::folder();
        for file in std::fs::read_dir(&ui.dir).unwrap().flatten().filter(|f| f.path().is_file()) {
            std::fs::copy(file.path(), dir.join(file.file_name())).unwrap();
        }
        drop(ui);
        let mut left = marker(&dir).unwrap();
        left.orbit = gone();
        put(&dir, &left);
        dir
    }

    fn five_running() -> Ui {
        let claude = |i, conversation: bool| Session {
            conversation: conversation.then(orbit::platform::uuid_v4),
            ..session(i, Kind::Claude, None)
        };
        let mut ui = opened(vec![
            claude(0, true),
            claude(1, true),
            claude(2, false),
            session(3, tool(&["echo", "E"]), None),
            session(4, tool(&["echo", "E"]), None),
            session(5, tool(&["echo", "E"]), None),
        ]);
        let five = NAMES[..5].iter().map(|n| id(&ui.app, n)).collect();
        ui.app.start_several(five);
        launched(&mut ui, 5);
        ui
    }

    #[test]
    fn after_a_kill_the_five_that_ran_are_listed_and_selected() {
        let ui = open(killed(five_running(), 5));
        assert_eq!(ui.app.notices().iter().filter(|n| n.contains("did not close properly")).count(), 1);
        assert_eq!(in_list(&ui, "All terminals").len(), 1, "the list is open");
        assert_eq!(in_list(&ui, "Reopen 5").len(), 1);
        assert_eq!(in_list(&ui, "Was running").len(), 5);
        assert_eq!(in_list(&ui, "Resume conversation").len(), 2);
        assert_eq!(in_list(&ui, "New conversation").len(), 1);
        assert!(started(&ui.app).is_empty() && ui.app.launches().is_empty(), "nothing starts by itself");
        let ui = again(ui);
        assert!(ui.app.notices().is_empty(), "said once");
        assert!(in_list(&ui, "All terminals").is_empty());
    }

    #[test]
    fn a_crash_does_not_start_sessions_by_itself() {
        let dir = killed(five_running(), 5);
        let file = dir.join("settings.json");
        let mut settings: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        settings["data"]["reopen_sessions"] = true.into();
        std::fs::write(&file, settings.to_string()).unwrap();
        let ui = open(dir);
        assert!(ui.app.launches().is_empty());
        assert_eq!(in_list(&ui, "Reopen 5").len(), 1);
    }

    #[test]
    fn a_clean_exit_leaves_no_marker() {
        let dir = closed(five_running());
        assert!(!dir.join(MARKER).exists());
        let ui = open(dir);
        assert!(ui.app.notices().is_empty());
        let mut ui = ui;
        ui.until_drawn("a new marker", |ui| marker(&ui.dir).is_some_and(|m| m.sessions.is_empty()));
    }

    /// A program of the previous run that is still there.
    struct Left(Child);

    impl Left {
        fn new() -> Self {
            let mut fixture = Command::new(super::super::fixture());
            Self(fixture.arg("raw").stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap())
        }

        fn process(&self) -> Process {
            Process { pid: self.0.id(), started: process_started(self.0.id()).unwrap() }
        }
    }

    impl Drop for Left {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn left_over(processes: Vec<Process>) -> Ui {
        let dir = Ui::folder();
        save(&dir, vec![vec![session(0, tool(&["echo", "E"]), None)]]);
        let doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("workspaces.json")).unwrap()).unwrap();
        let id = doc["data"]["workspaces"][0]["sessions"][0]["id"].as_str().unwrap().to_owned();
        put(&dir, &Marker { orbit: gone(), sessions: vec![Running { id, processes }] });
        open(dir)
    }

    #[test]
    fn a_process_of_last_time_is_listed_and_not_ended() {
        let left = Left::new();
        let pid = left.0.id();
        let ui = left_over(vec![left.process()]);
        let said = ui.app.notices().join("\n");
        assert!(said.contains(&format!("alfa (process {pid})")), "{said}");
        let mut ui = ui;
        ui.app.on_exit(None);
        assert!(fixture_runs(pid));
    }

    #[test]
    fn a_reused_process_number_is_not_a_leftover() {
        let left = Left::new();
        let reused = Process { started: left.process().started - 1, ..left.process() };
        let ui = left_over(vec![reused]);
        let said = ui.app.notices().join("\n");
        assert!(said.contains("did not close properly") && !said.contains("process"), "{said}");
    }

    #[test]
    fn a_second_orbit_is_not_a_crash_and_writes_nothing() {
        let mut first = five_running();
        let dir = first.dir.clone();
        first.until_drawn("the marker", |ui| marker(&ui.dir).is_some_and(|m| m.sessions.len() == 5));
        let document = std::fs::read(dir.join("workspaces.json")).unwrap();
        let mut second = Ui::open(dir.clone());
        second.settle();
        let said = second.app.notices().join("\n");
        assert!(said.contains("Another Orbit") && !said.contains("did not close"), "{said}");
        second.app.doc.current_mut().name = "Renamed".into();
        second.app.on_exit(None);
        second.dir = dir.join("nothing");
        drop(second);
        assert_eq!(std::fs::read(dir.join("workspaces.json")).unwrap(), document);
        assert_eq!(marker(&dir).unwrap().sessions.len(), 5, "the first one keeps its marker");
    }

    #[test]
    fn the_crash_note_is_pointed_out() {
        let dir = killed(five_running(), 5);
        let note = write_note(&dir, gone(), Some("src/app/mod.rs:1:2")).unwrap();
        let text = std::fs::read_to_string(&note).unwrap();
        assert!(text.contains(env!("CARGO_PKG_VERSION")) && text.contains("src/app/mod.rs:1:2"), "{text}");
        let ui = open(dir);
        let name = note.file_stem().unwrap().to_str().unwrap();
        assert!(ui.app.notices().iter().any(|n| n.contains(name)), "{:?}", ui.app.notices());
    }

    #[test]
    fn an_older_copy_of_a_damaged_document_can_be_chosen() {
        let dir = Ui::folder();
        let copy = |file: &str, names: usize, day: u64| {
            save(&dir, vec![(0..names).map(|i| session(i, tool(&["echo", "E"]), None)).collect()]);
            let path = dir.join(file);
            std::fs::rename(dir.join("workspaces.json"), &path).unwrap();
            let at = std::time::UNIX_EPOCH + Duration::from_secs(day * 86_400 + 43_200);
            std::fs::File::options().write(true).open(path).unwrap().set_modified(at).unwrap();
        };
        copy("workspaces.bak1.json", 1, 20_001);
        copy("workspaces.bak2.json", 3, 20_000);
        std::fs::write(dir.join("workspaces.json"), "{ cut").unwrap();
        let mut ui = open(dir);
        assert_eq!(ui.texts("1 terminal").len(), 1);
        // 2024-10-04, noon UTC: the same date in every time zone but the farthest.
        ui.click_text("2024-10-04");
        assert_eq!(ui.texts("3 terminals").len(), 1);
        let restore = ui.texts("Restore").into_iter().max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
        ui.click(restore);
        ui.settle();
        assert_eq!(ui.app.doc.current().sessions.len(), 3);
    }

    #[test]
    fn a_note_is_told_once_even_without_a_marker() {
        let dir = Ui::folder();
        write_note(&dir, gone(), None).unwrap();
        let ui = open(dir);
        assert!(ui.app.notices().iter().any(|n| n.contains("crash note")), "{:?}", ui.app.notices());
        let ui = again(ui);
        assert!(ui.app.notices().is_empty());
    }

    #[test]
    fn a_second_stop_does_not_forget_what_was_not_decided() {
        let ui = open(killed(five_running(), 5));
        let ui = open(killed(ui, 5));
        assert_eq!(in_list(&ui, "Reopen 5").len(), 1);
        assert_eq!(in_list(&ui, "Was running").len(), 5);
    }

    #[test]
    fn what_ran_in_another_workspace_is_listed_too() {
        let dir = Ui::folder();
        let two = |from: usize| (from..from + 2).map(|i| session(i, tool(&["echo", "E"]), None)).collect();
        save(&dir, vec![two(0), two(2)]);
        let doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("workspaces.json")).unwrap()).unwrap();
        let other = doc["data"]["workspaces"][1]["sessions"].as_array().unwrap();
        let running = |s: &serde_json::Value| Running {
            id: s["id"].as_str().unwrap().to_owned(),
            processes: Vec::new(),
        };
        put(&dir, &Marker { orbit: gone(), sessions: other.iter().map(running).collect() });
        let mut ui = open(dir);
        assert_eq!(in_list(&ui, "Reopen 2").len(), 1);
        assert_eq!(in_list(&ui, "charlie").len(), 1);
        press_reopen(&mut ui, 2);
        ui.until("both programs", |a| {
            a.doc.workspaces[1].sessions.iter().all(|s| a.terminal(&s.id).is_some())
        });
    }

    #[test]
    fn a_program_started_later_in_a_shell_is_recorded() {
        let mut ui = opened(vec![session(0, Kind::Cmd, None)]);
        let shell = id(&ui.app, "alfa");
        ui.app.start(&shell, orbit::app::Start::Fresh);
        ui.wait(&shell, ">");
        ui.app.activate(Some(&shell));
        ui.text("ping -n 60 127.0.0.1");
        ui.key(Key::Enter, Modifiers::NONE);
        ui.until_drawn("the program in the marker", |ui| {
            marker(&ui.dir).is_some_and(|m| m.sessions.iter().any(|s| s.processes.len() > 1))
        });
    }
}
