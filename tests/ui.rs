//! Drives the real application with synthetic window input and real pseudoconsoles, without a
//! window. Uses its own data directory and clipboard, and never starts Claude Code.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::App as _;
use eframe::egui::{self, Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, pos2, vec2};
use orbit::app::status::Kind as Status;
use orbit::app::{App, HEADER, PAD, Start};
use orbit::geometry::{Camera, Rect, point};
use orbit::model::{Kind, Session};
use orbit::settings::Action;

const CTRL: Modifiers = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
const CTRL_SHIFT: Modifiers = Modifiers { ctrl: true, command: true, shift: true, ..Modifiers::NONE };

struct Ui {
    ctx: egui::Context,
    app: App,
    frame: eframe::Frame,
    dir: PathBuf,
    clock: Instant,
    modifiers: Modifiers,
}

fn fixture() -> String {
    env!("CARGO_BIN_EXE_orbit-fixture").to_owned()
}

/// Asks Windows for a live process. An ended one can still be opened while a handle to it exists.
fn fixture_runs(pid: u32) -> bool {
    let out = std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/FI", "IMAGENAME eq orbit-fixture.exe", "/NH"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).contains("orbit-fixture")
}

impl Ui {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("orbit-ui-{}", orbit::platform::uuid_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        // Reduced motion makes camera changes immediate and the tests deterministic.
        let settings = serde_json::json!({ "version": 1, "data": {
            "claude_path": fixture(), "reduced_motion": true, "snapping": false,
            "notify_actions": false, "notify_finished": false
        }});
        std::fs::write(dir.join("settings.json"), settings.to_string()).unwrap();
        Self::open(dir)
    }

    fn open(dir: PathBuf) -> Self {
        let ctx = egui::Context::default();
        let mut app = App::with_dir(&ctx, dir.clone());
        app.test_clipboard = Some(String::new());
        let frame = eframe::Frame::_new_kittest();
        let mut ui = Self { ctx, app, frame, dir, clock: Instant::now(), modifiers: Modifiers::NONE };
        ui.frame(vec![]);
        ui
    }

    fn frame(&mut self, events: Vec<Event>) {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 1000.0))),
            time: Some(self.clock.elapsed().as_secs_f64()),
            focused: true,
            events,
            ..Default::default()
        };
        self.app.raw_input_hook(&self.ctx, &mut input);
        let (app, frame) = (&mut self.app, &mut self.frame);
        let mut output = self.ctx.run_ui(input, |ui| app.ui(ui, frame));
        output.textures_delta.clear();
    }

    fn until(&mut self, what: &str, mut f: impl FnMut(&App) -> bool) {
        let end = Instant::now() + Duration::from_secs(25);
        while !f(&self.app) {
            assert!(Instant::now() < end, "timed out waiting for {what}");
            self.frame(vec![]);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn add(&mut self, name: &str, args: &[&str], x: f64) -> String {
        let kind = Kind::Custom { program: fixture(), args: args.iter().map(|a| (*a).to_owned()).collect() };
        // 40 x 12 cells at the default 8 x 17 cell.
        let rect = Rect::new(x, 100.0, 40.0 * 8.0 + 2.0 * PAD, 12.0 * 17.0 + 2.0 * PAD + HEADER);
        let id = self.app.add_session(Session::new(name, kind, None, rect), Start::Fresh);
        self.app.doc.current_mut().camera = Camera::default();
        id
    }

    fn wait(&mut self, id: &str, text: &str) {
        self.until(text, |a| a.terminal(id).is_some_and(|t| t.screen_text().contains(text)));
        self.frame(vec![]);
    }

    fn screen(&self, id: &str) -> String {
        self.app.terminal(id).unwrap().screen_text()
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        self.modifiers = modifiers;
        let press = |pressed| Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers };
        self.frame(vec![press(true)]);
        self.frame(vec![press(false)]);
        self.modifiers = Modifiers::NONE;
        self.frame(vec![]);
    }

    fn text(&mut self, t: &str) {
        self.frame(vec![Event::Text(t.into())]);
    }

    fn button(&mut self, pos: Pos2, button: PointerButton, pressed: bool) {
        let modifiers = self.modifiers;
        self.frame(vec![Event::PointerMoved(pos), Event::PointerButton { pos, button, pressed, modifiers }]);
    }

    fn click(&mut self, p: Pos2) {
        // Far enough apart in time never to become a double click.
        std::thread::sleep(Duration::from_millis(420));
        self.frame(vec![Event::PointerMoved(p)]);
        self.button(p, PointerButton::Primary, true);
        self.button(p, PointerButton::Primary, false);
    }

    fn drag(&mut self, from: Pos2, to: Pos2, button: PointerButton) {
        std::thread::sleep(Duration::from_millis(420));
        self.frame(vec![Event::PointerMoved(from)]);
        self.button(from, button, true);
        for i in 1..=6 {
            self.frame(vec![Event::PointerMoved(from + (to - from) * (i as f32 / 6.0))]);
        }
        self.button(to, button, false);
    }

    fn wheel(&mut self, p: Pos2, lines: f32, modifiers: Modifiers) {
        self.modifiers = modifiers;
        self.frame(vec![
            Event::PointerMoved(p),
            Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta: vec2(0.0, lines),
                modifiers,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
            },
        ]);
        self.modifiers = Modifiers::NONE;
        // Text is redrawn sharply once the camera has settled.
        std::thread::sleep(Duration::from_millis(100));
        self.frame(vec![]);
    }

    fn rect(&self, id: &str) -> Rect {
        self.app.doc.current().session(id).unwrap().rect
    }

    /// Screen position inside a session, as fractions of its frame.
    fn at(&self, id: &str, fx: f64, fy: f64) -> Pos2 {
        let r = self.rect(id);
        let p = self.app.doc.current().camera.to_screen(point(r.x + r.w * fx, r.y + r.h * fy));
        pos2(p.x as f32, p.y as f32)
    }

    fn header(&self, id: &str) -> Pos2 {
        self.at(id, 0.4, 0.06)
    }
}

impl Drop for Ui {
    fn drop(&mut self) {
        self.app.on_exit(None);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn keys_reach_only_the_active_terminal() {
    let mut ui = Ui::new();
    let a = ui.add("a", &["echo", "A"], 100.0);
    let b = ui.add("b", &["echo", "B"], 600.0);
    ui.wait(&a, "echo A ready");
    ui.wait(&b, "echo B ready");
    ui.click(ui.at(&a, 0.5, 0.6));
    ui.text("one");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&a, "[A] one");
    ui.click(ui.at(&b, 0.5, 0.6));
    ui.text("two");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&b, "[B] two");
    assert!(!ui.screen(&a).contains("two") && !ui.screen(&b).contains("one"));
    // The empty canvas owns no terminal.
    ui.click(pos2(1300.0, 800.0));
    ui.text("lost");
    ui.key(Key::Enter, Modifiers::NONE);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!ui.screen(&a).contains("lost") && !ui.screen(&b).contains("lost"));
}

#[test]
fn control_keys_reach_programs_and_shortcuts_do_not() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    ui.click(ui.at(&id, 0.5, 0.6));
    for (k, m, expect) in [
        (Key::C, CTRL, "<03>"),
        (Key::D, CTRL, "<04>"),
        (Key::R, CTRL, "<12>"),
        (Key::L, CTRL, "<0c>"),
        (Key::Escape, Modifiers::NONE, "<1b>"),
        (Key::Tab, Modifiers::NONE, "<09>"),
        (Key::ArrowUp, Modifiers::NONE, "<1b><5b><41>"),
    ] {
        ui.key(k, m);
        ui.wait(&id, expect);
    }
    let before = ui.screen(&id);
    ui.key(Key::K, CTRL_SHIFT);
    assert!(ui.app.dialog_open(), "the palette opens from inside a terminal");
    ui.text("zz");
    ui.key(Key::Escape, Modifiers::NONE);
    assert!(!ui.app.dialog_open());
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(ui.screen(&id), before, "keys typed in a dialog never leak into the terminal");
}

#[test]
fn camera_changes_never_resize_the_program() {
    let mut ui = Ui::new();
    let id = ui.add("size", &["size", "30"], 100.0);
    ui.wait(&id, "size 40x12");
    let start = ui.app.doc.current().camera;
    let p = pos2(1200.0, 700.0);
    let anchor = start.to_world(point(1200.0, 700.0));
    for lines in [-1.0, -3.0, -5.0, 4.0, 9.0] {
        ui.wheel(p, lines, CTRL);
        let c = ui.app.doc.current().camera;
        let q = c.to_screen(anchor);
        assert!((q.x - 1200.0).abs() < 0.01 && (q.y - 700.0).abs() < 0.01, "zoom keeps the cursor fixed");
    }
    assert_ne!(ui.app.doc.current().camera.zoom, 1.0);
    ui.drag(pos2(1400.0, 900.0), pos2(1300.0, 850.0), PointerButton::Middle);
    ui.app.fit_all();
    ui.frame(vec![]);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(ui.screen(&id).matches("size ").count(), 1);
    ui.app.doc.current_mut().camera = Camera::default();
    let r = ui.rect(&id);
    let corner = pos2(r.right() as f32, r.bottom() as f32);
    ui.drag(corner, corner + vec2(80.0, 34.0), PointerButton::Primary);
    ui.wait(&id, "size 50x14");
}

#[test]
fn frames_move_and_undo_restores_layout_only() {
    let mut ui = Ui::new();
    let a = ui.add("a", &["echo", "A"], 100.0);
    let b = ui.add("b", &["echo", "B"], 600.0);
    ui.wait(&a, "echo A ready");
    ui.wait(&b, "echo B ready");
    let (ra, rb) = (ui.rect(&a), ui.rect(&b));
    let from = ui.header(&a);
    ui.drag(from, from + vec2(30.0, 200.0), PointerButton::Primary);
    let moved = ui.rect(&a);
    assert!((moved.x - ra.x - 30.0).abs() < 0.01 && (moved.y - ra.y - 200.0).abs() < 0.01);
    assert_eq!(ui.rect(&b), rb);
    ui.text("kept");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&a, "[A] kept");
    ui.app.trigger(Action::Undo);
    ui.frame(vec![]);
    assert_eq!(ui.rect(&a), ra);
    assert_eq!(ui.screen(&a).matches("[A] kept").count(), 1, "undo never replays input");
}

#[test]
fn ctrl_drag_moves_a_terminal_from_its_body() {
    let mut ui = Ui::new();
    let a = ui.add("a", &["raw"], 100.0);
    let b = ui.add("b", &["echo", "B"], 600.0);
    ui.wait(&a, "raw ready");
    ui.wait(&b, "echo B ready");
    let (ra, rb) = (ui.rect(&a), ui.rect(&b));
    let by = vec2(30.0, 200.0);
    let ctrl_drag = |ui: &mut Ui, from: Pos2| {
        ui.modifiers = CTRL;
        ui.drag(from, from + by, PointerButton::Primary);
        ui.modifiers = Modifiers::NONE;
    };
    let shifted = |r: Rect, now: Rect| {
        (now.x - r.x - 30.0).abs() < 0.01
            && (now.y - r.y - 200.0).abs() < 0.01
            && (now.w, now.h) == (r.w, r.h)
    };
    let from = ui.at(&a, 0.5, 0.6);
    ctrl_drag(&mut ui, from);
    assert!(shifted(ra, ui.rect(&a)));
    assert_eq!(ui.rect(&b), rb);
    // Nothing was selected as text: Ctrl+C still interrupts, in the terminal that moved.
    ui.key(Key::C, CTRL);
    ui.wait(&a, "<03>");
    ui.app.trigger(Action::Undo);
    ui.frame(vec![]);
    assert_eq!(ui.rect(&a), ra);

    // Without movement, Ctrl+click on a header still adds to the selection, which moves together.
    ui.click(ui.header(&a));
    ui.modifiers = CTRL;
    ui.click(ui.header(&b));
    ui.modifiers = Modifiers::NONE;
    assert_eq!((ui.rect(&a), ui.rect(&b)), (ra, rb));
    let from = ui.at(&b, 0.5, 0.6);
    ctrl_drag(&mut ui, from);
    assert!(shifted(ra, ui.rect(&a)) && shifted(rb, ui.rect(&b)));

    // Without movement, Ctrl+click on a body still activates that terminal.
    ui.modifiers = CTRL;
    ui.click(ui.at(&b, 0.5, 0.6));
    ui.modifiers = Modifiers::NONE;
    ui.text("hi");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&b, "[B] hi");
}

#[test]
fn selection_copies_and_ctrl_c_then_interrupts() {
    let mut ui = Ui::new();
    let id = ui.add("raw", &["raw"], 100.0);
    ui.wait(&id, "raw ready");
    let r = ui.rect(&id);
    let y = (r.y + HEADER + PAD) as f32 + 8.0;
    let x = (r.x + PAD) as f32;
    ui.drag(pos2(x + 1.0, y), pos2(x + 8.0 * 3.0 - 1.0, y), PointerButton::Primary);
    ui.key(Key::C, CTRL);
    assert_eq!(ui.app.test_clipboard.as_deref(), Some("raw"));
    assert!(!ui.screen(&id).contains("<03>"));
    ui.key(Key::C, CTRL);
    ui.wait(&id, "<03>");
}

#[test]
fn risky_paste_asks_first() {
    let mut ui = Ui::new();
    let id = ui.add("echo", &["echo", "E"], 100.0);
    ui.wait(&id, "echo E ready");
    ui.click(ui.at(&id, 0.5, 0.6));
    ui.app.test_clipboard = Some("safe\n".into());
    ui.key(Key::V, CTRL);
    ui.wait(&id, "safe");
    std::thread::sleep(Duration::from_millis(200));
    assert!(!ui.screen(&id).contains("[E] safe"), "a trailing line break does not run the command");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.wait(&id, "[E] safe");
    ui.app.test_clipboard = Some("first\nsecond\n".into());
    ui.key(Key::V, CTRL);
    assert!(ui.app.dialog_open());
    ui.key(Key::Escape, Modifiers::NONE);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!ui.app.dialog_open() && !ui.screen(&id).contains("first"));
}

#[test]
fn wheel_scrolls_the_active_terminal_and_pans_elsewhere() {
    let mut ui = Ui::new();
    let id = ui.add("flood", &["flood", "300", "hold"], 100.0);
    ui.wait(&id, "flood done");
    ui.click(ui.at(&id, 0.5, 0.6));
    let p = ui.at(&id, 0.5, 0.6);
    let camera = ui.app.doc.current().camera;
    ui.wheel(p, 4.0, Modifiers::NONE);
    let offset = |ui: &Ui| ui.app.terminal(&id).unwrap().with(|t| t.grid().display_offset());
    assert_eq!(offset(&ui), 12);
    assert_eq!(ui.app.doc.current().camera, camera);
    ui.wheel(pos2(1300.0, 800.0), -2.0, Modifiers::NONE);
    assert_eq!(offset(&ui), 12);
    assert!(ui.app.doc.current().camera.origin.y > camera.origin.y);
}

#[test]
fn attention_queue_navigates_and_acknowledges() {
    let mut ui = Ui::new();
    let mut ids = Vec::new();
    for (i, scene) in ["done", "question", "permission", "working"].iter().enumerate() {
        let rect = Rect::new(f64::from(i as u32) * 900.0, 0.0, 816.0, 558.0);
        let mut s = Session::new(*scene, Kind::Claude, None, rect);
        s.env.insert("ORBIT_FIXTURE_SCENE".into(), (*scene).into());
        ids.push(ui.app.add_session(s, Start::Fresh));
    }
    ui.app.activate(None);
    ui.until("every session to report its state", |a| {
        let kinds: Vec<_> = a.doc.current().sessions.iter().map(|s| a.status(s).kind).collect();
        kinds == [Status::Finished, Status::Question, Status::Permission, Status::Working]
    });
    let order: Vec<_> = ui.app.queue().iter().map(|a| a.name.clone()).collect();
    assert_eq!(order, ["permission", "question", "done"]);
    // Navigation goes to the most urgent session, then walks the queue.
    ui.key(Key::J, CTRL_SHIFT);
    let visible = |ui: &Ui, id: &str| {
        let r = ui.app.doc.current().camera.rect_to_screen(ui.rect(id));
        r.x >= 0.0 && r.right() <= 1600.0
    };
    assert!(visible(&ui, &ids[2]));
    ui.key(Key::J, CTRL_SHIFT);
    assert!(visible(&ui, &ids[1]));
    // Acknowledging silences the alert, but the permission is still pending.
    ui.app.hub().unwrap().acknowledge(&ids[2]);
    let s = ui.app.status(ui.app.doc.current().session(&ids[2]).unwrap());
    assert!(s.kind == Status::Permission && s.acknowledged && !s.alerting());
    // A conversation with a turn is remembered for resuming.
    ui.frame(vec![]);
    assert!(ui.app.doc.current().session(&ids[3]).unwrap().conversation.is_some());
}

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
    ui.key(Key::Enter, Modifiers::NONE);
    assert!(!ui.app.dialog_open());
    assert_eq!(ui.app.doc.current().sessions.last().unwrap().cwd, Some(home));
}

#[test]
fn minimap_follows_the_pointer_at_a_constant_scale() {
    let mut ui = Ui::new();
    ui.add("one", &["idle"], 100.0);
    ui.frame(vec![]);
    let start = ui.app.doc.current().camera;

    // Near the corner of the map, so that the view leaves the area it showed.
    let mut p = pos2(1410.0, 835.0);
    ui.frame(vec![Event::PointerMoved(p)]);
    ui.button(p, PointerButton::Primary, true);
    let pressed = ui.app.doc.current().camera.origin;
    assert_ne!(pressed, start.origin, "the press lands on the minimap");
    for _ in 0..5 {
        ui.frame(vec![]);
    }
    assert_eq!(ui.app.doc.current().camera.origin, pressed, "a still pointer keeps the view still");

    let mut last = pressed.x;
    let mut steps = Vec::new();
    for _ in 0..5 {
        p.x += 10.0;
        ui.frame(vec![Event::PointerMoved(p)]);
        let x = ui.app.doc.current().camera.origin.x;
        steps.push(x - last);
        last = x;
    }
    assert!(steps[0] > 0.0 && steps.iter().all(|s| (s - steps[0]).abs() < 1e-3), "{steps:?}");

    ui.button(p, PointerButton::Primary, false);
    ui.frame(vec![]);
    assert_eq!(ui.app.doc.current().camera.origin.x, last, "releasing does not move the view");
    ui.app.trigger(Action::Back);
    ui.frame(vec![]);
    assert_eq!(ui.app.doc.current().camera, start, "back returns to the view before the press");
}
