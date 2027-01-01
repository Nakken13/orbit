//! Starting several terminals.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{Pos2, Shape};
use orbit::geometry::Rect;
use orbit::launch::State;
use orbit::model::Kind;

use super::{Ui, fixture_runs, tool};

fn stopped(ui: &mut Ui, name: &str, kind: Kind, cwd: Option<PathBuf>) -> String {
    let n = ui.app.doc.current().sessions.len() as f64;
    ui.place(name, kind, cwd, Rect::new(n * 400.0, 100.0, 336.0, 252.0))
}

/// A Claude terminal that plays this script of the fixture.
fn claude(ui: &mut Ui, name: &str, script: &str) -> String {
    let file = ui.dir.join(format!("{name}.jsonl"));
    std::fs::write(&file, script).unwrap();
    let id = stopped(ui, name, Kind::Claude, None);
    let env = &mut ui.app.doc.current_mut().session_mut(&id).unwrap().env;
    env.insert("ORBIT_FIXTURE_SCRIPT".into(), file.display().to_string());
    id
}

/// Opens and never says that it is ready.
const SILENT: &str = r#"{"print": "loading"}"#;
const READY: &str = r#"{"hook": "SessionStart"}"#;

fn state(ui: &Ui, id: &str) -> Option<State> {
    ui.app.launches().into_iter().find(|l| l.0 == id).map(|l| l.1)
}

fn over(s: &State) -> bool {
    matches!(s, State::Started | State::Failed(_) | State::Cancelled)
}

/// Everything written on screen, from the back to the front.
fn written(ui: &Ui) -> Vec<(String, Pos2)> {
    let text = |(clip, s): (eframe::egui::Rect, &Shape)| match s {
        Shape::Text(t) => {
            let at = s.visual_bounding_rect().center();
            clip.contains(at).then(|| (t.galley.text().to_owned(), at))
        }
        _ => None,
    };
    ui.flat().into_iter().filter_map(text).collect()
}

/// Clicks the topmost text that reads exactly like this.
fn press(ui: &mut Ui, what: &str) {
    ui.settle();
    let all = written(ui);
    let Some((_, at)) = all.iter().rev().find(|(t, _)| t == what) else {
        panic!("no {what:?} in {:?}", all.iter().map(|t| &t.0).collect::<Vec<_>>());
    };
    ui.click(*at);
    ui.settle();
}

/// Two silent terminals that take both places, once their programs run.
fn both_places(ui: &mut Ui) -> [String; 2] {
    ui.app.settings.blocks.launch.patience_s = 60;
    let ids = ["one", "two"].map(|n| claude(ui, n, SILENT));
    ui.app.start_several(ids.to_vec());
    ui.until("both programs", |a| ids.iter().all(|i| a.terminal(i).is_some()));
    ids
}

mod templates;

mod queue {
    use eframe::App as _;
    use orbit::app::Start;
    use orbit::app::status::Kind as Status;

    use super::*;

    #[test]
    fn twelve_terminals_start_two_at_a_time_and_bad_folders_are_named() {
        let mut ui = Ui::new();
        let mut ids = Vec::new();
        for i in 0..12 {
            let gone = (i % 4 == 1).then(|| ui.dir.join(format!("gone-{i}")));
            ids.push(stopped(&mut ui, &format!("t{i}"), tool(&["raw"]), gone));
        }
        ui.app.start_several(ids.clone());
        let mut most = 0;
        ui.until("the end of the launch", |a| {
            let all = a.launches();
            let coming = all.iter().filter(|l| matches!(l.1, State::Checking | State::Starting));
            most = most.max(coming.count());
            all.len() == 12 && all.iter().all(|l| over(&l.1))
        });
        assert_eq!(most, 2);
        for (i, id) in ids.iter().enumerate() {
            let status = ui.app.status(ui.app.doc.current().session(id).unwrap());
            if i % 4 == 1 {
                let why = format!("The folder {} does not exist", ui.dir.join(format!("gone-{i}")).display());
                assert_eq!(state(&ui, id), Some(State::Failed(why.clone())));
                assert_eq!((status.kind, status.reason), (Status::Failed, why), "its card says it too");
            } else {
                assert_eq!((state(&ui, id), status.kind), (Some(State::Started), Status::Shell));
                ui.wait(id, "raw ready");
            }
        }
        std::thread::sleep(Duration::from_millis(300));
        // This program shows every byte it receives between angle brackets.
        let quiet = |id: &String| ui.app.terminal(id).is_none_or(|t| !t.screen_text().contains('<'));
        assert!(ids.iter().all(quiet), "a launch sends nothing");
    }

    #[test]
    fn the_next_one_waits_until_claude_is_ready_or_too_slow() {
        let mut ui = Ui::new();
        ui.app.settings.blocks.launch.patience_s = 60;
        let ready = claude(&mut ui, "ready", READY);
        let slow = ["slow", "slower"].map(|n| claude(&mut ui, n, SILENT));
        // Also Claude: a shell would not wait for the search of its program.
        let last = claude(&mut ui, "last", READY);
        ui.app.start_several(vec![ready.clone(), slow[0].clone(), slow[1].clone(), last.clone()]);
        ui.until("the first one to be ready", |a| a.terminal(&slow[1]).is_some());
        assert_eq!(state(&ui, &ready), Some(State::Started));
        for _ in 0..20 {
            ui.frame(vec![]);
        }
        let states: Vec<_> = ui.app.launches().into_iter().map(|l| l.1).collect();
        assert_eq!(states, [State::Started, State::Starting, State::Starting, State::Waiting]);

        ui.app.settings.blocks.launch.patience_s = 1;
        ui.until("the place of a slow one", |a| a.terminal(&last).is_some());
        assert_eq!(state(&ui, &slow[0]), Some(State::Starting), "slow is not failed");
    }

    #[test]
    fn a_launch_goes_on_while_the_window_is_minimized() {
        let mut ui = Ui::new();
        let ids: Vec<_> =
            (0..5).map(|i| stopped(&mut ui, &format!("t{i}"), tool(&["echo", "M"]), None)).collect();
        ui.app.start_several(ids);
        let end = Instant::now() + Duration::from_secs(10);
        while !ui.app.launches().iter().all(|l| l.1 == State::Started) {
            assert!(Instant::now() < end, "{:?}", ui.app.launches());
            ui.no_frame(true, vec![]);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn claude_without_state_reports_keeps_its_place_for_a_while() {
        let mut ui = Ui::new();
        ui.app.settings.blocks.launch.patience_s = 60;
        let project = ui.dir.join("project");
        std::fs::create_dir_all(project.join(".claude")).unwrap();
        std::fs::write(project.join(".claude/settings.json"), r#"{"disableAllHooks": true}"#).unwrap();
        let broken = r#"{"wait": 3000}
{"exit": 3}"#;
        let ids = [("one", SILENT), ("two", broken), ("last", SILENT)].map(|(n, script)| {
            let id = claude(&mut ui, n, script);
            ui.app.doc.current_mut().session_mut(&id).unwrap().cwd = Some(project.clone());
            id
        });
        ui.app.start_several(ids.to_vec());
        ui.until("sessions of unknown state", |a| {
            let kind = |id| a.status(a.doc.current().session(id).unwrap()).kind;
            ids[..2].iter().all(|id| kind(id) == Status::Unknown)
        });
        ui.frame(vec![]);
        let states: Vec<_> = ui.app.launches().into_iter().map(|l| l.1).collect();
        assert_eq!(states, [State::Starting, State::Starting, State::Waiting]);
        ui.until("the end of the broken one", |a| a.terminal(&ids[2]).is_some());
        assert_eq!(state(&ui, &ids[1]), Some(State::Failed("Exited: code 3".into())));
        assert_eq!(state(&ui, &ids[0]), Some(State::Starting));
        ui.app.settings.blocks.launch.patience_s = 1;
        ui.until("the end of the wait", |a| a.launches()[0].1 == State::Started);
    }

    #[test]
    fn a_program_that_ends_at_once_with_an_error_has_failed() {
        let mut ui = Ui::new();
        let id = claude(&mut ui, "broken", r#"{"exit": 3}"#);
        ui.app.start_several(vec![id.clone()]);
        ui.until("the end of the program", |a| a.launches().iter().any(|l| over(&l.1)));
        assert_eq!(state(&ui, &id), Some(State::Failed("Exited: code 3".into())));
    }

    #[test]
    fn a_conversation_is_not_opened_twice() {
        let mut ui = Ui::new();
        let ids = ["first", "second"].map(|n| claude(&mut ui, n, READY));
        let conversation = orbit::platform::uuid_v4();
        for id in &ids {
            ui.app.doc.current_mut().session_mut(id).unwrap().conversation = Some(conversation.clone());
        }
        ui.app.start_several(ids.to_vec());
        ui.until("the end of the launch", |a| a.launches().iter().all(|l| over(&l.1)));
        assert_eq!(state(&ui, &ids[0]), Some(State::Started));
        let why = "This conversation is already open in first";
        assert_eq!(state(&ui, &ids[1]), Some(State::Failed(why.into())));
        assert!(ui.app.terminal(&ids[1]).is_none());
    }

    #[test]
    fn what_the_user_starts_or_closes_leaves_the_queue() {
        let mut ui = Ui::new();
        both_places(&mut ui);
        let mine = stopped(&mut ui, "mine", tool(&["echo", "M"]), None);
        let closed = stopped(&mut ui, "closed", tool(&["echo", "C"]), None);
        ui.app.start_several(vec![mine.clone(), closed.clone()]);
        ui.frame(vec![]);
        assert_eq!(state(&ui, &mine), Some(State::Waiting));
        ui.app.start(&mine, Start::Fresh);
        ui.app.discard(&closed);
        ui.wait(&mine, "echo M ready");
        assert_eq!((state(&ui, &mine), state(&ui, &closed)), (Some(State::Started), None));
        let pid = ui.app.terminal(&mine).unwrap().pty().pid();
        // Running already, so there is nothing to start.
        ui.app.start_several(vec![mine.clone()]);
        ui.frame(vec![]);
        assert_eq!(state(&ui, &mine), Some(State::Started));
        assert_eq!(ui.app.terminal(&mine).unwrap().pty().pid(), pid);
    }

    #[test]
    fn quitting_during_a_launch_leaves_no_process() {
        let mut ui = Ui::new();
        let dirs: Vec<_> = (0..4).map(|i| ui.dir.join(format!("work-{i}"))).collect();
        let mut ids = Vec::new();
        for d in &dirs {
            std::fs::create_dir(d).unwrap();
            ids.push(stopped(&mut ui, "work", tool(&["echo", "W"]), Some(d.clone())));
        }
        ui.app.start_several(vec![ids[0].clone()]);
        ui.wait(&ids[0], "echo W ready");
        assert!(std::fs::remove_dir(&dirs[0]).is_err(), "Windows keeps the folder of a running program");
        ui.app.start_several(ids);
        ui.until("a program that is being created", |a| {
            a.doc.current().sessions.iter().any(|s| a.status(s).kind == Status::Launching)
        });
        ui.app.on_exit(None);
        // Time for a program that nobody waited for to appear.
        std::thread::sleep(Duration::from_secs(1));
        for d in &dirs {
            assert!(std::fs::remove_dir(d).is_ok(), "a program still runs in {}", d.display());
        }
    }

    #[test]
    fn quitting_waits_for_a_terminal_closed_while_it_was_opening() {
        let mut ui = Ui::new();
        let dir = ui.dir.join("work");
        std::fs::create_dir(&dir).unwrap();
        let id = stopped(&mut ui, "work", tool(&["stubborn"]), Some(dir.clone()));
        ui.app.start(&id, Start::Fresh);
        ui.app.discard(&id);
        // The program exists by now, and ignores that its console closes.
        std::thread::sleep(Duration::from_secs(1));
        assert!(std::fs::remove_dir(&dir).is_err(), "Windows keeps the folder of a running program");
        ui.frame(vec![]);
        ui.app.on_exit(None);
        assert!(std::fs::remove_dir(&dir).is_ok(), "its program still runs");
    }

    #[test]
    fn quitting_waits_for_a_program_that_appears_after_its_terminal_was_closed() {
        let mut ui = Ui::new();
        // Takes its time to close, so that the other program appears meanwhile.
        let slow = stopped(&mut ui, "slow", tool(&["stubborn"]), None);
        ui.app.start(&slow, Start::Fresh);
        ui.wait(&slow, "stubborn ready");
        let dir = ui.dir.join("work");
        std::fs::create_dir(&dir).unwrap();
        let id = stopped(&mut ui, "work", tool(&["stubborn"]), Some(dir.clone()));
        ui.app.start(&id, Start::Fresh);
        ui.app.discard(&id);
        ui.app.on_exit(None);
        assert!(std::fs::remove_dir(&dir).is_ok(), "its program still runs");
    }

    #[test]
    fn opening_orbit_starts_every_terminal_through_the_queue() {
        let mut first = Ui::new();
        let mut ids = vec![stopped(&mut first, "claude", Kind::Claude, None)];
        for i in 0..4 {
            ids.push(stopped(&mut first, &format!("t{i}"), tool(&["echo", "R"]), None));
        }
        first.app.on_exit(None);
        let file = first.dir.join("settings.json");
        let mut settings: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        settings["data"]["reopen_sessions"] = true.into();
        std::fs::write(&file, settings.to_string()).unwrap();

        let mut ui = Ui::open(first.dir.clone());
        let launches = ui.app.launches();
        assert_eq!(launches.iter().map(|l| l.0.clone()).collect::<Vec<_>>(), ids);
        assert!(launches.iter().filter(|l| l.1 == State::Waiting).count() >= 3);
        ui.until("every terminal", |a| ids.iter().all(|i| a.terminal(i).is_some()));
    }

    #[test]
    fn cancelling_never_ends_a_program() {
        let mut ui = Ui::new();
        let running = both_places(&mut ui);
        let waiting = stopped(&mut ui, "waiting", tool(&["echo", "W"]), None);
        ui.app.start_several(vec![waiting.clone()]);
        ui.click_text("Cancel");
        assert_eq!(state(&ui, &waiting), Some(State::Cancelled));
        for id in &running {
            assert_eq!(state(&ui, id), Some(State::Starting));
            assert!(fixture_runs(ui.app.terminal(id).unwrap().pty().pid()));
        }
        ui.app.settings.blocks.launch.patience_s = 1;
        std::thread::sleep(Duration::from_millis(1100));
        ui.settle();
        assert!(ui.app.terminal(&waiting).is_none(), "a free place does not start it");
    }
}

mod panel {
    use eframe::egui::{Event, Key, Modifiers, pos2};
    use orbit::app::Start;
    use orbit::app::status::Kind as Status;
    use orbit::model::{Group, Template};
    use orbit::settings::Action;

    use super::*;

    /// Middle of the line under the name of the workspace, and of the last button of a row of its list.
    const LINE: f32 = 76.0;
    const ROW_BUTTON: f32 = 406.0;

    /// Where the open list shows this name. The same words may be on a card.
    fn in_list(ui: &Ui, what: &str) -> Vec<Pos2> {
        let list = |p: &Pos2| p.x < 430.0 && p.y > LINE + 20.0;
        ui.texts(what).into_iter().filter(list).collect()
    }

    /// Room for the list beside the cards.
    fn beside(ui: &mut Ui) {
        ui.app.doc.current_mut().camera.origin.x = -450.0;
    }

    #[test]
    fn the_line_counts_opens_to_a_list_and_stops_what_waits() {
        let mut ui = Ui::new();
        beside(&mut ui);
        both_places(&mut ui);
        let more = ["three", "four", "five"].map(|n| stopped(&mut ui, n, tool(&["echo", "E"]), None));
        ui.app.start_several(more.to_vec());
        ui.settle();
        assert!(ui.focus().is_none(), "the user may be typing");
        assert!(in_list(&ui, "Queued").is_empty());
        ui.click_text("0 of 5 started");
        assert_eq!((in_list(&ui, "Queued").len(), in_list(&ui, "Starting").len()), (3, 2));
        let four = in_list(&ui, "four")[0];
        ui.click(pos2(ROW_BUTTON, four.y));
        ui.settle();
        assert_eq!(state(&ui, &more[1]), Some(State::Cancelled));
        assert_eq!(ui.texts("0 of 4 started").len(), 1);
        // The same place now takes the cancel back.
        ui.click(pos2(ROW_BUTTON, four.y));
        ui.settle();
        assert_eq!(state(&ui, &more[1]), Some(State::Waiting));
        ui.click_text("Cancel");
        assert_eq!(ui.texts("0 of 2 started").len(), 1);
        assert_eq!(in_list(&ui, "Cancelled").len(), 3);
        assert!(ui.texts("Cancel").iter().all(|p| p.y > LINE + 20.0), "nothing is left to cancel");
    }

    #[test]
    fn failures_stay_with_their_reason_until_they_start_or_are_dismissed() {
        let mut ui = Ui::new();
        beside(&mut ui);
        let dirs = ["api", "web"].map(|n| ui.dir.join(n));
        let ids =
            [0, 1].map(|i| stopped(&mut ui, ["api", "web"][i], tool(&["echo", "E"]), Some(dirs[i].clone())));
        ui.app.start_several(ids.to_vec());
        ui.wait_text("2 could not start");
        std::thread::sleep(Duration::from_secs(3));
        ui.click_text("2 could not start");
        assert_eq!(in_list(&ui, "does not exist").len(), 2);
        std::fs::create_dir(&dirs[0]).unwrap();
        let api = in_list(&ui, "api").into_iter().map(|p| p.y).fold(f32::MAX, f32::min);
        ui.click(pos2(ROW_BUTTON, api));
        ui.until("the folder that now exists", |a| a.terminal(&ids[0]).is_some());
        ui.wait_text("1 could not start");
        ui.tab_to("1 could not start");
        ui.key(Key::Tab, Modifiers::NONE);
        ui.key(Key::Space, Modifiers::NONE);
        ui.settle();
        assert!(ui.texts("1 could not start").is_empty() && ui.app.launches().is_empty());
    }

    #[test]
    fn a_launch_that_went_well_leaves_by_itself_but_not_under_the_pointer() {
        let mut ui = Ui::new();
        beside(&mut ui);
        let ids = ["a", "b"].map(|n| stopped(&mut ui, n, tool(&["echo", "E"]), None));
        ui.app.start_several(ids.to_vec());
        ui.wait_text("2 started");
        ui.frame(vec![Event::PointerMoved(pos2(40.0, LINE))]);
        std::thread::sleep(Duration::from_millis(2700));
        ui.settle();
        assert_eq!(ui.app.launches().len(), 2);
        ui.frame(vec![Event::PointerMoved(pos2(800.0, 700.0))]);
        assert!(ui.next_frame <= Duration::from_millis(2600), "nothing else would draw the end");
        ui.until("the line to go", |a| a.launches().is_empty());
        ui.settle();
        assert!(ui.texts("2 started").is_empty());
    }

    #[test]
    fn one_terminal_has_a_line_only_when_it_fails() {
        let mut ui = Ui::new();
        beside(&mut ui);
        let good = stopped(&mut ui, "good", tool(&["echo", "E"]), None);
        ui.app.start_several(vec![good.clone()]);
        ui.until("its program", |a| a.terminal(&good).is_some());
        ui.settle();
        assert!(ui.texts("started").is_empty());
        let gone = ui.dir.join("gone");
        let bad = stopped(&mut ui, "bad", tool(&["echo", "E"]), Some(gone));
        ui.app.start_several(vec![bad]);
        ui.wait_text("1 could not start");
    }

    #[test]
    fn escape_and_the_attention_queue_close_the_list_and_cancel_nothing() {
        let mut ui = Ui::new();
        beside(&mut ui);
        both_places(&mut ui);
        let last = stopped(&mut ui, "last", tool(&["echo", "E"]), None);
        ui.app.start_several(vec![last.clone()]);
        ui.click_text("0 of 3 started");
        assert_eq!(in_list(&ui, "Queued").len(), 1);
        ui.key(Key::Escape, Modifiers::NONE);
        ui.settle();
        assert!(in_list(&ui, "Queued").is_empty());
        ui.click_text("0 of 3 started");
        ui.app.trigger(Action::Queue);
        ui.settle();
        assert!(in_list(&ui, "Queued").is_empty());
        assert_eq!(ui.texts("No session needs your attention").len(), 1);
        ui.click_text("0 of 3 started");
        assert!(ui.texts("No session needs your attention").is_empty());
        assert_eq!(state(&ui, &last), Some(State::Waiting));
    }

    #[test]
    fn a_group_starts_its_stopped_terminals() {
        let mut ui = Ui::new();
        beside(&mut ui);
        let running = ui.add("running", &["echo", "R"], 0.0);
        ui.wait(&running, "echo R ready");
        beside(&mut ui);
        let ids = ["a", "b"].map(|n| stopped(&mut ui, n, tool(&["echo", "E"]), None));
        let outside = stopped(&mut ui, "outside", tool(&["echo", "E"]), None);
        let w = ui.app.doc.current_mut();
        let group = Group::new("Backend", Rect::new(0.0, 100.0, 1200.0, 300.0));
        for id in ids.iter().chain([&running]) {
            w.session_mut(id).unwrap().group = Some(group.id.clone());
        }
        w.groups.push(group);
        ui.settle();
        let title = ui.texts("Backend")[0];
        ui.menu_at(title);
        ui.click_text("Start its stopped terminals");
        ui.until("its terminals", |a| ids.iter().all(|i| a.terminal(i).is_some()));
        assert!(ui.app.terminal(&outside).is_none() && state(&ui, &running).is_none());
        ui.menu_at(title);
        ui.frame(vec![Event::PointerMoved(ui.texts("Start its stopped terminals")[0])]);
        std::thread::sleep(Duration::from_millis(500));
        ui.settle();
        assert_eq!(ui.texts("None of its terminals is stopped").len(), 1);
    }

    /// Its terminals have no folder, so that one has to be proposed for them.
    fn keep_as_template(ui: &mut Ui, name: &str) {
        ui.app.settings.favorites = vec![ui.dir.clone()];
        let template = Template::capture(name, ui.app.doc.current());
        ui.app.doc.templates.push(template);
    }

    /// Opens a workspace from the template, which first waits for a thread that looks for its folder.
    fn open_kept(ui: &mut Ui) {
        let before = ui.app.doc.workspaces.len();
        for what in ["Personal", "Templates", "Open workspace"] {
            ui.click_text(what);
        }
        ui.until("the workspace", |a| a.doc.workspaces.len() > before);
        ui.settle();
    }

    #[test]
    fn a_template_offers_to_start_and_shows_its_commands() {
        let mut ui = Ui::new();
        for n in ["server", "tests"] {
            stopped(&mut ui, n, tool(&["echo", "from-template"]), None);
        }
        keep_as_template(&mut ui, "Storefront");
        open_kept(&mut ui);
        assert_eq!(ui.app.doc.active, 1);
        let ids: Vec<_> = ui.app.doc.current().sessions.iter().map(|s| s.id.clone()).collect();
        beside(&mut ui);
        ui.click_text("2 not started");
        assert_eq!(in_list(&ui, "echo from-template").len(), 2);
        let stopped = |a: &orbit::app::App| {
            a.doc.current().sessions.iter().all(|s| a.status(s).kind == Status::Stopped)
        };
        assert!(stopped(&ui.app), "a wrong click in a menu starts nothing");
        ui.click_text("Start all");
        ui.until("the terminals", |a| ids.iter().all(|i| a.terminal(i).is_some()));
        ui.wait_text("2 started");
    }

    #[test]
    fn an_offer_waits_for_the_end_of_the_launch_under_way() {
        let mut ui = Ui::new();
        stopped(&mut ui, "server", tool(&["echo", "S"]), None);
        keep_as_template(&mut ui, "One");
        let running = both_places(&mut ui);
        let last = stopped(&mut ui, "last", tool(&["echo", "L"]), None);
        ui.app.start_several(vec![last.clone()]);
        open_kept(&mut ui);
        assert_eq!(ui.texts("0 of 3 started").len(), 1);
        assert!(ui.texts("1 not started").is_empty());
        ui.click_text("Cancel");
        assert_eq!(state(&ui, &last), Some(State::Cancelled));
        running.iter().for_each(|id| ui.app.discard(id));
        ui.wait_text("1 not started");
    }

    #[test]
    fn an_offer_ends_when_its_terminals_run_or_its_workspace_is_left() {
        let mut ui = Ui::new();
        stopped(&mut ui, "server", tool(&["echo", "S"]), None);
        keep_as_template(&mut ui, "One");
        let open = |ui: &mut Ui| {
            open_kept(ui);
            assert_eq!(ui.texts("1 not started").len(), 1);
        };
        open(&mut ui);
        let id = ui.app.doc.current().sessions[0].id.clone();
        ui.app.start(&id, Start::Fresh);
        ui.until("its program", |a| a.terminal(&id).is_some());
        ui.settle();
        assert!(ui.texts("1 not started").is_empty());
        ui.app.doc.current_mut().name = "Left".into();
        ui.app.doc.active = 0;
        ui.settle();
        open(&mut ui);
        ui.app.doc.active = 0;
        ui.settle();
        assert!(ui.texts("1 not started").is_empty());
    }

    #[test]
    fn both_limits_are_in_the_settings_and_are_kept() {
        let mut ui = Ui::new();
        ui.show(Action::Settings);
        ui.click_text("10 s");
        assert_eq!(ui.app.settings.blocks.launch.patience_s, 10);
        assert_eq!(ui.app.settings.blocks.launch.together, 2);
        let dir = ui.dir.clone();
        eframe::App::on_exit(&mut ui.app, None);
        let again = Ui::open(dir);
        assert_eq!(again.app.settings.blocks.launch.patience_s, 10);
    }
}

/// Preparing several terminals in one dialog.
mod entries {
    use eframe::egui::{Key, Modifiers, PointerButton, vec2};
    use orbit::model::Session;
    use orbit::settings::Action;
    use serde_json::Value;

    use super::*;

    const REPORT: &str = "{\"hook\": \"SessionStart\"}\n{\"report\": \"seen\"}";

    /// A folder whose Claude sessions report what they get.
    fn project(ui: &Ui, name: &str) -> PathBuf {
        let dir = ui.dir.join(name);
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("orbit-fixture.jsonl"), REPORT).unwrap();
        dir
    }

    /// A stopped session, whose folder the dialog proposes first.
    fn begin(ui: &mut Ui) -> [PathBuf; 3] {
        let dirs = ["api", "web", "docs"].map(|n| project(ui, n));
        stopped(ui, "old", Kind::PowerShell, Some(dirs[0].clone()));
        ui.app.settings.favorites = dirs.to_vec();
        ui.show(Action::Compose);
        dirs
    }

    /// Clicks the row of the list, left of a field with the same text.
    fn row(ui: &mut Ui, name: &str) {
        let at = ui.texts(name).into_iter().min_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        ui.click(at);
        ui.settle();
    }

    /// The command line of the current entry, once its program was found.
    fn command(ui: &mut Ui) -> String {
        ui.wait_text("--session-id");
        written(ui).into_iter().find(|(t, _)| t.contains("--session-id")).unwrap().0
    }

    fn add(ui: &mut Ui, folder: &str) {
        press(ui, "Add");
        press(ui, folder);
    }

    fn new_sessions(ui: &Ui) -> Vec<Session> {
        ui.app.doc.current().sessions.iter().filter(|s| s.name != "old").cloned().collect()
    }

    #[test]
    fn five_terminals_in_three_folders_start_and_receive_nothing() {
        let mut ui = Ui::new();
        let dirs = begin(&mut ui);
        ui.tab_to("Such as --add-dir");
        ui.text(r#"--add-dir "C:\my docs" --verbose"#);
        let mut shown = vec![command(&mut ui)];
        for folder in ["web", "docs"] {
            add(&mut ui, folder);
            ui.text("PRIVATE name");
            for field in ["Such as Reviewer", "Rules for this session", "First request, for you to insert"] {
                ui.tab_to(field);
                ui.text(&format!("PRIVATE {folder}"));
            }
            shown.push(command(&mut ui));
        }
        for _ in 0..2 {
            ui.key(Key::D, Modifiers::CTRL);
            shown.push(command(&mut ui));
        }
        ui.wait_text("Their edits can collide");
        assert_eq!(ui.texts("Nothing is sent").len(), 1);
        press(&mut ui, "Launch 5 terminals");
        assert!(!ui.app.dialog_open(), "sharing a folder is only a warning");

        let sessions = new_sessions(&ui);
        let folders: Vec<_> = sessions.iter().map(|s| s.cwd.clone().unwrap()).collect();
        assert_eq!(folders, [&dirs[0], &dirs[1], &dirs[2], &dirs[2], &dirs[2]].map(Clone::clone));
        let names: std::collections::HashSet<_> = sessions.iter().map(|s| &s.name).collect();
        assert_eq!(names.len(), 5, "{names:?}");
        let all = &ui.app.doc.current().sessions;
        for (i, a) in all.iter().enumerate() {
            assert!(all[i + 1..].iter().all(|b| !a.rect.intersects(&b.rect)), "{} covers another", a.name);
        }

        let reports = |dir: &PathBuf| {
            let files = std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path());
            files.filter(|f| f.extension().is_some_and(|e| e == "json")).collect::<Vec<_>>()
        };
        ui.until("five reports", |_| dirs.iter().map(|d| reports(d).len()).sum::<usize>() == 5);
        // Time for input that nobody asked for to arrive.
        std::thread::sleep(Duration::from_millis(700));
        let mut ran = Vec::new();
        for file in dirs.iter().flat_map(&reports) {
            let report: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
            assert_eq!(report["input"], "", "a launch types nothing");
            let args: Vec<String> = serde_json::from_value(report["args"].clone()).unwrap();
            assert!(!args.iter().any(|a| a.contains("PRIVATE")), "a text of the user in {args:?}");
            ran.push(args);
        }
        for args in &ran {
            let id = args.iter().position(|a| a == "--session-id").unwrap() + 1;
            let mut args = args.clone();
            args[id] = "<new>".into();
            let same = |line: &&String| orbit::platform::shell::split_args(line)[1..] == args[..];
            assert!(shown.iter().any(|line| same(&line)), "{args:?} is not in {shown:?}");
        }
        let with_options = ran.iter().filter(|args| args.contains(&r"C:\my docs".to_owned()));
        assert_eq!(with_options.count(), 1);
    }

    #[test]
    fn a_script_runs_with_the_arguments_that_are_shown() {
        let mut ui = Ui::new();
        let tools = ui.dir.join("my tools");
        std::fs::create_dir(&tools).unwrap();
        std::fs::write(tools.join("tool.cmd"), "@echo %*> seen.txt").unwrap();
        let program = tools.join("tool.cmd").display().to_string();
        ui.app.settings.default_kind = Kind::Custom { program, args: vec!["run".into(), "two words".into()] };
        let [api, ..] = begin(&mut ui);
        ui.wait_text(r#"tool.cmd" run "two words""#);
        ui.key(Key::Enter, Modifiers::CTRL);
        assert!(!ui.app.dialog_open());
        let seen = || std::fs::read_to_string(api.join("seen.txt")).unwrap_or_default();
        ui.until("the script", |_| seen().ends_with('\n'));
        assert_eq!(seen().trim(), r#"run "two words""#);
    }

    #[test]
    fn a_script_gets_no_signs_that_cmd_reads_as_commands() {
        let mut ui = Ui::new();
        std::fs::write(ui.dir.join("tool.cmd"), "@echo").unwrap();
        let program = ui.dir.join("tool.cmd").display().to_string();
        ui.app.settings.default_kind = Kind::Custom { program, args: vec!["--filter=a&ver".into()] };
        begin(&mut ui);
        ui.wait_text("The arguments of a script cannot contain");
        ui.key(Key::Enter, Modifiers::CTRL);
        assert!(ui.app.dialog_open() && new_sessions(&ui).is_empty());
    }

    #[test]
    fn what_cannot_start_stays_with_its_reason_while_the_rest_starts() {
        let mut ui = Ui::new();
        let dirs = begin(&mut ui);
        add(&mut ui, "web");
        std::fs::rename(&dirs[1], ui.dir.join("moved")).unwrap();
        ui.refocus();
        ui.wait_text("This folder does not exist");
        press(&mut ui, "Launch 1 of 2 terminals");
        assert!(ui.app.dialog_open());
        assert_eq!(new_sessions(&ui).len(), 1);
        assert_eq!(ui.texts("1 launched, 1 needs a fix").len(), 1);
        assert_eq!(ui.texts("This folder does not exist").len(), 1);
        ui.key(Key::Enter, Modifiers::CTRL);
        assert_eq!(new_sessions(&ui).len(), 1, "nothing is ready");
        std::fs::rename(ui.dir.join("moved"), &dirs[1]).unwrap();
        ui.refocus();
        ui.until_drawn("the folder", |ui| ui.texts("This folder does not exist").is_empty());
        ui.key(Key::Enter, Modifiers::CTRL);
        assert!(!ui.app.dialog_open());
        assert_eq!(new_sessions(&ui).len(), 2);
    }

    #[test]
    fn one_value_goes_to_all_entries_and_can_be_taken_back() {
        let mut ui = Ui::new();
        begin(&mut ui);
        add(&mut ui, "web");
        ui.tab_to("Default model");
        ui.text("haiku");
        ui.settle();
        assert!(command(&mut ui).contains("--model haiku"));
        // The list of models, the effort, then the button that gives both to others.
        for _ in 0..3 {
            ui.key(Key::Tab, Modifiers::NONE);
        }
        ui.key(Key::Enter, Modifiers::NONE);
        press(&mut ui, "All other entries");
        assert_eq!(ui.texts("Model and effort copied to 1 entry").len(), 1);
        press(&mut ui, "api");
        assert!(command(&mut ui).contains("--model haiku"));
        press(&mut ui, "Undo");
        assert!(!command(&mut ui).contains("--model"));
    }

    #[test]
    fn a_place_is_changed_with_the_pointer_and_the_arrows() {
        let mut ui = Ui::new();
        begin(&mut ui);
        for folder in ["web", "docs"] {
            add(&mut ui, folder);
        }
        // The numbers of the places are drawn after those of the list.
        let place = |ui: &Ui, n: &str| written(ui).into_iter().rfind(|(t, _)| t == n).unwrap().1;
        let before = ["1", "2", "3"].map(|n| place(&ui, n));
        ui.drag(before[0], before[2] + vec2(30.0, 0.0), PointerButton::Primary);
        ui.settle();
        let after = place(&ui, "1");
        assert!(after.distance(before[0]) > 10.0, "{before:?} {after:?}");
        ui.click(after);
        ui.settle();
        ui.key(Key::ArrowUp, Modifiers::NONE);
        ui.settle();
        assert!(place(&ui, "1").distance(after) > 3.0, "the arrow did nothing");
        ui.key(Key::Enter, Modifiers::CTRL);
        let all: Vec<_> = new_sessions(&ui).into_iter().map(|s| s.rect).collect();
        assert_eq!(all.len(), 3);
        for (i, a) in all.iter().enumerate() {
            assert!(all[i + 1..].iter().all(|b| !a.intersects(b)), "{all:?}");
        }
    }

    #[test]
    fn the_dialog_for_one_terminal_hands_its_values_over() {
        let mut ui = Ui::new();
        begin(&mut ui);
        ui.key(Key::Escape, Modifiers::NONE);
        ui.show(Action::NewTerminal);
        ui.text("checkout");
        press(&mut ui, "More options");
        ui.tab_to("NAME=value, one per line");
        ui.text("API_KEY=hidden=1");
        press(&mut ui, "Prepare several");
        assert_eq!(ui.texts("Prepare several terminals").len(), 1);
        assert_eq!((ui.texts("API_KEY").len(), ui.texts("hidden").len()), (1, 0));
        ui.key(Key::D, Modifiers::CTRL);
        // Comes from a thread and moves what is below it.
        ui.wait_text("Also used by");
        press(&mut ui, "Leave out");
        assert!(ui.texts("API_KEY").is_empty());
        row(&mut ui, "checkout 2");
        ui.key(Key::Delete, Modifiers::NONE);
        ui.settle();
        ui.key(Key::Escape, Modifiers::NONE);
        ui.show(Action::Compose);
        ui.key(Key::Enter, Modifiers::CTRL);
        let s = new_sessions(&ui).remove(0);
        assert_eq!((s.name.as_str(), s.cwd), ("checkout", Some(ui.dir.join("api"))));
        assert_eq!(s.env["API_KEY"], "hidden=1");
    }

    #[test]
    fn a_draft_that_waited_is_announced_after_an_undo_was_offered() {
        let mut ui = Ui::new();
        begin(&mut ui);
        ui.text("kept");
        ui.key(Key::D, Modifiers::CTRL);
        row(&mut ui, "kept 2");
        ui.key(Key::Delete, Modifiers::NONE);
        ui.settle();
        assert_eq!(ui.texts("Undo").len(), 1);
        ui.key(Key::Escape, Modifiers::NONE);
        ui.show(Action::NewTerminal);
        press(&mut ui, "Prepare several");
        assert_eq!(ui.texts("Your last draft").len(), 1);
        assert_eq!(ui.texts("Launch 2 terminals").len(), 1);
    }

    #[test]
    fn a_chosen_conversation_is_not_dropped_on_the_way_to_the_list() {
        let mut ui = Ui::new();
        ui.show(Action::NewTerminal);
        press(&mut ui, "Choose existing");
        press(&mut ui, "Prepare several");
        assert_eq!(ui.texts("New terminal").len(), 1, "the dialog stays");
        assert!(ui.texts("Prepare several terminals").is_empty());
    }

    #[test]
    fn a_documented_model_is_chosen_from_a_menu() {
        let mut ui = Ui::new();
        begin(&mut ui);
        ui.app.doc.current_mut().sessions[0].model = Some("claude-other-1".into());
        ui.tab_to("Default model");
        ui.key(Key::Tab, Modifiers::NONE);
        ui.key(Key::Enter, Modifiers::NONE);
        ui.settle();
        assert_eq!(ui.texts("claude-other-1 · used here").len(), 1);
        press(&mut ui, "opus · Claude Opus");
        assert!(command(&mut ui).contains("--model opus"));
    }

    #[test]
    fn a_removed_entry_comes_back_until_something_else_changes() {
        let mut ui = Ui::new();
        begin(&mut ui);
        add(&mut ui, "web");
        ui.text("second");
        ui.settle();
        ui.key(Key::Delete, Modifiers::NONE);
        assert_eq!(ui.texts("Launch 2 terminals").len(), 1, "Delete belongs to the field");
        row(&mut ui, "second");
        ui.key(Key::Delete, Modifiers::NONE);
        ui.settle();
        assert_eq!(ui.texts("Launch 1 terminal").len(), 1);
        press(&mut ui, "Undo");
        assert_eq!(ui.texts("Launch 2 terminals").len(), 1);
        row(&mut ui, "second");
        ui.key(Key::Delete, Modifiers::NONE);
        ui.settle();
        assert_eq!(ui.texts("second removed").len(), 1);
        ui.key(Key::Enter, Modifiers::NONE);
        ui.text("typed since");
        ui.settle();
        assert!(ui.texts("Undo").is_empty(), "it would take the name back as well");
    }

    #[test]
    fn entries_are_ordered_and_removed_with_the_keyboard() {
        let mut ui = Ui::new();
        begin(&mut ui);
        ui.text("first");
        add(&mut ui, "web");
        ui.text("second");
        ui.key(Key::ArrowUp, Modifiers::ALT);
        let height = |ui: &Ui, name: &str| {
            let row = written(ui).into_iter().find(|(t, _)| t == name).unwrap_or_else(|| panic!("no {name}"));
            row.1.y
        };
        assert!(height(&ui, "second") < height(&ui, "first"));
        assert_eq!(ui.texts("Launch 2 terminals").len(), 1);
        press(&mut ui, "first");
        ui.key(Key::Enter, Modifiers::CTRL);
        let names: Vec<_> = new_sessions(&ui).into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["second", "first"]);
    }

    #[test]
    fn a_draft_waits_until_it_is_launched() {
        let mut ui = Ui::new();
        begin(&mut ui);
        ui.text("kept");
        add(&mut ui, "docs");
        ui.key(Key::Escape, Modifiers::NONE);
        ui.settle();
        assert!(!ui.app.dialog_open() && new_sessions(&ui).is_empty());
        ui.show(Action::Compose);
        assert!(!ui.texts("kept").is_empty());
        assert_eq!(ui.texts("Launch 2 terminals").len(), 1);
        press(&mut ui, "Start over");
        assert!(ui.texts("kept").is_empty());
        assert_eq!(ui.texts("Launch 1 terminal").len(), 1);
        press(&mut ui, "Undo");
        assert!(!ui.texts("kept").is_empty());
        assert_eq!(ui.texts("Launch 2 terminals").len(), 1);
    }

    #[test]
    fn texts_stay_beside_the_session_for_the_user_to_insert() {
        let mut ui = Ui::new();
        begin(&mut ui);
        ui.text("writer");
        ui.tab_to("Rules for this session");
        ui.text("Read the plan first.");
        ui.tab_to("First request, for you to insert");
        ui.text("Write the guide");
        ui.key(Key::Enter, Modifiers::CTRL);
        let s = new_sessions(&ui).remove(0);
        assert_eq!(s.instructions.as_deref(), Some("Read the plan first."));
        assert_eq!(s.prompt.as_deref(), Some("Write the guide"));
        ui.app.trigger(Action::Inspector);
        ui.settle();
        assert_eq!(ui.texts("Read the plan first.").len(), 1);
        press(&mut ui, "Copy prompt");
        assert_eq!(ui.app.test_clipboard.as_deref(), Some("Write the guide"));
    }

    #[test]
    fn memory_is_estimated_only_from_sessions_that_run() {
        let mut ui = Ui::new();
        begin(&mut ui);
        std::thread::sleep(Duration::from_millis(300));
        ui.settle();
        assert!(ui.texts("Estimate").is_empty(), "there is nothing to compare with");
        ui.key(Key::Escape, Modifiers::NONE);
        let id = claude(&mut ui, "running", READY);
        ui.app.start_several(vec![id.clone()]);
        ui.until("the session", |a| a.launches().iter().any(|l| l.1 == State::Started));
        ui.show(Action::Compose);
        ui.wait_text("Estimate: about ");
        assert_eq!(ui.texts("from 1 running terminal").len(), 1);
    }

    #[test]
    fn a_shared_repository_offers_a_worktree_and_comes_back_with_it() {
        let mut ui = Ui::new();
        let dirs = begin(&mut ui);
        let git = std::process::Command::new("git").args(["init", "-q"]).current_dir(&dirs[0]).status();
        assert!(git.unwrap().success());
        ui.refocus();
        ui.key(Key::D, Modifiers::CTRL);
        ui.wait_text("A Git worktree avoids colliding edits");
        press(&mut ui, "Use a worktree");
        assert_eq!(ui.texts("Git worktrees").len(), 1);
        // The list moves the buttons when it arrives.
        ui.wait_text("Open here");
        press(&mut ui, "Close");
        ui.settle();
        assert_eq!(ui.texts("Launch 2 terminals").len(), 1, "back to the entries: {:?}", written(&ui));
        press(&mut ui, "Use a worktree");
        ui.wait_text("Open here");
        press(&mut ui, "Open here");
        assert_eq!(ui.texts("Launch 2 terminals").len(), 1);
    }

    #[test]
    fn a_model_that_claude_refuses_is_explained() {
        let mut ui = Ui::new();
        let script = "{\"hook\": \"SessionStart\"}\n{\"hook\": \"UserPromptSubmit\"}\n\
                      {\"hook\": \"StopFailure\", \"error\": \"model_not_found\"}";
        let id = claude(&mut ui, "typo", script);
        ui.app.doc.current_mut().session_mut(&id).unwrap().model = Some("opsu".into());
        ui.app.select(vec![id.clone()]);
        ui.app.trigger(Action::Inspector);
        ui.app.start_several(vec![id]);
        ui.wait_text("Claude Code did not accept the model opsu");
    }

    #[test]
    fn everything_can_be_reached_in_a_small_window() {
        for size in [vec2(911.0, 432.0), vec2(640.0, 420.0)] {
            let mut ui = Ui::new();
            ui.size = size;
            begin(&mut ui);
            let window = ui.window();
            for what in ["Close", "Launch 1 terminal", "Nothing is sent", "Add"] {
                let at = ui.texts(what);
                assert!(at.len() == 1 && window.shrink(8.0).contains(at[0]), "{size:?}: {what} at {at:?}");
            }
            ui.tab_to("First request, for you to insert");
            press(&mut ui, "Positions");
            assert_eq!(ui.texts("Add").len(), 0, "{size:?}");
        }
    }
}
