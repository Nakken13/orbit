//! The window that plays a scene and saves it at each requested size.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Event, Key, Modifiers, PointerButton, Popup, Pos2, ViewportCommand, ViewportEvent, vec2,
};
use orbit::app::{App, native_options};
use orbit::persist;
use orbit::settings::Settings;

use crate::batch::View;
use crate::fixed::{self, AGES, Label};
use crate::scenes::{self, Scene};
use crate::stage::{Spot, Stage, Step};

/// The sessions waited too long to show their age in seconds; a new window can do it.
pub const TOO_OLD: i32 = 3;

const TIMEOUT: Duration = Duration::from_secs(40);
/// For a scene that was played and does not show what it should. Shorter than the time until the
/// sessions are too old, which would hide the reason.
const TIMEOUT_SHOWN: Duration = Duration::from_secs(10);
/// Longer than the fading of menus and the redrawing of terminals seen from afar.
const REST: u64 = 600;

enum Task {
    Scene(Step),
    Size(usize),
    Build,
    Settle,
    Show,
    Undo,
    /// Nothing of the scene is open any more.
    Closed,
    /// Every waiting time is in the range that captures need.
    Aged,
    Input(Event),
    Shoot(usize),
    /// Taken again when the frame it shows, the one after `Shoot`, was not fit for a capture.
    Saved {
        view: usize,
        done: Arc<AtomicBool>,
        spoiled: bool,
    },
}

struct Window {
    stage: Stage,
    scene: &'static Scene,
    views: Vec<View>,
    tasks: VecDeque<Task>,
    since: Instant,
    events: Vec<Event>,
    close: bool,
    labels: Vec<Label>,
    /// A fixed value took more or less room than the real one in the last frame.
    moved: bool,
    /// Where the next click goes, once it stayed the same for two frames.
    aim: Option<Pos2>,
}

impl Window {
    fn new(app: App, base: &Path, scene: &'static Scene, views: Vec<View>) -> Self {
        // Played once before the first capture: every capture then shows a second visit, so
        // the first size does not differ from the others, and the sessions reach their age.
        let mut tasks = vec![Task::Size(0), Task::Build, Task::Settle, Task::Show, rest(REST), Task::Undo];
        tasks.push(Task::Aged);
        for i in 0..views.len() {
            if i > 0 {
                tasks.push(Task::Undo);
            }
            tasks.extend([Task::Size(i), Task::Show, Task::Scene(Step::Still), rest(REST), Task::Shoot(i)]);
        }
        Self {
            stage: Stage::new(app, base),
            scene,
            views,
            tasks: tasks.into(),
            since: Instant::now(),
            events: Vec::new(),
            close: false,
            labels: Vec::new(),
            moved: false,
            aim: None,
        }
    }

    fn fail(&self, why: &str) -> ! {
        eprintln!("FAIL {}: {why}", self.scene.name);
        std::process::exit(1);
    }

    fn next(&mut self, tasks: impl IntoIterator<Item = Task>) {
        for (i, t) in tasks.into_iter().enumerate() {
            self.tasks.insert(i, t);
        }
    }

    fn advance(&mut self, ctx: &egui::Context) {
        let Some(task) = self.tasks.pop_front() else { std::process::exit(0) };
        if self.stage.ages().iter().any(|a| a / 1000 >= AGES.end) {
            std::process::exit(TOO_OLD);
        }
        match self.perform(ctx, task) {
            None => self.since = Instant::now(),
            Some((task, waiting_for)) => {
                let limit = if matches!(task, Task::Shoot(_)) { TIMEOUT_SHOWN } else { TIMEOUT };
                if self.since.elapsed() > limit {
                    self.fail(&format!("timed out waiting for {waiting_for}"));
                }
                self.tasks.push_front(task);
            }
        }
    }

    /// What the last frame lacks to be a capture.
    fn missing(&self) -> Option<String> {
        let text = self.scene.shows;
        if !text.is_empty() && !self.labels.iter().any(|l| l.text.starts_with(text) && l.rect.is_positive()) {
            return Some(format!("\"{text}\" to show"));
        }
        self.moved.then(|| "waiting times of equal width".to_owned())
    }

    /// Hands the task back with a reason while it has to wait.
    fn perform(&mut self, ctx: &egui::Context, task: Task) -> Option<(Task, String)> {
        let wait = |t: Task, why: &str| Some((t, why.to_owned()));
        match task {
            Task::Size(i) => {
                let v = &self.views[i];
                let ppp = ctx.pixels_per_point();
                let size = ctx.content_rect().size() * ppp;
                if ppp != v.scale {
                    ctx.set_pixels_per_point(v.scale);
                } else if (size.x.round(), size.y.round()) == (v.w as f32, v.h as f32) {
                    return None;
                } else {
                    let size = vec2(v.w as f32, v.h as f32) / ppp;
                    ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
                }
                return wait(task, "the window to take its size");
            }
            Task::Build => (self.scene.build)(&mut self.stage),
            Task::Settle => {
                if !scenes::settle(&mut self.stage) {
                    return wait(task, "the sessions to report their state");
                }
                self.stage.app.activate(None);
            }
            Task::Show => {
                let steps = (self.scene.show)(&self.stage);
                self.next(steps.into_iter().map(Task::Scene));
            }
            Task::Undo => {
                self.stage.app.activate(None);
                let own = (self.scene.undo)().into_iter().map(Task::Scene);
                let escape = || Task::Scene(Step::Press(Key::Escape));
                // The menu of a session keeps it active, and the next Escape would go to its program.
                let leave = Task::Scene(Step::run(|s| s.app.activate(None)));
                let gone = Task::Input(Event::PointerGone);
                self.next(own.chain([gone, escape(), leave, escape(), Task::Closed]));
            }
            Task::Closed => {
                let open = self.stage.app.dialog_open() != self.scene.stays || Popup::is_any_open(ctx);
                if open {
                    return wait(task, "the scene to close");
                }
            }
            Task::Aged => {
                if self.stage.ages().iter().any(|a| a / 1000 < AGES.start) {
                    return wait(task, "the sessions to get older");
                }
            }
            Task::Input(e) => self.events.push(e),
            Task::Shoot(i) => {
                if !(0..self.stage.ids.len()).all(|i| self.stage.as_told(i)) {
                    self.fail("a session is no longer in the state of the scene");
                }
                if let Some(why) = self.missing() {
                    return Some((task, why));
                }
                let done = Arc::new(AtomicBool::new(false));
                self.next([Task::Saved { view: i, done: done.clone(), spoiled: false }]);
                self.shoot(ctx, self.views[i].clone(), done);
            }
            Task::Saved { view, done, spoiled } => {
                if !done.load(Ordering::Acquire) {
                    let spoiled = spoiled || self.missing().is_some();
                    return wait(Task::Saved { view, done, spoiled }, "the capture");
                }
                if spoiled {
                    self.next([Task::Shoot(view)]);
                }
            }
            Task::Scene(step) => return self.play(ctx, step),
        }
        None
    }

    fn play(&mut self, ctx: &egui::Context, step: Step) -> Option<(Task, String)> {
        let wait = |s: Step, why: String| Some((Task::Scene(s), why));
        match step {
            Step::Run(f) => f(&mut self.stage),
            Step::Still => {
                if self.stage.app.camera_flying() || self.since.elapsed() < Duration::from_millis(100) {
                    return wait(step, "the camera to arrive".into());
                }
            }
            Step::Rest(ms) => {
                if self.since.elapsed() < Duration::from_millis(ms) {
                    return wait(step, "a pause".into());
                }
            }
            Step::Point(spot) => match self.aim(spot) {
                Some(p) => {
                    // Tooltips appear half a second after the pointer stopped.
                    self.next([Task::Input(Event::PointerMoved(p)), rest(REST)]);
                }
                None => return wait(step, format!("{spot:?}")),
            },
            Step::Click(spot) | Step::Twice(spot) | Step::Toggle(spot) | Step::Menu(spot) => {
                let Some(pos) = self.aim(spot) else { return wait(step, format!("{spot:?}")) };
                let menu = matches!(step, Step::Menu(_));
                let button = if menu { PointerButton::Secondary } else { PointerButton::Primary };
                let toggle = matches!(step, Step::Toggle(_));
                let press = |pressed| {
                    let modifiers = if toggle { Modifiers::CTRL } else { Modifiers::NONE };
                    Task::Input(Event::PointerButton { pos, button, pressed, modifiers })
                };
                let moved = Task::Input(Event::PointerMoved(pos));
                // Never close enough in time to an earlier click to count as a double click.
                let mut tasks = vec![rest(420), moved, press(true), press(false)];
                if matches!(step, Step::Twice(_)) {
                    tasks.extend([press(true), press(false)]);
                }
                tasks.push(Task::Input(Event::PointerGone));
                self.next(tasks);
            }
            Step::Drag(spot, x, y) => {
                let Some(from) = self.aim(spot) else { return wait(step, format!("{spot:?}")) };
                let button = |pressed| Event::PointerButton {
                    pos: from,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                let moved = |part: f32| Event::PointerMoved(from + vec2(x, y) * part);
                self.next(
                    [rest(420)]
                        .into_iter()
                        .chain([moved(0.0), button(true), moved(0.5), moved(1.0)].map(Task::Input)),
                );
            }
            Step::Release => {
                let (button, modifiers) = (PointerButton::Primary, Modifiers::NONE);
                self.events.push(Event::PointerButton { pos: Pos2::ZERO, button, pressed: false, modifiers });
            }
            Step::Type(text) => self.events.push(Event::Text(text.into())),
            Step::Press(key) => {
                let modifiers = Modifiers::NONE;
                let press =
                    |pressed| Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers };
                self.events.push(press(true));
                self.next([Task::Input(press(false))]);
            }
            Step::Hold(modifiers) => self.events.push(Event::ModifiersChanged(modifiers)),
            Step::Wheel(lines) => self.events.push(Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0.0, lines),
                modifiers: Modifiers::NONE,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
            }),
            Step::CloseWindow => self.close = true,
        }
        ctx.request_repaint();
        None
    }

    fn aim(&mut self, spot: Spot) -> Option<Pos2> {
        let now = self.stage.find(spot, &self.labels);
        if now.is_some() && now == self.aim {
            return self.aim.take();
        }
        self.aim = now;
        None
    }

    fn shoot(&self, ctx: &egui::Context, view: View, saved: Arc<AtomicBool>) {
        let name = self.scene.name;
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |image| {
            let [w, h] = image.resolution();
            let pixels = image.pixels().iter().map(|p| p.to_array()).collect();
            let result = if (w, h) == (view.w as usize, view.h as usize) {
                crate::compare::Image { w, h, pixels }.write(&view.out)
            } else {
                Err(format!("the capture has {w}x{h} pixels instead of {}x{}", view.w, view.h))
            };
            if let Err(e) = result {
                eprintln!("FAIL {name}: {e}");
                std::process::exit(1);
            }
            saved.store(true, Ordering::Release);
        })));
    }
}

fn rest(ms: u64) -> Task {
    Task::Scene(Step::Rest(ms))
}

impl eframe::App for Window {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        // The person using this computer must not be able to type into the capture.
        input.events = std::mem::take(&mut self.events);
        input.focused = self.scene.focused;
        if std::mem::take(&mut self.close)
            && let Some(v) = input.viewports.get_mut(&input.viewport_id)
        {
            v.events.push(ViewportEvent::Close);
        }
        self.stage.app.raw_input_hook(ctx, input);
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.stage.app.logic(ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.stage.app.ui(ui, frame);
        if let Some(draw) = self.scene.draw {
            draw(ui);
        }
        (self.labels, self.moved) = fixed::apply(&ctx);
        // A discarded pass is drawn again; the script moves on once per frame.
        if !ctx.will_discard() {
            self.advance(&ctx);
        }
        ctx.request_repaint_after(Duration::from_millis(30));
    }
}

/// Runs in its own process, ends it, and never returns.
pub fn run(scene: &'static Scene, base: PathBuf, views: Vec<View>) -> ! {
    std::fs::create_dir_all(&base).unwrap();
    // A copy, because the settings show its path, and that of the build is personal.
    let claude = base.join("claude.exe");
    std::fs::copy(crate::fixture(), &claude).unwrap();
    let mut settings = Settings {
        claude_path: Some(claude.display().to_string()),
        notify_actions: false,
        notify_finished: false,
        ..Settings::default()
    };
    // The memory of the computer that captures must not add a notice to its images.
    settings.blocks.load.warn_memory = false;
    std::fs::write(base.join("settings.json"), persist::encode(&settings).unwrap()).unwrap();
    let _held = (scene.files)(&base);
    let first = &views[0];
    let mut options = native_options([first.w as f32, first.h as f32]);
    // Off-screen and never focused, so it does not disturb whoever is using the computer.
    options.viewport = options
        .viewport
        .with_position([-6000.0, 0.0])
        .with_active(false)
        .with_decorations(false)
        .with_taskbar(false)
        .with_clamp_size_to_monitor_size(false);
    let result = eframe::run_native(
        "gallery",
        options,
        Box::new(move |cc| {
            let mut app = App::with_dir(&cc.egui_ctx, base.clone());
            // The clipboard belongs to whoever is using the computer.
            app.test_clipboard = Some(String::new());
            // The setting of this computer would show in the settings.
            app.animations = || true;
            Ok(Box::new(Window::new(app, &base, scene, views)))
        }),
    );
    eprintln!("FAIL {}: the window closed: {result:?}", scene.name);
    std::process::exit(1);
}
