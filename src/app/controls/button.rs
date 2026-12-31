//! Buttons, with a text, an icon or both.

use eframe::egui::{Color32, FontId, Painter, Rect, Response, Role, Ui, Vec2, WidgetInfo, pos2, vec2};

use super::{Blocked, Kind, Look, State, explain, place};
use crate::app::widgets::{measure, text};
use crate::icons::{self, Icon};
use crate::theme::{self, icon, size, space};

/// Smallest button of a dialog. Those inside a frame of the canvas have the same height.
pub const DIALOG: Vec2 = vec2(88.0, 30.0);

pub struct Button<'a> {
    kind: Kind,
    label: &'a str,
    icon: Option<(Icon, Option<Color32>)>,
    /// Icon at the right end; the label then starts at the left.
    end: Option<Icon>,
    tip: &'a str,
    on: bool,
    toggle: bool,
    blocked: Blocked<'a>,
    size: Vec2,
    /// Widest label. A longer one is cut.
    most: f32,
    faded: bool,
}

impl<'a> Button<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            kind: Kind::Normal,
            label,
            icon: None,
            end: None,
            tip: "",
            on: false,
            toggle: false,
            blocked: None,
            size: DIALOG,
            most: f32::INFINITY,
            faded: false,
        }
    }

    /// The bright one, at most one per dialog.
    pub fn main(label: &'a str) -> Self {
        Self { kind: Kind::Main, ..Self::new(label) }
    }

    /// Ends or deletes something.
    pub fn danger(label: &'a str) -> Self {
        Self { kind: Kind::Danger, ..Self::new(label) }
    }

    /// Text without a frame.
    pub fn quiet(label: &'a str) -> Self {
        Self { kind: Kind::Quiet, size: vec2(0.0, icon::HIT), ..Self::new(label) }
    }

    /// The tooltip is also the name of the button.
    pub fn icon(icon: Icon, tip: &'a str) -> Self {
        Self { icon: Some((icon, None)), tip, size: Vec2::splat(icon::HIT), ..Self::quiet("") }
    }

    /// Icon in this color, then a text.
    pub fn labeled(icon: Icon, color: Color32, label: &'a str, tip: &'a str) -> Self {
        Self { icon: Some((icon, Some(color))), tip, ..Self::quiet(label) }
    }

    /// Opens a menu.
    pub fn opens(self) -> Self {
        Self { end: Some(Icon::ChevronDown), ..self }
    }

    pub(super) fn dropdown(label: &'a str, open: bool) -> Self {
        Self { on: open, ..Self::new(label).opens() }
    }

    pub fn tip(self, tip: &'a str) -> Self {
        Self { tip, ..self }
    }

    /// Open or switched on.
    pub fn on(self, on: bool) -> Self {
        Self { on, toggle: true, ..self }
    }

    pub fn blocked(self, blocked: Blocked<'a>) -> Self {
        Self { blocked, ..self }
    }

    /// At least this size.
    pub fn at_least(self, size: Vec2) -> Self {
        Self { size, ..self }
    }

    /// Cuts a label wider than this.
    pub fn label_within(self, most: f32) -> Self {
        Self { most, ..self }
    }

    /// Less visible than the buttons beside it.
    pub fn faded(self) -> Self {
        Self { faded: true, ..self }
    }

    /// Room before and after the label.
    fn sides(&self) -> (f32, f32) {
        (
            space::S + self.icon.map_or(0.0, |_| icon::BAR + space::XS),
            space::S + self.end.map_or(0.0, |_| space::XS + icon::BAR),
        )
    }

    fn font(&self) -> FontId {
        if self.kind == Kind::Main { theme::semibold(size::BODY) } else { theme::ui_font(size::BODY) }
    }

    /// Size with the label.
    pub fn measure(&self, p: &Painter) -> Vec2 {
        let (before, after) = self.sides();
        let label = || measure(p, self.label, self.font()).min(self.most);
        let words = if self.label.is_empty() { 0.0 } else { before + label() + after };
        vec2(self.size.x.max(words), self.size.y)
    }

    /// Paints the button on a response that already has its place, such as in a frame of the canvas.
    pub fn paint(&self, ui: &Ui, r: &Response) {
        let rect = r.rect;
        let s = State::of(ui, r, self.on);
        let look = Look::of(self.kind, s);
        let p = ui.painter();
        look.paint(p, rect);
        let sign = if s.disabled { theme::DISABLED } else { look.ink };
        let y = rect.center().y;
        let draw = |icon, x: f32, color| {
            icons::draw(p, icon, Rect::from_center_size(pos2(x, y), Vec2::splat(icon::BAR)), color);
        };
        match self.icon {
            Some((icon, _)) if self.label.is_empty() => draw(icon, rect.center().x, sign),
            Some((icon, color)) => {
                let color = color.filter(|_| !s.disabled).unwrap_or(sign);
                draw(icon, rect.left() + space::S + icon::BAR / 2.0, color);
            }
            None => {}
        }
        if let Some(end) = self.end {
            draw(end, rect.right() - space::S - icon::BAR / 2.0, sign);
        }
        let (before, after) = self.sides();
        let left = if self.icon.is_some() || self.end.is_some() {
            rect.left() + before
        } else {
            rect.center().x - measure(p, self.label, self.font()) / 2.0
        };
        // Beside an icon the text is content, such as the name of the workspace.
        let ink = if self.icon.is_some() && !s.disabled && !self.faded { theme::TEXT } else { look.ink };
        text(p, pos2(left, y), self.label, self.font(), ink, rect.right() - after - left + 1.0);
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let wanted = self.measure(ui.painter());
        let r = place(ui, wanted, self.blocked);
        if ui.is_rect_visible(r.rect) {
            self.paint(ui, &r);
        }
        r.widget_info(|| {
            let name = if self.label.is_empty() || self.icon.is_some() { self.tip } else { self.label };
            match self.toggle {
                true => WidgetInfo::selected(Role::Button, r.enabled(), self.on, name),
                false => WidgetInfo::labeled(Role::Button, r.enabled(), name),
            }
        });
        explain(ui, r, self.tip, self.blocked)
    }
}

pub fn icon_button(ui: &mut Ui, icon: Icon, tip: &str) -> Response {
    Button::icon(icon, tip).show(ui)
}

pub fn icon_label_button(ui: &mut Ui, icon: Icon, color: Color32, label: &str, tip: &str) -> Response {
    Button::labeled(icon, color, label, tip).show(ui)
}
