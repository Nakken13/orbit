//! Frames of groups and objects, and what a gesture draws over the canvas.

use eframe::egui::{Align2, Painter, Pos2, Rect, StrokeKind, Ui, Vec2, pos2, vec2};

use super::input::{Gesture, Hit};
use crate::app::App;
use crate::app::objects::face;
use crate::app::status::{Kind as StatusKind, count};
use crate::app::widgets::{line, measure, put, text, whole};
use crate::geometry::{Camera, Guide, point};
use crate::icons;
use crate::model::{self, GROUP_TITLE, Session};
use crate::objects::Object;
use crate::theme::{self, border, icon, radius, size, space};

/// Half the length of the ends of a gap.
const GAP_END: f32 = 4.0;

impl App {
    pub(super) fn group_title_rect(&self, g: &model::Group) -> Rect {
        self.group_title_in(g, self.doc.current().camera)
    }

    pub(super) fn group_title_in(&self, g: &model::Group, camera: Camera) -> Rect {
        let r = self.to_screen(camera)(g.shown());
        let h = if g.collapsed { r.height() } else { GROUP_TITLE as f32 * camera.zoom as f32 };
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
        let radius = radius::zoomed(radius::DIALOG, z);
        p.rect_filled(
            r,
            radius,
            theme::alpha(accent, if g.collapsed { theme::COLLAPSED_TINT } else { theme::GROUP_TINT }),
        );
        let edge = if selected {
            line(p.ctx(), border::STATE, theme::SELECTED)
        } else {
            line(p.ctx(), border::NORMAL, theme::alpha(accent, 0.45))
        };
        p.rect_stroke(r, radius, edge, StrokeKind::Inside);
        let title = self.group_title_rect(g);
        let font = theme::semibold(size::zoomed(size::STRONG, z));
        let y = if g.collapsed { title.top() + title.height() * 0.32 } else { title.center().y };
        let x = r.left() + (space::M * z).clamp(space::XS, space::M);
        let w = self.doc.current();
        let members: Vec<&Session> = w.members(&g.id).collect();
        let mut counts: Vec<(StatusKind, usize)> = Vec::new();
        for s in &members {
            let k = self.status(s).kind;
            if k.stands_out() {
                match counts.iter_mut().find(|c| c.0 == k) {
                    Some(c) => c.1 += 1,
                    None => counts.push((k, 1)),
                }
            }
        }
        counts.sort_by_key(|c| c.0.priority().unwrap_or(9));
        let used = text(p, pos2(x, y), &g.name, font, theme::TEXT, r.width() * 0.6 - space::S);
        let small = theme::ui_font(size::zoomed(size::SMALL, z));
        let objects = w.objects.iter().filter(|o| o.group.as_ref() == Some(&g.id)).count();
        let count = match (members.len(), objects) {
            (n, 0) => count(n, "terminal"),
            (0, n) => count(n, "object"),
            (n, m) => format!("{}, {}", count(n, "terminal"), count(m, "object")),
        };
        let mut left = if g.collapsed {
            x
        } else {
            let at = x + used + space::S;
            at + text(p, pos2(at, y), &count, small.clone(), theme::MUTED, r.right() - at - space::S)
                + space::M
        };
        let y = if g.collapsed { title.top() + title.height() * 0.7 } else { y };
        let _ = now;
        for (k, n) in counts {
            let label = n.to_string();
            let width = icon::TEXT + space::XS + measure(p, &label, small.clone());
            if left + width > r.right() - space::S {
                break;
            }
            icons::draw(
                p,
                k.icon(),
                Rect::from_center_size(pos2(left + icon::TEXT / 2.0, y), Vec2::splat(icon::TEXT)),
                k.color(),
            );
            left += icon::TEXT + space::XS;
            left += text(p, pos2(left, y), &label, small.clone(), k.color(), 40.0) + space::S;
        }
        if g.collapsed && left < x + 1.0 {
            // The stronger tint of a collapsed group leaves too little contrast for the muted color.
            text(p, pos2(x, y), &count, small, theme::SECONDARY, r.width() - 2.0 * space::M);
        }
    }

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
                    let box_ = Rect::from_center_size(at, vec2(96.0, 30.0));
                    p.rect(
                        box_,
                        radius::CONTROL,
                        theme::RAISED,
                        line(p.ctx(), border::NORMAL, theme::BORDER_HOVER),
                        StrokeKind::Inside,
                    );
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
