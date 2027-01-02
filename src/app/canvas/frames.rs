//! Frames of objects, and what a gesture draws over the canvas.

use eframe::egui::{Align2, Painter, Pos2, Rect, StrokeKind, Ui, pos2, vec2};

use super::input::{Gesture, Hit};
use crate::app::App;
use crate::app::objects::face;
use crate::app::widgets::{line, put, whole};
use crate::geometry::{Guide, point};
use crate::objects::Object;
use crate::theme::{self, border, radius, size, space};

/// Half the length of the ends of a gap.
const GAP_END: f32 = 4.0;
pub(super) const SIGN_HEIGHT: f32 = 30.0;

impl App {
    /// The object under the pointer, when no window covers it.
    pub(super) fn pointed_object(&self, ui: &Ui) -> Option<String> {
        let at = ui.input(|i| i.pointer.latest_pos())?;
        if ui.ctx().layer_id_at(at) != Some(ui.layer_id()) {
            return None;
        }
        match self.hit(at) {
            Hit::Object(id) | Hit::Edge(id, _) => Some(id),
            _ => None,
        }
    }

    pub(super) fn paint_object(
        &mut self,
        ui: &mut Ui,
        p: &Painter,
        o: &Object,
        pointed: bool,
        selected: bool,
    ) {
        let (r, z) = (self.screen_rect(o.rect), self.zoom());
        let radius = radius::zoomed(radius::PANEL, z);
        p.rect_filled(r, radius, theme::RAISED);
        if self.editing.as_ref().is_some_and(|e| e.id == o.id) {
            self.canvas.editor = Some(r);
            self.show_editor(ui, r, z);
        } else {
            face(&o.content).paint(p, r, z);
            if pointed {
                self.check_pointed(ui, o, r, z);
                self.link_pointed(ui, o, r, z);
            }
        }
        let color = if pointed { theme::BORDER_HOVER } else { theme::BORDER };
        p.rect_stroke(r, radius, line(p.ctx(), border::NORMAL, color), StrokeKind::Inside);
        if selected {
            let ring = line(p.ctx(), border::STATE, theme::SELECTED);
            p.rect_stroke(r.expand(space::XS), radius + space::XS, ring, StrokeKind::Inside);
        }
    }

    pub(super) fn paint_gesture(&self, p: &Painter, area: Rect) {
        let camera = self.doc.current().camera;
        match &self.canvas.gesture {
            Gesture::Marquee { from, .. } => {
                if let Some(q) = p.ctx().input(|i| i.pointer.latest_pos()) {
                    let r = Rect::from_two_pos(
                        {
                            let s = camera.to_screen(*from);
                            pos2(s.x as f32, s.y as f32)
                        },
                        q,
                    );
                    if r.width() > 3.0 || r.height() > 3.0 {
                        p.rect(
                            r,
                            radius::MARK,
                            theme::alpha(theme::SELECTED, 0.10),
                            line(p.ctx(), border::NORMAL, theme::SELECTED),
                            StrokeKind::Inside,
                        );
                    }
                }
            }
            Gesture::Move(mv) => {
                if let Some((held, landing)) = mv.landing(self.doc.current()) {
                    self.paint_landing(p, held, &landing);
                }
                let line = line(p.ctx(), border::NORMAL, theme::alpha(theme::FINISHED, 0.8));
                for g in &mv.guides {
                    match g {
                        Guide::Vertical(x) => {
                            p.vline(camera.to_screen(point(*x, 0.0)).x as f32, area.y_range(), line);
                        }
                        Guide::Horizontal(y) => {
                            p.hline(area.x_range(), camera.to_screen(point(0.0, *y)).y as f32, line);
                        }
                        Guide::Gap(from, to) => {
                            let at = |q| camera.to_screen(q);
                            let ends = [at(*from), at(*to)].map(|q| pos2(q.x as f32, q.y as f32));
                            paint_gap(p, ends, (to.x - from.x) + (to.y - from.y));
                        }
                    }
                }
            }
            Gesture::Resize { id, .. } => {
                if let Some(s) = self.doc.current().session(id) {
                    let g = self.grid_for(&s.rect);
                    let r = self.screen_rect(s.rect);
                    let at = r.center();
                    sign_box(p, at, 96.0);
                    p.text(
                        at,
                        Align2::CENTER_CENTER,
                        format!("{} × {}", g.cols, g.rows),
                        theme::ui_font(size::BODY),
                        theme::TEXT,
                    );
                }
            }
            _ => {}
        }
    }
}

/// A box for a few words over the canvas. The caller writes them.
pub(super) fn sign_box(p: &Painter, middle: Pos2, width: f32) -> Rect {
    let r = Rect::from_center_size(middle, vec2(width, SIGN_HEIGHT));
    let edge = line(p.ctx(), border::NORMAL, theme::BORDER_HOVER);
    p.rect(r, radius::CONTROL, theme::RAISED, edge, StrokeKind::Inside);
    r
}

/// A gap between two frames as a line with ends, and its value beside the line: it may be too narrow to
/// hold it.
fn paint_gap(p: &Painter, [from, to]: [Pos2; 2], value: f64) {
    let line = line(p.ctx(), border::STATE, theme::FINISHED);
    let across = (to - from).normalized().rot90() * GAP_END;
    p.line_segment([from, to], line);
    for end in [from, to] {
        p.line_segment([end - across, end + across], line);
    }
    let words = whole(p, &format!("{value:.0}"), theme::semibold(size::CAPTION), theme::CANVAS);
    let sign = words.size() + vec2(2.0 * space::XS, 0.0);
    let away = if from.y == to.y {
        vec2(0.0, GAP_END + space::XS + sign.y / 2.0)
    } else {
        vec2(GAP_END + space::XS + sign.x / 2.0, 0.0)
    };
    let sign = Rect::from_center_size(from.lerp(to, 0.5) + away, sign);
    p.rect_filled(sign, radius::MARK, theme::FINISHED);
    put(p, pos2(sign.left() + space::XS, sign.center().y), words);
}
