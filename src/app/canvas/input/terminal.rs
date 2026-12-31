//! Pointer input that belongs to a terminal: selection, reports, scrolling and links.

use std::time::Duration;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point as Cell, Side};
use alacritty_terminal::selection::SelectionType;
use alacritty_terminal::term::TermMode;
use eframe::egui::{Modifiers, Pos2, Ui, Vec2};

use super::Gesture;
use crate::app::App;
use crate::geometry::Detail;
use crate::terminal::input::{MouseEvent, encode_mouse};

impl App {
    /// Terminal cell under a screen position: viewport column and row, and the half of the cell.
    pub(super) fn cell_at(&self, id: &str, p: Pos2) -> Option<(usize, usize, Side)> {
        let s = self.doc.current().session(id)?;
        let size = self.terminal(id)?.size();
        let origin = self.content_origin(s);
        let cell = self.cell * self.zoom();
        let (x, y) = ((p.x - origin.x) / cell.x, (p.y - origin.y) / cell.y);
        let col = x.floor().clamp(0.0, f32::from(size.cols) - 1.0);
        let row = y.floor().clamp(0.0, f32::from(size.rows) - 1.0);
        let side = if x - col < 0.5 { Side::Left } else { Side::Right };
        Some((col as usize, row as usize, side))
    }

    pub(super) fn press_body(&mut self, id: &str, p: Pos2, clicks: u8, m: Modifiers) {
        let was_active = self.active.as_deref() == Some(id);
        if self.detail_of(id) != Detail::Interactive {
            if clicks == 2 {
                self.focus_session(id);
                return;
            }
            self.give_keyboard(id);
            self.select_only(id);
            self.raise(id);
            return;
        }
        self.give_keyboard(id);
        self.select_only(id);
        self.raise(id);
        let Some((col, row, side)) = self.cell_at(id, p) else { return };
        if m.ctrl && self.open_link(id, col, row) {
            return;
        }
        let Some(t) = self.terminal(id) else { return };
        let mode = t.mode();
        // The first click only activates, so it cannot press something inside the program.
        // Shift always selects text, even when the program tracks the mouse.
        if was_active && !m.shift && mode.intersects(TermMode::MOUSE_MODE) && t.pty().is_running() {
            if let Some(b) = encode_mouse(MouseEvent::Press(0), col, row, m, mode) {
                self.send(id, &b);
            }
            self.canvas.reported = Some((col, row));
            self.canvas.gesture = Gesture::Report { id: id.to_owned(), button: 0 };
            return;
        }
        if mode.intersects(TermMode::MOUSE_MODE) && !m.shift {
            return;
        }
        let kind = match clicks {
            1 => SelectionType::Simple,
            2 => SelectionType::Semantic,
            _ => SelectionType::Lines,
        };
        let at = grid_point(t, col, row);
        t.start_selection(kind, at, side);
        self.canvas.gesture = Gesture::Text { id: id.to_owned() };
    }

    pub(super) fn drag_text(&mut self, ui: &Ui, id: &str, p: Pos2) {
        let Some((col, row, side)) = self.cell_at(id, p) else { return };
        let Some(s) = self.doc.current().session(id) else { return };
        let body = self.screen_rect(s.rect);
        let top = self.content_origin(s).y;
        let Some(t) = self.terminal(id) else { return };
        if ui.input(|i| i.pointer.delta()) != Vec2::ZERO {
            t.update_selection(grid_point(t, col, row), side);
        }
        // Dragging past an edge scrolls.
        let lines = if p.y < top { 1 } else { -i32::from(p.y > body.bottom()) };
        if lines != 0 {
            t.scroll(lines);
            t.update_selection(grid_point(t, col, row), side);
            ui.ctx().request_repaint_after(Duration::from_millis(40));
        }
    }

    pub(super) fn report_motion(&mut self, id: &str, p: Pos2, e: MouseEvent, m: Modifiers) {
        let Some((col, row, _)) = self.cell_at(id, p) else { return };
        if self.canvas.reported == Some((col, row)) {
            return;
        }
        self.canvas.reported = Some((col, row));
        if matches!(e, MouseEvent::Move) && self.canvas.peek.held() {
            // The user is looking around. The release does not tell where the pointer went either.
            return;
        }
        if let Some(b) = self.terminal(id).and_then(|t| encode_mouse(e, col, row, m, t.mode()))
            && let Some(t) = self.terminal(id)
        {
            // Motion must not reset the scroll position the way typing does.
            let _ = t.pty().write(&b);
        }
    }

    pub(super) fn wheel_terminal(&mut self, id: &str, p: Pos2, notches: f32, m: Modifiers) {
        let Some(live) = self.live.get_mut(id) else { return };
        let Some(t) = &live.term else { return };
        let mode = t.mode();
        let to_program = !m.shift && t.pty().is_running();
        let mouse = to_program && mode.intersects(TermMode::MOUSE_MODE);
        let arrows = to_program && !mouse && mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL);
        live.wheel += if mouse { notches } else { notches * 3.0 };
        let steps = live.wheel.trunc();
        live.wheel -= steps;
        let steps = (steps as i32).clamp(-50, 50);
        if steps == 0 {
            return;
        }
        if mouse {
            let e = if steps > 0 { MouseEvent::WheelUp } else { MouseEvent::WheelDown };
            if let Some((col, row, _)) = self.cell_at(id, p)
                && let Some(b) = encode_mouse(e, col, row, m, mode)
            {
                self.send(id, &b.repeat(steps.unsigned_abs() as usize));
            }
        } else if arrows {
            let app = mode.contains(TermMode::APP_CURSOR);
            let key: &[u8] = match (steps > 0, app) {
                (true, true) => b"\x1bOA",
                (true, false) => b"\x1b[A",
                (false, true) => b"\x1bOB",
                (false, false) => b"\x1b[B",
            };
            self.send(id, &key.repeat(steps.unsigned_abs() as usize));
        } else {
            t.scroll(steps);
        }
    }

    /// Web address under a cell: an explicit terminal hyperlink, or plain text that looks like one.
    pub(super) fn link_at(&self, id: &str, col: usize, row: usize) -> Option<String> {
        let t = self.terminal(id)?;
        let url = t.with(|term| {
            let at = Line(row as i32 - term.grid().display_offset() as i32);
            let line = &term.grid()[at];
            if let Some(h) = line[Column(col)].hyperlink() {
                return Some(h.uri().to_owned());
            }
            let chars: Vec<char> = (0..term.columns()).map(|c| line[Column(c)].c).collect();
            let end = |c: char| c.is_whitespace() || c == '\0' || "\"'<>`|".contains(c);
            if end(chars[col]) {
                return None;
            }
            let start = chars[..col].iter().rposition(|c| end(*c)).map_or(0, |i| i + 1);
            let stop = chars[col..].iter().position(|c| end(*c)).map_or(chars.len(), |i| col + i);
            let word: String = chars[start..stop].iter().collect();
            let from = word.find("https://").or_else(|| word.find("http://"))?;
            Some(word[from..].trim_end_matches(['.', ',', ';', ':', ')', ']', '}', '!', '?']).to_owned())
        })?;
        crate::platform::shell::is_safe_url(&url).then_some(url)
    }

    fn open_link(&mut self, id: &str, col: usize, row: usize) -> bool {
        let Some(url) = self.link_at(id, col, row) else { return false };
        if !crate::platform::shell::open_url(&url) {
            self.error("The link could not be opened");
        }
        true
    }
}

fn grid_point(t: &crate::terminal::Terminal, col: usize, row: usize) -> Cell {
    let offset = t.with(|t| t.grid().display_offset());
    Cell::new(Line(row as i32 - offset as i32), Column(col))
}
