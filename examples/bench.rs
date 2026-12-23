//! Measures the real application with fixture terminals: `bench <scenario> <terminals> <seconds>`.
//!
//! Scenarios: idle, active (steady output), flood (one terminal), floods (all), hidden (all flood,
//! off-screen), overview, camera (continuous zoom and pan), latency, churn, minimized.
//! Figures cover the Orbit process unless they say otherwise.

use std::time::{Duration, Instant};

use eframe::egui;
use orbit::app::{App, Start, native_options};
use orbit::geometry::{Camera, Rect, point};
use orbit::model::{Kind, Session};
use orbit::platform::process::{Usage, own_usage, pid_usage};

struct Bench {
    app: App,
    scenario: String,
    count: usize,
    seconds: f32,
    ids: Vec<String>,
    phase: u8,
    at: Instant,
    usage: Usage,
    frames: u64,
    bytes: u64,
    cost: Vec<f32>,
    interval: Vec<f32>,
    last: Instant,
    sent: Option<(Instant, usize)>,
    latency: Vec<f32>,
    churned: usize,
}

fn fixture() -> String {
    let exe = std::env::current_exe().unwrap();
    exe.parent().unwrap().parent().unwrap().join("orbit-fixture.exe").display().to_string()
}

fn percentiles(v: &mut [f32]) -> String {
    if v.is_empty() {
        return "none".into();
    }
    v.sort_by(f32::total_cmp);
    let at = |q: f32| v[((v.len() - 1) as f32 * q) as usize];
    format!("p50 {:.1} p95 {:.1} p99 {:.1} max {:.1} ms", at(0.5), at(0.95), at(0.99), at(1.0))
}

impl Bench {
    fn add(&mut self, i: usize) {
        let flood =
            matches!(self.scenario.as_str(), "floods" | "hidden") || (self.scenario == "flood" && i == 0);
        let args: &[&str] = match self.scenario.as_str() {
            _ if flood => &["flood", "0"],
            "active" | "camera" | "minimized" => &["tick", "200"],
            "latency" => &["raw"],
            _ => &["scene", "default"],
        };
        let kind = Kind::Custom { program: fixture(), args: args.iter().map(|a| (*a).to_owned()).collect() };
        let cols = (self.count as f64).sqrt().ceil().max(1.0) as usize;
        let r = Rect::new((i % cols) as f64 * 840.0, (i / cols) as f64 * 582.0, 816.0, 558.0);
        self.ids.push(self.app.add_session(Session::new(format!("t{i}"), kind, None, r), Start::Fresh));
    }

    fn bytes(&self) -> u64 {
        self.ids
            .iter()
            .filter_map(|i| self.app.terminal(i))
            .map(orbit::terminal::Terminal::bytes_received)
            .sum()
    }

    fn place(&mut self, t: f64) {
        let camera = |a: &mut App, x: f64, y: f64, zoom: f64| {
            a.doc.current_mut().camera = Camera { origin: point(x, y), zoom };
        };
        match self.scenario.as_str() {
            "hidden" => camera(&mut self.app, 50_000.0, 50_000.0, 1.0),
            "overview" => camera(&mut self.app, -200.0, -200.0, 0.2),
            "camera" => {
                let zoom = (0.6 + 0.5 * (t * 1.3).sin()).max(0.12);
                camera(&mut self.app, 300.0 * (t * 0.9).sin(), 200.0 * (t * 0.7).cos(), zoom);
            }
            "latency" | "flood" => camera(&mut self.app, -200.0, -100.0, 1.0),
            _ => camera(&mut self.app, -30.0, -80.0, 0.8),
        }
    }

    fn report(&mut self) {
        let wall = self.at.elapsed().as_secs_f32();
        let now = own_usage();
        let cores = std::thread::available_parallelism().map_or(1, usize::from) as f32;
        let mut children = Usage::default();
        let mut processes = 0;
        for t in self.ids.iter().filter_map(|i| self.app.terminal(i)) {
            for u in t.pty().process_ids().into_iter().filter_map(pid_usage) {
                children += u;
                processes += 1;
            }
        }
        let mb = |b: u64| b >> 20;
        println!(
            "{:<9} n={:<2} private {:>3} MB  ws {:>3} MB  cpu {:>5.2}%  {:>5.1} fps | children {} procs {} MB | out {:.1} MB/s",
            self.scenario,
            self.count,
            mb(now.private_bytes),
            mb(now.working_set),
            (now.cpu_time - self.usage.cpu_time) as f32 / 1e7 / wall / cores * 100.0,
            (self.app.frames - self.frames) as f32 / wall,
            processes,
            mb(children.private_bytes),
            (self.bytes().saturating_sub(self.bytes)) as f32 / wall / 1e6,
        );
        println!(
            "          frame cpu {} | frame gap {}",
            percentiles(&mut self.cost),
            percentiles(&mut self.interval)
        );
        if !self.latency.is_empty() {
            println!(
                "          key to drawn echo {} ({} keys)",
                percentiles(&mut self.latency),
                self.latency.len()
            );
        }
        if self.scenario == "churn" {
            println!("          {} terminals opened and closed", self.churned);
        }
    }
}

impl eframe::App for Bench {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        input.events.clear();
        self.app.raw_input_hook(ctx, input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = self.at.elapsed();
        match self.phase {
            0 => {
                (0..self.count).for_each(|i| self.add(i));
                self.phase = 1;
                self.at = Instant::now();
            }
            1 => {
                self.place(0.0);
                self.app.activate(self.ids.first().cloned().as_deref());
                ctx.request_repaint_after(Duration::from_millis(100));
                let up =
                    self.ids.iter().all(|i| self.app.terminal(i).is_some_and(|t| t.bytes_received() > 0));
                if up && t > Duration::from_secs(4) {
                    if self.scenario == "minimized" {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                    self.phase = 2;
                    self.at = Instant::now();
                    self.usage = own_usage();
                    self.frames = self.app.frames;
                    self.bytes = self.bytes();
                    // The end is timed by a thread because an idle window draws nothing.
                    let (c, s) = (ctx.clone(), self.seconds);
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_secs_f32(s));
                        c.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        c.request_repaint();
                    });
                }
            }
            _ => {
                if t.as_secs_f32() >= self.seconds {
                    self.report();
                    // Skips the graceful shutdown: closing the pseudoconsoles ends the fixtures.
                    std::process::exit(0);
                }
                if let Some(c) = frame.info().cpu_usage {
                    self.cost.push(c * 1000.0);
                }
                self.interval.push(self.last.elapsed().as_secs_f32() * 1000.0);
                match self.scenario.as_str() {
                    "camera" => {
                        self.place(t.as_secs_f64());
                        ctx.request_repaint();
                    }
                    "churn" if t.as_millis() as usize / 500 > self.churned => {
                        self.churned += 1;
                        let old = self.ids.remove(0);
                        self.app.discard(&old);
                        self.add(self.churned % self.count.max(1));
                        ctx.request_repaint_after(Duration::from_millis(500));
                    }
                    "churn" => ctx.request_repaint_after(Duration::from_millis(100)),
                    _ => {}
                }
            }
        }
        self.last = Instant::now();
        self.app.ui(ui, frame);
        if self.phase == 2 && self.scenario == "latency" {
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

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = std::env::temp_dir().join(format!("orbit-bench-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let settings = serde_json::json!({ "version": 1, "data": { "claude_path": fixture(), "notify_actions": false, "notify_finished": false } });
    std::fs::write(dir.join("settings.json"), settings.to_string()).unwrap();
    let mut options = native_options([1600.0, 900.0]);
    options.viewport = options.viewport.with_position([-6000.0, 0.0]).with_active(false).with_taskbar(false);
    let (scenario, count, seconds) = (a[1].clone(), a[2].parse().unwrap(), a[3].parse().unwrap());
    eframe::run_native(
        "bench",
        options,
        Box::new(move |cc| {
            Ok(Box::new(Bench {
                app: App::with_dir(&cc.egui_ctx, dir),
                scenario,
                count,
                seconds,
                ids: Vec::new(),
                phase: 0,
                at: Instant::now(),
                usage: Usage::default(),
                frames: 0,
                bytes: 0,
                cost: Vec::new(),
                interval: Vec::new(),
                last: Instant::now(),
                sent: None,
                latency: Vec::new(),
                churned: 0,
            }))
        }),
    )
    .unwrap();
}
