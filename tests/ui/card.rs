//! Terminal cards: what they show at each size.

use std::path::PathBuf;

use eframe::egui::epaint::Shape;
use eframe::egui::{self, Rect, pos2, vec2};
use orbit::app::App;
use orbit::app::status::Kind as Status;
use orbit::geometry::{Camera, Detail, point};
use orbit::theme;

use super::Ui;

const LONG: &str = "Replace the checkout address validation with a shared service";

/// The card on screen, in points.
fn frame(ui: &Ui, id: &str) -> Rect {
    let r = ui.app.doc.current().camera.rect_to_screen(ui.rect(id));
    Rect::from_min_size(pos2(r.x as f32, r.y as f32), vec2(r.w as f32, r.h as f32))
}

/// A folder that looks like a repository.
fn repo(ui: &Ui, name: &str, branch: &str) -> PathBuf {
    let dir = ui.dir.join(name);
    for part in ["objects", "refs"] {
        std::fs::create_dir_all(dir.join(".git").join(part)).unwrap();
    }
    std::fs::write(dir.join(".git/HEAD"), format!("ref: refs/heads/{branch}\n")).unwrap();
    dir
}

fn is_time(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_digit()) && text.ends_with(['s', 'm'])
}

/// A text with what its letters cover and its size.
fn word(s: &Shape) -> Option<(String, Rect, f32)> {
    let Shape::Text(t) = s else { return None };
    Some((t.galley.text().to_owned(), s.visual_bounding_rect(), t.galley.job.sections[0].format.font_id.size))
}

/// The header of a card, if it has one.
fn bar(ui: &Ui, id: &str) -> Option<Rect> {
    let card = frame(ui, id);
    ui.flat().into_iter().find_map(|(_, s)| match s {
        Shape::Rect(r)
            if [theme::HEADER, theme::RAISED].contains(&r.fill)
                && r.rect.min.distance(card.min) < 1.5
                && (r.rect.width() - card.width()).abs() < 1.5 =>
        {
            Some(r.rect)
        }
        _ => None,
    })
}

/// Level a card was drawn at, told from its header: none in an overview, 28 high in a preview, following
/// the zoom in an interactive terminal. That one is as high from 72 to 85% zoom, but its text then starts
/// at most 7 points from the edge, and 9 in a preview.
fn level(ui: &Ui, id: &str) -> Detail {
    let card = frame(ui, id);
    let near = |s: &Shape| {
        matches!(s, Shape::Mesh(m) if card.contains(m.calc_bounds().center())
            && m.calc_bounds().left() < card.left() + 8.0)
    };
    let zoom = ui.app.doc.current().camera.zoom;
    match bar(ui, id) {
        None => Detail::Overview,
        Some(h) if (h.height() - 28.0_f32.min(card.height())).abs() >= 0.6 => Detail::Interactive,
        Some(_) if zoom < 0.86 && ui.flat().iter().any(|(_, s)| near(s)) => Detail::Interactive,
        Some(_) => Detail::Preview,
    }
}

fn status(a: &App, id: &str) -> Status {
    a.status(a.doc.current().session(id).unwrap()).kind
}

/// Puts the first card at the same place of the window for every zoom. Its level still depends on
/// the one before.
fn look(ui: &mut Ui, zoom: f64) {
    ui.until("the camera to rest", |a| !a.camera_flying());
    ui.app.doc.current_mut().camera =
        Camera { origin: point(100.0 - 400.0 / zoom, 100.0 - 300.0 / zoom), zoom };
    ui.frame(vec![]);
}

mod detail {
    use std::time::Duration;

    use eframe::App as _;
    use eframe::egui::{Event, Key, Modifiers, MouseWheelUnit, PointerButton};
    use orbit::app::{HEADER, PAD, Start};
    use orbit::geometry::Rect as World;
    use orbit::model::{Kind, Session, Workspace};
    use orbit::settings::Action;

    use super::super::{CTRL, fixture};
    use super::*;

    /// Clicks on the text of a terminal and types a line.
    fn say(ui: &mut Ui, id: &str, line: &str) {
        ui.click(ui.at(id, 0.5, 0.6));
        ui.text(line);
        ui.key(Key::Enter, Modifiers::NONE);
    }

    /// Cells are 17 points high at 100% zoom, so 11 pixels are 65%.
    #[test]
    fn cells_of_11_pixels_take_a_click_and_typing() {
        let mut ui = Ui::new();
        let id = ui.add("a", &["echo", "A"], 100.0);
        ui.wait(&id, "echo A ready");
        ui.app.activate(None);
        for zoom in [0.5, 0.64] {
            look(&mut ui, zoom);
            assert_eq!(level(&ui, &id), Detail::Preview, "at {zoom}");
        }
        look(&mut ui, 0.65);
        assert_eq!(level(&ui, &id), Detail::Interactive);
        say(&mut ui, &id, "typed");
        ui.wait(&id, "[A] typed");
    }

    #[test]
    fn a_denser_screen_makes_smaller_points_readable() {
        let mut ui = Ui::new();
        ui.ctx.set_pixels_per_point(1.5);
        let id = ui.add("a", &["echo", "A"], 100.0);
        ui.wait(&id, "echo A ready");
        ui.app.activate(None);
        for zoom in [0.3, 0.43] {
            look(&mut ui, zoom);
            assert_eq!(level(&ui, &id), Detail::Overview, "at {zoom}, too narrow for a preview");
        }
        look(&mut ui, 0.45);
        assert_eq!(level(&ui, &id), Detail::Interactive);
        say(&mut ui, &id, "typed");
        ui.wait(&id, "[A] typed");
    }

    #[test]
    fn the_smallest_header_holds_its_text_and_covers_no_row() {
        let mut ui = Ui::new();
        ui.ctx.set_pixels_per_point(1.5);
        let id = ui.add("a", &["echo", "A"], 100.0);
        ui.wait(&id, "echo A ready");
        look(&mut ui, 0.44);
        assert_eq!(level(&ui, &id), Detail::Interactive);
        let card = frame(&ui, &id);
        let name = ui.flat().into_iter().find_map(|(_, s)| match s {
            Shape::Text(t) if t.galley.text() == "a" => Some(t.galley.rect.translate(t.pos.to_vec2())),
            _ => None,
        });
        let (header, name) = (bar(&ui, &id).unwrap(), name.unwrap());
        assert!(header.top() <= name.top() && name.bottom() <= header.bottom(), "{name} in {header}");
        let rows = card.top() + (HEADER + PAD) as f32 * 0.44;
        assert!(header.bottom() + 1.0 <= rows + 0.1, "{header} and its line over the rows at {rows}");
    }

    #[test]
    fn the_active_terminal_keeps_the_keyboard_down_to_8_pixels() {
        let mut ui = Ui::new();
        let a = ui.add("a", &["echo", "A"], 100.0);
        let b = ui.add("b", &["echo", "B"], 500.0);
        ui.wait(&a, "echo A ready");
        ui.wait(&b, "echo B ready");
        look(&mut ui, 1.0);
        ui.click(ui.at(&a, 0.5, 0.6));
        look(&mut ui, 0.52);
        assert_eq!((level(&ui, &a), level(&ui, &b)), (Detail::Interactive, Detail::Preview));
        ui.text("small");
        ui.key(Key::Enter, Modifiers::NONE);
        ui.wait(&a, "[A] small");
        look(&mut ui, 0.42);
        assert_ne!(level(&ui, &a), Detail::Interactive, "7.1 pixels cannot be read");
    }

    /// Otherwise what is typed next would be lost, or act on the canvas for a key with a shortcut.
    #[test]
    fn a_terminal_brought_into_view_takes_typing_in_small_text() {
        let mut ui = Ui::new();
        ui.app.settings.blocks.readable.cell = 24.0;
        let old = ui.add("a", &["echo", "A"], 100.0);
        ui.wait(&old, "echo A ready");
        ui.app.activate(None);
        look(&mut ui, 0.8);
        assert_eq!(level(&ui, &old), Detail::Preview);
        // The camera does not move for a new terminal that is already in view.
        let kind = Kind::Custom { program: fixture(), args: vec!["echo".into(), "B".into()] };
        let new = Session::new("b", kind, None, World::new(500.0, 100.0, 336.0, 252.0));
        let new = ui.app.add_session(new, Start::Fresh);
        ui.wait(&new, "echo B ready");
        ui.text("new");
        ui.key(Key::Enter, Modifiers::NONE);
        ui.wait(&new, "[B] new");

        look(&mut ui, 0.3);
        ui.app.focus_session(&old);
        ui.frame(vec![]);
        ui.text("focused");
        ui.key(Key::Enter, Modifiers::NONE);
        ui.wait(&old, "[A] focused");
        assert!(ui.app.doc.current().camera.zoom <= 1.25, "21 pixels");
    }

    #[test]
    fn a_click_on_a_preview_leaves_it_so_that_a_second_one_can_focus_it() {
        let mut ui = Ui::new();
        let id = ui.add("a", &["echo", "A"], 100.0);
        ui.wait(&id, "echo A ready");
        ui.app.activate(None);
        look(&mut ui, 0.55);
        let at = ui.at(&id, 0.5, 0.6);
        ui.click(at);
        ui.frame(vec![]);
        assert_eq!(level(&ui, &id), Detail::Preview);
        ui.button(at, PointerButton::Primary, true);
        ui.button(at, PointerButton::Primary, false);
        ui.settle();
        assert_eq!(ui.app.doc.current().camera.zoom, 1.25);
    }

    #[test]
    fn buttons_of_a_low_header_do_not_cover_the_first_row() {
        let mut ui = Ui::new();
        ui.ctx.set_pixels_per_point(2.0);
        let id = ui.add("a", &["echo", "A"], 100.0);
        ui.wait(&id, "echo A ready");
        look(&mut ui, 0.33);
        assert_eq!(level(&ui, &id), Detail::Interactive);
        let card = frame(&ui, &id);
        let row = card.top() + (HEADER + PAD) as f32 * 0.33;
        ui.click(pos2(card.right() - 11.0, row + 1.0));
        ui.frame(vec![]);
        assert!(!ui.app.dialog_open(), "a click on the first row asks to close the terminal");
        ui.click(pos2(card.right() - 11.0, card.top() + 6.0));
        ui.frame(vec![]);
        assert!(ui.app.dialog_open(), "the button works");
    }

    #[test]
    fn another_workspace_does_not_change_the_level() {
        let mut ui = Ui::new();
        let a = ui.add("a", &["echo", "A"], 100.0);
        ui.wait(&a, "echo A ready");
        ui.app.doc.workspaces.push(Workspace::new("Second"));
        ui.app.doc.active = 1;
        let b = ui.add("b", &["echo", "B"], 100.0);
        ui.wait(&b, "echo B ready");
        ui.app.activate(None);
        look(&mut ui, 0.62);
        ui.app.doc.active = 0;
        look(&mut ui, 1.0);
        assert_eq!(level(&ui, &a), Detail::Interactive);
        ui.app.doc.active = 1;
        ui.frame(vec![]);
        assert_eq!(level(&ui, &b), Detail::Preview);
    }

    #[test]
    fn without_animations_the_active_terminal_also_waits_for_the_zoom_to_end() {
        let mut ui = Ui::new();
        let id = ui.add("a", &["echo", "A"], 100.0);
        ui.wait(&id, "echo A ready");
        look(&mut ui, 1.0);
        ui.modifiers = CTRL;
        ui.frame(vec![
            Event::PointerMoved(pos2(400.0, 300.0)),
            Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta: vec2(0.0, -8.0),
                modifiers: CTRL,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
            },
        ]);
        ui.modifiers = Modifiers::NONE;
        assert!(ui.app.doc.current().camera.zoom < 0.3);
        assert!(!ui.app.camera_flying() || level(&ui, &id) == Detail::Interactive);
        look(&mut ui, 0.25);
        assert_eq!(level(&ui, &id), Detail::Overview);
    }

    #[test]
    fn a_flight_changes_the_level_once_at_its_end() {
        let mut ui = Ui::new();
        let a = ui.add("a", &["echo", "A"], 100.0);
        let b = ui.add("b", &["echo", "B"], 500.0);
        ui.wait(&a, "echo A ready");
        ui.wait(&b, "echo B ready");
        look(&mut ui, 1.0);
        ui.click(ui.at(&a, 0.5, 0.6));
        look(&mut ui, 0.2);
        ui.app.settings.reduced_motion = false;
        ui.app.fit_all();
        let (mut active, mut other) = (vec![], vec![]);
        ui.until_drawn("the end of the flight", |ui| {
            let flying = ui.app.camera_flying();
            active.push(level(ui, &a));
            other.push(level(ui, &b));
            assert!(!flying || other.last() == Some(&Detail::Overview), "changed during the flight");
            !flying && other.last() == Some(&Detail::Interactive)
        });
        assert!(active.len() > 4, "the flight was seen");
        for seen in [&mut active, &mut other] {
            seen.dedup();
            assert_eq!(*seen, [Detail::Overview, Detail::Interactive]);
        }
    }

    #[test]
    fn a_card_that_comes_into_view_has_the_level_of_the_destination() {
        let mut ui = Ui::new();
        let id = ui.add("a", &["echo", "A"], 100.0);
        // Makes the flight end at 68%, before the zoom at which the header tells nothing.
        ui.add("b", &["echo", "B"], 1728.0);
        ui.wait(&id, "echo A ready");
        ui.app.doc.current_mut().camera = Camera { origin: point(9000.0, 100.0), zoom: 0.2 };
        ui.frame(vec![]);
        ui.app.settings.reduced_motion = false;
        ui.app.fit_all();
        let mut seen = vec![];
        ui.until_drawn("the end of the flight", |ui| {
            if frame(ui, &id).intersects(Rect::from_min_size(pos2(0.0, 0.0), ui.size)) {
                seen.push(level(ui, &id));
            }
            !ui.app.camera_flying()
        });
        assert!(seen.len() > 2, "the card was seen before the end");
        seen.dedup();
        assert_eq!(seen, [Detail::Interactive]);
    }

    /// Inside the margin of a limit the level depends on the one before, which a new card lacks.
    #[test]
    fn a_card_that_comes_into_view_looks_like_the_others() {
        let mut ui = Ui::new();
        let a = ui.add("a", &["echo", "A"], 100.0);
        let b = ui.add("b", &["echo", "B"], 1500.0);
        ui.wait(&a, "echo A ready");
        ui.wait(&b, "echo B ready");
        ui.app.activate(None);
        for (before, seen) in [(1.0, Detail::Interactive), (0.55, Detail::Preview)] {
            look(&mut ui, 1.0);
            look(&mut ui, before);
            // Only the first one is in view.
            ui.app.doc.current_mut().camera.origin.x = 100.0 - 1500.0 / before;
            ui.frame(vec![]);
            look(&mut ui, 0.62);
            assert_eq!((level(&ui, &a), level(&ui, &b)), (seen, seen), "from {before}");
        }
    }

    #[test]
    fn a_card_is_not_drawn_in_another_form_while_it_is_resized() {
        let mut ui = Ui::new();
        let id = ui.add("a", &["echo", "A"], 100.0);
        ui.wait(&id, "echo A ready");
        ui.app.activate(None);
        look(&mut ui, 0.5);
        look(&mut ui, 0.57);
        let corner = frame(&ui, &id).max;
        std::thread::sleep(Duration::from_millis(420));
        ui.frame(vec![Event::PointerMoved(corner)]);
        ui.button(corner, PointerButton::Primary, true);
        let to = corner - vec2(80.0, 0.0);
        for i in 1..=4 {
            ui.frame(vec![Event::PointerMoved(corner + (to - corner) * (i as f32 / 4.0))]);
            assert_eq!(level(&ui, &id), Detail::Preview);
        }
        assert!(frame(&ui, &id).width() < 154.0);
        ui.button(to, PointerButton::Primary, false);
        assert_eq!(level(&ui, &id), Detail::Overview, "too narrow for a preview");
    }

    /// It keeps its level, so it can be much smaller than that level needs.
    #[test]
    fn a_card_that_shrinks_in_a_flight_draws_nothing_outside_itself() {
        let mut ui = Ui::new();
        let kind = Kind::Custom { program: "orbit-no-such-program".into(), args: vec![] };
        let near = Session::new("near", kind.clone(), None, World::new(100.0, 100.0, 336.0, 252.0));
        let far = Session::new("far", kind, None, World::new(30_000.0, 100.0, 336.0, 252.0));
        let id = ui.app.add_session(near, Start::Fresh);
        look(&mut ui, 1.0);
        ui.until_drawn("the failure", |ui| ui.texts("Try again").len() == 1);
        ui.app.add_session(far, Start::Fresh);
        look(&mut ui, 1.0);
        ui.app.settings.reduced_motion = false;
        ui.app.fit_all();
        let mut smallest = f32::INFINITY;
        ui.until_drawn("the end of the flight", |ui| {
            let card = frame(ui, &id);
            smallest = smallest.min(card.width());
            for (clip, s) in ui.flat() {
                let r = s.visual_bounding_rect().intersect(clip);
                if let Shape::Text(t) = s
                    && ["Try again", "near", "This terminal could not start"].contains(&t.galley.text())
                    && r.is_positive()
                {
                    assert!(card.expand(1.0).contains_rect(r), "{} in {card}: {r}", t.galley.text());
                }
            }
            !ui.app.camera_flying()
        });
        assert!(smallest < 40.0, "{smallest}");
    }

    #[test]
    fn the_user_chooses_the_readable_size() {
        let mut ui = Ui::new();
        let id = ui.add("a", &["echo", "A"], 100.0);
        ui.wait(&id, "echo A ready");
        ui.app.activate(None);
        // Pixels, zoom that is not enough, zoom that is. The last value is out of range: 24.
        for (cell, less, enough) in [(16.0, 0.9, 0.95), (8.0, 0.46, 0.48), (500.0, 1.4, 1.42)] {
            look(&mut ui, 0.2);
            ui.app.settings.blocks.readable.cell = cell;
            look(&mut ui, less);
            assert_ne!(level(&ui, &id), Detail::Interactive, "{cell} pixels at {less}");
            look(&mut ui, enough);
            assert_eq!(level(&ui, &id), Detail::Interactive, "{cell} pixels at {enough}");
        }
    }

    #[test]
    fn the_readable_size_is_in_the_settings_and_is_saved() {
        let mut ui = Ui::new();
        assert_eq!(ui.app.settings.blocks.readable.cell, 11.0, "a file from before this setting");
        ui.show(Action::Settings);
        ui.click_text("Terminal");
        // Without its unit once it has the keyboard.
        ui.tab_to("11");
        ui.text("16");
        ui.key(Key::Enter, Modifiers::NONE);
        assert_eq!(ui.app.settings.blocks.readable.cell, 16.0);
        let dir = ui.dir.clone();
        ui.app.on_exit(None);
        assert_eq!(Ui::open(dir).app.settings.blocks.readable.cell, 16.0);
    }

    #[test]
    fn zooming_through_every_level_never_resizes_the_program() {
        let mut ui = Ui::new();
        let id = ui.add("size", &["size", "30"], 100.0);
        ui.wait(&id, "size 40x12");
        ui.app.activate(None);
        look(&mut ui, 1.0);
        let at = egui::pos2(400.0, 300.0);
        let mut seen = vec![level(&ui, &id)];
        for lines in [-1.0; 8].into_iter().chain([1.0; 8]) {
            ui.wheel(at, lines, CTRL);
            seen.push(level(&ui, &id));
        }
        seen.dedup();
        use Detail::*;
        assert_eq!(seen, [Interactive, Preview, Overview, Preview, Interactive]);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(ui.screen(&id).matches("size ").count(), 1);
    }
}

mod header;
mod overview;
mod preview;
mod resume;
