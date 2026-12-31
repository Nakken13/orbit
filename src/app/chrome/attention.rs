//! Attention bar and queue.

use eframe::egui::{self, Align, Align2, Context, Layout, Rangef, Rect, Ui, Vec2, pos2, vec2};

use super::{DIVIDER, area, compact, divider, floating, strip};
use crate::app::App;
use crate::app::controls::{Blank, Button, icon_button, row, scroll};
use crate::app::status::{Attention, Kind as StatusKind, Status, count, elapsed, next_age};
use crate::app::widgets::{panel, text};
use crate::icons::{self, Icon};
use crate::settings::Action;
use crate::theme::{self, bar, border, icon, size, space};

/// What is counted, in the order of the queue, then the sessions that ask for nothing.
const COUNTED: [(StatusKind, &str); 6] = [
    (StatusKind::Error, "stopped by an error"),
    (StatusKind::Permission, "need permission"),
    (StatusKind::Question, "waiting for you"),
    (StatusKind::Limited, "stopped by a rate limit"),
    (StatusKind::Finished, "with a response ready"),
    (StatusKind::Working, "working"),
];

/// How much the bar says when there is less and less room.
#[derive(Clone, Copy, PartialEq)]
enum Words {
    All,
    Counts,
    None,
}

/// The sessions in one state.
struct Count {
    kind: StatusKind,
    n: usize,
    tip: String,
}

impl Count {
    fn label(&self, words: Words) -> String {
        if words == Words::None { self.n.to_string() } else { self.kind.count(self.n) }
    }
}

impl App {
    /// Whether the filter leaves out a session with this status.
    pub(in crate::app) fn filtered_out(&self, status: &Status) -> bool {
        self.filter.is_some_and(|f| f != status.kind)
    }

    /// The sessions in this state with their workspaces, in the order of the queue.
    fn sessions_in<'a>(&'a self, kind: StatusKind, queue: &'a [Attention]) -> Vec<(usize, &'a str)> {
        if kind != StatusKind::Working {
            let same = queue.iter().filter(|a| a.status.kind == kind);
            return same.map(|a| (a.workspace, a.id.as_str())).collect();
        }
        let all = self.doc.workspaces.iter().enumerate();
        let all = all.flat_map(|(i, w)| w.sessions.iter().map(move |s| (i, s)));
        all.filter(|(_, s)| self.status(s).kind == kind).map(|(i, s)| (i, s.id.as_str())).collect()
    }

    /// The states that at least one session has.
    fn counts(&self, queue: &[Attention]) -> Vec<Count> {
        let count = |(kind, words): (StatusKind, &str)| {
            let found = self.sessions_in(kind, queue);
            let n = self.test_counts.unwrap_or(found.len());
            let away = found.iter().filter(|(w, _)| *w != self.doc.active).count();
            let away = if away > 0 { format!(", {away} in other workspaces") } else { String::new() };
            let click = if self.filter == Some(kind) { "show all again" } else { "highlight them" };
            let tip = format!("{n} {words}{away}.\nClick to {click}, right-click to visit the next one");
            (n > 0).then_some(Count { kind, n, tip })
        };
        COUNTED.into_iter().filter_map(count).collect()
    }

    /// Goes to the next session in this state after the active one.
    fn visit_next(&mut self, kind: StatusKind, queue: &[Attention]) {
        let found = self.sessions_in(kind, queue);
        let at = self.active.as_ref().and_then(|a| found.iter().position(|(_, id)| id == a));
        let next = at.map_or(0, |i| (i + 1) % found.len());
        if let Some(id) = found.get(next).map(|(_, id)| (*id).to_owned()) {
            self.focus_session(&id);
        }
    }

    pub(super) fn attention_bar(&mut self, ctx: &Context, queue: &[Attention]) {
        let counts = self.counts(queue);
        if self.filter.is_some_and(|f| counts.iter().all(|c| c.kind != f)) {
            // Nothing is left to highlight, nor a count to click.
            self.filter = None;
            ctx.request_repaint();
        }
        let sessions: usize = self.doc.workspaces.iter().map(|w| w.sessions.len()).sum();
        if sessions == 0 {
            return;
        }
        let total = self.test_counts.unwrap_or(sessions);
        let last = |words| if words == Words::All { count(total, "terminal") } else { total.to_string() };
        let total_tip = format!("{}. Search sessions", count(total, "terminal"));
        let (working, alerts): (Vec<_>, Vec<_>) =
            counts.into_iter().partition(|c| c.kind == StatusKind::Working);

        // In the middle of the window, or as near as the bars of the corners allow.
        let window = ctx.content_rect();
        let left = area(ctx, "identity", Align2::LEFT_TOP).map_or(window.left(), |r| r.right()) + space::S;
        let right = area(ctx, "tools", Align2::RIGHT_TOP).map_or(window.right(), |r| r.left()) - space::S;
        let p = ctx.layer_painter(egui::LayerId::background());
        let button = |label: &str| Button::labeled(Icon::Shell, theme::TEXT, label, "").measure(&p).x;
        let width = |words| {
            let counts = alerts.iter().chain(&working).map(|c| button(&c.label(words)) + space::XS);
            let line = if alerts.is_empty() { 0.0 } else { DIVIDER + space::XS };
            let ends = button(&last(words)) + space::XS + icon::HIT + 2.0 * (space::XS + border::NORMAL);
            counts.sum::<f32>() + line + ends
        };
        let all = [Words::All, Words::Counts, Words::None];
        let few = if compact(ctx) { &all[2..] } else { &all[..] };
        let fits = few.iter().map(|w| (*w, width(*w))).find(|(_, w)| *w <= right - left);
        let (words, wide) = fits.unwrap_or_else(|| (Words::None, width(Words::None)));
        let half = wide / 2.0;
        let middle = window.center().x.min(right - half).max(left + half);
        let at = vec2(middle - window.center().x, bar::EDGE);

        // Never faded: what needs the user is always seen.
        strip(ctx, "attention", Align2::CENTER_TOP, at, 1.0, |ui| {
            for c in &alerts {
                self.count_button(ui, c, words, queue);
            }
            if !alerts.is_empty() {
                divider(ui);
            }
            for c in &working {
                self.count_button(ui, c, words, queue);
            }
            let label = last(words);
            let total = Button::labeled(Icon::Shell, theme::SECONDARY, &label, &total_tip);
            if total.faded().show(ui).clicked() {
                self.actions.push(Action::SearchSessions);
            }
            let tip = self.tip(Action::Queue);
            if Button::icon(Icon::Bell, &tip).on(self.queue_open).show(ui).clicked() {
                self.queue_open = !self.queue_open;
            }
        });
    }

    fn count_button(&mut self, ui: &mut Ui, c: &Count, words: Words, queue: &[Attention]) {
        let label = c.label(words);
        let on = self.filter == Some(c.kind);
        let r = Button::labeled(c.kind.icon(), c.kind.color(), &label, &c.tip).on(on).show(ui);
        if r.clicked() {
            self.filter = (!on).then_some(c.kind);
            // The canvas of this frame is already drawn.
            ui.ctx().request_repaint();
        }
        if r.secondary_clicked() {
            self.visit_next(c.kind, queue);
        }
    }

    pub(super) fn queue_panel(&mut self, ctx: &Context, queue: &[Attention]) {
        let now = self.now_ms();
        floating("queue", Align2::CENTER_TOP, vec2(0.0, bar::EDGE + bar::HEIGHT + 10.0)).show(ctx, |ui| {
            panel(ui.ctx()).inner_margin(space::S).show(ui, |ui| {
                ui.set_width(460.0);
                if queue.is_empty() {
                    Blank::empty("No session needs your attention").show(ui);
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
        if inside {
            self.peek_at(&a.id);
        }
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
            ui.ctx().request_repaint_after(next_age(age, now));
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
