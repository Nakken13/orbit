//! Creating, closing and restoring terminals.

use std::path::PathBuf;

use eframe::App as _;
use eframe::egui::{Key, Modifiers};
use orbit::app::status::Kind as Status;

use super::{CTRL, CTRL_SHIFT, Ui, fixture_runs};

#[test]
fn closing_asks_and_layout_survives_a_restart() {
    let mut ui = Ui::new();
    let id = ui.add("keep", &["echo", "K"], 100.0);
    let gone = ui.add("gone", &["echo", "G"], 600.0);
    ui.wait(&id, "echo K ready");
    ui.wait(&gone, "echo G ready");
    let pid = ui.app.terminal(&gone).unwrap().pty().pid();
    assert!(fixture_runs(pid));
    ui.click(ui.header(&gone));
    ui.key(Key::W, CTRL_SHIFT);
    assert!(ui.app.dialog_open() && ui.app.terminal(&gone).is_some());
    ui.key(Key::Escape, Modifiers::NONE);
    assert!(!ui.app.dialog_open() && ui.app.terminal(&gone).is_some());
    ui.key(Key::W, CTRL_SHIFT);
    ui.key(Key::Tab, Modifiers::NONE);
    ui.key(Key::Enter, Modifiers::NONE);
    if ui.app.dialog_open() {
        ui.key(Key::Tab, Modifiers::NONE);
        ui.key(Key::Enter, Modifiers::NONE);
    }
    assert!(ui.app.terminal(&gone).is_none(), "confirmed close removes the terminal");
    let rect = ui.rect(&id);
    let dir = ui.dir.clone();
    ui.app.on_exit(None);
    assert!(!fixture_runs(pid), "its process ended");
    let again = Ui::open(dir);
    let s = again.app.doc.current().session(&id).expect("restored");
    assert_eq!((s.rect, s.name.as_str()), (rect, "keep"));
    assert_eq!(again.app.status(s).kind, Status::Stopped, "nothing starts by itself");
    assert_eq!(again.app.doc.current().sessions.len(), 1);
}

#[test]
fn favorite_folders_survive_a_restart_and_fill_the_dialog() {
    let mut ui = Ui::new();
    let home = PathBuf::from(std::env::var_os("USERPROFILE").unwrap());
    // Name, folder, star: the dialog starts in the user folder.
    ui.key(Key::N, CTRL_SHIFT);
    ui.key(Key::Tab, Modifiers::NONE);
    ui.key(Key::Tab, Modifiers::NONE);
    ui.key(Key::Space, Modifiers::NONE);
    assert_eq!(ui.app.settings.favorites, std::slice::from_ref(&home));
    ui.key(Key::Escape, Modifiers::NONE);
    let dir = ui.dir.clone();
    ui.app.on_exit(None);

    let mut ui = Ui::open(dir);
    assert_eq!(ui.app.settings.favorites, std::slice::from_ref(&home));
    ui.key(Key::N, CTRL_SHIFT);
    ui.key(Key::Tab, Modifiers::NONE);
    ui.key(Key::A, CTRL);
    ui.text("nowhere");
    // The star is disabled for this text, and there are no recent folders: browse, then favorite.
    ui.key(Key::Tab, Modifiers::NONE);
    ui.key(Key::Tab, Modifiers::NONE);
    ui.key(Key::Space, Modifiers::NONE);
    // The favorite still has the keyboard, so Enter would press it again.
    ui.click_text("Open");
    assert!(!ui.app.dialog_open());
    let session = ui.app.doc.current().sessions.last().unwrap();
    assert_eq!(session.cwd, Some(home));
    // A program that is still starting when the test ends would stay behind.
    let id = session.id.clone();
    ui.until("the terminal to start", |a| a.terminal(&id).is_some());
}
