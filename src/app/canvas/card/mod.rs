//! Terminal frames: level of detail, border, signs of selection and keyboard, and overview card.

mod action;
mod content;
mod header;
mod overview;
mod preview;
mod rename;

use std::collections::HashSet;
use std::time::Duration;

use eframe::egui::{CornerRadius, Painter, Pos2, Rect, Sense, Shape, StrokeKind, Ui, pos2, vec2};

use super::input::{Gesture, Hit};
use crate::app::status::Status;
use crate::app::widgets::line;
use crate::app::{App, HEADER, Live, PAD};
use crate::geometry::{Card, Detail, detail};
use crate::git::RepoInfo;
use crate::git::conflicts::{self, Level};
use crate::model::Session;
use crate::terminal::NEVER;
use crate::theme::{self, border, motion, radius};
pub(super) use action::Pressed;
use preview::PACE;
pub(super) use preview::Previews;
pub(super) use rename::Rename;

/// Between redraws of a terminal that can be read and is not in use, in milliseconds.
pub(super) const CADENCE: u32 = 33;
/// Corners around a selected card: length of a side, distance to the card, and to its inside when the next
/// card is too near.
const CORNER: f32 = 14.0;
const OUTSIDE: f32 = 5.0;
const WITHIN: f32 = 4.0;
/// Time and distance between the two presses of a double click, as on the rest of the canvas, in `input`.
const DOUBLE_CLICK: Duration = Duration::from_millis(400);
const SAME_PLACE: f32 = 5.0;
/// Under this zoom two cards side by side leave less than 12 points between them.
const NEAR: f32 = 0.5;

/// What is under the header of a card, inside its border.
fn body(r: Rect, header: f32) -> Rect {
    Rect::from_min_max(pos2(r.left(), r.top() + header), r.max).shrink(1.0)
}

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
        self.flight.is_some() || (!awaited && self.camera_flying()) || gesture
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
        let zoom = self.heading().zoom;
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

    pub(super) fn content_origin(&self, s: &Session) -> Pos2 {
        let r = self.screen_rect(s.rect);
        let ppp = self.ctx.pixels_per_point();
        let z = self.zoom();
        let snap = |v: f32| (v * ppp).round() / ppp;
        pos2(snap(r.left() + PAD as f32 * z), snap(r.top() + (HEADER + PAD) as f32 * z))
    }

    /// Compares the working trees of the running agents.
    pub(super) fn find_conflicts(&mut self) {
        let agents = self.doc.workspaces.iter().flat_map(|w| &w.sessions).filter(|s| s.kind.is_claude());
        let agents = agents.map(|s| conflicts::Session {
            id: s.id.clone(),
            running: self.live.get(&s.id).is_some_and(Live::running),
            editing: false,
            place: s.cwd.as_ref().and_then(|d| self.git.place(d)),
        });
        let agents = agents.collect();
        self.canvas.conflicts.update(agents, &HashSet::new());
    }

    /// Project, unless the card has its name, and repository.
    fn place(&self, s: &Session) -> (Option<String>, Option<RepoInfo>) {
        (s.project().filter(|p| *p != s.name), s.cwd.as_ref().and_then(|d| self.git.get(d)))
    }

    /// Whether another agent works in the same tree. Separate trees of one repository need no warning.
    fn in_conflict(&self, id: &str) -> bool {
        self.canvas
            .conflicts
            .all()
            .iter()
            .any(|c| c.level >= Level::SameTree && c.sessions.ids().contains(&id))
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
        let reduced = self.reduced_motion();
        if let Some(l) = self.live.get_mut(&s.id) {
            let before = l.detail.replace(level);
            if (before, level) == (Some(Detail::Preview), Detail::Interactive) && !reduced {
                self.canvas.previews.leave(l.run);
            }
            if let Some(t) = &l.term {
                t.set_cadence(match level {
                    Detail::Interactive if active => 4,
                    Detail::Interactive => CADENCE,
                    Detail::Preview => PACE.as_millis() as u32,
                    Detail::Overview => NEVER,
                });
            }
        }
        let owner = active && self.keyboard_target(ui.ctx()).is_some();
        let radius = radius::zoomed(radius::PANEL, z);
        p.rect_filled(r, radius, theme::TERMINAL);
        let card = header::Card { status, now, hovered, owner, conflict: self.in_conflict(&s.id) };
        match level {
            Detail::Overview => self.paint_overview(ui, p, s, r, &card),
            _ => {
                let h = self.header_height(level).min(r.height());
                self.paint_header(ui, p, s, r, h, &card);
                self.paint_content(ui, p, area, s, r, h, level, status, active);
            }
        }
        if level == Detail::Preview && hovered {
            self.paint_action(ui, s, r, status);
        }
        if level != Detail::Interactive
            && let Some(l) = self.live.get_mut(&s.id)
        {
            l.mesh.clear();
        }
        self.paint_border(ui, p, s, r, radius, status, level, hovered);
        // A terminal that is selected only because the user types in it needs no other sign.
        if selected && (self.selection.len() > 1 || !owner) {
            paint_corners(p, if z < NEAR { r.shrink(WITHIN) } else { r.expand(OUTSIDE) });
        }
        if owner {
            paint_rail(p, r, radius, PAD as f32 * z);
        }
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
        level: Detail,
        hovered: bool,
    ) {
        let strong = status.strong() || (level != Detail::Overview && status.alerting());
        let (width, color) = if strong {
            (border::STATE, status.color())
        } else if status.alerting() {
            (border::NORMAL, status.color())
        } else if status.needs_attention() {
            (border::NORMAL, theme::alpha(status.color(), 0.5))
        } else if hovered {
            (border::NORMAL, theme::BORDER_HOVER)
        } else {
            (border::NORMAL, theme::BORDER)
        };
        p.rect_stroke(r, radius, line(p.ctx(), width, color), StrokeKind::Inside);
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
}

/// Explains a part of a card while the pointer is on this card and not on one above it.
fn tip(
    ui: &Ui,
    p: &Painter,
    s: &Session,
    hovered: bool,
    on: Rect,
    what: &str,
    words: impl FnOnce() -> String,
) {
    if hovered {
        let on = on.intersect(p.clip_rect());
        ui.interact(on, ui.scope_id().with((what, &s.id)), Sense::hover()).on_hover_text(words());
    }
}

/// The sign of a selected card.
fn paint_corners(p: &Painter, r: Rect) {
    let stroke = line(p.ctx(), border::STATE, theme::SELECTED);
    let r = r.shrink(stroke.width / 2.0);
    let side = CORNER.min(r.width() / 3.0).min(r.height() / 3.0);
    for (at, x, y) in [
        (r.left_top(), side, side),
        (r.right_top(), -side, side),
        (r.right_bottom(), -side, -side),
        (r.left_bottom(), side, -side),
    ] {
        p.add(Shape::line(vec![at + vec2(x, 0.0), at, at + vec2(0.0, y)], stroke));
    }
}

/// The sign of the terminal that has the keyboard, over the left side of any border. The text of the
/// terminal starts `margin` points from the edge: when that is little, the rail reaches out of the card.
fn paint_rail(p: &Painter, r: Rect, radius: f32, margin: f32) {
    let ppp = p.pixels_per_point();
    let width = border::whole(border::OWNER, ppp);
    let right = r.left() + (((margin - 1.0) * ppp).floor() / ppp).min(width);
    let rail = Rect::from_x_y_ranges(right - width..=right, r.y_range());
    p.rect_filled(rail, CornerRadius { ne: 0, se: 0, ..radius.into() }, theme::OWNER);
}
