//! Text that Orbit puts into a terminal.

use std::path::Path;

use orbit::app::HEADER;
use orbit::geometry::Rect;
use orbit::model::{Kind, Workspace};

use super::Ui;

/// Turns the marks around pasted text on, as Claude Code does.
const MARKS: &str = r#"{"print": "\u001b[?2004hready"}"#;
const START: &str = r#"{"hook": "SessionStart"}"#;
/// Writes all input of the program to a file.
const REPORT: &str = r#"{"report": "input"}"#;

/// Adds a Claude terminal that plays these lines of the fixture, not started.
fn claude(ui: &mut Ui, name: &str, script: &[&str]) -> String {
    let dir = ui.dir.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("orbit-fixture.jsonl"), script.join("\n")).unwrap();
    let n = ui.app.doc.current().sessions.len() as f64;
    ui.place(name, Kind::Claude, Some(dir), Rect::new(100.0 + n * 500.0, 100.0, 336.0, 220.0 + HEADER))
}

/// All bytes that the program of this terminal has received.
fn received(ui: &Ui, name: &str) -> Option<String> {
    let files = std::fs::read_dir(ui.dir.join(name)).unwrap().flatten();
    let report = files.map(|f| f.path()).find(|p| is_report(p))?;
    let all: serde_json::Value = serde_json::from_slice(&std::fs::read(report).ok()?).ok()?;
    Some(all["input"].as_str()?.to_owned())
}

fn is_report(p: &Path) -> bool {
    p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("input-"))
}

fn marked(text: &str) -> String {
    format!("\u{1b}[200~{text}\u{1b}[201~")
}

mod insert {
    use std::time::Duration;

    use eframe::egui::{Key, Modifiers};
    use orbit::app::Start;
    use orbit::app::status::Kind as Status;

    use super::*;
    use crate::{CTRL, press, tool};

    const NONE: Modifiers = Modifiers::NONE;

    fn status(ui: &Ui, id: &str) -> Status {
        ui.app.status(ui.app.doc.locate(id).unwrap().1).kind
    }

    /// Starts it and waits until it reports its input in this state.
    fn run(ui: &mut Ui, id: &str, name: &str, state: Status) {
        ui.app.start(id, Start::Fresh);
        ui.until_drawn("the program", |ui| status(ui, id) == state && received(ui, name).is_some());
    }

    /// A running session with marks that waits for a prompt.
    fn ready(ui: &mut Ui, name: &str) -> String {
        let id = claude(ui, name, &[MARKS, START, REPORT]);
        run(ui, &id, name, Status::Ready);
        id
    }

    fn open(ui: &mut Ui, id: &str, text: &str) {
        ui.app.insert(id, text, "From a test");
        ui.settle();
        assert!(ui.app.dialog_open());
    }

    fn arrives(ui: &mut Ui, name: &str, expected: &str) {
        ui.until_drawn("the text", |ui| received(ui, name).is_some_and(|r| r.len() >= expected.len()));
        rest(ui);
        assert_eq!(received(ui, name).unwrap(), expected);
    }

    /// The button is below the title, which has the same word.
    fn press_insert(ui: &mut Ui) {
        ui.settle();
        ui.click(ui.texts("Insert").pop().unwrap());
        ui.settle();
    }

    /// Long enough for anything more to arrive.
    fn rest(ui: &mut Ui) {
        std::thread::sleep(Duration::from_millis(300));
        ui.settle();
    }

    /// The text cannot be inserted, for this reason, and Enter changes nothing.
    fn refused(ui: &mut Ui, name: &str, why: &str) {
        ui.settle();
        assert!(!ui.texts(why).is_empty(), "{why}");
        ui.key(Key::Enter, NONE);
        press_insert(ui);
        rest(ui);
        assert!(ui.app.dialog_open());
        assert_eq!(received(ui, name).unwrap_or_default(), "");
    }

    #[test]
    fn short_and_long_texts_arrive_once_inside_marks_and_are_not_sent() {
        let mut ui = Ui::new();
        let id = ready(&mut ui, "target");
        let mut expected = String::new();
        for lines in [1, 3, 200] {
            let text: Vec<String> = (1..=lines).map(|i| format!("line {i} of {lines}")).collect();
            open(&mut ui, &id, &format!("{}\r\n", text.join("\r\n")));
            assert_eq!(ui.texts("Insert into target").len(), 1);
            assert_eq!(ui.texts("From a test").len(), 1);
            assert_eq!(ui.texts("shortened").len(), usize::from(lines == 200), "{lines}");
            ui.key(Key::Enter, NONE);
            assert!(!ui.app.dialog_open());
            expected += &marked(&text.join("\r"));
            arrives(&mut ui, "target", &expected);
        }
    }

    #[test]
    fn no_sequence_in_the_text_leaves_the_paste() {
        let mut ui = Ui::new();
        let id = ready(&mut ui, "target");
        open(&mut ui, &id, "a\u{1b}[201~\rb\u{9b}201~\u{3}\u{202e}\u{e0041}\tc\r\n\u{1b}\r\n");
        press_insert(&mut ui);
        arrives(&mut ui, "target", &marked("a[201~\rb201~\tc"));
    }

    #[test]
    fn the_target_gets_the_keyboard_and_only_a_new_enter_sends() {
        let mut ui = Ui::new();
        let id = ready(&mut ui, "target");
        open(&mut ui, &id, "text");
        ui.frame(vec![press(Key::Enter, true, NONE)]);
        assert!(!ui.app.dialog_open());
        for _ in 0..5 {
            // The key is still down.
            ui.frame(vec![press(Key::Enter, true, NONE)]);
        }
        ui.frame(vec![press(Key::Enter, false, NONE)]);
        arrives(&mut ui, "target", &marked("text"));
        ui.text("!");
        ui.key(Key::Enter, NONE);
        arrives(&mut ui, "target", &(marked("text") + "!\r"));
    }

    #[test]
    fn the_exact_text_can_be_edited_and_left() {
        let mut ui = Ui::new();
        let id = ready(&mut ui, "target");
        open(&mut ui, &id, "old words");
        ui.click_text("old words");
        ui.key(Key::A, CTRL);
        ui.text("new");
        ui.key(Key::Enter, NONE);
        assert!(ui.app.dialog_open(), "Enter in the text adds a line");
        ui.text("words");
        ui.key(Key::Enter, NONE);
        press_insert(&mut ui);
        arrives(&mut ui, "target", &marked("new\rwords"));

        open(&mut ui, &id, "never");
        ui.key(Key::Escape, NONE);
        assert!(!ui.app.dialog_open());
        open(&mut ui, &id, "\r\n \u{1b}");
        ui.key(Key::Enter, NONE);
        assert!(ui.app.dialog_open() && !ui.texts("There is no text").is_empty());
        rest(&mut ui);
        assert_eq!(received(&ui, "target").unwrap(), marked("new\rwords"));
    }

    #[test]
    fn nothing_is_written_while_claude_asks() {
        let mut ui = Ui::new();
        let permission = r#"{"hook": "PermissionRequest", "tool_name": "Bash"}"#;
        let question = r#"{"hook": "PreToolUse", "tool_name": "AskUserQuestion", "tool_use_id": "q"}"#;
        let prompt = r#"{"hook": "UserPromptSubmit"}"#;
        for (name, asks, state, why) in [
            ("one", permission, Status::Permission, "one is waiting for a permission"),
            ("two", question, Status::Question, "two is waiting for your answer"),
        ] {
            let id = claude(&mut ui, name, &[MARKS, START, prompt, asks, REPORT]);
            run(&mut ui, &id, name, state);
            open(&mut ui, &id, "1");
            refused(&mut ui, name, why);
            ui.click_text("Copy text");
            assert_eq!(ui.app.test_clipboard.as_deref(), Some("1"));
            assert!(ui.app.dialog_open());
            ui.key(Key::Escape, NONE);
        }
    }

    #[test]
    fn a_permission_that_comes_during_the_preview_stops_it() {
        let mut ui = Ui::new();
        let id = claude(
            &mut ui,
            "target",
            &[
                MARKS,
                START,
                r#"{"key": {"p": "ask"}}"#,
                r#"{"label": "ask"}"#,
                r#"{"hook": "PermissionRequest", "tool_name": "Bash"}"#,
                REPORT,
            ],
        );
        ui.app.start(&id, Start::Fresh);
        ui.until_drawn("the start", |ui| status(ui, &id) == Status::Ready);
        open(&mut ui, &id, "1");
        ui.app.terminal(&id).unwrap().send(b"p").unwrap();
        ui.until_drawn("the permission", |ui| received(ui, "target").is_some());
        refused(&mut ui, "target", "target is waiting for a permission");
    }

    #[test]
    fn without_marks_only_one_line_is_inserted() {
        let mut ui = Ui::new();
        let id = claude(&mut ui, "target", &[START, REPORT]);
        run(&mut ui, &id, "target", Status::Ready);
        for (text, why) in
            [("one\ntwo\n", "each line break would send"), ("one\ttwo", "a tab would act as a key")]
        {
            open(&mut ui, &id, text);
            refused(&mut ui, "target", why);
            ui.click_text("Copy text");
            assert_eq!(ui.app.test_clipboard.as_deref(), Some(text.trim_end()));
            ui.key(Key::Escape, NONE);
        }
        open(&mut ui, &id, "one\n");
        ui.key(Key::Enter, NONE);
        arrives(&mut ui, "target", "one");
    }

    #[test]
    fn a_shell_never_runs_lines_that_were_inserted() {
        let mut ui = Ui::new();
        let id = ui.add("shell", &["echo", "S"], 100.0);
        ui.wait(&id, "echo S ready");
        open(&mut ui, &id, "first\nsecond");
        ui.key(Key::Enter, NONE);
        rest(&mut ui);
        assert!(ui.app.dialog_open() && !ui.screen(&id).contains("first"));
        assert!(!ui.texts("each line break would run").is_empty());
    }

    #[test]
    fn a_target_that_does_not_run_or_has_changed_is_refused() {
        let mut ui = Ui::new();
        let stopped = ui.place("stopped", tool(&["raw"]), None, Rect::new(900.0, 100.0, 336.0, 252.0));
        open(&mut ui, &stopped, "text");
        assert!(!ui.texts("stopped is not running").is_empty());
        ui.key(Key::Escape, NONE);

        let id = ready(&mut ui, "target");
        open(&mut ui, &id, "text");
        ui.app.terminal(&id).unwrap().pty().kill_tree();
        ui.until_drawn("the end", |ui| !ui.texts("target is not running").is_empty());
        ui.app.start(&id, Start::Fresh);
        ui.until_drawn("the next start", |ui| status(ui, &id) == Status::Ready);
        ui.settle();
        assert!(!ui.texts("target was restarted").is_empty());
        ui.key(Key::Enter, NONE);
        assert!(ui.app.dialog_open());
        ui.app.discard(&id);
        ui.settle();
        assert!(!ui.texts("This terminal was closed").is_empty());
    }

    #[test]
    fn another_conversation_in_the_same_terminal_is_another_target() {
        let mut ui = Ui::new();
        let id = claude(
            &mut ui,
            "target",
            &[
                MARKS,
                START,
                r#"{"key": {"c": "clear"}}"#,
                r#"{"label": "clear"}"#,
                r#"{"hook": "SessionStart", "source": "clear", "session_id": "0b8f7f0e-6f0f-4a53-9d43-1f1f2f3f4f5f"}"#,
                REPORT,
            ],
        );
        ui.app.start(&id, Start::Fresh);
        ui.until_drawn("the start", |ui| status(ui, &id) == Status::Ready);
        open(&mut ui, &id, "text");
        ui.app.terminal(&id).unwrap().send(b"c").unwrap();
        ui.until_drawn("the next conversation", |ui| received(ui, "target").is_some());
        refused(&mut ui, "target", "target has another conversation");
    }

    #[test]
    fn a_state_that_orbit_does_not_know_is_said() {
        let mut ui = Ui::new();
        // Without any event Orbit cannot tell whether something is asked.
        let id = ready(&mut ui, "target");
        open(&mut ui, &id, "text");
        assert!(ui.texts("cannot tell").is_empty());
        ui.key(Key::Escape, NONE);
        ui.app.hub().unwrap().remove(&id);
        ui.until("an unknown state", |a| a.status(a.doc.locate(&id).unwrap().1).kind == Status::Unknown);
        open(&mut ui, &id, "text");
        assert_eq!(ui.texts("cannot tell").len(), 1);
        ui.key(Key::Enter, NONE);
        arrives(&mut ui, "target", &marked("text"));
    }

    #[test]
    fn a_permission_that_only_seems_answered_is_said() {
        let mut ui = Ui::new();
        let permission = r#"{"hook": "PermissionRequest", "tool_name": "Bash"}"#;
        let id = claude(&mut ui, "target", &[MARKS, START, permission, REPORT]);
        run(&mut ui, &id, "target", Status::Permission);
        ui.click(ui.at(&id, 0.5, 0.6));
        std::thread::sleep(Duration::from_millis(400));
        // Orbit takes this key for an answer. Only Claude knows whether it was one.
        ui.text("1");
        ui.until_drawn("the answer", |ui| status(ui, &id) == Status::Working);
        open(&mut ui, &id, "text");
        assert_eq!(ui.texts("cannot tell").len(), 1);
    }

    #[test]
    fn the_enter_that_opens_the_preview_does_not_answer_it() {
        let mut ui = Ui::new();
        let id = ready(&mut ui, "target");
        // What a button pressed with Enter does: the preview is drawn in the frame of that key.
        ui.app.insert(&id, "text", "From a test");
        ui.key(Key::Enter, NONE);
        rest(&mut ui);
        assert!(ui.app.dialog_open());
        assert_eq!(received(&ui, "target").unwrap(), "");
        ui.key(Key::Enter, NONE);
        arrives(&mut ui, "target", &marked("text"));
    }

    #[test]
    fn letters_that_nobody_sees_do_not_arrive() {
        let mut ui = Ui::new();
        let id = ready(&mut ui, "target");
        let unseen = "a\u{200b}\u{200e}\u{61c}\u{2060}\u{feff}\u{ad}\u{e0100}b\u{2028}c";
        // Letters that join others stay, but not as a row that hides a message.
        let joined = "\u{2764}\u{fe0f}\u{200d}\u{1f525} d\u{fe00}\u{fe01}\u{fe02}\u{200d}\u{fe03}";
        open(&mut ui, &id, &format!("{unseen} {joined}"));
        ui.key(Key::Enter, NONE);
        let seen = "ab\rc \u{2764}\u{fe0f}\u{200d}\u{1f525} d\u{fe00}\u{fe01}";
        arrives(&mut ui, "target", &marked(seen));
    }

    #[test]
    fn a_text_that_is_too_long_can_only_be_copied() {
        let mut ui = Ui::new();
        let id = ready(&mut ui, "target");
        let long = "word ".repeat(60_000);
        open(&mut ui, &id, &long);
        assert!(ui.texts("word").is_empty(), "drawing it would take too long");
        refused(&mut ui, "target", "too long to insert");
        ui.click_text("Copy text");
        assert_eq!(ui.app.test_clipboard.as_ref(), Some(&long));
    }

    #[test]
    fn a_text_that_is_too_long_says_so_before_the_state_of_the_session() {
        let mut ui = Ui::new();
        let stopped = ui.place("stopped", tool(&["raw"]), None, Rect::new(900.0, 100.0, 336.0, 252.0));
        open(&mut ui, &stopped, &"word ".repeat(60_000));
        assert!(!ui.texts("too long to insert").is_empty());
    }

    #[test]
    fn a_target_larger_than_the_view_can_be_typed_in_after_the_insertion() {
        let mut ui = Ui::new();
        let id = ready(&mut ui, "target");
        // All of it in the view would be too small to read.
        let s = ui.app.doc.current_mut().sessions.iter_mut().find(|s| s.id == id).unwrap();
        (s.rect.w, s.rect.h) = (9000.0, 2000.0);
        ui.settle();
        let before = ui.app.doc.current().camera;
        open(&mut ui, &id, "text");
        ui.key(Key::Enter, NONE);
        ui.settle();
        assert_eq!(ui.app.doc.current().camera, before);
        ui.text("!");
        arrives(&mut ui, "target", &(marked("text") + "!"));
    }

    #[test]
    fn a_covered_target_comes_to_the_front() {
        let mut ui = Ui::new();
        let id = ready(&mut ui, "target");
        let r = ui.rect(&id);
        let cover = ui.place("cover", tool(&["raw"]), None, Rect::new(r.x + 20.0, r.y + 20.0, r.w, r.h));
        ui.settle();
        let middle = ui.at(&id, 0.5, 0.5);
        assert_eq!(ui.app.under(middle), Some(cover));
        open(&mut ui, &id, "text");
        ui.key(Key::Enter, NONE);
        ui.settle();
        assert_eq!(ui.app.under(ui.at(&id, 0.5, 0.5)), Some(id));
    }

    #[test]
    fn a_session_at_its_limit_may_show_a_question() {
        let mut ui = Ui::new();
        let limit = r#"{"hook": "StopFailure", "error": "rate_limit"}"#;
        let id = claude(&mut ui, "target", &[MARKS, START, r#"{"hook": "UserPromptSubmit"}"#, limit, REPORT]);
        run(&mut ui, &id, "target", Status::Limited);
        open(&mut ui, &id, "text");
        assert_eq!(ui.texts("cannot tell").len(), 1);
    }

    #[test]
    fn a_target_in_another_workspace_comes_into_view() {
        let mut ui = Ui::new();
        let id = ready(&mut ui, "target");
        ui.app.doc.workspaces.push(Workspace::new("Second"));
        ui.app.doc.active = 1;
        ui.frame(vec![]);
        open(&mut ui, &id, "text");
        ui.key(Key::Enter, NONE);
        ui.settle();
        assert!(ui.app.doc.current().session(&id).is_some() && ui.sees(ui.rect(&id)));
        ui.text("!");
        arrives(&mut ui, "target", &(marked("text") + "!"));
    }
}
