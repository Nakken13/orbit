//! Drives the real application with synthetic window input and real pseudoconsoles, without a
//! window. Uses its own data directory and clipboard, and never starts Claude Code.

mod board;
mod canvas;
mod card;
mod composer;
mod controls;
mod feedback;
mod files;
mod find;
mod keyboard;
mod look;
mod mission;
mod notes;
mod prompts;
mod resources;
mod restore;
mod session;
mod shell;
mod timeline;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::App as _;
use eframe::egui::epaint::{ClippedShape, Shape};
use eframe::egui::{self, Event, Id, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, pos2, vec2};
use orbit::app::{App, HEADER, PAD, Start};
use orbit::geometry::{Camera, Rect, point};
use orbit::model::{Kind, Session};
use orbit::settings::Action;
use orbit::theme::{self, border};

const CTRL: Modifiers = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
const CTRL_SHIFT: Modifiers = Modifiers { ctrl: true, command: true, shift: true, ..Modifiers::NONE };

/// Of a terminal with 40 x 12 cells, at the default 8 x 17 cell.
const SIZE: (f64, f64) = (40.0 * 8.0 + 2.0 * PAD, 12.0 * 17.0 + 2.0 * PAD + HEADER);

struct Ui {
    ctx: egui::Context,
    app: App,
    frame: eframe::Frame,
    dir: PathBuf,
    clock: Instant,
    modifiers: Modifiers,
    shapes: Vec<ClippedShape>,
    /// Of the window, in points.
    size: egui::Vec2,
    /// How long the last frame lets the window rest.
    next_frame: Duration,
    /// Whether the last frame asked to end the composition of the input method.
    interrupts_composition: bool,
    /// What a screen reader was told about the control that got the keyboard last.
    told: Option<egui::WidgetInfo>,
}

fn fixture() -> String {
    env!("CARGO_BIN_EXE_orbit-fixture").to_owned()
}

fn tool(args: &[&str]) -> Kind {
    Kind::Custom { program: fixture(), args: args.iter().map(|a| (*a).to_owned()).collect() }
}

fn press(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
    Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers }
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
        Self::open(Self::folder())
    }

    /// New data folder that holds only settings.
    fn folder() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("orbit-ui-{}", orbit::platform::uuid_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        // Reduced motion makes camera changes immediate and the tests deterministic.
        let settings = serde_json::json!({ "version": 1, "data": {
            "claude_path": fixture(), "reduced_motion": true, "snapping": false,
            "notify_actions": false, "notify_finished": false, "warn_memory": false
        }});
        std::fs::write(dir.join("settings.json"), settings.to_string()).unwrap();
        dir
    }

    fn open(dir: PathBuf) -> Self {
        let ctx = egui::Context::default();
        let mut app = App::with_dir(&ctx, dir.clone());
        app.test_clipboard = Some(String::new());
        app.animations = || true;
        let frame = eframe::Frame::_new_kittest();
        let modifiers = Modifiers::NONE;
        let mut ui = Self {
            ctx,
            app,
            frame,
            dir,
            clock: Instant::now(),
            modifiers,
            shapes: Vec::new(),
            size: vec2(1600.0, 1000.0),
            next_frame: Duration::ZERO,
            interrupts_composition: false,
            told: None,
        };
        ui.frame(vec![]);
        ui
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.draw(self.input(events));
    }

    /// The window loses the focus and gets it back.
    fn refocus(&mut self) {
        self.draw(egui::RawInput { focused: false, ..self.input(vec![]) });
        self.settle();
    }

    /// What the close button of the window asks for.
    fn close_window(&mut self) {
        let mut input = self.input(vec![]);
        input.viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        self.draw(input);
        self.settle();
    }

    fn window(&self) -> egui::Rect {
        egui::Rect::from_min_size(Pos2::ZERO, self.size)
    }

    fn input(&self, events: Vec<Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(self.window()),
            time: Some(self.clock.elapsed().as_secs_f64()),
            focused: true,
            events,
            ..Default::default()
        }
    }

    fn draw(&mut self, mut input: egui::RawInput) {
        self.app.raw_input_hook(&self.ctx, &mut input);
        let (app, frame) = (&mut self.app, &mut self.frame);
        let mut output = self.ctx.run_ui(input, |ui| {
            app.logic(ui.ctx(), frame);
            app.ui(ui, frame);
        });
        output.textures_delta.clear();
        self.interrupts_composition =
            output.platform_output.ime.is_some_and(|i| i.should_interrupt_composition);
        for e in output.platform_output.events {
            if let egui::output::OutputEvent::FocusGained(info) = e {
                self.told = Some(info);
            }
        }
        for c in output.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = c {
                self.app.test_clipboard = Some(text);
            }
        }
        self.next_frame = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        self.shapes = output.shapes;
    }

    /// What eframe does in place of a frame while the window is minimized, or when the frame is late.
    /// Returns what Orbit asks of the window.
    fn no_frame(&mut self, minimized: bool, events: Vec<egui::ViewportEvent>) -> Vec<egui::ViewportCommand> {
        let mut input = self.input(vec![]);
        input.focused = !minimized;
        let window = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        (window.minimized, window.events) = (Some(minimized), events);
        self.app.raw_input_hook(&self.ctx, &mut input);
        let (app, frame) = (&mut self.app, &mut self.frame);
        let mut output = self.ctx.run_logic(&input, |ctx| app.logic(ctx, frame));
        output.viewport_commands.remove(&egui::ViewportId::ROOT).unwrap_or_default()
    }

    /// Every shape with its clip rectangle, in the order of painting.
    fn flat(&self) -> Vec<(egui::Rect, &Shape)> {
        fn visit<'a>(clip: egui::Rect, s: &'a Shape, all: &mut Vec<(egui::Rect, &'a Shape)>) {
            match s {
                Shape::Vec(v) => v.iter().for_each(|s| visit(clip, s, all)),
                s => all.push((clip, s)),
            }
        }
        let mut all = Vec::new();
        self.shapes.iter().for_each(|c| visit(c.clip_rect, &c.shape, &mut all));
        all
    }

    /// Middle of each visible text that contains `what`, from top to bottom.
    fn texts(&self, what: &str) -> Vec<Pos2> {
        let middle = |(clip, s): (egui::Rect, &Shape)| match s {
            Shape::Text(t) if t.galley.text().contains(what) => {
                Some(s.visual_bounding_rect().center()).filter(|p| clip.contains(*p))
            }
            _ => None,
        };
        let mut all: Vec<Pos2> = self.flat().into_iter().filter_map(middle).collect();
        all.sort_by(|a, b| a.y.total_cmp(&b.y));
        all
    }

    /// The toolbar always shows the words of what it makes: one elsewhere, as in a menu, comes before it.
    fn click_text(&mut self, what: &str) {
        self.settle();
        let mut at = self.texts(what);
        let toolbar = self.ctx.memory(|m| m.area_rect(Id::unique("toolbar")));
        let outside = |p: &Pos2| !toolbar.is_some_and(|r| r.contains(*p));
        if at.iter().any(outside) {
            at.retain(outside);
        }
        assert_eq!(at.len(), 1, "{what}");
        self.click(at[0]);
        self.settle();
    }

    /// Lets a dialog find its size and a list finish scrolling.
    fn settle(&mut self) {
        for _ in 0..20 {
            // At the pace of a screen, whatever the computer does.
            self.clock -= Duration::from_millis(16);
            self.frame(vec![]);
        }
    }

    fn until(&mut self, what: &str, mut f: impl FnMut(&App) -> bool) {
        self.until_drawn(what, |ui| f(&ui.app));
    }

    /// Waits for what a thread reads.
    fn wait_text(&mut self, what: &str) {
        self.until_drawn(what, |ui| !ui.texts(what).is_empty());
    }

    fn until_drawn(&mut self, what: &str, mut f: impl FnMut(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(25);
        while !f(self) {
            assert!(Instant::now() < end, "timed out waiting for {what}");
            self.frame(vec![]);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The control that has the keyboard and the rings in view.
    fn focus(&self) -> Option<(Id, egui::Rect, Vec<egui::Rect>)> {
        let id = self.ctx.memory(|m| m.focused())?;
        let control = self.ctx.read_response(id)?.rect;
        Some((id, control, self.rings()))
    }

    fn rings(&self) -> Vec<egui::Rect> {
        let ring = |(clip, s): (egui::Rect, &Shape)| match s {
            Shape::Rect(r) if r.stroke.color == theme::FOCUS && r.stroke.width >= border::STATE => {
                Some(r.rect.intersect(clip)).filter(|r| r.is_positive())
            }
            _ => None,
        };
        self.flat().into_iter().filter_map(ring).collect()
    }

    fn tab_to(&mut self, label: &str) {
        self.tab_until(label, |ui| {
            let at = ui.texts(label);
            ui.focus().is_some_and(|(_, control, _)| at.iter().any(|p| control.contains(*p)))
        });
    }

    fn tab_until(&mut self, what: &str, found: impl Fn(&Self) -> bool) {
        for _ in 0..60 {
            self.key(Key::Tab, Modifiers::NONE);
            if found(self) {
                return;
            }
        }
        panic!("Tab does not reach {what}");
    }

    fn show(&mut self, action: Action) {
        self.app.trigger(action);
        self.settle();
        assert!(self.app.dialog_open());
    }

    fn menu_at(&mut self, at: Pos2) {
        self.button(at, PointerButton::Secondary, true);
        self.button(at, PointerButton::Secondary, false);
        self.settle();
    }

    fn add(&mut self, name: &str, args: &[&str], x: f64) -> String {
        self.add_at(name, args, Rect::new(x, 100.0, SIZE.0, SIZE.1))
    }

    fn add_at(&mut self, name: &str, args: &[&str], rect: Rect) -> String {
        let id = self.app.add_session(Session::new(name, tool(args), None, rect), Start::Fresh);
        self.app.doc.current_mut().camera = Camera::default();
        id
    }

    /// Adds a terminal that is not running, as a restored workspace has them.
    fn place(&mut self, name: &str, kind: Kind, cwd: Option<PathBuf>, rect: Rect) -> String {
        let s = Session::new(name, kind, cwd, rect);
        let id = s.id.clone();
        self.app.doc.current_mut().sessions.push(s);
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
        // The window system reports the modifiers as keys of their own.
        let held = [
            (modifiers.ctrl, Key::ControlLeft),
            (modifiers.shift, Key::ShiftLeft),
            (modifiers.alt, Key::AltLeft),
        ];
        let held: Vec<Key> = held.into_iter().filter_map(|(on, k)| on.then_some(k)).collect();
        for k in &held {
            self.frame(vec![press(*k, true, modifiers)]);
        }
        self.frame(vec![press(key, true, modifiers)]);
        self.frame(vec![press(key, false, modifiers)]);
        self.frame(held.iter().map(|k| press(*k, false, modifiers)).collect());
        self.modifiers = Modifiers::NONE;
        self.frame(vec![]);
    }

    /// A key that writes a character, both in one frame as the window system delivers them.
    fn letter(&mut self, key: Key, text: &str) {
        self.frame(vec![press(key, true, Modifiers::NONE), Event::Text(text.into())]);
        self.frame(vec![press(key, false, Modifiers::NONE)]);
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

    /// Presses at `from` and goes to `to` without letting go.
    fn pull(&mut self, from: Pos2, to: Pos2, button: PointerButton) {
        std::thread::sleep(Duration::from_millis(420));
        self.frame(vec![Event::PointerMoved(from)]);
        self.button(from, button, true);
        for i in 1..=6 {
            self.frame(vec![Event::PointerMoved(from + (to - from) * (i as f32 / 6.0))]);
        }
    }

    fn drag(&mut self, from: Pos2, to: Pos2, button: PointerButton) {
        self.pull(from, to, button);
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

    /// Whether all of an area is in the window.
    fn sees(&self, r: Rect) -> bool {
        let s = self.app.doc.current().camera.rect_to_screen(r);
        let (w, h) = (f64::from(self.size.x), f64::from(self.size.y));
        s.x >= 0.0 && s.y >= 0.0 && s.right() <= w && s.bottom() <= h
    }

    fn rect(&self, id: &str) -> Rect {
        self.app.doc.current().item(id).unwrap().rect()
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
