//! An open board: which card has the keyboard, what is written, and the undo of the edit.

use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{
    Context, Event, EventFilter, Id, Key, Margin, Modifiers, Painter, Rect, Response, Sense, StrokeKind, Ui,
    pos2, vec2,
};

use super::*;
use crate::app::controls::text_area;
use crate::app::objects::Act;
use crate::app::objects::note::{TOO_LONG, plain_breaks, points};
use crate::app::objects::zoomed::{plain, titled};
use crate::objects::board::{MOST_COLUMNS, checked};
use crate::objects::{Content, Text};

/// Of one edit, to undo.
const MOST_STEPS: usize = 100;
const KEYS: &str = "Enter opens · Ctrl+Enter new card · Alt+arrows move · + column · Del removes";
const WRITING: &str = "Card title, then text. Ctrl+Enter makes a step and checks it";
const TOO_MANY: &str = "A board has at most 12 columns";

#[derive(Clone)]
enum Mode {
    Browse,
    /// The card at the spot is written. `before` is the board to go back to.
    Write {
        text: String,
        before: Board,
    },
    /// The column at the spot is named.
    Name {
        text: String,
        before: Board,
    },
    /// The column at the spot goes, and its cards to `keep`.
    Remove {
        keep: usize,
    },
}

pub(super) struct Draft {
    board: Board,
    at: Spot,
    mode: Mode,
    /// Of each column, in world units.
    scroll: Vec<f32>,
    /// The spot has to come into view.
    follow: bool,
    undo: Vec<Board>,
    redo: Vec<Board>,
    /// A card that the pointer holds.
    held: Option<(usize, usize)>,
    act: Option<Act>,
    refused: Option<&'static str>,
    first: bool,
    /// See [`Cursor::from`].
    from: Option<(String, Spot)>,
}

impl Draft {
    pub(super) fn of(board: &Board) -> Self {
        Self {
            board: board.clone(),
            at: Spot::default(),
            mode: Mode::Browse,
            scroll: Vec::new(),
            follow: false,
            undo: Vec::new(),
            redo: Vec::new(),
            held: None,
            act: None,
            refused: None,
            first: true,
            from: None,
        }
    }

    /// Keeps the board as it is for undo, then changes it.
    fn change(&mut self, f: impl FnOnce(&mut Board)) {
        let before = self.board.clone();
        f(&mut self.board);
        self.remember(before);
    }

    fn remember(&mut self, before: Board) {
        if before != self.board {
            self.undo.push(before);
            if self.undo.len() > MOST_STEPS {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }

    fn go(&mut self, spot: Spot) {
        self.at = self.board.clamp(spot);
        self.follow = true;
    }

    fn back(&mut self, undo: bool) {
        // Nothing to undo in this edit yet: the move that led here is a step of the canvas.
        if undo
            && self.undo.is_empty()
            && let Some((source, spot)) = self.from.take()
        {
            self.act = Some(Box::new(move |app, _| app.undo_arrival(&source, spot)));
            return;
        }
        let (from, to) =
            if undo { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(then) = from.pop() {
            to.push(std::mem::replace(&mut self.board, then));
            self.go(self.at);
        }
    }

    fn write(&mut self, ctx: &Context, id: Id, before: Board) {
        let Some(card) = self.at.card.and_then(|c| self.board.card(self.at.column, c)) else { return };
        let text = card.text.as_str().to_owned();
        let mut state = TextEditState::default();
        state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(text.chars().count()))));
        state.store(ctx, id);
        self.mode = Mode::Write { text, before };
    }

    fn new_card(&mut self, ctx: &Context, id: Id, column: usize) {
        let before = self.board.clone();
        let text = Text::new("").expect("short");
        let spot = self.board.insert(column, usize::MAX, Card { text });
        self.go(spot);
        self.write(ctx, id, before);
    }

    fn name(&mut self, ctx: &Context, id: Id, before: Board) {
        let text = self.board.columns()[self.at.column].name.as_str().to_owned();
        let all = CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()));
        let mut state = TextEditState::default();
        state.cursor.set_char_range(Some(all));
        state.store(ctx, id);
        self.mode = Mode::Name { text, before };
    }

    fn new_column(&mut self, ctx: &Context, id: Id) {
        let before = self.board.clone();
        let Some(column) = self.board.add_column("Column") else {
            self.refused = Some(TOO_MANY);
            return;
        };
        self.go(Spot { column, card: None });
        self.name(ctx, id, before);
    }

    /// Ends what is written.
    fn close(&mut self, ctx: &Context, id: Id) {
        let Spot { column, card } = self.at;
        match std::mem::replace(&mut self.mode, Mode::Browse) {
            Mode::Write { text, before } => {
                if let Some(c) = card.filter(|_| text.trim().is_empty()) {
                    self.board.take(column, c);
                    self.go(self.at);
                }
                self.remember(before);
            }
            Mode::Name { before, .. } => self.remember(before),
            Mode::Browse | Mode::Remove { .. } => {}
        }
        ctx.data_mut(|d| d.remove::<TextEditState>(id));
    }

    fn remove(&mut self) {
        let Spot { column, card } = self.at;
        match card {
            Some(c) => {
                self.change(|b| {
                    b.take(column, c);
                });
                self.go(self.at);
            }
            None if self.board.columns().len() < 2 => {}
            None if self.board.columns()[column].cards.is_empty() => self.remove_column(None),
            None => self.mode = Mode::Remove { keep: usize::from(column == 0) },
        }
    }

    fn remove_column(&mut self, keep: Option<usize>) {
        let column = self.at.column;
        self.change(|b| {
            b.remove_column(column, keep);
        });
        self.mode = Mode::Browse;
        self.go(self.at);
    }

    /// Alt and an arrow: the card or column that has the keyboard moves.
    fn carry(&mut self, key: Key) {
        let Spot { column, card } = self.at;
        let last = self.board.columns().len() - 1;
        let side = match key {
            Key::ArrowLeft => column.checked_sub(1),
            Key::ArrowRight => (column < last).then_some(column + 1),
            _ => Some(column),
        };
        let Some(c) = card else {
            if let Some(to) = side.filter(|to| *to != column) {
                self.change(|b| b.move_column(column, to));
                self.go(Spot { column: to, card: None });
            }
            return;
        };
        let len = self.board.columns()[column].cards.len();
        let to = match key {
            Key::ArrowUp => c.checked_sub(1).map(|at| (column, at)),
            Key::ArrowDown => (c + 1 < len).then_some((column, c + 2)),
            _ => side.map(|to| (to, c)),
        };
        if let Some((to, at)) = to {
            let mut spot = None;
            self.change(|b| spot = b.move_card((column, c), to, at));
            if let Some(spot) = spot {
                self.go(spot);
            }
        } else if side.is_none() {
            let right = key == Key::ArrowRight;
            let spot = self.at;
            self.act = Some(Box::new(move |app, id| app.send_card(id, spot, right)));
        }
    }

    fn step(&mut self, key: Key) {
        let Spot { column, card } = self.at;
        let spot = match key {
            Key::ArrowLeft => Spot { column: column.saturating_sub(1), card },
            Key::ArrowRight => Spot { column: column + 1, card },
            Key::ArrowUp => Spot { column, card: card.and_then(|c| c.checked_sub(1)) },
            _ => Spot { column, card: Some(card.map_or(0, |c| c + 1)) },
        };
        self.go(spot);
    }

    /// One event while no text is written. False to leave it to others.
    fn browse(&mut self, ctx: &Context, id: Id, e: &Event) -> bool {
        if let Event::Text(t) = e {
            if t == "+" && matches!(self.mode, Mode::Browse) {
                self.new_column(ctx, id);
            }
            return true;
        }
        let Event::Key { key, pressed: true, repeat, modifiers: m, .. } = e else { return false };
        if let Mode::Remove { keep } = self.mode {
            let others: Vec<usize> =
                (0..self.board.columns().len()).filter(|n| *n != self.at.column).collect();
            let place = others.iter().position(|n| *n == keep).unwrap_or_default();
            match key {
                Key::ArrowLeft => self.mode = Mode::Remove { keep: others[place.saturating_sub(1)] },
                Key::ArrowRight => {
                    self.mode = Mode::Remove { keep: others[(place + 1).min(others.len() - 1)] };
                }
                Key::Enter if !repeat => self.remove_column(Some(keep)),
                Key::Delete if !repeat => self.remove_column(None),
                Key::Escape => self.mode = Mode::Browse,
                _ => {}
            }
            return true;
        }
        let only = |wanted: Modifiers| m.matches_exact(wanted);
        match key {
            Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight if only(Modifiers::NONE) => {
                self.step(*key);
            }
            Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight if only(Modifiers::ALT) => {
                self.carry(*key);
            }
            Key::Enter if only(Modifiers::COMMAND) && !repeat => {
                self.new_card(ctx, id, self.at.column);
            }
            Key::Enter if only(Modifiers::NONE) && !repeat => match self.at.card {
                Some(_) => self.write(ctx, id, self.board.clone()),
                None => self.name(ctx, id, self.board.clone()),
            },
            Key::Delete if only(Modifiers::NONE) && !repeat => self.remove(),
            Key::Z if only(Modifiers::COMMAND) => self.back(true),
            Key::Z if only(Modifiers::COMMAND | Modifiers::SHIFT) => self.back(false),
            Key::Y if only(Modifiers::COMMAND) => self.back(false),
            _ => return false,
        }
        true
    }

    /// Follows the keys of this frame. What comes after a text is opened is for that text.
    fn follow_keys(&mut self, ui: &Ui, id: Id) {
        let ctx = ui.ctx().clone();
        let mut events = ui.input_mut(|i| std::mem::take(&mut i.events));
        let mut n = 0;
        while n < events.len() && self.act.is_none() {
            let e = events[n].clone();
            let taken = match &self.mode {
                Mode::Browse | Mode::Remove { .. } => self.browse(&ctx, id, &e),
                Mode::Write { .. } | Mode::Name { .. } => {
                    let name = matches!(self.mode, Mode::Name { .. });
                    let closes = matches!(&e, Event::Key { key, pressed: true, modifiers, .. }
                        if modifiers.is_none() && (*key == Key::Escape || name && *key == Key::Enter));
                    let checks = matches!(&e, Event::Key { key: Key::Enter, pressed: true, repeat: false, modifiers, .. }
                        if !name && modifiers.matches_exact(Modifiers::COMMAND));
                    if closes {
                        self.close(&ctx, id);
                    } else if checks {
                        self.check(&ctx, id);
                    } else {
                        // The text reads the rest in order.
                        break;
                    }
                    true
                }
            };
            if taken {
                events.remove(n);
            } else {
                n += 1;
            }
        }
        ui.input_mut(|i| i.events = events);
    }

    /// Makes a step of the line with the caret, or changes its state. The title is none.
    fn check(&mut self, ctx: &Context, id: Id) {
        let Mode::Write { text, .. } = &mut self.mode else { return };
        let state = TextEditState::load(ctx, id);
        let caret = state.as_ref().and_then(|s| s.cursor.char_range()).map_or(0, |r| r.primary.index.0);
        let byte = text.char_indices().nth(caret).map_or(text.len(), |(at, _)| at);
        let start = text[..byte].rfind('\n').map_or(0, |at| at + 1);
        if start == 0 {
            return;
        }
        let end = text[start..].find('\n').map_or(text.len(), |at| start + at);
        let old = &text[start..end];
        let new = checked(old);
        let added = new.chars().count() - old.chars().count();
        let all = format!("{}{new}{}", &text[..start], &text[end..]);
        if self.set_card(&all) {
            let mut state = state.unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(caret + added))));
            state.store(ctx, id);
        }
    }

    /// False when it is too long, and the card stays as it was.
    fn set_card(&mut self, new: &str) -> bool {
        let Some(saved) = Text::new(new) else {
            self.refused = Some(TOO_LONG);
            return false;
        };
        if let (Mode::Write { text, .. }, Some(card)) = (&mut self.mode, self.at.card) {
            new.clone_into(text);
            self.board.set_text(self.at.column, card, saved);
        }
        true
    }

    fn pointer(&mut self, ui: &Ui, id: Id, at: &Places, response: &Response) {
        let ctx = ui.ctx().clone();
        let spot = response.interact_pointer_pos().and_then(|p| at.spot(&self.board, p, &self.scroll));
        if response.drag_started() && matches!(self.mode, Mode::Browse) {
            let from = ui.input(|i| i.pointer.press_origin());
            let from = from.and_then(|p| at.spot(&self.board, p, &self.scroll));
            self.held = from.and_then(|s| Some((s.column, s.card?)));
        }
        if matches!(self.mode, Mode::Browse)
            && let Some(p) = response.interact_pointer_pos()
            && response.clicked()
        {
            let head = at.column_at(p).filter(|n| at.head(*n).contains(p));
            let button = head.and_then(|n| {
                let (_, sign) = head_buttons(at, n)?.into_iter().find(|(r, _)| r.contains(p))?;
                Some((n, sign))
            });
            if let Some((n, ADD)) = button {
                self.new_card(&ctx, id, n);
            } else if let Some((n, _)) = button {
                self.go(Spot { column: n, card: None });
                self.remove();
            } else if let Some(spot) = spot {
                self.go(spot);
                if response.double_clicked() {
                    match spot.card {
                        Some(_) => self.write(&ctx, id, self.board.clone()),
                        None => self.name(&ctx, id, self.board.clone()),
                    }
                }
            } else if response.double_clicked()
                && let Some(n) = at.column_at(p)
            {
                self.new_card(&ctx, id, n);
            }
        }
        let Some((column, card)) = self.held else { return };
        if ui.input(|i| i.pointer.primary_released()) {
            self.held = None;
            let Some(p) = ui.input(|i| i.pointer.latest_pos()) else { return };
            if at.inner.contains(p) {
                if let Some((to, before)) = at.slot(&self.board, p, &self.scroll) {
                    let mut spot = None;
                    self.change(|b| spot = b.move_card((column, card), to, before));
                    if let Some(spot) = spot {
                        self.go(spot);
                    }
                }
            } else if let Some(held) = self.board.card(column, card).cloned() {
                self.act = Some(Box::new(move |app, id| {
                    app.drop_card(Drag { source: id.to_owned(), from: (column, card), card: held }, p);
                }));
            }
        } else if !ui.input(|i| i.pointer.primary_down()) {
            self.held = None;
        }
    }

    fn wheel(&mut self, ui: &Ui, at: &Places, response: &Response) {
        let Some(p) = response.hover_pos() else { return };
        let Some(column) = at.column_at(p) else { return };
        let turned = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta));
        self.scroll[column] -= turned.y / at.zoom;
    }

    /// Keeps each column within its cards, and brings the spot into view.
    fn settle_scroll(&mut self, at: &Places) {
        self.scroll.resize(self.board.columns().len(), 0.0);
        if std::mem::take(&mut self.follow)
            && let Some(card) = self.at.card
        {
            let top = card as f32 * (CARD + GAP);
            let offset = &mut self.scroll[self.at.column];
            *offset = offset.min(top).max(top + CARD - at.room());
        }
        for (offset, column) in self.scroll.iter_mut().zip(self.board.columns()) {
            let all = column.cards.len() as f32 * (CARD + GAP);
            *offset = offset.min(all - at.room()).max(0.0);
        }
    }

    fn paint_browse(&self, p: &Painter, r: Rect, at: &Places) {
        paint_columns(p, at, &self.board, &self.scroll, true);
        let Spot { column, card } = self.at;
        let (frame, clip) = match card {
            Some(c) => (at.card(column, c, offset(&self.scroll, column)), at.body(column)),
            None => (at.head(column), at.head(column)),
        };
        let ring = widgets::line(p.ctx(), border::STATE, theme::FOCUS);
        let round = radius::zoomed(radius::CONTROL, at.zoom);
        p.with_clip_rect(clip.intersect(p.clip_rect())).rect_stroke(frame, round, ring, StrokeKind::Inside);
        if let Mode::Remove { keep } = self.mode {
            self.paint_question(p, r, at, keep);
        } else {
            let font = theme::ui_font(size::zoomed(size::CAPTION, at.zoom));
            let left = pos2(at.inner.left(), at.inner.bottom() - FOOT * at.zoom / 2.0);
            line(p, left, KEYS, font, theme::SECONDARY, at.inner.width());
        }
    }

    fn paint_question(&self, p: &Painter, r: Rect, at: &Places, keep: usize) {
        let columns = self.board.columns();
        let many = columns[self.at.column].cards.len();
        let cards = if many == 1 { "card" } else { "cards" };
        let ask = format!("Move {many} {cards} of “{}” to:", columns[self.at.column].name.as_str());
        let to = format!("‹ {} ›", columns[keep].name.as_str());
        let keys = "Enter moves them · Delete removes them too · Esc keeps the column";
        let zoom = at.zoom;
        let sheet = Rect::from_center_size(r.center(), vec2(r.width() - 4.0 * space::S * zoom, 96.0 * zoom));
        let edge = widgets::line(p.ctx(), border::NORMAL, theme::BORDER_HOVER);
        let round = radius::zoomed(radius::PANEL, zoom);
        p.rect(sheet, round, theme::RAISED, edge, StrokeKind::Inside);
        let rows = [
            (ask.as_str(), theme::semibold(size::zoomed(size::BODY, zoom)), theme::TEXT),
            (to.as_str(), theme::semibold(size::zoomed(size::TITLE, zoom)), theme::FOCUS),
            (keys, theme::ui_font(size::zoomed(size::CAPTION, zoom)), theme::SECONDARY),
        ];
        for (n, (words, font, color)) in rows.into_iter().enumerate() {
            let y = sheet.top() + (20.0 + 28.0 * n as f32) * zoom;
            let wide = sheet.width() - 2.0 * space::S * zoom;
            line(p, pos2(sheet.left() + space::S * zoom, y), words, font, color, wide);
        }
    }

    /// The text of a card, over the whole board, or the name of a column, over its head.
    fn show_text(&mut self, ui: &mut Ui, id: Id, r: Rect, at: &Places) {
        let zoom = at.zoom;
        let letters = size::zoomed(points(TextSize::Small), zoom);
        match &self.mode {
            Mode::Write { text, .. } => {
                let mut new = text.clone();
                ui.input_mut(|i| {
                    for e in &mut i.events {
                        if let Event::Paste(t) = e {
                            *t = plain_breaks(t);
                        }
                    }
                });
                sheet(ui.painter(), r, zoom, theme::RAISED);
                let area = r.with_max_y(r.bottom() - (FOOT + space::S) * zoom);
                let margin = Margin::same((space::S * zoom).round() as i8);
                let before = TextEditState::load(ui.ctx(), id);
                if text_area(ui, id, area, &mut new, letters, margin, false, titled).response.changed()
                    && !self.set_card(&new)
                    && let Some(state) = before
                {
                    state.store(ui.ctx(), id);
                }
                let font = theme::ui_font(size::zoomed(size::CAPTION, zoom));
                let left = pos2(at.inner.left(), at.inner.bottom() - FOOT * zoom / 2.0);
                line(ui.painter(), left, WRITING, font, theme::SECONDARY, at.inner.width());
            }
            Mode::Name { text, .. } => {
                let mut new = text.clone();
                paint_columns(ui.painter(), at, &self.board, &self.scroll, false);
                let head = at.head(self.at.column);
                ui.painter().rect_filled(head, radius::zoomed(radius::CONTROL, zoom), theme::CANVAS);
                let margin = Margin::same((space::XS * zoom).round() as i8);
                if text_area(ui, id, head, &mut new, letters, margin, false, plain).response.changed() {
                    let column = self.at.column;
                    self.board.rename(column, &new);
                    let kept = self.board.columns()[column].name.as_str().to_owned();
                    if let Mode::Name { text, .. } = &mut self.mode {
                        *text = kept;
                    }
                }
            }
            Mode::Browse | Mode::Remove { .. } => {}
        }
    }
}

impl Editor for Draft {
    fn finish(&mut self) -> Option<Content> {
        let Mode::Write { text, .. } = &self.mode else { return None };
        let card = self.at.card.filter(|_| text.trim().is_empty())?;
        self.board.take(self.at.column, card)?;
        Some(Content::Board(self.board.clone()))
    }

    fn act(&mut self) -> Option<Act> {
        self.act.take()
    }

    fn show(&mut self, ui: &mut Ui, id: Id, r: Rect, zoom: f32) -> Result<Option<Content>, &'static str> {
        let was = self.board.clone();
        let first = std::mem::take(&mut self.first);
        let ctx = ui.ctx().clone();
        if first && let Some(cursor) = ctx.data_mut(|d| d.remove_temp::<Cursor>(cursor_id())) {
            (self.scroll, self.from) = (cursor.scroll, cursor.from);
            self.scroll.resize(self.board.columns().len(), 0.0);
            self.go(cursor.spot);
            if cursor.write {
                self.write(&ctx, id, self.board.clone());
            }
        }
        if ctx.memory(|m| m.has_focus(id)) {
            self.follow_keys(ui, id);
        }
        let at = Places::of(&self.board, r, zoom);
        self.settle_scroll(&at);
        sheet(ui.painter(), r, zoom, theme::RAISED);
        if matches!(self.mode, Mode::Write { .. } | Mode::Name { .. }) {
            self.show_text(ui, id, r, &at);
        } else {
            let response = ui.interact(r, id, Sense::click_and_drag());
            self.wheel(ui, &at, &response);
            if !first {
                self.pointer(ui, id, &at, &response);
            }
            // The number of columns may have changed.
            let at = Places::of(&self.board, r, zoom);
            self.settle_scroll(&at);
            if matches!(self.mode, Mode::Write { .. } | Mode::Name { .. }) {
                ctx.request_repaint();
            }
            self.paint_browse(ui.painter(), r, &at);
        }
        if let Some((column, card)) = self.held
            && let Some(card) = self.board.card(column, card)
        {
            paint_ghost(&ctx, card, zoom);
        }
        ctx.data_mut(|d| d.insert_temp(scroll_id(), self.scroll.clone()));
        let writes = matches!(self.mode, Mode::Write { .. } | Mode::Name { .. });
        let asks = matches!(self.mode, Mode::Remove { .. });
        let keys = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: writes || asks,
            tab: false,
        };
        ctx.memory_mut(|m| m.set_focus_lock_filter(id, keys));

        if self.board != was {
            return Ok(Some(Content::Board(self.board.clone())));
        }
        self.refused.take().map_or(Ok(None), Err)
    }
}

const _: () = assert!(MOST_COLUMNS == 12, "TOO_MANY says how many");
