//! Renders deterministic scenes with fixture terminals and saves real window captures.
//!
//! `gallery <scene> <width> <height> <scale> <out.png>`. Fictional content, no Claude process.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;
use orbit::app::{App, Start, native_options};
use orbit::geometry::{Rect, bounds, point};
use orbit::model::{Group, Kind, Session};
use orbit::settings::Action;

struct Gallery {
    app: App,
    scene: String,
    scale: f32,
    out: PathBuf,
    start: Instant,
    step: u8,
    at: Instant,
    ids: Vec<String>,
    base: PathBuf,
}

fn repo(base: &Path, name: &str, branch: &str) -> PathBuf {
    let dir = base.join("demo").join(name);
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(dir.join(".git/HEAD"), format!("ref: refs/heads/{branch}\n")).unwrap();
    dir
}

impl Gallery {
    fn build(&mut self) {
        let sessions = [
            ("Checkout flow", "storefront", "feat/checkout", "permission"),
            ("Search index", "storefront", "main", "working"),
            ("Dev server", "storefront", "main", "shell"),
            ("Session expiry", "auth-service", "fix/expiry", "done"),
            ("Cache strategy", "listing-api", "perf/cache", "question"),
            ("Type cleanup", "listing-api", "main", "working"),
            ("Release notes", "docs", "main", "ready"),
            ("Billing webhooks", "billing", "feat/webhooks", "limit"),
            ("Token refresh", "auth-service", "fix/expiry", "error"),
            ("Migration", "billing", "feat/invites", "permission"),
        ];
        let n = match self.scene.as_str() {
            "empty" | "damaged" | "newer" | "locked" => 0,
            "one" | "failed" | "exited" | "new" => 1,
            "four" | "interactive" | "focus" | "permission" | "selected" | "restore" | "preview" => 4,
            _ => 10,
        };
        let size = (816.0, 558.0);
        for (i, (name, project, branch, scene)) in sessions.iter().take(n).enumerate() {
            let cols = if n > 4 { 4 } else { 2 };
            let r = Rect::new(
                (i % cols) as f64 * (size.0 + 24.0),
                (i / cols) as f64 * (size.1 + 24.0),
                size.0,
                size.1,
            );
            let dir = repo(&self.base, project, branch);
            let kind = match (*scene, self.scene.as_str()) {
                (_, "failed") => Kind::Custom { program: "missing-tool".into(), args: vec![] },
                (_, "exited") => Kind::Custom { program: fixture(), args: vec!["exit".into(), "3".into()] },
                ("shell", _) => {
                    Kind::Custom { program: fixture(), args: vec!["scene".into(), "shell".into()] }
                }
                _ => Kind::Claude,
            };
            let mut s = Session::new(*name, kind, Some(dir), r);
            s.env.insert("ORBIT_FIXTURE_SCENE".into(), (*scene).into());
            if self.scene == "restore" {
                s.conversation = (i % 2 == 0).then(orbit::platform::uuid_v4);
                self.ids.push(s.id.clone());
                self.app.doc.current_mut().sessions.push(s);
            } else {
                self.ids.push(self.app.add_session(s, Start::Fresh));
            }
        }
        self.app.doc.current_mut().name = if n == 0 { "Personal" } else { "Storefront" }.into();
        if self.scene == "grouped" || self.scene == "collapsed" {
            let w = self.app.doc.current_mut();
            for (g, (name, members)) in
                [("Storefront", vec![0, 1, 2]), ("Services", vec![3, 4, 5]), ("Platform", vec![6, 7, 8, 9])]
                    .into_iter()
                    .enumerate()
            {
                for (k, &i) in members.iter().enumerate() {
                    let s = w.session_mut(&self.ids[i]).unwrap();
                    s.rect = Rect::new(
                        g as f64 * 1790.0 + (k % 2) as f64 * 840.0,
                        (k / 2) as f64 * 582.0,
                        size.0,
                        size.1,
                    );
                }
                let area = bounds(members.iter().map(|&i| w.session(&self.ids[i]).unwrap().rect)).unwrap();
                let mut group = Group::new(name, area);
                group.accent = Some(g as u8);
                group.collapsed = self.scene == "collapsed" && g == 1;
                for &i in &members {
                    w.session_mut(&self.ids[i]).unwrap().group = Some(group.id.clone());
                }
                w.groups.push(group);
            }
        }
    }

    fn act(&mut self) {
        let a = &mut self.app;
        a.activate(None);
        let camera = |a: &mut App, x: f64, y: f64, zoom: f64| {
            a.doc.current_mut().camera = orbit::geometry::Camera { origin: point(x, y), zoom };
        };
        match self.scene.as_str() {
            "empty" | "damaged" | "newer" | "locked" => {}
            "one" | "interactive" => {
                a.focus_session(&self.ids[if self.scene == "one" { 0 } else { 1 }]);
                if self.scene == "interactive" {
                    camera(a, 560.0, 280.0, 1.0);
                    a.activate(Some(&self.ids[1]));
                }
            }
            "focus" => a.focus_session(&self.ids[3]),
            "permission" => a.focus_session(&self.ids[0]),
            "preview" => camera(a, -60.0, -120.0, 0.6),
            "selected" => {
                a.fit_all();
                a.select(self.ids[..2].to_vec());
            }
            "queue" => {
                a.fit_all();
                a.trigger(Action::Queue);
            }
            "palette" => {
                a.fit_all();
                a.trigger(Action::Palette);
            }
            "new" => {
                a.settings.favorites = ["storefront", "auth-service", "listing-api", "docs", "billing"]
                    .map(|name| repo(&self.base, name, "main"))
                    .to_vec();
                a.fit_all();
                a.trigger(Action::NewTerminal);
            }
            "settings" => {
                a.fit_all();
                a.trigger(Action::Settings);
            }
            "offscreen" => camera(a, 860.0, 560.0, 0.8),
            "overview" => camera(a, -2600.0, -1500.0, 0.17),
            _ => a.fit_all(),
        }
    }
}

fn fixture() -> String {
    let exe = std::env::current_exe().unwrap();
    exe.parent().unwrap().parent().unwrap().join("orbit-fixture.exe").display().to_string()
}

impl eframe::App for Gallery {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        // The person using this computer must not be able to type into the capture.
        input.events.clear();
        self.app.raw_input_hook(ctx, input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.app.ui(ui, frame);
        ctx.request_repaint_after(Duration::from_millis(50));
        let waited = self.at.elapsed();
        let next = match self.step {
            0 => {
                ctx.set_pixels_per_point(self.scale);
                true
            }
            1 => {
                self.build();
                true
            }
            2 => {
                let claude = self
                    .ids
                    .iter()
                    .filter(|i| self.app.doc.current().session(i).unwrap().kind.is_claude())
                    .count();
                let expected = match self.scene.as_str() {
                    "restore" | "empty" | "damaged" | "newer" | "locked" | "failed" | "exited" => 0,
                    _ => claude,
                };
                let settled = self
                    .app
                    .doc
                    .current()
                    .sessions
                    .iter()
                    .filter(|s| s.kind.is_claude())
                    .filter(|s| {
                        use orbit::app::status::Kind::*;
                        let want = match s.env["ORBIT_FIXTURE_SCENE"].as_str() {
                            "permission" => Permission,
                            "question" => Question,
                            "done" => Finished,
                            "limit" => Limited,
                            "error" => Error,
                            "ready" => Ready,
                            _ => Working,
                        };
                        self.app.status(s).kind == want
                    })
                    .count();
                let ended = self.scene != "exited"
                    || self
                        .app
                        .doc
                        .current()
                        .sessions
                        .iter()
                        .all(|s| self.app.status(s).kind == orbit::app::status::Kind::Exited);
                let ready = settled >= expected && ended && waited > Duration::from_millis(1500);
                if waited > Duration::from_secs(40) {
                    println!(
                        "FAIL {}: only {settled} of {expected} sessions reported their state",
                        self.scene
                    );
                    std::process::exit(1);
                }
                if ready {
                    self.act();
                }
                ready
            }
            3 => waited > Duration::from_millis(1300) && !self.app.camera_flying(),
            4 => {
                let (out, base, scene, start) =
                    (self.out.clone(), self.base.clone(), self.scene.clone(), self.start);
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(
                    move |image| {
                        let [w, h] = image.resolution();
                        let file = std::io::BufWriter::new(std::fs::File::create(&out).unwrap());
                        let mut e = png::Encoder::new(file, w as u32, h as u32);
                        e.set_color(png::ColorType::Rgba);
                        e.set_depth(png::BitDepth::Eight);
                        let bytes: Vec<u8> = image.pixels().iter().flat_map(|p| p.to_array()).collect();
                        e.write_header().unwrap().write_image_data(&bytes).unwrap();
                        println!("{scene} {w}x{h} in {:.1}s", start.elapsed().as_secs_f32());
                        let _ = std::fs::remove_dir_all(&base);
                        std::process::exit(0);
                    },
                )));
                true
            }
            _ => false,
        };
        if next {
            self.step += 1;
            self.at = Instant::now();
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (w, h, scale): (f32, f32, f32) =
        (a[2].parse().unwrap(), a[3].parse().unwrap(), a[4].parse().unwrap());
    let base = std::env::temp_dir().join(format!("orbit-gallery-{}", orbit::platform::uuid_v4()));
    std::fs::create_dir_all(&base).unwrap();
    let settings = serde_json::json!({ "version": 1, "data": { "claude_path": fixture(), "notify_actions": false, "notify_finished": false } });
    std::fs::write(base.join("settings.json"), settings.to_string()).unwrap();
    if a[1] == "damaged" {
        let old = include_str!("../tests/persistence/workspaces.v1.json");
        std::fs::write(base.join("workspaces.bak1.json"), old).unwrap();
        std::fs::write(base.join("workspaces.json"), "{").unwrap();
    }
    if a[1] == "newer" {
        std::fs::write(base.join("workspaces.json"), r#"{"version":9,"data":{}}"#).unwrap();
    }
    // Held open for the whole capture, as another program would.
    let _held = (a[1] == "locked").then(|| {
        use std::os::windows::fs::OpenOptionsExt;
        let mut file = std::fs::File::options();
        file.write(true).create(true).truncate(true).share_mode(0);
        file.open(base.join("workspaces.json")).unwrap()
    });
    let mut options = native_options([w, h]);
    // Off-screen and never focused, so it does not disturb whoever is using the computer.
    options.viewport = options
        .viewport
        .with_position([-6000.0, 0.0])
        .with_active(false)
        .with_decorations(false)
        .with_taskbar(false)
        .with_clamp_size_to_monitor_size(false);
    let (scene, out) = (a[1].clone(), PathBuf::from(&a[5]));
    eframe::run_native(
        "gallery",
        options,
        Box::new(move |cc| {
            Ok(Box::new(Gallery {
                app: App::with_dir(&cc.egui_ctx, base.clone()),
                scene,
                scale,
                out,
                start: Instant::now(),
                step: 0,
                at: Instant::now(),
                ids: Vec::new(),
                base,
            }))
        }),
    )
    .unwrap();
}
