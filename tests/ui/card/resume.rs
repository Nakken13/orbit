//! A card never resumes a conversation that another session has open.

use eframe::egui::Event;
use orbit::app::status::Kind as Status;
use orbit::app::{App, Start};
use orbit::geometry::Rect as World;
use orbit::model::{Kind, Session};

use super::*;

const FIRST: World = World { x: 100.0, y: 100.0, w: 500.0, h: 388.0 };
const SECOND: World = World { x: 700.0, y: 100.0, w: 500.0, h: 388.0 };

/// Two sessions with one conversation, none started.
fn pair() -> (Session, Session) {
    let mut first = Session::new("first", Kind::Claude, None, FIRST);
    first.conversation = Some(orbit::platform::uuid_v4());
    let mut second = Session { rect: SECOND, ..first.duplicate() };
    (second.name, second.conversation) = ("second".into(), first.conversation.clone());
    (first, second)
}

/// The first runs, the second was never started.
fn open_elsewhere() -> (Ui, String, String) {
    let mut ui = Ui::new();
    let (first, second) = pair();
    let id = second.id.clone();
    ui.app.doc.current_mut().sessions.push(second);
    let first = ui.app.add_session(first, Start::Resume);
    ui.until("the first", |a| a.terminal(&first).is_some());
    ui.app.activate(None);
    look(&mut ui, 1.0);
    (ui, first, id)
}

fn refused(a: &App, id: &str) -> bool {
    let s = a.status(a.doc.current().session(id).unwrap());
    s.kind == Status::Failed && s.reason.contains("already open in first") && a.terminal(id).is_none()
}

#[test]
fn resume_and_try_again_refuse_a_conversation_that_is_open_elsewhere() {
    let (mut ui, first, second) = open_elsewhere();
    ui.click_text("Resume conversation");
    ui.until("the refusal", |a| refused(a, &second));
    ui.click_text("Try again");
    ui.settle();
    assert!(refused(&ui.app, &second));

    ui.app.terminal(&first).unwrap().pty().kill_tree();
    ui.until("the end of the first", |a| !a.terminal(&first).unwrap().pty().is_running());
    ui.click_text("Try again");
    ui.until("the conversation", |a| a.terminal(&second).is_some());
}

#[test]
fn the_menu_refuses_a_conversation_that_is_open_elsewhere() {
    let (mut ui, _, second) = open_elsewhere();
    ui.menu_at(ui.at(&second, 0.5, 0.2));
    // The card has a button of the same name: the menu is drawn over it, so its entry comes last.
    let entry = *ui.texts("Resume conversation").last().unwrap();
    ui.click(entry);
    ui.until("the refusal", |a| refused(a, &second));
}

#[test]
fn the_preview_of_an_ended_terminal_refuses_too() {
    let mut ui = Ui::new();
    let (first, second) = pair();
    let second = ui.app.add_session(second, Start::Resume);
    ui.until("the second", |a| a.terminal(&second).is_some());
    ui.app.terminal(&second).unwrap().pty().kill_tree();
    ui.until("its end", |a| a.status(a.doc.current().session(&second).unwrap()).kind == Status::Exited);
    let first = ui.app.add_session(first, Start::Resume);
    ui.until("the first", |a| a.terminal(&first).is_some());
    ui.app.activate(None);
    look(&mut ui, 0.4);
    // The preview offers its action under the pointer only.
    let over = ui.at(&second, 0.5, 0.5);
    ui.frame(vec![Event::PointerMoved(over)]);
    ui.click_text("Resume");
    ui.until("the refusal", |a| refused(a, &second));
}
