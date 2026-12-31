//! Load of the computer.

use eframe::egui::{self, Align2, Sense, Ui, vec2};
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::app::controls::option;
use crate::app::widgets::text;
use crate::platform::load::Monitor;
use crate::theme::{self, size, space};

const HEIGHT: f32 = 18.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoadBar {
    pub show_load: bool,
}

impl Default for LoadBar {
    fn default() -> Self {
        Self { show_load: true }
    }
}

impl App {
    pub(in crate::app) fn load_block(&mut self, ui: &mut Ui) {
        let show = &mut self.settings.blocks.load.show_load;
        option(ui, show, "Show CPU, memory and GPU load", "", None);
    }

    /// One line in the smallest size, as wide as the panel.
    pub(super) fn load_line(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let monitor = self.load.get_or_insert_with(|| {
            let ctx = ctx.clone();
            Monitor::start(move || ctx.request_repaint())
        });
        let (load, next) = monitor.read();
        ctx.request_repaint_after(next);
        let gb = |bytes: u64| bytes as f64 / f64::from(1 << 30);
        let memory = format!("Memory in use: {:.1} of {:.1} GB", gb(load.memory_used), gb(load.memory_total));
        let font = theme::ui_font(size::CAPTION);
        let third = ui.available_width() / 3.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (name, value, tip) in [
                ("CPU", load.cpu, "Processor load of this computer"),
                ("RAM", load.memory, memory.as_str()),
                ("GPU", load.gpu, "Graphics load of this computer"),
            ] {
                // Fixed width: nothing may move when a number gains a digit.
                let (rect, r) = ui.allocate_exact_size(vec2(third, HEIGHT), Sense::hover());
                let value = value.map_or("–".to_owned(), |v| format!("{v}%"));
                let (left, right) = (rect.left_center(), rect.right_center());
                let p = ui.painter();
                text(p, left + vec2(space::XS, 0.0), name, font.clone(), theme::SECONDARY, 30.0);
                let right = right - vec2(space::XS, 0.0);
                p.text(right, Align2::RIGHT_CENTER, &value, font.clone(), theme::TEXT);
                r.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{name} {value}"))
                });
                r.on_hover_text(tip);
            }
        });
    }
}
