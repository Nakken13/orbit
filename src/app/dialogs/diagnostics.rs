//! Diagnostics tab of the settings.

use eframe::egui::{Color32, Sense, Ui, pos2, vec2};

use crate::app::App;
use crate::app::widgets::{hint, text};
use crate::platform::process::Measure;
use crate::theme::{self, icon, size, space};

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
        let mb = |b: u64| format!("{:.0} MB", b as f64 / 1_048_576.0);
        table_line(ui, "", theme::MUTED, ["Processes", "Private", "Working set", "CPU"].map(Into::into));
        let mut line = |name: &str, m: &Measure| {
            let cpu = m.cpu.map_or("–".to_owned(), |c| format!("{c:.1}%"));
            let cells = [m.processes.to_string(), mb(m.private_bytes), mb(m.working_set), cpu];
            table_line(ui, name, theme::SECONDARY, cells);
        };
        if let Some(r) = self.reading() {
            line("Orbit", &r.orbit);
        }
        for (name, m) in self.session_measures() {
            line(&name, &m);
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
}
