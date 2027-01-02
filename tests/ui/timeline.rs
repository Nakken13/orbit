//! The history of events, as a view over the canvas.

use std::io::Write as _;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::egui::{Key, Modifiers};
use orbit::settings::Action;

use super::Ui;

const MINUTE: u64 = 60;

/// An event: seconds ago, type, session, and what else its line holds.
type Event<'a> = (u64, &'a str, &'a str, &'a str);

const STORE: &str = r#","project":"storefront""#;

impl Ui {
    /// Writes events as the store does, oldest first.
    fn seed(&mut self, events: &[Event]) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
        let dir = self.dir.join("timeline");
        std::fs::create_dir_all(&dir).unwrap();
        for (ago, kind, session, rest) in events {
            let at = now - ago * 1000;
            let month = orbit::usage::date::name((at / 86_400_000) as u32);
            let path = dir.join(format!("{}.jsonl", &month[..7]));
            let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap();
            writeln!(file, r#"{{"at":{at},"type":"{kind}","session":"{session}"{rest}}}"#).unwrap();
        }
    }

    fn open_history(&mut self) {
        self.show(Action::Timeline);
        self.until_drawn("the history", |ui| ui.texts("Reading the history").is_empty());
        self.settle();
    }

    fn reads(&mut self, what: &str) {
        self.wait_text(what);
        self.settle();
    }

    fn absent(&self, what: &str) -> bool {
        self.texts(what).is_empty()
    }
}

#[test]
fn a_session_that_is_gone_keeps_its_events_and_says_that_it_is_closed() {
    let mut ui = Ui::new();
    ui.seed(&[(3 * MINUTE, "failed", "gone-1", STORE)]);
    ui.open_history();

    ui.reads("Failed");
    assert!(!ui.absent("Closed session"));
    assert!(!ui.absent("storefront"));
}

#[test]
fn repeated_tools_are_one_line_and_a_pause_is_shown() {
    let mut ui = Ui::new();
    let tool = r#","tool":"Bash""#;
    ui.seed(&[
        (40 * MINUTE, "prompt_submitted", "a", ""),
        (12 * MINUTE, "tool_started", "a", tool),
        (11 * MINUTE, "tool_started", "a", tool),
        (10 * MINUTE, "tool_started", "a", tool),
    ]);
    ui.open_history();

    ui.reads("3 tools used in 2 min");
    assert!(!ui.absent("No events for 28 min"));
}

#[test]
fn a_filter_by_type_leaves_only_that_type() {
    let mut ui = Ui::new();
    ui.seed(&[
        (3 * MINUTE, "response_finished", "a", ""),
        (2 * MINUTE, "permission_requested", "a", r#","tool":"Bash""#),
        (MINUTE, "failed", "a", ""),
    ]);
    ui.open_history();
    ui.reads("Response finished");

    ui.click_text("Requests");
    ui.until_drawn("the requests alone", |ui| ui.absent("Response finished"));
    assert!(!ui.absent("Permission requested: Bash"));
    assert!(ui.absent("Failed"));

    ui.click_text("Errors");
    ui.reads("Failed");
    assert!(ui.absent("Permission requested"));
}

#[test]
fn a_search_by_session_name_leaves_only_its_events() {
    let mut ui = Ui::new();
    let id = ui.add("checkout", &["idle"], 100.0);
    ui.seed(&[(2 * MINUTE, "response_finished", &id, ""), (MINUTE, "failed", "other", "")]);
    ui.open_history();
    ui.reads("Failed");

    ui.text("checkout");
    ui.until_drawn("one session", |ui| ui.absent("Failed"));
    assert!(!ui.absent("Response finished"));

    ui.text("zzz");
    ui.reads("Nothing matches");
    assert!(ui.absent("Response finished"));
}

#[test]
fn a_click_on_an_event_goes_to_its_session() {
    let mut ui = Ui::new();
    let id = ui.add("checkout", &["idle"], 100.0);
    ui.app.activate(None);
    ui.app.select(vec![]);
    ui.seed(&[(MINUTE, "response_finished", &id, "")]);
    ui.open_history();

    ui.click_text("Response finished");
    assert!(!ui.app.dialog_open());
    assert_eq!(ui.app.selected(), [id]);
}

#[test]
fn an_event_that_orbit_deduced_is_marked() {
    let mut ui = Ui::new();
    ui.seed(&[(MINUTE, "permission_resolved", "a", r#","inferred":true"#)]);
    ui.open_history();

    ui.reads("Permission resolved (inferred)");
}

#[test]
fn the_history_can_be_cleared_after_a_second_click() {
    let mut ui = Ui::new();
    ui.seed(&[(MINUTE, "failed", "a", "")]);
    ui.open_history();
    ui.reads("Failed");

    ui.click_text("Clear history");
    assert!(!ui.absent("Failed"), "nothing is removed at the first click");
    ui.click_text("Clear everything");
    ui.reads("Nothing recorded yet");
    assert!(!ui.dir.join("timeline").exists());
}

#[test]
fn turning_the_history_off_is_saved_and_said() {
    let mut ui = Ui::new();
    ui.open_history();

    ui.click_text("Record history");
    assert!(!ui.app.settings.blocks.timeline.enabled);
    ui.reads("History is off");
}

#[test]
fn the_events_of_a_claude_session_are_recorded_with_its_project() {
    let mut ui = Ui::new();
    let folder = ui.dir.join("storefront");
    std::fs::create_dir_all(&folder).unwrap();
    let rect = orbit::geometry::Rect::new(0.0, 0.0, 816.0, 558.0);
    let mut s = orbit::model::Session::new("checkout", orbit::model::Kind::Claude, Some(folder), rect);
    s.env.insert("ORBIT_FIXTURE_SCENE".into(), "done".into());
    let id = ui.app.add_session(s, orbit::app::Start::Fresh);
    ui.app.activate(None);
    ui.app.select(vec![]);
    ui.until("a response", |a| {
        a.status(a.doc.locate(&id).unwrap().1).kind == orbit::app::status::Kind::Finished
    });
    ui.app.activate(None);
    ui.open_history();

    // The store writes in batches, and an answer writes what is waiting first.
    for _ in 0..100 {
        ui.open_history();
        if !ui.absent("Response finished") {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        ui.key(Key::Escape, Modifiers::NONE);
    }
    assert!(!ui.absent("Response finished"));
    assert!(!ui.absent("checkout"));
    assert!(!ui.absent("storefront"));
}

#[test]
fn after_ten_minutes_away_the_place_where_the_user_left_is_marked() {
    let mut ui = Ui::new();
    ui.app.rest(Duration::from_secs(11 * MINUTE));
    ui.seed(&[
        (20 * MINUTE, "response_finished", "a", ""),
        (5 * MINUTE, "response_finished", "a", ""),
        (4 * MINUTE, "permission_requested", "a", ""),
        (3 * MINUTE, "question_asked", "a", ""),
        (2 * MINUTE, "failed", "a", ""),
    ]);
    ui.key(Key::Escape, Modifiers::NONE);
    ui.open_history();

    ui.reads("You left here");
    ui.reads("Since then: 1 response, 2 requests, 1 error");
}

#[test]
fn a_short_rest_leaves_no_mark() {
    let mut ui = Ui::new();
    ui.app.rest(Duration::from_secs(9 * MINUTE));
    ui.seed(&[(MINUTE, "failed", "a", "")]);
    ui.key(Key::Escape, Modifiers::NONE);
    ui.open_history();

    ui.reads("Failed");
    assert!(ui.absent("You left here"));
}

#[test]
fn the_menu_of_a_session_opens_its_history_alone() {
    let mut ui = Ui::new();
    // Running, so that its menu is the one that keeps the keyboard on the terminal.
    let id = ui.add("checkout", &["echo", "C"], 100.0);
    ui.wait(&id, "echo C ready");
    ui.seed(&[(2 * MINUTE, "response_finished", &id, ""), (MINUTE, "failed", "other", "")]);
    ui.settle();

    ui.menu_at(ui.header(&id));
    ui.click_text("History");
    ui.reads("Response finished");
    assert!(ui.absent("Failed"));

    ui.click_text("Everything");
    ui.reads("Failed");
}

#[test]
fn a_long_history_comes_in_pages_and_only_what_is_in_view_is_drawn() {
    let mut ui = Ui::new();
    let mut events = vec![(5000, "limit_reached", "a", "")];
    events.extend((0..2000).rev().map(|i| (i, "response_finished", "a", "")));
    ui.seed(&events);
    ui.open_history();
    ui.reads("Response finished");
    assert!(ui.texts("Response finished").len() < 40);

    let at = ui.texts("Response finished")[0];
    for _ in 0..100 {
        ui.wheel(at, -400.0, Modifiers::NONE);
        if !ui.absent("Limit reached") {
            return;
        }
    }
    panic!("the oldest event is not reached");
}

#[test]
fn the_top_bar_opens_the_history() {
    let mut ui = Ui::new();
    ui.settle();
    // Between the search and the settings.
    let middle = ui.bar("tools").center();
    ui.click(middle);
    ui.reads("Nothing recorded yet");
}
