//! What boards ask of the window: a card that is dragged, or that goes to another board.

use eframe::egui::{Key, Pos2, Rect, Sense, Ui};

use super::*;
use crate::app::App;
use crate::app::canvas::Tool;
use crate::geometry::Point;
use crate::objects::{Content, Object};
use crate::settings::Action;

impl App {
    /// Three empty columns at a free place near `at`, with the keyboard.
    pub(in crate::app) fn create_board(&mut self, at: Point) {
        let id = self.place_new(Content::Board(Board::default()), NEW, at);
        self.begin_edit(&id);
    }

    /// Lets the pointer move and open cards without an edit, which would take the keyboard from a terminal.
    pub(in crate::app) fn board_pointed(&mut self, ui: &mut Ui, o: &Object, r: Rect, zoom: f32) {
        let Content::Board(board) = &o.content else { return };
        let ctx = ui.ctx().clone();
        if level(TextSize::Small, r.width(), zoom) != Level::Full {
            return;
        }
        let at = Places::of(board, r, zoom);
        // The other buttons are for the menu of the board and for moving the view.
        let moves_view = self.canvas.tool == Tool::Pan || ui.input(|i| i.key_down(Key::Space));
        if moves_view || ui.input(|i| i.pointer.secondary_down() || i.pointer.middle_down()) {
            return;
        }
        let Some(p) = ui.input(|i| i.pointer.latest_pos()) else { return };
        let Some(spot @ Spot { column, card: Some(card) }) = at.spot(board, p, &[]) else { return };
        let place = at.card(column, card, 0.0).intersect(at.body(column));
        self.canvas.buttons.push(place);
        let press = ui.interact(place, ui.scope_id().with((&o.id, column, card)), Sense::click_and_drag());
        if press.drag_started_by(eframe::egui::PointerButton::Primary)
            && let Some(held) = board.card(column, card)
        {
            let drag = Drag { source: o.id.clone(), from: (column, card), card: held.clone() };
            ctx.data_mut(|d| d.insert_temp(drag_id(), drag));
        }
        if press.double_clicked() {
            let cursor = Cursor { spot, write: true, ..Cursor::default() };
            ctx.data_mut(|d| d.insert_temp(cursor_id(), cursor));
            self.begin_edit(&o.id);
        } else if press.clicked() {
            self.active = None;
            self.select_only(&o.id);
        }
    }

    /// Draws the card that the pointer holds, and puts it down where the button goes up.
    pub(in crate::app) fn carry_card(&mut self, ui: &Ui) {
        let ctx = ui.ctx();
        let Some(drag) = ctx.data(|d| d.get_temp::<Drag>(drag_id())) else { return };
        let (down, released, at) =
            ctx.input(|i| (i.pointer.primary_down(), i.pointer.primary_released(), i.pointer.latest_pos()));
        if down && !released {
            paint_ghost(ctx, &drag.card, self.doc.current().camera.zoom as f32);
            return;
        }
        ctx.data_mut(|d| d.remove::<Drag>(drag_id()));
        // Not through a bar or a menu that is over the board.
        if let Some(p) = at.filter(|p| released && ctx.layer_id_at(*p) == Some(ui.layer_id())) {
            self.drop_card(drag, p);
        }
    }

    fn board_of(&self, id: &str) -> Option<Board> {
        match &self.doc.current().object(id)?.content {
            Content::Board(board) => Some(board.clone()),
            _ => None,
        }
    }

    /// Takes a card from one board and puts it into another, in one step. Returns where it is.
    fn pass_card(
        &mut self,
        source: &str,
        from: (usize, usize),
        target: &str,
        column: usize,
        before: usize,
    ) -> Option<Spot> {
        let (mut left, mut into) = (self.board_of(source)?, self.board_of(target)?);
        let card = left.take(from.0, from.1)?;
        let spot = into.insert(column, before, card);
        self.set_contents(vec![
            (source.to_owned(), Content::Board(left)),
            (target.to_owned(), Content::Board(into)),
        ]);
        Some(spot)
    }

    /// Opens a board with the keyboard where `cursor` says.
    fn open_board(&mut self, id: &str, cursor: Cursor) {
        self.end_edit();
        self.ctx.data_mut(|d| d.insert_temp(cursor_id(), cursor));
        self.begin_edit(id);
    }

    /// Puts a held card where it was let go, if a board is there, in one step.
    pub(super) fn drop_card(&mut self, drag: Drag, p: Pos2) {
        let Some(target) = self.item_under(p) else { return };
        if self.board_of(&target).is_none() {
            return;
        }
        let Some(o) = self.doc.current().object(&target) else { return };
        let r = self.screen_rect(o.rect);
        let edited = self.editing.as_ref().is_some_and(|e| e.id == target);
        let scroll: Option<Vec<f32>> = self.ctx.data(|d| d.get_temp(scroll_id()));
        let scroll = scroll.filter(|_| edited).unwrap_or_default();
        // What an edit still holds back is done before the boards are read.
        self.end_edit();
        let Some(mut into) = self.board_of(&target) else { return };
        let places = Places::of(&into, r, self.doc.current().camera.zoom as f32);
        let Some((column, before)) = places.slot(&into, p, &scroll) else { return };
        // It may have changed since it was taken.
        let from = self.board_of(&drag.source);
        if from.as_ref().and_then(|b| b.card(drag.from.0, drag.from.1)) != Some(&drag.card) {
            return;
        }
        let spot = if drag.source == target {
            let spot = into.move_card(drag.from, column, before);
            self.set_contents(vec![(target.clone(), Content::Board(into))]);
            spot
        } else {
            self.pass_card(&drag.source, drag.from, &target, column, before)
        };
        if let Some(spot) = spot.filter(|_| edited) {
            self.open_board(&target, Cursor { spot, scroll, ..Cursor::default() });
        }
    }

    /// Moves the card at `spot` to the nearest board on that side, and the keyboard with it.
    pub(super) fn send_card(&mut self, source: &str, at: Spot, right: bool) {
        self.end_edit();
        let w = self.doc.current();
        let Some(here) = w.object(source).map(|o| o.rect.center().x) else { return };
        let beside = w.objects.iter().filter(|o| {
            let x = o.rect.center().x;
            let side = if right { x > here } else { x < here };
            let shown = !w.is_collapsed(o.group.as_deref());
            side && shown && o.id != source && matches!(o.content, Content::Board(_))
        });
        let away = |o: &&Object| (o.rect.center().x - here).abs();
        let target = beside.min_by(|a, b| away(a).total_cmp(&away(b))).map(|o| o.id.clone());
        let moved = target.and_then(|target| {
            let column = if right { 0 } else { self.board_of(&target)?.columns().len() - 1 };
            let card = at.card?;
            let to = self.pass_card(source, (at.column, card), &target, column, card)?;
            Some((target, to))
        });
        match moved {
            Some((target, spot)) => {
                let from = Some((source.to_owned(), at));
                self.open_board(&target, Cursor { spot, from, ..Cursor::default() });
            }
            // There is no board to go to.
            None => self.open_board(source, Cursor { spot: at, ..Cursor::default() }),
        }
    }

    /// Takes back the move that brought the keyboard here, and goes back with the card.
    pub(super) fn undo_arrival(&mut self, source: &str, spot: Spot) {
        self.end_edit();
        // Now, and not with the actions of the next frame, which would end the edit that begins here.
        self.run(Action::Undo);
        self.open_board(source, Cursor { spot, ..Cursor::default() });
    }
}
