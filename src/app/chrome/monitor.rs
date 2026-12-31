//! Load of the computer.

use eframe::egui::{self, Align2, Context, Sense, Ui, Vec2, vec2};
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::app::controls::option;
use crate::app::widgets::text;
use crate::platform::load::{Load, Monitor};
use crate::theme::{self, size, space};

const HEIGHT: f32 = 18.0;
/// Width of one value, as in the panel.
pub(super) const ONE: f32 = 62.0;
const PROCESSOR: &str = "Processor load of this computer";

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

    /// The last load read. Asks for the frame that shows the next one.
    fn read_load(&mut self, ctx: &Context) -> Load {
        let monitor = self.load.get_or_insert_with(|| {
            let ctx = ctx.clone();
            Monitor::start(move || ctx.request_repaint())
        });
        let (load, next) = monitor.read();
        ctx.request_repaint_after(next);
        load
    }

    /// One line in the smallest size, as wide as the panel.
    pub(super) fn load_line(&mut self, ui: &mut Ui) {
        let load = self.read_load(ui.ctx());
        let gb = |bytes: u64| bytes as f64 / f64::from(1 << 30);
        let memory = format!("Memory in use: {:.1} of {:.1} GB", gb(load.memory_used), gb(load.memory_total));
        let third = vec2(ui.available_width() / 3.0, HEIGHT);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            value(ui, third, "CPU", load.cpu, PROCESSOR);
            value(ui, third, "RAM", load.memory, &memory);
            value(ui, third, "GPU", load.gpu, "Graphics load of this computer");
        });
    }

    /// Only the processor, where one row must do.
    pub(super) fn processor_load(&mut self, ui: &mut Ui) {
        let load = self.read_load(ui.ctx());
        value(ui, vec2(ONE, HEIGHT), "CPU", load.cpu, PROCESSOR);
    }
}

/// A name and its value. Of fixed size: nothing may move when a number gains a digit.
fn value(ui: &mut Ui, size: Vec2, name: &str, value: Option<u8>, tip: &str) {
    let font = theme::ui_font(size::CAPTION);
    let (rect, r) = ui.allocate_exact_size(size, Sense::hover());
    let value = value.map_or("–".to_owned(), |v| format!("{v}%"));
    let (left, right) = (rect.left_center(), rect.right_center());
    let p = ui.painter();
    text(p, left + vec2(space::XS, 0.0), name, font.clone(), theme::SECONDARY, 30.0);
    p.text(right - vec2(space::XS, 0.0), Align2::RIGHT_CENTER, &value, font, theme::TEXT);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{name} {value}")));
    r.on_hover_text(tip);
}
