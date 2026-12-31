//! The panel in the corner: minimap, zoom and load of the computer.

use eframe::egui::{Align2, Context, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use super::floating;
use crate::app::App;
use crate::app::controls::{Button, icon_button};
use crate::app::status::Kind as StatusKind;
use crate::app::widgets::{line, panel};
use crate::geometry::{self as geo, Camera, bounds, point};
use crate::icons::Icon;
use crate::model::Workspace;
use crate::settings::Action;
use crate::theme::{self, bar, border, icon, radius, space};

/// Inside the panel, which is 200 wide with its margin and border.
const WIDTH: f32 = 188.0;
const MARGIN: f32 = 5.0;
/// Width of the zoom value, so that the buttons beside it do not move.
const ZOOM: f32 = 48.0;

impl App {
    /// Map, zoom, and load of the computer. The inspector and the gallery find the panel by the name of its
    /// largest part.
    pub(super) fn navigation(&mut self, ctx: &Context) {
        floating("minimap", Align2::RIGHT_BOTTOM, vec2(-bar::EDGE, -bar::EDGE)).show(ctx, |ui| {
            panel(ui.ctx()).inner_margin(MARGIN).show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.spacing_mut().item_spacing.y = space::XS;
                if self.settings.show_minimap && !self.doc.current().is_empty() {
                    let height = if ui.ctx().content_rect().width() < 1600.0 { 92.0 } else { 112.0 };
                    self.minimap(ui, vec2(WIDTH, height));
                }
                self.zoom_row(ui);
                if self.settings.blocks.load.show_load {
                    self.load_line(ui);
                }
            });
        });
    }

    fn zoom_row(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::XS;
            ui.add_space((WIDTH - 3.0 * (icon::HIT + space::XS) - ZOOM) / 2.0);
            if icon_button(ui, Icon::Minus, &self.tip(Action::ZoomOut)).clicked() {
                self.zoom_by(0.8);
            }
            let zoom = format!("{:.0}%", self.doc.current().camera.zoom * 100.0);
            let real = Button::quiet(&zoom).at_least(vec2(ZOOM, icon::HIT)).tip("Zoom to 100%");
            if real.show(ui).clicked() {
                self.zoom_by(1.0 / self.doc.current().camera.zoom);
            }
            if icon_button(ui, Icon::Plus, &self.tip(Action::ZoomIn)).clicked() {
                self.zoom_by(1.25);
            }
            if icon_button(ui, Icon::Fit, &self.tip(Action::FitAll)).clicked() {
                self.fit_all();
            }
        });
    }

    fn minimap(&mut self, ui: &mut Ui, size: Vec2) {
        let (rect, r) = ui.allocate_exact_size(size, Sense::CLICK | Sense::DRAG);
        let w: &Workspace = self.doc.current();
        let visible = w.camera.visible(self.view.w, self.view.h);
        let Some(content) = w.content() else { return };
        let all = bounds([content, visible]).unwrap_or(content);
        let fitted = Camera::fitting_free(all, geo::Rect::new(0.0, 0.0, size.x.into(), size.y.into()));
        // Moving the view changes what the map must show. Refitting it under a held pointer would
        // move the view again, faster and faster.
        let pointer = r.interact_pointer_pos();
        let pressed = pointer.is_some() && self.minimap_hold.is_none();
        let map = self.minimap_hold.unwrap_or(fitted);
        self.minimap_hold = pointer.map(|_| map);
        let place = |r: geo::Rect| {
            let s = map.rect_to_screen(r);
            Rect::from_min_size(
                rect.min + vec2(s.x as f32, s.y as f32),
                vec2((s.w as f32).max(3.0), (s.h as f32).max(3.0)),
            )
        };
        let p = ui.painter_at(rect);
        for g in &w.groups {
            p.rect_stroke(
                place(g.shown()),
                radius::MARK,
                line(p.ctx(), border::NORMAL, theme::BORDER_HOVER),
                StrokeKind::Inside,
            );
        }
        for o in w.objects.iter().filter(|o| !w.is_collapsed(o.group.as_deref())) {
            p.rect_filled(place(o.rect), radius::MARK, theme::BORDER);
        }
        for s in w.sessions.iter().filter(|s| !w.is_hidden(s)) {
            let status = self.status(s);
            let color = if self.filtered_out(&status) {
                theme::BORDER
            } else if status.kind.stands_out() {
                theme::alpha(status.kind.color(), if status.alerting() { 1.0 } else { 0.45 })
            } else {
                theme::BORDER_HOVER
            };
            p.extend(block(place(s.rect), status.kind, line(p.ctx(), border::STATE, color)));
        }
        p.rect_stroke(
            place(visible).intersect(rect),
            radius::MARK,
            line(p.ctx(), border::NORMAL, theme::SECONDARY),
            StrokeKind::Inside,
        );
        if let Some(at) = pointer {
            let q = at - rect.min;
            let c = map.to_world(point(q.x.into(), q.y.into()));
            let z = w.camera.zoom;
            let origin = point(c.x - self.view.w / 2.0 / z, c.y - self.view.h / 2.0 / z);
            self.stop_flight();
            self.moves_by_hand(!pressed);
            self.doc.current_mut().camera.origin = origin;
            self.touch();
        }
    }
}

/// Block of one session. Error, Permission and Limited also have a shape of their own, because color
/// is never the only sign. Everything stays inside the block: a clip would cost a draw call.
fn block(r: Rect, kind: StatusKind, line: Stroke) -> Vec<Shape> {
    let full = Shape::rect_filled(r, radius::MARK, line.color);
    if r.width() < 8.0 || r.height() < 6.0 {
        return vec![full];
    }
    match kind {
        StatusKind::Error => {
            // Band along the rising diagonal, cut where it meets the edges.
            let half = 1.25 * r.size().length();
            let (x, y) = (half / r.height(), half / r.width());
            let band = vec![
                r.left_bottom(),
                pos2(r.left(), r.bottom() - y),
                pos2(r.right() - x, r.top()),
                r.right_top(),
                pos2(r.right(), r.top() + y),
                pos2(r.left() + x, r.bottom()),
            ];
            vec![full, Shape::convex_polygon(band, theme::CANVAS, Stroke::NONE)]
        }
        StatusKind::Permission => {
            let center = Rect::from_center_size(r.center(), Vec2::splat(4.0));
            vec![full, Shape::rect_filled(center, 0.0, theme::CANVAS)]
        }
        StatusKind::Limited => vec![Shape::rect_stroke(r, radius::MARK, line, StrokeKind::Inside)],
        _ => vec![full],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The block without its colors.
    fn outline(kind: StatusKind, size: Vec2) -> String {
        let r = Rect::from_min_size(pos2(10.0, 10.0), size);
        let shapes = block(r, kind, Stroke::new(border::STATE, kind.color()));
        let mut all = String::new();
        for s in shapes {
            let painted = s.visual_bounding_rect();
            assert!(r.expand(0.01).contains_rect(painted), "{kind:?} leaves its block: {painted:?} in {r:?}");
            all += &match s {
                Shape::Rect(r) => format!("rect {:?} {} {}\n", r.rect, r.stroke.width, r.fill.a() > 0),
                Shape::Path(p) => format!("path {:?}\n", p.points),
                s => panic!("{s:?}"),
            };
        }
        all
    }

    #[test]
    fn alerts_have_shapes_of_their_own_in_the_minimap() {
        use StatusKind::{Error, Limited, Permission, Question};
        for size in [vec2(8.0, 6.0), vec2(40.0, 27.0), vec2(8.0, 40.0)] {
            let plain = outline(Question, size);
            let shapes = [outline(Error, size), outline(Permission, size), outline(Limited, size), plain];
            for (i, a) in shapes.iter().enumerate() {
                assert!(shapes[i + 1..].iter().all(|b| a != b), "{size:?}: {a}");
            }
        }
        assert_eq!(outline(Error, vec2(7.0, 5.0)), outline(Permission, vec2(7.0, 5.0)), "no room for a sign");
    }
}
