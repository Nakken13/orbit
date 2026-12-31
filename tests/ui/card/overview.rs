//! Cards too small for a terminal: which lines they show, and how strongly they ask.

use std::time::Duration;

use eframe::egui::{Color32, Event};
use orbit::app::Start;
use orbit::app::status::Kind as Status;
use orbit::geometry::Rect as World;
use orbit::model::{Kind, Session};
use orbit::settings::Action;
use orbit::theme::{alpha, border};

use super::*;

const ZOOM: f64 = 0.25;

/// A session in the state of a scene or a script, on a card of 220x150 on screen.
fn agent(ui: &mut Ui, name: &str, plays: (&str, &str), state: Status) -> String {
    let dir = repo(ui, "storefront", "feat/checkout");
    let mut s =
        Session::new(name, Kind::Claude, Some(dir), World::new(100.0, 100.0, 220.0 / ZOOM, 150.0 / ZOOM));
    s.env.insert(plays.0.into(), plays.1.into());
    let id = ui.app.add_session(s, Start::Fresh);
    // A response is seen, and its session idle, once the terminal is active.
    if state != Status::Idle {
        ui.app.activate(None);
    }
    ui.until("the state", |a| a.status(a.doc.current().session(&id).unwrap()).kind == state);
    ui.app.activate(None);
    look(ui, ZOOM);
    assert_eq!(level(ui, &id), Detail::Overview);
    ui.until_drawn("the branch", |ui| shows(ui, &id, "feat/checkout"));
    id
}

fn scene(ui: &mut Ui, name: &str, scene: &str, state: Status) -> String {
    agent(ui, name, ("ORBIT_FIXTURE_SCENE", scene), state)
}

/// A session at work that sends these hooks.
fn script(ui: &mut Ui, lines: &[&str]) -> String {
    let path = ui.dir.join("script.jsonl");
    std::fs::write(&path, lines.join("\n")).unwrap();
    agent(ui, "Search index", ("ORBIT_FIXTURE_SCRIPT", path.to_str().unwrap()), Status::Working)
}

fn resize(ui: &mut Ui, id: &str, w: f64, h: f64) {
    let r = &mut ui.app.doc.current_mut().session_mut(id).unwrap().rect;
    (r.w, r.h) = (w / ZOOM, h / ZOOM);
    ui.frame(vec![]);
}

/// Texts of a card from top to bottom and left to right, with what their letters cover and their size.
fn words(ui: &Ui, id: &str) -> Vec<(String, Rect, f32)> {
    let card = frame(ui, id);
    let mut all: Vec<_> = ui
        .flat()
        .into_iter()
        .filter(|(clip, _)| card.expand(1.0).contains_rect(*clip))
        .filter_map(|(_, s)| word(s))
        .collect();
    let line = |r: &Rect| (r.center().y / 6.0).round();
    all.sort_by(|a, b| (line(&a.1), a.1.left()).partial_cmp(&(line(&b.1), b.1.left())).unwrap());
    all
}

fn shows(ui: &Ui, id: &str, what: &str) -> bool {
    words(ui, id).iter().any(|w| w.0 == what)
}

/// Fill and border of the card itself: every rectangle as large as it.
fn surface(ui: &Ui, id: &str) -> (Vec<Color32>, Vec<(f32, Color32)>) {
    let card = frame(ui, id);
    let own = |s: &Shape| match s {
        Shape::Rect(r) if r.rect.min.distance(card.min) < 1.6 && r.rect.max.distance(card.max) < 1.6 => {
            Some((r.fill, (r.stroke.width, r.stroke.color)))
        }
        _ => None,
    };
    let all: Vec<_> = ui.flat().into_iter().filter_map(|(_, s)| own(s)).collect();
    let fills = all.iter().map(|a| a.0).filter(|c| *c != Color32::TRANSPARENT).collect();
    (fills, all.iter().map(|a| a.1).filter(|s| s.0 > 0.0).collect())
}

/// The filled corner of an error.
fn corner(ui: &Ui, id: &str) -> Option<Rect> {
    let card = frame(ui, id);
    ui.flat().into_iter().find_map(|(_, s)| match s {
        Shape::Path(p) if p.closed && p.fill == theme::ERROR => {
            Some(s.visual_bounding_rect()).filter(|r| r.right_top().distance(card.right_top()) < 3.0)
        }
        _ => None,
    })
}

#[test]
fn lines_come_in_the_order_of_their_importance() {
    let mut ui = Ui::new();
    let id = scene(&mut ui, "Checkout flow", "permission", Status::Permission);
    let words: Vec<String> = words(&ui, &id).into_iter().map(|w| w.0).collect();
    assert!(is_time(&words[2]), "{words:?}");
    let others = [&words[..2], &words[3..]].concat();
    assert_eq!(others, ["Checkout flow", "Permission", "storefront", "Permission for Bash", "feat/checkout"]);
}

#[test]
fn a_lower_card_gives_up_its_last_line_first() {
    let mut ui = Ui::new();
    let id = scene(&mut ui, "Checkout flow", "permission", Status::Permission);
    let all = ["Checkout flow", "Permission", "storefront", "Permission for Bash", "feat/checkout"];
    let mut last = all.len();
    for h in (24..=150).rev() {
        resize(&mut ui, &id, 220.0, h.into());
        let (card, words) = (frame(&ui, &id), words(&ui, &id));
        let shown = all.iter().take_while(|t| words.iter().any(|w| w.0 == **t)).count();
        let lines = words.iter().filter(|w| !is_time(&w.0)).count();
        assert_eq!(shown, lines, "a line without the one before it at {h}: {words:?}");
        assert!(shown <= last && shown > 0, "{shown} lines at {h}, {last} before");
        last = shown;
        for (i, (text, r, size)) in words.iter().enumerate() {
            assert!(card.contains_rect(*r), "{text} at {r} leaves {card}");
            assert!(*size >= 11.0, "{text} has {size} points");
            for other in &words[..i] {
                assert!(!other.1.shrink(0.5).intersects(*r), "{text} over {} at {h}", other.0);
            }
        }
        // 95 points: a card of the usual size at 17% zoom.
        assert!(h < 95 || shown == 5, "{shown} lines at {h}");
        assert!(h < 48 || shown >= 2, "{shown} lines at {h}");
    }
    assert_eq!(last, 1);
}

/// Its edges are on whole pixels, so its height in points depends on the scale and on its place.
#[test]
fn a_card_of_the_usual_size_shows_every_line_at_17_percent() {
    let mut ui = Ui::new();
    let id = scene(&mut ui, "Checkout flow", "permission", Status::Permission);
    let rect = &mut ui.app.doc.current_mut().session_mut(&id).unwrap().rect;
    (rect.w, rect.h) = (816.0, 558.0);
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        ui.ctx.set_pixels_per_point(scale);
        for down in [0.0, 0.3, 0.6, 0.9] {
            ui.app.doc.current_mut().camera = Camera { origin: point(-1000.0, -1000.0 - down), zoom: 0.17 };
            ui.frame(vec![]);
            ui.frame(vec![]);
            assert!(shows(&ui, &id, "feat/checkout"), "{down} at {scale}: {:?}", words(&ui, &id));
        }
    }
}

#[test]
fn a_narrow_card_gives_up_the_time_and_keeps_the_state() {
    let mut ui = Ui::new();
    let id = scene(&mut ui, "Checkout flow", "permission", Status::Permission);
    let mut timed = true;
    for w in (64..=220).rev() {
        resize(&mut ui, &id, w.into(), 150.0);
        let (card, words) = (frame(&ui, &id), words(&ui, &id));
        let time = words.iter().any(|w| is_time(&w.0));
        assert!(timed || !time, "the time came back at {w}");
        assert!(time || w < 160, "no time at {w}: {words:?}");
        timed = time;
        assert!(words.iter().any(|w| w.0.starts_with("Perm")), "{words:?} at {w}");
        for (text, r, size) in &words {
            assert!(card.contains_rect(*r) && *size >= 11.0, "{text} at {r}, {size} points, in {card}");
        }
    }
    assert!(!timed);
}

#[test]
fn a_working_session_says_for_how_long_and_what_it_does() {
    let mut ui = Ui::new();
    let lines = [
        r#"{"hook": "SessionStart"}"#,
        r#"{"hook": "UserPromptSubmit", "prompt": "secret"}"#,
        r#"{"hook": "PreToolUse", "tool_name": "Edit", "tool_use_id": "1", "tool_input": {"file_path": "C:/secret"}}"#,
        r#"{"key": {"x": "end"}}"#,
        r#"{"label": "end"}"#,
        r#"{"hook": "PostToolUse", "tool_name": "Edit", "tool_use_id": "1"}"#,
        r#"{"wait": 60000}"#,
    ];
    let id = script(&mut ui, &lines);
    ui.until_drawn("the call", |ui| shows(ui, &id, "Editing"));
    let place = |ui: &Ui| words(ui, &id).into_iter().find(|w| w.0 == "feat/checkout").unwrap().1;
    assert!(words(&ui, &id).iter().any(|w| is_time(&w.0)), "{:?}", words(&ui, &id));
    let before = place(&ui);
    ui.app.terminal(&id).unwrap().send(b"x").unwrap();
    ui.until_drawn("the end of the call", |ui| !shows(ui, &id, "Editing"));
    assert_eq!(place(&ui), before, "calls start and end all the time: nothing may move");
    let others: Vec<_> = words(&ui, &id).into_iter().map(|w| w.0).filter(|w| !is_time(w)).collect();
    assert_eq!(others, ["Search index", "Working", "storefront", "feat/checkout"]);
}

#[test]
fn sessions_that_need_the_user_are_strong_and_working_ones_quiet() {
    // Tint, width of the border, its color.
    for (scene_name, state, tinted, width, color) in [
        ("permission", Status::Permission, true, border::STATE, theme::PERMISSION),
        ("question", Status::Question, true, border::STATE, theme::WAITING),
        ("error", Status::Error, true, border::STATE, theme::ERROR),
        ("done", Status::Finished, false, border::NORMAL, theme::FINISHED),
        ("limit", Status::Limited, false, border::NORMAL, theme::LIMITED),
        ("working", Status::Working, false, border::NORMAL, theme::BORDER),
        ("ready", Status::Ready, false, border::NORMAL, theme::BORDER),
    ] {
        let mut ui = Ui::new();
        let id = scene(&mut ui, "Checkout flow", scene_name, state);
        ui.settle();
        let (fills, borders) = surface(&ui, &id);
        let tint = alpha(color, theme::TINT);
        let expected = if tinted { vec![theme::TERMINAL, tint] } else { vec![theme::TERMINAL] };
        assert_eq!(fills, expected, "{state:?}");
        assert!(borders.contains(&(width, color)), "{state:?}: {borders:?}");
        assert_eq!(corner(&ui, &id).is_some(), state == Status::Error, "{state:?}");
    }
}

#[test]
fn a_long_name_ends_before_the_corner_of_an_error() {
    let mut ui = Ui::new();
    let id = scene(&mut ui, LONG, "error", Status::Error);
    let corner = corner(&ui, &id).expect("an error has a corner");
    let title = words(&ui, &id).remove(0);
    assert!(!title.1.intersects(corner), "{} at {} under {corner}", title.0, title.1);
}

#[test]
fn an_error_says_its_cause_in_one_place() {
    let mut ui = Ui::new();
    let id = scene(&mut ui, "Token refresh", "error", Status::Error);
    let cause = |ui: &Ui| {
        let all = words(ui, &id);
        (all.iter().filter(|w| w.0.contains("Sign-in failed")).count(), all)
    };
    for w in [260.0, 220.0, 180.0, 140.0] {
        resize(&mut ui, &id, w, 150.0);
        let (n, all) = cause(&ui);
        assert_eq!(n, 1, "{all:?} at {w}");
    }
}

#[test]
fn a_state_orbit_concluded_is_marked() {
    let mut ui = Ui::new();
    let id = scene(&mut ui, "Checkout flow", "done", Status::Idle);
    assert!(shows(&ui, &id, "Idle, inferred"), "{:?}", words(&ui, &id));
    resize(&mut ui, &id, 100.0, 90.0);
    assert!(shows(&ui, &id, "Idle?"), "{:?}", words(&ui, &id));
    let told = scene(&mut ui, "Told", "done", Status::Finished);
    assert!(shows(&ui, &told, "Response ready"), "{:?}", words(&ui, &told));
}

#[test]
fn a_forgotten_session_shows_how_long_it_has_been_idle() {
    let mut ui = Ui::new();
    let id = scene(&mut ui, "Release notes", "ready", Status::Ready);
    assert!(words(&ui, &id).iter().any(|w| is_time(&w.0)), "{:?}", words(&ui, &id));
}

#[test]
fn a_turn_that_waits_for_background_agents_says_so() {
    let mut ui = Ui::new();
    let lines = [
        r#"{"hook": "SessionStart"}"#,
        r#"{"hook": "UserPromptSubmit"}"#,
        r#"{"hook": "Stop", "background_tasks": [{"type": "subagent"}]}"#,
        r#"{"wait": 60000}"#,
    ];
    let id = script(&mut ui, &lines);
    ui.until_drawn("the reason", |ui| shows(ui, &id, "Background agents are still running"));
}

/// The state row of a card under another one is under the pointer too.
#[test]
fn only_the_card_on_top_explains_its_state() {
    let mut ui = Ui::new();
    let below = scene(&mut ui, "Below", "done", Status::Idle);
    let above = scene(&mut ui, "Above", "permission", Status::Permission);
    let state = |ui: &Ui, id: &str| frame(ui, id).left_top() + vec2(20.0, 49.0);
    let told = |ui: &mut Ui, at| {
        ui.frame(vec![Event::PointerMoved(at)]);
        // Tooltips wait half a second.
        std::thread::sleep(Duration::from_millis(600));
        ui.settle();
        !ui.texts("Idle: Response seen (inferred)").is_empty()
    };
    let at = state(&ui, &above);
    assert!(!told(&mut ui, at), "the hidden card speaks");
    ui.app.doc.current_mut().session_mut(&above).unwrap().rect.x += 2000.0;
    ui.frame(vec![Event::PointerMoved(pos2(5.0, 5.0))]);
    let at = state(&ui, &below);
    assert!(told(&mut ui, at), "nothing explains the state");
}

/// Later frames cancel a frame that was asked for once.
#[test]
fn the_end_of_a_snooze_is_drawn_wherever_the_user_looks() {
    let mut ui = Ui::new();
    ui.app.settings.blocks.load.show_load = false;
    let id = scene(&mut ui, "Checkout flow", "permission", Status::Permission);
    ui.app.hub().unwrap().snooze(&id, 90_000);
    leave(&mut ui);
    ui.settle();
    assert!(ui.next_frame <= Duration::from_secs(90), "next frame in {:?}", ui.next_frame);
}

/// Looks at an empty part of the canvas. Once the change is saved, nothing there is worth a frame.
fn leave(ui: &mut Ui) {
    ui.app.doc.current_mut().camera = Camera { origin: point(90_000.0, 90_000.0), zoom: ZOOM };
    ui.until_drawn("rest", |ui| ui.next_frame > Duration::from_secs(60));
}

/// The canvas asks for frames only for the cards in view.
#[test]
fn the_open_queue_counts_on_for_sessions_out_of_view() {
    let mut ui = Ui::new();
    ui.app.settings.blocks.load.show_load = false;
    scene(&mut ui, "Checkout flow", "permission", Status::Permission);
    leave(&mut ui);
    ui.app.trigger(Action::Queue);
    ui.settle();
    assert!(ui.next_frame <= Duration::from_secs(1), "next frame in {:?}", ui.next_frame);
}

#[test]
fn many_ages_need_one_frame_in_a_second() {
    let mut ui = Ui::new();
    ui.app.settings.blocks.load.show_load = false;
    let ids: Vec<String> = (0..4)
        .map(|i| {
            // They begin at different moments of a second.
            std::thread::sleep(Duration::from_millis(230));
            let id = scene(&mut ui, &format!("s{i}"), "working", Status::Working);
            ui.app.doc.current_mut().session_mut(&id).unwrap().rect.x += f64::from(i) * 1000.0;
            id
        })
        .collect();
    look(&mut ui, ZOOM);
    ui.settle();
    assert!(ids.iter().all(|id| words(&ui, id).iter().any(|w| is_time(&w.0))));
    let now = |ui: &Ui| ui.app.hub().unwrap().now_ms();
    let (mut checked, mut exact) = (0, 0);
    while checked < 10 {
        std::thread::sleep(Duration::from_millis(110));
        let before = now(&ui);
        ui.frame(vec![]);
        let (after, next) = (now(&ui), ui.next_frame.as_millis() as u64);
        if before / 1000 != after / 1000 {
            continue;
        }
        // Due when a second of the clock ends, which changes every text. A thread with news may ask for a
        // frame before that, once.
        let due = 1000 - after % 1000..=1000 - before % 1000;
        assert!(next <= *due.end(), "next frame in {next} ms, not {due:?}");
        checked += 1;
        exact += u32::from(due.contains(&next));
    }
    assert!(exact >= 7, "{exact} of {checked} frames wait for the end of the second");
    leave(&mut ui);
}
