//! Small painting helpers shared by the canvas and the floating chrome.

use std::sync::Arc;

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    self, Align2, Color32, Context, FontId, Frame, Galley, Painter, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Vec2, pos2, vec2,
};

use super::status::{Status, elapsed};
use crate::icons::{self, Icon};
use crate::theme::{self, border, icon, radius, size, space};

/// Smallest text button. Those inside a frame have the same height.
pub const BUTTON: Vec2 = vec2(88.0, 30.0);

/// Line of a width taken from `border`, in whole physical pixels.
pub fn line(ctx: &Context, width: f32, color: Color32) -> Stroke {
    Stroke::new(border::whole(width, ctx.pixels_per_point()), color)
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

pub fn panel(ctx: &Context) -> Frame {
    Frame::new()
        .fill(theme::SURFACE)
        .stroke(line(ctx, border::NORMAL, theme::BORDER))
        .corner_radius(radius::PANEL)
        .inner_margin(space::XS)
}

/// Icon button with a tooltip that doubles as its accessible name.
pub fn icon_button(ui: &mut Ui, icon: Icon, tip: &str) -> Response {
    icon_toggle(ui, icon, tip, false)
}

pub fn icon_toggle(ui: &mut Ui, icon: Icon, tip: &str, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(icon::HIT), Sense::click());
    paint_button(ui, &r, rect, on);
    let color = if !ui.is_enabled() {
        theme::BORDER_HOVER
    } else if r.hovered() || on || r.has_focus() {
        theme::TEXT
    } else {
        theme::SECONDARY
    };
    icons::draw(ui.painter(), icon, Rect::from_center_size(rect.center(), Vec2::splat(icon::BAR)), color);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), tip));
    r.on_hover_text(tip)
}

/// Icon followed by a label.
pub fn icon_label_button(ui: &mut Ui, icon: Icon, color: Color32, label: &str, tip: &str) -> Response {
    let font = theme::ui_font(size::BODY);
    let before = space::S + icon::BAR + space::XS;
    let width = before + measure(ui.painter(), label, font.clone()) + space::S;
    let (rect, r) = ui.allocate_exact_size(vec2(width, icon::HIT), Sense::click());
    paint_button(ui, &r, rect, false);
    let at = pos2(rect.left() + space::S + icon::BAR / 2.0, rect.center().y);
    icons::draw(ui.painter(), icon, Rect::from_center_size(at, Vec2::splat(icon::BAR)), color);
    text(ui.painter(), pos2(rect.left() + before, rect.center().y), label, font, theme::TEXT, width);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), tip));
    r.on_hover_text(tip)
}

fn paint_button(ui: &Ui, r: &Response, rect: Rect, on: bool) {
    if r.is_pointer_button_down_on() || on {
        ui.painter().rect_filled(rect, radius::CONTROL, theme::HOVER);
    } else if r.hovered() {
        ui.painter().rect_filled(rect, radius::CONTROL, theme::RAISED);
    }
    if r.has_focus() {
        let focus = line(ui.ctx(), border::NORMAL, theme::FOCUS);
        ui.painter().rect_stroke(rect, radius::CONTROL, focus, StrokeKind::Inside);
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
        .min_size(BUTTON),
    )
}

pub fn danger(ui: &mut Ui, label: &str) -> Response {
    let border = line(ui.ctx(), border::NORMAL, theme::alpha(theme::DANGER, 0.6));
    ui.add(egui::Button::new(egui::RichText::new(label).color(theme::DANGER)).stroke(border).min_size(BUTTON))
}

pub fn secondary(ui: &mut Ui, label: &str) -> Response {
    ui.add(egui::Button::new(label).min_size(BUTTON))
}

/// Small text that wraps.
pub fn note(ui: &mut Ui, text: impl Into<String>, color: Color32) -> Response {
    ui.label(egui::RichText::new(text).color(color).font(theme::ui_font(size::SMALL)))
}

pub fn hint(ui: &mut Ui, text: impl Into<String>) {
    note(ui, text, theme::MUTED);
}

/// State and waiting time. When they do not fit, the cause of an error goes first, then the time.
pub fn state_label(
    p: &Painter,
    s: &Status,
    time: Option<String>,
    font: &FontId,
    room: f32,
) -> Option<String> {
    let label = s.kind.label();
    let timed = |words: &str| time.as_ref().map(|t| format!("{words}  {t}"));
    [timed(&s.words()), timed(label), Some(label.to_owned())]
        .into_iter()
        .flatten()
        .find(|l| measure(p, l, font.clone()) <= room)
}

/// Status icon, label and waiting time, right-aligned at `right`. Returns the used width.
pub fn status_pill(p: &Painter, right: Pos2, s: &Status, now_ms: u64, scale: f32, room: f32) -> f32 {
    let side = icon::TEXT * scale;
    if side > room {
        return 0.0;
    }
    let color = s.kind.color();
    let font = theme::ui_font(size::zoomed(size::SMALL, scale));
    let before = side + space::XS * scale;
    let mut width = side;
    if let Some(label) = state_label(p, s, s.age_ms(now_ms).map(elapsed), &font, room - before) {
        width = before + p.text(right, Align2::RIGHT_CENTER, label, font, color).width();
    }
    let center = pos2(right.x - width + side / 2.0, right.y);
    icons::draw(p, s.kind.icon(), Rect::from_center_size(center, Vec2::splat(side)), color);
    width
}
