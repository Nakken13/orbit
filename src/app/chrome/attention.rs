//! Attention bar and queue.

use eframe::egui::{self, Align, Align2, Context, Layout, Rangef, Rect, Ui, Vec2, pos2, vec2};

use super::floating;
use crate::app::App;
use crate::app::controls::{Button, icon_button, icon_label_button, row, scroll};
use crate::app::status::{Attention, Kind as StatusKind, count, elapsed};
use crate::app::widgets::{hint, panel, text};
use crate::icons::{self, Icon};
use crate::settings::Action;
use crate::theme::{self, bar, icon, size, space};

impl App {
    pub(super) fn attention_bar(&mut self, ctx: &Context, queue: &[Attention]) {
        let total: usize = self.doc.workspaces.iter().map(|w| w.sessions.len()).sum();
        if total == 0 {
            return;
        }
        let working: Vec<String> = self
            .doc
            .workspaces
            .iter()
            .flat_map(|w| &w.sessions)
            .filter(|s| self.live.contains_key(&s.id) && self.status(s).kind == StatusKind::Working)
            .map(|s| s.id.clone())
            .collect();
        let of = |kinds: &[StatusKind]| -> Vec<String> {
            queue.iter().filter(|a| kinds.contains(&a.status.kind)).map(|a| a.id.clone()).collect()
        };
        let counts = [
            (StatusKind::Working, "working", working),
            (StatusKind::Error, "stopped by an error", of(&[StatusKind::Error])),
            (StatusKind::Permission, "need permission", of(&[StatusKind::Permission])),
            (StatusKind::Question, "waiting for you", of(&[StatusKind::Question, StatusKind::Limited])),
            (StatusKind::Finished, "with a response ready", of(&[StatusKind::Finished])),
        ];
        let narrow = ctx.content_rect().width() < 1100.0;
        floating("attention", Align2::CENTER_TOP, vec2(0.0, bar::EDGE)).show(ctx, |ui| {
            panel(ui.ctx()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::XS;
                    let label = if narrow { total.to_string() } else { count(total, "terminal") };
                    if icon_label_button(ui, Icon::Shell, theme::SECONDARY, &label, "Search sessions")
                        .clicked()
                    {
                        self.actions.push(Action::SearchSessions);
                    }
                    for (kind, words, ids) in &counts {
                        if ids.is_empty() {
                            continue;
                        }
                        let label = if narrow { ids.len().to_string() } else { kind.count(ids.len()) };
                        let tip = format!("{} {words}. Click to visit the next one", ids.len());
                        if icon_label_button(ui, kind.icon(), kind.color(), &label, &tip).clicked() {
                            let at = self.active.as_ref().and_then(|a| ids.iter().position(|i| i == a));
                            let next = at.map_or(0, |i| (i + 1) % ids.len());
                            self.focus_session(&ids[next].clone());
                        }
                    }
                    let tip = self.tip(Action::Queue);
                    if Button::icon(Icon::Bell, &tip).on(self.queue_open).show(ui).clicked() {
                        self.queue_open = !self.queue_open;
                    }
                });
            });
        });
    }

    pub(super) fn queue_panel(&mut self, ctx: &Context, queue: &[Attention]) {
        let now = self.now_ms();
        floating("queue", Align2::CENTER_TOP, vec2(0.0, bar::EDGE + bar::HEIGHT + 10.0)).show(ctx, |ui| {
            panel(ui.ctx()).inner_margin(space::S).show(ui, |ui| {
                ui.set_width(460.0);
                if queue.is_empty() {
                    ui.add_space(space::S);
                    ui.vertical_centered(|ui| hint(ui, "No session needs your attention"));
                    ui.add_space(space::S);
                    return;
                }
                let room = ui.ctx().content_rect().bottom() - ui.cursor().top() - bar::EDGE;
                scroll(ui, "queue", Rangef::new(0.0, room.min(420.0)), |ui| {
                    ui.spacing_mut().item_spacing.y = space::XS;
                    for a in queue {
                        self.queue_row(ui, a, now);
                    }
                });
            });
        });
    }

    fn queue_row(&mut self, ui: &mut Ui, a: &Attention, now: u64) {
        let r = row(ui, 46.0, false, || format!("{}: {}", a.name, a.status.describe()), None);
        if r.clicked() {
            self.queue_open = false;
            self.focus_session(&a.id);
        }
        let rect = r.rect;
        if !ui.is_rect_visible(rect) {
            return;
        }
        let inside = ui.rect_contains_pointer(rect);
        let quiet = !a.status.alerting();
        let color = if quiet { theme::alpha(a.status.kind.color(), 0.6) } else { a.status.kind.color() };
        let p = ui.painter().clone();
        icons::draw(
            &p,
            a.status.kind.icon(),
            Rect::from_center_size(pos2(rect.left() + space::L, rect.center().y), Vec2::splat(icon::BAR)),
            color,
        );
        let x = rect.left() + space::L + icon::BAR / 2.0 + space::M;
        let end = rect.right() - if inside { 76.0 } else { 58.0 };
        let ink = if quiet { theme::SECONDARY } else { theme::TEXT };
        let used = text(&p, pos2(x, rect.top() + 15.0), &a.name, theme::semibold(size::BODY), ink, end - x);
        let place = match &a.project {
            Some(p) if a.workspace == self.doc.active => p.clone(),
            Some(p) => format!("{p} · {}", self.doc.workspaces[a.workspace].name),
            None => String::new(),
        };
        text(
            &p,
            pos2(x + used + space::S, rect.top() + 15.0),
            &place,
            theme::ui_font(size::SMALL),
            theme::SECONDARY,
            end - x - used - space::S,
        );
        text(
            &p,
            pos2(x, rect.top() + 32.0),
            &a.status.describe(),
            theme::ui_font(size::SMALL),
            theme::SECONDARY,
            end - x,
        );
        if inside {
            let mut ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect.shrink(space::S))
                    .layout(Layout::right_to_left(Align::Center)),
            );
            ui.spacing_mut().item_spacing.x = space::XS;
            if let Some(h) = self.hub.clone() {
                if icon_button(&mut ui, Icon::Clock, "Snooze for 10 minutes").clicked() {
                    h.snooze(&a.id, 600_000);
                }
                if icon_button(&mut ui, Icon::Check, "Acknowledge. The session keeps waiting").clicked() {
                    h.acknowledge(&a.id);
                }
            }
        } else if let Some(age) = a.status.age_ms(now) {
            p.text(
                pos2(rect.right() - space::M, rect.center().y),
                Align2::RIGHT_CENTER,
                elapsed(age),
                theme::ui_font(size::SMALL),
                if quiet { theme::SECONDARY } else { color },
            );
        }
    }
}
