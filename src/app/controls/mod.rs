//! The controls of dialogs, menus and bars. All of them show the same states: rest, hover, pressed,
//! on, disabled with a reason, and the ring of the keyboard. The values are those of
//! `docs/orbit-2/DESIGN_SYSTEM.md`. Interface code uses these and not the widgets of egui.

mod blank;
mod button;
mod choice;
mod field;
mod form;
mod list;
mod menu;

use eframe::egui::{
    Color32, Context, Painter, PointerButton, Rect, Response, Sense, StrokeKind, Ui, UiBuilder, UiKind,
    UiStackInfo, Vec2, WidgetRect,
};

use super::widgets::line;
pub use super::widgets::panel;
use crate::theme::{self, border, radius};

pub use blank::Blank;
pub use button::{Button, DIALOG as DIALOG_BUTTON, icon_button, icon_label_button};
pub use choice::{accents, checkbox, segmented, swatch, tabs};
pub use field::{Field, dropdown, long_field, text_area};
pub use form::{
    LABEL, actions, answer, autofocus, field, is_enter, let_go, option, refocus, safe, was_enter,
};
pub use list::{row, scroll};
pub use menu::{Entry, context_menu, menu, menu_at, submenu};

/// Why a control cannot be used now, shown in its tooltip. There is no other way to disable one.
pub type Blocked<'a> = Option<&'a str>;

/// What a control shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub hovered: bool,
    pub pressed: bool,
    /// Selected, open or switched on.
    pub on: bool,
    pub disabled: bool,
    /// Only for the gallery: `ring_focused` draws the real ring, around the sliders of egui as well.
    pub focused: bool,
}

/// A control that reports a click was pressed with a key, not with the pointer.
pub fn by_key(clicked: &Response) -> bool {
    !clicked.clicked_by(PointerButton::Primary)
}

const POSED: &str = "orbit-posed";

/// Draws controls as if they were in `state`: the gallery shows every state at once.
pub fn posed<R>(ui: &mut Ui, state: State, content: impl FnOnce(&mut Ui) -> R) -> R {
    let info = UiStackInfo::new(UiKind::GenericArea).with_tag_value(POSED, state);
    ui.scope_builder(UiBuilder::new().ui_stack_info(info), content).inner
}

fn pose(ui: &Ui) -> Option<State> {
    ui.stack().iter().find_map(|s| s.tags().get_downcast::<State>(POSED)).copied()
}

impl State {
    fn of(ui: &Ui, r: &Response, on: bool) -> Self {
        if let Some(posed) = pose(ui) {
            return Self { on: on || posed.on, disabled: !r.enabled(), ..posed };
        }
        Self {
            hovered: r.hovered(),
            // Not the state "active" of egui, which a focused control has too.
            pressed: r.is_pointer_button_down_on(),
            on,
            disabled: !r.enabled(),
            focused: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// The one bright button of a dialog.
    Main,
    Normal,
    /// Ends or deletes something.
    Danger,
    /// Without a frame: icon buttons, and segments inside the frame of their control.
    Quiet,
    Tab,
    Field,
    /// Entry of a menu, or a checkbox with its label.
    Entry,
    /// Row of a list, of which one can be selected.
    Row,
}

/// Colors of a control. Transparent means nothing is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    fill: Color32,
    edge: Color32,
    ink: Color32,
}

impl Look {
    fn of(kind: Kind, s: State) -> Self {
        const NONE: Color32 = Color32::TRANSPARENT;
        let pick = |rest, hovered, pressed| match (s.pressed, s.hovered) {
            (true, _) => pressed,
            (_, true) => hovered,
            _ => rest,
        };
        let look = |fill, edge, ink| Self { fill, edge, ink };
        if s.disabled {
            let framed = matches!(kind, Kind::Main | Kind::Normal | Kind::Danger | Kind::Field);
            return look(NONE, if framed { theme::BORDER } else { NONE }, theme::MUTED);
        }
        let raised = pick(theme::RAISED, theme::HOVER, theme::CANVAS);
        let bare = pick(NONE, theme::HOVER, theme::CANVAS);
        match kind {
            Kind::Main => {
                look(pick(theme::TEXT, theme::MAIN_HOVER, theme::MAIN_PRESSED), NONE, theme::CANVAS)
            }
            Kind::Normal if s.on && !s.pressed => look(theme::HOVER, theme::BORDER_HOVER, theme::TEXT),
            Kind::Normal => {
                let edge = pick(theme::BORDER, theme::BORDER_HOVER, theme::BORDER_HOVER);
                look(raised, edge, theme::TEXT)
            }
            Kind::Danger => {
                let edge = pick(theme::alpha(theme::DANGER, 0.6), theme::DANGER, theme::DANGER);
                look(raised, edge, theme::DANGER)
            }
            Kind::Quiet | Kind::Row if s.on && !s.pressed => look(theme::HOVER, theme::SELECTED, theme::TEXT),
            Kind::Quiet => look(bare, NONE, pick(theme::SECONDARY, theme::TEXT, theme::TEXT)),
            Kind::Tab => {
                let line =
                    if s.on { theme::SELECTED } else { pick(NONE, theme::BORDER_HOVER, theme::SELECTED) };
                let rest = if s.on { theme::TEXT } else { theme::SECONDARY };
                look(NONE, line, pick(rest, theme::TEXT, theme::TEXT))
            }
            Kind::Field => {
                let edge = pick(theme::BORDER, theme::BORDER_HOVER, theme::BORDER_HOVER);
                look(theme::CANVAS, edge, theme::TEXT)
            }
            Kind::Entry if s.on && !s.pressed => look(theme::HOVER, NONE, theme::TEXT),
            Kind::Entry | Kind::Row => look(bare, NONE, theme::TEXT),
        }
    }

    fn paint(self, p: &Painter, rect: Rect) {
        if self.fill == Color32::TRANSPARENT && self.edge == Color32::TRANSPARENT {
            return;
        }
        let edge = line(p.ctx(), border::NORMAL, self.edge);
        p.rect(rect, radius::CONTROL, self.fill, edge, StrokeKind::Inside);
    }
}

/// Paints what is behind a control without a frame, and returns the color of its content. For places
/// that draw their own content at the scale of the canvas.
pub fn behind(ui: &Ui, p: &Painter, r: &Response) -> Color32 {
    let look = Look::of(Kind::Quiet, State::of(ui, r, false));
    look.paint(p, r.rect);
    look.ink
}

/// What is behind a button, for one with a border of its own.
pub fn fill(ui: &Ui, r: &Response) -> Color32 {
    Look::of(Kind::Normal, State::of(ui, r, false)).fill
}

/// Room for a control that reacts to a click, disabled when `blocked` says why.
fn place(ui: &mut Ui, size: Vec2, blocked: Blocked<'_>) -> Response {
    ui.add_enabled(blocked.is_none(), |ui: &mut Ui| ui.allocate_at_least(size, Sense::click()).1)
}

/// Last step of every control: its tooltip, with the reason when it is disabled.
fn explain(ui: &Ui, r: Response, tip: &str, blocked: Blocked<'_>) -> Response {
    if pose(ui).is_some_and(|s| s.focused) {
        ring(ui.painter(), r.rect);
    }
    match (blocked, tip) {
        (None, "") => r,
        (None, tip) => r.on_hover_text(tip),
        (Some(why), "") => r.on_disabled_hover_text(why),
        (Some(why), tip) => r.on_disabled_hover_text(format!("{tip}\n{why}")),
    }
}

/// Wholly inside the control, because entries of a menu touch and lists cut at their edge. The dark
/// line separates the ring from a light button.
fn ring(p: &Painter, rect: Rect) {
    let outer = line(p.ctx(), border::STATE, theme::FOCUS);
    let inner = line(p.ctx(), border::NORMAL, theme::CANVAS);
    p.rect_stroke(rect, radius::CONTROL, outer, StrokeKind::Inside);
    p.rect_stroke(rect.shrink(outer.width), radius::MARK, inner, StrokeKind::Inside);
}

/// The control that has the keyboard, if it was drawn in this frame. Not `Context::read_response`,
/// which takes the keyboard from a control when the user clicks anywhere else.
fn focused(ctx: &Context) -> Option<WidgetRect> {
    let id = ctx.memory(|m| m.focused())?;
    ctx.viewport(|v| v.this_pass.widgets.get(id).copied())
}

/// Draws the ring around whatever has the keyboard, over everything of its layer.
pub fn ring_focused(ctx: &Context) {
    if let Some(w) = focused(ctx).filter(|w| w.interact_rect.is_positive() && ctx.input(|i| i.focused)) {
        ring(&ctx.layer_painter(w.layer_id), w.interact_rect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [Kind; 8] =
        [Kind::Main, Kind::Normal, Kind::Danger, Kind::Quiet, Kind::Tab, Kind::Field, Kind::Entry, Kind::Row];

    fn states() -> impl Iterator<Item = State> {
        (0..16).map(|n| State {
            hovered: n & 1 > 0,
            pressed: n & 2 > 0,
            on: n & 4 > 0,
            disabled: n & 8 > 0,
            focused: false,
        })
    }

    #[test]
    fn text_is_readable_in_every_state() {
        for (kind, s) in KINDS.into_iter().flat_map(|k| states().map(move |s| (k, s))) {
            let look = Look::of(kind, s);
            let ratio = theme::contrast(look.ink, theme::SURFACE.blend(look.fill));
            assert!(ratio >= 4.5, "{kind:?} {s:?}: {ratio:.2}");
        }
    }

    #[test]
    fn states_differ_from_rest_and_from_each_other() {
        let rest = State::default();
        for kind in KINDS {
            let mut looks = vec![
                Look::of(kind, rest),
                Look::of(kind, State { hovered: true, ..rest }),
                Look::of(kind, State { disabled: true, ..rest }),
            ];
            // The cursor shows where a field is pressed.
            if kind != Kind::Field {
                looks.push(Look::of(kind, State { hovered: true, pressed: true, ..rest }));
            }
            for (i, a) in looks.iter().enumerate() {
                assert!(looks[i + 1..].iter().all(|b| a != b), "{kind:?}: {looks:?}");
            }
        }
        for kind in [Kind::Quiet, Kind::Tab, Kind::Row] {
            let on = Look::of(kind, State { on: true, ..rest });
            assert_eq!(on.edge, theme::SELECTED, "{kind:?}");
            assert_ne!(on, Look::of(kind, State { hovered: true, ..rest }), "{kind:?}");
        }
    }

    #[test]
    fn a_disabled_control_does_not_react() {
        for kind in KINDS {
            let off = |s: State| Look::of(kind, State { disabled: true, ..s });
            assert!(states().all(|s| off(s) == off(State::default())), "{kind:?}");
        }
    }
}
