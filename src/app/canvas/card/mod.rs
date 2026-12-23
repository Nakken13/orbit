//! Terminal frames: level of detail, border and overview card.

mod content;
mod header;

use std::collections::HashMap;
use std::path::PathBuf;

use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2, pos2};

use super::input::Hit;
use crate::app::status::{Kind as StatusKind, Status, elapsed};
use crate::app::widgets::{quantize, text};
use crate::app::{App, HEADER, Live, PAD};
use crate::geometry::{self as geo, Detail, detail};
use crate::icons;
use crate::model::Session;
use crate::terminal::NEVER;
use crate::theme;

impl App {
    pub(super) fn detail_of(&self, id: &str) -> Detail {
        self.live.get(id).and_then(|l| l.detail).unwrap_or_else(|| {
            let z = self.doc.current().camera.zoom;
            let r = self.doc.current().session(id).map_or(geo::Rect::default(), |s| s.rect);
            detail(z, r.w * z, r.h * z, None)
        })
    }

    pub(super) fn header_height(&self, d: Detail) -> f32 {
        match d {
            Detail::Interactive => HEADER as f32 * self.zoom(),
            Detail::Preview => 26.0,
            Detail::Overview => f32::MAX,
        }
    }

    pub(super) fn content_origin(&self, s: &Session) -> Pos2 {
        let r = self.screen_rect(s.rect);
        let ppp = self.ctx.pixels_per_point();
        let z = self.zoom();
        let snap = |v: f32| (v * ppp).round() / ppp;
        pos2(snap(r.left() + PAD as f32 * z), snap(r.top() + (HEADER + PAD) as f32 * z))
    }

    /// Sessions whose agent shares a Git working tree with another running agent.
    pub(super) fn shared_worktrees(&self) -> HashMap<String, usize> {
        let mut by_tree: HashMap<PathBuf, Vec<String>> = HashMap::new();
        for s in self.doc.workspaces.iter().flat_map(|w| &w.sessions).filter(|s| s.kind.is_claude()) {
            if self.live.get(&s.id).is_some_and(Live::running)
                && let Some(info) = s.cwd.as_ref().and_then(|d| self.git.get(d))
            {
                by_tree.entry(info.worktree).or_default().push(s.id.clone());
            }
        }
        by_tree
            .into_values()
            .filter(|v| v.len() > 1)
            .flat_map(|v| {
                let n = v.len();
                v.into_iter().map(move |id| (id, n))
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_session(
        &mut self,
        ui: &mut Ui,
        p: &Painter,
        area: Rect,
        s: &Session,
        r: Rect,
        status: &Status,
        now: u64,
        shared: bool,
    ) {
        let z = self.zoom();
        let level = detail(
            z.into(),
            r.width().into(),
            r.height().into(),
            self.live.get(&s.id).and_then(|l| l.detail),
        );
        let active = self.active.as_ref() == Some(&s.id);
        let selected = self.selection.contains(&s.id);
        let pointer = ui.input(|i| i.pointer.latest_pos());
        let on_top =
            |p: Pos2| matches!(self.hit(p), Hit::Header(id) | Hit::Body(id) | Hit::Edge(id, _) if id == s.id);
        let hovered = pointer.is_some_and(|q| r.contains(q) && on_top(q))
            && ui.ctx().layer_id_at(pointer.unwrap()) == Some(ui.layer_id());
        if let Some(l) = self.live.get_mut(&s.id) {
            l.detail = Some(level);
            if let Some(t) = &l.term {
                t.set_cadence(match level {
                    Detail::Interactive if active => 4,
                    Detail::Interactive => 33,
                    Detail::Preview => 250,
                    Detail::Overview => NEVER,
                });
            }
        }
        let radius = (9.0 * z).clamp(3.0, 10.0);
        p.rect_filled(r, radius, theme::TERMINAL);
        match level {
            Detail::Overview => self.paint_overview(p, s, r, status, now),
            _ => {
                let h = self.header_height(level);
                self.paint_header(ui, p, s, r, h, status, now, hovered, active, shared);
                self.paint_content(ui, p, area, s, r, h, level, status, active);
            }
        }
        if level == Detail::Overview
            && let Some(l) = self.live.get_mut(&s.id)
        {
            l.mesh.clear();
        }
        self.paint_border(ui, p, s, r, radius, status, active, selected, hovered);
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_border(
        &mut self,
        ui: &Ui,
        p: &Painter,
        s: &Session,
        r: Rect,
        radius: f32,
        status: &Status,
        active: bool,
        selected: bool,
        hovered: bool,
    ) {
        let border = if status.alerting() || status.kind == StatusKind::Failed {
            Stroke::new(2.0, status.kind.color())
        } else if status.needs_attention() {
            Stroke::new(1.0, theme::alpha(status.kind.color(), 0.5))
        } else if active {
            Stroke::new(1.5, theme::FOCUS)
        } else if hovered {
            Stroke::new(1.0, theme::BORDER_HOVER)
        } else {
            Stroke::new(1.0, theme::BORDER)
        };
        p.rect_stroke(r, radius, border, StrokeKind::Inside);
        if selected && (self.selection.len() > 1 || status.needs_attention() || !active) {
            p.rect_stroke(r.expand(3.0), radius + 3.0, Stroke::new(1.5, theme::FOCUS), StrokeKind::Inside);
        }
        // One quiet pulse when something new needs attention, then only the steady border.
        if let Some(l) = self.live.get_mut(&s.id)
            && let Some(start) = l.pulse
        {
            let t = start.elapsed().as_secs_f32() / 0.9;
            if t >= 1.0 || !status.alerting() || self.settings.reduced_motion {
                l.pulse = None;
            } else {
                let grow = 14.0 * (1.0 - (1.0 - t).powi(3));
                let line = Stroke::new(2.0, theme::alpha(status.kind.color(), 0.6 * (1.0 - t)));
                p.rect_stroke(r.expand(grow), radius + grow, line, StrokeKind::Middle);
                ui.ctx().request_repaint();
            }
        }
    }

    fn paint_overview(&self, p: &Painter, s: &Session, r: Rect, status: &Status, now: u64) {
        if status.needs_attention() {
            p.rect_filled(
                r.shrink(1.0),
                4.0,
                theme::alpha(status.kind.color(), if status.alerting() { 0.12 } else { 0.05 }),
            );
        }
        let color = status.kind.color();
        let inner = r.shrink((r.width() * 0.06).clamp(3.0, 14.0));
        if r.width() < 64.0 || r.height() < 34.0 {
            let size = inner.width().min(inner.height()).clamp(6.0, 18.0);
            icons::draw(p, status.kind.icon(), Rect::from_center_size(r.center(), Vec2::splat(size)), color);
            return;
        }
        let p = p.with_clip_rect(r.intersect(p.clip_rect()));
        let title = quantize((r.width() * 0.075).clamp(11.0, 17.0));
        let small = quantize((title * 0.82).clamp(10.0, 13.0));
        let line = title * 1.5;
        let mut rows: Vec<(String, egui::FontId, Color32, bool)> =
            vec![(s.name.clone(), theme::semibold(title), theme::TEXT, false)];
        let mut label = status.kind.label().to_owned();
        if let Some(since) = status.since_ms.filter(|_| status.needs_attention()) {
            label = format!("{label}  {}", elapsed(now.saturating_sub(since)));
        }
        rows.push((label, theme::ui_font(small), color, true));
        let project = match (s.project(), s.cwd.as_ref().and_then(|d| self.git.get(d))) {
            (Some(p), Some(g)) => Some(format!("{p} · {}", g.branch)),
            (p, _) => p,
        };
        if let Some(p) = project.filter(|p| *p != s.name) {
            rows.insert(1, (p, theme::ui_font(small), theme::SECONDARY, false));
        }
        while rows.len() > 2 && rows.len() as f32 * line > inner.height() {
            rows.remove(1);
        }
        if rows.len() as f32 * line > inner.height() + 6.0 {
            rows.remove(0);
        }
        let mut y = r.center().y - (rows.len() as f32 - 1.0) * line / 2.0;
        for (t, font, c, icon) in rows {
            let mut x = inner.left();
            if icon {
                icons::draw(
                    &p,
                    status.kind.icon(),
                    Rect::from_center_size(pos2(x + small / 2.0, y), Vec2::splat(small)),
                    color,
                );
                x += small + 5.0;
            }
            text(&p, pos2(x, y), &t, font, c, inner.right() - x);
            y += line;
        }
    }
}
