//! Controls of dialogs, menus and bars: states, keyboard, movement.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::epaint::Shape;
use eframe::egui::{Event, Key, Modifiers, Pos2, Rect, pos2, vec2};
use orbit::geometry;
use orbit::model::{Kind, Workspace};
use orbit::settings::Action;
use orbit::theme;

use super::{CTRL, Ui, press, tool};

const EMPTY: Pos2 = pos2(1300.0, 700.0);

/// Durations of what egui animates by itself: menus, dialogs, controls and scrolling.
fn durations(ui: &Ui) -> (f32, f32) {
    let style = ui.ctx.global_style();
    (style.animation_time, style.scroll_animation.duration.max)
}

impl Ui {
    /// Goes once around with Tab and checks the ring of every control. Returns how many there are.
    fn tab_through(&mut self, place: &str) -> usize {
        let mut seen = Vec::new();
        loop {
            self.key(Key::Tab, Modifiers::NONE);
            self.frame(vec![]);
            let Some((id, control, rings)) = self.focus() else { panic!("{place}: Tab reaches nothing") };
            let n = seen.len();
            assert_eq!(rings.len(), 1, "{place}: rings of control {n} at {control:?}");
            let off = (rings[0].min - control.min)
                .abs()
                .max_elem()
                .max((rings[0].max - control.max).abs().max_elem());
            assert!(off < 1.0, "{place}: ring {:?} of control {n} at {control:?}", rings[0]);
            if seen.contains(&id) {
                return n;
            }
            seen.push(id);
            assert!(n < 120, "{place}: Tab never comes back");
        }
    }

    /// Rests the pointer there until a tooltip had time to appear.
    fn rest_at(&mut self, at: Pos2) {
        // After a click egui waits for a movement that is not part of it.
        self.clock -= Duration::from_millis(110);
        self.frame(vec![Event::PointerMoved(EMPTY)]);
        self.frame(vec![Event::PointerMoved(at)]);
        self.settle();
        self.clock -= Duration::from_millis(450);
        self.settle();
    }

    /// Texts of which only a part of the height is in view.
    fn cut_texts(&self) -> Vec<String> {
        let cut = |(clip, s): (Rect, &Shape)| {
            let Shape::Text(t) = s else { return None };
            let r = s.visual_bounding_rect();
            let shown = r.intersect(clip).height();
            (shown > 1.0 && shown < r.height() - 1.0).then(|| t.galley.text().to_owned())
        };
        self.flat().into_iter().filter_map(cut).collect()
    }

    /// A terminal that was not started, in this folder.
    pub(super) fn stopped(&mut self, name: &str, dir: &Path) -> String {
        let rect = geometry::Rect::new(100.0, 100.0, 400.0, 260.0);
        self.place(name, Kind::PowerShell, Some(dir.to_owned()), rect)
    }

    /// Opens the worktrees of the repository of a session, from its menu.
    pub(super) fn show_worktrees(&mut self, id: &str) {
        // The header names the project and the branch once Git was read.
        self.wait_text("storefront ·");
        self.menu_at(self.at(id, 0.5, 0.6));
        self.frame(vec![Event::PointerMoved(self.texts("Folder")[0])]);
        self.settle();
        self.click_text("Git worktrees");
        // The list arrives later and moves what is below it.
        self.wait_text("Open here");
        self.settle();
    }

    pub(super) fn repository(&self) -> PathBuf {
        let dir = self.dir.join("storefront");
        std::fs::create_dir(&dir).unwrap();
        let git = |args: &[&str]| {
            let who = ["-c", "user.name=test", "-c", "user.email=test@example.com"];
            let done = std::process::Command::new("git").current_dir(&dir).args(who).args(args).status();
            assert!(done.unwrap().success(), "{args:?}");
        };
        git(&["init", "-q"]);
        // A branch needs a commit to start from.
        git(&["commit", "-q", "--allow-empty", "-m", "start"]);
        dir
    }

    fn sessions(&self) -> usize {
        self.app.doc.current().sessions.len()
    }

    /// Texts in view and their places.
    fn page(&self) -> Vec<(String, i32, i32)> {
        let text = |(clip, s): (Rect, &Shape)| {
            let Shape::Text(t) = s else { return None };
            let at = s.visual_bounding_rect().center();
            clip.contains(at).then(|| (t.galley.text().to_owned(), at.x.round() as i32, at.y.round() as i32))
        };
        self.flat().into_iter().filter_map(text).collect()
    }
}

#[test]
fn no_transition_runs_when_windows_animations_are_off() {
    let mut ui = Ui::new();
    ui.app.settings.reduced_motion = false;
    ui.settle();
    assert_eq!(durations(&ui).0, theme::motion::PANEL, "Windows allows them");

    let id = ui.add("far", &["idle"], 4000.0);
    ui.app.animations = || false;
    ui.refocus();
    assert_eq!(durations(&ui), (0.0, 0.0));
    let before = ui.app.doc.current().camera;
    ui.app.focus_session(&id);
    ui.frame(vec![]);
    let after = ui.app.doc.current().camera;
    assert_ne!(before, after);
    std::thread::sleep(Duration::from_millis(100));
    ui.settle();
    assert_eq!(ui.app.doc.current().camera, after, "the camera arrives at once");
    assert!(!ui.app.settings.reduced_motion, "the choice of the user is not changed");

    ui.app.animations = || true;
    ui.refocus();
    assert_eq!(durations(&ui).0, theme::motion::PANEL, "allowed again");
}

#[test]
fn the_switch_reduces_motion_whatever_windows_says() {
    let mut ui = Ui::new();
    assert!(ui.app.settings.reduced_motion);
    assert_eq!(durations(&ui), (0.0, 0.0));

    ui.app.settings.reduced_motion = false;
    ui.app.animations = || false;
    ui.refocus();
    ui.app.trigger(Action::Settings);
    ui.click_text("Reduce motion");
    assert!(!ui.app.settings.reduced_motion, "Windows already decided, so the switch is disabled");
    ui.rest_at(ui.texts("Reduce motion")[0]);
    assert_eq!(ui.texts("Windows animations are off").len(), 1);
}

#[test]
fn tab_shows_a_ring_on_every_control_of_the_window() {
    let mut ui = Ui::new();
    let id = ui.stopped("one", Path::new(r"C:\"));
    ui.app.select(vec![id]);
    ui.settle();
    assert!(ui.rings().is_empty(), "nothing has the keyboard yet");
    assert!(ui.tab_through("bars") >= 12);
}

#[test]
fn tab_shows_a_ring_on_every_control_of_dialogs() {
    let mut ui = Ui::new();
    // Low enough to scroll the settings.
    ui.size = vec2(960.0, 600.0);
    let id = ui.stopped("one", Path::new(r"C:\"));
    ui.settle();
    ui.show(Action::Settings);
    for (page, least) in
        [("General", 14), ("Terminal", 13), ("Attention", 8), ("Shortcuts", 25), ("Diagnostics", 6)]
    {
        ui.click_text(page);
        let found = ui.tab_through(page);
        assert!(found >= least, "{page}: {found}");
    }
    ui.key(Key::Escape, Modifiers::NONE);

    ui.show(Action::NewTerminal);
    ui.click_text("More options");
    let found = ui.tab_through("new terminal");
    assert!(found >= 12, "{found}");
    ui.key(Key::Escape, Modifiers::NONE);

    ui.app.select(vec![id]);
    ui.show(Action::Rename);
    assert_eq!(ui.tab_through("rename"), 3);
    ui.key(Key::Escape, Modifiers::NONE);

    ui.show(Action::Palette);
    assert!(ui.tab_through("palette") > 20);
}

#[test]
fn tab_shows_a_ring_on_every_entry_of_a_menu() {
    let mut ui = Ui::new();
    ui.menu_at(EMPTY);
    // Then come the controls of the window.
    assert!(ui.tab_through("menu") > 5);
    for entry in ["New terminal", "Fit all", "Arrange all", "Undo", "Redo"] {
        ui.tab_to(entry);
    }
}

#[test]
fn a_terminal_that_gets_the_keyboard_takes_the_ring_away() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.activate(None);
    ui.key(Key::Tab, Modifiers::NONE);
    assert_eq!(ui.rings().len(), 1);
    ui.app.activate(Some(&id));
    ui.settle();
    assert!(ui.rings().is_empty(), "two signs for one keyboard");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&id, "<0d>");
    assert!(!ui.app.dialog_open());
}

#[test]
fn enter_presses_the_main_button_or_the_one_with_the_ring() {
    let mut ui = Ui::new();
    let id = ui.stopped("one", Path::new(r"C:\"));
    let name = |ui: &Ui| ui.app.doc.current().session(&id).unwrap().name.clone();
    ui.app.select(vec![id.clone()]);

    ui.show(Action::Rename);
    ui.key(Key::A, CTRL);
    ui.key(Key::Backspace, Modifiers::NONE);
    ui.key(Key::Enter, Modifiers::NONE);
    assert!(ui.app.dialog_open(), "a name is required");
    ui.text("two");
    ui.key(Key::Enter, Modifiers::NONE);
    assert!(!ui.app.dialog_open() && name(&ui) == "two", "the field kept the keyboard");

    ui.show(Action::Rename);
    ui.text(" three");
    ui.tab_to("Cancel");
    ui.key(Key::Enter, Modifiers::NONE);
    assert!(!ui.app.dialog_open() && name(&ui) == "two", "Cancel had the ring");

    ui.show(Action::NewTerminal);
    ui.tab_to("Cancel");
    ui.key(Key::Enter, Modifiers::NONE);
    assert!(!ui.app.dialog_open());
    assert_eq!(ui.app.doc.current().sessions.len(), 1, "Cancel creates nothing");

    ui.show(Action::Settings);
    ui.key(Key::Enter, Modifiers::NONE);
    assert!(!ui.app.dialog_open(), "Done");
}

#[test]
fn enter_held_down_does_not_answer_the_next_question() {
    let mut ui = Ui::new();
    let id = ui.stopped("one", Path::new(r"C:\"));
    let running = ui.add("raw", &["raw"], 600.0);
    ui.wait(&running, "raw ready");
    for action in
        [Action::NewTerminal, Action::Rename, Action::Settings, Action::Palette, Action::CloseTerminal]
    {
        let id = if action == Action::CloseTerminal { &running } else { &id };
        // Without a selection Enter does nothing on the canvas.
        ui.app.select(vec![]);
        ui.frame(vec![press(Key::Enter, true, Modifiers::NONE)]);
        assert!(!ui.app.dialog_open());
        ui.app.select(vec![id.clone()]);
        ui.show(action);
        ui.frame(vec![press(Key::Enter, true, Modifiers::NONE)]);
        ui.frame(vec![press(Key::Enter, true, Modifiers::NONE)]);
        ui.settle();
        assert!(ui.app.dialog_open(), "{action:?}");
        ui.frame(vec![press(Key::Enter, false, Modifiers::NONE)]);
        ui.key(Key::Escape, Modifiers::NONE);
    }
}

#[test]
fn enter_gives_the_safe_answer_when_something_could_be_lost() {
    let mut ui = Ui::new();
    let id = ui.add("echo", &["echo", "E"], 100.0);
    ui.wait(&id, "echo E ready");
    ui.app.select(vec![id.clone()]);
    ui.show(Action::CloseTerminal);
    assert_eq!(ui.rings().len(), 1, "the answer of Enter is shown");
    ui.key(Key::Enter, Modifiers::NONE);
    assert!(!ui.app.dialog_open() && ui.app.doc.current().sessions.len() == 1);

    ui.click(ui.at(&id, 0.5, 0.6));
    ui.app.test_clipboard = Some("first\nsecond\n".into());
    ui.show(Action::Paste);
    assert_eq!(ui.rings().len(), 1);
    ui.key(Key::Enter, Modifiers::NONE);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!ui.app.dialog_open() && !ui.screen(&id).contains("first"));

    ui.show(Action::Paste);
    ui.tab_to("Paste");
    ui.key(Key::Enter, Modifiers::NONE);
    assert!(!ui.app.dialog_open());
    ui.wait(&id, "[E] first");
}

#[test]
fn escape_leaves_every_dialog_whatever_has_the_keyboard() {
    let mut ui = Ui::new();
    let id = ui.stopped("one", Path::new(r"C:\"));
    ui.app.select(vec![id]);
    for action in [Action::NewTerminal, Action::Rename, Action::Settings, Action::Palette] {
        for tabs in 0..3 {
            ui.show(action);
            (0..tabs).for_each(|_| ui.key(Key::Tab, Modifiers::NONE));
            ui.key(Key::Escape, Modifiers::NONE);
            assert!(!ui.app.dialog_open(), "{action:?} after {tabs}");
        }
    }
    let running = ui.add("echo", &["echo", "E"], 600.0);
    ui.wait(&running, "echo E ready");
    ui.app.test_clipboard = Some("first\nsecond\n".into());
    for tabs in 0..3 {
        for question in ["close", "end", "paste", "delete"] {
            ui.app.activate(Some(&running));
            match question {
                "close" => ui.show(Action::CloseTerminal),
                "paste" => ui.show(Action::Paste),
                "end" => {
                    ui.menu_at(ui.at(&running, 0.5, 0.6));
                    ui.click_text("End all its processes");
                }
                _ => {
                    if ui.app.doc.workspaces.len() == 1 {
                        ui.app.doc.workspaces.push(Workspace::new("Second"));
                    }
                    ui.click_text("Personal");
                    ui.click_text("Delete workspace");
                }
            }
            assert!(ui.app.dialog_open(), "{question}");
            (0..tabs).for_each(|_| ui.key(Key::Tab, Modifiers::NONE));
            ui.key(Key::Escape, Modifiers::NONE);
            assert!(!ui.app.dialog_open(), "{question} after {tabs}");
        }
    }
    assert_eq!((ui.app.doc.workspaces.len(), ui.sessions()), (2, 2));
    assert!(ui.app.terminal(&running).unwrap().pty().is_running() && !ui.screen(&running).contains("first"));

    // A list that is open inside the dialog closes first.
    ui.show(Action::Settings);
    ui.click_text("Terminal");
    ui.click_text("Cascadia Mono");
    assert!(ui.texts("Consolas").len() == 1);
    ui.key(Key::Escape, Modifiers::NONE);
    ui.settle();
    assert!(ui.app.dialog_open() && ui.texts("Consolas").is_empty());
    ui.key(Key::Escape, Modifiers::NONE);
    assert!(!ui.app.dialog_open());
}

#[test]
fn a_disabled_control_says_why() {
    let mut ui = Ui::new();
    let dir = ui.repository();
    let id = ui.stopped("one", &dir);
    ui.app.select(vec![id.clone()]);
    ui.show(Action::Rename);
    ui.key(Key::A, CTRL);
    ui.key(Key::Backspace, Modifiers::NONE);
    ui.rest_at(ui.texts("Save")[0]);
    assert_eq!(ui.texts("Enter a name").len(), 1);
    ui.key(Key::Escape, Modifiers::NONE);

    // Last but one of the bar with the workspace.
    ui.rest_at(ui.bar("identity").right_center() - vec2(50.0, 0.0));
    assert_eq!(ui.texts("There is no earlier view").len(), 1);

    ui.show_worktrees(&id);
    ui.rest_at(ui.texts("Create")[0]);
    assert_eq!(ui.texts("Enter the name of a new branch").len(), 1);
    ui.key(Key::Enter, Modifiers::NONE);
    assert!(ui.app.dialog_open() && ui.texts("Creating").is_empty());
}

#[test]
fn an_open_panel_asks_for_no_frames_while_nothing_happens() {
    let mut ui = Ui::new();
    // The load of the computer changes by itself.
    ui.app.settings.blocks.load.show_load = false;
    let id = ui.stopped("one", Path::new(r"C:\"));
    ui.app.select(vec![id]);
    // Saving waits a moment, a tooltip too. After that nothing may ask for a frame.
    let idle = |ui: &mut Ui, what: &str| {
        let end = Instant::now() + Duration::from_secs(4);
        ui.settle();
        while ui.next_frame != Duration::MAX {
            assert!(Instant::now() < end, "{what}: next frame in {:?}", ui.next_frame);
            std::thread::sleep(ui.next_frame.min(Duration::from_millis(50)));
            ui.frame(vec![]);
        }
    };
    for (action, control) in [
        (Action::NewTerminal, "PowerShell"),
        (Action::Rename, "Save"),
        (Action::Palette, "New terminal"),
        (Action::Compose, "PowerShell"),
        (Action::Settings, "Show the dot grid"),
    ] {
        ui.show(action);
        idle(&mut ui, control);
        ui.frame(vec![Event::PointerMoved(ui.texts(control)[0])]);
        idle(&mut ui, control);
        ui.key(Key::Escape, Modifiers::NONE);
    }
}

#[test]
fn the_field_of_the_palette_is_as_wide_as_its_rows() {
    let mut ui = Ui::new();
    ui.show(Action::Palette);
    let (_, field, _) = ui.focus().unwrap();
    let row = ui.flat().into_iter().find_map(|(_, s)| match s {
        Shape::Rect(r) if r.fill == theme::HOVER && r.rect.width() > 300.0 => Some(r.rect),
        _ => None,
    });
    let row = row.expect("the first row is selected");
    assert!(
        (field.left() - row.left()).abs() < 0.6 && (field.right() - row.right()).abs() < 0.6,
        "{field:?} {row:?}"
    );
}

#[test]
fn lists_show_whole_rows_wherever_they_are_scrolled() {
    let mut ui = Ui::new();
    ui.size = vec2(853.0, 480.0);
    ui.settle();
    let middle = pos2(426.0, 220.0);
    for page in ["General", "Terminal", "Attention", "Shortcuts"] {
        ui.show(Action::Settings);
        ui.click_text(page);
        for step in 0..12 {
            assert_eq!(ui.cut_texts(), Vec::<String>::new(), "{page}, step {step}");
            ui.wheel(middle, -0.7, Modifiers::NONE);
            ui.settle();
        }
        ui.key(Key::Escape, Modifiers::NONE);
    }
    ui.show(Action::Settings);
    ui.wheel(middle, -60.0, Modifiers::NONE);
    ui.settle();
    assert_eq!(ui.texts("Orbit adds its own hooks").len(), 1, "the end can be reached");
    ui.key(Key::Escape, Modifiers::NONE);

    ui.show(Action::Palette);
    for step in 0..12 {
        assert_eq!(ui.cut_texts(), Vec::<String>::new(), "palette, step {step}");
        ui.wheel(middle, -0.7, Modifiers::NONE);
        ui.settle();
    }
}

#[test]
fn a_long_folder_shows_its_end_until_it_is_edited() {
    let mut ui = Ui::new();
    let dir = Path::new(r"C:\Users\someone\Documents\Projects\Customers\Northwind\storefront");
    ui.stopped("one", dir);
    ui.show(Action::NewTerminal);
    let shown = |ui: &Ui| ui.texts("…").len();
    assert_eq!(shown(&ui), 1);
    ui.rest_at(ui.texts("…")[0]);
    let whole = dir.display().to_string();
    assert!(ui.texts(&whole).len() > 1, "the whole path is in the tooltip");
    ui.click(ui.texts("…")[0]);
    ui.settle();
    assert_eq!(shown(&ui), 0, "the text itself");
    ui.key(Key::End, Modifiers::NONE);
    ui.text("2");
    ui.settle();
    assert!(!ui.texts(&format!("{whole}2")).is_empty());
}

#[test]
fn a_short_list_takes_only_the_room_it_needs() {
    let mut ui = Ui::new();
    let dir = ui.repository();
    let id = ui.stopped("one", &dir);
    ui.show_worktrees(&id);
    let gap = ui.texts("New worktree")[0].y - ui.texts("Open here")[0].y;
    assert!(gap < 60.0, "{gap}");
}

#[test]
fn a_dialog_takes_the_keyboard_from_the_button_that_opened_it() {
    let mut ui = Ui::new();
    let reaches = |ui: &mut Ui| {
        for n in 1..12 {
            // Escape takes the keyboard from the control, so Tab starts again.
            for _ in 0..n {
                ui.key(Key::Tab, Modifiers::NONE);
            }
            ui.key(Key::Enter, Modifiers::NONE);
            ui.settle();
            if ui.texts("Zoom speed").len() == 1 {
                return true;
            }
            ui.key(Key::Escape, Modifiers::NONE);
            ui.settle();
        }
        false
    };
    assert!(reaches(&mut ui), "no button opens the settings");
    assert!(ui.rings().is_empty(), "the button behind the dialog keeps the ring");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    assert!(!ui.app.dialog_open(), "Done");
}

#[test]
fn the_key_that_starts_changing_a_shortcut_is_not_the_new_shortcut() {
    let mut ui = Ui::new();
    ui.show(Action::Settings);
    ui.click_text("Shortcuts");
    ui.tab_to("Ctrl+Shift+N");
    ui.frame(vec![press(Key::Enter, true, Modifiers::NONE)]);
    ui.frame(vec![press(Key::Enter, true, Modifiers::NONE)]);
    ui.settle();
    assert_eq!(ui.texts("Press keys").len(), 1);
    assert!(ui.app.settings.shortcuts.is_empty(), "{:?}", ui.app.settings.shortcuts);
}

#[test]
fn canvas_keys_wait_while_a_control_of_the_window_has_the_ring() {
    let mut ui = Ui::new();
    let id = ui.stopped("one", Path::new(r"C:\"));
    ui.app.select(vec![id.clone()]);
    ui.key(Key::Tab, Modifiers::NONE);
    assert_eq!(ui.rings().len(), 1);
    ui.key(Key::F2, Modifiers::NONE);
    assert!(!ui.app.dialog_open(), "F2 renames on the canvas");
    // A click on the canvas takes the ring away and gives the keys back.
    ui.click(EMPTY);
    ui.settle();
    assert!(ui.rings().is_empty());
    ui.app.select(vec![id]);
    ui.key(Key::F2, Modifiers::NONE);
    assert!(ui.app.dialog_open());
}

#[test]
fn a_dialog_gives_back_the_room_it_no_longer_needs() {
    let mut ui = Ui::new();
    ui.show(Action::NewTerminal);
    let small = ui.texts("Cancel")[0];
    ui.click_text("More options");
    assert!(ui.texts("Cancel")[0].y > small.y + 20.0);
    ui.click_text("Fewer options");
    assert!((ui.texts("Cancel")[0].y - small.y).abs() < 1.0, "{:?} {small:?}", ui.texts("Cancel"));
    ui.key(Key::Escape, Modifiers::NONE);

    // A window that gets lower keeps the whole dialog in view.
    ui.show(Action::Settings);
    ui.size = vec2(853.0, 480.0);
    ui.settle();
    assert_eq!((ui.texts("Settings").len(), ui.texts("Done").len()), (1, 1));
}

#[test]
fn the_tabs_of_the_settings_stay_under_the_pointer() {
    let mut ui = Ui::new();
    ui.show(Action::Settings);
    let first = ui.texts("Attention")[0];
    for page in ["Terminal", "Attention", "Shortcuts", "General"] {
        ui.click_text(page);
        assert!(ui.texts("Attention")[0].distance(first) < 1.0, "{page}");
    }
}

#[test]
fn enter_creates_no_worktree_before_the_repository_is_trusted() {
    let mut ui = Ui::new();
    let dir = ui.repository();
    // A checkout would run this program.
    let config = dir.join(".git/config");
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, format!("{text}[filter \"x\"]\n\tsmudge = orbit-no-such-program\n")).unwrap();
    let id = ui.stopped("one", &dir);
    ui.show_worktrees(&id);
    ui.text("feat/new");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    assert!(ui.app.dialog_open() && ui.texts("Creating").is_empty());
    ui.rest_at(ui.texts("Create")[0]);
    assert_eq!(ui.texts("Say first that you trust this repository").len(), 1);
    // The field has the keyboard again, and still what was typed.
    ui.text("er");
    assert_eq!(ui.texts("feat/newer").len(), 1);
}

#[test]
fn a_list_gets_its_height_back_when_it_has_more_rows_again() {
    let mut ui = Ui::new();
    ui.show(Action::Palette);
    ui.settle();
    let all = ui.page();
    assert!(all.iter().any(|t| t.2 > 300), "{all:?}");
    ui.text("zzzz");
    ui.settle();
    assert_eq!(ui.texts("Nothing matches").len(), 1);
    for _ in 0..4 {
        ui.key(Key::Backspace, Modifiers::NONE);
    }
    ui.settle();
    assert_eq!(ui.page(), all);
}

#[test]
fn the_field_of_a_dialog_opened_from_a_menu_has_the_keyboard() {
    let mut ui = Ui::new();
    ui.click_text("Personal");
    ui.click_text("New workspace");
    ui.text("Second");
    ui.key(Key::Enter, Modifiers::NONE);
    assert!(!ui.app.dialog_open());
    assert_eq!(ui.app.doc.current().name, "Second");
}

#[test]
fn tab_shows_a_ring_where_a_plain_list_would_scroll_it_away() {
    let mut ui = Ui::new();
    let dir = ui.repository();
    let id = ui.stopped("one", &dir);
    ui.app.settings.favorites = (0..24).map(|i| format!(r"C:\projects\favorite-{i:02}").into()).collect();
    ui.show(Action::NewTerminal);
    let found = ui.tab_through("favorites");
    assert!(found >= 24 + 8, "{found}");
    ui.key(Key::Escape, Modifiers::NONE);

    ui.show_worktrees(&id);
    assert_eq!(ui.tab_through("worktrees"), 3, "Open here, the field and Close");
}

#[test]
fn tab_shows_a_ring_on_every_control_of_the_find_bar_and_the_queue() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.trigger(Action::Queue);
    ui.app.trigger(Action::FindInTerminal);
    ui.settle();
    let found = ui.tab_through("find");
    assert!(found >= 14, "{found}");
    assert!(!ui.screen(&id).contains("<09>"), "Tab reached the terminal");
}

#[test]
fn arrows_after_tab_give_the_field_of_the_palette_the_keyboard_back() {
    let mut ui = Ui::new();
    ui.show(Action::Palette);
    let field = ui.focus().unwrap().1;
    for (tabs, arrow) in [(1, Key::ArrowDown), (2, Key::ArrowDown), (2, Key::ArrowUp)] {
        (0..tabs).for_each(|_| ui.key(Key::Tab, Modifiers::NONE));
        assert!(ui.focus().unwrap().1 != field, "Tab goes to the rows");
        ui.key(arrow, Modifiers::NONE);
        assert_eq!(ui.focus().unwrap().1, field, "{arrow:?} after {tabs}");
    }
    ui.text("new terminal");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    assert_eq!(ui.texts("Cancel").len(), 1, "what was typed is chosen");
}

#[test]
fn enter_on_an_entry_closes_its_menu() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.menu_at(ui.at(&id, 0.5, 0.6));
    ui.tab_to("Duplicate");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    assert!(ui.texts("Duplicate").is_empty());
    assert_eq!(ui.sessions(), 2);
    let copy = ui.app.doc.current().sessions[1].id.clone();
    ui.wait(&copy, "raw ready");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&copy, "<0d>");
    assert_eq!(ui.sessions(), 2, "the entry does not keep the keyboard");

    ui.app.activate(None);
    ui.menu_at(EMPTY);
    ui.tab_to("Arrange all");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    ui.tab_to("Column");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    assert!(ui.texts("Column").is_empty() && ui.texts("Fit all").is_empty(), "the menu around it too");
}

#[test]
fn a_list_chosen_from_with_the_keyboard_gives_it_back_to_its_button() {
    let mut ui = Ui::new();
    ui.show(Action::Settings);
    ui.click_text("Terminal");
    ui.tab_to("Cascadia Mono");
    let button = ui.focus().unwrap().1;
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    ui.tab_to("Consolas");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    assert_eq!(ui.app.settings.font_family.as_deref(), Some("Consolas"));
    assert!(ui.texts("Cascadia Code").is_empty(), "the list is closed");
    let (_, focused, rings) = ui.focus().expect("the button has the keyboard");
    assert!(focused == button && rings.len() == 1, "{focused:?} {button:?}");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    assert!(ui.app.dialog_open() && ui.texts("Cascadia Code").len() == 1, "opens it again");
}

#[test]
fn enter_does_not_answer_a_dialog_under_an_open_list() {
    let mut ui = Ui::new();
    ui.show(Action::Settings);
    ui.click_text("Terminal");
    ui.click_text("Cascadia Mono");
    assert_eq!(ui.texts("Consolas").len(), 1);
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    assert!(ui.app.dialog_open());
    ui.click_text("Consolas");
    ui.key(Key::Enter, Modifiers::NONE);
    assert!(!ui.app.dialog_open(), "Done");
}

/// "New terminal" as it opens by itself after a new worktree, for a user who keeps pressing Enter.
fn after_a_worktree() -> Ui {
    let mut ui = Ui::new();
    let dir = ui.repository();
    let id = ui.stopped("one", &dir);
    ui.app.doc.current_mut().sessions[0].kind = tool(&["raw"]);
    ui.show_worktrees(&id);
    ui.text("feat/new");
    ui.key(Key::Enter, Modifiers::NONE);
    let end = Instant::now() + Duration::from_secs(20);
    while ui.texts("New terminal").is_empty() {
        assert!(Instant::now() < end, "no worktree");
        ui.key(Key::Enter, Modifiers::NONE);
        std::thread::sleep(Duration::from_millis(20));
    }
    (0..4).for_each(|_| ui.key(Key::Enter, Modifiers::NONE));
    assert!(ui.app.dialog_open() && ui.sessions() == 1, "Enter started a program");
    ui
}

#[test]
fn a_click_in_the_dialog_that_git_opens_makes_enter_answer_it() {
    let mut ui = after_a_worktree();
    ui.click_text("New terminal");
    ui.key(Key::Enter, Modifiers::NONE);
    assert!(!ui.app.dialog_open() && ui.sessions() == 2);
}

#[test]
fn the_dialog_that_git_opens_waits_for_the_user() {
    let mut ui = after_a_worktree();
    ui.text("typed");
    ui.settle();
    assert_eq!(ui.texts("typed").len(), 1, "the first field has the keyboard");
    ui.key(Key::Enter, Modifiers::NONE);
    assert!(!ui.app.dialog_open() && ui.sessions() == 2);
    let new = &ui.app.doc.current().sessions[1];
    assert!(new.name == "typed" && new.cwd.as_ref().unwrap().ends_with("storefront-feat-new"), "{new:?}");
    let new = new.id.clone();
    ui.wait(&new, "raw ready");
}

#[test]
fn a_question_that_replaces_another_starts_at_its_safe_answer() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.select(vec![id]);
    ui.show(Action::CloseTerminal);
    ui.key(Key::Tab, Modifiers::NONE);
    assert!(!ui.rings()[0].contains(ui.texts("Cancel")[0]));
    ui.close_window();
    assert_eq!(ui.texts("Quit Orbit?").len(), 1);
    assert!(ui.rings()[0].contains(ui.texts("Cancel")[0]), "Enter would end every terminal");
}

#[test]
fn escape_closes_a_menu_before_the_find_bar_under_it() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.activate(Some(&id));
    ui.app.trigger(Action::FindInTerminal);
    ui.settle();
    ui.text("nothing");
    ui.wait_text("No match");
    ui.menu_at(ui.at(&id, 0.5, 0.6));
    ui.key(Key::Escape, Modifiers::NONE);
    assert!(ui.texts("Duplicate").is_empty());
    assert_eq!(ui.texts("No match").len(), 1);
}

#[test]
fn a_color_chosen_with_the_keyboard_closes_the_menu() {
    let mut ui = Ui::new();
    let ids = ["one", "two"].map(|name| ui.stopped(name, Path::new(r"C:\")));
    ui.app.select(ids.to_vec());
    ui.app.trigger(Action::Group);
    ui.settle();
    let title = ui.app.doc.current().groups[0].rect;
    ui.menu_at(pos2(title.x as f32 + 20.0, title.y as f32 + 10.0));
    ui.tab_to("Accent");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    // The colors are the only small controls of the menu.
    while ui.focus().is_none_or(|(_, control, _)| control.width() > 40.0) {
        ui.key(Key::Tab, Modifiers::NONE);
    }
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    assert!(ui.app.doc.current().groups[0].accent.is_some() && ui.texts("Accent").is_empty());
}

#[test]
fn a_list_moves_only_for_a_control_of_its_own_that_gets_the_ring() {
    let mut ui = Ui::new();
    ui.app.settings.blocks.load.show_load = false;
    ui.show(Action::Settings);
    ui.click_text("Shortcuts");
    let first = ui.texts("New terminal")[0];
    ui.tab_to("Ctrl+Shift+N");
    ui.wheel(first, -5.0, Modifiers::NONE);
    ui.settle();
    assert!(ui.texts("New terminal").is_empty(), "the wheel moves the ring out of view");
    let scrolled = ui.page();
    // Back to the tabs above the list, at the height of rows that are out of view.
    ui.key(Key::Tab, Modifiers { shift: true, ..Modifiers::NONE });
    ui.settle();
    assert!(ui.focus().unwrap().1.contains(ui.texts("Diagnostics")[0]), "{:?}", ui.focus());
    assert_eq!(ui.page(), scrolled, "the list moved");

    ui.key(Key::Escape, Modifiers::NONE);
    ui.show(Action::Palette);
    (0..14).for_each(|_| ui.key(Key::Tab, Modifiers::NONE));
    ui.key(Key::ArrowDown, Modifiers::NONE);
    ui.settle();
    let whole = |(clip, s): (Rect, &Shape)| match s {
        Shape::Rect(r) if r.stroke.color == theme::SELECTED && r.rect.width() > 400.0 => Some(
            clip.y_range().contains(r.rect.top() + 1.0) && clip.y_range().contains(r.rect.bottom() - 1.0),
        ),
        _ => None,
    };
    assert!(ui.flat().into_iter().filter_map(whole).any(|w| w), "the chosen row is out of view");
}

#[test]
fn a_dialog_whose_answer_fails_gives_the_keyboard_back() {
    let mut ui = Ui::new();
    let dir = ui.repository();
    let id = ui.stopped("one", &dir);
    std::fs::create_dir(ui.dir.join("storefront-feat-new")).unwrap();
    ui.show_worktrees(&id);
    ui.text("feat/new");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait_text("already exists");
    ui.text("er");
    ui.settle();
    assert_eq!(ui.texts("feat/newer").len(), 1);
}

#[test]
fn the_table_of_the_diagnostics_scrolls_line_by_line() {
    let mut ui = Ui::new();
    ui.size = vec2(960.0, 480.0);
    let names: Vec<String> = (0..8).map(|i| format!("wait-{i}")).collect();
    for name in &names {
        let id = ui.add(name, &["sleep", "60"], 100.0);
        ui.until(name, |a| a.terminal(&id).is_some());
    }
    ui.app.select(vec![]);
    ui.show(Action::Settings);
    ui.click_text("Diagnostics");
    let header = ui.texts("Private")[0].y;
    let mut seen = std::collections::HashSet::new();
    // More steps than a short path needs: a long data folder wraps and makes the page longer.
    for step in 0..30 {
        assert_eq!(ui.cut_texts(), Vec::<String>::new(), "step {step}");
        let lines = |n: &&String| ui.texts(n).iter().any(|p| p.y >= header - 1.0 && p.x < 480.0);
        let shown: Vec<String> = names.iter().filter(lines).cloned().collect();
        assert!(!shown.is_empty() || step > 6, "step {step}: the table is gone");
        seen.extend(shown);
        ui.wheel(pos2(480.0, 260.0), -0.7, Modifiers::NONE);
        ui.settle();
    }
    assert_eq!(seen.len(), names.len(), "{seen:?}");
    assert_eq!(ui.texts("Data folder").len(), 1, "the end can be reached");
}

#[test]
fn what_changes_is_drawn_without_waiting_for_the_pointer() {
    let mut ui = Ui::new();
    ui.app.settings.blocks.load.show_load = false;
    ui.stopped("one", Path::new(r"C:\"));
    ui.settle();
    // Draws only the frames that are asked for, like the window.
    let check = |ui: &mut Ui, what: &str| {
        let mut n = 0;
        while ui.next_frame == Duration::ZERO {
            // At the pace of a screen, so that an animation ends.
            ui.clock -= Duration::from_millis(16);
            ui.frame(vec![]);
            n += 1;
            assert!(n < 200, "{what}: draws forever");
        }
        let (page, focus) = (ui.page(), ui.focus().map(|f| f.1));
        ui.settle();
        assert_eq!((page, focus), (ui.page(), ui.focus().map(|f| f.1)), "{what}");
    };
    for action in [Action::NewTerminal, Action::Settings, Action::Palette, Action::Compose] {
        ui.app.trigger(action);
        ui.frame(vec![]);
        // Threads look at the computer, and their answers would come during the comparison.
        if action == Action::Settings {
            ui.wait_text("2.1.356 at");
        }
        if action == Action::Compose {
            ui.wait_text("--session-id");
            ui.key(Key::D, Modifiers::CTRL);
            ui.wait_text("Also used by");
        }
        check(&mut ui, action.label());
        match action {
            Action::NewTerminal => ui.click(ui.texts("More options")[0]),
            Action::Settings => ui.click(ui.texts("Shortcuts")[0]),
            Action::Compose => ui.key(Key::D, Modifiers::CTRL),
            _ => ui.text("zoom"),
        }
        check(&mut ui, action.label());
        if action == Action::Settings {
            ui.wheel(ui.texts("New note")[0], -5.0, Modifiers::NONE);
            check(&mut ui, "scrolled");
            ui.click(ui.texts("Terminal")[0]);
            check(&mut ui, "another page");
        }
        ui.key(Key::Escape, Modifiers::NONE);
        check(&mut ui, "closed");
    }
    ui.click(ui.texts("Personal")[0]);
    check(&mut ui, "menu");
    ui.click(ui.texts("New workspace")[0]);
    check(&mut ui, "dialog of a menu");
}
