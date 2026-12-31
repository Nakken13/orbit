//! Choices: segments, tabs, checkboxes and colors.

use eframe::egui::{Color32, Rect, Response, Role, Sense, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2};

use super::{Blocked, Entry, Kind, Look, State, explain, menu, place};
use crate::app::widgets::{line, measure, text};
use crate::icons::{self, Icon};
use crate::theme::{self, border, icon, radius, size, space};

/// Texts side by side, of which one is chosen. Returns the place of the one that was clicked.
fn side_by_side(
    ui: &mut Ui,
    kind: Kind,
    role: Role,
    labels: &[&str],
    chosen: Option<usize>,
    height: f32,
    blocked: Blocked<'_>,
) -> Option<usize> {
    let font = theme::ui_font(size::BODY);
    let widths: Vec<f32> =
        labels.iter().map(|l| measure(ui.painter(), l, font.clone()).ceil() + 2.0 * space::M).collect();
    let mut wide: f32 = widths.iter().sum();
    if kind == Kind::Tab {
        wide = wide.max(ui.available_width());
    }
    let (all, track) = ui.allocate_exact_size(vec2(wide, height), Sense::hover());
    let edge = line(ui.ctx(), border::NORMAL, theme::BORDER);
    if kind == Kind::Tab {
        ui.painter().hline(all.x_range(), all.bottom() - edge.width / 2.0, edge);
    } else {
        let fill = if blocked.is_some() { Color32::TRANSPARENT } else { theme::CANVAS };
        ui.painter().rect(all, radius::CONTROL, fill, edge, StrokeKind::Inside);
    }
    let mut clicked = None;
    let mut left = all.left();
    for (i, (label, width)) in labels.iter().zip(widths).enumerate() {
        let rect = Rect::from_min_size(pos2(left, all.top()), vec2(width, icon::HIT));
        left += width;
        let on = chosen == Some(i);
        let r = ui.add_enabled(blocked.is_none(), |ui: &mut Ui| {
            ui.interact(rect, track.id.with(i), Sense::click())
        });
        let look = Look::of(kind, State::of(ui, &r, on));
        let p = ui.painter();
        if kind == Kind::Tab {
            let under = line(ui.ctx(), border::STATE, look.edge);
            p.hline(rect.x_range(), all.bottom() - under.width / 2.0, under);
        } else {
            look.paint(p, rect);
        }
        text(p, pos2(rect.left() + space::M, rect.center().y), label, font.clone(), look.ink, width);
        r.widget_info(|| WidgetInfo::selected(role, r.enabled(), on, label));
        if explain(ui, r, "", blocked).clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

fn choose<T: PartialEq + Clone>(
    value: &mut T,
    choices: &[(T, &str)],
    ask: impl FnOnce(&[&str], Option<usize>) -> Option<usize>,
) {
    let labels: Vec<&str> = choices.iter().map(|c| c.1).collect();
    if let Some(i) = ask(&labels, choices.iter().position(|c| c.0 == *value)) {
        *value = choices[i].0.clone();
    }
}

/// One value out of a few, all in view.
pub fn segmented<T: PartialEq + Clone>(
    ui: &mut Ui,
    value: &mut T,
    choices: &[(T, &str)],
    blocked: Blocked<'_>,
) {
    choose(value, choices, |labels, at| {
        side_by_side(ui, Kind::Quiet, Role::RadioButton, labels, at, icon::HIT, blocked)
    });
}

/// Pages of a dialog. The line under the open one is below the room of the keyboard ring.
pub fn tabs<T: PartialEq + Clone>(ui: &mut Ui, page: &mut T, pages: &[(T, &str)], blocked: Blocked<'_>) {
    choose(page, pages, |labels, at| {
        side_by_side(ui, Kind::Tab, Role::Tab, labels, at, icon::HIT + border::STATE, blocked)
    });
}

/// Box and label react together.
pub fn checkbox(ui: &mut Ui, value: &mut bool, label: &str, blocked: Blocked<'_>) -> Response {
    let font = theme::ui_font(size::BODY);
    let before = space::XS + icon::BAR + space::S;
    let width = before + measure(ui.painter(), label, font.clone()) + space::S;
    let mut r = place(ui, vec2(width, icon::HIT), blocked);
    if r.clicked() {
        *value = !*value;
        r.mark_changed();
    }
    let rect = r.rect;
    let s = State::of(ui, &r, *value);
    let look = Look::of(Kind::Entry, State { on: false, ..s });
    let p = ui.painter();
    look.paint(p, rect);
    let at = pos2(rect.left() + space::XS + icon::BAR / 2.0, rect.center().y);
    let mark = Rect::from_center_size(at, Vec2::splat(icon::BAR));
    let (fill, edge) = match (s.disabled, s.hovered || s.pressed) {
        (true, _) => (Color32::TRANSPARENT, theme::DISABLED),
        (_, true) => (theme::CANVAS, theme::TEXT),
        _ => (theme::CANVAS, theme::SECONDARY),
    };
    p.rect(mark, radius::CONTROL, fill, line(ui.ctx(), border::NORMAL, edge), StrokeKind::Inside);
    if s.on {
        icons::draw(p, Icon::Check, mark.shrink(2.0), if s.disabled { theme::DISABLED } else { theme::TEXT });
    }
    text(p, pos2(rect.left() + before, rect.center().y), label, font, look.ink, width);
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, r.enabled(), *value, label));
    explain(ui, r, "", blocked)
}

/// One color out of a few, in a menu.
pub fn swatch(ui: &mut Ui, color: Color32, on: bool, name: &str) -> Response {
    let r = place(ui, Vec2::splat(icon::HIT), None);
    let s = State::of(ui, &r, on);
    let p = ui.painter();
    p.circle_filled(r.rect.center(), 7.0, color);
    if s.on || s.hovered {
        let around = if s.on { theme::TEXT } else { theme::SELECTED };
        p.circle_stroke(r.rect.center(), 9.0, line(ui.ctx(), border::NORMAL, around));
    }
    r.widget_info(|| WidgetInfo::selected(Role::RadioButton, r.enabled(), on, name));
    menu::close_after_key(ui, &r);
    explain(ui, r, name, None)
}

/// The accents and none, in a menu. Returns the one that was clicked. `names` are for one accent and for
/// none.
pub fn accents(ui: &mut Ui, now: Option<u8>, names: [&str; 2]) -> Option<Option<u8>> {
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (i, color) in (0..).zip(theme::ACCENTS) {
            if swatch(ui, color, now == Some(i), &format!("{} {}", names[0], i + 1)).clicked() {
                clicked = Some(Some(i));
            }
        }
    });
    if Entry::new(names[1]).chosen(now.is_none()).show(ui).clicked() {
        clicked = Some(None);
    }
    clicked
}
