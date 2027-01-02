//! Floating interface around the canvas.

mod attention;
pub(in crate::app) mod empty;
pub(in crate::app) mod focus_mode;
mod identity;
pub(super) mod marks;
mod menus;
pub(in crate::app) mod minimap;
pub(crate) mod monitor;
pub(in crate::app) mod notices;
mod toolbar;

use eframe::egui::{Align2, Area, Context, Id, LayerId, Memory, Order, Rect, Sense, Ui, Vec2, vec2};

use super::App;
use super::widgets::{line, panel};
use crate::geometry as geo;
use crate::settings::Action;
use crate::theme::{self, bar, border, icon, space};

/// Width of a line between two parts of a bar.
const DIVIDER: f32 = 5.0;
/// Strength of a bar that lies over the line where the user types.
const FADED: f32 = 0.25;

pub(super) fn floating(id: &str, align: Align2, offset: Vec2) -> Area {
    Area::new(Id::unique(id)).anchor(align, offset).order(Order::Middle).fade_in(false)
}

/// Where a bar is that touches this corner or side of the window. One that is drawn later in this frame has
/// the size of the last frame, but its place follows the window.
pub(super) fn area(ctx: &Context, id: &str, align: Align2) -> Option<Rect> {
    let id = Id::unique(id);
    let shown = |m: &Memory| m.areas().is_visible(&LayerId::new(Order::Middle, id));
    let last = ctx.memory(|m| shown(m).then(|| m.area_rect(id)).flatten())?;
    Some(align.align_size_within_rect(last.size(), ctx.content_rect().shrink(bar::EDGE)))
}

/// Where a bar or a panel over the canvas was drawn last, which may not be its usual place.
fn drawn(ctx: &Context, id: &str) -> Option<Rect> {
    let id = Id::unique(id);
    // The find bar is above the others.
    let orders = [Order::Middle, Order::Foreground];
    let shown = |m: &Memory| orders.iter().any(|o| m.areas().is_visible(&LayerId::new(*o, id)));
    ctx.memory(|m| shown(m).then(|| m.area_rect(id)).flatten())
}

/// A bar of controls in one row.
fn strip(ctx: &Context, id: &str, align: Align2, offset: Vec2, opacity: f32, content: impl FnOnce(&mut Ui)) {
    let last = area(ctx, id, align);
    let shown = floating(id, align, offset).show(ctx, |ui| {
        ui.set_opacity(opacity);
        panel(ui.ctx()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::XS;
                content(ui);
            });
        });
    });
    // Its place comes from its size in the last frame.
    if last.is_none_or(|r| (r.width() - shown.response.rect.width()).abs() > 0.5) {
        ctx.request_repaint();
    }
}

fn divider(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(DIVIDER, icon::HIT), Sense::hover());
    let line = line(ui.ctx(), border::NORMAL, theme::BORDER_HOVER);
    ui.painter().vline(r.center().x, r.shrink2(vec2(0.0, 6.0)).y_range(), line);
}

/// A window with little room for words.
fn compact(ctx: &Context) -> bool {
    let window = ctx.content_rect();
    window.width() < 1100.0 || window.height() < 700.0
}

impl App {
    pub(super) fn draw_chrome(&mut self, ctx: &Context) {
        let queue = self.queue();
        let focused = self.focus_mode.is_some();
        let (top, bottom) = self.bars_wanted(ctx);
        if !focused {
            self.offscreen_marks(ctx, &queue);
        }
        if top {
            self.identity(ctx);
            self.launch_bar(ctx);
            self.reopen_bar(ctx);
            self.attention_bar(ctx, &queue);
            self.top_right(ctx);
        } else {
            self.focus_sign(ctx, &queue);
        }
        if bottom {
            self.navigation(ctx);
            self.toolbar(ctx);
        }
        if !focused {
            self.inspector_panel(ctx);
            self.files_panel(ctx);
        }
        if self.queue_open {
            self.queue_panel(ctx, &queue);
        }
        self.start_screen(ctx);
        self.intervention_bar(ctx);
        self.notice_bar(ctx);
    }

    /// Part of the window that the bars leave free, and an open inspector beside the canvas.
    pub(super) fn free_area(&self) -> geo::Rect {
        let window = self.ctx.content_rect();
        if self.focus_mode.is_some() {
            let edge = f64::from(bar::EDGE);
            let (w, h) = (self.view.w - 2.0 * edge, self.view.h - 2.0 * edge);
            return geo::Rect::new(edge, edge, w.max(100.0), h.max(100.0));
        }
        let bars = bar::EDGE + bar::HEIGHT + space::S;
        let launch = if self.launch.shown { bar::HEIGHT + space::M } else { 0.0 };
        let corner = self.corner_edge(&self.ctx).map_or(window.right() - bar::EDGE, |x| x - space::S);
        let mode = if self.intervention.is_some() { bar::HEIGHT + space::S } else { 0.0 };
        let tree = if self.files.is_some() { super::files::WIDTH + bar::EDGE } else { 0.0 };
        let (left, top) = (f64::from(bar::EDGE + tree), f64::from(bars + launch + mode));
        let right = f64::from(corner).min(self.view.w - f64::from(bar::EDGE));
        let bottom = self.view.h - f64::from(bars);
        geo::Rect::new(left, top, (right - left).max(100.0), (bottom - top).max(100.0))
    }

    /// The line where the user types, when it is under this bar.
    fn typed_under(&self, bar: Rect) -> Option<Rect> {
        let session = self.active.as_ref().and_then(|a| self.doc.current().session(a));
        let near = session.is_some_and(|s| self.screen_rect(s.rect).intersects(bar));
        if !near || self.camera_flying() {
            return None;
        }
        // Reading it locks the terminal.
        self.cursor_line().filter(|line| line.intersects(bar))
    }

    /// Strength of a bar. One over the line where the user types lets it through, until the pointer comes
    /// to use the bar.
    fn opacity(&self, ctx: &Context, id: &str) -> f32 {
        let Some(bar) = drawn(ctx, id) else { return 1.0 };
        let used = ctx.pointer_latest_pos().is_some_and(|p| bar.contains(p));
        if !used && self.typed_under(bar).is_some() { FADED } else { 1.0 }
    }

    pub(super) fn tip(&self, a: Action) -> String {
        self.tip_as(self.label(a), a)
    }

    /// Tooltip of a button that does this action under another name.
    fn tip_as(&self, label: &str, a: Action) -> String {
        self.settings.shortcut(a).map_or_else(|| label.to_owned(), |s| format!("{label} ({s})"))
    }

    /// Name of an action, which depends on what is selected.
    pub(super) fn label(&self, a: Action) -> &'static str {
        let objects = || self.selection.iter().any(|id| self.doc.current().object(id).is_some());
        match a {
            Action::CloseTerminal if objects() => "Delete",
            Action::Duplicate if objects() => "Duplicate",
            a => a.label(),
        }
    }
}
