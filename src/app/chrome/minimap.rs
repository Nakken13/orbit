//! The panel in the corner: minimap, zoom and load of the computer.

use eframe::egui::{Align2, Context, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use super::{area, compact, floating, monitor};
use crate::app::App;
use crate::app::controls::{Button, icon_button};
use crate::app::status::Kind as StatusKind;
use crate::app::widgets::{line, panel};
use crate::geometry::{self as geo, Camera, bounds, point};
use crate::icons::Icon;
use crate::model::Workspace;
use crate::settings::Action;
use crate::theme::{self, bar, border, icon, radius, space};

/// The panel with its margin and border.
const PANEL: f32 = 200.0;
const MARGIN: f32 = 5.0;
/// Inside the panel.
const WIDTH: f32 = PANEL - 2.0 * (MARGIN + border::NORMAL);
/// Width of the zoom value, so that the buttons beside it do not move.
const ZOOM: f32 = 48.0;

/// State of the panel in the corner. Not saved.
#[derive(Default)]
pub(in crate::app) struct Corner {
    /// Scale of the minimap while the pointer holds it.
    hold: Option<Camera>,
    /// Reduced to one row.
    small: bool,
    /// The user opened the minimap above the row.
    open: bool,
}

/// Height of the minimap in the panel.
fn map_height(ctx: &Context) -> f32 {
    if ctx.content_rect().width() < 1600.0 { 92.0 } else { 112.0 }
}

impl App {
    /// Map, zoom, and load of the computer: a panel, or one row where there is no room for it. The inspector
    /// and the gallery find both by the name of the largest part.
    pub(super) fn navigation(&mut self, ctx: &Context) {
        let last = area(ctx, "minimap", Align2::RIGHT_BOTTOM);
        self.corner.small = self.corner_small(ctx, last);
        let pressed = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        let elsewhere = pressed.is_some_and(|p| !last.is_some_and(|r| r.contains(p)));
        self.corner.open &= self.corner.small && !elsewhere;

        let small = self.corner.small;
        let map = self.has_map() && (!small || self.corner.open);
        if !map {
            // Nothing is left to hold.
            self.corner.hold = None;
        }
        let load = self.settings.blocks.load.show_load;
        let opacity = self.opacity(ctx, "minimap");
        let at = vec2(-bar::EDGE, -bar::EDGE);
        let shown = floating("minimap", Align2::RIGHT_BOTTOM, at).show(ctx, |ui| {
            ui.set_opacity(opacity);
            let margin = if small { space::XS } else { MARGIN };
            panel(ui.ctx()).inner_margin(margin).show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(space::XS);
                let width = if small { self.row_width() } else { WIDTH };
                ui.set_width(width);
                if map {
                    self.minimap(ui, vec2(width, map_height(ctx)));
                }
                if small {
                    ui.horizontal(|ui| {
                        self.map_button(ui);
                        self.zoom_buttons(ui);
                        if load {
                            self.processor_load(ui);
                        }
                    });
                    return;
                }
                ui.horizontal(|ui| {
                    ui.add_space((WIDTH - 3.0 * (icon::HIT + space::XS) - ZOOM) / 2.0);
                    self.zoom_buttons(ui);
                });
                if load {
                    self.load_line(ui);
                }
            });
        });
        // Its place comes from its size in the last frame.
        if last.is_none_or(|r| (r.size() - shown.response.rect.size()).abs().max_elem() > 0.5) {
            ctx.request_repaint();
        }
    }

    fn has_map(&self) -> bool {
        self.settings.show_minimap && !self.doc.current().is_empty()
    }

    /// Whether one row must do: in a small window, and when the panel would touch the terminal in use.
    fn corner_small(&self, ctx: &Context, last: Option<Rect>) -> bool {
        if compact(ctx) {
            return true;
        }
        let pointer = ctx.pointer_latest_pos().zip(last).is_some_and(|(p, r)| r.contains(p));
        if pointer || self.corner.hold.is_some() {
            // Its buttons stay where they are while they are used.
            return self.corner.small;
        }
        let w = self.doc.current();
        let active = self.active.as_ref().and_then(|id| w.session(id)).filter(|s| !w.is_hidden(s));
        let Some(s) = active else { return false };
        let map = if self.has_map() { map_height(ctx) + space::XS } else { 0.0 };
        let load = if self.settings.blocks.load.show_load { icon::HIT + space::XS } else { 0.0 };
        let height = map + icon::HIT + load + 2.0 * (MARGIN + border::NORMAL);
        let window = ctx.content_rect().shrink(bar::EDGE);
        let panel = Align2::RIGHT_BOTTOM.align_size_within_rect(vec2(PANEL, height), window);
        let r = self.heading().rect_to_screen(s.rect);
        let r = Rect::from_min_size(pos2(r.x as f32, r.y as f32), vec2(r.w as f32, r.h as f32));
        r.intersects(panel)
    }

    /// Left edge of what a view must leave free in the corner. The row is beside the toolbar, where no view
    /// reaches. A panel that has shrunk for the terminal in use comes back once that one is out of its way.
    pub(super) fn corner_edge(&self, ctx: &Context) -> Option<f32> {
        if !compact(ctx) {
            return Some(ctx.content_rect().right() - bar::EDGE - PANEL);
        }
        let open = self.corner.open && self.has_map();
        open.then(|| area(ctx, "minimap", Align2::RIGHT_BOTTOM).map(|r| r.left())).flatten()
    }

    /// Shows or hides the minimap for good, or for a moment above the row.
    pub(in crate::app) fn toggle_minimap(&mut self) {
        let on = self.settings.show_minimap;
        if self.corner.small {
            self.corner.open = !on || !self.corner.open;
            if on {
                return;
            }
        }
        self.settings.show_minimap = !on;
        self.save_settings();
    }

    fn row_width(&self) -> f32 {
        let map = if self.has_map() { icon::HIT + space::XS } else { 0.0 };
        let load = if self.settings.blocks.load.show_load { space::XS + monitor::ONE } else { 0.0 };
        map + 3.0 * (icon::HIT + space::XS) + ZOOM + load
    }

    fn map_button(&mut self, ui: &mut Ui) {
        if !self.has_map() {
            return;
        }
        let tip = self.tip(Action::Minimap);
        if Button::icon(Icon::Map, &tip).on(self.corner.open).show(ui).clicked() {
            self.corner.open = !self.corner.open;
            ui.ctx().request_repaint();
        }
    }

    fn zoom_buttons(&mut self, ui: &mut Ui) {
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
        let pressed = pointer.is_some() && self.corner.hold.is_none();
        let map = self.corner.hold.unwrap_or(fitted);
        self.corner.hold = pointer.map(|_| map);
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
        let over = r.hover_pos();
        let mut near: Option<(f32, String)> = None;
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
            // Blocks can be too small to aim at.
            let away = over.map(|at| place(s.rect).distance_to_pos(at)).filter(|d| *d <= space::XS);
            if let Some(d) = away.filter(|d| near.as_ref().is_none_or(|n| *d <= n.0)) {
                near = Some((d, s.id.clone()));
            }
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
        if let Some((_, id)) = near {
            self.peek_at(&id);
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
