//! Header of a terminal: its fields, its signs, its buttons.

use std::path::PathBuf;

use eframe::egui::{Color32, Event, Key, Modifiers, PointerButton};
use orbit::app::status::Kind as Status;
use orbit::app::{HEADER, PAD, Start};
use orbit::geometry::Rect as World;
use orbit::model::{Kind, Session};
use orbit::settings::Action;

use super::super::{CTRL, CTRL_SHIFT, tool};
use super::*;

const LONG: &str = "Replace the checkout address validation with a shared service";

/// A folder that looks like a repository.
fn repo(ui: &Ui, name: &str, branch: &str) -> PathBuf {
    let dir = ui.dir.join(name);
    for part in ["objects", "refs"] {
        std::fs::create_dir_all(dir.join(".git").join(part)).unwrap();
    }
    std::fs::write(dir.join(".git/HEAD"), format!("ref: refs/heads/{branch}\n")).unwrap();
    dir
}

/// A session of the fixture in the state of this scene, 640 points wide.
fn agent(ui: &mut Ui, name: &str, scene: &str, state: Status, x: f64) -> String {
    let dir = repo(ui, "storefront", "feat/checkout");
    // Wide enough at first for every field.
    let mut s = Session::new(name, Kind::Claude, Some(dir), World::new(x, 100.0, 1200.0, 252.0));
    s.env.insert("ORBIT_FIXTURE_SCENE".into(), scene.into());
    let id = ui.app.add_session(s, Start::Fresh);
    ui.app.doc.current_mut().camera = Camera::default();
    ui.until("the state", |a| a.status(a.doc.current().session(&id).unwrap()).kind == state);
    ui.until_drawn("the branch", |ui| words(ui, &id).iter().any(|w| w.0.contains("feat/checkout")));
    width(ui, &id, 640.0);
    id
}

fn bar(ui: &Ui, id: &str) -> Rect {
    super::bar(ui, id).expect("the card has a header")
}

/// What is drawn in the header, over its background.
fn inside(ui: &Ui, id: &str) -> Vec<Shape> {
    let bar = bar(ui, id);
    let same = |c: Rect| c.min.distance(bar.min) < 0.1 && c.max.distance(bar.max) < 0.1;
    ui.flat().into_iter().filter(|(clip, _)| same(*clip)).map(|(_, s)| s.clone()).collect()
}

/// Texts from left to right, with what their letters cover.
fn words(ui: &Ui, id: &str) -> Vec<(String, Rect, f32)> {
    let word = |s: Shape| match &s {
        Shape::Text(t) => {
            let size = t.galley.job.sections[0].format.font_id.size;
            Some((t.galley.text().to_owned(), s.visual_bounding_rect(), size))
        }
        _ => None,
    };
    let mut all: Vec<_> = inside(ui, id).into_iter().filter_map(word).collect();
    all.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
    all
}

fn color(s: &Shape) -> Option<Color32> {
    match s {
        Shape::Path(p) => match p.stroke.color {
            egui::epaint::ColorMode::Solid(c) => Some(c),
            egui::epaint::ColorMode::UV(_) => None,
        },
        Shape::LineSegment { stroke, .. } => Some(stroke.color),
        Shape::Circle(c) if c.fill == Color32::TRANSPARENT => Some(c.stroke.color),
        Shape::Circle(c) => Some(c.fill),
        Shape::Rect(r) => Some(r.stroke.color),
        _ => None,
    }
}

/// What the signs of this color cover, if there are any.
fn sign(ui: &Ui, id: &str, of: Color32) -> Option<Rect> {
    let own = inside(ui, id).into_iter().filter(|s| !matches!(s, Shape::Text(_)) && color(s) == Some(of));
    own.map(|s| s.visual_bounding_rect()).reduce(Rect::union)
}

fn is_time(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_digit()) && text.ends_with(['s', 'm'])
}

fn width(ui: &mut Ui, id: &str, points: f64) {
    ui.app.doc.current_mut().session_mut(id).unwrap().rect.w = points;
    ui.frame(vec![]);
}

#[test]
fn fields_leave_one_after_the_other_as_the_card_narrows() {
    let mut ui = Ui::new();
    let id = agent(&mut ui, "Checkout flow", "permission", Status::Permission, 100.0);
    ui.click(ui.at(&id, 0.5, 0.6));
    ui.frame(vec![Event::PointerMoved(pos2(5.0, 5.0))]);
    let mut last = [true; 5];
    for points in (150..=640).rev().step_by(10) {
        width(&mut ui, &id, points.into());
        let words = words(&ui, &id);
        let shows = |f: &dyn Fn(&str) -> bool| words.iter().any(|w| f(&w.0));
        let fields = [
            shows(&|t| t.contains("feat")),
            shows(&|t| t.contains("store")),
            shows(&is_time),
            shows(&|t| t == "Typing"),
            shows(&|t| t == "Permission"),
        ];
        assert!(fields.is_sorted(), "branch, project, time, tag, state at {points}: {fields:?}");
        assert!(fields.iter().zip(last).all(|(now, before)| *now <= before), "{fields:?} at {points}");
        last = fields;
        assert!(shows(&|t| t == "Checkout flow"), "the name at {points}: {words:?}");
        assert!(sign(&ui, &id, theme::PERMISSION).is_some(), "the sign at {points}");
        if points == 640 {
            assert_eq!(fields, [true; 5]);
        }
    }
    assert_eq!(last, [false; 5]);
}

#[test]
fn an_error_gives_up_its_cause_then_its_time_and_keeps_the_word() {
    let mut ui = Ui::new();
    let id = agent(&mut ui, LONG, "error", Status::Error, 100.0);
    ui.frame(vec![Event::PointerMoved(pos2(5.0, 5.0))]);
    let mut seen = Vec::new();
    for points in (100..=600).rev().step_by(5) {
        width(&mut ui, &id, points.into());
        let words = words(&ui, &id);
        let has = |what: &str| words.iter().any(|w| w.0 == what);
        let time = words.iter().any(|w| is_time(&w.0));
        seen.push((has("Error: Sign-in failed"), time, has("Error")));
    }
    seen.dedup();
    assert_eq!(seen, [(true, true, false), (false, true, true), (false, false, true), (false, false, false)]);
}

#[test]
fn the_project_is_shortened_before_the_name() {
    let mut ui = Ui::new();
    let id = agent(&mut ui, LONG, "permission", Status::Permission, 100.0);
    let mut whole = None;
    let (mut cut, mut beside) = (false, false);
    for points in (300..=1200).rev().step_by(20) {
        width(&mut ui, &id, points.into());
        let words = words(&ui, &id);
        // The text of a cut name is whole, only its letters are not all drawn.
        let name = words.iter().find(|w| w.0 == LONG).expect("the name").1.width();
        let shorter = name < *whole.get_or_insert(name) - 1.0;
        let project = words.iter().any(|w| w.0.contains("storefront"));
        assert!(!(shorter && project), "a cut name beside a project at {points}: {words:?}");
        cut |= shorter;
        beside |= project;
    }
    assert!(cut && beside);
}

#[test]
fn nothing_overlaps_in_a_narrow_header() {
    let mut ui = Ui::new();
    let id = agent(&mut ui, LONG, "permission", Status::Permission, 100.0);
    for owner in [false, true] {
        ui.app.activate(owner.then_some(&id));
        // The last ones are the narrowest cards that can be typed in, on a screen at 150% and at 200%.
        for (zoom, points, over) in [
            (1.0, 200.0, false),
            (1.0, 200.0, true),
            (0.8, 200.0, true),
            (0.65, 200.0, false),
            (0.65, 200.0, true),
            (0.65, 114.0, false),
            (0.65, 114.0, true),
            (0.65, 61.0, false),
            (0.65, 61.0, true),
        ] {
            look(&mut ui, zoom);
            width(&mut ui, &id, points / zoom);
            let at = if over { ui.at(&id, 0.5, 0.6) } else { pos2(5.0, 5.0) };
            ui.frame(vec![Event::PointerMoved(at)]);
            ui.frame(vec![]);
            let (bar, all) = (bar(&ui, &id), inside(&ui, &id));
            assert!((bar.width() - points as f32).abs() < 1.5);
            let texts: Vec<_> = all.iter().filter(|s| matches!(s, Shape::Text(_))).collect();
            assert!(!texts.is_empty() || points < 100.0 || (over && points < 200.0));
            let state = sign(&ui, &id, theme::PERMISSION).expect("the state sign");
            let holds = |r: Rect| r.left() >= bar.left() && r.right() <= bar.right();
            assert!(holds(state), "{state} in {bar} at {points}, hover {over}");
            if points < 100.0 {
                assert!(texts.is_empty(), "no room for a letter at {points}, hover {over}");
            }
            for t in &texts {
                let r = t.visual_bounding_rect();
                assert!(bar.contains_rect(r), "{r} in {bar} at {zoom}");
                for other in all.iter().filter(|o| !std::ptr::eq(*o, *t)) {
                    let o = other.visual_bounding_rect();
                    let behind = matches!(other, Shape::Rect(_)) && o.contains_rect(r);
                    assert!(behind || !o.intersects(r), "{r} and {o} at {zoom}, hover {over}: {other:?}");
                }
            }
        }
    }
}

/// The name has letters above and below the others.
#[test]
fn text_is_large_enough_and_whole_at_every_zoom() {
    for (scale, zooms) in [
        (1.0, &[0.65, 0.75, 0.84, 0.85, 1.0, 1.3, 3.0][..]),
        (1.5, &[0.44, 0.5, 0.65, 1.0]),
        (2.0, &[0.33, 0.4, 1.0]),
    ] {
        let mut ui = Ui::new();
        ui.ctx.set_pixels_per_point(scale);
        let id = ui.add("Edgypj", &["echo", "A"], 100.0);
        ui.wait(&id, "echo A ready");
        for &zoom in zooms {
            look(&mut ui, zoom);
            assert!(rail(&ui, &id).is_some(), "typed in at {zoom}");
            let (bar, words) = (bar(&ui, &id), words(&ui, &id));
            assert!(words.iter().any(|w| w.0 == "Edgypj"), "{words:?}");
            for (text, ink, size) in words {
                assert!((11.0..=20.0).contains(&size), "{text}: {size} at {zoom}");
                // The box around letters is rounded to whole pixels.
                let bar = bar.expand(0.5 / scale);
                assert!(bar.contains_rect(ink), "{text}: {ink} in {bar} at {zoom}, scale {scale}");
            }
        }
    }
}

#[test]
fn the_header_uses_its_strip_and_covers_no_row() {
    let mut ui = Ui::new();
    let id = ui.add("a", &["echo", "A"], 100.0);
    ui.wait(&id, "echo A ready");
    for (zoom, height) in [(0.65, 25.0), (0.75, 28.0), (0.84, 28.0), (0.85, 33.0), (1.0, 34.0), (2.0, 64.0)] {
        look(&mut ui, zoom);
        let bar = bar(&ui, &id);
        assert!((bar.height() - height).abs() < 0.6, "{} at {zoom}", bar.height());
        let rows = frame(&ui, &id).top() + (HEADER + PAD) as f32 * zoom as f32;
        assert!(bar.bottom() + 1.0 <= rows + 0.6, "{bar} and its line over the rows at {rows}");
    }
}

/// The white band on the left edge of a card.
fn rail(ui: &Ui, id: &str) -> Option<(usize, Rect)> {
    let card = frame(ui, id);
    ui.flat().into_iter().enumerate().find_map(|(i, (_, s))| match s {
        Shape::Rect(r) if r.fill == Color32::WHITE && r.rect.height() >= card.height() - 1.5 => {
            ((r.rect.left() - card.left()).abs() < 5.0).then_some((i, r.rect))
        }
        _ => None,
    })
}

/// Ends of the lines of the corners around a card.
fn corners(ui: &Ui, id: &str) -> Vec<egui::Pos2> {
    let near = frame(ui, id).expand(7.0);
    let corner = |s: &Shape| match s {
        Shape::Path(p) if color(s) == Some(theme::SELECTED) && p.points.len() == 3 => Some(p.points[1]),
        _ => None,
    };
    ui.flat().into_iter().filter_map(|(_, s)| corner(s)).filter(|p| near.contains(*p)).collect()
}

fn typing(ui: &Ui, id: &str) -> (bool, bool) {
    (rail(ui, id).is_some(), words(ui, id).iter().any(|w| w.0 == "Typing"))
}

#[test]
fn a_rail_and_a_tag_follow_the_keyboard() {
    let mut ui = Ui::new();
    let a = ui.add("a", &["echo", "A"], 100.0);
    let b = ui.add("b", &["echo", "B"], 500.0);
    ui.wait(&a, "echo A ready");
    ui.wait(&b, "echo B ready");
    look(&mut ui, 1.0);
    ui.click(ui.at(&a, 0.5, 0.6));
    assert_eq!((typing(&ui, &a), typing(&ui, &b)), ((true, true), (false, false)));
    ui.click(ui.at(&b, 0.5, 0.6));
    assert_eq!((typing(&ui, &a), typing(&ui, &b)), ((false, false), (true, true)));
    // Keys go elsewhere.
    ui.show(Action::Palette);
    assert_eq!(typing(&ui, &b), (false, false));
    ui.key(Key::Escape, Modifiers::NONE);
    ui.settle();
    assert_eq!(typing(&ui, &b), (true, true));
    // Too small to be typed in.
    look(&mut ui, 0.42);
    assert_eq!(rail(&ui, &b), None);
}

#[test]
fn the_rail_stays_over_an_alert_and_beside_the_text() {
    let mut ui = Ui::new();
    let id = agent(&mut ui, "a", "permission", Status::Permission, 100.0);
    for zoom in [1.0, 0.65, 0.48] {
        look(&mut ui, zoom);
        ui.click(ui.at(&id, 0.5, 0.6));
        let (at, rail) = rail(&ui, &id).unwrap();
        let card = frame(&ui, &id);
        assert!((rail.width() - 4.0).abs() < 0.01, "{rail} at {zoom}");
        let text = card.left() + PAD as f32 * zoom as f32;
        assert!(rail.right() < text, "{rail} on the text at {text}, zoom {zoom}");
        let border = ui.flat().iter().position(|(_, s)| match s {
            Shape::Rect(r) => {
                r.fill == Color32::TRANSPARENT
                    && r.stroke.color != Color32::TRANSPARENT
                    && r.rect.min.distance(card.min) < 1.0
                    && r.rect.max.distance(card.max) < 1.0
            }
            _ => false,
        });
        assert!(border.unwrap() < at, "the border is drawn over the rail");
    }
}

#[test]
fn corners_mean_selected_and_not_only_typed_in() {
    let mut ui = Ui::new();
    let a = ui.add("a", &["echo", "A"], 100.0);
    let b = ui.add("b", &["echo", "B"], 500.0);
    ui.wait(&a, "echo A ready");
    ui.wait(&b, "echo B ready");
    look(&mut ui, 1.0);
    ui.click(ui.at(&a, 0.5, 0.6));
    assert_eq!((corners(&ui, &a).len(), corners(&ui, &b).len()), (0, 0));
    // Typed in and selected with another one.
    ui.modifiers = CTRL;
    ui.click(ui.header(&b));
    ui.modifiers = Modifiers::NONE;
    ui.frame(vec![]);
    assert_eq!((corners(&ui, &a).len(), corners(&ui, &b).len()), (4, 4));
    assert!(typing(&ui, &a).0 && !typing(&ui, &b).0);
    // Selected alone, without the keyboard.
    ui.app.select(vec![b.clone()]);
    ui.frame(vec![]);
    assert_eq!((corners(&ui, &a).len(), corners(&ui, &b).len()), (0, 4));
    let outside = |ui: &Ui| {
        let card = frame(ui, &b);
        corners(ui, &b).iter().all(|p| !card.contains(*p))
    };
    assert!(outside(&ui));
    // Near its neighbours they would touch those of the next card.
    look(&mut ui, 0.4);
    assert_eq!(corners(&ui, &b).len(), 4);
    assert!(!outside(&ui));
}

#[test]
fn an_exit_code_is_shown_and_a_failure_stands_out() {
    let mut ui = Ui::new();
    let mut end = |name: &str, code: &str, x: f64| {
        let id = ui.add(name, &["exit", code], x);
        ui.until("the end", |a| a.status(a.doc.current().session(&id).unwrap()).kind == Status::Exited);
        id
    };
    let (good, bad) = (end("good", "0", 100.0), end("bad", "3", 500.0));
    ui.app.activate(None);
    look(&mut ui, 1.0);
    let says = |ui: &Ui, id: &str, what: &str| words(ui, id).iter().any(|w| w.0 == what);
    assert!(says(&ui, &good, "Exited, code 0"), "{:?}", words(&ui, &good));
    assert!(says(&ui, &bad, "Exited, code 3"), "{:?}", words(&ui, &bad));
    assert!(sign(&ui, &good, theme::ERROR).is_none() && sign(&ui, &bad, theme::ERROR).is_some());
    assert!(ui.app.queue().is_empty(), "an exit does not wait for an answer");
    // The inspector gives the same sign.
    let red = |ui: &Ui| ui.flat().iter().filter(|(_, s)| color(s) == Some(theme::ERROR)).count();
    for (id, more) in [(&good, 0), (&bad, 1)] {
        ui.click(ui.at(id, 0.5, 0.05));
        ui.settle();
        let before = red(&ui);
        ui.app.trigger(Action::Inspector);
        ui.settle();
        assert_eq!(red(&ui), before + more);
        ui.app.trigger(Action::Inspector);
        ui.settle();
    }
}

#[test]
fn a_header_that_did_not_change_is_not_laid_out_again() {
    let mut ui = Ui::new();
    let busy = ui.add("busy", &["tick", "20"], 100.0);
    let quiet = ui.add("quiet", &["echo", "B"], 500.0);
    ui.wait(&quiet, "echo B ready");
    ui.wait(&busy, "step 3");
    let texts = |ui: &Ui| -> Vec<_> {
        let galley = |s| if let Shape::Text(t) = s { Some(t.galley) } else { None };
        inside(ui, &quiet).into_iter().filter_map(galley).collect()
    };
    let before = texts(&ui);
    assert!(before.len() >= 2);
    for step in 0..20 {
        // The other terminal writes, the pointer moves and the camera too.
        ui.app.doc.current_mut().camera.pan(3.0, 0.0);
        ui.frame(vec![Event::PointerMoved(pos2(20.0 + step as f32, 700.0))]);
        let now = texts(&ui);
        assert_eq!(now.len(), before.len());
        assert!(now.iter().zip(&before).all(|(a, b)| std::sync::Arc::ptr_eq(a, b)), "step {step}");
    }
}

#[test]
fn hover_replaces_the_duration_with_buttons() {
    let mut ui = Ui::new();
    let id = agent(&mut ui, "a", "permission", Status::Permission, 100.0);
    ui.frame(vec![Event::PointerMoved(pos2(5.0, 5.0))]);
    ui.frame(vec![]);
    assert!(words(&ui, &id).iter().any(|w| is_time(&w.0)));
    ui.frame(vec![Event::PointerMoved(ui.at(&id, 0.5, 0.6))]);
    ui.frame(vec![]);
    let words = words(&ui, &id);
    assert!(!words.iter().any(|w| is_time(&w.0)), "{words:?}");
    assert!(words.iter().any(|w| w.0 == "Permission"), "{words:?}");
}

#[test]
fn a_button_opens_the_inspector_for_this_terminal() {
    let mut ui = Ui::new();
    let a = ui.add("first", &["echo", "A"], 100.0);
    let b = ui.add("second", &["echo", "B"], 500.0);
    ui.wait(&a, "echo A ready");
    ui.wait(&b, "echo B ready");
    look(&mut ui, 1.0);
    ui.click(ui.at(&a, 0.5, 0.6));
    // Third from the right, after Close and More.
    let press = |ui: &mut Ui, id: &str| {
        let at = pos2(frame(ui, id).right() - 62.0, bar(ui, id).center().y);
        ui.click(at);
        ui.settle();
    };
    let shows = |ui: &Ui, name: &str| ui.texts(name).iter().any(|p| p.x > 1250.0);
    press(&mut ui, &b);
    assert!(shows(&ui, "second"));
    // For another terminal it changes what the panel shows, for the same one it closes it.
    press(&mut ui, &a);
    assert!(shows(&ui, "first") && !shows(&ui, "second"));
    press(&mut ui, &a);
    assert!(!shows(&ui, "first") && !ui.app.settings.blocks.inspector.open);
}

mod rename;

mod bell {
    use super::*;

    /// Color of the sign, which no other sign of a header has at rest.
    fn rings(ui: &Ui, id: &str) -> bool {
        sign(ui, id, theme::TEXT).is_some()
    }

    fn ring(ui: &mut Ui, id: &str, n: usize) {
        ui.app.terminal(id).unwrap().send(b"b").unwrap();
        ui.until("the bell", |a| a.terminal(id).unwrap().screen_text().matches("rang").count() == n);
        ui.frame(vec![Event::PointerMoved(pos2(5.0, 5.0))]);
        ui.frame(vec![]);
    }

    #[test]
    fn a_bell_leaves_a_mark_until_the_terminal_is_focused() {
        let mut ui = Ui::new();
        let script = ui.dir.join("bell.jsonl");
        let lines = r#"{"hook": "SessionStart"}
{"label": "wait"}
{"print": "waits\r\n"}
{"key": {"b": "ring"}}
{"label": "ring"}
{"print": "\u0007rang\r\n"}
{"goto": "wait"}"#;
        std::fs::write(&script, lines).unwrap();
        let mut s = Session::new("a", Kind::Claude, None, World::new(100.0, 100.0, 336.0, 252.0));
        s.env.insert("ORBIT_FIXTURE_SCRIPT".into(), script.display().to_string());
        let id = ui.app.add_session(s, Start::Fresh);
        let other = ui.add("b", &["echo", "B"], 500.0);
        ui.wait(&id, "waits");
        ui.wait(&other, "echo B ready");
        look(&mut ui, 1.0);
        ui.click(ui.at(&other, 0.5, 0.6));
        assert!(!rings(&ui, &id));
        let state = |ui: &Ui| ui.app.status(ui.app.doc.current().session(&id).unwrap()).kind;
        let before = state(&ui);
        ring(&mut ui, &id, 1);
        assert!(rings(&ui, &id) && !rings(&ui, &other));
        assert_eq!((state(&ui), ui.app.queue().len()), (before, 0), "not a state");
        ui.click(ui.at(&id, 0.5, 0.6));
        ui.frame(vec![Event::PointerMoved(pos2(5.0, 5.0))]);
        assert!(!rings(&ui, &id));
        // Heard at once by the user who types there.
        ring(&mut ui, &id, 2);
        assert!(!rings(&ui, &id));
        ui.click(ui.at(&other, 0.5, 0.6));
        ui.frame(vec![Event::PointerMoved(pos2(5.0, 5.0))]);
        assert!(!rings(&ui, &id));
    }
}

mod conflict {
    use super::*;

    fn warns(ui: &Ui, id: &str) -> bool {
        sign(ui, id, theme::WAITING).is_some()
    }

    fn agents(ui: &mut Ui, folders: [PathBuf; 2]) -> [String; 2] {
        let mut x = 100.0;
        let ids = folders.map(|dir| {
            let mut s = Session::new("a", Kind::Claude, Some(dir), World::new(x, 100.0, 336.0, 252.0));
            s.env.insert("ORBIT_FIXTURE_SCENE".into(), "ready".into());
            x += 400.0;
            ui.app.add_session(s, Start::Fresh)
        });
        look(ui, 1.0);
        for id in &ids {
            ui.until_drawn("the branch", |ui| words(ui, id).iter().any(|w| w.0.contains("main")));
            ui.until("the program", |a| a.status(a.doc.current().session(id).unwrap()).kind == Status::Ready);
        }
        ui.settle();
        ids
    }

    #[test]
    fn one_tree_under_two_names_is_one_tree() {
        let mut ui = Ui::new();
        let dir = repo(&ui, "shop", "main");
        let shout = PathBuf::from(dir.display().to_string().to_uppercase());
        let ids = agents(&mut ui, [dir, shout]);
        ui.until_drawn("the warnings", |ui| ids.iter().all(|id| warns(ui, id)));
    }

    #[test]
    fn two_trees_of_one_repository_need_no_warning() {
        let mut ui = Ui::new();
        let dir = repo(&ui, "shop", "main");
        let tree = ui.dir.join("shop-second");
        let records = dir.join(".git/worktrees/second");
        std::fs::create_dir_all(&records).unwrap();
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::write(records.join("HEAD"), "ref: refs/heads/main-two\n").unwrap();
        std::fs::write(records.join("commondir"), "../..\n").unwrap();
        std::fs::write(tree.join(".git"), format!("gitdir: {}\n", records.display())).unwrap();
        let ids = agents(&mut ui, [dir, tree]);
        assert!(!ids.iter().any(|id| warns(&ui, id)));
    }
}

/// Programs that are not Claude have no conflicts, durations or attention.
#[test]
fn a_plain_terminal_shows_its_state_without_a_duration() {
    let mut ui = Ui::new();
    let s = Session::new("a", tool(&["echo", "A"]), None, World::new(100.0, 100.0, 336.0, 252.0));
    let id = ui.app.add_session(s, Start::Fresh);
    ui.wait(&id, "echo A ready");
    ui.app.activate(None);
    look(&mut ui, 1.0);
    let words: Vec<String> = words(&ui, &id).into_iter().map(|w| w.0).collect();
    assert_eq!(words, ["a", "Running"]);
}
