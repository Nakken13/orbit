//! Small windows, high scaling, and bars that make room for the terminal in use.

use eframe::egui::{Event, Key, Modifiers, PointerButton, Vec2, pos2, vec2};
use orbit::geometry::{Camera, Rect, point};
use orbit::model::Kind;
use orbit::settings::Action;
use orbit::theme;

use super::super::{CTRL_SHIFT, HEADER, PAD, SIZE, Ui};
use super::BARS;

/// Height of a bar with one row, with its border.
const ROW: f32 = 38.0;

/// Windows of the gallery in pixels, at each scale. The last one is the smallest that Orbit is made for.
fn windows() -> Vec<Vec2> {
    let pixels = [vec2(1280.0, 720.0), vec2(1366.0, 768.0), vec2(1920.0, 1080.0), vec2(2560.0, 1440.0)];
    let scaled = |p: Vec2| [1.0, 1.25, 1.5, 2.0].map(|scale| (p / scale).floor());
    let usable = |s: &Vec2| s.x >= 850.0 && s.y >= 480.0;
    pixels.into_iter().flat_map(scaled).filter(usable).chain([vec2(960.0, 600.0)]).collect()
}

impl Ui {
    fn resize(&mut self, size: Vec2) {
        self.size = size;
        self.settle();
    }

    /// Of an area of the canvas, on screen.
    fn shown_at(&self, r: Rect) -> eframe::egui::Rect {
        let s = self.app.doc.current().camera.rect_to_screen(r);
        eframe::egui::Rect::from_min_size(pos2(s.x as f32, s.y as f32), vec2(s.w as f32, s.h as f32))
    }

    fn assert_clear_of_bars(&self, r: Rect, when: &str) {
        let at = self.shown_at(r);
        // A rounding error covers nothing.
        assert!(self.window().expand(0.5).contains_rect(at), "{when}: {at:?} leaves the window");
        for bar in BARS {
            assert!(!self.bar(bar).intersects(at.shrink(0.5)), "{bar} {when}: {:?} {at:?}", self.bar(bar));
        }
    }

    fn corner_is_a_row(&self) -> bool {
        self.bar("minimap").height() == ROW
    }

    fn press_map(&mut self) {
        let bar = self.bar("minimap");
        self.click(pos2(bar.left() + 19.0, bar.bottom() - ROW / 2.0));
        self.settle();
    }

    /// Puts the camera so that this point of the canvas is at this place in the window. Bars make room for a
    /// line only while the camera rests, and it counts as moving for a moment after Orbit has opened.
    pub(super) fn look(&mut self, world: (f64, f64), at: (f32, f32)) {
        let origin = point(world.0 - f64::from(at.0), world.1 - f64::from(at.1));
        self.app.doc.current_mut().camera = Camera { origin, zoom: 1.0 };
        self.until("the camera to rest", |a| !a.camera_flying());
        self.settle();
    }
}

#[test]
fn a_small_window_has_one_row_in_the_corner() {
    let mut ui = Ui::new();
    ui.add("one", &["idle"], 100.0);
    ui.app.activate(None);
    for size in [vec2(1099.0, 900.0), vec2(1400.0, 699.0), vec2(960.0, 600.0), vec2(853.0, 480.0)] {
        ui.resize(size);
        let bar = ui.bar("minimap");
        assert!(ui.corner_is_a_row(), "{size:?}: {bar:?}");
        assert_eq!(bar.max, ui.window().max - vec2(12.0, 12.0));
        assert!(bar.contains(ui.texts("100%")[0]) && bar.contains(ui.texts("CPU")[0]), "{size:?}");
        assert!(ui.texts("RAM").is_empty() && ui.texts("GPU").is_empty(), "{size:?}");
    }
    assert_eq!(ui.bar("toolbar").height(), ROW, "as high as the others");
    ui.resize(vec2(1100.0, 700.0));
    assert_eq!(ui.bar("minimap").width(), 200.0);
    assert_eq!(ui.texts("RAM").len(), 1);
}

#[test]
fn map_opens_the_minimap_above_the_row_until_a_press_elsewhere() {
    let mut ui = Ui::new();
    ui.add("one", &["idle"], 100.0);
    ui.app.activate(None);
    ui.resize(vec2(960.0, 600.0));
    let row = ui.bar("minimap");
    assert_eq!(row.height(), ROW);
    ui.press_map();
    let open = ui.bar("minimap");
    assert!(open.height() > ROW + 90.0, "{open:?}");
    assert_eq!((open.max, open.width()), (row.max, row.width()), "the row stays where it is");
    ui.assert_bars_apart("with the map");
    ui.press_map();
    assert_eq!(ui.bar("minimap"), row);

    ui.press_map();
    let camera = ui.app.doc.current().camera;
    ui.click(open.min + vec2(20.0, 20.0));
    ui.settle();
    assert_ne!(ui.app.doc.current().camera, camera, "a press on the map moves the view");
    assert_eq!(ui.bar("minimap"), open, "and leaves the map open");
    ui.click(pos2(600.0, 90.0));
    ui.settle();
    assert_eq!(ui.bar("minimap"), row);
}

#[test]
fn the_shortcut_of_the_minimap_opens_it_in_a_small_window() {
    let mut ui = Ui::new();
    ui.add("one", &["idle"], 100.0);
    ui.app.activate(None);
    ui.resize(vec2(960.0, 600.0));
    ui.key(Key::M, CTRL_SHIFT);
    ui.settle();
    assert!(!ui.corner_is_a_row() && ui.app.settings.show_minimap);
    ui.key(Key::M, CTRL_SHIFT);
    ui.settle();
    assert!(ui.corner_is_a_row() && ui.app.settings.show_minimap);
    // Turned off in the settings: the row has no Map, and the shortcut brings it back.
    ui.app.settings.show_minimap = false;
    ui.settle();
    let without = ui.bar("minimap").width();
    ui.key(Key::M, CTRL_SHIFT);
    ui.settle();
    assert!(ui.app.settings.show_minimap && !ui.corner_is_a_row());
    assert_eq!(ui.bar("minimap").width(), without + 32.0);
}

#[test]
fn the_corner_shrinks_when_it_would_cover_the_terminal_in_use() {
    let mut ui = Ui::new();
    let id = ui.add("one", &["idle"], 100.0);
    ui.app.activate(Some(&id));
    ui.settle();
    assert!(!ui.corner_is_a_row(), "the terminal is far away");
    let r = ui.rect(&id);
    // Its corner is under the map, above the place of the row.
    ui.look((r.right(), r.bottom()), (1450.0, 900.0));
    assert!(ui.corner_is_a_row());
    ui.assert_clear_of_bars(r, "after the panel shrank");
    ui.app.activate(None);
    ui.settle();
    assert!(!ui.corner_is_a_row(), "any other terminal may be under it");
}

#[test]
fn the_corner_shrinks_for_no_terminal_that_ends_above_it() {
    let mut ui = Ui::new();
    let id = ui.add("one", &["idle"], 100.0);
    ui.app.activate(Some(&id));
    let r = ui.rect(&id);
    for (map, load) in [(true, true), (false, true), (true, false), (false, false)] {
        ui.app.settings.show_minimap = map;
        ui.app.settings.blocks.load.show_load = load;
        ui.look((0.0, 0.0), (0.0, 0.0));
        let top = ui.bar("minimap").top();
        for (below, row) in [(-1.0, false), (1.0, true)] {
            ui.look((r.right(), r.bottom()), (1450.0, top + below));
            let small = ui.bar("minimap").width() != 200.0;
            assert_eq!(small, row, "map {map}, load {load}, {below}");
        }
    }
}

#[test]
fn the_corner_keeps_its_form_under_the_pointer() {
    let mut ui = Ui::new();
    let id = ui.add("one", &["idle"], 100.0);
    ui.app.activate(Some(&id));
    ui.settle();
    ui.frame(vec![Event::PointerMoved(ui.bar("minimap").center())]);
    let r = ui.rect(&id);
    ui.look((r.right(), r.bottom()), (1450.0, 900.0));
    assert!(!ui.corner_is_a_row(), "a button must not move away from the pointer");
    ui.frame(vec![Event::PointerMoved(pos2(300.0, 300.0))]);
    ui.settle();
    assert!(ui.corner_is_a_row());
}

#[test]
fn the_small_toolbar_has_icons_and_leaves_duplicate_to_its_menu() {
    let mut ui = Ui::new();
    let ids: Vec<_> = (0..2).map(|i| ui.add("tool", &["idle"], 100.0 + 400.0 * f64::from(i))).collect();
    ui.app.select(ids[..1].to_vec());
    ui.settle();
    let words = |ui: &Ui| ui.texts("New").into_iter().filter(|p| ui.bar("toolbar").contains(*p)).count();
    let wide = ui.bar("toolbar").width();
    assert_eq!(words(&ui), 1);
    ui.resize(vec2(960.0, 600.0));
    let small = ui.bar("toolbar");
    assert_eq!(words(&ui), 0);
    // Without a word on New, and without Duplicate and the space before it.
    assert!(small.width() < wide - 32.0, "{} {wide}", small.width());
    ui.click(small.right_center() - vec2(19.0 + 32.0, 0.0));
    ui.settle();
    assert_eq!(ui.texts("Duplicate terminal").len(), 1, "in More");
    ui.key(Key::Escape, Modifiers::NONE);

    // There is no such menu for several.
    ui.app.select(ids);
    ui.settle();
    let bar = ui.bar("toolbar");
    let numbers = ui.texts("2").into_iter().filter(|p| bar.contains(*p)).count();
    assert_eq!((numbers, ui.texts("selected").len()), (2, 0), "how many, and how many Close closes");
    ui.click(bar.left_center() + vec2(19.0, 0.0));
    ui.settle();
    assert!(ui.app.dialog_open(), "New is the first icon");
}

#[test]
fn a_bar_over_the_line_typed_in_lets_it_through() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.app.activate(Some(&id));
    ui.settle();
    let solid = |ui: &Ui, bar: &str| ui.filled(theme::SURFACE).contains(&ui.bar(bar));
    assert!(BARS.iter().all(|b| solid(&ui, b)), "nothing is under a bar");

    let r = ui.rect(&id);
    // Between the first line and the second one: the program wrote only one.
    let line = r.y + HEADER + PAD + 17.0;
    ui.look((r.x + 100.0, line), (150.0, 31.0));
    assert!(!solid(&ui, "identity") && solid(&ui, "toolbar"));
    ui.frame(vec![Event::PointerMoved(ui.bar("identity").center())]);
    ui.settle();
    assert!(solid(&ui, "identity"), "to be used");
    ui.frame(vec![Event::PointerMoved(pos2(300.0, 300.0))]);
    ui.look((r.x + 100.0, r.bottom() - 30.0), (150.0, 31.0));
    assert!(solid(&ui, "identity"), "only the line that is typed in counts");
    ui.look((r.x + 100.0, line), (800.0, 31.0));
    assert!(solid(&ui, "attention"), "what needs the user is always seen");
}

#[test]
fn focus_and_fit_use_the_space_between_the_bars() {
    let mut ui = Ui::new();
    let id = ui.add("one", &["idle"], 100.0);
    ui.add("two", &["idle"], 1400.0);
    for size in windows() {
        ui.resize(size);
        ui.app.focus_session(&id);
        ui.settle();
        ui.assert_clear_of_bars(ui.rect(&id), &format!("after Focus at {size:?}"));
        assert_eq!(ui.corner_is_a_row(), size.x < 1100.0 || size.y < 700.0, "{size:?}");
        ui.app.fit_all();
        ui.settle();
        let all = ui.app.doc.current().content().unwrap();
        ui.assert_clear_of_bars(all, &format!("after Fit all at {size:?}"));
    }
}

#[test]
fn a_large_terminal_gets_all_the_space_between_the_bars() {
    let mut ui = Ui::new();
    let id = ui.add_at("one", &["idle"], Rect::new(0.0, 0.0, 2000.0, 1600.0));
    for (size, free) in [
        (vec2(1600.0, 1000.0), (12.0, 56.0, 1380.0, 944.0)),
        (vec2(960.0, 600.0), (12.0, 56.0, 948.0, 544.0)),
    ] {
        ui.resize(size);
        ui.app.focus_session(&id);
        ui.settle();
        let at = ui.shown_at(ui.rect(&id));
        assert!((at.top() - free.1).abs() < 0.5 && (at.bottom() - free.3).abs() < 0.5, "{size:?}: {at:?}");
        assert!((at.center().x - (free.0 + free.2) / 2.0_f32).abs() < 0.5, "{size:?}: {at:?}");
    }
    // The map that the user opened takes its place too.
    ui.press_map();
    ui.app.focus_session(&id);
    ui.settle();
    assert!(!ui.corner_is_a_row());
    ui.assert_clear_of_bars(ui.rect(&id), "with the map open");
}

#[test]
fn a_terminal_brought_into_view_is_clear_of_the_corner() {
    let mut ui = Ui::new();
    let id = ui.add("one", &["idle"], 100.0);
    let other = ui.add("two", &["idle"], 100.0 + SIZE.0 + 24.0);
    ui.app.activate(Some(&id));
    ui.settle();
    let r = ui.rect(&other);
    // The other one is under the panel, and all of it is in the window.
    ui.look((r.right(), r.bottom()), (1580.0, 940.0));
    ui.app.trigger(Action::GoRight);
    ui.settle();
    assert_eq!(ui.app.selected(), std::slice::from_ref(&other));
    ui.assert_clear_of_bars(r, "after a step to it");
}

#[test]
fn another_scale_places_the_bars_without_more_input() {
    let mut ui = Ui::new();
    let id = ui.add("one", &["idle"], 100.0);
    ui.app.select(vec![id]);
    ui.app.test_counts = Some(3);
    ui.settle();
    // The same window on monitors with other scales.
    for scale in [2.0, 1.0, 1.5, 1.25] {
        ui.ctx.set_pixels_per_point(scale);
        ui.size = vec2(1920.0, 1080.0) / scale;
        ui.frame(vec![]);
        for _ in 0..6 {
            if ui.next_frame.is_zero() {
                ui.frame(vec![]);
            }
        }
        ui.assert_bars_apart(&format!("at {scale}"));
        assert_eq!(ui.corner_is_a_row(), scale == 2.0, "{scale}");
    }
}

#[test]
fn a_map_hidden_under_a_held_pointer_lets_the_corner_shrink_later() {
    let mut ui = Ui::new();
    let id = ui.add("one", &["idle"], 100.0);
    ui.app.activate(Some(&id));
    ui.settle();
    let map = ui.bar("minimap").min + vec2(20.0, 20.0);
    ui.button(map, PointerButton::Primary, true);
    ui.key(Key::M, CTRL_SHIFT);
    ui.button(pos2(300.0, 300.0), PointerButton::Primary, false);
    ui.settle();
    ui.app.activate(Some(&id));
    let r = ui.rect(&id);
    ui.look((r.right(), r.bottom()), (1450.0, 960.0));
    assert!(ui.corner_is_a_row());
}

#[test]
fn focus_leaves_the_line_of_starts_free() {
    let mut ui = Ui::new();
    let id = ui.add_at("one", &["idle"], Rect::new(0.0, 0.0, 2000.0, 1600.0));
    let missing = Kind::Custom { program: "missing-tool".into(), args: vec![] };
    let ids = ["a", "b"].map(|n| ui.place(n, missing.clone(), None, Rect::new(0.0, 2000.0, 336.0, 252.0)));
    ui.app.start_several(ids.to_vec());
    ui.wait_text("could not start");
    ui.settle();
    ui.app.focus_session(&id);
    ui.settle();
    let at = ui.shown_at(ui.rect(&id));
    assert!(!ui.bar("launch").intersects(at.shrink(0.5)), "{:?} {at:?}", ui.bar("launch"));
}
