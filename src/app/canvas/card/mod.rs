//! Terminal frames: level of detail, border and overview card.

mod content;
mod header;

use std::collections::HashMap;
use std::path::PathBuf;

use eframe::egui::{self, Color32, Painter, Pos2, Rect, StrokeKind, Ui, Vec2, pos2};

use super::input::{Gesture, Hit};
use crate::app::status::{Kind as StatusKind, Status, elapsed};
use crate::app::widgets::{line, state_label, text};
use crate::app::{App, HEADER, Live, PAD};
use crate::geometry::{Card, Detail, detail};
use crate::icons;
use crate::model::Session;
use crate::terminal::NEVER;
use crate::theme::{self, border, motion, radius, size, space};

impl App {
    pub(super) fn detail_of(&self, id: &str) -> Detail {
        let drawn = self.detail_drawn(id);
        drawn.or_else(|| self.doc.current().session(id).map(|s| self.level(s))).unwrap_or(Detail::Overview)
    }

    /// Whether a card keeps its level, however small it gets: until the camera and the pointer have
    /// finished, so that it changes once.
    fn holds_level(&self, s: &Session) -> bool {
        // A terminal about to get the keyboard does not wait for the camera to settle: keys may
        // already be coming.
        let awaited =
            self.active.as_ref() == Some(&s.id) && self.detail_drawn(&s.id) < Some(Detail::Interactive);
        let gesture = !matches!(self.canvas.gesture, Gesture::None);
        self.flight.is_some() || self.zoom_goal.is_some() || (!awaited && self.camera_flying()) || gesture
    }

    fn detail_drawn(&self, id: &str) -> Option<Detail> {
        self.live.get(id).and_then(|l| l.detail)
    }

    fn level(&self, s: &Session) -> Detail {
        let previous = self.detail_drawn(&s.id);
        if let Some(level) = previous.filter(|_| self.holds_level(s)) {
            return level;
        }
        // A card that comes into view during a flight is drawn as it will be at the end.
        let goal = self.flight.as_ref().map(|f| f.to.zoom).or(self.zoom_goal.map(|g| g.1));
        let zoom = goal.unwrap_or(self.doc.current().camera.zoom);
        // New, typed in, or where the camera has just gone. Not a preview that was only clicked, so
        // that a second click still focuses it.
        let active = self.active.as_ref();
        let in_use = active == Some(&s.id)
            && (matches!(previous, None | Some(Detail::Interactive)) || self.camera_flying());
        let card = Card {
            w: s.rect.w * zoom,
            h: s.rect.h * zoom,
            cell: f64::from(self.cell.y) * zoom,
            scale: self.ctx.pixels_per_point().into(),
            in_use,
        };
        // A card that comes into view follows the others: inside the margin of a limit, cards of the
        // same size would look different. The active terminal has a limit of its own.
        let others = || {
            let others = self.doc.current().sessions.iter().filter(|o| active != Some(&o.id));
            others.filter_map(|o| self.detail_drawn(&o.id)).max()
        };
        detail(card, self.settings.blocks.readable.pixels(), previous.or_else(others))
    }

    pub(super) fn header_height(&self, d: Detail) -> f32 {
        match d {
            // Its text has a smallest size. There is an empty strip above the rows, which it may
            // use without its line touching them.
            Detail::Interactive => {
                let z = self.zoom();
                (HEADER as f32 * z).max(18.0).min((HEADER + PAD) as f32 * z - 1.0)
            }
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
        let level = self.level(s);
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
        let radius = radius::zoomed(radius::PANEL, z);
        p.rect_filled(r, radius, theme::TERMINAL);
        match level {
            Detail::Overview => self.paint_overview(p, s, r, status, now),
            _ => {
                let h = self.header_height(level).min(r.height());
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
        let (width, color) = if status.alerting() || status.kind == StatusKind::Failed {
            (border::STATE, status.kind.color())
        } else if status.needs_attention() {
            (border::NORMAL, theme::alpha(status.kind.color(), 0.5))
        } else if active {
            (border::STATE, theme::SELECTED)
        } else if hovered {
            (border::NORMAL, theme::BORDER_HOVER)
        } else {
            (border::NORMAL, theme::BORDER)
        };
        p.rect_stroke(r, radius, line(p.ctx(), width, color), StrokeKind::Inside);
        if selected && (self.selection.len() > 1 || status.needs_attention() || !active) {
            let ring = line(p.ctx(), border::STATE, theme::SELECTED);
            p.rect_stroke(r.expand(space::XS), radius + space::XS, ring, StrokeKind::Inside);
        }
        // One quiet pulse when something new needs attention, then only the steady border.
        let reduced = self.reduced_motion();
        if let Some(l) = self.live.get_mut(&s.id)
            && let Some(start) = l.pulse
        {
            let t = motion::progress(start.elapsed(), motion::PULSE, reduced);
            if t >= 1.0 || !status.alerting() {
                l.pulse = None;
            } else {
                let grow = 14.0 * (1.0 - (1.0 - t).powi(3));
                let color = theme::alpha(status.kind.color(), 0.6 * (1.0 - t));
                let ring = line(p.ctx(), border::STATE, color);
                p.rect_stroke(r.expand(grow), radius + grow, ring, StrokeKind::Middle);
                ui.ctx().request_repaint();
            }
        }
    }

    fn paint_overview(&self, p: &Painter, s: &Session, r: Rect, status: &Status, now: u64) {
        if status.needs_attention() {
            p.rect_filled(
                r.shrink(1.0),
                radius::CONTROL,
                theme::alpha(status.kind.color(), if status.alerting() { theme::TINT } else { 0.05 }),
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
        let title = size::between(r.width() * 0.075, size::CAPTION, size::TITLE);
        let small = size::between(title.points() * 0.82, size::CAPTION, size::BODY);
        let (height, side) = (title.points() * 1.5, small.points());
        let mut rows: Vec<(String, egui::FontId, Color32, bool)> =
            vec![(s.name.clone(), theme::semibold(title), theme::TEXT, false)];
        let time = status.age_ms(now).filter(|_| status.needs_attention()).map(elapsed);
        let font = theme::ui_font(small);
        let label = state_label(&p, status, time, &font, inner.width() - side - space::XS);
        rows.push((label.unwrap_or_else(|| status.kind.label().to_owned()), font, color, true));
        let project = match (s.project(), s.cwd.as_ref().and_then(|d| self.git.get(d))) {
            (Some(p), Some(g)) => Some(format!("{p} · {}", g.branch)),
            (p, _) => p,
        };
        if let Some(p) = project.filter(|p| *p != s.name) {
            rows.insert(1, (p, theme::ui_font(small), theme::SECONDARY, false));
        }
        while rows.len() > 2 && rows.len() as f32 * height > inner.height() {
            rows.remove(1);
        }
        if rows.len() as f32 * height > inner.height() + 6.0 {
            rows.remove(0);
        }
        let mut y = r.center().y - (rows.len() as f32 - 1.0) * height / 2.0;
        for (t, font, c, icon) in rows {
            let mut x = inner.left();
            if icon {
                icons::draw(
                    &p,
                    status.kind.icon(),
                    Rect::from_center_size(pos2(x + side / 2.0, y), Vec2::splat(side)),
                    color,
                );
                x += side + space::XS;
            }
            text(&p, pos2(x, y), &t, font, c, inner.right() - x);
            y += height;
        }
    }
}
