//! Notices, questions before something is lost, what panels show instead of their content, and the first run.

mod onboarding;

use std::fs::File;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::epaint::Shape;
use eframe::egui::text_selection::LabelSelectionState;
use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
use orbit::app::controls::Blank;
use orbit::app::{HEADER, PAD};
use orbit::geometry::{Camera, point};
use orbit::model::{Document, Template, Workspace};
use orbit::settings::Action;
use orbit::{persist, theme};

use super::Ui;

const AWAY: Pos2 = pos2(1300.0, 500.0);
const ERRORS: [&str; 3] = ["The first reason", "The second reason", "The third reason"];

impl Ui {
    /// Without the load of the computer, which changes by itself.
    fn quiet() -> Self {
        let mut ui = Self::new();
        ui.app.settings.blocks.load.show_load = false;
        ui.settle();
        ui
    }

    /// With an active terminal.
    fn typing() -> (Self, String) {
        let mut ui = Self::quiet();
        let id = ui.add("raw", &["raw"], 100.0);
        ui.wait(&id, "raw ready");
        ui.app.activate(Some(&id));
        (ui, id)
    }

    /// One frame, this much later.
    fn later(&mut self, wait: Duration) {
        self.clock -= wait;
        self.frame(vec![]);
    }

    /// Waits until nothing but a notice asks for a frame. Returns how long the window may rest.
    fn at_rest(&mut self) -> Duration {
        self.settle();
        let end = Instant::now() + Duration::from_secs(4);
        while self.next_frame < Duration::from_millis(400) {
            assert!(Instant::now() < end, "next frame in {:?}", self.next_frame);
            std::thread::sleep(self.next_frame);
            self.frame(vec![]);
        }
        self.next_frame
    }

    /// The bar behind this text.
    fn bar_of(&self, what: &str) -> Rect {
        let at = self.texts(what)[0];
        let bar = |(_, s): (Rect, &Shape)| match s {
            Shape::Rect(r) if r.fill == theme::SURFACE && r.rect.contains(at) => Some(r.rect),
            _ => None,
        };
        self.flat().into_iter().filter_map(bar).min_by(|a, b| a.area().total_cmp(&b.area())).expect("a bar")
    }

    fn dismiss(&mut self, what: &str) {
        let (bar, at) = (self.bar_of(what), self.texts(what)[0]);
        self.click(pos2(bar.right() - 18.0, at.y));
        self.settle();
    }

    /// Line of the cursor of a terminal, at 100% zoom.
    fn cursor_line(&self, id: &str) -> Rect {
        let line = self.app.terminal(id).unwrap().with(|t| t.grid().cursor.point.line.0);
        let r = self.rect(id);
        let top = r.y + HEADER + PAD + f64::from(line) * 17.0;
        let min = self.app.doc.current().camera.to_screen(point(r.x + PAD, top));
        Rect::from_min_size(pos2(min.x as f32, min.y as f32), vec2((r.w - 2.0 * PAD) as f32, 17.0))
    }

    /// Moves the view so that the line of the cursor is there, in the middle of the window.
    fn put_cursor_line(&mut self, id: &str, y: f32) {
        self.app.doc.current_mut().camera = Camera::default();
        let line = self.cursor_line(id).center();
        let by = line - pos2(self.size.x / 2.0, y);
        self.app.doc.current_mut().camera.origin = point(by.x.into(), by.y.into());
        self.frame(vec![]);
        self.frame(vec![]);
    }
}

#[test]
fn three_errors_in_one_second_are_all_readable() {
    let mut ui = Ui::quiet();
    for e in ERRORS {
        ui.app.error(e);
        ui.later(Duration::from_millis(200));
    }
    let long = "a reason given by Windows, ".repeat(12);
    for wait in [0, 60, 600] {
        ui.later(Duration::from_secs(wait));
        ui.settle();
        let mut lines: Vec<f32> = ERRORS.iter().map(|e| ui.texts(e)[0].y).collect();
        lines.sort_by(f32::total_cmp);
        assert!(lines.windows(2).all(|w| w[1] - w[0] > 16.0), "{lines:?}");
    }
    assert_eq!(ui.at_rest(), Duration::MAX, "an error that stays asks for nothing");
    ui.dismiss(ERRORS[1]);
    assert_eq!(ui.app.notices(), [ERRORS[0], ERRORS[2]]);

    ui.size = vec2(640.0, 420.0);
    ui.app.error(&*long);
    ui.settle();
    let bar = ui.bar_of(&long);
    assert!(ui.window().contains_rect(bar), "{bar:?}");
}

#[test]
fn one_wake_up_takes_a_passing_notice_away() {
    let mut ui = Ui::quiet();
    ui.app.info("Template saved");
    let wait = ui.at_rest();
    assert!(wait > Duration::from_secs(4) && wait <= Duration::from_millis(5010), "{wait:?}");
    ui.later(wait);
    assert!(ui.app.notices().is_empty());
    assert_eq!(ui.at_rest(), Duration::MAX);
}

#[test]
fn a_passing_notice_after_a_long_rest_has_its_whole_time() {
    let mut ui = Ui::quiet();
    ui.app.error(ERRORS[0]);
    ui.settle();
    // Nothing was drawn for a minute.
    ui.app.info("Template saved");
    ui.later(Duration::from_secs(60));
    let left = ui.at_rest();
    assert_eq!(ui.texts("Template saved").len(), 1);
    assert!(left > Duration::from_secs(4), "{left:?}");
}

#[test]
fn a_passing_notice_waits_under_the_pointer() {
    let mut ui = Ui::quiet();
    ui.app.info("Template saved");
    ui.settle();
    ui.later(Duration::from_secs(3));
    ui.frame(vec![Event::PointerMoved(ui.texts("Template saved")[0])]);
    assert_eq!(ui.at_rest(), Duration::MAX, "nothing changes while the pointer is there");
    ui.later(Duration::from_secs(60));
    ui.settle();
    assert_eq!(ui.texts("Template saved").len(), 1);
    ui.frame(vec![Event::PointerMoved(AWAY)]);
    let left = ui.at_rest();
    assert!(left > Duration::from_millis(500) && left < Duration::from_secs(2), "{left:?}");
    ui.later(left);
    assert!(ui.app.notices().is_empty());
}

#[test]
fn identical_notices_are_one() {
    let mut ui = Ui::quiet();
    for e in [ERRORS[0], ERRORS[1], ERRORS[0], ERRORS[0]] {
        ui.app.error(e);
    }
    ui.settle();
    assert_eq!((ui.texts(ERRORS[0]).len(), ui.texts("3 times").len()), (1, 1));
    assert_eq!((ui.texts(ERRORS[1]).len(), ui.texts("times").len()), (1, 1));

    ui.app.info("Template saved");
    ui.settle();
    ui.later(Duration::from_secs(4));
    ui.app.info("Template saved");
    let left = ui.at_rest();
    assert!(left > Duration::from_secs(4), "it starts again: {left:?}");
}

#[test]
fn an_error_without_room_waits_and_a_passing_notice_does_not() {
    let mut ui = Ui::quiet();
    ui.app.info("Template saved");
    for e in ERRORS {
        ui.app.error(e);
    }
    ui.settle();
    assert_eq!(ui.app.notices(), ERRORS);
    ui.app.error("The fourth reason");
    ui.settle();
    assert_eq!((ui.texts(ERRORS[0]).len(), ui.texts("1 more").len()), (0, 1));
    ui.dismiss("The fourth reason");
    assert_eq!((ui.texts(ERRORS[0]).len(), ui.texts("1 more").len()), (1, 0));
    ui.frame(vec![Event::PointerMoved(AWAY)]);
    // What the user has just done is told even now.
    ui.app.info("Template saved");
    ui.settle();
    assert_eq!((ui.texts("Template saved").len(), ui.texts(ERRORS[0]).len()), (1, 0));
    ui.later(Duration::from_secs(6));
    ui.settle();
    assert!(ERRORS.iter().all(|e| ui.texts(e).len() == 1));
}

#[test]
fn a_notice_leaves_the_keyboard_to_the_terminal() {
    let mut ui = Ui::quiet();
    let id = ui.add("echo", &["echo", "E"], 100.0);
    ui.wait(&id, "echo E ready");
    ui.app.activate(Some(&id));
    ui.settle();
    ui.app.error(ERRORS[0]);
    ui.app.error(ERRORS[1]);
    ui.settle();
    assert!(ui.rings().is_empty());
    ui.text("before");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&id, "[E] before");
    ui.dismiss(ERRORS[0]);
    assert_eq!(ui.app.notices(), [ERRORS[1]], "Enter did not dismiss anything");
    ui.text("after");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&id, "[E] after");
}

#[test]
fn a_notice_never_covers_the_line_where_the_user_types() {
    let (mut ui, id) = Ui::typing();
    for e in ERRORS {
        ui.app.error(e);
    }
    for size in [vec2(1600.0, 1000.0), vec2(640.0, 420.0)] {
        ui.size = size;
        ui.settle();
        let mut y = 20.0;
        while y < size.y - 20.0 {
            ui.put_cursor_line(&id, y);
            let (bar, line) = (ui.bar_of(ERRORS[2]), ui.cursor_line(&id));
            assert!(!bar.intersects(line), "{size:?}: {bar:?} over {line:?}");
            y += 12.0;
        }
    }
}

#[test]
fn a_notice_that_made_room_for_the_cursor_stays_there() {
    let (mut ui, id) = Ui::typing();
    ui.app.error(ERRORS[0]);
    ui.put_cursor_line(&id, 500.0);
    let usual = ui.bar_of(ERRORS[0]);
    ui.put_cursor_line(&id, usual.center().y);
    let moved = ui.bar_of(ERRORS[0]);
    assert!(moved.bottom() < 500.0, "{moved:?}");
    ui.put_cursor_line(&id, 500.0);
    assert_eq!(ui.bar_of(ERRORS[0]), moved, "a cursor that comes and goes moves nothing");
    ui.dismiss(ERRORS[0]);
    ui.app.error(ERRORS[1]);
    ui.settle();
    assert_eq!(ui.bar_of(ERRORS[1]).bottom(), usual.bottom(), "the next one is at its usual place");
}

#[test]
fn a_failed_save_can_be_tried_again() {
    let mut ui = Ui::quiet();
    let file = ui.dir.join("settings.json");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    ui.app.trigger(Action::Minimap);
    ui.wait_text("Could not save settings.json");
    ui.settle();
    std::fs::remove_dir(&file).unwrap();
    ui.click_text("Try again");
    assert!(ui.app.notices().is_empty(), "{:?}", ui.app.notices());
    ui.until("the settings to be saved", |_| file.is_file());
}

/// Damaged workspaces with one good copy. Returns its path and what it holds.
fn damaged() -> (Ui, PathBuf, Vec<u8>) {
    let dir = Ui::folder();
    let good = persist::encode(&Document::default()).unwrap();
    let copy = dir.join("workspaces.bak1.json");
    std::fs::write(dir.join("workspaces.json"), "{ cut").unwrap();
    std::fs::write(&copy, &good).unwrap();
    (Ui::open(dir), copy, good)
}

/// As another program would.
fn hold(file: &Path) -> File {
    File::options().read(true).share_mode(0).open(file).unwrap()
}

impl Ui {
    /// The declined copy, under the name that no later save reuses.
    fn kept(&self) -> Option<Vec<u8>> {
        let mut files = std::fs::read_dir(&self.dir).unwrap().map(|f| f.unwrap().path());
        let kept = files.find(|f| {
            let name = f.file_name().unwrap().to_string_lossy();
            name.starts_with("workspaces.kept-") && name.ends_with(".json")
        });
        std::fs::read(kept?).ok()
    }
}

/// The copy is all that is left of the workspaces: a retry that saves only the window would let later
/// saves rotate it out.
#[test]
fn trying_again_keeps_the_copy_that_was_declined() {
    let (mut ui, copy, good) = damaged();
    let held = hold(&copy);
    ui.click_text("Start empty");
    ui.wait_text("Could not keep the copy of workspaces.json");
    drop(held);
    ui.click_text("Try again");
    ui.until_drawn("the copy to be kept", |ui| ui.kept().is_some());
    assert_eq!(ui.kept().unwrap(), good);
}

/// Both parts fail for the same reason, as on a full disk.
#[test]
fn each_part_that_was_not_saved_can_be_tried_again() {
    let (mut ui, copy, good) = damaged();
    let file = ui.dir.join("workspaces.json");
    let held = [hold(&copy), hold(&file)];
    ui.click_text("Start empty");
    ui.until_drawn("both failures", |ui| ui.texts("Try again").len() == 2);
    drop(held);
    while let Some(at) = ui.texts("Try again").first().copied() {
        ui.click(at);
        ui.settle();
    }
    ui.until_drawn("the copy to be kept", |ui| ui.kept().is_some());
    assert_eq!(ui.kept().unwrap(), good);
    let saved = persist::encode(&ui.app.doc).unwrap();
    ui.until("the workspaces to be saved", |_| std::fs::read(&file).is_ok_and(|b| b == saved));
}

/// Git writes a line for each file it cannot create.
#[test]
fn a_very_long_error_can_still_be_dismissed() {
    let (mut ui, id) = Ui::typing();
    let lines = "error: unable to create file: Filename too long\n".repeat(200);
    for size in [vec2(1366.0, 768.0), vec2(640.0, 420.0)] {
        ui.size = size;
        for long in [lines.clone(), "x".repeat(20_000)] {
            ui.app.error(&*long);
            ui.put_cursor_line(&id, size.y - 90.0);
            let (bar, line) = (ui.bar_of(&long), ui.cursor_line(&id));
            assert!(ui.window().contains_rect(bar), "{size:?}: {bar:?}");
            assert!(!bar.intersects(line), "{size:?}: {bar:?} over {line:?}");
            ui.frame(vec![Event::PointerMoved(bar.center())]);
            ui.later(Duration::from_secs(1));
            ui.settle();
            // Also what is larger than the window.
            let shown = ui
                .flat()
                .iter()
                .filter(|(_, s)| matches!(s, Shape::Text(t) if t.galley.text() == long))
                .count();
            assert_eq!(shown, 1, "the pointer opens nothing over the window");
            ui.dismiss(&long);
            assert!(ui.app.notices().is_empty());
        }
    }
}

/// With words selected, Ctrl+C would copy nothing and interrupt the active terminal.
#[test]
fn the_words_of_a_notice_cannot_be_selected() {
    let mut ui = Ui::quiet();
    ui.app.error(ERRORS[0]);
    ui.settle();
    let at = ui.texts(ERRORS[0])[0];
    ui.drag(at - vec2(40.0, 0.0), at + vec2(40.0, 0.0), PointerButton::Primary);
    assert!(!ui.ctx.plugin::<LabelSelectionState>().lock().has_selection());
}

#[test]
fn a_cursor_line_scrolled_out_of_view_moves_nothing() {
    let mut ui = Ui::quiet();
    let id = ui.add("flood", &["flood", "300", "hold"], 100.0);
    ui.wait(&id, "flood done");
    ui.app.activate(Some(&id));
    ui.app.error(ERRORS[0]);
    ui.put_cursor_line(&id, 400.0);
    let usual = ui.bar_of(ERRORS[0]);
    ui.app.terminal(&id).unwrap().scroll(10);
    ui.put_cursor_line(&id, usual.center().y - 10.0 * 17.0);
    // Windows may send a last empty line only now. The text in view stays, so the offset grows with it.
    assert!(ui.app.terminal(&id).unwrap().with(|t| t.grid().display_offset()) >= 10);
    assert_eq!(ui.bar_of(ERRORS[0]), usual);
}

#[test]
fn a_notice_that_moved_up_is_under_the_open_queue() {
    let (mut ui, id) = Ui::typing();
    ui.app.error(ERRORS[0]);
    ui.put_cursor_line(&id, 500.0);
    let usual = ui.bar_of(ERRORS[0]).center().y;
    ui.put_cursor_line(&id, usual);
    ui.app.trigger(Action::Queue);
    ui.settle();
    let (queue, bar) = (ui.bar_of("No session needs your attention"), ui.bar_of(ERRORS[0]));
    assert!(bar.bottom() < usual && !bar.intersects(queue), "{bar:?} over {queue:?}");
}

/// As in a low window under a long queue.
#[test]
fn a_notice_without_a_good_place_stays_in_the_window() {
    let (mut ui, id) = Ui::typing();
    ui.app.error(ERRORS[0]);
    ui.put_cursor_line(&id, 500.0);
    let from_bottom = ui.size.y - ui.bar_of(ERRORS[0]).center().y;
    ui.put_cursor_line(&id, ui.size.y - from_bottom);
    ui.app.trigger(Action::Queue);
    ui.settle();
    // Too low for the place under the queue, and the cursor is in the other one.
    ui.size.y = ui.bar_of(ERRORS[0]).bottom() - 5.0;
    ui.put_cursor_line(&id, ui.size.y - from_bottom);
    let bar = ui.bar_of(ERRORS[0]);
    assert!(ui.window().contains_rect(bar), "{bar:?}");
}

#[test]
fn a_worktree_made_in_the_background_offers_its_folder() {
    let mut ui = Ui::quiet();
    let dir = ui.repository();
    let id = ui.stopped("one", &dir);
    ui.show_worktrees(&id);
    ui.text("feat/later");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.key(Key::Escape, Modifiers::NONE);
    assert!(!ui.app.dialog_open());
    ui.wait_text("Worktree created at");
    ui.settle();
    // Not pressed: it opens a window of Windows.
    assert_eq!(ui.texts("Open folder").len(), 1);
}

impl Ui {
    /// Two running terminals, two workspaces and two templates.
    fn with_much_to_lose() -> (Self, [String; 2]) {
        let mut ui = Self::quiet();
        let ids = [ui.add("Dev server", &["raw"], 100.0), ui.add("Tests", &["raw"], 600.0)];
        ids.iter().for_each(|id| ui.wait(id, "raw ready"));
        ui.app.doc.templates =
            ["Morning", "Evening"].map(|n| Template::capture(n, ui.app.doc.current())).to_vec();
        ui.app.doc.workspaces.push(Workspace::new("Second"));
        (ui, ids)
    }

    fn ask_to_delete_template(&mut self, name: &str) {
        self.click_text("Personal");
        self.click_text("Templates");
        // The name is in the list at the left and above what the template holds.
        let row = self.texts(name).into_iter().min_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        self.click(row);
        self.settle();
        self.key(Key::Delete, Modifiers::NONE);
        self.settle();
    }

    fn templates(&self) -> Vec<&str> {
        self.app.doc.templates.iter().map(|t| t.name.as_str()).collect()
    }
}

#[test]
fn every_question_names_its_object_and_enter_loses_nothing() {
    let (mut ui, ids) = Ui::with_much_to_lose();
    for (title, consequence) in [
        ("Close Dev server?", "Its process is still running."),
        ("Close 2 terminals?", "Their processes are still running."),
        ("End all processes of Dev server?", "Unsaved work in it is lost."),
        ("Delete workspace Personal?", "Files and conversations are not touched."),
        ("Delete template Morning?", "Workspaces made from it stay."),
        ("Quit Orbit?", "Your layout is saved"),
    ] {
        match title.split(' ').next().unwrap() {
            "Close" => {
                ui.app.select(if title.contains('2') { ids.to_vec() } else { vec![ids[0].clone()] });
                ui.show(Action::CloseTerminal);
            }
            "End" => {
                ui.menu_at(ui.at(&ids[0], 0.5, 0.6));
                ui.click_text("End all its processes");
            }
            "Quit" => ui.close_window(),
            _ if title.contains("template") => ui.ask_to_delete_template("Morning"),
            _ => {
                ui.click_text("Personal");
                ui.click_text("Delete workspace");
            }
        }
        assert_eq!((ui.texts(title).len(), ui.texts(consequence).len()), (1, 1), "{title}");
        assert!(ui.rings().len() == 1 && ui.rings()[0].contains(ui.texts("Cancel")[0]), "{title}");
        ui.key(Key::Enter, Modifiers::NONE);
        if title.contains("template") {
            assert!(ui.app.dialog_open(), "back to the list");
            ui.key(Key::Escape, Modifiers::NONE);
        }
        assert!(!ui.app.dialog_open(), "{title}");
        assert_eq!((ui.app.doc.workspaces.len(), ui.templates().len()), (2, 2), "{title}");
        assert!(ids.iter().all(|id| ui.app.terminal(id).unwrap().pty().is_running()), "{title}");
    }
}

#[test]
fn a_question_about_several_terminals_counts_those_that_run() {
    let (mut ui, ids) = Ui::with_much_to_lose();
    let dir = ui.dir.clone();
    let stopped = ui.stopped("Old", &dir);
    for (ids, running) in [
        (vec![ids[0].clone(), stopped.clone()], "One of them is still running. Orbit asks it to exit"),
        ([&ids[..], &[stopped]].concat(), "2 of them are still running. Orbit asks them to exit"),
    ] {
        ui.app.select(ids);
        ui.show(Action::CloseTerminal);
        assert_eq!(ui.texts(running).len(), 1, "{running}");
        ui.key(Key::Escape, Modifiers::NONE);
    }
    ui.app.select(ids.to_vec());
    ui.show(Action::CloseTerminal);
    assert_eq!(ui.texts("Their processes are still running").len(), 1);
    ids.iter().for_each(|id| ui.app.terminal(id).unwrap().pty().kill_tree());
    ui.until_drawn("both to end", |ui| ui.texts("still running").is_empty());
    assert_eq!(ui.texts("Close 2 terminals?").len(), 1);
}

#[test]
fn a_template_goes_only_after_the_answer() {
    let (mut ui, _) = Ui::with_much_to_lose();
    ui.ask_to_delete_template("Morning");
    assert_eq!(ui.templates(), ["Morning", "Evening"]);
    ui.tab_to("Delete");
    ui.key(Key::Enter, Modifiers::NONE);
    assert_eq!(ui.templates(), ["Evening"]);
    assert!(ui.app.dialog_open(), "back to the list");
}

/// Draws it alone in a window. Returns whether its button was pressed, its texts and how long the
/// window may rest.
fn draw(ctx: &egui::Context, events: Vec<Event>, blank: Blank<'_>) -> (bool, Vec<(String, Pos2)>, Duration) {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
        events,
        ..Default::default()
    };
    let (mut pressed, mut blank) = (false, Some(blank));
    let mut out = ctx.run_ui(input, |ui| pressed |= blank.take().is_some_and(|b| b.show(ui)));
    out.textures_delta.clear();
    let mut texts = Vec::new();
    for c in &out.shapes {
        if let Shape::Text(t) = &c.shape {
            texts.push((t.galley.text().to_owned(), c.shape.visual_bounding_rect().center()));
        }
    }
    (pressed, texts, out.viewport_output[&egui::ViewportId::ROOT].repaint_delay)
}

fn bare() -> egui::Context {
    let ctx = egui::Context::default();
    ctx.set_fonts(theme::fonts(None));
    theme::apply(&ctx);
    ctx
}

#[test]
fn a_panel_without_content_says_why_and_rests() {
    for (blank, words) in [
        (Blank::empty as fn(&'static str) -> Blank<'static>, "No session needs your attention"),
        (Blank::loading, "Reading worktrees"),
        (Blank::error, "Git did not answer"),
        (Blank::unavailable, "This computer has no GPU counters"),
    ] {
        let ctx = bare();
        let mut last = draw(&ctx, vec![], blank(words));
        for _ in 0..5 {
            last = draw(&ctx, vec![], blank(words));
        }
        let (_, texts, rest) = last;
        assert_eq!(texts.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), [words]);
        assert_eq!(rest, Duration::MAX, "{words}: nothing moves");
    }
}

#[test]
fn a_panel_that_failed_can_offer_one_thing_to_do() {
    let ctx = bare();
    let blank = || Blank::error("Git did not answer").button("Try again");
    draw(&ctx, vec![], blank());
    let (_, texts, _) = draw(&ctx, vec![], blank());
    let at = texts.iter().find(|t| t.0 == "Try again").expect("the button").1;
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let steps = [vec![Event::PointerMoved(at)], vec![button(true)], vec![button(false)], vec![]];
    assert_eq!(steps.map(|events| draw(&ctx, events, blank()).0), [false, false, true, false]);
}
