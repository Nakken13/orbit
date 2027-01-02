//! The bars around the canvas: their places, attention counts and queue, minimap, marks at the edges.

mod compact;
mod focus_mode;
mod toolbar;

use std::time::{Duration, Instant};

use eframe::egui::epaint::Shape;
use eframe::egui::{self, Event, Id, Key, LayerId, Modifiers, Order, PointerButton, Pos2, pos2, vec2};
use orbit::app::Start;
use orbit::app::status::Kind as Status;
use orbit::geometry::{Camera, Rect, point};
use orbit::model::{Group, Kind, Session};
use orbit::settings::Action;
use orbit::theme;

use super::canvas::objects::note;
use super::{CTRL_SHIFT, Ui, press};

const BARS: [&str; 5] = ["identity", "attention", "tools", "toolbar", "minimap"];

impl Ui {
    fn area(&self, order: Order, id: Id) -> Option<egui::Rect> {
        let shown = |m: &egui::Memory| m.areas().is_visible(&LayerId::new(order, id));
        self.ctx.memory(|m| shown(m).then(|| m.area_rect(id)).flatten())
    }

    pub(super) fn bar(&self, name: &str) -> egui::Rect {
        self.area(Order::Middle, Id::unique(name)).unwrap_or_else(|| panic!("no {name}"))
    }

    pub(super) fn mark(&self, i: usize) -> Option<egui::Rect> {
        self.area(Order::Middle, Id::unique(("offscreen", i)))
    }

    fn assert_bars_apart(&self, when: &str) {
        let bars = BARS.map(|b| (b, self.bar(b)));
        for (i, (a, r)) in bars.iter().enumerate() {
            assert!(self.window().contains_rect(*r), "{a} {when}: {r:?}");
            for (b, other) in &bars[i + 1..] {
                assert!(!r.intersects(*other), "{a} and {b} {when}: {r:?} {other:?}");
            }
        }
    }

    /// Claude sessions side by side, each in the state that its scene leads to.
    pub(super) fn scenes(&mut self, scenes: &[(&str, Status)]) -> Vec<String> {
        let mut ids = Vec::new();
        for (i, (scene, _)) in scenes.iter().enumerate() {
            let rect = Rect::new(i as f64 * 900.0, 0.0, 816.0, 558.0);
            let mut s = Session::new(*scene, Kind::Claude, None, rect);
            s.env.insert("ORBIT_FIXTURE_SCENE".into(), (*scene).into());
            ids.push(self.app.add_session(s, Start::Fresh));
        }
        self.app.activate(None);
        self.until("every session to report its state", |a| {
            a.doc.current().sessions.iter().zip(scenes).all(|(s, (_, kind))| a.status(s).kind == *kind)
        });
        self.app.fit_all();
        self.settle();
        ids
    }

    /// Places filled with this color.
    pub(super) fn filled(&self, color: egui::Color32) -> Vec<egui::Rect> {
        let place = |(_, s): (egui::Rect, &Shape)| match s {
            Shape::Rect(r) if r.fill == color => Some(r.rect),
            _ => None,
        };
        self.flat().into_iter().filter_map(place).collect()
    }

    fn veiled(&self, r: Rect) -> bool {
        let c = self.app.doc.current().camera.to_screen(r.center());
        self.filled(theme::VEIL).iter().any(|v| v.contains(pos2(c.x as f32, c.y as f32)))
    }

    /// Names of the cards under a veil.
    fn dimmed(&self) -> Vec<String> {
        let all = self.app.doc.current().sessions.iter();
        all.filter(|s| self.veiled(s.rect)).map(|s| s.name.clone()).collect()
    }
}

#[test]
fn attention_queue_navigates_and_acknowledges() {
    let mut ui = Ui::new();
    let mut ids = Vec::new();
    for (i, scene) in ["done", "question", "permission", "working"].iter().enumerate() {
        let rect = Rect::new(f64::from(i as u32) * 900.0, 0.0, 816.0, 558.0);
        let mut s = Session::new(*scene, Kind::Claude, None, rect);
        s.env.insert("ORBIT_FIXTURE_SCENE".into(), (*scene).into());
        ids.push(ui.app.add_session(s, Start::Fresh));
    }
    ui.app.activate(None);
    ui.until("every session to report its state", |a| {
        let kinds: Vec<_> = a.doc.current().sessions.iter().map(|s| a.status(s).kind).collect();
        kinds == [Status::Finished, Status::Question, Status::Permission, Status::Working]
    });
    let order: Vec<_> = ui.app.queue().iter().map(|a| a.name.clone()).collect();
    assert_eq!(order, ["permission", "question", "done"]);
    // Navigation goes to the most urgent session, then walks the queue.
    ui.key(Key::J, CTRL_SHIFT);
    let visible = |ui: &Ui, id: &str| {
        let r = ui.app.doc.current().camera.rect_to_screen(ui.rect(id));
        r.x >= 0.0 && r.right() <= 1600.0
    };
    assert!(visible(&ui, &ids[2]));
    ui.key(Key::J, CTRL_SHIFT);
    assert!(visible(&ui, &ids[1]));
    // Acknowledging silences the alert, but the permission is still pending.
    ui.app.hub().unwrap().acknowledge(&ids[2]);
    let s = ui.app.status(ui.app.doc.current().session(&ids[2]).unwrap());
    assert!(s.kind == Status::Permission && s.acknowledged && !s.alerting());
    // A conversation with a turn is remembered for resuming.
    ui.frame(vec![]);
    assert!(ui.app.doc.current().session(&ids[3]).unwrap().conversation.is_some());
}

#[test]
fn minimap_follows_the_pointer_at_a_constant_scale() {
    let mut ui = Ui::new();
    ui.add("one", &["idle"], 100.0);
    ui.frame(vec![]);
    let start = ui.app.doc.current().camera;

    // Near the corner of the map, so that the view leaves the area it showed.
    let mut p = pos2(1410.0, 835.0);
    ui.frame(vec![Event::PointerMoved(p)]);
    ui.button(p, PointerButton::Primary, true);
    let pressed = ui.app.doc.current().camera.origin;
    assert_ne!(pressed, start.origin, "the press lands on the minimap");
    for _ in 0..5 {
        ui.frame(vec![]);
    }
    assert_eq!(ui.app.doc.current().camera.origin, pressed, "a still pointer keeps the view still");

    let mut last = pressed.x;
    let mut steps = Vec::new();
    for _ in 0..5 {
        p.x += 10.0;
        ui.frame(vec![Event::PointerMoved(p)]);
        let x = ui.app.doc.current().camera.origin.x;
        steps.push(x - last);
        last = x;
    }
    assert!(steps[0] > 0.0 && steps.iter().all(|s| (s - steps[0]).abs() < 1e-3), "{steps:?}");

    ui.button(p, PointerButton::Primary, false);
    ui.frame(vec![]);
    assert_eq!(ui.app.doc.current().camera.origin.x, last, "releasing does not move the view");
    ui.app.trigger(Action::Back);
    ui.frame(vec![]);
    assert_eq!(ui.app.doc.current().camera, start, "back returns to the view before the press");
}

#[test]
fn the_load_can_be_hidden_in_settings() {
    let mut ui = Ui::new();
    ui.settle();
    assert_eq!(ui.texts("CPU").len(), 1);
    ui.app.trigger(Action::Settings);
    ui.click_text("Show the load bar");
    ui.key(Key::Escape, Modifiers::NONE);
    ui.settle();
    assert!(!ui.app.dialog_open() && ui.texts("CPU").is_empty());
}

#[test]
fn the_shortcut_of_the_minimap_does_not_stop_the_window() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    // The font must be measured again before the terminal is drawn, or its glyphs are enormous.
    let start = Instant::now();
    ui.key(Key::M, CTRL_SHIFT);
    assert!(start.elapsed() < Duration::from_secs(4), "{:?}", start.elapsed());
}

#[test]
fn each_bar_has_its_place() {
    let mut ui = Ui::new();
    ui.add("one", &["idle"], 100.0);
    ui.app.select(vec![]);
    ui.settle();
    let window = ui.window();
    let (left, top) = (ui.bar("identity"), ui.bar("attention"));
    assert_eq!(left.min, pos2(12.0, 12.0));
    assert_eq!((top.top(), top.center().x.round()), (12.0, window.center().x));
    assert_eq!(ui.bar("tools").right_top(), pos2(window.right() - 12.0, 12.0));
    assert_eq!(
        ui.bar("tools").width(),
        102.0,
        "search, history and settings, nothing for what does not exist yet"
    );
    let corner = ui.bar("minimap");
    assert_eq!(corner.max, window.max - vec2(12.0, 12.0));
    assert_eq!(corner.width(), 200.0);
    for part in ["100%", "CPU", "RAM", "Sess."] {
        assert!(corner.contains(ui.texts(part)[0]), "{part}");
    }
    assert!(ui.bar("toolbar").contains(ui.texts("Terminal")[0]));
    assert!(
        ["navigation", "load"].iter().all(|b| ui.area(Order::Middle, Id::unique(b)).is_none()),
        "one place for each job"
    );
}

#[test]
fn the_views_before_and_after_are_beside_the_workspace() {
    let mut ui = Ui::new();
    ui.add("one", &["idle"], 100.0);
    ui.settle();
    let start = ui.app.doc.current().camera;
    for _ in 0..2 {
        // One alone is too small a move to come back from.
        ui.app.trigger(Action::ZoomOut);
        ui.settle();
    }
    let away = ui.app.doc.current().camera;
    assert_ne!(away, start);
    let end = ui.bar("identity").right_center();
    ui.click(end - vec2(50.0, 0.0));
    ui.settle();
    assert_eq!(ui.app.doc.current().camera, start, "back");
    ui.click(end - vec2(18.0, 0.0));
    ui.settle();
    assert_eq!(ui.app.doc.current().camera, away, "forward");
}

#[test]
fn a_new_terminal_is_one_click_away_with_and_without_a_selection() {
    let mut ui = Ui::new();
    let id = ui.add("one", &["idle"], 100.0);
    ui.app.select(vec![]);
    ui.click_text("Terminal");
    assert!(ui.app.dialog_open());
    ui.key(Key::Escape, Modifiers::NONE);
    ui.app.select(vec![id]);
    ui.click_text("New");
    assert!(ui.app.dialog_open());
}

#[test]
fn the_corner_keeps_the_zoom_without_the_map_and_the_load() {
    let mut ui = Ui::new();
    ui.add("one", &["idle"], 100.0);
    ui.settle();
    let whole = ui.bar("minimap").height();
    ui.app.settings.show_minimap = false;
    ui.settle();
    let without_map = ui.bar("minimap").height();
    ui.app.settings.blocks.load.show_load = false;
    ui.settle();
    let zoom = ui.bar("minimap");
    assert!(whole > without_map + 90.0 && without_map > zoom.height(), "{whole} {without_map} {zoom:?}");
    assert!(zoom.contains(ui.texts("100%")[0]) && ui.texts("CPU").is_empty());
}

#[test]
fn bars_never_overlap() {
    let mut ui = Ui::new();
    let ids: Vec<_> = (0..2).map(|i| ui.add("tool", &["idle"], 100.0 + 400.0 * f64::from(i))).collect();
    ui.app.doc.current_mut().name = "Customer accounts for the rest of Europe".into();
    let sizes = [
        // Size of the window, and what every count shows.
        (vec2(1366.0, 768.0), 99_999),
        (vec2(1920.0, 1080.0), 99_999),
        (vec2(1366.0, 768.0), 12),
        (vec2(1100.0, 700.0), 12),
        (vec2(1099.0, 700.0), 99_999),
        (vec2(960.0, 600.0), 12),
        (vec2(853.0, 480.0), 12),
        (vec2(853.0, 480.0), 1),
        (vec2(640.0, 420.0), 3),
    ];
    for (size, count) in sizes {
        ui.size = size;
        ui.app.test_counts = Some(count);
        for selected in [vec![], ids[..1].to_vec(), ids.clone()] {
            let n = selected.len();
            ui.app.select(selected);
            for tool in [Action::Pan, Action::Select] {
                ui.app.trigger(tool);
                ui.settle();
                ui.assert_bars_apart(&format!("at {size:?}, {n} selected, {tool:?}"));
            }
        }
        let bar = ui.bar("attention");
        let shown = ui.texts(&count.to_string()).into_iter().filter(|p| bar.contains(*p)).count();
        assert_eq!(shown, 7, "every count of {count} shows at {size:?}");
    }
}

#[test]
fn only_counts_above_zero_show_the_most_urgent_first() {
    let mut ui = Ui::new();
    ui.scenes(&[
        ("working", Status::Working),
        ("done", Status::Finished),
        ("limit", Status::Limited),
        ("question", Status::Question),
        ("error", Status::Error),
    ]);
    let words = ["1 error", "1 waiting", "1 rate limited", "1 response", "1 working", "5 terminals"];
    let bar = ui.bar("attention");
    let at = words.map(|w| {
        let inside: Vec<Pos2> = ui.texts(w).into_iter().filter(|p| bar.contains(*p)).collect();
        assert_eq!(inside.len(), 1, "{w}");
        inside[0].x
    });
    assert!(at.is_sorted(), "{at:?}");
    assert!(ui.texts("permission").iter().all(|p| !bar.contains(*p)), "nothing asks for a permission");
}

const FOUR: [(&str, Status); 4] = [
    ("done", Status::Finished),
    ("question", Status::Question),
    ("permission", Status::Permission),
    ("working", Status::Working),
];

#[test]
fn a_count_highlights_its_sessions_without_moving_anything() {
    let mut ui = Ui::new();
    let ids = ui.scenes(&FOUR);
    ui.app.activate(Some(&ids[0]));
    ui.settle();
    let (camera, selected) = (ui.app.doc.current().camera, ui.app.selected().to_vec());
    assert!(ui.dimmed().is_empty());

    ui.click_text("1 waiting");
    assert_eq!(ui.dimmed(), ["done", "permission", "working"]);
    ui.click_text("1 working");
    assert_eq!(ui.dimmed(), ["done", "question", "permission"], "one filter at a time");
    ui.click_text("1 working");
    assert!(ui.dimmed().is_empty(), "a second click clears it");

    assert_eq!(ui.app.doc.current().camera, camera);
    assert_eq!(ui.app.selected(), selected);
    assert!(ui.focus().is_none(), "no control took the keyboard");
}

#[test]
fn escape_clears_the_filter_before_a_program_gets_it() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.activate(Some(&id));
    ui.app.test_counts = Some(3);
    ui.settle();
    ui.app.filter = Some(Status::Question);
    let before = ui.screen(&id);
    ui.key(Key::Escape, Modifiers::NONE);
    assert_eq!(ui.app.filter, None);
    std::thread::sleep(Duration::from_millis(300));
    ui.settle();
    assert_eq!(ui.screen(&id), before, "the program got nothing");
    ui.key(Key::Escape, Modifiers::NONE);
    ui.until("the program to get the next one", |a| a.terminal(&id).unwrap().screen_text() != before);

    // Without a terminal in use, and with the keyboard on the count itself.
    ui.app.activate(None);
    ui.app.filter = Some(Status::Question);
    ui.settle();
    ui.key(Key::Escape, Modifiers::NONE);
    assert_eq!(ui.app.filter, None, "on the canvas");
    ui.tab_to("3 waiting");
    ui.key(Key::Enter, Modifiers::NONE);
    assert_eq!(ui.app.filter, Some(Status::Question));
    ui.key(Key::Escape, Modifiers::NONE);
    assert_eq!(ui.app.filter, None, "from the ring");
}

#[test]
fn escape_leaves_the_filter_to_close_what_is_above_it() {
    let mut ui = Ui::new();
    ui.add("one", &["idle"], 100.0);
    ui.app.activate(None);
    ui.app.test_counts = Some(3);
    ui.app.filter = Some(Status::Question);
    ui.show(Action::Settings);
    ui.key(Key::Escape, Modifiers::NONE);
    assert!(!ui.app.dialog_open());
    assert_eq!(ui.app.filter, Some(Status::Question));
    ui.frame(vec![press(Key::Escape, true, Modifiers::NONE)]);
    assert_eq!(ui.app.filter, None);
}

#[test]
fn a_filter_ends_with_the_last_session_it_shows() {
    let mut ui = Ui::new();
    let ids = ui.scenes(&FOUR);
    ui.click_text("1 waiting");
    assert_eq!(ui.dimmed().len(), 3);
    ui.app.discard(&ids[1]);
    ui.settle();
    assert!(ui.app.filter.is_none() && ui.dimmed().is_empty());
}

#[test]
fn the_other_button_visits_the_sessions_of_a_count_in_turn() {
    let mut ui = Ui::new();
    let ids = ui.scenes(&[
        ("question", Status::Question),
        ("working", Status::Working),
        ("question", Status::Question),
    ]);
    let mut seen = Vec::new();
    for _ in 0..2 {
        ui.menu_at(ui.texts("2 waiting")[0]);
        seen.extend(ui.app.selected().to_vec());
    }
    seen.sort();
    let mut waiting = vec![ids[0].clone(), ids[2].clone()];
    waiting.sort();
    assert_eq!(seen, waiting);
    assert_eq!(ui.app.filter, None);
}

#[test]
fn marks_point_to_what_needs_the_user_and_stay_clear_of_the_bars() {
    let mut ui = Ui::new();
    let ids = ui.scenes(&[("permission", Status::Permission), ("done", Status::Finished)]);
    // Both are far beyond the corner where the minimap is, then beyond the others.
    for origin in [(-9000.0, -6000.0), (9000.0, -6000.0), (-9000.0, 6000.0), (9000.0, 0.0), (0.0, 6000.0)] {
        ui.app.doc.current_mut().camera = Camera { origin: point(origin.0, origin.1), zoom: 1.0 };
        ui.settle();
        assert!(ui.mark(0).is_some() && ui.mark(1).is_none(), "one mark: a response can wait");
        let r = ui.mark(0).unwrap();
        assert!(ui.window().contains_rect(r), "{r:?}");
        for bar in BARS {
            assert!(!ui.bar(bar).intersects(r), "{bar} from {origin:?}: {r:?}");
        }
    }
    let r = ui.mark(0).unwrap();
    ui.click(r.center());
    assert_eq!(ui.app.selected(), &ids[..1]);
}

#[test]
fn a_filter_dims_notes_groups_and_the_minimap_too() {
    let mut ui = Ui::new();
    let ids = ui.scenes(&FOUR);
    let text = note(&mut ui, "Plan", 0.0, 700.0);
    let mut groups = Vec::new();
    for (i, member) in [1, 2].into_iter().enumerate() {
        let mut g = Group::new("Closed", Rect::new(900.0 * i as f64, 1000.0, 816.0, 558.0));
        g.collapsed = true;
        let w = ui.app.doc.current_mut();
        w.session_mut(&ids[member]).unwrap().group = Some(g.id.clone());
        groups.push(g.clone());
        w.groups.push(g);
    }
    ui.app.fit_all();
    ui.settle();
    let map =
        |ui: &Ui, color| ui.filled(color).iter().filter(|r| ui.bar("minimap").contains_rect(**r)).count();
    let working = theme::alpha(theme::WORKING, 0.45);
    assert_eq!(map(&ui, working), 1);

    // The first one is in the bar. The group that holds the question says it too.
    ui.click(ui.texts("1 waiting")[0]);
    ui.settle();
    assert!(ui.veiled(ui.rect(&text)), "the note");
    assert!(!ui.veiled(groups[0].shown()), "the group that holds the question");
    assert!(ui.veiled(groups[1].shown()), "the other group");
    assert_eq!(map(&ui, working), 0, "the minimap");
}

#[test]
fn a_held_escape_never_goes_on_to_the_program() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.activate(Some(&id));
    ui.app.test_counts = Some(3);
    ui.settle();
    ui.app.filter = Some(Status::Question);
    let before = ui.screen(&id);
    for _ in 0..4 {
        ui.frame(vec![press(Key::Escape, true, Modifiers::NONE)]);
    }
    ui.frame(vec![press(Key::Escape, false, Modifiers::NONE)]);
    std::thread::sleep(Duration::from_millis(300));
    ui.settle();
    assert_eq!((ui.app.filter, ui.screen(&id)), (None, before));
}

#[test]
fn escape_closes_each_surface_before_the_filter() {
    // What it is, how it opens beside this terminal, and a text that it shows.
    type Surface = (&'static str, fn(&mut Ui, &str), &'static str);
    let open: [Surface; 5] = [
        ("queue", |ui, _| ui.app.trigger(Action::Queue), "No session needs your attention"),
        ("menu", |ui, _| ui.menu_at(pos2(1300.0, 700.0)), "Arrange all"),
        (
            "find bar",
            |ui, id| {
                ui.app.select(vec![id.to_owned()]);
                ui.app.trigger(Action::FindInTerminal);
                ui.settle();
                // The field gives the keyboard up, and the bar stays.
                ui.click(pos2(1300.0, 700.0));
            },
            "FIND",
        ),
        (
            "inspector",
            |ui, id| {
                ui.app.select(vec![id.to_owned()]);
                ui.app.trigger(Action::Inspector);
                ui.settle();
                ui.click(ui.bar("inspector").left_top() + vec2(20.0, 20.0));
            },
            "Processes",
        ),
        (
            "list of starts",
            |ui, _| {
                let missing = Kind::Custom { program: "missing-tool".into(), args: vec![] };
                let ids = ["a", "b"]
                    .map(|n| ui.place(n, missing.clone(), None, Rect::new(0.0, 900.0, 336.0, 252.0)));
                ui.app.start_several(ids.to_vec());
                ui.wait_text("could not start");
                ui.click(ui.texts("could not start")[0]);
            },
            "missing-tool",
        ),
    ];
    for (what, open, shows) in open {
        let mut ui = Ui::new();
        let id = ui.add("one", &["raw"], 100.0);
        ui.wait(&id, "raw ready");
        ui.app.select(vec![]);
        ui.app.test_counts = Some(3);
        ui.settle();
        open(&mut ui, &id);
        ui.settle();
        ui.app.filter = Some(Status::Question);
        ui.frame(vec![]);
        let there = |ui: &Ui| match shows {
            "FIND" => ui.area(Order::Foreground, Id::unique("find")).is_some(),
            text => !ui.texts(text).is_empty(),
        };
        assert!(there(&ui), "{what} is open");
        ui.key(Key::Escape, Modifiers::NONE);
        ui.settle();
        assert!(!there(&ui), "{what} closes");
        assert_eq!(ui.app.filter, Some(Status::Question), "{what} was above the filter");
        ui.key(Key::Escape, Modifiers::NONE);
        assert_eq!(ui.app.filter, None, "after {what}");
    }
}

#[test]
fn merged_marks_stay_clear_of_the_panel() {
    let mut ui = Ui::new();
    ui.scenes(&[("permission", Status::Permission), ("question", Status::Question)]);
    let (panel, half) = (ui.bar("minimap"), 40.0 / 2.0);
    // Along the bottom edge, from the middle of the window to under the panel.
    for x in (0..40).map(|i| f64::from(i) * 1500.0) {
        ui.app.doc.current_mut().camera = Camera { origin: point(-x, -20000.0), zoom: 0.1 };
        ui.settle();
        let r = ui.mark(0).unwrap();
        assert_eq!(r.width(), 2.0 * half, "both in one mark");
        assert!(!r.expand(3.0).intersects(panel), "{x}: {r:?} {panel:?}");
    }
}

#[test]
fn bars_find_their_place_after_a_new_size_without_more_input() {
    let mut ui = Ui::new();
    let id = ui.add("tool", &["idle"], 100.0);
    ui.app.select(vec![id]);
    ui.app.test_counts = Some(3);
    for size in [vec2(1920.0, 1080.0), vec2(1000.0, 650.0), vec2(1366.0, 768.0), vec2(640.0, 420.0)] {
        ui.size = size;
        ui.frame(vec![]);
        let tools = ui.bar("tools");
        assert!(tools.right() < size.x, "{size:?}");
        for _ in 0..6 {
            if ui.next_frame.is_zero() {
                ui.frame(vec![]);
            }
        }
        ui.assert_bars_apart(&format!("at {size:?}"));
    }
}

#[test]
fn bars_without_enough_room_ask_for_no_frames() {
    let mut ui = Ui::new();
    ui.app.settings.blocks.load.show_load = false;
    let id = ui.place("one", Kind::Claude, None, Rect::new(0.0, 0.0, 816.0, 558.0));
    ui.app.select(vec![id]);
    ui.app.test_counts = Some(99_999);
    ui.size = vec2(640.0, 420.0);
    ui.settle();
    assert!(!ui.next_frame.is_zero(), "the counts are wider than their place");
}
