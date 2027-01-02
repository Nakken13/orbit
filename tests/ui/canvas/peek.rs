//! Looking at a terminal while keys are held, without leaving the one in use.

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::epaint::{Mesh, Shape};
use eframe::egui::{self, Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, pos2, vec2};
use orbit::app::status::Kind as Status;
use orbit::app::{App, Start};
use orbit::geometry::{Camera, Rect, point};
use orbit::model::{Kind, Session};
use orbit::settings::{Action, PeekKey};

use crate::{CTRL, CTRL_SHIFT, SIZE, Ui, press, tool};

const NONE: Modifiers = Modifiers::NONE;
/// A place without a terminal or a bar.
const EMPTY: Pos2 = pos2(1100.0, 700.0);

impl Ui {
    /// The modifiers change, as the window system tells it.
    fn hold(&mut self, m: Modifiers) {
        let keys = [(Key::ControlLeft, m.ctrl), (Key::ShiftLeft, m.shift), (Key::AltLeft, m.alt)];
        let mut events = vec![Event::ModifiersChanged(m)];
        events.extend(keys.map(|(k, down)| press(k, down, m)));
        self.modifiers = m;
        // Drawing takes time that must not count as time that the keys are held.
        self.frame(events);
        let drawn = Duration::from_secs_f64(self.ctx.input(|i| i.time));
        self.clock = Instant::now() - drawn - Duration::from_millis(1);
    }

    fn right_ctrl(&mut self, down: bool) {
        self.modifiers = if down { CTRL } else { NONE };
        // Windows names both keys the same; only the place tells them apart.
        let (key, physical_key) = (Key::ControlLeft, Some(Key::ControlRight));
        let e = Event::Key { key, physical_key, pressed: down, repeat: false, modifiers: self.modifiers };
        self.frame(vec![Event::ModifiersChanged(self.modifiers), e]);
    }

    fn point(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
    }

    /// Lets this time pass in frames of 10 ms, and tells whether the panel was there in any of them.
    fn appears_within(&mut self, ms: u64) -> bool {
        let start = self.clock.elapsed();
        (1..=ms / 10).any(|i| {
            // Without the time that drawing takes.
            self.clock = Instant::now() - start - Duration::from_millis(10 * i);
            self.frame(vec![]);
            self.peeked().is_some()
        })
    }

    fn peeked(&self) -> Option<&str> {
        self.app.peeked().map(|(id, _)| id)
    }

    fn panel(&self) -> egui::Rect {
        self.app.peeked().expect("the panel is there").1
    }

    /// The rows of the terminal in the panel.
    fn rows_drawn(&self) -> Arc<Mesh> {
        let r = self.panel();
        let of_panel = self.flat().into_iter().filter(|(clip, _)| *clip == r);
        let mut meshes =
            of_panel.filter_map(|(_, s)| if let Shape::Mesh(m) = s { Some(m.clone()) } else { None });
        meshes.next_back().expect("the terminal is drawn")
    }

    /// Turns the wheel with the keys held.
    fn roll(&mut self, lines: f32) {
        let (unit, delta) = (MouseWheelUnit::Line, vec2(0.0, lines));
        let (phase, source) = (egui::TouchPhase::Move, egui::MouseWheelSource::Wheel);
        self.frame(vec![Event::MouseWheel { unit, delta, phase, source, modifiers: self.modifiers }]);
        self.settle();
    }

    pub(crate) fn offset(&self, id: &str) -> usize {
        self.app.terminal(id).unwrap().with(|t| t.grid().display_offset())
    }
}

/// Three terminals that print every byte they receive. The first one is in use, the others are far too
/// small to read.
fn three() -> (Ui, [String; 3]) {
    let mut ui = Ui::new();
    let ids = [0.0, 1.0, 2.0].map(|i| ui.add(&format!("raw {i}"), &["raw"], 100.0 + i * 400.0));
    for id in &ids {
        ui.wait(id, "raw ready");
    }
    ui.app.activate(Some(&ids[0]));
    ui.settle();
    (ui, ids)
}

/// A terminal in use that plays this script.
fn plays(ui: &mut Ui, script: &str, rect: Rect) -> String {
    let path = ui.dir.join("script.jsonl");
    std::fs::write(&path, script).unwrap();
    let mut s = Session::new("script", Kind::Claude, None, rect);
    s.env.insert("ORBIT_FIXTURE_SCRIPT".into(), path.to_str().unwrap().into());
    let id = ui.app.add_session(s, Start::Fresh);
    ui.app.activate(Some(&id));
    id
}

fn body(ui: &Ui, id: &str) -> Pos2 {
    ui.at(id, 0.5, 0.6)
}

#[test]
fn looking_at_terminals_changes_nothing_and_sends_nothing() {
    let (mut ui, ids) = three();
    ui.app.doc.current_mut().camera = Camera { origin: point(-100.0, -100.0), zoom: 0.5 };
    ui.app.activate(None);
    ui.settle();
    let places = |ui: &Ui| (ui.app.doc.current().camera, ids.each_ref().map(|id| ui.rect(id)));
    let before = places(&ui);
    ui.hold(CTRL_SHIFT);
    for id in &ids {
        ui.point(body(&ui, id));
        ui.settle();
        assert_eq!(ui.peeked(), Some(id.as_str()));
        assert_eq!(ui.texts("raw ready").len(), 0, "a terminal is drawn as a mesh");
        ui.roll(3.0);
    }
    ui.hold(NONE);
    assert_eq!(ui.peeked(), None, "it leaves with the first frame");
    assert!(ui.app.selected().is_empty());
    assert_eq!(places(&ui), before);
    for id in &ids {
        ui.app.terminal(id).unwrap().pty().write(b"x").unwrap();
        ui.wait(id, "<78>");
        assert_eq!(ui.screen(id).matches('<').count(), 1, "no byte arrived before this one");
    }
}

#[test]
fn the_terminal_in_use_keeps_the_keyboard() {
    let (mut ui, ids) = three();
    ui.hold(CTRL_SHIFT);
    ui.point(body(&ui, &ids[2]));
    ui.settle();
    assert_eq!(ui.peeked(), Some(ids[2].as_str()));
    assert_eq!(ui.app.selected(), [ids[0].as_str()]);
    // The one in use can already be read.
    ui.point(body(&ui, &ids[0]));
    ui.settle();
    assert_eq!(ui.peeked(), None);
    ui.point(body(&ui, &ids[2]));
    ui.settle();
    ui.hold(NONE);
    ui.letter(Key::X, "x");
    ui.wait(&ids[0], "<78>");
    assert!(!ui.screen(&ids[2]).contains('<'));
}

#[test]
fn shortcuts_work_without_a_flash() {
    let (mut ui, ids) = three();
    ui.point(body(&ui, &ids[1]));
    ui.hold(CTRL_SHIFT);
    assert!(!ui.appears_within(130), "a shortcut has this long");
    ui.frame(vec![press(Key::K, true, CTRL_SHIFT)]);
    ui.frame(vec![press(Key::K, false, CTRL_SHIFT)]);
    assert!(ui.app.dialog_open());
    ui.hold(NONE);
    ui.key(Key::Escape, NONE);
    ui.settle();
    assert!(!ui.app.dialog_open());

    // A key that comes late takes the panel away until the keys are held again.
    ui.hold(CTRL_SHIFT);
    assert!(ui.appears_within(200));
    let minimap = ui.app.settings.show_minimap;
    ui.frame(vec![press(Key::M, true, CTRL_SHIFT)]);
    assert_eq!(ui.peeked(), None);
    assert_ne!(ui.app.settings.show_minimap, minimap);
    ui.frame(vec![press(Key::M, false, CTRL_SHIFT)]);
    assert!(!ui.appears_within(400));
    ui.hold(NONE);
    ui.hold(CTRL_SHIFT);
    assert!(ui.appears_within(200));
    // So does a press of a button.
    ui.button(EMPTY, PointerButton::Primary, true);
    assert_eq!(ui.peeked(), None);
    ui.button(EMPTY, PointerButton::Primary, false);
    ui.hold(NONE);
}

#[test]
fn copying_still_works() {
    let (mut ui, ids) = three();
    let (from, to) = (ui.at(&ids[0], 0.03, 0.19), ui.at(&ids[0], 0.6, 0.19));
    ui.drag(from, to, PointerButton::Primary);
    ui.point(body(&ui, &ids[1]));
    ui.hold(CTRL_SHIFT);
    ui.frame(vec![press(Key::C, true, CTRL_SHIFT)]);
    ui.frame(vec![press(Key::C, false, CTRL_SHIFT)]);
    assert!(!ui.appears_within(300));
    ui.hold(NONE);
    assert!(ui.app.test_clipboard.as_deref().unwrap().contains("raw"), "{:?}", ui.app.test_clipboard);
}

#[test]
fn nothing_stays_when_the_window_loses_the_keys() {
    let (mut ui, ids) = three();
    let there = body(&ui, &ids[1]);
    ui.point(there);
    ui.hold(CTRL_SHIFT);
    assert!(ui.appears_within(200));
    ui.draw(egui::RawInput { focused: false, ..ui.input(vec![Event::WindowFocused(false)]) });
    assert_eq!(ui.peeked(), None, "another window has the focus");
    // The release went to that window.
    assert!(!ui.appears_within(400));

    ui.hold(CTRL_SHIFT);
    assert!(ui.appears_within(200));
    ui.frame(vec![Event::PointerGone]);
    assert_eq!(ui.peeked(), None, "the pointer has left the window");
    ui.hold(NONE);
    ui.point(there);
    assert!(!ui.appears_within(400));
}

#[test]
fn the_keys_can_be_chosen() {
    let (mut ui, ids) = three();
    ui.point(body(&ui, &ids[1]));
    // AltGr is Ctrl and Alt.
    for m in [CTRL, Modifiers::SHIFT, Modifiers { alt: true, ..CTRL }, Modifiers { alt: true, ..CTRL_SHIFT }]
    {
        ui.hold(m);
        assert!(!ui.appears_within(300), "{m:?}");
        ui.hold(NONE);
    }
    for (key, both, one) in
        [(PeekKey::CtrlShift, true, false), (PeekKey::RightCtrl, false, true), (PeekKey::Off, false, false)]
    {
        ui.app.settings.blocks.peek.key = key;
        ui.hold(CTRL_SHIFT);
        assert_eq!(ui.appears_within(300), both, "Ctrl+Shift with {key:?}");
        ui.hold(NONE);
        ui.right_ctrl(true);
        assert_eq!(ui.appears_within(300), one, "right Ctrl with {key:?}");
        ui.right_ctrl(false);
        ui.hold(CTRL);
        assert!(!ui.appears_within(300), "left Ctrl with {key:?}");
        ui.hold(NONE);
    }
}

#[test]
fn the_wheel_scrolls_only_the_panel() {
    let mut ui = Ui::new();
    let used = ui.add("used", &["flood", "300", "hold"], 100.0);
    let other = ui.add("other", &["flood", "300", "hold"], 600.0);
    for id in [&used, &other] {
        ui.wait(id, "flood done");
        // The line break after it can come later, and moves a terminal that is scrolled.
        let on_a_new_line = |a: &App| {
            a.terminal(id).unwrap().with(|t| {
                let at = t.grid().cursor.point;
                at.column.0 == 0 && t.grid()[at].c == ' '
            })
        };
        ui.until("the end of the line", on_a_new_line);
    }
    ui.app.activate(Some(&used));
    ui.settle();
    ui.app.terminal(&other).unwrap().scroll(7);
    let camera = ui.app.doc.current().camera;
    ui.point(body(&ui, &other));
    ui.hold(CTRL_SHIFT);
    ui.settle();
    assert!(ui.texts("lines up").is_empty(), "it starts with the newest lines");
    ui.roll(4.0);
    assert_eq!(ui.texts("12 lines up").len(), 1);
    ui.roll(-1.0);
    assert_eq!(ui.texts("9 lines up").len(), 1);
    ui.roll(-50.0);
    assert!(ui.texts("lines up").is_empty());
    ui.roll(1000.0);
    assert_eq!(ui.texts("lines up").len(), 1);
    assert_eq!((ui.offset(&used), ui.offset(&other)), (0, 7));
    assert_eq!(ui.app.doc.current().camera, camera);
    // The next look starts again with the newest lines.
    ui.hold(NONE);
    ui.hold(CTRL_SHIFT);
    ui.settle();
    assert!(ui.peeked().is_some() && ui.texts("lines up").is_empty());
}

#[test]
fn a_wheel_before_the_panel_zooms_as_usual() {
    let (mut ui, ids) = three();
    let zoom = ui.app.doc.current().camera.zoom;
    ui.point(body(&ui, &ids[1]));
    ui.hold(CTRL_SHIFT);
    ui.roll(-1.0);
    assert!(ui.app.doc.current().camera.zoom < zoom);
    assert!(!ui.appears_within(300), "the user is zooming");
}

#[test]
fn bars_lead_to_the_panel_too() {
    let mut ui = Ui::new();
    let scenes = [("permission", Status::Permission), ("question", Status::Question)];
    let ids = ui.scenes(&scenes);
    ui.app.doc.current_mut().session_mut(&ids[1]).unwrap().rect.x = 9000.0;
    // Both are out of view, one on each side.
    ui.app.doc.current_mut().camera = Camera { origin: point(4000.0, 0.0), zoom: 1.0 };
    ui.settle();
    ui.hold(CTRL_SHIFT);

    for (i, name) in ["the left mark", "the right mark"].into_iter().enumerate() {
        let marks = [0, 1].map(|n| ui.mark(n).expect("a mark").center());
        let far = |a: &Pos2, b: &Pos2| a.x.total_cmp(&b.x);
        let at = if i == 0 { marks.into_iter().min_by(far) } else { marks.into_iter().max_by(far) };
        ui.point(at.unwrap());
        ui.settle();
        assert_eq!(ui.peeked(), Some(ids[i].as_str()), "{name}");
    }

    let map = ui.bar("minimap");
    for (id, (name, kind)) in ids.iter().zip(scenes) {
        let blocks = ui.filled(orbit::theme::alpha(kind.color(), 1.0));
        let block = blocks.into_iter().find(|b| map.contains_rect(*b)).expect("a block of the minimap");
        ui.point(block.center());
        ui.settle();
        assert_eq!(ui.peeked(), Some(id.as_str()), "the block of {name}");
    }

    ui.hold(NONE);
    ui.app.trigger(Action::Queue);
    ui.settle();
    ui.hold(CTRL_SHIFT);
    for id in &ids {
        let name = &ui.app.doc.current().session(id).unwrap().name.clone();
        let row = ui.texts(name).into_iter().find(|p| ui.bar("queue").contains(*p));
        ui.point(row.expect("a row of the queue"));
        ui.settle();
        assert_eq!(ui.peeked(), Some(id.as_str()), "the row of {name}");
    }
    ui.point(EMPTY);
    assert_eq!(ui.peeked(), None);
    ui.hold(NONE);
    let states: Vec<_> = ui.app.queue().iter().map(|a| (a.status.kind, a.status.alerting())).collect();
    assert_eq!(states, [(Status::Permission, true), (Status::Question, true)], "still not seen");
}

#[test]
fn the_panel_fits_beside_the_pointer() {
    let mut ui = Ui::new();
    // 1366x768 and 1920x1080 at 100%, then at 150%.
    for (w, h) in [(1366.0, 768.0), (1920.0, 1080.0), (911.0, 512.0), (1280.0, 720.0)] {
        ui.size = vec2(w, h);
        for grid in [(40.0, 12.0), (100.0, 30.0), (240.0, 70.0)] {
            // A card under the whole window: the pointer is on it everywhere.
            ui.app.doc.current_mut().sessions.clear();
            let (gw, gh) = (grid.0 * 8.0 + SIZE.0 - 320.0, grid.1 * 17.0 + SIZE.1 - 204.0);
            let id = ui.add_at("one", &["idle"], Rect::new(0.0, 0.0, gw, gh));
            ui.app.activate(None);
            ui.until("the terminal", |a| a.terminal(&id).is_some());
            let zoom = 1.1 * (f64::from(w) / gw).max(f64::from(h) / gh);
            ui.app.doc.current_mut().camera = Camera { origin: point(0.0, 0.0), zoom };
            ui.settle();
            for (fx, fy) in [(0.02, 0.5), (0.98, 0.5), (0.5, 0.3), (0.3, 0.7), (0.6, 0.6)] {
                let at = pos2(w * fx, h * fy);
                ui.point(at);
                ui.hold(CTRL_SHIFT);
                ui.settle();
                let when = format!("{w}x{h}, grid {grid:?}, pointer {at:?}");
                let r = ui.panel();
                assert!(ui.window().contains_rect(r), "{when}: {r:?}");
                assert!(r.width() <= w * 0.8 + 0.5 && r.height() <= h * 0.8 + 0.5, "{when}: {r:?}");
                let room = at.x.max(w - at.x) > r.width() + 40.0;
                assert!(!room || !r.contains(at), "{when}: {r:?} covers the pointer");
                ui.hold(NONE);
            }
            ui.app.discard(&id);
        }
    }
}

#[test]
fn a_terminal_that_does_not_run_says_so() {
    let mut ui = Ui::new();
    let id = ui.place("old", tool(&["idle"]), None, Rect::new(100.0, 100.0, SIZE.0, SIZE.1));
    ui.app.doc.current_mut().camera = Camera { origin: point(0.0, 0.0), zoom: 0.4 };
    ui.settle();
    let before = ui.texts("Not running").len();
    ui.point(body(&ui, &id));
    ui.hold(CTRL_SHIFT);
    ui.settle();
    assert_eq!(ui.peeked(), Some(id.as_str()));
    assert_eq!(ui.texts("Not running").len(), before + 1);
}

#[test]
fn a_window_at_rest_draws_nothing_for_the_panel() {
    let (mut ui, ids) = three();
    ui.app.settings.blocks.load.show_load = false;
    ui.point(body(&ui, &ids[1]));
    ui.settle();
    // Late output of a program may still ask for a frame. A loop would never let this end.
    let rests = |ui: &mut Ui, what| ui.until_drawn(what, |ui| ui.next_frame >= Duration::from_secs(1));
    rests(&mut ui, "a window at rest");
    ui.hold(CTRL_SHIFT);
    assert!(ui.next_frame <= Duration::from_millis(150), "it comes without another event");
    ui.settle();
    assert!(ui.peeked().is_some());
    rests(&mut ui, "a panel at rest");
    assert!(ui.peeked().is_some());
    ui.hold(NONE);
    rests(&mut ui, "a window without the panel");
}

#[test]
fn the_panel_follows_a_program_that_writes() {
    let mut ui = Ui::new();
    let id = ui.add("busy", &["tick", "20"], 100.0);
    ui.app.activate(None);
    ui.wait(&id, "step 20");
    // Too far away for the card to show any text.
    ui.app.doc.current_mut().camera = Camera { origin: point(0.0, 0.0), zoom: 0.2 };
    ui.settle();
    ui.point(body(&ui, &id));
    ui.hold(CTRL_SHIFT);
    ui.settle();
    let first = ui.rows_drawn();
    ui.until_drawn("new lines", |ui| ui.rows_drawn() != first);
    // Looking back, the lines stay where they are, so there are more and more below them.
    ui.roll(2.0);
    let up = |ui: &Ui| {
        let mut all = ui.flat().into_iter().filter_map(|(_, s)| match s {
            Shape::Text(t) => t.galley.text().strip_suffix(" lines up")?.parse::<usize>().ok(),
            _ => None,
        });
        all.next_back().expect("the distance is shown")
    };
    let before = up(&ui);
    assert!(before >= 6, "{before}");
    ui.until_drawn("lines below", |ui| up(ui) > before + 3);
}

#[test]
fn settings_change_the_keys() {
    let mut ui = Ui::new();
    ui.show(Action::Settings);
    ui.click_text("Shortcuts");
    let row = ui.texts("New terminal")[0];
    ui.wheel(row, -200.0, NONE);
    ui.click_text("Off");
    assert_eq!(ui.app.settings.blocks.peek.key, PeekKey::Off);
    ui.click_text("Right Ctrl");
    assert_eq!(ui.app.settings.blocks.peek.key, PeekKey::RightCtrl);
}

#[test]
fn a_terminal_taller_than_the_panel_shows_where_its_text_is() {
    let mut ui = Ui::new();
    ui.size = vec2(911.0, 512.0);
    let id = ui.add_at("tall", &["echo", "A"], Rect::new(0.0, 0.0, SIZE.0, 90.0 * 17.0));
    ui.app.activate(None);
    ui.wait(&id, "echo A ready");
    ui.app.doc.current_mut().camera = Camera { origin: point(0.0, 0.0), zoom: 0.3 };
    ui.settle();
    ui.point(ui.at(&id, 0.5, 0.5));
    ui.hold(CTRL_SHIFT);
    ui.settle();
    // One line of text at the top of a screen that is empty below.
    assert!(ui.rows_drawn().vertices.len() >= 4 * "echoAready".len(), "empty rows");
}

#[test]
fn a_program_that_follows_the_pointer_hears_nothing() {
    let script = concat!(
        r#"{"print":"\u001b[?1003h\u001b[?1006hfollows"}"#,
        "\n",
        r#"{"key":{"any":"got"}}"#,
        "\n",
        r#"{"label":"got"}"#,
        "\n",
        r#"{"print":" MOVED"}"#,
        "\n",
        r#"{"wait":600000}"#,
    );
    for key in [PeekKey::RightCtrl, PeekKey::CtrlShift] {
        let keys = |ui: &mut Ui, down| match key {
            PeekKey::RightCtrl => ui.right_ctrl(down),
            _ => ui.hold(if down { CTRL_SHIFT } else { NONE }),
        };
        let mut ui = Ui::new();
        ui.app.settings.blocks.peek.key = key;
        let id = plays(&mut ui, script, Rect::new(100.0, 100.0, SIZE.0, SIZE.1));
        ui.wait(&id, "follows");
        ui.app.doc.current_mut().camera = Camera { origin: point(0.0, 0.0), zoom: 1.0 };
        ui.settle();
        keys(&mut ui, true);
        for x in [0.2, 0.4, 0.6, 0.8] {
            ui.point(ui.at(&id, x, 0.5));
            ui.settle();
        }
        keys(&mut ui, false);
        ui.settle();
        std::thread::sleep(Duration::from_millis(200));
        assert!(!ui.screen(&id).contains("MOVED"), "{key:?}");
        // It does follow the pointer once the keys are up.
        ui.point(ui.at(&id, 0.3, 0.5));
        ui.wait(&id, "MOVED");
    }
}

#[test]
fn the_newest_lines_come_back_when_a_full_screen_program_ends() {
    let mut ui = Ui::new();
    ui.size = vec2(911.0, 512.0);
    let lines = r"line\r\n".repeat(300);
    let script = [
        &format!(r#"{{"print":"{lines}\u001b[?1049h\u001b[60;1Hfull screen"}}"#),
        r#"{"key":{"any":"end"}}"#,
        r#"{"label":"end"}"#,
        r#"{"print":"\u001b[?1049lended"}"#,
        r#"{"wait":600000}"#,
    ];
    let id = plays(&mut ui, &script.join("\n"), Rect::new(0.0, 0.0, SIZE.0, 70.0 * 17.0));
    ui.wait(&id, "full screen");
    ui.app.activate(None);
    ui.app.doc.current_mut().camera = Camera { origin: point(0.0, 0.0), zoom: 0.3 };
    ui.settle();
    ui.point(ui.at(&id, 0.5, 0.5));
    ui.hold(CTRL_SHIFT);
    ui.settle();
    ui.roll(1.0);
    assert_eq!(ui.texts("3 lines up").len(), 1);
    ui.app.terminal(&id).unwrap().pty().write(b"x").unwrap();
    ui.wait(&id, "ended");
    ui.settle();
    assert!(ui.peeked().is_some());
    assert!(ui.texts("lines up").is_empty());
}

#[test]
fn a_panel_ends_with_its_terminal_and_with_a_release_in_a_frame_that_is_not_drawn() {
    let (mut ui, ids) = three();
    ui.point(body(&ui, &ids[1]));
    ui.hold(CTRL_SHIFT);
    ui.settle();
    assert_eq!(ui.peeked(), Some(ids[1].as_str()));
    ui.app.discard(&ids[1]);
    ui.frame(vec![]);
    assert_eq!(ui.peeked(), None);
    ui.point(body(&ui, &ids[2]));
    ui.settle();
    assert_eq!(ui.peeked(), Some(ids[2].as_str()));
    // Minimized: the release goes to another window.
    ui.no_frame(true, vec![]);
    ui.modifiers = NONE;
    ui.frame(vec![]);
    assert_eq!(ui.peeked(), None);
    assert!(!ui.appears_within(300));
}
