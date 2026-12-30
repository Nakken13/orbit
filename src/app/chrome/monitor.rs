//! Load of the computer.

use eframe::egui::{self, Align2, Context, Sense, Ui, vec2};
use serde::{Deserialize, Serialize};

use super::floating;
use crate::app::App;
use crate::app::controls::option;
use crate::app::widgets::{panel, text};
use crate::platform::load::Monitor;
use crate::theme::{self, bar, icon, size, space};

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

    pub(super) fn load_bar(&mut self, ctx: &Context) {
        let monitor = self.load.get_or_insert_with(|| {
            let ctx = ctx.clone();
            Monitor::start(move || ctx.request_repaint())
        });
        let (load, next) = monitor.read();
        ctx.request_repaint_after(next);
        let gb = |bytes: u64| bytes as f64 / f64::from(1 << 30);
        let memory = format!("Memory in use: {:.1} of {:.1} GB", gb(load.memory_used), gb(load.memory_total));
        floating("load", Align2::RIGHT_BOTTOM, vec2(-bar::EDGE, -bar::EDGE)).show(ctx, |ui| {
            panel(ui.ctx()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (name, value, tip) in [
                        ("CPU", load.cpu, "Processor load of this computer"),
                        ("RAM", load.memory, memory.as_str()),
                        ("GPU", load.gpu, "Graphics load of this computer"),
                    ] {
                        // Fixed width: the bar must not move when a number gains a digit.
                        let (rect, r) = ui.allocate_exact_size(vec2(72.0, icon::HIT), Sense::hover());
                        let value = value.map_or("–".to_owned(), |v| format!("{v}%"));
                        let (left, right) = (rect.left_center(), rect.right_center());
                        let p = ui.painter();
                        text(
                            p,
                            left + vec2(space::S, 0.0),
                            name,
                            theme::ui_font(size::SMALL),
                            theme::MUTED,
                            30.0,
                        );
                        p.text(
                            right - vec2(space::S, 0.0),
                            Align2::RIGHT_CENTER,
                            &value,
                            theme::ui_font(size::SMALL),
                            theme::TEXT,
                        );
                        r.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{name} {value}"))
                        });
                        r.on_hover_text(tip);
                    }
                });
            });
        });
    }
}
