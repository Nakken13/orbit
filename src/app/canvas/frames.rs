//! Group frames, and what a gesture draws over the canvas.

use eframe::egui::{Align2, Painter, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};

use super::input::Gesture;
use crate::app::App;
use crate::app::status::Kind as StatusKind;
use crate::app::widgets::{measure, quantize, text};
use crate::geometry::{Guide, point};
use crate::icons;
use crate::model::{self, GROUP_TITLE, Session};
use crate::theme;

impl App {
    pub(super) fn group_title_rect(&self, g: &model::Group) -> Rect {
        let r = self.screen_rect(g.shown());
        let h = if g.collapsed { r.height() } else { GROUP_TITLE as f32 * self.zoom() };
        if h < 22.0 {
            // Too small to hold text: the title sits on top of the frame instead.
            return Rect::from_min_max(pos2(r.left(), r.top() - 22.0), pos2(r.right(), r.top()));
        }
        Rect::from_min_size(r.min, vec2(r.width(), h))
    }

    pub(super) fn paint_group(&self, p: &Painter, area: Rect, g: &model::Group, now: u64) {
        let r = self.screen_rect(g.shown());
        if !r.expand(24.0).intersects(area) {
            return;
        }
        let z = self.zoom();
        let accent =
            g.accent.map_or(theme::SECONDARY, |a| theme::ACCENTS[usize::from(a) % theme::ACCENTS.len()]);
        let selected = self.selected_group.as_ref() == Some(&g.id);
        let radius = (12.0 * z).clamp(4.0, 12.0);
        p.rect_filled(r, radius, theme::alpha(accent, if g.collapsed { 0.10 } else { 0.05 }));
        let line = if selected {
            Stroke::new(1.5, theme::FOCUS)
        } else {
            Stroke::new(1.0, theme::alpha(accent, 0.45))
        };
        p.rect_stroke(r, radius, line, StrokeKind::Inside);
        let title = self.group_title_rect(g);
        let font = theme::semibold(quantize((14.0 * z).clamp(11.0, 20.0)));
        let y = if g.collapsed { title.top() + title.height() * 0.32 } else { title.center().y };
        let x = r.left() + (14.0 * z).clamp(6.0, 14.0);
        let w = self.doc.current();
        let members: Vec<&Session> = w.members(&g.id).collect();
        let mut counts: Vec<(StatusKind, usize)> = Vec::new();
        for s in &members {
            let k = self.status(s).kind;
            if k.priority().is_some() || k == StatusKind::Working {
                match counts.iter_mut().find(|c| c.0 == k) {
                    Some(c) => c.1 += 1,
                    None => counts.push((k, 1)),
                }
            }
        }
        counts.sort_by_key(|c| c.0.priority().unwrap_or(9));
        let used = text(p, pos2(x, y), &g.name, font, theme::TEXT, r.width() * 0.6 - 10.0);
        let small = theme::ui_font(quantize((12.0 * z).clamp(10.0, 14.0)));
        let count = format!("{} terminal{}", members.len(), if members.len() == 1 { "" } else { "s" });
        let mut left = if g.collapsed {
            x
        } else {
            let at = x + used + 10.0;
            at + text(p, pos2(at, y), &count, small.clone(), theme::MUTED, r.right() - at - 8.0) + 12.0
        };
        let y = if g.collapsed { title.top() + title.height() * 0.7 } else { y };
        let _ = now;
        for (k, n) in counts {
            let label = n.to_string();
            let width = 16.0 + measure(p, &label, small.clone());
            if left + width > r.right() - 8.0 {
                break;
            }
            icons::draw(
                p,
                k.icon(),
                Rect::from_center_size(pos2(left + 6.0, y), Vec2::splat(12.0)),
                k.color(),
            );
            left += 15.0;
            left += text(p, pos2(left, y), &label, small.clone(), k.color(), 40.0) + 10.0;
        }
        if g.collapsed && left < x + 1.0 {
            text(p, pos2(x, y), &count, small, theme::MUTED, r.width() - 24.0);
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
                            2.0,
                            theme::alpha(theme::FOCUS, 0.10),
                            Stroke::new(1.0, theme::FOCUS),
                            StrokeKind::Inside,
                        );
                    }
                }
            }
            Gesture::Move(mv) => {
                let line = Stroke::new(1.0, theme::alpha(theme::FINISHED, 0.8));
                for g in &mv.guides {
                    match g {
                        Guide::Vertical(x) => {
                            p.vline(camera.to_screen(point(*x, 0.0)).x as f32, area.y_range(), line);
                        }
                        Guide::Horizontal(y) => {
                            p.hline(area.x_range(), camera.to_screen(point(0.0, *y)).y as f32, line);
                        }
                    }
                }
            }
            Gesture::Resize { id, .. } => {
                if let Some(s) = self.doc.current().session(id) {
                    let g = self.grid_for(&s.rect);
                    let r = self.screen_rect(s.rect);
                    let at = r.center();
                    let box_ = Rect::from_center_size(at, vec2(96.0, 30.0));
                    p.rect(
                        box_,
                        6.0,
                        theme::RAISED,
                        Stroke::new(1.0, theme::BORDER_HOVER),
                        StrokeKind::Inside,
                    );
                    p.text(
                        at,
                        Align2::CENTER_CENTER,
                        format!("{} × {}", g.cols, g.rows),
                        theme::ui_font(13.0),
                        theme::TEXT,
                    );
                }
            }
            _ => {}
        }
    }
}
