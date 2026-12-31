//! Marks at the window edge for sessions out of view.

use eframe::egui::{Align2, Area, Context, Id, Order, Pos2, Rect, Sense, StrokeKind, Vec2, pos2, vec2};

use super::{area, drawn};
use crate::app::App;
use crate::app::controls::fill;
use crate::app::status::Attention;
use crate::app::widgets::line;
use crate::icons;
use crate::theme::{self, bar, border, icon, radius, size, space};

/// Side of a mark.
const MARK: f32 = 22.0;
/// Width that reacts for several sessions, with their number.
const MERGED: f32 = icon::HIT + space::M;

/// Where the way from the middle to a point leaves `frame`, beside the panel in the corner.
pub(in crate::app) fn at_edge(frame: Rect, panel: Option<Rect>, to: Pos2) -> Pos2 {
    let way = to - frame.center();
    let reach = (frame.width() / 2.0 / way.x.abs().max(0.01))
        .min(frame.height() / 2.0 / way.y.abs().max(0.01))
        .min(1.0);
    let mut at = frame.center() + way * reach;
    if let Some(r) = panel.filter(|r| r.contains(at)) {
        // Along the edge that the mark is on.
        if frame.right() - at.x < frame.bottom() - at.y { at.y = r.top() } else { at.x = r.left() }
    }
    at
}

impl App {
    /// Marks at the window edge for terminals outside the view that need the user.
    pub(super) fn offscreen_marks(&mut self, ctx: &Context, queue: &[Attention]) {
        let (camera, w) = (self.doc.current().camera, self.doc.current());
        let view = camera.visible(self.view.w, self.view.h);
        let half = icon::HIT / 2.0;
        let bars = bar::EDGE + bar::HEIGHT + space::S + half;
        let launch = if self.launch.shown { bar::HEIGHT + space::M } else { 0.0 };
        let frame = Rect::from_min_max(
            pos2(half, bars + launch),
            pos2(self.view.w as f32 - half, self.view.h as f32 - bars),
        );
        if !frame.is_positive() {
            return;
        }
        // Centres of marks that would touch the panel in the corner.
        let panel = area(ctx, "minimap", Align2::RIGHT_BOTTOM);
        let clear = |r: Rect| r.expand2(vec2(MERGED / 2.0, half) + Vec2::splat(space::XS));
        let panel = panel.map(clear);
        // The toolbar, where it goes when the user types under it. Elsewhere no mark reaches it.
        let toolbar = drawn(ctx, "toolbar").map(clear);
        // Nearby marks merge; the most urgent one names the mark.
        let mut marks: Vec<(Pos2, &Attention, usize)> = Vec::new();
        let window = Rect::from_min_size(Pos2::ZERO, vec2(self.view.w as f32, self.view.h as f32));
        let boxes = self.enlarged();
        for a in queue.iter().filter(|a| a.workspace == self.doc.active && a.status.strong()) {
            let Some(s) = w.session(&a.id) else { continue };
            let r = match s.group.as_deref().and_then(|g| w.group(g)).filter(|g| g.collapsed) {
                Some(g) => g.shown(),
                None => s.rect,
            };
            let larger = boxes.iter().find(|(g, _)| s.group.as_ref() == Some(&g.id));
            if larger.map_or_else(|| r.intersects(&view), |(_, on_screen)| on_screen.intersects(window)) {
                continue;
            }
            let c = camera.to_screen(r.center());
            let mut at = at_edge(frame, panel, pos2(c.x as f32, c.y as f32));
            if let Some(r) = toolbar.filter(|r| r.contains(at)) {
                at.y = r.top();
            }
            match marks.iter_mut().find(|c| c.0.distance(at) < 46.0) {
                Some(c) => c.2 += 1,
                None => marks.push((at, a, 1)),
            }
        }
        let mut go = None;
        let mut pointed = None;
        for (i, (at, a, n)) in marks.into_iter().enumerate() {
            let width = if n > 1 { MERGED } else { icon::HIT };
            // A wide one stays in the view too, which may end at the inspector.
            let at = pos2(at.x.min(self.view.w as f32 - width / 2.0), at.y);
            Area::new(Id::unique(("offscreen", i)))
                .fixed_pos(at)
                .pivot(Align2::CENTER_CENTER)
                .order(Order::Middle)
                .fade_in(false)
                .show(ctx, |ui| {
                    let (rect, r) = ui.allocate_exact_size(vec2(width, icon::HIT), Sense::click());
                    let color = a.status.kind.color();
                    let p = ui.painter();
                    let line = line(ctx, border::NORMAL, color);
                    // Smaller than the area that reacts.
                    let sign = rect.shrink((icon::HIT - MARK) / 2.0);
                    p.rect(sign, radius::CONTROL, fill(ui, &r), line, StrokeKind::Inside);
                    let middle = pos2(sign.left() + MARK / 2.0, sign.center().y);
                    icons::draw(
                        p,
                        a.status.kind.icon(),
                        Rect::from_center_size(middle, Vec2::splat(icon::TEXT)),
                        color,
                    );
                    if n > 1 {
                        p.text(
                            pos2(sign.right() - space::S, sign.center().y),
                            Align2::CENTER_CENTER,
                            n,
                            theme::semibold(size::CAPTION),
                            theme::TEXT,
                        );
                    }
                    if r.contains_pointer() {
                        pointed = Some(a.id.clone());
                    }
                    let tip = || format!("{}: {}", a.name, a.status.describe());
                    // The panel says the same.
                    let r = if self.peeked().is_some() { r } else { r.on_hover_text(tip()) };
                    if r.clicked() {
                        go = Some(a.id.clone());
                    }
                });
        }
        if let Some(id) = pointed {
            self.peek_at(&id);
        }
        if let Some(id) = go {
            self.focus_session(&id);
        }
    }
}
