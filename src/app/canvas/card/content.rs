//! Body of a terminal frame: the terminal, or what replaces it.

use std::time::Duration;

use alacritty_terminal::grid::Dimensions;
use eframe::egui::{self, Align, Align2, Painter, Pos2, Rect, Shape, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::app::status::{Kind as StatusKind, Status};
use crate::app::widgets::{BUTTON, elided, line, measure, text};
use crate::app::{App, CliState, HEADER, PAD, Start};
use crate::geometry::Detail;
use crate::model::Session;
use crate::terminal::render::{CursorLook, Spec, cell_size, last_content_row};
use crate::theme::size::{self, Size};
use crate::theme::{self, border, radius, space};

/// What a button inside a frame adds to the width of its label.
const BUTTON_SIDES: f32 = 2.0 * space::M;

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
        let body = Rect::from_min_max(pos2(r.left() + 1.0, r.top() + header + 1.0), r.max - Vec2::splat(1.0));
        if self.terminal(&s.id).is_none() {
            self.paint_placeholder(ui, p, s, body, status);
            return;
        }
        let ended = status.kind == StatusKind::Exited && !self.live[&s.id].running();
        let ppp = p.ctx().pixels_per_point();
        let z = self.zoom();
        let snap = |v: f32| (v * ppp).round() / ppp;
        let keyboard = active && self.keyboard_target(ui.ctx()).is_some() && ui.input(|i| i.focused);
        let clip = p.with_clip_rect(body.intersect(area));
        let origin;
        let live = self.live.get_mut(&s.id).expect("checked above");
        let term = live.term.as_ref().expect("checked above");
        let grid = term.size();
        let spec = if level == Detail::Interactive {
            origin = pos2(snap(r.left() + PAD as f32 * z), snap(r.top() + (HEADER + PAD) as f32 * z));
            let cursor = match (ended, keyboard) {
                (true, _) => CursorLook::None,
                (_, true) => CursorLook::Solid,
                _ => CursorLook::Hollow,
            };
            Spec::new(self.cell * z, self.ratio, ppp, grid.rows.into(), grid.cols.into(), cursor)
        } else {
            // Readable excerpt: the newest lines at a fixed, legible size.
            let inner = body.shrink(space::S);
            let cell = cell_size(size::CAPTION.points(), self.ratio).max(self.cell * z);
            let rows = ((inner.height() / cell.y) as usize).clamp(1, grid.rows.into());
            let cols = ((inner.width() / cell.x).ceil() as usize).clamp(1, grid.cols.into());
            origin = pos2(snap(inner.left()), snap(inner.top()));
            let mut spec = Spec::new(cell, self.ratio, ppp, rows, cols, CursorLook::None);
            spec.first = (term.with(|t| last_content_row(t)) + 1).saturating_sub(rows);
            spec
        };
        let moving = level == Detail::Interactive
            && (self.flight.is_some()
                || self.zoom_goal.is_some()
                || self.camera_moved.elapsed() < Duration::from_millis(90));
        let generation = term.generation();
        let mesh = live.mesh.get(origin, generation, spec, moving, &mut self.glyphs, &self.ctx, term);
        clip.add(Shape::Mesh(mesh));
        let (offset, history) = term.with(|t| (t.grid().display_offset(), t.grid().history_size()));
        if offset > 0 {
            scroll_mark(&clip, body, offset, history, grid.rows.into());
        }
        if keyboard {
            self.place_ime(ui, s, body);
        }
        if ended {
            self.paint_ended(ui, p, s, body, status);
        }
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

    fn paint_placeholder(&mut self, ui: &mut Ui, p: &Painter, s: &Session, body: Rect, status: &Status) {
        let p = p.with_clip_rect(body.intersect(p.clip_rect()));
        let c = body.center();
        let width = body.width() - 2.0 * space::L;
        let row = |y: f32, t: &str, size: Size, color| {
            let g = elided(&p, t, theme::ui_font(size), color, width);
            p.galley(pos2(c.x - g.size().x / 2.0, y - g.size().y / 2.0), g, color);
        };
        match status.kind {
            StatusKind::Launching => {
                row(c.y, &format!("Opening {}", s.kind.label()), size::BODY, theme::SECONDARY)
            }
            StatusKind::Failed => {
                row(c.y - 26.0, "This terminal could not start", size::STRONG, theme::TEXT);
                row(c.y - 4.0, &status.reason, size::SMALL, theme::SECONDARY);
                let missing = s.kind.is_claude() && matches!(self.cli, CliState::Missing);
                let buttons: &[&str] = if missing { &["Try again", "Settings"] } else { &["Try again"] };
                self.button_row(ui, s, pos2(c.x, c.y + 30.0), Align::Center, buttons);
            }
            _ => {
                row(c.y - 24.0, "Not running", size::STRONG, theme::TEXT);
                if let Some(d) = &s.cwd {
                    row(c.y - 3.0, &d.display().to_string(), size::SMALL, theme::MUTED);
                }
                let buttons: &[&str] = if s.kind.is_claude() && s.conversation.is_some() {
                    &["Resume conversation", "Start new"]
                } else {
                    &["Start"]
                };
                self.button_row(ui, s, pos2(c.x, c.y + 28.0), Align::Center, buttons);
            }
        }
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
            theme::SECONDARY,
            bar.width() * 0.4,
        );
        let resume = s.kind.is_claude() && s.conversation.is_some();
        let buttons: &[&str] = if resume { &["Resume conversation", "Start new"] } else { &["Restart"] };
        self.button_row(ui, s, pos2(bar.right() - space::M, bar.center().y), Align::Max, buttons);
    }

    /// Row of text buttons inside a frame, centred on `at` or ending there.
    fn button_row(&mut self, ui: &mut Ui, s: &Session, at: Pos2, align: Align, labels: &[&'static str]) {
        let font = theme::ui_font(size::BODY);
        let p = ui.painter().clone();
        let widths: Vec<f32> = labels.iter().map(|l| measure(&p, l, font.clone()) + BUTTON_SIDES).collect();
        let total: f32 = widths.iter().sum::<f32>() + space::S * (labels.len() as f32 - 1.0);
        let mut x = at.x - if align == Align::Max { total } else { total / 2.0 };
        for (i, (label, w)) in labels.iter().zip(widths).enumerate() {
            let r = Rect::from_min_size(pos2(x, at.y - BUTTON.y / 2.0), vec2(w, BUTTON.y));
            x += w + space::S;
            let resp = self.frame_button(ui, r, &s.id, label);
            let (fill, ink) =
                if i == 0 { (theme::TEXT, theme::CANVAS) } else { (theme::RAISED, theme::TEXT) };
            p.rect_filled(r, radius::CONTROL, if resp.hovered() { fill.gamma_multiply(0.88) } else { fill });
            if i > 0 {
                let edge = line(p.ctx(), border::NORMAL, theme::BORDER_HOVER);
                p.rect_stroke(r, radius::CONTROL, edge, StrokeKind::Inside);
            }
            p.text(r.center(), Align2::CENTER_CENTER, label, font.clone(), ink);
            if resp.clicked() {
                self.active = Some(s.id.clone());
                match *label {
                    "Resume conversation" => self.start(&s.id, Start::Resume),
                    "Settings" => self.actions.push(crate::settings::Action::Settings),
                    "Try again" => {
                        if s.kind.is_claude() {
                            self.find_cli();
                        }
                        self.start(
                            &s.id,
                            if s.conversation.is_some() { Start::Resume } else { Start::Fresh },
                        );
                    }
                    _ => self.start(&s.id, Start::Fresh),
                }
                self.ctx.request_repaint();
            }
        }
    }
}

/// Position in the scrollback, shown only while looking at history.
fn scroll_mark(p: &Painter, body: Rect, offset: usize, history: usize, rows: usize) {
    let total = (history + rows) as f32;
    let height = (body.height() * rows as f32 / total).max(18.0);
    let top = body.top() + (body.height() - height) * (1.0 - offset as f32 / history.max(1) as f32);
    let r = Rect::from_min_size(pos2(body.right() - 6.0, top), vec2(3.0, height));
    p.rect_filled(r, radius::MARK, theme::BORDER_HOVER);
}
