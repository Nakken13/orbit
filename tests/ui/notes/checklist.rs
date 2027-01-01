//! Lists of steps: written like a text, checked and moved with the keyboard or the pointer.

use eframe::App as _;
use eframe::egui::epaint::Shape;
use eframe::egui::{self, Event, Key, Modifiers, PointerButton, pos2, vec2};
use orbit::app::Start;
use orbit::app::status::Kind as Status;
use orbit::geometry::{Camera, Rect, point};
use orbit::model::{Kind, Session};
use orbit::objects::{Checklist, Content, MAX_TEXT, Note, Object, TextSize};
use orbit::settings::Action;
use orbit::theme;

use super::{FREE, act, at, note, only, plain};
use crate::canvas::objects::{double_click, double_click_on, says};
use crate::{CTRL, Ui};

const PLAN: &str = "Plan\n- [x] a\n- [ ] b\n- [ ] c";

fn add(ui: &mut Ui, text: &str) -> String {
    add_at(ui, text, at(600.0))
}

fn add_at(ui: &mut Ui, text: &str, rect: Rect) -> String {
    let list = Checklist::from_note(&plain(text)).unwrap();
    let o = Object::new(Content::Checklist(list), rect);
    let id = o.id.clone();
    ui.app.doc.current_mut().add_object(o);
    ui.frame(vec![]);
    id
}

fn list<'a>(ui: &'a Ui, id: &str) -> &'a Checklist {
    let Content::Checklist(list) = &ui.app.doc.current().object(id).unwrap().content else { panic!("{id}") };
    list
}

/// Edits from the end of the text on.
fn edit(ui: &mut Ui, id: &str) {
    ui.app.select(vec![id.to_owned()]);
    ui.frame(vec![]);
    ui.key(Key::Enter, Modifiers::NONE);
    assert_eq!(ui.app.edited(), Some(id));
    ui.key(Key::End, CTRL);
}

/// The boxes in view, from top to bottom.
fn boxes(ui: &Ui) -> Vec<egui::Rect> {
    let shape = |(clip, s): (egui::Rect, &Shape)| match s {
        Shape::Rect(r) if r.stroke.color == theme::TEXT && (r.rect.width() - r.rect.height()).abs() < 0.6 => {
            Some(r.rect).filter(|r| clip.contains(r.center()))
        }
        _ => None,
    };
    ui.flat().into_iter().filter_map(shape).collect()
}

#[test]
fn a_new_one_is_written_from_the_title_on() {
    let mut ui = Ui::new();
    super::add(&mut ui, plain("there"), Rect::new(20.0, 800.0, 100.0, 60.0));
    double_click(&mut ui, FREE);
    ui.settle();
    ui.click_text("Checklist");
    let id = ui.app.edited().expect("a checklist").to_owned();
    for word in ["Plan", "first", "second"] {
        ui.text(word);
        ui.key(Key::Enter, Modifiers::NONE);
    }
    assert_eq!(says(&ui, &id), "Plan\n- [ ] first\n- [ ] second\n- [ ] ");
    assert_eq!((ui.texts("Ctrl+Enter").len(), ui.texts("…").len()), (1, 0), "the keys have room");
    ui.key(Key::Backspace, Modifiers::NONE);
    ui.key(Key::Escape, Modifiers::NONE);
    assert_eq!(says(&ui, &id), "Plan\n- [ ] first\n- [ ] second");
    act(&mut ui, Action::Undo);
    assert_eq!(says(&ui, &id), "", "one step for the whole edit");
}

#[test]
fn enter_and_backspace_leave_the_state_of_the_others() {
    let mut ui = Ui::new();
    let id = add(&mut ui, PLAN);
    edit(&mut ui, &id);
    ui.key(Key::Home, CTRL);
    ui.key(Key::ArrowDown, Modifiers::NONE);
    ui.key(Key::Home, Modifiers::NONE);
    ui.key(Key::Enter, Modifiers::NONE);
    assert_eq!(says(&ui, &id), "Plan\n- [ ] \n- [x] a\n- [ ] b\n- [ ] c", "above the first");
    ui.key(Key::End, Modifiers::NONE);
    ui.key(Key::Enter, Modifiers::NONE);
    assert_eq!(says(&ui, &id), "Plan\n- [ ] \n- [x] a\n- [ ] \n- [ ] b\n- [ ] c", "below it");
    ui.key(Key::Backspace, Modifiers::NONE);
    ui.key(Key::ArrowUp, Modifiers::NONE);
    ui.key(Key::Backspace, Modifiers::NONE);
    assert_eq!(says(&ui, &id), PLAN);
    assert!(ui.app.edited().is_some());
}

#[test]
fn pasted_lines_become_items_with_their_state() {
    let mut ui = Ui::new();
    let id = add(&mut ui, "Plan\n- [x] a\n- [ ] ");
    edit(&mut ui, &id);
    ui.app.test_clipboard = Some("- [x] one\r\n* two\r\n\r\nthree\r\n".into());
    ui.key(Key::V, CTRL);
    assert_eq!(says(&ui, &id), "Plan\n- [x] a\n- [x] one\n- [ ] two\n- [ ] three");
    ui.app.test_clipboard = Some(" words".into());
    ui.key(Key::V, CTRL);
    assert_eq!(says(&ui, &id), "Plan\n- [x] a\n- [x] one\n- [ ] two\n- [ ] three words", "part of a line");
    ui.key(Key::Z, CTRL);
    ui.key(Key::Z, CTRL);
    assert_eq!(says(&ui, &id), "Plan\n- [x] a\n- [ ] ");
}

#[test]
fn keys_of_one_frame_keep_their_order() {
    let mut ui = Ui::new();
    let id = add(&mut ui, "Plan\n- [ ] a");
    edit(&mut ui, &id);
    let enter = |m| crate::press(Key::Enter, true, m);
    let up = |m| crate::press(Key::Enter, false, m);
    let word = |t: &str| Event::Text(t.into());
    let none = Modifiers::NONE;
    ui.frame(vec![word("b"), enter(CTRL), up(CTRL), enter(none), up(none), word("c")]);
    ui.settle();
    assert_eq!(says(&ui, &id), "Plan\n- [x] ab\n- [ ] c");
}

#[test]
fn a_selection_left_in_the_same_frame_was_not_replaced() {
    let change = [Event::Text("x".into()), crate::press(Key::Backspace, true, Modifiers::NONE)];
    for (change, last) in change.into_iter().zip(["ccx", "c"]) {
        for leave in [Key::ArrowRight, Key::End] {
            let mut ui = Ui::new();
            let id = add(&mut ui, "Plan\n- [x] a\n- [x] b\n- [x] cc");
            edit(&mut ui, &id);
            ui.key(Key::A, CTRL);
            ui.frame(vec![crate::press(leave, true, Modifiers::NONE), change.clone()]);
            ui.settle();
            assert_eq!(says(&ui, &id), format!("Plan\n- [x] a\n- [x] b\n- [x] {last}"), "{leave:?}");
        }
    }
}

#[test]
fn a_key_checks_the_item_or_all_that_are_selected() {
    let mut ui = Ui::new();
    let id = add(&mut ui, PLAN);
    edit(&mut ui, &id);
    ui.key(Key::Enter, CTRL);
    assert_eq!(says(&ui, &id), "Plan\n- [x] a\n- [ ] b\n- [x] c");
    ui.key(Key::A, CTRL);
    ui.key(Key::Enter, CTRL);
    assert_eq!(says(&ui, &id), "Plan\n- [x] a\n- [x] b\n- [x] c", "all, as one of them was open");
    ui.key(Key::Enter, CTRL);
    assert_eq!(says(&ui, &id), "Plan\n- [ ] a\n- [ ] b\n- [ ] c");
    ui.key(Key::Home, CTRL);
    ui.key(Key::Enter, CTRL);
    assert_eq!(says(&ui, &id), "Plan\n- [ ] a\n- [ ] b\n- [ ] c", "the title has no state");
}

#[test]
fn keys_move_an_item_with_its_state_and_the_caret() {
    let mut ui = Ui::new();
    let id = add(&mut ui, PLAN);
    edit(&mut ui, &id);
    ui.key(Key::ArrowUp, Modifiers::ALT);
    ui.key(Key::ArrowUp, Modifiers::ALT);
    assert_eq!(says(&ui, &id), "Plan\n- [ ] c\n- [x] a\n- [ ] b");
    ui.key(Key::ArrowUp, Modifiers::ALT);
    assert_eq!(says(&ui, &id), "Plan\n- [ ] c\n- [x] a\n- [ ] b", "not above the title");
    ui.text("!");
    ui.key(Key::ArrowDown, Modifiers::ALT);
    assert_eq!(says(&ui, &id), "Plan\n- [x] a\n- [ ] c!\n- [ ] b");
    for _ in 0..4 {
        ui.key(Key::ArrowDown, Modifiers::ALT);
    }
    assert_eq!(says(&ui, &id), "Plan\n- [x] a\n- [ ] b\n- [ ] c!");
}

#[test]
fn undo_during_an_edit_brings_states_and_places_back() {
    let mut ui = Ui::new();
    let id = add(&mut ui, PLAN);
    edit(&mut ui, &id);
    let mut seen = vec![says(&ui, &id)];
    let steps: [(Key, Modifiers); 4] = [
        (Key::Enter, CTRL),
        (Key::ArrowUp, Modifiers::ALT),
        (Key::Enter, Modifiers::NONE),
        (Key::ArrowUp, Modifiers::ALT),
    ];
    for (key, m) in steps {
        ui.key(key, m);
        seen.push(says(&ui, &id));
    }
    assert!(seen.windows(2).all(|w| w[0] != w[1]), "{seen:?}");
    for back in seen.iter().rev().skip(1) {
        ui.key(Key::Z, CTRL);
        assert_eq!(says(&ui, &id), *back);
    }
    ui.key(Key::Z, CTRL);
    assert_eq!(says(&ui, &id), PLAN, "nothing before the edit");
    for next in &seen[1..] {
        ui.key(Key::Y, CTRL);
        assert_eq!(says(&ui, &id), *next);
    }
    ui.key(Key::Escape, Modifiers::NONE);
    act(&mut ui, Action::Undo);
    assert_eq!(says(&ui, &id), PLAN, "one step of the canvas");
}

#[test]
fn a_click_on_a_box_checks_it_and_leaves_the_keyboard_to_the_terminal() {
    let mut ui = Ui::new();
    let t = ui.add("t", &["raw"], 100.0);
    ui.wait(&t, "raw ready");
    let id = add(&mut ui, PLAN);
    ui.app.activate(Some(&t));
    ui.settle();
    let all = boxes(&ui);
    assert_eq!(all.len(), 3);
    ui.click(all[1].center());
    ui.frame(vec![]);
    assert_eq!(says(&ui, &id), "Plan\n- [x] a\n- [x] b\n- [ ] c");
    assert_eq!(ui.app.edited(), None);
    let before = ui.screen(&t);
    ui.text("k");
    ui.until("the letter", |a| a.terminal(&t).unwrap().screen_text() != before);
    ui.click(boxes(&ui)[0].center());
    ui.frame(vec![]);
    assert_eq!(says(&ui, &id), "Plan\n- [ ] a\n- [x] b\n- [ ] c");
    act(&mut ui, Action::Undo);
    act(&mut ui, Action::Undo);
    assert_eq!(says(&ui, &id), PLAN);
}

#[test]
fn a_box_under_another_object_is_not_pressed() {
    let mut ui = Ui::new();
    let id = add(&mut ui, PLAN);
    ui.settle();
    let under = boxes(&ui)[1].center();
    super::add(&mut ui, plain("above"), at(590.0));
    ui.click(under);
    ui.frame(vec![]);
    assert_eq!(says(&ui, &id), PLAN);
}

#[test]
fn during_an_edit_a_box_is_clicked_or_dragged() {
    let mut ui = Ui::new();
    let id = add(&mut ui, PLAN);
    edit(&mut ui, &id);
    ui.settle();
    let all = boxes(&ui);
    ui.click(all[1].center());
    ui.frame(vec![]);
    assert_eq!(says(&ui, &id), "Plan\n- [x] a\n- [x] b\n- [ ] c");
    assert_eq!(ui.app.edited(), Some(id.as_str()));
    ui.drag(all[0].center(), all[2].center(), PointerButton::Primary);
    ui.frame(vec![]);
    assert_eq!(says(&ui, &id), "Plan\n- [x] b\n- [ ] c\n- [x] a");
    ui.key(Key::End, Modifiers::NONE);
    ui.text("!");
    assert_eq!(says(&ui, &id), "Plan\n- [x] b\n- [ ] c\n- [x] a!", "the caret went with it");
    ui.key(Key::Z, CTRL);
    ui.key(Key::Z, CTRL);
    assert_eq!(says(&ui, &id), "Plan\n- [x] a\n- [x] b\n- [ ] c", "one step for the drag");
}

#[test]
fn keys_during_a_hold_of_a_box_do_no_harm() {
    let hold = |ui: &mut Ui| {
        ui.settle();
        let last = boxes(ui).last().unwrap().center();
        std::thread::sleep(std::time::Duration::from_millis(420));
        ui.frame(vec![Event::PointerMoved(last)]);
        ui.button(last, PointerButton::Primary, true);
        last
    };
    let mut ui = Ui::new();
    let id = add(&mut ui, "Plan\n- [ ] a\n- [ ] b\n- [ ] ");
    edit(&mut ui, &id);
    let at = hold(&mut ui);
    ui.key(Key::Backspace, Modifiers::NONE);
    ui.button(at, PointerButton::Primary, false);
    assert_eq!(says(&ui, &id), "Plan\n- [ ] a\n- [ ] b");

    let mut ui = Ui::new();
    let id = add(&mut ui, "Plan\n- [ ] ");
    edit(&mut ui, &id);
    ui.app.test_clipboard = Some("a\nb\nc".into());
    ui.key(Key::V, CTRL);
    let at = hold(&mut ui);
    ui.key(Key::Z, CTRL);
    ui.button(at, PointerButton::Primary, false);
    assert_eq!(says(&ui, &id), "Plan\n- [ ] ");
}

#[test]
fn a_drag_over_a_wrapped_item_comes_to_rest() {
    let long = "a step with so many words that it takes three rows in the frame of this list, or more";
    let mut ui = Ui::new();
    let id = add(&mut ui, &format!("Plan\n- [ ] A\n- [ ] {long}\n- [ ] B"));
    edit(&mut ui, &id);
    ui.settle();
    let all = boxes(&ui);
    for down in [8.0, 20.0, 40.0] {
        let to = all[1].center() + vec2(0.0, down);
        ui.pull(all[0].center(), to, PointerButton::Primary);
        ui.frame(vec![]);
        let rest = says(&ui, &id);
        for _ in 0..4 {
            ui.frame(vec![]);
            assert_eq!(says(&ui, &id), rest, "{down}");
        }
        ui.button(to, PointerButton::Primary, false);
        ui.settle();
        // As it was, for the next one.
        while says(&ui, &id) != format!("Plan\n- [ ] A\n- [ ] {long}\n- [ ] B") {
            ui.key(Key::Z, CTRL);
        }
        ui.settle();
    }
    ui.drag(all[0].center(), all[2].center(), PointerButton::Primary);
    ui.frame(vec![]);
    assert_eq!(says(&ui, &id), format!("Plan\n- [ ] {long}\n- [ ] B\n- [ ] A"));
}

#[test]
fn what_replaces_an_equal_selection_does_not_stay_selected() {
    let mut ui = Ui::new();
    let id = add(&mut ui, "Plan\n- [ ] t");
    edit(&mut ui, &id);
    ui.key(Key::ArrowLeft, Modifiers::SHIFT);
    ui.text("t");
    ui.text("o");
    assert_eq!(says(&ui, &id), "Plan\n- [ ] to");
    ui.key(Key::A, CTRL);
    ui.app.test_clipboard = Some("Plan\nto".into());
    ui.key(Key::V, CTRL);
    ui.text("!");
    assert_eq!(says(&ui, &id), "Plan\n- [ ] to!");
}

#[test]
fn boxes_never_overlap_nor_leave_the_frame() {
    let mut ui = Ui::new();
    let large = Note { size: TextSize::Large, ..plain(PLAN) };
    let list = Content::Checklist(Checklist::from_note(&large).unwrap());
    let large = Object::new(list, Rect::new(0.0, 250.0, 240.0, 200.0));
    let small = add_at(&mut ui, PLAN, Rect::new(0.0, 0.0, 240.0, 200.0));
    let ids = [small, large.id.clone()];
    ui.app.doc.current_mut().add_object(large);
    for zoom in [0.55, 1.0, 1.5, 3.0] {
        for id in &ids {
            let r = ui.rect(id);
            ui.app.doc.current_mut().camera =
                Camera { origin: point(r.x - 100.0 / zoom, r.y - 100.0 / zoom), zoom };
            ui.settle();
            for edited in [false, true] {
                if edited {
                    edit(&mut ui, id);
                    ui.settle();
                }
                let left = ui.at(id, 0.0, 0.0).x;
                let mut all = boxes(&ui);
                all.retain(|b| b.top() > ui.at(id, 0.0, 0.0).y && b.top() < ui.at(id, 0.0, 1.0).y);
                assert_eq!(all.len(), 3);
                assert!(all.windows(2).all(|w| w[0].bottom() < w[1].top()), "{zoom} {edited}: {all:?}");
                assert!(all.iter().all(|b| b.left() > left), "{zoom} {edited}: {all:?}");
            }
            ui.key(Key::Escape, Modifiers::NONE);
        }
    }
}

#[test]
fn a_menu_converts_all_that_are_selected_and_back() {
    let mut ui = Ui::new();
    let made = Note { size: TextSize::Medium, accent: Some(3), ..plain(PLAN) };
    let a = super::add(&mut ui, made.clone(), at(300.0));
    let b = super::add(&mut ui, plain("b\nstep"), at(700.0));
    let there = add_at(&mut ui, "c", at(1100.0));
    ui.app.select(vec![a.clone(), b.clone(), there.clone()]);
    let before = ui.app.doc.current().object(&a).unwrap().clone();
    ui.menu_at(ui.at(&a, 0.5, 0.5));
    ui.click_text("Turn into a checklist");
    assert_eq!((says(&ui, &a), says(&ui, &b)), (PLAN.into(), "b\n- [ ] step".into()));
    let now = ui.app.doc.current().object(&a).unwrap();
    assert_eq!((now.rect, now.order), (before.rect, before.order));
    act(&mut ui, Action::Undo);
    assert_eq!((note(&ui, &a), says(&ui, &b)), (&made, "b\nstep".into()), "one step");
    act(&mut ui, Action::Redo);
    ui.app.select(vec![a.clone()]);
    ui.menu_at(ui.at(&a, 0.5, 0.5));
    ui.click_text("Turn into a note");
    assert_eq!(*note(&ui, &a), made, "color and size too");
    assert_eq!(says(&ui, &b), "b\n- [ ] step", "not selected");
}

#[test]
fn what_would_be_too_long_as_a_checklist_stays_a_note() {
    let mut ui = Ui::new();
    let text = "a\n".repeat(MAX_TEXT / 2);
    let id = super::add(&mut ui, plain(&text), at(300.0));
    ui.menu_at(ui.at(&id, 0.5, 0.5));
    ui.click_text("Turn into a checklist");
    ui.wait_text("at most 64 KB");
    assert_eq!(says(&ui, &id), text);
}

#[test]
fn a_paste_over_the_limit_is_refused() {
    let mut ui = Ui::new();
    let id = add(&mut ui, PLAN);
    edit(&mut ui, &id);
    ui.app.test_clipboard = Some("x\n".repeat(MAX_TEXT / 2));
    ui.key(Key::V, CTRL);
    ui.wait_text("at most 64 KB");
    assert_eq!(says(&ui, &id), PLAN);
    ui.text("!");
    assert_eq!(says(&ui, &id), format!("{PLAN}!"), "the caret stayed");
}

#[test]
fn color_and_size_change_with_those_of_notes() {
    let mut ui = Ui::new();
    let (a, b) = (add_at(&mut ui, PLAN, at(300.0)), super::add(&mut ui, plain("b"), at(700.0)));
    ui.app.select(vec![a.clone(), b.clone()]);
    super::choose(&mut ui, &a, "Text size", "Large");
    assert_eq!((list(&ui, &a).size, note(&ui, &b).size), (TextSize::Large, TextSize::Large));
    assert_eq!(says(&ui, &a), PLAN);
}

#[test]
fn title_and_progress_show_from_afar() {
    let mut ui = Ui::new();
    let id = add_at(&mut ui, PLAN, at(0.0));
    let mut shown = |zoom: f64| {
        ui.app.doc.current_mut().camera = Camera { origin: point(-400.0, 0.0), zoom };
        ui.settle();
        let frame = egui::Rect::from_two_pos(ui.at(&id, 0.0, 0.0), ui.at(&id, 1.0, 1.0));
        // What is done is a third of the line of progress.
        let bars: Vec<f32> = ui
            .flat()
            .into_iter()
            .filter_map(|(_, s)| match s {
                Shape::Rect(r) if r.fill == theme::TEXT && frame.contains_rect(r.rect) => {
                    Some(r.rect.width())
                }
                _ => None,
            })
            .collect();
        (ui.texts("Plan").len(), ui.texts("1 of 3").len(), bars.len(), boxes(&ui).len())
    };
    assert_eq!(shown(1.0), (1, 1, 1, 3), "all of it");
    assert_eq!(shown(0.4), (1, 1, 1, 0), "title and number");
    assert_eq!(shown(0.25), (1, 0, 1, 0), "title and line");
}

#[test]
fn one_without_a_title_is_named_after_its_kind() {
    let mut ui = Ui::new();
    let id = add(&mut ui, "- [ ] a");
    let named = |ui: &Ui| ui.texts("Checklist").len();
    assert_eq!(named(&ui), 1);
    edit(&mut ui, &id);
    assert_eq!(named(&ui), 1, "in place of what can be written");
    ui.key(Key::Home, CTRL);
    ui.text("Plan");
    ui.frame(vec![]);
    assert_eq!((named(&ui), ui.texts("Plan").len()), (0, 1));
}

#[test]
fn a_response_that_completes_checks_nothing() {
    let mut ui = Ui::new();
    let id = add_at(&mut ui, PLAN, at(1000.0));
    let mut s = Session::new("done", Kind::Claude, None, Rect::new(100.0, 100.0, 640.0, 420.0));
    s.env.insert("ORBIT_FIXTURE_SCENE".into(), "done".into());
    let s = ui.app.add_session(s, Start::Fresh);
    ui.until("the response", |a| {
        let kind = a.status(a.doc.current().session(&s).unwrap()).kind;
        matches!(kind, Status::Finished | Status::Idle)
    });
    ui.settle();
    assert_eq!(says(&ui, &id), PLAN);
}

#[test]
fn it_survives_a_restart_and_a_copy() {
    let mut ui = Ui::new();
    let id = add(&mut ui, PLAN);
    ui.app.select(vec![id]);
    ui.key(Key::C, CTRL);
    ui.key(Key::V, CTRL);
    let before = ui.app.doc.current().objects.clone();
    assert!(before.len() == 2 && before[0].content == before[1].content);
    let dir = Ui::folder();
    ui.app.on_exit(None);
    std::fs::copy(ui.dir.join("workspaces.json"), dir.join("workspaces.json")).unwrap();
    assert_eq!(Ui::open(dir).app.doc.workspaces[0].objects, before);
}

#[test]
fn everything_can_be_done_without_a_mouse() {
    let mut ui = Ui::new();
    super::add(&mut ui, plain(PLAN), at(600.0));
    let id = only(&ui);
    ui.app.select(vec![id.clone()]);
    ui.settle();
    // The menu of the selection is in the toolbar.
    ui.tab_until("the menu", |ui| {
        ui.told.as_ref().is_some_and(|t| t.label.as_deref() == Some("More actions"))
    });
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    ui.tab_to("Turn into a checklist");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    assert_eq!(says(&ui, &id), PLAN);
}

#[test]
fn an_edit_in_a_small_frame_follows_the_caret() {
    let mut ui = Ui::new();
    let many = format!("Plan{}", "\n- [ ] step".repeat(40));
    let id = add_at(&mut ui, &many, Rect::new(600.0, 300.0, 200.0, 120.0));
    edit(&mut ui, &id);
    ui.text("!");
    ui.settle();
    let r = egui::Rect::from_min_size(pos2(600.0, 300.0), vec2(200.0, 120.0));
    let all = boxes(&ui);
    assert!(!all.is_empty() && all.iter().all(|b| r.contains(b.center())), "{all:?}");
    ui.click(all.last().unwrap().center());
    ui.frame(vec![]);
    assert_eq!(list(&ui, &id).items().last(), Some(("step!", true)), "the box beside the last item");
    for _ in 0..39 {
        ui.key(Key::ArrowUp, Modifiers::ALT);
    }
    ui.settle();
    assert_eq!(list(&ui, &id).items().next(), Some(("step!", true)));
    ui.click(boxes(&ui)[0].center());
    ui.frame(vec![]);
    assert_eq!(list(&ui, &id).items().next(), Some(("step!", false)), "what moves stays in view");
}

/// Run by hand, in release: `cargo test --release --test ui notes::checklist::speed -- --ignored --nocapture`.
/// Beside notes with as many words, in the same run.
#[test]
#[ignore = "a measurement"]
fn speed() {
    let step = "The shared service checks postal codes";
    let text = format!("Plan{}", format!("\n- [x] {step}\n- [ ] {step}").repeat(4));
    for (level, w, h, near, far) in [
        ("all of the text", 60.0, 46.0, 1.0, 0.55),
        ("all, large", 240.0, 200.0, 1.0, 0.55),
        ("first line", 240.0, 160.0, 0.48, 0.32),
        ("title", 240.0, 160.0, 0.28, 0.17),
        ("over the threshold", 120.0, 90.0, 0.49, 0.505),
    ] {
        for lists in [false, true] {
            let mut ui = Ui::new();
            for i in 0..500 {
                let r = Rect::new((i % 25) as f64 * 62.0, (i / 25) as f64 * 48.0, w, h);
                let made = Note { accent: Some((i % 6) as u8), ..plain(&format!("{i} {text}")) };
                let content = if lists {
                    Content::Checklist(Checklist::from_note(&made).unwrap())
                } else {
                    Content::Text(made)
                };
                ui.app.doc.current_mut().add_object(Object::new(content, r));
            }
            super::zoom_to(&mut ui, near);
            ui.settle();
            let time = |ui: &mut Ui, zoom: f64| super::time(ui, |ui| super::zoom_to(ui, zoom));
            let rest = (0..100).map(|_| time(&mut ui, near)).collect();
            let part = |i: i32| f64::from((i % 40 - 20).abs()) / 20.0;
            let moving = (20..180).map(|i| time(&mut ui, near * (far / near).powf(part(i)))).collect();
            let kind = if lists { "checklists" } else { "notes" };
            super::say(&format!("500 {kind}, {level}, at rest"), rest);
            super::say(&format!("500 {kind}, {level}, zooming"), moving);
        }
    }
}

#[test]
fn a_double_click_beside_the_boxes_edits() {
    let mut ui = Ui::new();
    let id = add(&mut ui, PLAN);
    double_click_on(&mut ui, &id);
    assert_eq!(ui.app.edited(), Some(id.as_str()));
}
