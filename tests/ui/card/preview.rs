//! Cards too small to be used, but large enough for the last lines of their terminal.

use std::sync::Arc;
use std::time::{Duration, Instant};

use alacritty_terminal::term::TermMode;
use eframe::egui::{Event, Mesh, PointerButton};
use orbit::app::status::Kind as Status;
use orbit::app::{App, Start};
use orbit::geometry::Rect as World;
use orbit::model::{Kind, Session};
use orbit::settings::Action;

use super::super::tool;
use super::*;

const ZOOM: f64 = 0.4;
/// A line of an excerpt, in points.
const ROW: f32 = 13.0;
const SPACE: f32 = 8.0;

/// A program on a card of 60 by 20 cells, seen as a preview.
fn add(ui: &mut Ui, kind: Kind, script: &str) -> String {
    let mut s = Session::new("Search index", kind, None, World::new(100.0, 100.0, 500.0, 388.0));
    if !script.is_empty() {
        let path = ui.dir.join("script.jsonl");
        std::fs::write(&path, script).unwrap();
        s.env.insert("ORBIT_FIXTURE_SCRIPT".into(), path.to_str().unwrap().into());
    }
    let id = ui.app.add_session(s, Start::Fresh);
    ui.app.activate(None);
    id
}

fn preview(ui: &mut Ui, id: &str) {
    ui.app.activate(None);
    look(ui, ZOOM);
    assert_eq!(level(ui, id), Detail::Preview);
}

/// An agent that prints this, then waits.
fn agent(ui: &mut Ui, text: &str) -> String {
    let id = printing(ui, text);
    preview(ui, &id);
    id
}

/// The same, in the size of a new terminal.
fn printing(ui: &mut Ui, text: &str) -> String {
    let print = serde_json::json!({ "print": text });
    let id = add(ui, Kind::Claude, &format!("{print}\n{{\"wait\":600000}}"));
    ui.wait(&id, text.rsplit("\r\n").next().unwrap().trim());
    id
}

/// Lines of 1 to 16 characters, so that their lengths tell which ones are drawn.
fn stairs() -> String {
    (1..=16).map(|n| "x".repeat(n)).collect::<Vec<_>>().join("\r\n")
}

/// What the terminal of a card draws, under its header.
fn meshes(ui: &Ui, id: &str) -> Vec<Arc<Mesh>> {
    let card = frame(ui, id);
    let own = |(clip, s): (Rect, &Shape)| match s {
        Shape::Mesh(m) if card.contains_rect(clip) && clip.top() > card.top() + 16.0 => Some(m.clone()),
        _ => None,
    };
    ui.flat().into_iter().filter_map(own).collect()
}

/// Characters in each line of an excerpt, from the first place for a line.
fn lines(ui: &Ui, id: &str) -> Vec<usize> {
    let [mesh] = &meshes(ui, id)[..] else { panic!("one excerpt") };
    let top = frame(ui, id).top() + 28.0 + 1.0 + SPACE;
    let mut lines = vec![];
    for sign in mesh.vertices.chunks(4) {
        let row = (((sign[0].pos.y + sign[3].pos.y) / 2.0 - top) / ROW).floor() as usize;
        lines.resize(lines.len().max(row + 1), 0);
        lines[row] += 1;
    }
    lines
}

/// Whether the card has the header of a preview, at a zoom where that of a terminal has another height. Tells
/// more than [`level`] when cards overlap, or when one is in the middle of the dots of the canvas.
fn compact(ui: &Ui, id: &str) -> bool {
    bar(ui, id).is_some_and(|h| (h.height() - 28.0).abs() < 0.6)
}

fn made(ui: &Ui) -> u64 {
    ui.app.preview_work().0
}

/// Draws at the pace of a screen, whatever asks for it.
fn frames(ui: &mut Ui, time: Duration) {
    let end = Instant::now() + time;
    while Instant::now() < end {
        ui.frame(vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn empty_rows_and_an_empty_prompt_leave_their_place_to_text() {
    let mut ui = Ui::new();
    let prompt = "╭────╮\r\n│ >  │\r\n╰────╯\r\n";
    let id = agent(&mut ui, &format!("one\r\n\r\n漢字ab\r\n\r\nthree\r\n\r\n{prompt}? help"));
    assert_eq!(lines(&ui, &id), [3, 4, 5, 5], "ten rows, room for eight");
}

#[test]
fn text_that_fits_keeps_its_gaps() {
    let mut ui = Ui::new();
    let id = agent(&mut ui, "one\r\n\r\nfour\r\n\r\nthree");
    assert_eq!(lines(&ui, &id), [3, 0, 4, 0, 5]);
}

#[test]
fn an_empty_terminal_and_a_full_screen_program_have_a_preview() {
    let mut ui = Ui::new();
    let empty = add(&mut ui, tool(&["sleep", "600"]), "");
    ui.until("the program", |a| a.terminal(&empty).is_some());
    preview(&mut ui, &empty);
    assert!(meshes(&ui, &empty).iter().all(|m| m.is_empty()));
    ui.app.discard(&empty);
    let full = add(&mut ui, tool(&["alt"]), "");
    ui.wait(&full, "alternate");
    preview(&mut ui, &full);
    assert_eq!(lines(&ui, &full), ["alternate".len()], "and not the text of before");
}

/// Draws until a program that floods has printed this many lines, however busy the computer is, and for at
/// least this time. Returns the time and the lines.
fn flood(ui: &mut Ui, id: &str, lines: u64, time: Duration) -> (f64, u64) {
    let printed = |a: &App| a.terminal(id).unwrap().bytes_received() / 90;
    let (start, before) = (Instant::now(), printed(&ui.app));
    ui.until("the lines", |a| start.elapsed() >= time && printed(a) >= before + lines);
    (start.elapsed().as_secs_f64(), printed(&ui.app) - before)
}

#[test]
fn a_terminal_that_floods_is_read_four_times_a_second() {
    let mut ui = Ui::new();
    let id = add(&mut ui, tool(&["flood", "0"]), "");
    ui.wait(&id, "quick brown fox");
    preview(&mut ui, &id);
    // The first ones also bring letters that no preview had before.
    flood(&mut ui, &id, 100, Duration::from_millis(600));
    let before = made(&ui);
    let (time, lines) = flood(&mut ui, &id, 500, Duration::from_secs(2));
    let made = made(&ui) - before;
    println!("{made} excerpts in {time:.2} s, {:.0} lines per second", lines as f64 / time);
    assert!(made > 0 && made as f64 <= time * 4.0 + 1.0, "{made} in {time} s");
}

/// Between two excerpts the new text waits. A frame must then be planned: nothing else may ask for one.
#[test]
fn the_last_line_of_a_burst_is_drawn() {
    let mut ui = Ui::new();
    let id = add(&mut ui, tool(&["echo", "A"]), "");
    ui.wait(&id, "echo A ready");
    preview(&mut ui, &id);
    // On a busy computer the answer can come after the pace, and then nothing waits: try another line.
    let waited = (0..60).any(|n| {
        let before = made(&ui);
        ui.app.terminal(&id).unwrap().send(format!("line{n}\r").as_bytes()).unwrap();
        let end = Instant::now() + Duration::from_secs(20);
        while !ui.screen(&id).contains(&format!("[A] line{n}\n")) {
            assert!(Instant::now() < end, "no answer");
            std::thread::sleep(Duration::from_millis(1));
        }
        ui.frame(vec![]);
        let waits = made(&ui) == before;
        // Other things may ask for an earlier frame, but none may be missing.
        for _ in 0..30 {
            if made(&ui) > before {
                break;
            }
            assert!(ui.next_frame <= Duration::from_millis(250), "{:?}", ui.next_frame);
            std::thread::sleep(ui.next_frame.max(Duration::from_millis(10)));
            ui.frame(vec![]);
        }
        assert!(made(&ui) > before, "line {n} is not drawn");
        waits
    });
    assert!(waited, "each line came later than the pace");
}

#[test]
fn a_quiet_terminal_is_read_once() {
    let mut ui = Ui::new();
    let id = agent(&mut ui, "done");
    frames(&mut ui, Duration::from_millis(600));
    let before = made(&ui);
    frames(&mut ui, Duration::from_millis(600));
    // Moving the canvas moves the excerpt.
    let (first, at) = (meshes(&ui, &id)[0].calc_bounds(), frame(&ui, &id).min);
    ui.app.doc.current_mut().camera.origin.x -= 50.0 / ZOOM;
    ui.frame(vec![]);
    let moved = meshes(&ui, &id)[0].calc_bounds().min - first.min;
    assert!((moved - (frame(&ui, &id).min - at)).length() < 0.6, "{moved}");
    assert_eq!(made(&ui), before);
}

/// Sizes that are seen for one frame are not worth an excerpt, and the text would jump with each of them.
#[test]
fn an_excerpt_is_not_made_again_while_the_camera_moves() {
    let mut ui = Ui::new();
    let id = agent(&mut ui, &stairs());
    assert_eq!(lines(&ui, &id), (9..=16).collect::<Vec<_>>());
    let before = made(&ui);
    // Two steps of a zoom that still show a preview, then the camera rests.
    let zoom = |ui: &mut Ui, zoom: f64| {
        ui.app.trigger(Action::ZoomIn);
        ui.until_drawn("the zoom", |ui| ui.app.doc.current().camera.zoom >= zoom);
    };
    ui.app.settings.reduced_motion = false;
    zoom(&mut ui, 0.49);
    assert_eq!(made(&ui), before, "the camera moves");
    ui.until("the camera to rest", |a| !a.camera_flying());
    ui.frame(vec![]);
    assert_eq!(made(&ui), before + 1);
    assert_eq!(lines(&ui, &id), (6..=16).collect::<Vec<_>>(), "a larger card has more lines");
    // On a busy computer one frame can last longer than the flight.
    let seen = (0..20).any(|_| {
        ui.app.settings.reduced_motion = true;
        preview(&mut ui, &id);
        ui.app.settings.reduced_motion = false;
        let (before, mut frames) = (made(&ui), 0);
        ui.app.focus_session(&id);
        ui.until_drawn("the terminal", |ui| {
            assert_eq!(made(ui), before);
            frames += 1;
            !compact(ui, &id)
        });
        frames > 2
    });
    assert!(seen, "a flight over several frames");
}

/// Its last lines would be cut until the camera rests.
#[test]
fn a_terminal_first_seen_during_a_flight_has_its_last_size() {
    let mut ui = Ui::new();
    look(&mut ui, ZOOM);
    let goal = ui.app.view_token();
    let id = printing(&mut ui, &stairs());
    // Just beside the terminal, which enters the view as soon as the camera moves away.
    ui.until("the camera to rest", |a| !a.camera_flying());
    ui.app.doc.current_mut().camera = Camera { origin: point(620.0, 0.0), zoom: 1.0 };
    ui.frame(vec![]);
    let before = made(&ui);
    ui.app.settings.reduced_motion = false;
    ui.app.return_to(&goal);
    ui.until("the camera to rest", |a| !a.camera_flying());
    ui.frame(vec![]);
    assert_eq!(lines(&ui, &id), (9..=16).collect::<Vec<_>>());
    assert_eq!(made(&ui), before + 1);
}

#[test]
fn a_mark_tells_that_older_lines_are_shown() {
    let mut ui = Ui::new();
    let text: Vec<String> = (1..=60).map(|n| format!("line {n}")).collect();
    let id = agent(&mut ui, &text.join("\r\n"));
    let mark = |ui: &Ui| {
        let own = |(_, s): &(Rect, &Shape)| matches!(s, Shape::Rect(r) if r.fill == theme::BORDER_HOVER && r.rect.width() == 3.0);
        ui.flat().iter().any(own)
    };
    assert!(!mark(&ui));
    ui.app.terminal(&id).unwrap().scroll(10);
    ui.until_drawn("the mark", mark);
    ui.app.terminal(&id).unwrap().scroll(-10);
    ui.until_drawn("no mark", |ui| !mark(ui));
}

#[test]
fn a_hidden_terminal_costs_nothing() {
    let mut ui = Ui::new();
    let id = add(&mut ui, tool(&["flood", "0"]), "");
    ui.wait(&id, "quick brown fox");
    preview(&mut ui, &id);
    ui.app.doc.current_mut().camera.origin.x += 50_000.0;
    ui.frame(vec![]);
    let before = made(&ui);
    flood(&mut ui, &id, 200, Duration::from_millis(700));
    assert_eq!(made(&ui), before);
}

#[test]
fn twenty_large_previews_stay_within_the_limit() {
    let mut ui = Ui::new();
    ui.size = vec2(3840.0, 2160.0);
    let ids: Vec<String> = (0..20)
        .map(|i| {
            let place = World::new(100.0 + 90.0 * f64::from(i), 100.0, 3300.0, 2600.0);
            let s = Session::new("flood", tool(&["flood", "2000", "hold"]), None, place);
            ui.app.add_session(s, Start::Fresh)
        })
        .collect();
    let mut most = 0;
    for id in &ids {
        ui.until("the text", |a| {
            most = most.max(a.preview_work().1);
            a.terminal(id).is_some_and(|t| t.screen_text().contains("flood done"))
        });
    }
    ui.app.activate(None);
    look(&mut ui, 0.5);
    for _ in 0..60 {
        frames(&mut ui, Duration::from_millis(20));
        most = most.max(ui.app.preview_work().1);
    }
    assert!(ids.iter().all(|id| compact(&ui, id)));
    println!("{most} bytes at most");
    assert!((8 << 20..=16 << 20).contains(&most), "{most} bytes");
    let before = made(&ui);
    frames(&mut ui, Duration::from_millis(300));
    assert_eq!(made(&ui), before, "none left the cache while it was on screen");
}

/// Brings a preview to its full size. Returns each frame with both its excerpt and its terminal.
fn focus(ui: &mut Ui, id: &str) -> Vec<[Arc<Mesh>; 2]> {
    ui.app.focus_session(id);
    let mut both = vec![];
    ui.until_drawn("the terminal alone", |ui| {
        if compact(ui, id) {
            return false;
        }
        let shown = meshes(ui, id);
        if let [excerpt, terminal] = &shown[..] {
            both.push([excerpt.clone(), terminal.clone()]);
        }
        shown.len() == 1
    });
    both
}

#[test]
fn an_excerpt_fades_into_its_terminal_without_moving() {
    let mut ui = Ui::new();
    let id = agent(&mut ui, "one\r\n\r\nfour");
    assert!(focus(&mut ui, &id).is_empty(), "motion is reduced");
    // On a busy computer one frame can last longer than the change.
    let both = (0..20).find_map(|_| {
        ui.app.settings.reduced_motion = true;
        look(&mut ui, 0.2);
        preview(&mut ui, &id);
        ui.app.settings.reduced_motion = false;
        Some(focus(&mut ui, &id)).filter(|both| both.len() > 1)
    });
    let (both, alone) = (both.expect("a change over several frames"), meshes(&ui, &id)[0].clone());
    let alpha = |m: &Mesh| m.vertices[0].color.a();
    for w in both.windows(2) {
        assert_eq!(w[0][0].calc_bounds(), w[1][0].calc_bounds());
        assert!(alpha(&w[0][0]) >= alpha(&w[1][0]) && alpha(&w[0][1]) <= alpha(&w[1][1]));
    }
    assert!(both.iter().all(|b| b[1].calc_bounds() == alone.calc_bounds()));
    assert_eq!(alpha(&alone), 255);
}

mod action {
    use super::*;

    fn state(ui: &mut Ui, id: &str, state: Status) {
        ui.until("the state", |a| status(a, id) == state);
        ui.app.activate(None);
        ui.frame(vec![]);
    }

    /// Puts the pointer on the body of the card.
    fn hover(ui: &mut Ui, id: &str) {
        std::thread::sleep(Duration::from_millis(100));
        ui.frame(vec![Event::PointerMoved(ui.at(id, 0.3, 0.6))]);
        ui.frame(vec![]);
    }

    /// Program that wants the mouse and prints what it gets.
    const ASKS: &str = concat!(
        r#"{"print":"\u001b[?1000h\u001b[?1006hAllow this?"}"#,
        "\n",
        r#"{"hook":"PermissionRequest","tool_name":"Bash"}"#,
        "\n",
        r#"{"key":{"any":"got"}}"#,
        "\n",
        r#"{"label":"got"}"#,
        "\n",
        r#"{"print":"PRESSED"}"#,
        "\n",
        r#"{"wait":600000}"#,
    );

    #[test]
    fn a_preview_has_one_action_under_the_pointer() {
        let mut ui = Ui::new();
        let id = add(&mut ui, tool(&["echo", "A"]), "");
        ui.wait(&id, "echo A ready");
        preview(&mut ui, &id);
        assert!(ui.texts("Focus").is_empty(), "at rest");
        hover(&mut ui, &id);
        let (card, at) = (frame(&ui, &id), ui.texts("Focus")[0]);
        assert!(at.x > card.center().x && at.y > card.bottom() - 40.0);
        ui.click(at);
        ui.until_drawn("the terminal", |ui| level(ui, &id) == Detail::Interactive);
        ui.text("typed");
        ui.key(eframe::egui::Key::Enter, eframe::egui::Modifiers::NONE);
        ui.wait(&id, "[A] typed");
    }

    #[test]
    fn a_program_that_ended_starts_again() {
        let mut ui = Ui::new();
        let id = add(&mut ui, tool(&["exit", "3"]), "");
        ui.until("the end", |a| status(a, &id) == Status::Exited);
        preview(&mut ui, &id);
        assert!(ui.texts("Restart").is_empty(), "no bar over the last rows");
        hover(&mut ui, &id);
        assert!(ui.texts("Start new").is_empty());
        let runs = |ui: &Ui| ui.app.terminal(&id).map(|t| std::ptr::from_ref(t) as usize);
        let before = runs(&ui);
        ui.click(ui.texts("Restart")[0]);
        ui.frame(vec![]);
        assert_ne!(runs(&ui), before);
    }

    #[test]
    fn a_card_without_a_terminal_shows_its_action_at_rest() {
        let mut ui = Ui::new();
        let mut s = Session::new("old", Kind::Claude, None, World::new(100.0, 100.0, 500.0, 388.0));
        s.conversation = Some("9f0c".into());
        let id = s.id.clone();
        ui.app.doc.current_mut().sessions.push(s);
        preview(&mut ui, &id);
        assert_eq!((ui.texts("Resume").len(), ui.texts("Start new").len()), (1, 0));
        assert_eq!(ui.texts("Not running").len(), 2, "in the header and in the body");
        ui.app.doc.current_mut().session_mut(&id).unwrap().rect.h = 210.0;
        ui.frame(vec![]);
        assert_eq!(level(&ui, &id), Detail::Preview);
        assert_eq!(ui.texts("Not running").len(), 1, "only in the header");
        assert!(frame(&ui, &id).contains(ui.texts("Resume")[0]));
    }

    #[test]
    fn a_press_is_forgotten_when_its_terminal_is_no_longer_drawn() {
        let mut ui = Ui::new();
        let id = agent(&mut ui, "ready");
        hover(&mut ui, &id);
        let at = ui.texts("Focus")[0];
        ui.click(at);
        let from = ui.app.doc.current().camera;
        ui.app.doc.current_mut().camera.origin.x += 50_000.0;
        frames(&mut ui, Duration::from_millis(500));
        ui.app.doc.current_mut().camera = from;
        frames(&mut ui, Duration::from_millis(300));
        assert_eq!(ui.app.doc.current().camera, from);
    }

    /// Double click on Answer without a pause. Nothing if the computer was too slow for a double click.
    fn double_click(reduced: bool) -> Option<(Ui, String, eframe::egui::Pos2, Camera)> {
        let mut ui = Ui::new();
        let id = add(&mut ui, Kind::Claude, ASKS);
        state(&mut ui, &id, Status::Permission);
        ui.wait(&id, "Allow this?");
        preview(&mut ui, &id);
        hover(&mut ui, &id);
        let (at, from) = (ui.texts("Answer")[0], ui.app.doc.current().camera);
        ui.app.settings.reduced_motion = reduced;
        ui.button(at, PointerButton::Primary, true);
        let start = Instant::now();
        for pressed in [false, true, false] {
            ui.button(at, PointerButton::Primary, pressed);
        }
        (start.elapsed() < Duration::from_millis(350)).then_some((ui, id, at, from))
    }

    #[test]
    fn a_double_click_on_answer_sends_nothing_and_does_not_stop_half_way() {
        for reduced in [true, false] {
            let done = (0..10).find_map(|_| double_click(reduced));
            let (mut ui, id, at, from) = done.expect("two clicks within 400 ms");
            ui.until_drawn("the terminal", |ui| {
                !ui.app.camera_flying() && level(ui, &id) == Detail::Interactive
            });
            assert_eq!(ui.app.doc.current().camera.zoom, 1.25, "reduced motion: {reduced}");
            frames(&mut ui, Duration::from_millis(500));
            assert!(!ui.screen(&id).contains("PRESSED"), "reduced motion: {reduced}");
            // The program does want the mouse: a click after that reaches it.
            assert!(ui.app.terminal(&id).unwrap().mode().intersects(TermMode::MOUSE_MODE));
            ui.click(at);
            ui.wait(&id, "PRESSED");
            ui.app.settings.reduced_motion = true;
            ui.app.trigger(Action::Back);
            ui.until_drawn("the view of before", |ui| level(ui, &id) == Detail::Preview);
            assert_eq!(ui.app.doc.current().camera, from, "and no view from the middle of the flight");
        }
    }
}
