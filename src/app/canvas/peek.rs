//! A look at the terminal under the pointer while keys are held. The panel is only painted: it is no area
//! that could take a press or the keyboard, and the camera, the selection and the terminals stay as they are.

use std::sync::Arc;

use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::term::TermMode;
use eframe::egui::emath::GuiRounding;
use eframe::egui::{
    Context, CornerRadius, Event, Id, Key, LayerId, Mesh, Modifiers, Order, Painter, Pos2, RawInput, Rect,
    Shape, StrokeKind, Ui, Vec2, pos2, vec2,
};
use serde::{Deserialize, Serialize};

use super::card::CADENCE;
use super::input::{Gesture, notches};
use crate::app::App;
use crate::app::controls::{field, segmented};
use crate::app::status::Status;
use crate::app::widgets::{hint, line, measure, sign, text};
use crate::geometry::Detail;
use crate::terminal::Terminal;
use crate::terminal::render::{CursorLook, Glyphs, Spec, build, cell_size, excerpt};
use crate::theme::{self, border, icon, radius, size, space};

/// Seconds that the keys are held before the panel shows. Those of a shortcut are down for less.
const DELAY: f64 = 0.15;
/// Most of the window that the panel takes, in each direction.
const SHARE: f32 = 0.8;
/// Room for a name and a state.
const NARROWEST: f32 = 280.0;
const HEADER: f32 = icon::HIT;

/// What is held to look at a terminal. A bare modifier sends nothing to a program.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeekKey {
    Off,
    RightCtrl,
    /// Also stands for a choice of a later build.
    #[default]
    #[serde(other)]
    CtrlShift,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub key: PeekKey,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Hold {
    #[default]
    Released,
    /// Nothing else was pressed since this time of the window.
    Since(f64),
    /// They were part of something else, a shortcut or a zoom. Counts until they are released.
    Spent,
}

#[derive(Default)]
pub struct Peek {
    modifiers: Modifiers,
    right_ctrl: bool,
    hold: Hold,
    /// What a bar has under the pointer in this frame.
    pointed: Option<String>,
    panel: Option<Panel>,
}

struct Panel {
    id: String,
    /// Where the pointer met this terminal. The panel stays beside it.
    at: Pos2,
    rect: Rect,
    /// Part of a line that the wheel has turned.
    wheel: f32,
    /// Lines between the newest one and the last one in the panel.
    up: usize,
    /// Lines above the screen of the terminal when it was last drawn.
    history: usize,
    /// The terminal showed a full-screen program, which has no lines above it.
    full_screen: bool,
    mesh: Option<(Look, Arc<Mesh>)>,
}

/// What a mesh depends on: content, glyphs, look, place, and how far back it is.
type Look = (u64, u64, Spec, Pos2, usize);

impl Peek {
    /// The user is looking around: the pointer means nothing to a program.
    pub(super) fn held(&self) -> bool {
        matches!(self.hold, Hold::Since(_))
    }

    fn holds(&self, key: PeekKey) -> bool {
        let Modifiers { ctrl, shift, alt, .. } = self.modifiers;
        match key {
            PeekKey::Off => false,
            PeekKey::CtrlShift => ctrl && shift && !alt,
            PeekKey::RightCtrl => self.right_ctrl && ctrl && !shift && !alt,
        }
    }

    fn follow(&mut self, e: &Event, key: PeekKey, now: f64) {
        let mut other = false;
        match e {
            Event::ModifiersChanged(m) => self.modifiers = *m,
            Event::Key { key, physical_key, pressed, .. } => match physical_key.unwrap_or(*key) {
                Key::ControlRight => self.right_ctrl = *pressed,
                Key::ControlLeft | Key::ShiftLeft | Key::ShiftRight => {}
                _ => other = *pressed,
            },
            Event::PointerButton { pressed, .. } => other = *pressed,
            Event::MouseWheel { .. } | Event::Zoom(_) => other = true,
            _ => {}
        }
        self.hold = match self.hold {
            _ if !self.holds(key) => Hold::Released,
            _ if other => Hold::Spent,
            Hold::Released => Hold::Since(now),
            held => held,
        };
    }
}

impl Panel {
    fn new(id: String, at: Pos2) -> Self {
        Self { id, at, rect: Rect::NOTHING, wheel: 0.0, up: 0, history: 0, full_screen: false, mesh: None }
    }

    /// Paints the lines that fit, without a change to the terminal: where its own view is scrolled to is
    /// put back before anyone else can read it.
    fn show(&mut self, p: &Painter, origin: Pos2, term: &Terminal, spec: Spec, glyphs: &mut Glyphs) {
        let (generation, epoch) = (term.generation(), glyphs.epoch());
        let look = |up| (generation, epoch, spec, origin, up);
        if self.wheel.trunc() == 0.0
            && let Some((_, mesh)) = self.mesh.as_ref().filter(|(l, _)| *l == look(self.up))
        {
            p.add(Shape::Mesh(mesh.clone()));
            return;
        }
        let mesh = term.with(|t| {
            let own = t.grid().display_offset() as i32;
            t.grid_mut().scroll_display(Scroll::Bottom);
            let (screen, history) = (t.grid().screen_lines(), t.grid().history_size());
            // Rows without content at the end of the screen are the first to go.
            let last = excerpt(t.grid(), 1, usize::MAX, usize::MAX).pop().unwrap_or(0);
            let last = last.max(t.grid().cursor.point.line.0.max(0) as usize);
            let below = (last + 1).max(spec.rows).min(screen) - spec.rows;
            let full_screen = t.mode().contains(TermMode::ALT_SCREEN);
            if full_screen != self.full_screen {
                (self.full_screen, self.up) = (full_screen, 0);
            } else if self.up > 0 {
                // The same lines stay in view while new ones come, until the history is full: the terminal
                // does not count the lines that it drops.
                self.up += history.saturating_sub(self.history);
            }
            self.history = history;
            let turned = self.wheel.trunc();
            self.wheel -= turned;
            self.up = self.up.saturating_add_signed(turned as isize).min(history + below);
            t.grid_mut().scroll_display(Scroll::Delta(self.up.saturating_sub(below) as i32));
            let first = below.saturating_sub(self.up);

            let look = look(self.up);
            let mut mesh = build(t, first..first + spec.rows, &spec, glyphs, p.ctx());
            mesh.translate(origin.to_vec2());
            let mesh = Arc::new(mesh);
            t.grid_mut().scroll_display(Scroll::Bottom);
            t.grid_mut().scroll_display(Scroll::Delta(own));
            self.mesh = Some((look, mesh.clone()));
            mesh
        });
        p.add(Shape::Mesh(mesh));
    }
}

/// Beside the pointer, on the side with more room when it does not fit on the right.
fn beside(at: Pos2, size: Vec2, window: Rect) -> Rect {
    let (right, left) = (at.x + space::L, at.x - space::L - size.x);
    let fits = right + size.x <= window.right() || window.right() - at.x >= at.x - window.left();
    let within = |v: f32, lo: f32, hi: f32| v.min(hi).max(lo);
    let x = within(if fits { right } else { left }, window.left(), window.right() - size.x);
    let y = within(at.y - HEADER, window.top(), window.bottom() - size.y);
    Rect::from_min_size(pos2(x, y), size)
}

impl App {
    /// The terminal in the panel, and where the panel is.
    #[doc(hidden)]
    pub fn peeked(&self) -> Option<(&str, Rect)> {
        self.canvas.peek.panel.as_ref().map(|p| (p.id.as_str(), p.rect))
    }

    /// Called by a bar for the terminal that it has under the pointer, in each frame.
    pub(in crate::app) fn peek_at(&mut self, id: &str) {
        if self.canvas.peek.held() {
            self.canvas.peek.pointed = Some(id.to_owned());
        }
    }

    /// Follows the keys, and takes the wheel for the panel.
    pub(in crate::app) fn watch_peek(&mut self, input: &mut RawInput) {
        let (key, now) = (self.settings.blocks.peek.key, input.time.unwrap_or_default());
        let peek = &mut self.canvas.peek;
        input.events.retain(|e| {
            if let (Hold::Since(_), Some(panel)) = (peek.hold, &mut peek.panel) {
                match e {
                    Event::MouseWheel { unit, delta, .. } => {
                        panel.wheel += notches(*unit, *delta).y * 3.0;
                        return false;
                    }
                    Event::Zoom(_) => return false,
                    _ => {}
                }
            }
            peek.follow(e, key, now);
            true
        });
        if !input.focused {
            // Another window gets the releases.
            (peek.modifiers, peek.right_ctrl, peek.hold) = (Modifiers::NONE, false, Hold::Released);
        }
    }

    pub(in crate::app) fn draw_peek(&mut self, ctx: &Context) {
        let pointed = self.canvas.peek.pointed.take();
        let last = self.canvas.peek.panel.take();
        let Hold::Since(since) = self.canvas.peek.hold else { return };
        let (now, at, down) = ctx.input(|i| (i.time, i.pointer.latest_pos(), i.pointer.any_down()));
        let left = since + DELAY - now;
        if left > 0.0 {
            ctx.request_repaint_after_secs(left as f32);
            return;
        }
        let busy = down || self.dialog.is_some() || !matches!(self.canvas.gesture, Gesture::None);
        let Some(at) = at.filter(|_| !busy) else { return };
        let Some(id) = pointed.or_else(|| self.card_under(ctx, at)) else { return };
        let Some((_, s)) = self.doc.locate(&id) else { return };
        let (name, status) = (s.name.clone(), self.status(s));
        let mut panel = last.filter(|p| p.id == id).unwrap_or_else(|| Panel::new(id, at));
        self.paint_peek(ctx, &mut panel, &name, &status);
        self.canvas.peek.panel = Some(panel);
    }

    /// The terminal of a card, unless it is the one in use and can be read where it is.
    fn card_under(&self, ctx: &Context, at: Pos2) -> Option<String> {
        if ctx.layer_id_at(at) != Some(LayerId::background()) {
            return None;
        }
        let id = self.item_under(at)?;
        let in_use = self.active.as_ref() == Some(&id) && self.detail_of(&id) == Detail::Interactive;
        (!in_use).then_some(id)
    }

    fn paint_peek(&mut self, ctx: &Context, panel: &mut Panel, name: &str, status: &Status) {
        let ppp = ctx.pixels_per_point();
        let window = ctx.content_rect();
        let most = window.size() * SHARE;
        let live = self.live.get(&panel.id);
        let term = live.and_then(|l| l.term.as_deref());
        let around = vec2(2.0 * space::S, HEADER + 2.0 * space::S);
        let mut full = vec2(NARROWEST, HEADER);
        let spec = term.map(|t| {
            let (grid, room) = (t.size(), most - around);
            let (cols, rows) = (f32::from(grid.cols), f32::from(grid.rows));
            // All of the terminal when that can be read, else what fits.
            let fit = (room.x / (cols * self.cell.x)).min(room.y / (rows * self.cell.y)).min(1.0);
            let cell = (self.cell * fit).max(cell_size(size::CAPTION.points(), self.ratio));
            let fitting = |room: f32, cell: f32, all: f32| (room / cell + 0.01).floor().clamp(1.0, all);
            let (cols, rows) = (fitting(room.x, cell.x, cols), fitting(room.y, cell.y, rows));
            full = (vec2(cols, rows) * cell + around).max(full);
            let cursor = if t.pty().is_running() { CursorLook::Hollow } else { CursorLook::None };
            Spec::new(cell, self.ratio, ppp, rows as usize, cols as usize, cursor)
        });
        let r = beside(panel.at, full.min(most), window.shrink(space::S));
        let r = Rect::from_min_size(r.min.round_to_pixels(ppp), r.size());
        panel.rect = r;

        let p = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("peek"))).with_clip_rect(r);
        p.rect_filled(r, radius::PANEL, theme::TERMINAL);
        if let (Some(t), Some(spec)) = (term, spec) {
            // A card in use keeps the faster pace that it has.
            if live.is_none_or(|l| l.detail != Some(Detail::Interactive)) {
                t.set_cadence(CADENCE);
            }
            let origin = (r.min + vec2(space::S, HEADER + space::S)).round_to_pixels(ppp);
            panel.show(&p, origin, t, spec, &mut self.glyphs);
        }
        let header = Rect::from_min_size(r.min, vec2(r.width(), HEADER));
        // Alone when the terminal does not run.
        let all = CornerRadius::from(radius::PANEL);
        let corners = if term.is_some() { CornerRadius { sw: 0, se: 0, ..all } } else { all };
        p.rect_filled(header, corners, theme::HEADER);
        if term.is_some() {
            p.hline(header.x_range(), header.bottom(), line(ctx, border::NORMAL, theme::BORDER));
        }
        p.rect_stroke(r, radius::PANEL, line(ctx, border::NORMAL, theme::BORDER_HOVER), StrokeKind::Inside);

        let y = header.center().y;
        let small = theme::ui_font(size::SMALL);
        let mut end = header.right() - space::M;
        if panel.up > 0 {
            let up = format!("{} lines up", panel.up);
            end -= measure(&p, &up, small.clone());
            text(&p, pos2(end, y), &up, small.clone(), theme::SECONDARY, f32::INFINITY);
            end -= space::M;
        }
        let mut x = header.left() + space::S;
        sign(&p, pos2(x, y), status.kind.icon(), status.color());
        x += icon::TEXT + space::S;
        // The state keeps its place beside a long name.
        let state = status.describe();
        let wide = measure(&p, &state, small.clone()).min((end - x) / 2.0);
        x += text(&p, pos2(x, y), name, theme::semibold(size::BODY), theme::TEXT, end - x - wide - space::S);
        text(&p, pos2(x + space::S, y), &state, small, status.color(), end - x - space::S);
    }

    pub(in crate::app) fn peek_block(&mut self, ui: &mut Ui) {
        ui.add_space(space::S);
        field(ui, "Look while holding", |ui| {
            let keys = [
                (PeekKey::CtrlShift, "Ctrl+Shift"),
                (PeekKey::RightCtrl, "Right Ctrl"),
                (PeekKey::Off, "Off"),
            ];
            segmented(ui, &mut self.settings.blocks.peek.key, &keys, None);
        });
        hint(ui, "Shows the terminal under the pointer without going there. Typing stays where it is.");
        if self.settings.blocks.peek.key == PeekKey::CtrlShift {
            hint(ui, "Windows can also use Ctrl+Shift to change the keyboard layout.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_of_a_later_build_is_the_default() {
        let read = |s: &str| serde_json::from_str::<Preferences>(s).unwrap().key;
        assert_eq!(read(r#"{"key":"right_ctrl"}"#), PeekKey::RightCtrl);
        assert_eq!(read(r#"{"key":"off"}"#), PeekKey::Off);
        assert_eq!(read(r#"{"key":"caps_lock"}"#), PeekKey::CtrlShift);
        assert_eq!(read("{}"), PeekKey::CtrlShift);
        let saved = serde_json::to_string(&Preferences::default()).unwrap();
        assert_eq!(saved, r#"{"key":"ctrl_shift"}"#);
    }

    #[test]
    fn the_panel_goes_to_the_side_with_room() {
        let window = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
        let size = vec2(400.0, 300.0);
        let right = beside(pos2(100.0, 200.0), size, window);
        assert!(right.left() > 100.0 && right.y_range().contains(200.0), "{right:?}");
        let left = beside(pos2(900.0, 590.0), size, window);
        assert!(left.right() < 900.0 && window.contains_rect(left), "{left:?}");
        // No side has room: it covers the pointer and stays in the window.
        let wide = beside(pos2(450.0, 10.0), vec2(800.0, 480.0), window);
        assert!(window.contains_rect(wide), "{wide:?}");
    }
}
