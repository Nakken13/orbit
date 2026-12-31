//! Small painting helpers shared by the canvas and the floating chrome.

use std::sync::Arc;

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    self, Color32, Context, FontId, Frame, Galley, Painter, Pos2, Rect, Response, Stroke, Ui, Vec2, pos2,
    vec2,
};

use crate::icons;
use crate::theme::{self, border, icon, radius, size, space};

/// Line of a width taken from `border`, in whole physical pixels.
pub fn line(ctx: &Context, width: f32, color: Color32) -> Stroke {
    Stroke::new(border::whole(width, ctx.pixels_per_point()), color)
}

/// Single line as wide as it needs. Laid out once for as long as it is drawn, however wide its place is.
pub fn whole(p: &Painter, text: &str, font: FontId, color: Color32) -> Arc<Galley> {
    p.layout_job(LayoutJob::simple_singleline(text.to_owned(), font, color))
}

/// Single line cut with an ellipsis at `width`.
pub fn elided(p: &Painter, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = TextWrapping::truncate_at_width(width.max(0.0));
    p.layout_job(job)
}

/// The same text within `width`, or nothing when it would be cut to less than `least`. One that fits is not
/// laid out again.
pub fn fitted(p: &Painter, text: Arc<Galley>, width: f32, least: f32) -> Option<Arc<Galley>> {
    if text.size().x <= width {
        return Some(text);
    }
    let format = &text.job.sections[0].format;
    (width >= least).then(|| elided(p, text.text(), format.font_id.clone(), format.color, width))
}

/// Paints text vertically centred at `left`, returns the used width. Nothing when it would be cut to a sign or
/// two.
pub fn text(p: &Painter, left: Pos2, text: &str, font: FontId, color: Color32, width: f32) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let Some(g) = fitted(p, whole(p, text, font, color), width, 8.0) else { return 0.0 };
    let width = g.size().x;
    put(p, left, g);
    width
}

/// Paints a text that has its color, vertically centred at `left`.
pub fn put(p: &Painter, left: Pos2, text: Arc<Galley>) {
    p.galley(pos2(left.x, left.y - text.size().y / 2.0), text, Color32::PLACEHOLDER);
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

/// Small text that wraps.
pub fn note(ui: &mut Ui, text: impl Into<String>, color: Color32) -> Response {
    ui.label(egui::RichText::new(text).color(color).font(theme::ui_font(size::SMALL)))
}

pub fn hint(ui: &mut Ui, text: impl Into<String>) {
    note(ui, text, theme::MUTED);
}

/// An icon in a line of text. `left` is the middle of its left side.
pub fn sign(p: &Painter, left: Pos2, icon: icons::Icon, color: Color32) {
    let middle = left + vec2(icon::TEXT / 2.0, 0.0);
    icons::draw(p, icon, Rect::from_center_size(middle, Vec2::splat(icon::TEXT)), color);
}
