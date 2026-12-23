//! Attention bar and queue.

use eframe::egui::{self, Align, Align2, Context, Layout, Rect, Sense, Ui, Vec2, pos2, vec2};

use super::{EDGE, floating};
use crate::app::App;
use crate::app::status::{Attention, Kind as StatusKind, elapsed};
use crate::app::widgets::{hint, icon_button, icon_label_button, icon_toggle, panel, text};
use crate::icons::{self, Icon};
use crate::settings::Action;
use crate::theme;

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
            (StatusKind::Error, "blocked", of(&[StatusKind::Error])),
            (StatusKind::Permission, "need permission", of(&[StatusKind::Permission])),
            (StatusKind::Question, "waiting for you", of(&[StatusKind::Question, StatusKind::Limited])),
            (StatusKind::Finished, "finished", of(&[StatusKind::Finished])),
        ];
        let narrow = self.view.w < 1100.0;
        floating("attention", Align2::CENTER_TOP, vec2(0.0, EDGE)).show(ctx, |ui| {
            panel().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let label = if narrow {
                        total.to_string()
                    } else {
                        format!("{total} terminal{}", if total == 1 { "" } else { "s" })
                    };
                    if icon_label_button(ui, Icon::Shell, theme::SECONDARY, &label, "Search sessions")
                        .clicked()
                    {
                        self.actions.push(Action::SearchSessions);
                    }
                    for (kind, words, ids) in &counts {
                        if ids.is_empty() {
                            continue;
                        }
                        let label = if narrow {
                            ids.len().to_string()
                        } else {
                            format!("{} {}", ids.len(), short(*kind))
                        };
                        let tip = format!("{} {words}. Click to visit the next one", ids.len());
                        if icon_label_button(ui, kind.icon(), kind.color(), &label, &tip).clicked() {
                            let at = self.active.as_ref().and_then(|a| ids.iter().position(|i| i == a));
                            let next = at.map_or(0, |i| (i + 1) % ids.len());
                            self.focus_session(&ids[next].clone());
                        }
                    }
                    let tip = self.tip(Action::Queue);
                    if icon_toggle(ui, Icon::Bell, &tip, self.queue_open).clicked() {
                        self.queue_open = !self.queue_open;
                    }
                });
            });
        });
    }

    pub(super) fn queue_panel(&mut self, ctx: &Context, queue: &[Attention]) {
        let now = self.now_ms();
        floating("queue", Align2::CENTER_TOP, vec2(0.0, EDGE + 46.0)).show(ctx, |ui| {
            panel().inner_margin(8).show(ui, |ui| {
                ui.set_width(460.0);
                if queue.is_empty() {
                    ui.add_space(6.0);
                    ui.vertical_centered(|ui| hint(ui, "No session needs your attention"));
                    ui.add_space(6.0);
                    return;
                }
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for a in queue {
                        self.queue_row(ui, a, now);
                    }
                });
            });
        });
    }

    fn queue_row(&mut self, ui: &mut Ui, a: &Attention, now: u64) {
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
        let inside = ui.rect_contains_pointer(rect);
        if inside || r.has_focus() {
            ui.painter().rect_filled(rect, 6.0, theme::RAISED);
        }
        let quiet = !a.status.alerting();
        let color = if quiet { theme::alpha(a.status.kind.color(), 0.6) } else { a.status.kind.color() };
        let p = ui.painter().clone();
        icons::draw(
            &p,
            a.status.kind.icon(),
            Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), Vec2::splat(17.0)),
            color,
        );
        let x = rect.left() + 38.0;
        let end = rect.right() - if inside { 76.0 } else { 58.0 };
        let ink = if quiet { theme::SECONDARY } else { theme::TEXT };
        let used = text(&p, pos2(x, rect.top() + 15.0), &a.name, theme::semibold(13.0), ink, end - x);
        let place = match &a.project {
            Some(p) if a.workspace == self.doc.active => p.clone(),
            Some(p) => format!("{p} · {}", self.doc.workspaces[a.workspace].name),
            None => String::new(),
        };
        text(
            &p,
            pos2(x + used + 8.0, rect.top() + 15.0),
            &place,
            theme::ui_font(12.0),
            theme::MUTED,
            end - x - used - 8.0,
        );
        text(
            &p,
            pos2(x, rect.top() + 32.0),
            &a.status.describe(),
            theme::ui_font(12.0),
            theme::SECONDARY,
            end - x,
        );
        if inside {
            let mut ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect.shrink(8.0))
                    .layout(Layout::right_to_left(Align::Center)),
            );
            ui.spacing_mut().item_spacing.x = 2.0;
            if let Some(h) = self.hub.clone() {
                if icon_button(&mut ui, Icon::Clock, "Snooze for 10 minutes").clicked() {
                    h.snooze(&a.id, 600_000);
                }
                if icon_button(&mut ui, Icon::Check, "Acknowledge. The session keeps waiting").clicked() {
                    h.acknowledge(&a.id);
                }
            }
        } else if let Some(since) = a.status.since_ms {
            p.text(
                pos2(rect.right() - 10.0, rect.center().y),
                Align2::RIGHT_CENTER,
                elapsed(now.saturating_sub(since)),
                theme::ui_font(12.0),
                color,
            );
        }
        r.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                format!("{}: {}", a.name, a.status.describe()),
            )
        });
        if r.clicked() {
            self.queue_open = false;
            self.focus_session(&a.id);
        }
    }
}

fn short(k: StatusKind) -> &'static str {
    match k {
        StatusKind::Working => "working",
        StatusKind::Error => "blocked",
        StatusKind::Permission => "permission",
        StatusKind::Question => "waiting",
        _ => "finished",
    }
}
