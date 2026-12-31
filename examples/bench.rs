//! Measures the real application with fixture terminals: `bench <scenario> <terminals> <seconds>`.
//!
//! Scenarios: idle, active (steady output), flood (one terminal), floods (all), hidden (all flood,
//! off-screen), overview, camera (continuous zoom and pan), latency, drag (200 of 1000 objects), churn,
//! minimized, claude (fake Claude Code sessions in every state). `bench set` runs the standard ones,
//! `bench compare` applies the budgets. Figures cover the Orbit process unless their name starts with
//! `child`.

#[path = "bench/cli.rs"]
mod cli;
#[path = "bench/compare.rs"]
mod compare;
#[path = "bench/machine.rs"]
mod machine;
#[path = "bench/results.rs"]
mod results;
#[path = "bench/scenario.rs"]
mod scenario;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;
use orbit::app::{App, Start, native_options};
use orbit::geometry::{Camera, Rect, point};
use orbit::model::{Kind, Session};
use orbit::objects::{Content, Object, Text};
use orbit::platform::process::{Usage, own_usage};

use cli::Command;
use machine::Sample;
use results::{Results, Run, add_percentiles, commit, round};
use scenario::{Play, Scenario, View};

/// A run whose terminals are not all up by then is given up.
const START_LIMIT: Duration = Duration::from_secs(60);
const CLAUDE_SCENES: [&str; 7] = ["permission", "working", "done", "question", "ready", "limit", "error"];

struct Bench {
    app: App,
    dir: PathBuf,
    json: Option<PathBuf>,
    scenario: Scenario,
    /// Filled as the facts become known.
    run: Run,
    ids: Vec<String>,
    phase: u8,
    at: Instant,
    start: Sample,
    frames: u64,
    bytes: u64,
    cost: Vec<f32>,
    interval: Vec<f32>,
    last: Instant,
    sent: Option<(Instant, usize)>,
    latency: Vec<f32>,
    churned: usize,
    held: bool,
}

/// Objects of the drag scenario, in rows of 40, and how many of them move.
const OBJECTS: usize = 1000;
const DRAGGED: usize = 200;

/// A program built beside this one.
fn built(name: &str) -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    exe.parent().unwrap().parent().unwrap().join(name)
}

fn fixture() -> String {
    built("orbit-fixture.exe").display().to_string()
}

impl Bench {
    fn add(&mut self, i: usize) {
        let fixture = |args: &[&str]| Kind::Custom {
            program: fixture(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
        };
        let kind = match self.scenario.plan.play {
            Play::Claude => Kind::Claude,
            Play::Flood => fixture(&["flood", "0"]),
            Play::FirstFloods if i == 0 => fixture(&["flood", "0"]),
            Play::Scene | Play::FirstFloods => fixture(&["scene", "default"]),
            Play::Tick => fixture(&["tick", "200"]),
            Play::Raw => fixture(&["raw"]),
        };
        let cols = (self.scenario.terminals as f64).sqrt().ceil().max(1.0) as usize;
        let r = Rect::new((i % cols) as f64 * 840.0, (i / cols) as f64 * 582.0, 816.0, 558.0);
        let mut session = Session::new(format!("t{i}"), kind, None, r);
        session.env.insert("ORBIT_FIXTURE_SCENE".into(), CLAUDE_SCENES[i % CLAUDE_SCENES.len()].into());
        self.ids.push(self.app.add_session(session, Start::Fresh));
    }

    /// Above the terminals, small enough for hundreds of them to be in view.
    fn add_objects(&mut self) {
        for i in 0..OBJECTS {
            let words = format!("Note {i}. The shared service checks postal codes, so this form does not.");
            let content = Content::Text { text: Text::new(&words).unwrap() };
            let r = Rect::new((i % 40) as f64 * 110.0, (i / 40) as f64 * 70.0, 100.0, 60.0);
            self.app.doc.current_mut().add_object(Object::new(content, r));
        }
    }

    /// Where the pointer holds the first object.
    fn grip(&self) -> egui::Pos2 {
        let p = self.app.doc.current().camera.to_screen(point(50.0, 30.0));
        egui::pos2(p.x as f32, p.y as f32)
    }

    fn bytes(&self) -> u64 {
        self.ids
            .iter()
            .filter_map(|i| self.app.terminal(i))
            .map(orbit::terminal::Terminal::bytes_received)
            .sum()
    }

    fn place(&mut self, t: f64) {
        let (x, y, zoom) = match self.scenario.plan.view {
            View::Near => (-30.0, -80.0, 0.8),
            View::Close => (-200.0, -100.0, 1.0),
            View::Far => (-200.0, -200.0, 0.2),
            View::Away => (50_000.0, 50_000.0, 1.0),
            View::Moving => {
                let zoom = (0.6 + 0.5 * (t * 1.3).sin()).max(0.12);
                (300.0 * (t * 0.9).sin(), 200.0 * (t * 0.7).cos(), zoom)
            }
        };
        self.app.doc.current_mut().camera = Camera { origin: point(x, y), zoom };
    }

    fn begin(&mut self) {
        std::mem::forget(std::hint::black_box(vec![1u8; self.scenario.leak_mb << 20]));
        self.phase = 2;
        self.bytes = self.bytes();
        // The frame being drawn belongs to the preparation.
        self.frames = self.app.frames + 1;
        let now = machine::sample();
        self.run.preparation_cpu_percent = machine::shares(&self.start, &now).map(|s| round(s.background));
        self.start = now;
        self.at = Instant::now();
    }

    /// Reads every figure. Own usage comes first, because the other readings allocate and take time.
    fn finish(&mut self, window: egui::Vec2, scale: f32) -> Run {
        let wall = self.at.elapsed().as_secs_f64();
        let own = own_usage();
        let handles = machine::handles();
        let end = Sample { own: own.cpu_time, ..machine::sample() };
        let shares = machine::shares(&self.start, &end);
        let mut children = Usage::default();
        end.children.values().for_each(|&u| children += u);
        let mb = |bytes: u64| bytes as f64 / (1 << 20) as f64;
        let frames = self.app.frames.saturating_sub(self.frames) as f64;
        let output = self.bytes().saturating_sub(self.bytes) as f64;

        let hit_us = self.scenario.plan.drags.then(|| {
            // Over a frame at the bottom of the pile and over nothing: neither ends the search early.
            let (at, times) = (Instant::now(), 1000);
            for i in 0..times {
                let p = egui::pos2(300.0 + i as f32, if i % 2 == 0 { 300.0 } else { -9000.0 });
                std::hint::black_box(self.app.under(p));
            }
            at.elapsed().as_secs_f64() * 1e6 / f64::from(times)
        });

        let mut run = std::mem::take(&mut self.run);
        let m = &mut run.metrics;
        let mut put = |name: &str, v: f64| {
            m.insert(name.into(), round(v));
        };
        if let Some(us) = hit_us {
            put("hit_us", us);
        }
        put("private_mb", mb(own.private_bytes));
        put("working_set_mb", mb(own.working_set));
        if let Some(n) = handles {
            put("handles", n.into());
        }
        if let Some(n) = end.threads {
            put("threads", n.into());
        }
        put("child_processes", end.children.len() as f64);
        put("child_private_mb", mb(children.private_bytes));
        put("child_working_set_mb", mb(children.working_set));
        put("frames", frames);
        put("fps", frames / wall);
        put("output_mb_s", output / wall / 1e6);
        if let Some(s) = &shares {
            put("cpu_percent", s.own);
            put("child_cpu_percent", s.children);
        }
        if let Some((dedicated, shared)) = machine::gpu_memory() {
            put("gpu_dedicated_mb", mb(dedicated));
            put("gpu_shared_mb", mb(shared));
        }
        if self.scenario.plan.churn.is_some() {
            put("churned", self.churned as f64);
        }
        add_percentiles(m, "frame_cpu", &mut self.cost);
        add_percentiles(m, "frame_gap", &mut self.interval);
        add_percentiles(m, "latency", &mut self.latency);
        run.date = machine::now();
        run.window = [(window.x * scale).round() as u32, (window.y * scale).round() as u32];
        run.scale = scale;
        run.background_cpu_percent = shares.map(|s| round(s.background));
        run.memory_load_percent = round(machine::memory().0);
        run.check();
        run
    }
}

impl eframe::App for Bench {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        input.events.clear();
        if self.phase == 2 && self.scenario.plan.drags {
            let (t, grip) = (self.at.elapsed().as_secs_f32(), self.grip());
            let modifiers = egui::Modifiers::NONE;
            input.events.push(egui::Event::PointerMoved(if self.held {
                grip + egui::vec2((t * 2.0).sin() * 300.0, (1.0 - (t * 3.0).cos()) * 150.0)
            } else {
                grip
            }));
            if !std::mem::replace(&mut self.held, true) {
                let button = egui::PointerButton::Primary;
                input.events.push(egui::Event::PointerButton { pos: grip, button, pressed: true, modifiers });
            }
        }
        self.app.raw_input_hook(ctx, input);
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.app.logic(ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = self.at.elapsed();
        match self.phase {
            // Before its first frame Orbit does not know the size of a character, and would open every
            // terminal with 1000 x 1000 cells.
            0 if self.app.frames == 0 => ctx.request_repaint(),
            0 => {
                self.start = machine::sample();
                (0..self.scenario.terminals).for_each(|i| self.add(i));
                if self.scenario.plan.drags {
                    self.add_objects();
                }
                self.phase = 1;
                self.at = Instant::now();
            }
            1 => {
                self.place(0.0);
                self.app.activate(self.ids.first().cloned().as_deref());
                let up =
                    self.ids.iter().all(|i| self.app.terminal(i).is_some_and(|t| t.bytes_received() > 0));
                if up {
                    let seconds = round(t.as_secs_f64());
                    self.run.metrics.entry("start_seconds".into()).or_insert(seconds);
                }
                if t > START_LIMIT {
                    eprintln!("The terminals did not start in {} seconds", START_LIMIT.as_secs());
                    std::process::exit(1);
                }
                if up && t > Duration::from_secs(4) {
                    if self.scenario.plan.minimized {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                    if self.scenario.plan.drags {
                        let w = self.app.doc.current();
                        let first = w.objects.iter().take(DRAGGED).map(|o| o.id.clone()).collect();
                        self.app.select(first);
                    }
                    self.begin();
                    // The end is timed by a thread because an idle window draws nothing.
                    let (c, s) = (ctx.clone(), self.scenario.seconds);
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_secs_f32(s));
                        c.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        c.request_repaint();
                    });
                } else {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
            }
            _ => {
                if t.as_secs_f32() >= self.scenario.seconds {
                    let run = self.finish(ui.max_rect().size(), ctx.pixels_per_point());
                    println!("{run}");
                    let saved = self.json.take().map_or(Ok(()), |p| Results::new(vec![run]).save(&p));
                    if let Err(e) = &saved {
                        eprintln!("{e}");
                    }
                    let _ = std::fs::remove_dir_all(&self.dir);
                    // Skips the graceful shutdown: closing the pseudoconsoles ends the fixtures.
                    std::process::exit(saved.is_err().into());
                }
                // The cost belongs to the frame before this one; the first is the harness's own.
                if self.app.frames > self.frames
                    && let Some(c) = frame.info().cpu_usage
                {
                    self.cost.push(c * 1000.0);
                }
                self.interval.push(self.last.elapsed().as_secs_f32() * 1000.0);
                if self.scenario.plan.view == View::Moving {
                    self.place(t.as_secs_f64());
                    ctx.request_repaint();
                }
                if self.scenario.plan.drags {
                    ctx.request_repaint();
                }
                if let Some(every) = self.scenario.plan.churn {
                    if (t.as_millis() / every.as_millis()) as usize > self.churned {
                        self.churned += 1;
                        let old = self.ids.remove(0);
                        self.app.discard(&old);
                        self.add(self.churned % self.scenario.terminals);
                    }
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
            }
        }
        self.last = Instant::now();
        self.app.ui(ui, frame);
        if self.phase == 2 && self.scenario.plan.types {
            let id = self.ids[0].clone();
            let term = self.app.terminal(&id).unwrap();
            let seen = term.bytes_received() as usize;
            match self.sent {
                Some((at, before)) if seen > before => {
                    self.latency.push(at.elapsed().as_secs_f32() * 1000.0);
                    self.sent = None;
                    ctx.request_repaint_after(Duration::from_millis(45));
                }
                Some(_) => {}
                None if self.last.elapsed() < Duration::from_secs(1) => {
                    self.sent = Some((Instant::now(), seen));
                    let _ = term.send(b"a");
                }
                None => {}
            }
        }
    }
}

fn measure(scenario: Scenario, json: Option<PathBuf>) -> Result<(), String> {
    for program in ["orbit-fixture.exe", "orbit-hook.exe"].map(built) {
        if !program.is_file() {
            return Err(format!(
                "{} is missing. Build it with: cargo build --release --bins",
                program.display()
            ));
        }
    }
    let dir = std::env::temp_dir().join(format!("orbit-bench-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let settings = serde_json::json!({ "version": 1, "data": { "claude_path": fixture(), "notify_actions": false, "notify_finished": false } });
    std::fs::write(dir.join("settings.json"), settings.to_string()).map_err(|e| e.to_string())?;
    let mut run = Run {
        scenario: scenario.plan.name.into(),
        terminals: scenario.terminals,
        seconds: scenario.seconds,
        leak_mb: scenario.leak_mb,
        commit: commit(),
        build: if cfg!(debug_assertions) { "debug" } else { "release" }.into(),
        ..Default::default()
    };
    let mut options = native_options([1600.0, 900.0]);
    options.viewport = options.viewport.with_position([-6000.0, 0.0]).with_active(false).with_taskbar(false);
    let create = move |cc: &eframe::CreationContext<'_>| {
        run.machine = machine::describe(renderer(cc));
        Bench {
            app: App::with_dir(&cc.egui_ctx, dir.clone()),
            dir,
            json,
            scenario,
            run,
            ids: Vec::new(),
            phase: 0,
            at: Instant::now(),
            start: Sample::default(),
            frames: 0,
            bytes: 0,
            cost: Vec::new(),
            interval: Vec::new(),
            last: Instant::now(),
            sent: None,
            latency: Vec::new(),
            churned: 0,
            held: false,
        }
    };
    eframe::run_native("bench", options, Box::new(move |cc| Ok(Box::new(create(cc)))))
        .map_err(|e| e.to_string())
}

/// Graphics card that draws the window; a laptop often has two.
fn renderer(cc: &eframe::CreationContext<'_>) -> String {
    use eframe::glow::{HasContext, RENDERER};
    // SAFETY: the context is current while the application is created.
    cc.gl.as_ref().map_or_else(|| "unknown".into(), |gl| unsafe { gl.get_parameter_string(RENDERER) })
}

fn compare_files(results: &Path, budgets: &Path, allow_busy: bool) -> Result<i32, String> {
    let results = Results::load(results)?;
    let report = compare::compare(&results, &compare::Budgets::load(budgets)?, allow_busy);
    println!("{report}");
    let now = commit();
    if results.runs.iter().any(|r| r.commit != now) {
        println!("These runs are older than the checkout, which is at {now}");
    }
    Ok(report.exit_code())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let stored = |file: &str| built("bench").join(file);
    let done = cli::parse(&args.iter().map(String::as_str).collect::<Vec<_>>()).and_then(|c| match c {
        Command::Run { scenario, json } => measure(scenario, json).map(|()| 0),
        Command::Repeat { scenarios, runs, allow_busy, json, file } => {
            cli::repeat(&scenarios, runs, allow_busy, &json.unwrap_or_else(|| stored(&file))).map(|()| 0)
        }
        Command::Compare { results, budgets, allow_busy } => {
            compare_files(&results.unwrap_or_else(|| stored(cli::RESULTS)), &budgets, allow_busy)
        }
    });
    std::process::exit(done.unwrap_or_else(|e| {
        eprintln!("{e}");
        2
    }));
}
