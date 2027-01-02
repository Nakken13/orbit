//! The file tree of a session's folder.

mod tree {
    use std::sync::atomic::Ordering;

    use eframe::egui::{Key, Modifiers};
    use orbit::geometry::Rect;
    use orbit::model::Kind;

    use super::super::{SIZE, Ui};

    #[test]
    fn folders_open_on_a_click_and_closing_the_panel_stops_watching() {
        let mut ui = Ui::new();
        let dir = ui.dir.join("project");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let init = std::process::Command::new("git").args(["init", "-q"]).current_dir(&dir).status();
        assert!(init.unwrap().success());
        std::fs::write(dir.join(".gitignore"), "secret.txt\n").unwrap();
        std::fs::write(dir.join("secret.txt"), "").unwrap();
        std::fs::write(dir.join("src").join("inside.rs"), "").unwrap();
        let rect = Rect::new(500.0, 100.0, SIZE.0, SIZE.1);
        let id = ui.place("files", Kind::PowerShell, Some(dir.clone()), rect);

        ui.app.open_files(&id);
        ui.until_drawn("the first level", |ui| !ui.texts(".gitignore").is_empty());
        assert!(ui.texts("secret.txt").is_empty() && ui.texts("inside.rs").is_empty());

        let folder = ui.texts("src")[0];
        ui.click(folder);
        ui.until_drawn("the folder to open", |ui| !ui.texts("inside.rs").is_empty());

        ui.wait_text("changed");

        ui.click_text("Filter names read so far");
        ui.text("insi");
        ui.settle();
        assert!(ui.texts(".gitignore").is_empty() && !ui.texts("inside.rs").is_empty());
        for _ in 0.."insi".len() {
            ui.key(Key::Backspace, Modifiers::NONE);
        }
        ui.settle();

        let watched = ui.app.watched_folders().unwrap();
        assert_eq!(watched.load(Ordering::Acquire), 2);
        std::fs::write(dir.join("src").join("added.rs"), "").unwrap();
        ui.until_drawn("the new file", |ui| !ui.texts("added.rs").is_empty());

        // The panel keeps the keyboard, also after a choice in its menu: single keys are not for the canvas.
        let sessions = ui.app.doc.current().sessions.len();
        let file = ui.texts("inside.rs")[0];
        ui.menu_at(file);
        ui.click_text("Copy path");
        ui.key(Key::T, Modifiers::NONE);
        ui.settle();
        assert_eq!(ui.app.doc.current().sessions.len(), sessions);

        ui.app.close_files();
        ui.until_drawn("the watching to end", |_| watched.load(Ordering::Acquire) == 0);
        assert!(ui.texts("inside.rs").is_empty());
    }
}
