//! Small painting helpers shared by the canvas and the floating chrome.

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    self, Color32, Context, FontId, Frame, Galley, Painter, Pos2, Rect, Response, Stroke, Ui, Vec2, pos2,
    vec2,
};

use super::status::Status;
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

/// Paints text vertically centred at `left`, returns the used width.
pub fn text(p: &Painter, left: Pos2, text: &str, font: FontId, color: Color32, width: f32) -> f32 {
    if width < 8.0 || text.is_empty() {
        return 0.0;
    }
    let g = elided(p, text, font, color, width);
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

/// How long an age stays the same on screen: it is shown in seconds for a minute, then in minutes.
pub fn next_age(age_ms: u64) -> Duration {
    Duration::from_millis(if age_ms < 60_000 { 1000 - age_ms % 1000 } else { 15_000 })
}

/// State and waiting time. When they do not fit, the cause of an error or the code of an end goes first,
/// then the time.
pub fn state_label(
    p: &Painter,
    s: &Status,
    time: Option<String>,
    font: &FontId,
    room: f32,
) -> Option<String> {
    let label = s.kind.label();
    let timed = |words: &str| match &time {
        Some(t) => format!("{words}  {t}"),
        None => words.to_owned(),
    };
    [timed(&s.words()), timed(label), label.to_owned()]
        .into_iter()
        .find(|l| measure(p, l, font.clone()) <= room)
}
