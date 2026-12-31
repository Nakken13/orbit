//! Frames of groups and objects, and what a gesture draws over the canvas.

use std::collections::BTreeMap;

use eframe::egui::{Align2, FontId, Painter, Pos2, Rect, StrokeKind, Ui, Vec2, pos2, vec2};

use super::input::{Gesture, Hit};
use super::to_egui;
use crate::app::App;
use crate::app::objects::face;
use crate::app::status::{Kind as StatusKind, count};
use crate::app::widgets::{elided, line, put, sign, text, whole};
use crate::geometry::{self as geo, Camera, Guide, point};
use crate::model::{GROUP_TITLE, Group, Landing, Session, Workspace};
use crate::objects::Object;
use crate::theme::{self, border, icon, radius, size, space};

/// Half the length of the ends of a gap.
const GAP_END: f32 = 4.0;
/// Least size of a collapsed group on the screen: its name and number of terminals, then their states.
const COLLAPSED_MIN: Vec2 = vec2(168.0, 44.0);
const SIGN_HEIGHT: f32 = 30.0;
/// Most of the words of a sign, which has names of groups in it.
const SIGN_WIDTH: f32 = 320.0;

impl App {
    /// Whether a group is too small on the screen to be read in its place.
    fn is_enlarged(&self, g: &Group) -> bool {
        let size = self.screen_rect(g.shown()).size();
        g.collapsed && (size.x < COLLAPSED_MIN.x || size.y < COLLAPSED_MIN.y)
    }

    /// Collapsed groups that are drawn larger than their place, to be read from afar, and where. They are
    /// over their neighbours, but never over each other: one that has no room goes further down.
    pub(in crate::app) fn enlarged(&self) -> Vec<(&Group, Rect)> {
        let mut groups: Vec<_> = self.doc.current().groups.iter().filter(|g| self.is_enlarged(g)).collect();
        groups.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y).then(a.rect.x.total_cmp(&b.rect.x)));
        let mut placed: Vec<(&Group, Rect)> = Vec::new();
        for g in groups {
            let r = self.screen_rect(g.shown());
            let mut r = Rect::from_min_size(r.min, r.size().max(COLLAPSED_MIN));
            // Each step passes one of them for good, except where numbers are too large to be exact.
            for _ in 0..placed.len() {
                let touches = |(_, o): &&(&Group, Rect)| o.expand(space::XS / 2.0).intersects(r);
                let Some((_, other)) = placed.iter().find(touches) else { break };
                r = r.translate(vec2(0.0, other.bottom() + space::XS - r.top()));
            }
            placed.push((g, r));
        }
        placed
    }

    /// Those that are drawn in their place, back to front.
    pub(super) fn in_place(&self) -> impl DoubleEndedIterator<Item = &Group> {
        self.doc.current().groups.iter().filter(|g| !self.is_enlarged(g))
    }

    pub(super) fn group_title_rect(&self, g: &Group) -> Rect {
        self.group_title_in(g, self.doc.current().camera)
    }

    pub(super) fn group_title_in(&self, g: &Group, camera: Camera) -> Rect {
        let r = self.to_screen(camera)(g.shown());
        let h = if g.collapsed { r.height() } else { GROUP_TITLE as f32 * camera.zoom as f32 };
        if h < 22.0 {
            // Too small to hold text: the title sits on top of the frame instead.
            return Rect::from_min_max(pos2(r.left(), r.top() - 22.0), pos2(r.right(), r.top()));
        }
        Rect::from_min_size(r.min, vec2(r.width(), h))
    }

    pub(super) fn paint_groups<'a>(
        &self,
        p: &Painter,
        area: Rect,
        groups: impl IntoIterator<Item = (&'a Group, Rect)>,
    ) {
        let w = self.doc.current();
        for (g, r) in groups {
            if !r.expand(24.0).intersects(area) {
                continue;
            }
            self.paint_group(p, r, g);
            // Collapsed, it stands for its sessions.
            let out = |s: &Session| self.filtered_out(&self.status(s));
            if g.collapsed && self.filter.is_some() && w.members(&g.id).all(out) {
                p.rect_filled(r, radius::zoomed(radius::DIALOG, self.zoom()), theme::VEIL);
            }
        }
    }

    fn paint_group(&self, p: &Painter, r: Rect, g: &Group) {
        let z = self.zoom();
        let accent =
            g.accent.map_or(theme::SECONDARY, |a| theme::ACCENTS[usize::from(a) % theme::ACCENTS.len()]);
        let selected = self.selected_group.as_ref() == Some(&g.id);
        let radius = radius::zoomed(radius::DIALOG, z);
        if g.collapsed {
            if self.is_enlarged(g) {
                p.rect_filled(r, radius, theme::CANVAS);
            }
            p.rect_filled(r, radius, theme::alpha(accent, theme::COLLAPSED_TINT));
        } else if !g.clear {
            p.rect_filled(r, radius, theme::alpha(accent, theme::GROUP_TINT));
        }
        let edge = if selected {
            line(p.ctx(), border::STATE, theme::SELECTED)
        } else {
            line(p.ctx(), border::NORMAL, theme::alpha(accent, 0.45))
        };
        p.rect_stroke(r, radius, edge, StrokeKind::Inside);
        let font = theme::semibold(size::zoomed(size::STRONG, z));
        let small = theme::ui_font(size::zoomed(size::SMALL, z));
        let w = self.doc.current();
        let states = self.states_of(w, g);
        let holds = contents(w, g);
        if g.collapsed {
            let pad = (space::M * z).clamp(space::S, space::M);
            let (x, end) = (r.left() + pad, r.right() - pad);
            let [first, second] = [0.32, 0.7].map(|at| r.top() + r.height() * at);
            // The stronger tint leaves too little contrast for the muted color.
            let holds = whole(p, &holds, small.clone(), theme::SECONDARY);
            if states.is_empty() {
                text(p, pos2(x, first), &g.name, font, theme::TEXT, end - x);
                put(p, pos2(x, second), holds);
                return;
            }
            let at = end - holds.size().x;
            text(p, pos2(x, first), &g.name, font, theme::TEXT, at - space::S - x);
            put(p, pos2(at, first), holds);
            paint_states(p, pos2(x, second), &states, &small, end, true);
            return;
        }
        let y = self.group_title_rect(g).center().y;
        let x = r.left() + (space::M * z).clamp(space::XS, space::M);
        let used = text(p, pos2(x, y), &g.name, font, theme::TEXT, r.width() * 0.6 - space::S);
        let at = x + used + space::S;
        let used = text(p, pos2(at, y), &holds, small.clone(), theme::MUTED, r.right() - at - space::S);
        paint_states(p, pos2(at + used + space::M, y), &states, &small, r.right() - space::S, false);
    }

    /// States of its terminals that stand out, the most urgent one first.
    fn states_of(&self, w: &Workspace, g: &Group) -> Vec<(StatusKind, usize)> {
        let mut counts: Vec<(StatusKind, usize)> = Vec::new();
        for k in w.members(&g.id).map(|s| self.status(s).kind).filter(|k| k.stands_out()) {
            match counts.iter_mut().find(|c| c.0 == k) {
                Some(c) => c.1 += 1,
                None => counts.push((k, 1)),
            }
        }
        counts.sort_by_key(|c| c.0.priority().unwrap_or(9));
        counts
    }

    /// Which groups change if what moves is dropped here, each one with the frame that it gets.
    fn paint_landing(&self, p: &Painter, held: geo::Rect, landing: &Landing) {
        let w = self.doc.current();
        let edge = line(p.ctx(), border::STATE, theme::SELECTED);
        let round = radius::zoomed(radius::DIALOG, self.zoom());
        for g in &w.groups {
            let grown = landing.frames.iter().find(|(id, _)| *id == g.id).map(|(_, r)| *r);
            let joined = landing.changes.iter().any(|(_, to)| to.as_ref() == Some(&g.id));
            if joined || grown.is_some() {
                p.rect_stroke(self.screen_rect(grown.unwrap_or(g.rect)), round, edge, StrokeKind::Inside);
            }
        }
        let name = |id: &str| w.group(id).map(|g| g.name.as_str());
        let mut changes: BTreeMap<(bool, &str), usize> = BTreeMap::new();
        for (id, to) in &landing.changes {
            let (leaves, group) = match to {
                Some(to) => (false, Some(to.as_str())),
                None => (true, w.item(id).and_then(|i| i.group())),
            };
            if let Some(group) = group.and_then(name) {
                *changes.entry((leaves, group)).or_default() += 1;
            }
        }
        if changes.is_empty() {
            return;
        }
        let words = changes.into_iter().map(|((leaves, group), n)| match (leaves, n) {
            (false, 1) => format!("Joins {group}"),
            (true, 1) => format!("Leaves {group}"),
            (false, n) => format!("{n} join {group}"),
            (true, n) => format!("{n} leave {group}"),
        });
        let words = words.collect::<Vec<_>>().join(", ");
        let words = elided(p, &words, theme::ui_font(size::BODY), theme::TEXT, SIGN_WIDTH);
        let size = vec2(words.size().x + 2.0 * space::M, SIGN_HEIGHT);
        // Above what moves, or as near to that as the bars allow.
        let r = self.screen_rect(held);
        let free = to_egui(self.free_area());
        let least = free.min + size / 2.0;
        let middle = pos2(r.center().x, r.top() - space::S - size.y / 2.0);
        let middle = middle.clamp(least, (free.max - size / 2.0).max(least));
        let sign = Rect::from_center_size(middle, size);
        let edge = line(p.ctx(), border::NORMAL, theme::BORDER_HOVER);
        p.rect(sign, radius::CONTROL, theme::RAISED, edge, StrokeKind::Inside);
        put(p, pos2(sign.left() + space::M, middle.y), words);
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

/// What a group holds, in words.
pub(in crate::app) fn contents(w: &Workspace, g: &Group) -> String {
    let objects = w.objects.iter().filter(|o| o.group.as_ref() == Some(&g.id)).count();
    match (w.members(&g.id).count(), objects) {
        (0, 0) => "Empty".into(),
        (n, 0) => count(n, "terminal"),
        (0, n) => count(n, "object"),
        (n, m) => format!("{}, {}", count(n, "terminal"), count(m, "object")),
    }
}

/// Signs of states with their numbers, as many as there is room for before `end`. The first one is the most
/// urgent, and may be in words.
fn paint_states(p: &Painter, at: Pos2, states: &[(StatusKind, usize)], font: &FontId, end: f32, words: bool) {
    let mut left = at.x;
    for (i, (k, n)) in states.iter().enumerate() {
        let label = if words && i == 0 { k.count(*n) } else { n.to_string() };
        let label = whole(p, &label, font.clone(), k.color());
        let width = icon::TEXT + space::XS + label.size().x;
        if left + width > end {
            break;
        }
        sign(p, pos2(left, at.y), k.icon(), k.color());
        put(p, pos2(left + icon::TEXT + space::XS, at.y), label);
        left += width + space::S;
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
