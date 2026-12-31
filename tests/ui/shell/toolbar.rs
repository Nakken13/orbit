//! The bar at the bottom: tools, what can be made, and what can be done with the selection.

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};
use orbit::app::status::Kind as Status;
use orbit::geometry::Rect;
use orbit::model::Kind;
use orbit::settings::Action;

use super::super::canvas::objects::note;
use super::super::{HEADER, PAD, Ui, tool};

const NONE: Modifiers = Modifiers::NONE;

impl Ui {
    /// Controls of the toolbar from the left, as Tab finds them: the name, the place, and whether it is on.
    fn tools(&mut self) -> Vec<(String, Pos2, bool)> {
        self.settle();
        let mut all: Vec<(String, Pos2, bool)> = Vec::new();
        for _ in 0..60 {
            self.key(Key::Tab, NONE);
            let Some((_, at, _)) = self.focus() else { continue };
            if !self.bar("toolbar").contains_rect(at) {
                continue;
            }
            let Some(info) = self.told.clone() else { continue };
            let name = info.label.unwrap_or_default();
            if all.iter().any(|(n, ..)| *n == name) {
                break;
            }
            all.push((name, at.center(), info.selected == Some(true)));
        }
        self.ctx.memory_mut(|m| m.stop_text_input());
        all.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
        all
    }

    fn names(&mut self) -> Vec<String> {
        self.tools().into_iter().map(|(name, ..)| name).collect()
    }

    fn press_tool(&mut self, name: &str) {
        let all = self.tools();
        let found = all.iter().find(|(n, ..)| n.starts_with(name));
        let at = found.unwrap_or_else(|| panic!("no {name} in {all:?}")).1;
        self.click(at);
        self.settle();
    }

    /// Whether this tool is the one in use.
    fn uses(&mut self, name: &str) -> bool {
        self.tools().iter().any(|(n, _, on)| n.starts_with(name) && *on)
    }

    fn words_in_toolbar(&self, what: &str) -> usize {
        let bar = self.bar("toolbar");
        self.texts(what).into_iter().filter(|p| bar.contains(*p)).count()
    }

    fn origin(&self) -> (f64, f64) {
        let o = self.app.doc.current().camera.origin;
        (o.x.round(), o.y.round())
    }
}

const NEW: [&str; 6] =
    ["Select (V)", "Pan (H)", "New shell (T)", "New Claude session (C)", "New note (N)", "More to create"];

#[test]
fn toolbar_without_a_selection_shows_what_can_be_made() {
    let mut ui = Ui::new();
    assert_eq!(ui.names(), NEW, "in an empty workspace");
    ui.add("one", &["idle"], 100.0);
    ui.app.select(vec![]);
    assert_eq!(ui.names(), NEW);
    assert_eq!(ui.words_in_toolbar("Terminal"), 1, "the main one has a word");

    ui.press_tool("New shell");
    assert!(ui.app.dialog_open());
    ui.key(Key::Escape, NONE);
    ui.press_tool("New note");
    assert_eq!(ui.app.edited(), ui.app.selected().first().map(String::as_str));
    assert!(ui.app.edited().is_some());
}

#[test]
fn toolbar_has_no_entry_for_a_claude_that_is_not_there() {
    let dir = Ui::folder();
    let settings = std::fs::read_to_string(dir.join("settings.json")).unwrap();
    let mut settings: serde_json::Value = serde_json::from_str(&settings).unwrap();
    settings["data"]["claude_path"] = r"C:\nowhere\claude.exe".into();
    std::fs::write(dir.join("settings.json"), settings.to_string()).unwrap();
    let mut ui = Ui::open(dir);
    ui.wait_text("Claude Code was not found");
    assert!(ui.names().iter().all(|n| !n.contains("Claude")));
    ui.letter(Key::C, "c");
    ui.settle();
    assert!(!ui.app.dialog_open(), "no other kind in its place");
    assert_eq!(ui.app.notices(), ["Claude Code was not found. Set its location in Settings."]);
}

#[test]
fn toolbar_makes_the_other_kinds_from_its_menu() {
    let mut ui = Ui::new();
    ui.press_tool("More to create");
    assert!(ui.texts("Note").iter().all(|p| ui.bar("toolbar").contains(*p)), "it is in the bar");
    ui.click_text("Text");
    assert_eq!(ui.app.doc.current().objects.len(), 1);
    assert!(ui.app.edited().is_some());
}

#[test]
fn toolbar_offers_what_makes_sense_for_the_selection() {
    let mut ui = Ui::new();
    let one = ui.add("one", &["idle"], 100.0);
    let folder = ui.dir.clone();
    let rect = ui.rect(&one).translated(500.0, 0.0);
    let two = ui.place("two", tool(&["idle"]), Some(folder), rect);
    let paper = note(&mut ui, "Plan", 100.0, 500.0);
    let other = note(&mut ui, "Later", 400.0, 500.0);

    let new = "New terminal (Ctrl+Shift+N)";
    let (group, more) = ("Group selection (Ctrl+Shift+G)", "More actions");
    let focus = "Focus selected terminal (Ctrl+Shift+Enter)";
    let (copy, close) = ("Duplicate terminal (Ctrl+Shift+D)", "Close terminal (Ctrl+Shift+W)");
    ui.app.select(vec![one.clone()]);
    assert_eq!(ui.names(), [new, focus, group, copy, more, close], "it has no folder");
    assert_eq!(ui.words_in_toolbar("Focus"), 1);
    ui.app.select(vec![two.clone()]);
    assert_eq!(ui.names(), [new, focus, group, copy, "Open folder", more, close]);

    let (copy, delete) = ("Duplicate (Ctrl+Shift+D)", "Delete (Ctrl+Shift+W)");
    ui.app.select(vec![paper.clone()]);
    assert_eq!(ui.names(), [new, "Edit (Enter)", group, copy, more, delete]);
    assert_eq!(ui.words_in_toolbar("Edit"), 1);

    let arrange = "Arrange selection (Ctrl+Shift+A)";
    for several in [vec![paper.clone(), other], vec![one.clone(), paper.clone()]] {
        ui.app.select(several);
        assert_eq!(ui.names(), [new, arrange, group, copy, delete]);
        assert_eq!((ui.words_in_toolbar("Arrange"), ui.words_in_toolbar("2 selected")), (1, 1));
    }

    ui.app.select(vec![paper.clone()]);
    ui.press_tool("Edit");
    assert_eq!(ui.app.edited(), Some(paper.as_str()));
}

#[test]
fn toolbar_arranges_several_by_the_names_of_the_layouts() {
    let mut ui = Ui::new();
    let ids: Vec<_> = (0..3).map(|i| note(&mut ui, "a", 100.0 + 300.0 * f64::from(i), 100.0)).collect();
    ui.app.select(ids.clone());
    ui.press_tool("Arrange");
    for how in ["Balanced", "Grid", "Row"] {
        assert_eq!(ui.texts(how).len(), 1, "{how}");
    }
    ui.click_text("Column");
    let x: Vec<_> = ids.iter().map(|id| ui.rect(id).x).collect();
    assert!(x.iter().all(|v| *v == x[0]), "{x:?}");
    assert_eq!(ui.app.selected(), ids);
}

#[test]
fn toolbar_names_the_main_action_of_a_group() {
    let mut ui = Ui::new();
    let ids: Vec<_> = (0..2).map(|i| note(&mut ui, "a", 100.0 + 300.0 * f64::from(i), 200.0)).collect();
    ui.app.select(ids);
    ui.app.trigger(Action::Group);
    let names = ui.names();
    let fit = ["New terminal (Ctrl+Shift+N)", "Fit group (Ctrl+Shift+L)", "Collapse group"];
    assert_eq!(names[..3], fit);
    assert_eq!(names[3..], ["Arrange members (Ctrl+Shift+A)", "New terminal in this group", "More actions"]);
    assert_eq!(ui.words_in_toolbar("Fit"), 1);
}

#[test]
fn toolbar_keeps_the_word_of_the_main_action_in_a_small_window() {
    let mut ui = Ui::new();
    let id = ui.add("one", &["idle"], 100.0);
    ui.size = vec2(960.0, 600.0);
    ui.app.select(vec![]);
    ui.settle();
    assert_eq!((ui.words_in_toolbar("Terminal"), ui.words_in_toolbar("Claude")), (1, 0));
    ui.app.select(vec![id]);
    ui.settle();
    assert_eq!((ui.words_in_toolbar("Focus"), ui.words_in_toolbar("New")), (1, 0));
}

#[test]
fn toolbar_keys_act_only_when_no_terminal_is_active() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.activate(Some(&id));
    ui.settle();
    for (key, text) in [(Key::H, "h"), (Key::T, "t"), (Key::C, "c"), (Key::V, "v")] {
        ui.letter(key, text);
    }
    ui.settle();
    assert!(!ui.app.dialog_open());
    ui.app.select(vec![]);
    assert!(ui.uses("Select") && !ui.uses("Pan"));

    ui.letter(Key::H, "h");
    assert!(ui.uses("Pan") && !ui.uses("Select"));
    ui.letter(Key::V, "v");
    assert!(ui.uses("Select"));
    for (key, text) in [(Key::T, "t"), (Key::C, "c")] {
        ui.letter(key, text);
        ui.settle();
        assert!(ui.app.dialog_open(), "{text}");
        ui.key(Key::Escape, NONE);
        ui.settle();
    }
}

#[test]
fn toolbar_shows_pan_until_escape() {
    let mut ui = Ui::new();
    let paper = note(&mut ui, "Plan", 300.0, 300.0);
    ui.press_tool("Pan");
    let (from, to) = (ui.at(&paper, 0.5, 0.5), vec2(120.0, 60.0));
    let (place, start) = (ui.rect(&paper), ui.origin());
    ui.drag(from, from + to, PointerButton::Primary);
    assert_eq!(ui.rect(&paper), place, "nothing is moved");
    assert_eq!(ui.origin(), (start.0 - 120.0, start.1 - 60.0));
    assert!(ui.app.selected().is_empty());

    // Also with a selection, whose actions have the bar otherwise.
    ui.app.select(vec![paper.clone()]);
    assert!(ui.uses("Pan"));
    assert!(ui.names().iter().any(|n| n.starts_with("Edit")));

    ui.key(Key::Escape, NONE);
    assert!(!ui.names().iter().any(|n| n.starts_with("Pan")));
    assert_eq!(ui.app.selected(), [paper.as_str()], "Escape does one thing");
    let from = ui.at(&paper, 0.5, 0.5);
    ui.drag(from, from + to, PointerButton::Primary);
    assert_ne!(ui.rect(&paper), place);
}

#[test]
fn toolbar_leaves_pan_for_a_terminal_that_gets_the_keyboard() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.activate(Some(&id));
    ui.settle();
    ui.app.trigger(Action::Pan);
    ui.settle();
    ui.letter(Key::V, "v");
    ui.app.trigger(Action::Pan);
    ui.settle();
    assert!(ui.uses("Pan"), "from the palette it takes the keyboard from the terminal");
    ui.app.activate(Some(&id));
    ui.settle();
    let start = ui.origin();
    let from = ui.header(&id);
    ui.drag(from, from + vec2(80.0, 0.0), PointerButton::Primary);
    assert_eq!(ui.origin(), start, "the pointer selects and moves again");
}

#[test]
fn toolbar_moves_off_the_line_typed_in() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.activate(Some(&id));
    ui.settle();
    let home = ui.bar("toolbar");
    let r = ui.rect(&id);
    // Top of the second line, where the program waits.
    let line = r.y + HEADER + PAD + 17.0;
    let mut moved = 0;
    for y in 925..=995 {
        ui.look((r.x + 100.0, line), (800.0, y as f32));
        let bar = ui.bar("toolbar");
        let typed = egui::Rangef::new(y as f32, y as f32 + 17.0);
        assert!(!bar.shrink(0.5).y_range().intersects(typed), "{y} {bar:?}");
        assert!(bar == home || bar.bottom() < home.top(), "one of two places, {bar:?}");
        moved += i32::from(bar != home);
        // Wherever the pointer is.
        ui.frame(vec![Event::PointerMoved(home.center())]);
        ui.settle();
        assert_eq!(ui.bar("toolbar"), bar);
        ui.frame(vec![Event::PointerMoved(pos2(300.0, 300.0))]);
    }
    assert!((50..=56).contains(&moved), "only when the line is there: {moved}");
}

#[test]
fn toolbar_off_its_place_is_clear_of_notices() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.activate(Some(&id));
    ui.settle();
    let r = ui.rect(&id);
    ui.app.info("Saved");
    ui.look((r.x + 100.0, r.y + HEADER + PAD + 17.0), (800.0, 970.0));
    let (bar, notices) = (ui.bar("toolbar"), ui.bar("notices"));
    assert!(bar.bottom() < 950.0 && !bar.intersects(notices), "{bar:?} {notices:?}");
}

#[test]
fn toolbar_is_used_with_the_keyboard_alone() {
    let mut ui = Ui::new();
    ui.place("one", Kind::PowerShell, None, Rect::new(100.0, 100.0, 300.0, 200.0));
    ui.settle();
    let bar = |ui: &Ui| ui.focus().is_some_and(|(_, at, _)| ui.bar("toolbar").contains_rect(at));
    let reach = |ui: &mut Ui, name: &str| {
        for _ in 0..60 {
            ui.key(Key::Tab, NONE);
            if bar(ui) && ui.told.as_ref().and_then(|i| i.label.as_deref()) == Some(name) {
                return;
            }
        }
        panic!("Tab does not reach {name}");
    };
    reach(&mut ui, "Pan (H)");
    ui.key(Key::Enter, NONE);
    assert!(bar(&ui), "the ring stays where it was");
    ui.key(Key::Escape, NONE);
    ui.settle();
    reach(&mut ui, "More to create");
    ui.key(Key::Enter, NONE);
    ui.settle();
    ui.key(Key::Tab, NONE);
    ui.key(Key::Enter, NONE);
    ui.settle();
    assert_eq!(ui.app.doc.current().objects.len(), 1);
}

#[test]
fn toolbar_leaves_pan_for_a_terminal_whose_menu_opens() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.select(vec![]);
    ui.letter(Key::H, "h");
    assert!(ui.uses("Pan"));
    ui.menu_at(ui.at(&id, 0.5, 0.5));
    ui.key(Key::Escape, NONE);
    ui.settle();
    assert!(ui.texts("Select all").is_empty(), "the menu is closed");
    // The terminal has the keyboard now, and the first Escape is for its program.
    ui.key(Key::Escape, NONE);
    ui.wait(&id, "<1b>");
}

/// A terminal whose line is where the toolbar usually is.
fn typed_under(ui: &mut Ui, id: &str) {
    ui.app.activate(Some(id));
    let r = ui.rect(id);
    let at = (ui.size.x / 2.0, ui.size.y - 30.0);
    ui.look((r.x + 100.0, r.y + HEADER + PAD + 17.0), at);
    assert!(ui.bar("toolbar").bottom() < ui.size.y - 50.0, "it has moved up");
}

#[test]
fn toolbar_off_its_place_is_clear_of_marks() {
    let mut ui = Ui::new();
    ui.scenes(&[("permission", Status::Permission)]);
    let id = ui.add_at("raw", &["raw"], Rect::new(0.0, -20000.0, 400.0, 300.0));
    ui.wait(&id, "raw ready");
    typed_under(&mut ui, &id);
    let (bar, mark) = (ui.bar("toolbar"), ui.mark(0).unwrap());
    assert!(!bar.intersects(mark), "{bar:?} {mark:?}");
}

#[test]
fn toolbar_off_its_place_is_clear_of_the_inspector() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.trigger(Action::Inspector);
    for size in [vec2(853.0, 480.0), vec2(960.0, 600.0), vec2(1366.0, 768.0)] {
        ui.size = size;
        ui.settle();
        typed_under(&mut ui, &id);
        let (bar, inspector) = (ui.bar("toolbar"), ui.bar("inspector"));
        assert!(!bar.intersects(inspector), "{size:?} {bar:?} {inspector:?}");
        assert!(ui.window().contains_rect(bar));
    }
}
