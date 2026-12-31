//! Plain text and sticky notes.

use std::sync::Arc;

use eframe::App as _;
use eframe::egui::epaint::text::PlacedRow;
use eframe::egui::epaint::{Shape, Vertex};
use eframe::egui::{Event, Galley, Key, Modifiers, Pos2, Vec2, pos2};
use orbit::geometry::{Camera, Rect, point};
use orbit::model::Template;
use orbit::objects::{Content, MAX_TEXT, Note, Object, Text, TextSize};
use orbit::settings::Action;

use crate::canvas::objects::{double_click, double_click_on, says};
use crate::{CTRL, Ui};

const FREE: Pos2 = pos2(1100.0, 650.0);

fn add(ui: &mut Ui, note: Note, rect: Rect) -> String {
    let o = Object::new(Content::Text(note), rect);
    let id = o.id.clone();
    ui.app.doc.current_mut().add_object(o);
    ui.frame(vec![]);
    id
}

fn plain(text: &str) -> Note {
    Text::new(text).unwrap().into()
}

fn at(x: f64) -> Rect {
    Rect::new(x, 300.0, 240.0, 160.0)
}

fn note<'a>(ui: &'a Ui, id: &str) -> &'a Note {
    let Content::Text(note) = &ui.app.doc.current().object(id).unwrap().content else { panic!("{id}") };
    note
}

/// The only object there is.
fn only(ui: &Ui) -> String {
    let [o] = &ui.app.doc.current().objects[..] else { panic!("one object") };
    o.id.clone()
}

fn act(ui: &mut Ui, action: Action) {
    ui.app.trigger(action);
    ui.frame(vec![]);
}

fn choose(ui: &mut Ui, id: &str, menu: &str, entry: &str) {
    ui.menu_at(ui.at(id, 0.5, 0.5));
    ui.click_text(menu);
    ui.click_text(entry);
}

#[test]
fn the_menu_of_empty_space_makes_plain_text_and_notes() {
    for (entry, colored) in [("Note", true), ("Text", false)] {
        let mut ui = Ui::new();
        // An empty workspace has a button in the middle.
        add(&mut ui, plain("there"), Rect::new(20.0, 800.0, 100.0, 60.0));
        double_click(&mut ui, FREE);
        ui.settle();
        ui.click_text(entry);
        let id = ui.app.edited().expect(entry).to_owned();
        assert_eq!(note(&ui, &id).accent.is_some(), colored, "{entry}");
        ui.text("idea");
        assert_eq!(says(&ui, &id), "idea");
    }
}

#[test]
fn the_shortcut_makes_a_note_and_does_not_write_its_letter() {
    let mut ui = Ui::new();
    ui.letter(Key::N, "n");
    ui.settle();
    let id = only(&ui);
    assert_eq!((ui.app.edited(), says(&ui, &id)), (Some(id.as_str()), String::new()));
    ui.letter(Key::N, "n");
    assert_eq!(says(&ui, &only(&ui)), "n", "a letter like any other in a note");
    ui.key(Key::Escape, Modifiers::NONE);
    assert_eq!(ui.app.edited(), None);
}

#[test]
fn what_is_typed_goes_either_to_the_terminal_or_to_the_note() {
    let mut ui = Ui::new();
    let t = ui.add("t", &["raw"], 100.0);
    ui.wait(&t, "raw ready");
    let idle = ui.screen(&t);
    ui.app.activate(Some(&t));
    ui.frame(vec![]);
    ui.letter(Key::N, "n");
    ui.until("the letter", |a| a.terminal(&t).unwrap().screen_text() != idle);
    assert!(ui.app.doc.current().objects.is_empty(), "the letter was for the terminal");
    let before = ui.screen(&t);
    ui.app.activate(None);
    ui.letter(Key::N, "n");
    ui.settle();
    ui.text("words");
    ui.key(Key::Enter, Modifiers::NONE);
    std::thread::sleep(std::time::Duration::from_millis(200));
    ui.frame(vec![]);
    assert_eq!((says(&ui, &only(&ui)), ui.screen(&t)), ("words\n".to_owned(), before));
}

#[test]
fn the_menu_of_the_canvas_makes_a_note_where_it_was_opened() {
    // Near an edge the menu opens on the other side of the click.
    for at in [FREE, pos2(900.0, 850.0), pos2(1580.0, 300.0)] {
        let mut ui = Ui::new();
        add(&mut ui, plain("there"), Rect::new(20.0, 800.0, 100.0, 60.0));
        ui.menu_at(at);
        ui.click_text("New note");
        let id = ui.app.edited().expect("a note").to_owned();
        ui.app.doc.current_mut().camera = Camera::default();
        let r = ui.rect(&id);
        assert!(r.contains(point(at.x.into(), at.y.into())), "{at}: {r:?}");
    }
}

#[test]
fn a_pasted_text_becomes_a_note_in_one_step() {
    let mut ui = Ui::new();
    ui.app.test_clipboard = Some("first\r\nsecond".into());
    ui.key(Key::V, CTRL);
    let id = only(&ui);
    assert_eq!(says(&ui, &id), "first\nsecond");
    assert_eq!((ui.app.selected(), ui.app.edited()), (&[id][..], None));
    act(&mut ui, Action::Undo);
    assert!(ui.app.doc.current().objects.is_empty());
}

#[test]
fn a_text_over_the_limit_is_refused_with_a_reason() {
    let mut ui = Ui::new();
    ui.app.test_clipboard = Some("x".repeat(MAX_TEXT + 1));
    ui.key(Key::V, CTRL);
    assert!(ui.app.doc.current().objects.is_empty());
    ui.wait_text("at most 64 KB");

    let mut ui = Ui::new();
    let id = add(&mut ui, plain("kept"), at(600.0));
    double_click_on(&mut ui, &id);
    ui.key(Key::End, CTRL);
    ui.app.test_clipboard = Some("x".repeat(MAX_TEXT + 1));
    ui.key(Key::V, CTRL);
    ui.wait_text("at most 64 KB");
    assert_eq!(says(&ui, &id), "kept");
    ui.app.test_clipboard = Some("x".repeat(MAX_TEXT - 4));
    ui.key(Key::V, CTRL);
    assert_eq!(says(&ui, &id).len(), MAX_TEXT, "as much as fits");
    ui.text("y");
    assert_eq!(says(&ui, &id).len(), MAX_TEXT);
    assert!(ui.app.edited().is_some(), "the edit goes on");
}

#[test]
fn line_breaks_of_windows_are_converted_before_the_text_is_measured() {
    let mut ui = Ui::new();
    let id = add(&mut ui, plain(""), at(600.0));
    double_click_on(&mut ui, &id);
    ui.app.test_clipboard = Some("a\r\nb".into());
    ui.key(Key::V, CTRL);
    assert_eq!(says(&ui, &id), "a\nb");
    // Too long as it is, but not once converted.
    let long = "x\r\n".repeat(22_000);
    assert!(long.len() > MAX_TEXT);
    ui.app.test_clipboard = Some(long);
    ui.key(Key::V, CTRL);
    assert_eq!(says(&ui, &id).len(), 3 + 44_000);
}

#[test]
fn a_refused_paste_leaves_the_caret_where_it_was() {
    let mut ui = Ui::new();
    let id = add(&mut ui, plain("one two"), at(600.0));
    double_click_on(&mut ui, &id);
    ui.key(Key::Home, CTRL);
    // Short enough alone, too long together.
    ui.app.test_clipboard = Some("x".repeat(MAX_TEXT - 2));
    ui.key(Key::V, CTRL);
    ui.wait_text("at most 64 KB");
    ui.text("Q");
    assert_eq!(says(&ui, &id), "Qone two");
}

#[test]
fn color_and_size_change_for_all_selected_notes_in_one_step() {
    let mut ui = Ui::new();
    let (a, b) = (add(&mut ui, plain("a"), at(300.0)), add(&mut ui, plain("b"), at(700.0)));
    let other = add(&mut ui, plain("c"), at(1100.0));
    ui.app.select(vec![a.clone(), b.clone()]);
    choose(&mut ui, &a, "Text size", "Large");
    for id in [&a, &b] {
        assert_eq!(note(&ui, id).size, TextSize::Large);
    }
    assert_eq!(note(&ui, &other).size, TextSize::Small, "not selected");
    act(&mut ui, Action::Undo);
    assert!([&a, &b].iter().all(|id| note(&ui, id).size == TextSize::Small), "one step");

    let w = ui.app.doc.current_mut();
    w.object_mut(&a).unwrap().set_content(Content::Text(Note { accent: Some(1), ..plain("a") }));
    choose(&mut ui, &a, "Color", "No color");
    assert_eq!(note(&ui, &a).accent, None);
}

#[test]
fn an_edit_keeps_the_color_and_the_size() {
    let mut ui = Ui::new();
    let made = Note { size: TextSize::Medium, accent: Some(3), ..plain("") };
    let id = add(&mut ui, made.clone(), at(600.0));
    double_click_on(&mut ui, &id);
    ui.text("words");
    ui.key(Key::Escape, Modifiers::NONE);
    assert_eq!(*note(&ui, &id), Note { text: Text::new("words").unwrap(), ..made });
}

#[test]
fn a_note_shows_its_text_then_its_first_line_then_a_title() {
    let mut ui = Ui::new();
    let id = add(&mut ui, Note { accent: Some(2), ..plain("Plan\nMerge first") }, at(0.0));
    let mut shown = |zoom: f64| {
        ui.app.doc.current_mut().camera = Camera { origin: point(-400.0, 0.0), zoom };
        ui.frame(vec![]);
        let title = ui.texts("Plan");
        let r = ui.at(&id, 0.0, 0.0).y..ui.at(&id, 0.0, 1.0).y;
        let place = title.first().map(|p| (p.y - r.start) / (r.end - r.start));
        (place, ui.texts("Merge").len())
    };
    assert_eq!(shown(1.0).1, 1, "all of it");
    let (place, more) = shown(0.4);
    assert!(place.unwrap() < 0.3 && more == 0, "the first line at the top: {place:?}");
    let (place, more) = shown(0.2);
    assert!((place.unwrap() - 0.5).abs() < 0.1 && more == 0, "a title in the middle: {place:?}");
    assert_eq!(shown(0.08), (None, 0), "only a block");
}

#[test]
fn a_note_survives_a_restart_a_template_a_group_and_another_workspace() {
    let mut ui = Ui::new();
    let made = Note { size: TextSize::Large, accent: Some(5), ..plain("Décision\n日本語") };
    let id = add(&mut ui, made.clone(), at(600.0));
    ui.app.select(vec![id.clone()]);
    act(&mut ui, Action::Duplicate);
    act(&mut ui, Action::Undo);
    act(&mut ui, Action::Redo);
    let copy = ui.app.doc.current().objects[1].id.clone();
    assert_eq!(*note(&ui, &copy), made);
    ui.app.select(vec![id.clone(), copy]);
    act(&mut ui, Action::Group);
    assert!(ui.app.doc.current().object(&id).unwrap().group.is_some());
    let from_template = Template::capture("t", ui.app.doc.current()).instantiate();
    assert!(from_template.objects.iter().all(|o| o.content == Content::Text(made.clone())));

    ui.app.doc.workspaces.push(orbit::model::Workspace::new("Other"));
    let here = ui.app.view_token();
    ui.app.doc.active = 1;
    let there = ui.app.view_token();
    ui.app.doc.active = 0;
    for view in [there, here] {
        ui.app.return_to(&view);
        ui.frame(vec![]);
    }
    assert_eq!(ui.app.doc.active, 0);
    let before = ui.app.doc.current().objects.clone();
    let dir = Ui::folder();
    ui.app.on_exit(None);
    std::fs::copy(ui.dir.join("workspaces.json"), dir.join("workspaces.json")).unwrap();
    let again = Ui::open(dir);
    assert_eq!(again.app.doc.workspaces[0].objects, before);
}

/// The laid out text of every note, by what it begins with.
fn laid_out(ui: &Ui, begins: &str) -> Vec<Arc<Galley>> {
    let galley = |(_, s): (_, &Shape)| match s {
        Shape::Text(t) if t.galley.text().starts_with(begins) => Some(t.galley.clone()),
        _ => None,
    };
    ui.flat().into_iter().filter_map(galley).collect()
}

#[test]
fn only_the_edited_note_is_laid_out_again() {
    let mut ui = Ui::new();
    for i in 0..40 {
        add(&mut ui, plain(&format!("Note {i}\nmore")), Rect::new(i as f64 * 40.0, 700.0, 38.0, 100.0));
    }
    let id = add(&mut ui, plain("edited"), at(600.0));
    double_click_on(&mut ui, &id);
    let before = laid_out(&ui, "Note ");
    assert_eq!(before.len(), 40);
    ui.frame(vec![Event::Text("x".into())]);
    ui.frame(vec![]);
    let after = laid_out(&ui, "Note ");
    assert!(before.iter().zip(&after).all(|(a, b)| Arc::ptr_eq(a, b)));
    assert_ne!(says(&ui, &id), "edited");
}

/// Corner of a letter: its place in the text at zoom 1, and in the image of all letters.
type Corner = (Vec2, Pos2);

fn at_rest(ui: &Ui, begins: &str) -> Vec<Vec<Corner>> {
    let atlas = ui.ctx.fonts(|f| f.font_image_resolution()).map(|v| v as f32);
    let corners = |g: Arc<Galley>| {
        let row = |r: &PlacedRow| -> Vec<Corner> {
            let place = |v: &Vertex| (r.pos + v.pos.to_vec2()).to_vec2();
            let uv = |v: &Vertex| pos2(v.uv.x / atlas[0], v.uv.y / atlas[1]);
            r.row.visuals.mesh.vertices.iter().map(|v| (place(v), uv(v))).collect()
        };
        g.rows.iter().flat_map(row).collect()
    };
    laid_out(ui, begins).into_iter().map(corners).collect()
}

/// The same of texts that are scaled, those of `ids` from back to front.
fn in_a_zoom(ui: &Ui, ids: &[String]) -> Vec<Vec<Corner>> {
    let zoom = ui.app.doc.current().camera.zoom as f32;
    let letters = |s: &Shape| match s {
        Shape::Mesh(m) if m.vertices.iter().any(|v| v.uv != m.vertices[0].uv) => Some(m.vertices.clone()),
        _ => None,
    };
    let all: Vec<_> = ui.flat().into_iter().filter_map(|(_, s)| letters(s)).collect();
    assert_eq!(all.len(), ids.len());
    let place = |(id, all): (&String, Vec<Vertex>)| {
        let origin = ui.at(id, 0.0, 0.0) + Vec2::splat(8.0 * zoom);
        all.iter().map(|v| ((v.pos - origin) / zoom, v.uv)).collect()
    };
    ids.iter().zip(all).map(place).collect()
}

fn same(a: &[Vec<Corner>], b: &[Vec<Corner>]) -> bool {
    // Frames lie on whole pixels.
    let near = |(a, b): (&Corner, &Corner)| (a.0 - b.0).length() < 1.5 && a.1.distance(b.1) < 1e-5;
    let text = |(a, b): (&Vec<Corner>, &Vec<Corner>)| a.len() == b.len() && a.iter().zip(b).all(near);
    a.len() == b.len() && a.iter().zip(b).all(text)
}

#[test]
fn a_zoom_scales_the_letters_and_lays_nothing_out() {
    let mut ui = Ui::new();
    let mut ids = Vec::new();
    for i in 0..30 {
        let r = Rect::new(i as f64 * 50.3, 300.7, 45.0 + i as f64 * 0.7, 80.3);
        ids.push(add(&mut ui, plain(&format!("Note {i} has words to wrap in its frame")), r));
    }
    ui.settle();
    let before = at_rest(&ui, "Note");
    assert_eq!(before.len(), 30);
    // Further out letters would be smaller than they may be.
    for step in 1..=20 {
        ui.app.doc.current_mut().camera.zoom = 1.0 - f64::from(step) * 0.0065;
        ui.frame(vec![]);
        assert!(same(&in_a_zoom(&ui, &ids), &before), "step {step}");
    }
}

#[test]
fn text_is_laid_out_again_after_a_zoom() {
    let mut ui = Ui::new();
    let id = add(&mut ui, plain("Note\nmore"), at(300.0));
    let font = |ui: &Ui| laid_out(ui, "Note")[0].job.sections[0].format.font_id.size;
    ui.settle();
    let size = font(&ui);
    ui.app.doc.current_mut().camera.zoom = 1.3;
    ui.frame(vec![]);
    in_a_zoom(&ui, &[id]);
    assert!(ui.next_frame < std::time::Duration::from_secs(1), "the sharp text comes by itself");
    ui.settle();
    assert!(font(&ui) > size);
}

/// Height on screen of the first letter of the only text.
fn letter(ui: &Ui) -> f32 {
    let height = |v: &[Vertex]| {
        v[..4].iter().map(|v| v.pos.y).fold(f32::MIN, f32::max)
            - v[..4].iter().map(|v| v.pos.y).fold(f32::MAX, f32::min)
    };
    let of = |s: &Shape| match s {
        Shape::Text(t) if t.galley.text().starts_with("Note") => {
            Some(height(&t.galley.rows[0].row.visuals.mesh.vertices))
        }
        Shape::Mesh(m) if m.vertices.iter().any(|v| v.uv != m.vertices[0].uv) => Some(height(&m.vertices)),
        _ => None,
    };
    ui.flat().into_iter().find_map(|(_, s)| of(s)).expect("the text")
}

#[test]
fn letters_do_not_jump_when_a_zoom_ends() {
    for (size, to) in
        [(TextSize::Large, 1.5), (TextSize::Large, 0.5), (TextSize::Small, 0.55), (TextSize::Small, 1.9)]
    {
        let mut ui = Ui::new();
        let note = Note { size, ..plain("Note with a few words to wrap in its frame") };
        add(&mut ui, note, Rect::new(300.0, 200.0, 240.0, 160.0));
        ui.settle();
        let mut zoom = 1.0f64;
        while (zoom - to).abs() > 0.01 {
            zoom += (to - zoom).clamp(-0.02, 0.02);
            ui.app.doc.current_mut().camera.zoom = zoom;
            ui.frame(vec![]);
        }
        let during = letter(&ui);
        ui.settle();
        let after = letter(&ui);
        // One pixel for the grid that letters are drawn on.
        assert!((during - after).abs() <= 0.12 * after + 1.0, "{size:?} to {to}: {during} then {after}");
    }
}

#[test]
fn after_a_zoom_hundreds_of_texts_are_laid_out_over_several_frames() {
    let mut ui = Ui::new();
    for i in 0..200 {
        let r = Rect::new((i % 20) as f64 * 70.0, (i / 20) as f64 * 60.0, 66.0, 56.0);
        add(&mut ui, plain(&format!("Note {i} has words")), r);
    }
    ui.settle();
    ui.app.doc.current_mut().camera.zoom = 1.05;
    ui.frame(vec![]);
    std::thread::sleep(std::time::Duration::from_millis(100));
    let mut sharp = vec![0];
    for _ in 0..10 {
        ui.frame(vec![]);
        sharp.push(laid_out(&ui, "Note").len());
        if sharp.last() == Some(&200) {
            break;
        }
        assert!(ui.next_frame < std::time::Duration::from_millis(20), "the rest comes by itself: {sharp:?}");
    }
    assert_eq!(sharp.last(), Some(&200));
    assert!(sharp.windows(2).all(|w| w[1] - w[0] <= 60), "{sharp:?}");
}

#[test]
fn texts_that_come_to_be_read_are_laid_out_over_several_frames() {
    let mut ui = Ui::new();
    for i in 0..200 {
        let r = Rect::new((i % 20) as f64 * 158.0, (i / 20) as f64 * 60.0, 150.0, 56.0);
        add(&mut ui, plain(&format!("Note {i}\nhas words")), r);
    }
    let set = |ui: &mut Ui, zoom: f64| {
        ui.app.doc.current_mut().camera.zoom = zoom;
        ui.frame(vec![]);
    };
    set(&mut ui, 0.49);
    ui.settle();
    // The second time, the layouts of the first are gone.
    for turn in 0..2 {
        let mut whole = vec![0];
        for _ in 0..10 {
            set(&mut ui, 0.505);
            let all = laid_out(&ui, "Note");
            assert_eq!(all.len(), 200, "each note shows its beginning at least");
            whole.push(all.iter().filter(|g| g.text().contains('\n')).count());
            if whole.last() == Some(&200) {
                break;
            }
            assert!(
                ui.next_frame < std::time::Duration::from_millis(20),
                "the rest comes by itself: {whole:?}"
            );
        }
        assert_eq!(whole.last(), Some(&200), "turn {turn}");
        assert!(whole.windows(2).all(|w| w[1] - w[0] <= 60), "turn {turn}: {whole:?}");
        for _ in 0..3 {
            set(&mut ui, 0.49);
        }
    }
}

#[test]
fn a_long_line_of_narrow_letters_ends_with_an_ellipsis() {
    let mut ui = Ui::new();
    add(&mut ui, plain(&".".repeat(900)), Rect::new(0.0, 0.0, 640.0, 300.0));
    for zoom in [0.4, 0.33, 0.21, 0.11] {
        ui.app.doc.current_mut().camera.zoom = zoom;
        ui.frame(vec![]);
        assert!(
            ui.flat().iter().any(|(_, s)| matches!(s, Shape::Text(t) if t.galley.text() == "…")),
            "{zoom}"
        );
    }
}

#[test]
fn a_cut_first_line_is_not_laid_out_again_during_a_zoom() {
    let mut ui = Ui::new();
    let id = add(&mut ui, plain("Note with a first line that is much too long for it"), at(0.0));
    for (from, level) in [(0.45, "first line"), (0.28, "title")] {
        let mut last: Option<Arc<Galley>> = None;
        for step in 0..15 {
            ui.app.doc.current_mut().camera =
                Camera { origin: point(-400.0, 0.0), zoom: from - f64::from(step) * 0.007 };
            ui.frame(vec![]);
            let [line] = &laid_out(&ui, "Note")[..] else { panic!("{level}: one line") };
            assert!(last.is_none_or(|l| Arc::ptr_eq(&l, line)), "{level}, step {step}");
            last = Some(line.clone());
            // The ellipsis ends inside the frame.
            let dots = ui.flat().into_iter().find_map(|(_, s)| match s {
                Shape::Text(t) if t.galley.text() == "…" => Some(t.visual_bounding_rect()),
                _ => None,
            });
            let dots = dots.unwrap_or_else(|| panic!("{level}: an ellipsis"));
            assert!(dots.right() <= ui.at(&id, 1.0, 0.0).x, "{level}, step {step}: {dots}");
        }
    }
}

/// Run by hand, in release: `cargo test --release --test ui notes::speed -- --ignored --nocapture`.
/// Without the time to send the shapes to the graphics card.
#[test]
#[ignore = "a measurement"]
fn speed() {
    fn time(ui: &mut Ui, mut step: impl FnMut(&mut Ui)) -> f64 {
        let start = std::time::Instant::now();
        step(ui);
        start.elapsed().as_secs_f64() * 1000.0
    }
    fn say(what: &str, mut all: Vec<f64>) {
        all.sort_by(f64::total_cmp);
        let at = |part: f64| all[(all.len() as f64 * part) as usize];
        println!("{what}: median {:.2}, p99 {:.2}, longest {:.2} ms", at(0.5), at(0.99), all[all.len() - 1]);
    }
    let words = "The shared service checks postal codes, so this form does not. ".repeat(4);
    for (level, w, h, near, far) in [
        ("all of the text", 60.0, 46.0, 1.0, 0.55),
        ("first line", 240.0, 160.0, 0.48, 0.32),
        ("title", 240.0, 160.0, 0.28, 0.17),
    ] {
        let mut ui = Ui::new();
        for i in 0..500 {
            let r = Rect::new((i % 25) as f64 * 62.0, (i / 25) as f64 * 48.0, w, h);
            add(&mut ui, Note { accent: Some((i % 6) as u8), ..plain(&format!("{i} {words}")) }, r);
        }
        let set = |ui: &mut Ui, zoom: f64| {
            ui.app.doc.current_mut().camera.zoom = zoom;
            ui.frame(vec![]);
        };
        set(&mut ui, near);
        ui.settle();
        say(
            &format!("500 notes, {level}, at rest"),
            (0..200).map(|_| time(&mut ui, |ui| ui.frame(vec![]))).collect(),
        );
        let (mut moving, mut after) = (Vec::new(), Vec::new());
        for turn in 0..6 {
            for step in 1..=40 {
                let part = f64::from(if turn % 2 == 0 { step } else { 40 - step }) / 40.0;
                moving.push(time(&mut ui, |ui| set(ui, near * (far / near).powf(part))));
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            after.extend((0..12).map(|_| time(&mut ui, |ui| ui.frame(vec![]))));
        }
        say(&format!("500 notes, {level}, zooming"), moving);
        say(&format!("500 notes, {level}, just after"), after);
    }
    // From the first line to all of the text and back, and into a far part of the canvas.
    for (what, w, h, columns, from, to) in [
        ("500 notes, over the threshold", 120.0, 90.0, 25, 0.49, 0.505),
        ("170 large notes, over the threshold", 240.0, 160.0, 13, 0.49, 0.505),
        ("500 notes, a jump from 2.0 to 0.52", 120.0, 90.0, 25, 2.0, 0.52),
    ] {
        let mut ui = Ui::new();
        for i in 0..if columns == 25 { 500 } else { 169 } {
            let r = Rect::new((i % columns) as f64 * (w + 4.0), (i / columns) as f64 * (h + 4.0), w, h);
            add(&mut ui, Note { accent: Some((i % 6) as u8), ..plain(&format!("{i} {words}")) }, r);
        }
        // The slowest step, by its median of several turns: other programs slow down single frames.
        let mut steps = vec![Vec::new(); 28];
        for _ in 0..9 {
            for (n, all) in steps.iter_mut().enumerate() {
                all.push(time(&mut ui, |ui| {
                    ui.app.doc.current_mut().camera.zoom = if n < 14 { from } else { to };
                    ui.frame(vec![]);
                }));
            }
        }
        let median = |mut all: Vec<f64>| {
            all.sort_by(f64::total_cmp);
            all[all.len() / 2]
        };
        let medians: Vec<f64> = steps.into_iter().map(median).collect();
        let slowest = |all: &[f64]| all.iter().copied().fold(0.0, f64::max);
        println!(
            "{what}: slowest step out {:.2}, in {:.2} ms",
            slowest(&medians[..14]),
            slowest(&medians[14..])
        );
    }
    for length in [10_000, 65_000] {
        let mut ui = Ui::new();
        let long = add(&mut ui, plain(&words.repeat(300)[..length]), Rect::new(300.0, 200.0, 600.0, 500.0));
        double_click_on(&mut ui, &long);
        say(
            &format!("typing in {length} characters"),
            (0..200).map(|_| time(&mut ui, |ui| ui.text("x"))).collect(),
        );
    }
}

#[test]
fn enter_edits_the_selected_note_and_escape_leaves_it() {
    let mut ui = Ui::new();
    let id = add(&mut ui, Note { accent: Some(2), ..plain("") }, at(600.0));
    ui.app.select(vec![id.clone()]);
    ui.frame(vec![]);
    ui.key(Key::Enter, Modifiers::NONE);
    assert_eq!((ui.app.edited(), says(&ui, &id)), (Some(id.as_str()), String::new()), "no line break");
    ui.text("words");
    ui.key(Key::Escape, Modifiers::NONE);
    assert_eq!((ui.app.edited(), says(&ui, &id)), (None, "words".to_owned()));
    assert_eq!(ui.app.selected(), [id], "ready for the next key");
}
