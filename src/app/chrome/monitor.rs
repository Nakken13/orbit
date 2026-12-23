//! Load of the computer.

use eframe::egui::{self, Align2, Context, Sense, vec2};

use super::{EDGE, floating};
use crate::app::App;
use crate::app::widgets::{panel, text};
use crate::platform::load::Monitor;
use crate::theme;

impl App {
    pub(super) fn load_bar(&mut self, ctx: &Context) {
        let monitor = self.load.get_or_insert_with(|| {
            let ctx = ctx.clone();
            Monitor::start(move || ctx.request_repaint())
        });
        let (load, next) = monitor.read();
        ctx.request_repaint_after(next);
        let gb = |bytes: u64| bytes as f64 / f64::from(1 << 30);
        let memory = format!("Memory in use: {:.1} of {:.1} GB", gb(load.memory_used), gb(load.memory_total));
        floating("load", Align2::RIGHT_BOTTOM, vec2(-EDGE, -EDGE)).show(ctx, |ui| {
            panel().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (name, value, tip) in [
                        ("CPU", load.cpu, "Processor load of this computer"),
                        ("RAM", load.memory, memory.as_str()),
                        ("GPU", load.gpu, "Graphics load of this computer"),
                    ] {
                        // Fixed width: the bar must not move when a number gains a digit.
                        let (rect, r) = ui.allocate_exact_size(vec2(72.0, 28.0), Sense::hover());
                        let value = value.map_or("–".to_owned(), |v| format!("{v}%"));
                        let (left, right) = (rect.left_center(), rect.right_center());
                        let p = ui.painter();
                        text(p, left + vec2(6.0, 0.0), name, theme::ui_font(12.0), theme::MUTED, 30.0);
                        p.text(
                            right - vec2(6.0, 0.0),
                            Align2::RIGHT_CENTER,
                            &value,
                            theme::ui_font(12.0),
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
