//! The load bar and what it is set to show.

use eframe::egui::{self, Align2, Sense, Ui, Vec2, vec2};
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::app::controls::{Button, option};
use crate::app::dialogs::Dialog;
use crate::app::widgets::text;
use crate::platform::process::amount;
use crate::theme::{self, size, space};

const HEIGHT: f32 = 18.0;
/// Width of one value, as in the panel.
pub(super) const ONE: f32 = 62.0;
const PER_LINE: usize = 3;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoadBar {
    pub show_load: bool,
    /// Which figures the bar has.
    pub cpu: bool,
    pub memory: bool,
    pub gpu: bool,
    pub sessions: bool,
    pub warn_memory: bool,
    /// Percentage of the computer's memory.
    pub warn_at: u8,
}

impl Default for LoadBar {
    fn default() -> Self {
        Self {
            show_load: true,
            cpu: true,
            memory: true,
            gpu: false,
            sessions: true,
            warn_memory: true,
            warn_at: 90,
        }
    }
}

#[derive(Clone, Copy)]
enum Figure {
    Cpu,
    Memory,
    Gpu,
    Sessions,
}

impl LoadBar {
    fn figures(&self) -> Vec<Figure> {
        let all = [
            (self.cpu, Figure::Cpu),
            (self.memory, Figure::Memory),
            (self.gpu, Figure::Gpu),
            (self.sessions, Figure::Sessions),
        ];
        all.into_iter().filter(|f| f.0).map(|f| f.1).collect()
    }
}

impl App {
    /// One row in the settings: the rest is with the figures it is about.
    pub(in crate::app) fn load_block(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            option(ui, &mut self.settings.blocks.load.show_load, "Show the load bar", "", None);
            if Button::quiet("Resources").show(ui).clicked() {
                self.dialog = Some(Dialog::Resources);
            }
        });
    }

    /// What the bar shows and when to warn, in the list of resources.
    pub(in crate::app) fn load_choices(&mut self, ui: &mut Ui) {
        let before = self.settings.blocks.load.clone();
        let s = &mut self.settings.blocks.load;
        let blocked = (!s.show_load).then_some("The load bar is hidden");
        ui.horizontal(|ui| {
            ui.label("In the load bar");
            option(ui, &mut s.cpu, "CPU", "", blocked);
            option(ui, &mut s.memory, "RAM", "", blocked);
            option(ui, &mut s.gpu, "GPU", "", blocked);
            option(ui, &mut s.sessions, "Sessions", "", blocked);
        });
        ui.horizontal(|ui| {
            option(ui, &mut s.warn_memory, "Warn when memory is this full", "", None);
            if s.warn_memory {
                ui.add(egui::Slider::new(&mut s.warn_at, 50..=99).suffix("%"));
            }
        });
        if self.settings.blocks.load != before {
            self.save_settings();
        }
    }

    /// In the smallest size, as wide as the panel. A click opens the list of sessions.
    pub(super) fn load_line(&mut self, ui: &mut Ui) {
        let figures = self.settings.blocks.load.figures();
        // Four would not be legible side by side.
        let per_line = if figures.len() > PER_LINE { 2 } else { figures.len().max(1) };
        let cell = vec2(ui.available_width() / per_line as f32, HEIGHT);
        for line in figures.chunks(per_line) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for &figure in line {
                    self.figure(ui, cell, figure);
                }
            });
        }
    }

    /// Only the first figure, where one row must do.
    pub(super) fn processor_load(&mut self, ui: &mut Ui) {
        if let Some(&first) = self.settings.blocks.load.figures().first() {
            self.figure(ui, vec2(ONE, HEIGHT), first);
        }
    }

    fn figure(&mut self, ui: &mut Ui, cell: Vec2, figure: Figure) {
        let load = self.computer_load();
        let percent = |v: Option<u8>| v.map(|v| format!("{v}%"));
        let (name, shown, tip) = match figure {
            Figure::Cpu => ("CPU", percent(load.cpu), "Processor load of this computer".to_owned()),
            Figure::Memory => {
                let (used, total) = (amount(load.memory_used), amount(load.memory_total));
                ("RAM", percent(load.memory), format!("Memory in use: {used} of {total}"))
            }
            Figure::Gpu => {
                let missing = if load.gpu.is_none() { ": Not available" } else { "" };
                ("GPU", percent(load.gpu), format!("Graphics load of this computer{missing}"))
            }
            Figure::Sessions => {
                let memory = self.sessions_memory().map(short);
                ("Sess.", memory, "Private memory of all sessions".to_owned())
            }
        };
        if value(ui, cell, name, shown, &tip) {
            self.dialog = Some(Dialog::Resources);
        }
    }
}

/// An amount in the width of a value of the bar.
fn short(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb < 999.5 { format!("{mb:.0}M") } else { format!("{:.1}G", mb / 1024.0) }
}

/// A name and its value. Of fixed size: nothing may move when a number gains a digit.
fn value(ui: &mut Ui, size: Vec2, name: &str, value: Option<String>, tip: &str) -> bool {
    let font = theme::ui_font(size::CAPTION);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    let value = value.unwrap_or("–".to_owned());
    let (left, right) = (rect.left_center(), rect.right_center());
    let p = ui.painter();
    text(p, left + vec2(space::XS, 0.0), name, font.clone(), theme::SECONDARY, 30.0);
    p.text(right - vec2(space::XS, 0.0), Align2::RIGHT_CENTER, &value, font, theme::TEXT);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name} {value}")));
    r.on_hover_text(format!("{tip}. Click for each session.")).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_in_the_bar_has_four_characters_at_most_below_ten_gigabytes() {
        assert_eq!(short(420 << 20), "420M");
        assert_eq!(short(1000 << 20), "1.0G");
        assert_eq!(short(3 << 29), "1.5G");
    }
}
