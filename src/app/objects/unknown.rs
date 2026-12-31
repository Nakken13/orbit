//! A kind of a later Orbit. Kept as it is, and never edited.

use eframe::egui::{Painter, Rect, pos2};

use super::Face;
use crate::app::widgets::text;
use crate::objects::Raw;
use crate::theme::{self, size, space};

impl Face for Raw {
    fn paint(&self, p: &Painter, r: Rect, zoom: f32) {
        let inner = r.shrink(space::S * zoom);
        let font = theme::ui_font(size::zoomed(size::BODY, zoom));
        if inner.height() < size::CAPTION.points() {
            return;
        }
        let at = pos2(inner.left(), inner.center().y);
        text(p, at, "Made by a newer Orbit", font, theme::SECONDARY, inner.width());
    }
}
