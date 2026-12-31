//! A card too small for its terminal: lines by importance, as many as fit.

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2, vec2};

use super::header::Card;
use super::tip;
use crate::app::App;
use crate::app::status::{Kind, Status, elapsed, next_age};
use crate::app::widgets::{fitted, put, text, whole};
use crate::icons;
use crate::model::Session;
use crate::theme::size::{self, Size};
use crate::theme::{self, radius, space};

/// Sizes on screen, whatever the zoom, from `DESIGN_SYSTEM.md` § Density. Name, state, other lines.
struct Density {
    pad: f32,
    gap: f32,
    sizes: [Size; 3],
    lines: [f32; 3],
}

const COMPACT: Density = Density {
    pad: 8.0,
    gap: 2.0,
    sizes: [size::SMALL, size::CAPTION, size::CAPTION],
    lines: [16.0, 14.0, 14.0],
};
const REGULAR: Density = Density {
    pad: 10.0,
    gap: 4.0,
    sizes: [size::BODY, size::SMALL, size::CAPTION],
    lines: [18.0, 16.0, 15.0],
};
const ROOMY: Density =
    Density { pad: 12.0, gap: 6.0, sizes: [size::TITLE, size::BODY, size::SMALL], lines: [22.0, 18.0, 16.0] };

/// Name, state, project, description, branch.
const LINES: usize = 5;
/// Smaller cards show only the sign of their state.
const LEAST: Vec2 = vec2(64.0, 24.0);
/// Side of the filled corner of an error.
const FOLD: f32 = 12.0;

impl Density {
    /// The largest whose lines all fit.
    fn of(height: f32) -> &'static Self {
        [&ROOMY, &REGULAR].into_iter().find(|d| d.holds(LINES, height)).unwrap_or(&COMPACT)
    }

    fn holds(&self, lines: usize, height: f32) -> bool {
        let [name, state, other] = self.lines;
        let below = match lines {
            0 | 1 => 0.0,
            n => self.gap + state + (n - 2) as f32 * (self.gap + other),
        };
        // The last line has room to spare under its letters. A card of the usual size at 17% zoom is 94 to 95
        // high, by the scale of the display, and shows five.
        2.0 * self.pad + name + below <= height + 2.0
    }
}

impl App {
    pub(super) fn paint_overview(&self, ui: &Ui, p: &Painter, s: &Session, r: Rect, card: &Card<'_>) {
        let Card { status, now, hovered, .. } = *card;
        let color = status.color();
        if status.strong() {
            let radius = radius::zoomed(radius::PANEL, self.zoom());
            p.rect_filled(r, radius, theme::alpha(color, theme::TINT));
        }
        let p = &p.with_clip_rect(r.intersect(p.clip_rect()));
        let sign = |middle: Pos2, side: f32| {
            icons::draw(p, status.kind.icon(), Rect::from_center_size(middle, Vec2::splat(side)), color);
        };
        let tip = |on: Rect| tip(ui, p, s, hovered, on, "status", || status.describe());
        if r.width() < LEAST.x || r.height() < LEAST.y {
            sign(r.center(), (r.width().min(r.height()) - 6.0).clamp(6.0, 18.0));
            tip(r);
            return;
        }
        let d = Density::of(r.height());
        let inner = r.shrink(d.pad);
        let mut end = inner.right();
        if status.kind == Kind::Error {
            let c = r.right_top();
            let fold = vec![c + vec2(-FOLD, 1.0), c + vec2(-1.0, 1.0), c + vec2(-1.0, FOLD)];
            p.add(Shape::convex_polygon(fold, color, Stroke::NONE));
            end = end.min(r.right() - FOLD - 2.0);
        }
        let (title, other) = match status.faint() {
            true => (theme::SECONDARY, theme::MUTED),
            false => (theme::TEXT, theme::SECONDARY),
        };
        let name = |at: Pos2| text(p, at, &s.name, theme::semibold(d.sizes[0]), title, end - at.x);
        let side = d.sizes[1].points() + 1.0;
        let (middle, words) = (inner.left() + side / 2.0, inner.left() + side + 5.0);
        if !d.holds(2, r.height()) {
            let y = r.center().y;
            sign(pos2(middle, y), side);
            name(pos2(words, y));
            tip(Rect::from_x_y_ranges(r.left()..=words, r.y_range()));
            return;
        }

        name(pos2(inner.left(), inner.top() + d.lines[0] / 2.0));
        let state = Rect::from_min_size(
            pos2(inner.left(), inner.top() + d.lines[0] + d.gap),
            vec2(inner.width(), d.lines[1]),
        );
        sign(pos2(middle, state.center().y), side);
        let told =
            paint_state(p, pos2(words, state.center().y), inner.right(), d.sizes[1], status, now, other);
        tip(state);

        if !d.holds(3, r.height()) {
            return;
        }
        let (project, repo) = self.place(s);
        let branch = repo.map(|g| g.branch);
        let description = status.description().filter(|_| !told);
        // Calls start and end all the time: their line keeps its place, so that the next one does not move.
        let kept = status.kind == Kind::Working;
        let rows = [(project.as_deref(), false), (description, kept), (branch.as_deref(), false)];
        let rows = rows.into_iter().filter(|(row, kept)| row.is_some() || *kept);
        let mut y = state.bottom();
        for ((row, _), n) in rows.zip(3..=LINES) {
            if !d.holds(n, r.height()) {
                break;
            }
            y += d.gap + d.lines[2];
            let at = pos2(inner.left(), y - d.lines[2] / 2.0);
            text(p, at, row.unwrap_or_default(), theme::ui_font(d.sizes[2]), other, inner.width());
        }
    }
}

/// State and age. Without room for both, the state gets shorter, then the age goes. Returns whether the
/// cause of an error is among the words.
fn paint_state(
    p: &Painter,
    at: Pos2,
    end: f32,
    size: Size,
    status: &Status,
    now: u64,
    quiet: Color32,
) -> bool {
    let draw = |t: &str, color| whole(p, t, theme::ui_font(size), color);
    let (label, room) = (status.kind.label(), end - at.x);
    let age = status.age_ms(now);
    let time = age.map(|ms| draw(&elapsed(ms), quiet));
    let timed = time.as_ref().map_or(0.0, |g| g.size().x + space::S);
    let (inferred, color) = (status.inferred, status.color());
    let long = if inferred { format!("{label}, inferred") } else { status.words() };
    let long = Some(draw(&long, color)).filter(|g| g.size().x + timed <= room);
    let told = long.is_some() && status.kind == Kind::Error;
    let short = || {
        let short = if inferred { format!("{label}?") } else { label.to_owned() };
        fitted(p, draw(&short, color), room, 0.0)
    };
    let Some(words) = long.or_else(short) else { return false };
    let used = words.size().x;
    put(p, at, words);
    if let Some((time, age)) = time.zip(age).filter(|_| used + timed <= room) {
        put(p, pos2(at.x + used + space::S, at.y), time);
        p.ctx().request_repaint_after(next_age(age, now));
    }
    told
}
