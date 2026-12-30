//! Passing notices and lasting problems.

use std::time::Duration;

use eframe::egui::{self, Align2, Context, Rect, Sense, Ui, Vec2, vec2};

use super::floating;
use crate::app::controls::{Button, icon_label_button};
use crate::app::widgets::panel;
use crate::app::{App, Notice};
use crate::icons::{self, Icon};
use crate::theme::{self, bar, icon, space};

impl App {
    pub(super) fn notice_bar(&mut self, ctx: &Context) {
        let Some((notice, since)) = self.notice.clone() else { return self.problem_bar(ctx) };
        let (icon, color, words, life) = match notice {
            Notice::Info(t) => (Icon::Check, theme::SECONDARY, t, 2.5),
            Notice::Error(t) => (Icon::Alert, theme::ERROR, t, 9.0),
        };
        let left = life - since.elapsed().as_secs_f32();
        if left <= 0.0 {
            self.notice = None;
            return self.problem_bar(ctx);
        }
        ctx.request_repaint_after(Duration::from_secs_f32(left + 0.01));
        floating("notice", Align2::CENTER_BOTTOM, vec2(0.0, -bar::EDGE - bar::HEIGHT - space::M)).show(
            ctx,
            |ui| {
                panel(ui.ctx()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if icon_label_button(ui, icon, color, &words, "Dismiss").clicked() {
                            self.notice = None;
                        }
                    });
                });
            },
        );
    }

    /// Oldest problem found while starting, in full: a reason given by Windows can be long.
    fn problem_bar(&mut self, ctx: &Context) {
        let Some(words) = self.problems.first() else { return };
        let dismissed =
            floating("problem", Align2::CENTER_BOTTOM, vec2(0.0, -bar::EDGE - bar::HEIGHT - space::M))
                .show(ctx, |ui| {
                    let row = |ui: &mut Ui| {
                        let (place, _) = ui.allocate_exact_size(vec2(24.0, icon::HIT), Sense::hover());
                        let place = Rect::from_center_size(place.center(), Vec2::splat(icon::BAR));
                        icons::draw(ui.painter(), Icon::Alert, place, theme::ERROR);
                        ui.scope(|ui| {
                            ui.set_max_width(480.0);
                            ui.add(egui::Label::new(egui::RichText::new(words).color(theme::TEXT)).wrap());
                        });
                        Button::new("Dismiss").show(ui).clicked()
                    };
                    panel(ui.ctx()).inner_margin(space::S).show(ui, |ui| ui.horizontal(row).inner).inner
                })
                .inner;
        if dismissed {
            self.problems.remove(0);
        }
    }
}
