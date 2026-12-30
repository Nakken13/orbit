//! Diagnostics tab of the settings.

use std::time::{Duration, Instant};

use eframe::egui::{Color32, Sense, Ui, pos2, vec2};

use crate::app::App;
use crate::app::widgets::{hint, text};
use crate::platform::process::{Usage, own_usage, pid_usage};
use crate::theme::{self, icon, size, space};

/// Sampled only while the view is open.
pub struct Diagnostics {
    at: Instant,
    own: Usage,
    cpu: f32,
    children: Vec<(String, usize, Usage, f32)>,
}

/// Line of the table. The columns have fixed widths, so each line can be a row of the list.
fn table_line(ui: &mut Ui, name: &str, ink: Color32, cells: [String; 4]) {
    const NAME: f32 = 180.0;
    const CELL: f32 = 90.0;
    let (rect, _) = ui.allocate_exact_size(vec2(NAME + 4.0 * CELL, icon::TEXT + space::XS), Sense::hover());
    let cells = cells.iter().enumerate().map(|(i, c)| (NAME + i as f32 * CELL, CELL, c.as_str(), ink));
    for (x, width, words, ink) in std::iter::once((0.0, NAME, name, theme::TEXT)).chain(cells) {
        let at = pos2(rect.left() + x, rect.center().y);
        text(ui.painter(), at, words, theme::ui_font(size::BODY), ink, width - space::M);
    }
}

impl App {
    pub(super) fn diagnostics_tab(&mut self, ui: &mut Ui) {
        let due = self.diagnostics.as_ref().is_none_or(|d| d.at.elapsed() >= Duration::from_secs(2));
        if due {
            self.sample();
        }
        ui.ctx().request_repaint_after(Duration::from_secs(2));
        let Some(d) = &self.diagnostics else { return };
        let mb = |b: u64| format!("{:.0} MB", b as f64 / 1_048_576.0);
        table_line(ui, "", theme::MUTED, ["Processes", "Private", "Working set", "CPU"].map(Into::into));
        let mut usage = |name: &str, processes: usize, u: &Usage, cpu: f32| {
            let cells = [processes.to_string(), mb(u.private_bytes), mb(u.working_set), format!("{cpu:.1}%")];
            table_line(ui, name, theme::SECONDARY, cells);
        };
        usage("Orbit", 1, &d.own, d.cpu);
        for (name, n, u, cpu) in &d.children {
            usage(name, *n, u, *cpu);
        }
        ui.separator();
        let mut times = self.frame_times.clone();
        times.sort_by(f32::total_cmp);
        if !times.is_empty() {
            let at = |q: f32| times[((times.len() - 1) as f32 * q) as usize];
            let work = format!("Frame work: median {:.1} ms, 95th percentile {:.1} ms", at(0.5), at(0.95));
            ui.label(work);
        }
        if let Some(h) = &self.hub {
            use std::sync::atomic::Ordering::Relaxed;
            let (accepted, rejected) = (h.accepted.load(Relaxed), h.rejected.load(Relaxed));
            ui.label(format!("Claude events: {accepted} accepted, {rejected} rejected"));
        }
        hint(ui, format!("Data folder: {}", self.dir.display()));
        hint(ui, format!("Orbit {}", env!("CARGO_PKG_VERSION")));
    }

    fn sample(&mut self) {
        let cores = std::thread::available_parallelism().map_or(1, usize::from) as f32;
        let now = Instant::now();
        let old = self.diagnostics.take();
        let span = old.as_ref().map(|o| now.duration_since(o.at).as_secs_f32().max(0.1));
        let percent = |new: u64, old: u64| {
            span.map_or(0.0, |s| new.saturating_sub(old) as f32 / 1e7 / s / cores * 100.0)
        };
        let own = own_usage();
        let mut children = Vec::new();
        for s in self.doc.workspaces.iter().flat_map(|w| &w.sessions) {
            let Some(t) = self.terminal(&s.id).filter(|t| t.pty().is_running()) else { continue };
            let pids = t.pty().process_ids();
            let mut u = Usage::default();
            pids.iter().filter_map(|p| pid_usage(*p)).for_each(|x| u += x);
            let before = old
                .as_ref()
                .and_then(|o| o.children.iter().find(|c| c.0 == s.name))
                .map_or(u.cpu_time, |c| c.2.cpu_time);
            children.push((s.name.clone(), pids.len(), u, percent(u.cpu_time, before)));
        }
        let cpu = percent(own.cpu_time, old.as_ref().map_or(own.cpu_time, |o| o.own.cpu_time));
        self.diagnostics = Some(Diagnostics { at: now, own, cpu, children });
    }
}
