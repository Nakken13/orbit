//! Small painting helpers shared by the canvas and the floating chrome.

use std::sync::Arc;

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Frame, Galley, Margin, Painter, Pos2, Rect, Response, Sense,
    Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use super::status::{Status, elapsed};
use crate::icons::{self, Icon};
use crate::theme;

/// Font sizes step by half a point so zooming does not fill the glyph atlas.
pub fn quantize(size: f32) -> f32 {
    (size * 2.0).round() / 2.0
}

/// Single line cut with an ellipsis at `width`.
pub fn elided(p: &Painter, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = TextWrapping::truncate_at_width(width.max(0.0));
    p.layout_job(job)
}

/// Paints text vertically centred at `left`, returns the used width.
pub fn text(p: &Painter, left: Pos2, text: &str, font: FontId, color: Color32, width: f32) -> f32 {
    if width < 8.0 || text.is_empty() {
        return 0.0;
    }
    let g = elided(p, text, font, color, width);
    let size = g.size();
    p.galley(pos2(left.x, left.y - size.y / 2.0), g, color);
    size.x
}

pub fn measure(p: &Painter, text: &str, font: FontId) -> f32 {
    p.layout_no_wrap(text.to_owned(), font, Color32::WHITE).size().x
}

pub fn panel() -> Frame {
    Frame::new()
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::same(4))
}

/// Icon button with a tooltip that doubles as its accessible name.
pub fn icon_button(ui: &mut Ui, icon: Icon, tip: &str) -> Response {
    icon_toggle(ui, icon, tip, false)
}

pub fn icon_toggle(ui: &mut Ui, icon: Icon, tip: &str, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    paint_button(ui, &r, rect, on);
    let color = if !ui.is_enabled() {
        theme::BORDER_HOVER
    } else if r.hovered() || on || r.has_focus() {
        theme::TEXT
    } else {
        theme::SECONDARY
    };
    icons::draw(ui.painter(), icon, Rect::from_center_size(rect.center(), Vec2::splat(16.0)), color);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), tip));
    r.on_hover_text(tip)
}

/// Icon followed by a label.
pub fn icon_label_button(ui: &mut Ui, icon: Icon, color: Color32, label: &str, tip: &str) -> Response {
    let font = theme::ui_font(13.0);
    let width = 30.0 + measure(ui.painter(), label, font.clone()) + 10.0;
    let (rect, r) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click());
    paint_button(ui, &r, rect, false);
    let at = pos2(rect.left() + 16.0, rect.center().y);
    icons::draw(ui.painter(), icon, Rect::from_center_size(at, Vec2::splat(15.0)), color);
    text(ui.painter(), pos2(rect.left() + 29.0, rect.center().y), label, font, theme::TEXT, width);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), tip));
    r.on_hover_text(tip)
}

fn paint_button(ui: &Ui, r: &Response, rect: Rect, on: bool) {
    if r.is_pointer_button_down_on() || on {
        ui.painter().rect_filled(rect, 6.0, theme::HOVER);
    } else if r.hovered() {
        ui.painter().rect_filled(rect, 6.0, theme::RAISED);
    }
    if r.has_focus() {
        ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.0, theme::FOCUS), StrokeKind::Inside);
    }
}

/// Primary action: light on dark, one per dialog.
pub fn primary(ui: &mut Ui, enabled: bool, label: &str) -> Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(
            egui::RichText::new(label)
                .color(theme::CANVAS)
                .family(egui::FontFamily::Name(theme::SEMIBOLD.into())),
        )
        .fill(theme::TEXT)
        .stroke(Stroke::NONE)
        .min_size(vec2(88.0, 30.0)),
    )
}

pub fn danger(ui: &mut Ui, label: &str) -> Response {
    ui.add(
        egui::Button::new(egui::RichText::new(label).color(theme::APPROVAL))
            .stroke(Stroke::new(1.0, theme::alpha(theme::APPROVAL, 0.6)))
            .min_size(vec2(88.0, 30.0)),
    )
}

pub fn secondary(ui: &mut Ui, label: &str) -> Response {
    ui.add(egui::Button::new(label).min_size(vec2(88.0, 30.0)))
}

pub fn hint(ui: &mut Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text).color(theme::MUTED).size(12.0));
}

/// Status icon, label and waiting time, right-aligned at `right`. Returns the used width.
pub fn status_pill(p: &Painter, right: Pos2, s: &Status, now_ms: u64, scale: f32, room: f32) -> f32 {
    let color = s.kind.color();
    let font = theme::ui_font(quantize(12.0 * scale));
    let mut label = s.kind.label().to_owned();
    if let Some(since) = s.since_ms.filter(|_| s.needs_attention() || s.kind == super::status::Kind::Working)
    {
        label = format!("{label}  {}", elapsed(now_ms.saturating_sub(since)));
    }
    let icon = 13.0 * scale;
    let full = measure(p, &label, font.clone()) + icon + 5.0 * scale;
    let shown = full <= room;
    let width = if shown { full } else { icon };
    if width > room {
        return 0.0;
    }
    let center = pos2(right.x - width + icon / 2.0, right.y);
    icons::draw(p, s.kind.icon(), Rect::from_center_size(center, Vec2::splat(icon)), color);
    if shown {
        p.text(right, Align2::RIGHT_CENTER, label, font, color);
    }
    width
}
