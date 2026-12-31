//! The result of an arrangement before it is applied, and marks for what it moved out of view.

use eframe::egui::{Align2, Color32, Event, Painter, Pos2, Rect, Sense, StrokeKind, Ui, Vec2, pos2, vec2};

use super::to_egui;
use crate::app::App;
use crate::app::chrome::area;
use crate::app::controls::fill;
use crate::app::edit::arrange::{How, Scope};
use crate::app::status::count;
use crate::app::widgets::{line, text};
use crate::geometry::{self as geo, bounds};
use crate::model::Item;
use crate::theme::{self, border, icon, radius, size, space};

#[derive(Default)]
pub(in crate::app) struct Arranging {
    /// The result to show: that of the entry under the pointer or with the keyboard, in this frame.
    offered: Option<(How, Scope)>,
    /// The one on the screen.
    drawn: Option<(How, Scope)>,
    /// Whether a key was used after the pointer.
    by_key: bool,
    /// What the last arrangement moved out of view, until it is seen or no longer selected.
    pub(in crate::app) away: Vec<String>,
}

/// A mark at the edge of the view.
struct Mark {
    at: Pos2,
    /// Of length one, to what is out of view.
    way: Vec2,
    /// How many things are there.
    n: usize,
}

impl App {
    /// Shows the entry under the pointer or the one with the keyboard, whichever was used last.
    pub(in crate::app) fn offer_arrangement(
        &mut self,
        pointed: Option<How>,
        focused: Option<How>,
        scope: &Scope,
    ) {
        let (pointer, key) = self.ctx.input(|i| {
            let key = |e: &Event| matches!(e, Event::Key { pressed: true, .. });
            (i.pointer.delta() != Vec2::ZERO || i.pointer.any_pressed(), i.events.iter().any(key))
        });
        let a = &mut self.canvas.arranging;
        a.by_key = key || (a.by_key && !pointer);
        let how = if a.by_key { focused.or(pointed) } else { pointed.or(focused) };
        a.offered = how.map(|how| (how, scope.clone()));
    }

    /// It is applied, so there is nothing left to show.
    pub(in crate::app) fn withdraw_arrangement(&mut self) {
        self.canvas.arranging.offered = None;
    }

    /// Asks for one more frame when what is offered is not what is on the screen. Called once all menus are
    /// drawn, which is after the canvas.
    pub(in crate::app) fn end_arranging(&mut self) {
        let a = &self.canvas.arranging;
        if a.offered != a.drawn {
            self.ctx.request_repaint();
        }
    }

    pub(super) fn paint_arranging(&mut self, ui: &Ui, p: &Painter, area: Rect) {
        let offered = self.canvas.arranging.offered.take();
        match &offered {
            Some((how, scope)) => self.paint_result(p, area, *how, scope),
            None if self.canvas.arranging.away.is_empty() => {}
            None => self.mark_away(ui, p),
        }
        self.canvas.arranging.drawn = offered;
    }

    fn paint_result(&self, p: &Painter, area: Rect, how: How, scope: &Scope) {
        let (new, now) = (self.result(how, scope), self.doc.current());
        // As after the click, which also shows everything.
        let all = (*scope == Scope::All).then(|| self.view_of_all(&new)).flatten();
        let camera = all.unwrap_or(now.camera);
        let to_screen = self.to_screen(camera);
        // Nothing stays where it is when all is arranged: what is there now would only confuse.
        p.rect_filled(area, 0.0, if *scope == Scope::All { theme::CANVAS } else { theme::VEIL });
        let edge = line(p.ctx(), border::NORMAL, theme::SELECTED);
        let mut away = Vec::new();
        let name = |left: Pos2, name: &str, width: f32| {
            text(p, left, name, theme::ui_font(size::SMALL), theme::SECONDARY, width - 2.0 * space::S);
        };
        let mut outline = |r: geo::Rect, round: f32, fill: Color32| {
            let r = to_screen(r);
            let seen = r.intersects(area);
            if seen {
                p.rect(r, radius::zoomed(round, camera.zoom as f32), fill, edge, StrokeKind::Inside);
            } else {
                away.push(r.center());
            }
            seen.then_some(r)
        };
        let mut titles = Vec::new();
        for g in &new.groups {
            let moves = now.group(&g.id).is_some_and(|old| old.rect != g.rect);
            if (moves || *scope == Scope::All) && outline(g.shown(), radius::DIALOG, theme::SURFACE).is_some()
            {
                titles.push((self.group_title_in(g, camera), &g.name));
            }
        }
        for i in new.shown_items() {
            let takes_part = match scope {
                Scope::All => true,
                Scope::Group(g) => i.group() == Some(g),
                Scope::Items(ids) => ids.iter().any(|id| id == i.id()),
            };
            // The rest of a group that moves as a whole.
            let moves = now.item(i.id()).is_some_and(|old| old.rect() != i.rect());
            if (takes_part || moves)
                && let Some(r) = outline(i.rect(), radius::PANEL, theme::RAISED)
                && let Item::Session(s) = &i
                && r.height() >= 2.0 * space::M
            {
                name(r.min + vec2(space::S, space::M), &s.name, r.width());
            }
        }
        // From afar they are above their group, where the frames of another one may be.
        for (title, words) in titles {
            name(title.left_center() + vec2(space::S, 0.0), words, title.width());
        }
        self.marks(&away).iter().for_each(|m| m.paint(p, theme::RAISED));
    }

    /// A click on one of them shows everything that is selected.
    fn mark_away(&mut self, ui: &Ui, p: &Painter) {
        let w = self.doc.current();
        let view = self.heading().visible(self.view.w, self.view.h);
        let group = self.selected_group.as_deref();
        let selected = |i: &Item<'_>| {
            self.selection.iter().any(|id| id == i.id()) || (group.is_some() && i.group() == group)
        };
        let chosen: Vec<_> = w.shown_items().filter(selected).collect();
        let area = bounds(chosen.iter().map(Item::rect));
        let hidden = |i: &&Item<'_>| {
            self.canvas.arranging.away.iter().any(|id| id == i.id()) && !i.rect().intersects(&view)
        };
        let away: Vec<_> = chosen.iter().filter(hidden).collect();
        let ids = away.iter().map(|i| i.id().to_owned()).collect();
        // While the camera moves, some of them may still be on the screen.
        let now = w.camera.visible(self.view.w, self.view.h);
        let gone = away.iter().filter(|i| !i.rect().intersects(&now));
        let middles: Vec<_> = gone.map(|i| self.screen_rect(i.rect()).center()).collect();
        let mut clicked = false;
        for (i, mark) in self.marks(&middles).into_iter().enumerate() {
            let place = Rect::from_center_size(mark.at, Vec2::splat(icon::HIT));
            let r = ui.interact(place, ui.scope_id().with(("moved away", i)), Sense::click());
            mark.paint(p, fill(ui, &r));
            self.canvas.buttons.push(place);
            clicked |= r.clicked();
            r.on_hover_text(format!(
                "{} moved out of view. Click to show the selection.",
                count(mark.n, "item")
            ));
        }
        self.canvas.arranging.away = ids;
        if let Some(area) = area.filter(|_| clicked) {
            self.bring_into_view(area);
        }
    }

    /// Where the ways from the middle to these points leave the free part of the view. Marks that would
    /// touch become one.
    fn marks(&self, points: &[Pos2]) -> Vec<Mark> {
        let free = to_egui(self.free_area());
        // To the side of the window, not of the panel in its corner, and beside the marks for attention.
        let right = self.view.w as f32 - free.left();
        let frame =
            Rect::from_min_max(free.min, pos2(right, free.bottom())).shrink(1.5 * icon::HIT + space::S);
        let panel =
            area(&self.ctx, "minimap", Align2::RIGHT_BOTTOM).map(|r| r.expand(icon::HIT / 2.0 + space::XS));
        let mut marks: Vec<Mark> = Vec::new();
        for to in points {
            let way = *to - frame.center();
            let reach = (frame.width() / 2.0 / way.x.abs().max(0.01))
                .min(frame.height() / 2.0 / way.y.abs().max(0.01))
                .min(1.0);
            let mut at = frame.center() + way * reach;
            if let Some(panel) = panel.filter(|r| r.contains(at)) {
                at.x = panel.left();
            }
            match marks.iter_mut().find(|m| m.at.distance(at) < icon::HIT + space::S) {
                Some(m) => m.n += 1,
                None => marks.push(Mark { at, way: way.normalized(), n: 1 }),
            }
        }
        marks
    }
}

impl Mark {
    fn paint(&self, p: &Painter, fill: Color32) {
        let r = Rect::from_center_size(self.at, Vec2::splat(icon::HIT));
        p.rect(r, radius::CONTROL, fill, line(p.ctx(), border::NORMAL, theme::SELECTED), StrokeKind::Inside);
        // The number is behind the arrow, which points out of the view.
        let middle = self.at + self.way * if self.n > 1 { 6.0 } else { 0.0 };
        let stroke = line(p.ctx(), border::STATE, theme::TEXT);
        let (tip, side) = (middle + self.way * 5.0, self.way.rot90() * 4.0);
        p.line_segment([middle - self.way * 5.0, tip], stroke);
        for barb in [side, -side] {
            p.line_segment([tip, tip - self.way * 4.0 + barb], stroke);
        }
        if self.n > 1 {
            let at = self.at - self.way * 7.0;
            let font = theme::semibold(size::CAPTION);
            p.text(at, Align2::CENTER_CENTER, self.n, font, theme::TEXT);
        }
    }
}
