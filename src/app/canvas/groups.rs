//! Groups on the canvas: where they are drawn, their title and states, and what a drop would change.

use std::collections::BTreeMap;

use eframe::egui::{FontId, Painter, Pos2, Rect, StrokeKind, Vec2, pos2, vec2};

use super::frames::{SIGN_HEIGHT, sign_box};
use super::to_egui;
use crate::app::App;
use crate::app::status::{Kind as StatusKind, contents};
use crate::app::widgets::{elided, line, put, sign, text, whole};
use crate::geometry::{self as geo, Camera};
use crate::model::{COLLAPSED, GROUP_TITLE, Group, Landing, Session, Workspace};
use crate::theme::{self, border, icon, radius, size, space};

/// Least size of a collapsed group on the screen: its name and number of terminals, then their states.
const COLLAPSED_MIN: Vec2 = vec2(168.0, 44.0);
/// Most of the words of a sign, which has names of groups in it.
const SIGN_WIDTH: f32 = 320.0;

impl App {
    /// Whether a group is too small on the screen to be read in its place.
    fn is_enlarged(&self, g: &Group) -> bool {
        let z = self.zoom();
        g.collapsed && (COLLAPSED.0 as f32 * z < COLLAPSED_MIN.x || COLLAPSED.1 as f32 * z < COLLAPSED_MIN.y)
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
            let filtered = self.filter.is_some() && w.members(&g.id).all(out);
            let outside = w.members(&g.id).all(|s| self.outside_focus(&s.id));
            if g.collapsed && (filtered || outside) {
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
    pub(super) fn paint_landing(&self, p: &Painter, held: geo::Rect, landing: &Landing) {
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
        let sign = sign_box(p, middle, size.x);
        put(p, pos2(sign.left() + space::M, middle.y), words);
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
