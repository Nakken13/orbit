//! Minimap.

use eframe::egui::{Align2, Context, Rect, Sense, Stroke, StrokeKind, vec2};

use super::{EDGE, floating};
use crate::app::App;
use crate::app::status::Kind as StatusKind;
use crate::app::widgets::panel;
use crate::geometry::{self as geo, Camera, bounds, point};
use crate::model::Workspace;
use crate::theme;

impl App {
    pub(super) fn minimap(&mut self, ctx: &Context) {
        let size = vec2(188.0, 118.0);
        let above = if self.settings.blocks.load.show_load { 46.0 } else { 0.0 };
        floating("minimap", Align2::RIGHT_BOTTOM, vec2(-EDGE, -EDGE - above)).show(ctx, |ui| {
            panel().inner_margin(6).show(ui, |ui| {
                let (rect, r) = ui.allocate_exact_size(size, Sense::click_and_drag());
                let w: &Workspace = self.doc.current();
                let visible = w.camera.visible(self.view.w, self.view.h);
                let Some(content) = w.content() else { return };
                let all = bounds([content, visible]).unwrap_or(content);
                let fitted =
                    Camera::fitting_free(all, geo::Rect::new(0.0, 0.0, size.x.into(), size.y.into()));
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
                        2.0,
                        Stroke::new(1.0, theme::BORDER_HOVER),
                        StrokeKind::Inside,
                    );
                }
                for s in w.sessions.iter().filter(|s| !w.is_hidden(s)) {
                    let status = self.status(s);
                    let m = place(s.rect);
                    let strong = status.needs_attention() || status.kind == StatusKind::Working;
                    p.rect_filled(
                        m,
                        1.5,
                        if strong {
                            theme::alpha(status.kind.color(), if status.alerting() { 1.0 } else { 0.45 })
                        } else {
                            theme::BORDER_HOVER
                        },
                    );
                }
                p.rect_stroke(
                    place(visible).intersect(rect),
                    2.0,
                    Stroke::new(1.0, theme::SECONDARY),
                    StrokeKind::Inside,
                );
                if let Some(at) = pointer {
                    let q = at - rect.min;
                    let c = map.to_world(point(q.x.into(), q.y.into()));
                    let z = w.camera.zoom;
                    let origin = point(c.x - self.view.w / 2.0 / z, c.y - self.view.h / 2.0 / z);
                    if pressed {
                        let ws = self.doc.current().id.clone();
                        let from = self.doc.current().camera;
                        self.back.push((ws, from));
                    }
                    self.flight = None;
                    self.doc.current_mut().camera.origin = origin;
                    self.touch();
                }
            });
        });
    }
}
