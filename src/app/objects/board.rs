//! Boards. Outside an edit the pointer drags cards and the keyboard stays where it is. In an edit one card
//! or head of a column has the keyboard, and what is written covers the board.

mod editor;
mod moves;

use eframe::egui::{Context, Id, LayerId, Order, Painter, Pos2, Rect, StrokeKind, pos2, vec2};

use super::checklist::paint_box;
use super::note::{Level, level, sheet};
use super::zoomed::line;
use super::{Editor, Face};
use crate::app::widgets;
use crate::objects::board::{Card, Spot};
use crate::objects::{Board, TextSize};
use crate::theme::{self, border, radius, size, space};

/// World size of a new one.
const NEW: (f64, f64) = (600.0, 360.0);
/// Heights, in world units.
const HEAD: f32 = 28.0;
const CARD: f32 = 62.0;
const ROW: f32 = 17.0;
/// Under the columns: the keys during an edit, how many cards are further down otherwise.
const FOOT: f32 = 20.0;
const GAP: f32 = space::XS;
const ADD: &str = "+";
const REMOVE: &str = "×";
/// More letters than a line of a card shows. A longer one would be laid out for nothing.
const LINE: usize = 200;
/// Side of a button in the head of a column.
const SIDE: f32 = 22.0;
const UNTITLED: &str = "Untitled";

/// Places inside a frame. All of them follow the zoom.
#[derive(Clone, Copy)]
struct Places {
    inner: Rect,
    columns: usize,
    zoom: f32,
}

impl Places {
    fn of(board: &Board, r: Rect, zoom: f32) -> Self {
        Self { inner: r.shrink(space::S * zoom), columns: board.columns().len(), zoom }
    }

    fn column(&self, n: usize) -> Rect {
        let gap = GAP * self.zoom;
        let wide = (self.inner.width() - gap * (self.columns - 1) as f32) / self.columns as f32;
        let left = self.inner.left() + n as f32 * (wide + gap);
        Rect::from_min_size(pos2(left, self.inner.top()), vec2(wide.max(0.0), self.inner.height()))
    }

    /// Where the cards of a column show.
    fn body(&self, n: usize) -> Rect {
        let c = self.column(n);
        let top = (c.top() + HEAD * self.zoom).min(c.bottom());
        let bottom = (c.bottom() - FOOT * self.zoom).max(top);
        Rect::from_min_max(pos2(c.left(), top), pos2(c.right(), bottom))
    }

    fn head(&self, n: usize) -> Rect {
        let c = self.column(n);
        c.with_max_y((c.top() + HEAD * self.zoom).min(c.bottom()))
    }

    fn card(&self, column: usize, card: usize, scroll: f32) -> Rect {
        let body = self.body(column).shrink2(vec2(space::XS * self.zoom, 0.0));
        let top = body.top() + (card as f32 * (CARD + GAP) - scroll) * self.zoom;
        Rect::from_min_size(pos2(body.left(), top), vec2(body.width(), CARD * self.zoom))
    }

    /// Height of the cards in view, in world units.
    fn room(&self) -> f32 {
        self.body(0).height() / self.zoom
    }

    /// The cards of a column that show, even in part.
    fn shown(&self, len: usize, scroll: f32) -> std::ops::Range<usize> {
        let first = ((scroll / (CARD + GAP)) as usize).min(len);
        let last = ((scroll + self.room()) / (CARD + GAP)).ceil() as usize;
        first..last.min(len)
    }

    fn column_at(&self, p: Pos2) -> Option<usize> {
        (0..self.columns).find(|n| self.column(*n).expand2(vec2(GAP * self.zoom, 0.0)).contains(p))
    }

    /// The card or head under `p`.
    fn spot(&self, board: &Board, p: Pos2, scroll: &[f32]) -> Option<Spot> {
        let column = (0..self.columns).find(|n| self.column(*n).contains(p))?;
        if self.head(column).contains(p) {
            return Some(Spot { column, card: None });
        }
        let len = board.columns()[column].cards.len();
        let offset = offset(scroll, column);
        let on = |i: &usize| self.card(column, *i, offset).contains(p);
        let card = self.shown(len, offset).find(on).filter(|_| self.body(column).contains(p))?;
        Some(Spot { column, card: Some(card) })
    }

    /// Where a card that is let go at `p` goes: the column, and the card that it goes before.
    fn slot(&self, board: &Board, p: Pos2, scroll: &[f32]) -> Option<(usize, usize)> {
        let column = self.column_at(p)?;
        let rows = (p.y - self.body(column).top()) / self.zoom + offset(scroll, column);
        let at = (rows / (CARD + GAP)).round().max(0.0) as usize;
        Some((column, at.min(board.columns()[column].cards.len())))
    }
}

fn offset(scroll: &[f32], column: usize) -> f32 {
    scroll.get(column).copied().unwrap_or_default()
}

/// A card that the pointer holds.
#[derive(Clone)]
struct Drag {
    /// The board that it came from.
    source: String,
    from: (usize, usize),
    card: Card,
}

fn drag_id() -> Id {
    Id::unique("card that is dragged")
}

fn scroll_id() -> Id {
    Id::unique("scroll of the open board")
}

/// Where the keyboard goes in the next board that is opened.
#[derive(Clone, Default)]
struct Cursor {
    spot: Spot,
    /// The card there is written.
    write: bool,
    /// A key has just brought the card from there, which undo takes back.
    from: Option<(String, Spot)>,
    /// Of each column, to stay where the view was.
    scroll: Vec<f32>,
}

fn cursor_id() -> Id {
    Id::unique("cursor of a board")
}

fn steps(p: &Painter, left: Pos2, (done, all): (usize, usize), zoom: f32) {
    let side = size::CAPTION.points() * zoom;
    let at = Rect::from_min_size(pos2(left.x, left.y - side / 2.0), vec2(side, side));
    paint_box(p, at, done == all, false);
    let font = theme::ui_font(size::zoomed(size::CAPTION, zoom));
    let words = widgets::whole(p, &format!("{done}/{all}"), font, theme::SECONDARY);
    widgets::put(p, pos2(at.right() + space::XS * zoom, left.y), words);
}

/// As much of a line as may show.
fn start(text: &str) -> &str {
    text.char_indices().nth(LINE).map_or(text, |(end, _)| &text[..end])
}

fn paint_card(p: &Painter, r: Rect, card: &Card, zoom: f32) {
    p.rect_filled(r, radius::zoomed(radius::CONTROL, zoom), theme::HOVER);
    let inner = r.shrink(space::XS * zoom);
    let row = |n: f32| pos2(inner.left(), inner.top() + (n + 0.5) * ROW * zoom);
    let [first, second, third] = [0.0, 1.0, 2.0].map(row);
    let body = size::zoomed(size::BODY, zoom);
    let (title, color) = match card.title().trim() {
        "" => (UNTITLED, theme::SECONDARY),
        t => (t, theme::TEXT),
    };
    line(p, first, start(title), theme::semibold(body), color, inner.width());
    let small = theme::ui_font(size::zoomed(size::CAPTION, zoom));
    line(p, second, start(card.summary()), small, theme::SECONDARY, inner.width());
    let progress = card.progress();
    if progress.1 > 0 {
        steps(p, third, progress, zoom);
    }
}

/// The columns with their heads and the cards in view. With `open`, the heads have their buttons.
fn paint_columns(p: &Painter, at: &Places, board: &Board, scroll: &[f32], open: bool) {
    let zoom = at.zoom;
    for (n, column) in board.columns().iter().enumerate() {
        let (frame, head, body) = (at.column(n), at.head(n), at.body(n));
        if !frame.is_positive() {
            continue;
        }
        // In an edit the row below is for the keys, which go across.
        let ground = if open { frame.with_max_y(body.bottom()) } else { frame };
        p.rect_filled(ground, radius::zoomed(radius::CONTROL, zoom), theme::SURFACE);
        let clip = p.with_clip_rect(head.intersect(p.clip_rect()));
        let font = theme::semibold(size::zoomed(size::CAPTION, zoom));
        let count = column.cards.len();
        let words = format!("{} · {count}", column.name.as_str());
        let buttons = head_buttons(at, n).filter(|_| open);
        let taken = if buttons.is_some() { 2.0 * SIDE * zoom } else { 0.0 };
        let room = head.width() - 2.0 * space::XS * zoom - taken;
        let left = pos2(head.left() + space::XS * zoom, head.center().y);
        line(&clip, left, &words, font, theme::TEXT, room);
        for (button, sign) in buttons.into_iter().flatten() {
            let font = theme::ui_font(size::zoomed(size::TITLE, zoom));
            let words = widgets::whole(&clip, sign, font, theme::SECONDARY);
            let left = button.center() - vec2(words.size().x / 2.0, 0.0);
            widgets::put(&clip, left, words);
        }
        let offset = offset(scroll, n);
        let clip = p.with_clip_rect(body.intersect(p.clip_rect()));
        for i in at.shown(count, offset) {
            paint_card(&clip, at.card(n, i, offset), &column.cards[i], zoom);
        }
        if !open {
            let below = count - at.shown(count, offset).end;
            // One that is cut counts too.
            let cut = count > 0 && below == 0 && at.card(n, count - 1, offset).bottom() > body.bottom();
            let more = below + usize::from(cut);
            if more > 0 {
                let font = theme::ui_font(size::zoomed(size::CAPTION, zoom));
                let left = pos2(frame.left() + space::XS * zoom, frame.bottom() - FOOT * zoom / 2.0);
                let words = format!("{more} more");
                line(p, left, &words, font, theme::SECONDARY, frame.width());
            }
        }
    }
}

/// The buttons of a head, and what is on them. A head too narrow for them would be all buttons, and has
/// none: the keys do the same.
fn head_buttons(at: &Places, column: usize) -> Option<[(Rect, &'static str); 2]> {
    let head = at.head(column);
    let side = SIDE * at.zoom;
    let button = |place: f32| {
        let right = head.right() - place * side;
        Rect::from_min_max(pos2(right - side, head.top()), pos2(right, head.bottom()))
    };
    (head.width() >= 3.0 * side).then(|| [(button(1.0), ADD), (button(0.0), REMOVE)])
}

/// From afar: only how many cards.
fn paint_counts(p: &Painter, r: Rect, board: &Board) {
    let at = Places::of(board, r, (r.width() / NEW.0 as f32).min(0.5));
    for (n, column) in board.columns().iter().enumerate() {
        let frame = at.column(n);
        if frame.width() < size::CAPTION.points() || frame.height() < size::CAPTION.points() {
            continue;
        }
        p.rect_filled(frame, radius::MARK, theme::HOVER);
        let clip = p.with_clip_rect(frame.intersect(p.clip_rect()));
        let font = theme::semibold(size::TITLE);
        let words = widgets::whole(&clip, &column.cards.len().to_string(), font, theme::TEXT);
        let left = frame.center() - vec2(words.size().x / 2.0, 0.0);
        widgets::put(&clip, left, words);
    }
}

/// The held card, under the pointer and over everything.
fn paint_ghost(ctx: &Context, card: &Card, zoom: f32) {
    let Some(at) = ctx.input(|i| i.pointer.latest_pos()) else { return };
    let p = ctx.layer_painter(LayerId::new(Order::Tooltip, drag_id()));
    let r = Rect::from_min_size(at + vec2(space::S, space::S), vec2(180.0, CARD) * zoom);
    paint_card(&p, r, card, zoom);
    let edge = widgets::line(ctx, border::STATE, theme::SELECTED);
    p.rect_stroke(r, radius::zoomed(radius::CONTROL, zoom), edge, StrokeKind::Outside);
}

impl Face for Board {
    fn min_size(&self) -> (f64, f64) {
        (96.0 * self.columns().len() as f64, 140.0)
    }

    fn paint(&self, p: &Painter, r: Rect, zoom: f32) {
        sheet(p, r, zoom, theme::RAISED);
        if level(TextSize::Small, r.width(), zoom) == Level::Full {
            paint_columns(p, &Places::of(self, r, zoom), self, &[], false);
        } else {
            paint_counts(p, r, self);
        }
    }

    fn editable(&self) -> bool {
        true
    }

    fn editor(&self) -> Option<Box<dyn Editor>> {
        Some(Box::new(editor::Draft::of(self)))
    }
}
