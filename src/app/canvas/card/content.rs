//! Body of a terminal frame: the terminal, or what replaces it.

use alacritty_terminal::grid::Dimensions;
use eframe::egui::{self, Align, Painter, Rect, Shape, Ui, pos2, vec2};

use super::{action, preview};
use crate::app::status::{Kind as StatusKind, Status};
use crate::app::widgets::{elided, line, text};
use crate::app::{App, CliState};
use crate::geometry::Detail;
use crate::model::Session;
use crate::terminal::Emulator;
use crate::terminal::render::{CursorLook, Spec};
use crate::theme::size::{self, Size};
use crate::theme::{self, border, radius, space};

/// Under these heights of its body, a preview without a terminal has no title, then nothing but its button.
const TWO_LINES: f32 = 92.0;
const ONLY_BUTTON: f32 = 62.0;
/// Shown while output arrives below the lines in view.
pub(super) const BELOW: &str = "New output below";

impl App {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_content(
        &mut self,
        ui: &mut Ui,
        p: &Painter,
        area: Rect,
        s: &Session,
        r: Rect,
        header: f32,
        level: Detail,
        status: &Status,
        active: bool,
    ) {
        let body = super::body(r, header);
        if self.terminal(&s.id).is_none() {
            self.paint_placeholder(ui, p, s, body, level, status);
            return;
        }
        let ended = status.kind == StatusKind::Exited && !self.live[&s.id].running();
        let keyboard = active && self.keyboard_target(ui.ctx()).is_some() && ui.input(|i| i.focused);
        let clip = p.with_clip_rect(body.intersect(area));
        let scroll = if level == Detail::Interactive {
            let cursor = match (ended, keyboard) {
                (true, _) => CursorLook::None,
                (_, true) => CursorLook::Solid,
                _ => CursorLook::Hollow,
            };
            self.paint_terminal(&clip, s, r, cursor);
            self.terminal(&s.id).expect("checked above").with(|t| Scroll::of(t))
        } else {
            self.paint_excerpt(&clip, s, r)
        };
        if scroll.offset > 0 {
            scroll_mark(&clip, body, scroll);
        }
        let below = level == Detail::Interactive
            && scroll.offset > 0
            && self.terminal(&s.id).is_some_and(|t| t.output_below());
        if below {
            // Above the bar of an ended program.
            let up = if ended { 66.0 } else { 22.0 };
            let at = pos2(body.center().x, body.bottom() - up);
            self.button_row(ui, s, at, Align::Center, false, &[BELOW]);
        }
        if keyboard {
            self.place_ime(ui, s, body);
        }
        if ended && level == Detail::Interactive {
            self.paint_ended(ui, p, s, body, status);
        }
    }

    fn paint_terminal(&mut self, p: &Painter, s: &Session, r: Rect, cursor: CursorLook) {
        let (ppp, origin, flying) =
            (p.ctx().pixels_per_point(), self.content_origin(s), self.camera_flying());
        let cell = self.cell * self.zoom();
        let live = self.live.get_mut(&s.id).expect("it has a terminal");
        let term = live.term.as_ref().expect("it has a terminal");
        let grid = term.size();
        let spec = Spec::new(cell, self.ratio, ppp, grid.rows.into(), grid.cols.into(), cursor);
        let generation = term.generation();
        let mesh = live.mesh.get(origin, generation, spec, flying, &mut self.glyphs, &self.ctx, term);
        let mut p = p.clone();
        let from = preview::origin(r, ppp);
        if let Some((excerpt, part)) = self.canvas.previews.leaving(live.run, from, self.glyphs.epoch()) {
            let mut old = p.clone();
            old.multiply_opacity(1.0 - part);
            old.add(Shape::Mesh(excerpt));
            p.multiply_opacity(part);
            p.ctx().request_repaint();
        }
        p.add(Shape::Mesh(mesh));
    }

    /// Tells the input method where the cursor is, which also enables composition.
    fn place_ime(&self, ui: &Ui, s: &Session, body: Rect) {
        let Some(t) = self.terminal(&s.id) else { return };
        let at = t.with(|t| t.grid().cursor.point);
        let cell = self.cell * self.zoom();
        let min = self.content_origin(s) + vec2(at.column.0 as f32 * cell.x, at.line.0 as f32 * cell.y);
        ui.ctx().output_mut(|o| {
            o.ime = Some(egui::output::IMEOutput {
                purpose: egui::IMEPurpose::Terminal,
                rect: body,
                cursor_rect: Rect::from_min_size(min, cell),
                should_interrupt_composition: false,
            });
        });
    }

    fn paint_placeholder(
        &mut self,
        ui: &mut Ui,
        p: &Painter,
        s: &Session,
        body: Rect,
        level: Detail,
        status: &Status,
    ) {
        let p = p.with_clip_rect(body.intersect(p.clip_rect()));
        let c = body.center();
        let width = body.width() - 2.0 * space::L;
        let row = |y: f32, t: &str, size: Size, color| {
            let g = elided(&p, t, theme::ui_font(size), color, width);
            p.galley(pos2(c.x - g.size().x / 2.0, y - g.size().y / 2.0), g, color);
        };
        let (title, reason, color, buttons): (_, _, _, &[&str]) = match status.kind {
            StatusKind::Launching => {
                row(c.y, &format!("Opening {}", s.kind.label()), size::BODY, theme::SECONDARY);
                return;
            }
            StatusKind::Failed => {
                let missing = s.kind.is_claude() && matches!(self.cli, CliState::Missing);
                let buttons: &[&str] = if missing { &["Try again", "Settings"] } else { &["Try again"] };
                ("This terminal could not start", Some(status.reason.clone()), theme::SECONDARY, buttons)
            }
            _ => {
                let buttons: &[&str] =
                    if action::resumes(s) { &["Resume conversation", "Start new"] } else { &["Start"] };
                ("Not running", s.cwd.as_ref().map(|d| d.display().to_string()), theme::MUTED, buttons)
            }
        };
        let one = action::offer(s, status);
        let preview = level == Detail::Preview;
        let buttons = if preview { one.as_slice() } else { buttons };
        // The header of a small preview says the title too. The button is the last to go.
        let (title, reason) = match body.height() {
            h if preview && h < ONLY_BUTTON => (None, None),
            h if preview && h < TWO_LINES => (None, reason),
            _ => (Some(title), reason),
        };
        let middle = match (&title, &reason) {
            (Some(_), _) => c.y + 28.0,
            (None, Some(_)) => c.y + 10.0,
            (None, None) => c.y,
        };
        if let Some(title) = title {
            row(middle - 53.0, title, size::STRONG, theme::TEXT);
        }
        if let Some(reason) = reason {
            row(middle - 31.0, &reason, size::SMALL, color);
        }
        self.button_row(ui, s, pos2(c.x, middle), Align::Center, !preview, buttons);
    }

    fn paint_ended(&mut self, ui: &mut Ui, p: &Painter, s: &Session, body: Rect, status: &Status) {
        let bar = Rect::from_min_max(pos2(body.left(), body.bottom() - 44.0), body.max);
        if bar.top() < body.top() {
            return;
        }
        p.rect_filled(bar, 0.0, theme::HEADER);
        p.hline(bar.x_range(), bar.top(), line(p.ctx(), border::NORMAL, theme::BORDER));
        text(
            p,
            pos2(bar.left() + space::M, bar.center().y),
            &status.describe(),
            theme::ui_font(size::BODY),
            status.color(),
            bar.width() * 0.4,
        );
        let buttons: &[&str] =
            if action::resumes(s) { &["Resume conversation", "Start new"] } else { &["Restart"] };
        self.button_row(ui, s, pos2(bar.right() - space::M, bar.center().y), Align::Max, true, buttons);
    }
}

/// Which lines of a terminal are in view.
#[derive(Clone, Copy, Default)]
pub(super) struct Scroll {
    offset: usize,
    history: usize,
    rows: usize,
}

impl Scroll {
    pub fn of(t: &Emulator) -> Self {
        let g = t.grid();
        Self { offset: g.display_offset(), history: g.history_size(), rows: g.screen_lines() }
    }
}

/// Position in the scrollback, shown only while looking at history.
fn scroll_mark(p: &Painter, body: Rect, Scroll { offset, history, rows }: Scroll) {
    let total = (history + rows) as f32;
    let height = (body.height() * rows as f32 / total).max(18.0);
    let top = body.top() + (body.height() - height) * (1.0 - offset as f32 / history.max(1) as f32);
    let r = Rect::from_min_size(pos2(body.right() - 6.0, top), vec2(3.0, height));
    p.rect_filled(r, radius::MARK, theme::BORDER_HOVER);
}
