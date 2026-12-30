//! Marks at the window edge for sessions out of view.

use eframe::egui::{self, Align2, Area, Context, Id, Order, Rect, Sense, StrokeKind, Vec2, pos2, vec2};

use crate::app::App;
use crate::app::status::Attention;
use crate::app::widgets::line;
use crate::icons;
use crate::theme::{self, border, icon, radius, size};

impl App {
    /// Chips at the window edge pointing to alerting terminals outside the view.
    pub(super) fn offscreen_marks(&mut self, ctx: &Context, queue: &[Attention]) {
        let (camera, w) = (self.doc.current().camera, self.doc.current());
        let view = camera.visible(self.view.w, self.view.h);
        let frame =
            Rect::from_min_max(pos2(34.0, 82.0), pos2(self.view.w as f32 - 34.0, self.view.h as f32 - 82.0));
        if !frame.is_positive() {
            return;
        }
        // Nearby marks merge; the most urgent one names the chip.
        let mut chips: Vec<(egui::Pos2, f32, &Attention, usize)> = Vec::new();
        for a in queue.iter().filter(|a| a.workspace == self.doc.active && a.status.alerting()) {
            let Some(s) = w.session(&a.id) else { continue };
            let r = match s.group.as_deref().and_then(|g| w.group(g)).filter(|g| g.collapsed) {
                Some(g) => g.shown(),
                None => s.rect,
            };
            if r.intersects(&view) {
                continue;
            }
            let c = camera.to_screen(r.center());
            let mid = frame.center();
            let d = vec2(c.x as f32, c.y as f32) - mid.to_vec2();
            let k = (frame.width() / 2.0 / d.x.abs().max(0.01))
                .min(frame.height() / 2.0 / d.y.abs().max(0.01))
                .min(1.0);
            let at = mid + d * k;
            match chips.iter_mut().find(|c| c.0.distance(at) < 46.0) {
                Some(c) => c.3 += 1,
                None => chips.push((at, d.angle(), a, 1)),
            }
        }
        let mut go = None;
        for (i, (at, angle, a, n)) in chips.into_iter().enumerate() {
            Area::new(Id::unique(("offscreen", i)))
                .fixed_pos(at)
                .pivot(Align2::CENTER_CENTER)
                .order(Order::Middle)
                .fade_in(false)
                .show(ctx, |ui| {
                    let width = if n > 1 { 62.0 } else { 48.0 };
                    let (rect, r) = ui.allocate_exact_size(vec2(width, icon::HIT), Sense::click());
                    let color = a.status.kind.color();
                    let p = ui.painter();
                    let line = line(ctx, border::STATE, color);
                    p.rect(
                        rect,
                        radius::PANEL,
                        if r.hovered() { theme::HOVER } else { theme::RAISED },
                        line,
                        StrokeKind::Inside,
                    );
                    icons::draw(
                        p,
                        a.status.kind.icon(),
                        Rect::from_center_size(
                            pos2(rect.left() + 15.0, rect.center().y),
                            Vec2::splat(icon::TEXT),
                        ),
                        color,
                    );
                    if n > 1 {
                        p.text(
                            pos2(rect.left() + 31.0, rect.center().y),
                            Align2::CENTER_CENTER,
                            n,
                            theme::semibold(size::SMALL),
                            theme::TEXT,
                        );
                    }
                    let c = pos2(rect.right() - 14.0, rect.center().y);
                    let dir = Vec2::angled(angle);
                    let side = dir.rot90();
                    p.line_segment([c - dir * 6.0, c + dir * 5.0], line);
                    p.add(egui::Shape::line(
                        vec![c + dir + side * 4.0, c + dir * 5.0, c + dir - side * 4.0],
                        line,
                    ));
                    if r.on_hover_text(format!("{}: {}", a.name, a.status.describe())).clicked() {
                        go = Some(a.id.clone());
                    }
                });
        }
        if let Some(id) = go {
            self.focus_session(&id);
        }
    }
}
