//! Lists of steps. One text is written in, whose lines are the title and the items, so that Enter, Backspace,
//! a selection and a paste do to items what they do to lines.

use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{
    Context, Event, Galley, Id, Key, Margin, Modifiers, Painter, PointerButton, Pos2, Rect, Role, Sense,
    StrokeKind, Ui, Vec2, WidgetInfo, pos2,
};

mod written;

use self::written::Written;
use super::note::{Level, TOO_LONG, level, plain_breaks, points, sheet, tint, title};
use super::zoomed::{laid_out, line, put, titled};
use super::{Editor, Face};
use crate::app::App;
use crate::app::controls::text_area;
use crate::app::widgets;
use crate::geometry::Point;
use crate::icons::{self, Icon};
use crate::objects::{Checklist, Content, Object, TextSize};
use crate::theme::{self, border, radius, size, space};

/// World size of a new one.
const NEW: (f64, f64) = (240.0, 200.0);
/// Height of the row with the progress, in world units.
const FOOT: f32 = 20.0;
/// Of the line that shows the progress.
const BAR: f32 = 3.0;
/// Shorter, it says nothing.
const SHORTEST: f32 = 16.0;
/// Shown in place of a title.
const UNTITLED: &str = "Checklist";
const KEYS: &str = "Ctrl+Enter checks, Alt+↑↓ moves";
/// Of words that the user did not write, over the paper.
const QUIET: f32 = 0.75;
/// Seconds without typing after which what is typed next is another step to undo.
const PAUSE: f64 = 1.0;
/// Of an edit, to undo. Each one holds the whole text.
const MOST_STEPS: usize = 200;

/// Places inside a frame. All of them follow the zoom, so that a zoom only scales the text.
struct Places {
    text: Rect,
    foot: Rect,
    /// From the left edge to the text.
    gutter: f32,
    /// Of the letters at zoom 1.
    size: size::Size,
    zoom: f32,
}

impl Places {
    fn of(size: TextSize, r: Rect, zoom: f32) -> Self {
        let inner = r.shrink(space::S * zoom);
        let size = points(size);
        let gutter = (size.points() + space::S) * zoom;
        let foot = inner.with_min_y(inner.bottom() - FOOT * zoom);
        let text = Rect::from_min_max(pos2(inner.left() + gutter, inner.top()), foot.right_top());
        Self { text, foot, gutter, size, zoom }
    }

    /// The box of each line but the title, for a text drawn at `origin`. As large as the letters, which stop
    /// growing at some zoom, and never wider than its place, as they stop shrinking too.
    fn boxes(&self, text: &Galley, origin: Pos2, scale: f32) -> impl Iterator<Item = (usize, Rect)> {
        let drawn = size::zoomed(self.size, self.zoom / scale).points() * scale;
        let side = drawn.min(self.size.points() * self.zoom);
        let x = origin.x - side * (space::S / self.size.points() + 0.5);
        let place = move |r: Rect| pos2(x, origin.y + r.center().y * scale);
        let side = Vec2::splat(side);
        lines(text).skip(1).map(move |(n, r)| (n, Rect::from_center_size(place(r), side)))
    }
}

/// The first row of each line.
fn lines(text: &Galley) -> impl Iterator<Item = (usize, Rect)> {
    let mut begins = true;
    let first = text.rows.iter().filter(move |row| std::mem::replace(&mut begins, row.ends_with_newline));
    first.map(|row| row.rect()).enumerate()
}

/// Of each line, with all of its rows.
fn heights(text: &Galley) -> Vec<f32> {
    let mut tops: Vec<f32> = lines(text).map(|(_, r)| r.top()).collect();
    tops.push(text.rows.last().map_or(0.0, |row| row.rect().bottom()));
    tops.windows(2).map(|w| w[1] - w[0]).collect()
}

/// Where a line goes whose box is held at the height `y`: past each neighbour that leaves its first row
/// there. It then stays, however high they are.
fn dragged_to(heights: &[f32], mut line: usize, y: f32) -> usize {
    let mut top: f32 = heights[..line].iter().sum();
    let from = line;
    while line >= from && line + 1 < heights.len() && y >= top + heights[line + 1] {
        line += 1;
        top += heights[line];
    }
    while line <= from && line > 1 && y < top {
        line -= 1;
        top -= heights[line];
    }
    line
}

pub(super) fn paint_box(p: &Painter, r: Rect, done: bool, pointed: bool) {
    let fill = theme::alpha(theme::TEXT, if pointed { 0.2 } else { 0.0 });
    let edge = widgets::line(p.ctx(), border::NORMAL, theme::TEXT);
    p.rect(r, radius::MARK, fill, edge, StrokeKind::Inside);
    if done {
        icons::draw(p, Icon::Check, r, theme::TEXT);
    }
}

/// How many are done, in words when there is room, and as a line. `keys` go in place of the line.
fn paint_progress(p: &Painter, r: Rect, (done, all): (usize, usize), words: bool, zoom: f32, keys: bool) {
    let mut left = r.left();
    let font = || theme::ui_font(size::zoomed(size::CAPTION, zoom));
    if words && all > 0 {
        let text = widgets::whole(p, &format!("{done} of {all}"), font(), theme::TEXT);
        left += text.size().x + space::S;
        widgets::put(p, r.left_center(), text);
    }
    let room = r.right() - left;
    if keys {
        line(p, pos2(left, r.center().y), KEYS, font(), theme::alpha(theme::TEXT, QUIET), room);
    } else if all > 0 && room >= SHORTEST {
        let bar = Rect::from_min_size(pos2(left, r.center().y - BAR / 2.0), Vec2::new(room, BAR));
        p.rect_filled(bar, radius::MARK, theme::alpha(theme::TEXT, 0.25));
        if done > 0 {
            let part = bar.with_max_x(left + room * done as f32 / all as f32);
            p.rect_filled(part, radius::MARK, theme::TEXT);
        }
    }
}

fn untitled(p: &Painter, left: Pos2, size: TextSize, zoom: f32, width: f32) {
    let font = theme::semibold(size::zoomed(points(size), zoom));
    line(p, left, UNTITLED, font, theme::alpha(theme::TEXT, QUIET), width);
}

impl Checklist {
    /// The boxes in view of the items with words: which item, whether it is done, and where.
    fn boxes(&self, at: &Places, text: &Galley, scale: f32) -> impl Iterator<Item = (usize, bool, Rect)> {
        let boxes = at.boxes(text, at.text.min, scale).map(|(_, b)| b);
        let shown = boxes.take_while(|b| b.center().y < at.text.bottom());
        let all = shown.zip(self.items()).enumerate();
        all.filter(|(_, (_, (words, _)))| !words.trim().is_empty()).map(|(i, (b, (_, done)))| (i, done, b))
    }

    /// False when the text has to wait for a later frame.
    fn paint_whole(&self, p: &Painter, r: Rect, zoom: f32) -> bool {
        let at = Places::of(self.size, r, zoom);
        if !at.text.is_positive() {
            return false;
        }
        let laid = laid_out(p, self.text(), points(self.size), zoom, at.text, titled);
        let Some((text, scale)) = laid else { return false };
        put(p, text.clone(), at.text, scale);
        if self.title().trim().is_empty() {
            let first = text.rows.first().map_or(0.0, |row| row.rect().center().y);
            let left = pos2(at.text.left(), at.text.top() + first * scale);
            untitled(p, left, self.size, zoom, at.text.width());
        }
        let clip = p.with_clip_rect(at.text.with_min_x(r.left()).intersect(p.clip_rect()));
        for (_, done, b) in self.boxes(&at, &text, scale) {
            paint_box(&clip, b, done, false);
        }
        paint_progress(p, at.foot, self.progress(), true, zoom, false);
        true
    }

    fn name(&self) -> &str {
        Some(self.title().trim()).filter(|t| !t.is_empty()).unwrap_or(UNTITLED)
    }
}

impl Face for Checklist {
    fn min_size(&self) -> (f64, f64) {
        (120.0, 80.0)
    }

    fn paint(&self, p: &Painter, r: Rect, zoom: f32) {
        let level = level(self.size, r.width(), zoom);
        sheet(p, r, zoom, tint(self.accent, theme::RAISED, level != Level::Block));
        if level == Level::Full && self.paint_whole(p, r, zoom) {
            return;
        }
        let inner = r.shrink(space::XS);
        let row = size::CAPTION.points() + space::XS;
        if inner.height() < BAR || inner.width() < SHORTEST {
            return;
        }
        // The line of progress stays when there is no room for the title.
        let words = level != Level::Block && inner.height() >= 2.0 * row;
        let foot = inner.with_min_y(inner.bottom() - if words { row } else { BAR });
        paint_progress(p, foot, self.progress(), words, 1.0, false);
        title(p, inner.with_max_y(foot.top()), level != Level::Block, self.name());
    }

    fn editable(&self) -> bool {
        true
    }

    fn editor(&self) -> Option<Box<dyn Editor>> {
        Some(Box::new(Draft {
            now: Written::of(self),
            kept: self.clone(),
            undo: Vec::new(),
            redo: Vec::new(),
            typed: None,
            held: None,
            later: Vec::new(),
            refused: false,
        }))
    }
}

/// What a key does that a text does not know.
enum Step {
    Check,
    Up,
    Down,
    Undo,
    Redo,
    Paste(String),
}

impl Step {
    fn of(e: &Event) -> Option<Self> {
        let Event::Key { key, pressed: true, repeat, modifiers: m, .. } = e else {
            return if let Event::Paste(text) = e { Some(Self::Paste(plain_breaks(text))) } else { None };
        };
        let only = |wanted: Modifiers| m.matches_exact(wanted);
        match key {
            Key::Enter if only(Modifiers::COMMAND) && !repeat => Some(Self::Check),
            Key::ArrowUp if only(Modifiers::ALT) => Some(Self::Up),
            Key::ArrowDown if only(Modifiers::ALT) => Some(Self::Down),
            Key::Z if only(Modifiers::COMMAND) => Some(Self::Undo),
            Key::Z if only(Modifiers::COMMAND | Modifiers::SHIFT) => Some(Self::Redo),
            Key::Y if only(Modifiers::COMMAND) => Some(Self::Redo),
            _ => None,
        }
    }
}

fn moves_caret(e: &Event) -> bool {
    match e {
        Event::Key { key, pressed: true, .. } => !matches!(key, Key::Enter | Key::Backspace | Key::Delete),
        Event::PointerButton { .. } | Event::PointerMoved(_) => true,
        _ => false,
    }
}

struct Draft {
    now: Written,
    /// The list that `now` makes.
    kept: Checklist,
    /// Undo in the control of egui does not know states.
    undo: Vec<Written>,
    redo: Vec<Written>,
    /// When something was typed that the next letter goes on with.
    typed: Option<f64>,
    /// The line whose box is pressed, and whether it has moved.
    held: Option<(usize, bool)>,
    /// Keys that came in one frame after others that have to act first.
    later: Vec<Event>,
    /// A change was too long, and nobody has been told yet.
    refused: bool,
}

impl Draft {
    /// Tells whether anything changed. `joins` the step before it for undo.
    fn change(&mut self, new: Written, joins: bool) -> bool {
        if (&new.text, &new.done) == (&self.now.text, &self.now.done) {
            self.now.caret = new.caret;
            return false;
        }
        let Some(list) = new.list(&self.kept) else {
            self.refused = true;
            return false;
        };
        self.kept = list;
        let old = std::mem::replace(&mut self.now, new);
        if !joins {
            self.undo.push(old);
            if self.undo.len() > MOST_STEPS {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        // The line of the box that is held may be another one now.
        (self.typed, self.held) = (None, None);
        true
    }

    fn act(&mut self, step: Step) -> bool {
        let chosen = self.now.chosen();
        match step {
            Step::Check => chosen.1 > 0 && self.change(self.now.checked(chosen), false),
            Step::Up => self.now.moved(chosen, true).is_some_and(|new| self.change(new, false)),
            Step::Down => self.now.moved(chosen, false).is_some_and(|new| self.change(new, false)),
            Step::Paste(text) => self.change(self.now.pasted(&text), false),
            Step::Undo | Step::Redo => {
                let undo = matches!(step, Step::Undo);
                let (from, to) =
                    if undo { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
                let Some(then) = from.pop() else { return false };
                let Some(list) = then.list(&self.kept) else { return false };
                self.kept = list;
                to.push(std::mem::replace(&mut self.now, then));
                (self.typed, self.held) = (None, None);
                true
            }
        }
    }

    /// Takes the keys that a text does not know out of this frame and follows them. Tells whether there were
    /// any, and whether something changed.
    fn follow_keys(&mut self, ui: &Ui) -> (bool, bool) {
        let mut events = std::mem::take(&mut self.later);
        ui.input_mut(|i| events.append(&mut i.events));
        let types = |e: &Event| {
            matches!(e, Event::Key { pressed: true, .. } | Event::Text(_) | Event::Ime(_) | Event::Cut)
        };
        let (mut any, mut changed) = (false, false);
        while let Some((at, step)) = events.iter().enumerate().find_map(|(i, e)| Some((i, Step::of(e)?))) {
            if events[..at].iter().any(types) {
                self.later = events.split_off(at);
                ui.ctx().request_repaint();
                break;
            }
            events.remove(at);
            changed |= self.act(step);
            any = true;
        }
        ui.input_mut(|i| i.events = events);
        (any, changed)
    }

    fn put_caret(&self, ctx: &Context, id: Id) {
        let [from, to] = self.now.caret.map(CCursor::new);
        let mut state = TextEditState::load(ctx, id).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange::two(from, to)));
        state.store(ctx, id);
    }

    /// Whether what was typed goes on with the last letter, in the same line.
    fn goes_on(&self, new: &Written, time: f64) -> bool {
        self.typed.is_some_and(|t| time - t < PAUSE)
            && new.done == self.now.done
            && new.chosen() == self.now.chosen()
    }
}

impl Editor for Draft {
    fn show(&mut self, ui: &mut Ui, id: Id, r: Rect, zoom: f32) -> Result<Option<Content>, &'static str> {
        let (size, ctx) = (self.kept.size, ui.ctx().clone());
        let at = Places::of(size, r, zoom);
        sheet(ui.painter(), r, zoom, tint(self.kept.accent, theme::RAISED, true));
        if let Some(range) = TextEditState::load(&ctx, id).and_then(|s| s.cursor.char_range()) {
            self.now.caret = [range.secondary.index.0, range.primary.index.0];
        }
        let has_keyboard = ctx.memory(|m| m.has_focus(id));
        let (any, mut changed) = if has_keyboard { self.follow_keys(ui) } else { (false, false) };
        if any {
            self.put_caret(&ctx, id);
        }

        // What comes in the same frame as one of these may be written elsewhere than over the selection.
        let moves = ctx.input(|i| i.events.iter().any(moves_caret));
        let mut text = self.now.text.clone();
        let letters = size::zoomed(points(size), zoom);
        let area = r.with_max_y(at.foot.top());
        let margin = space::S * zoom;
        let left = (margin + at.gutter).round() as i8;
        let margin = Margin { left, ..Margin::same(margin.round() as i8) };
        let out = text_area(ui, id, area, &mut text, letters, margin, changed, titled);
        if out.response.changed() {
            let ends = out.cursor_range.map(|c| [c.secondary.index.0, c.primary.index.0]);
            let new = self.now.edited(text, ends.unwrap_or(self.now.caret), !moves);
            let time = ctx.input(|i| i.time);
            let joins = self.goes_on(&new, time);
            if self.change(new, joins) {
                (changed, self.typed) = (true, Some(time));
            } else {
                self.put_caret(&ctx, id);
            }
        }

        let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
        let boxes: Vec<_> = at.boxes(&out.galley, out.galley_pos, 1.0).collect();
        let pointer = ctx.input(|i| i.pointer.latest_pos()).filter(|_| out.response.contains_pointer());
        let under = |q: Pos2| boxes.iter().find(|(_, b)| b.expand(space::XS / 2.0).contains(q)).map(|b| b.0);
        let q = out.response.interact_pointer_pos();
        if ctx.input(|i| i.pointer.primary_pressed()) && out.response.is_pointer_button_down_on() {
            self.held = q.and_then(under).map(|n| (n, false));
        }
        if let (Some((n, moved)), Some(q)) = (self.held, q) {
            let to = dragged_to(&heights(&out.galley), n, q.y - out.galley_pos.y);
            let mut new = Some(self.now.at_end_of(n));
            for line in n.min(to)..n.max(to) {
                let line = if to < n { n + to - line } else { line };
                new = new.and_then(|w| w.moved((line, line), to < n));
            }
            if let Some(new) = new
                && self.change(new, moved)
            {
                (changed, self.held) = (true, Some((to, true)));
            }
            if out.response.clicked_by(PointerButton::Primary) && !moved && under(q) == Some(n) {
                changed |= self.change(self.now.checked((n, n)), false);
            }
            // Not the selection that the control makes of the same drag.
            self.put_caret(&ctx, id);
            ctx.request_repaint();
        }
        if !ctx.input(|i| i.pointer.primary_down()) {
            self.held = None;
        }

        for (n, b) in boxes.iter().filter(|(_, b)| b.intersects(area)) {
            let done = self.now.done.get(*n).copied().unwrap_or_default();
            paint_box(&p, *b, done, pointer.and_then(under) == Some(*n));
        }
        if self.now.text.starts_with('\n') || self.now.text.is_empty() {
            let first = out.galley.rows.first().map_or(0.0, |row| row.rect().center().y);
            untitled(&p, out.galley_pos + Vec2::new(0.0, first), size, zoom, at.text.width());
        }
        paint_progress(ui.painter(), at.foot, self.kept.progress(), true, zoom, true);
        // A press on the row below would take the keyboard away.
        let beside = r.with_min_y(area.bottom());
        if ctx.input(|i| {
            (i.pointer.any_pressed() || i.pointer.any_released())
                && i.pointer.interact_pos().is_some_and(|q| beside.contains(q))
        }) {
            ctx.memory_mut(|m| m.request_focus(id));
        }

        if changed {
            if self.refused {
                ctx.request_repaint();
            }
            return Ok(Some(Content::Checklist(self.kept.clone())));
        }
        if std::mem::take(&mut self.refused) { Err(TOO_LONG) } else { Ok(None) }
    }
}

impl App {
    /// An empty one at a free place near `at`, ready to be written.
    pub(in crate::app) fn create_checklist(&mut self, at: Point) {
        let Some(list) = Checklist::new("", &[]) else { return };
        let id = self.place_new(Content::Checklist(list), NEW, at);
        self.begin_edit(&id);
    }

    /// Lets the pointer check an item without an edit, which would take the keyboard from a terminal.
    pub(in crate::app) fn check_pointed(&mut self, ui: &Ui, o: &Object, r: Rect, zoom: f32) {
        let Content::Checklist(list) = &o.content else { return };
        let Some(at) = ui.input(|i| i.pointer.latest_pos()) else { return };
        if level(list.size, r.width(), zoom) != Level::Full {
            return;
        }
        let (p, reach) = (ui.painter(), space::XS / 2.0);
        let places = Places::of(list.size, r, zoom);
        let laid = laid_out(p, list.text(), points(list.size), zoom, places.text, titled);
        let Some((text, scale)) = laid else { return };
        let found = list.boxes(&places, &text, scale).find(|(.., b)| b.expand(reach).contains(at));
        let Some((i, done, b)) = found else { return };
        let words = list.items().nth(i).map_or("", |(words, _)| words);
        self.canvas.buttons.push(b.expand(reach));
        let press = ui.interact(b.expand(reach), ui.scope_id().with((&o.id, "check", i)), Sense::CLICK);
        press.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, done, words));
        if press.hovered() {
            paint_box(p, b, false, true);
        }
        if press.clicked() {
            let new = Content::Checklist(list.toggled(i));
            self.set_contents(vec![(o.id.clone(), new)]);
        }
    }

    /// Makes checklists of the selected notes, or notes of the selected checklists, whichever `id` is.
    pub(super) fn convert(&mut self, id: &str) {
        self.end_edit();
        let chosen = self.held_with(id);
        let w = self.doc.current();
        let to_list = w.object(id).is_some_and(|o| matches!(o.content, Content::Text(_)));
        let mut new = Vec::new();
        for o in w.objects.iter().filter(|o| chosen.contains_key(&o.id)) {
            let content = match &o.content {
                Content::Text(note) if to_list => Checklist::from_note(note).map(Content::Checklist),
                Content::Checklist(list) if !to_list => Some(Content::Text(list.to_note())),
                _ => continue,
            };
            let Some(content) = content else {
                self.error(TOO_LONG);
                return;
            };
            new.push((o.id.clone(), content));
        }
        self.set_contents(new);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dragged_line_rests_where_it_is_held() {
        // The title, then an item, one of three rows, and an item.
        let heights = [17.0, 17.0, 51.0, 17.0];
        for (line, y, to) in
            [(1, 20.0, 1), (1, 67.0, 1), (1, 68.0, 2), (1, 90.0, 3), (3, 84.0, 2), (3, 30.0, 1), (3, -9.0, 1)]
        {
            assert_eq!(dragged_to(&heights, line, y), to, "{line} at {y}");
        }
        for line in 1..4 {
            for y in 0..110 {
                let to = dragged_to(&heights, line, y as f32);
                let mut after = heights.to_vec();
                let held = after.remove(line);
                after.insert(to, held);
                assert_eq!(dragged_to(&after, to, y as f32), to, "{line} at {y}");
            }
        }
    }

    #[test]
    fn words_of_orbit_are_readable_on_every_paper() {
        for accent in (0..6).map(Some).chain([None]) {
            let paper = tint(accent, theme::RAISED, true);
            let ratio = theme::contrast(paper.blend(theme::alpha(theme::TEXT, QUIET)), paper);
            assert!(ratio >= 4.5, "{accent:?}: {ratio:.2}");
        }
    }
}
