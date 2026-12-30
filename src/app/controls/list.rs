//! Lists that scroll by whole rows.

use eframe::egui::{Id, Rangef, Rect, Response, Role, ScrollArea, Ui, UiBuilder, WidgetInfo, vec2};

use super::{Blocked, Kind, Look, State, explain, focused, place};
use crate::app::widgets::line;
use crate::theme::{self, border};

/// Rows closer to an edge than this are on it.
const NEAR: f32 = 0.5;

/// Part of a list that shows no piece of a row. A row taller than the list cannot be avoided.
fn whole_rows(rows: &[Rangef], view: Rangef) -> Rangef {
    let mut shown = view;
    for r in rows.iter().filter(|r| r.span() <= view.span()) {
        if r.min < view.min - NEAR && r.max > view.min + NEAR {
            shown.min = shown.min.max(r.max);
        }
        if r.max > view.max + NEAR && r.min < view.max - NEAR {
            shown.max = shown.max.min(r.min);
        }
    }
    shown
}

fn same(a: &[Rangef], b: &[Rangef]) -> bool {
    let near = |(a, b): (&Rangef, &Rangef)| (a.min - b.min).abs() < NEAR && (a.max - b.max).abs() < NEAR;
    a.len() == b.len() && a.iter().zip(b).all(near)
}

/// Rows of the list `ui`: the widgets in it. One that is higher than the list, such as buttons over
/// several lines, counts as the widgets inside it.
fn rows_of(ui: &Ui, most: f32) -> Vec<Rangef> {
    let list = ui.unique_id();
    let mut parents = vec![list];
    let mut rows = Vec::new();
    ui.ctx().viewport(|v| {
        // What contains a widget comes before it.
        for w in v.this_pass.widgets.get_layer(ui.layer_id()) {
            if w.id == list || !parents.contains(&w.parent_id) || !w.rect.is_positive() {
                continue;
            }
            if w.rect.height() > most {
                parents.push(w.id);
            } else {
                rows.push(w.rect.y_range());
            }
        }
    });
    rows
}

/// What a list remembers from the last frame.
#[derive(Clone, Default)]
struct Drawn {
    /// Below the top of the content.
    rows: Vec<Rangef>,
    focused: Option<Id>,
}

/// List between these heights. A row that does not fit whole is not drawn, and a line at the bottom
/// says that more follows. Each widget is a row: `Ui::scope` keeps a control and its explanation in one.
pub fn scroll<R>(ui: &mut Ui, name: &str, heights: Rangef, content: impl FnOnce(&mut Ui) -> R) -> R {
    let key = ui.scope_id().with((name, "drawn"));
    // The bar goes beside the rows, in the margin of the panel, so rows are as wide as what is above.
    let width = ui.available_width();
    let mut room = ui.available_rect_before_wrap();
    room.max.x += ui.spacing().scroll.allocated_width();
    let mut wide = ui.new_child(UiBuilder::new().max_rect(room));
    // The list ends between two rows, so nothing is cut that should fade.
    wide.spacing_mut().scroll.fade.strength = 0.0;
    // Without a least height egui offers what the panel had in the last frame, and a list that got
    // shorter would never grow again. It still ends with its last row.
    let area = ScrollArea::vertical().id_salt(name).min_scrolled_height(heights.max).max_height(heights.max);
    let out = area.show_viewport(&mut wide, |ui, view| {
        ui.set_min_height(heights.min);
        ui.set_width(width);
        let top = ui.max_rect().top();
        // Rows seldom move, so the last frame tells where they are.
        let last: Drawn = ui.data(|d| d.get_temp(key)).unwrap_or_default();
        let shown = whole_rows(&last.rows, view.y_range());
        let mut clip = ui.clip_rect();
        clip.min.y = clip.min.y.max(top + shown.min);
        clip.max.y = clip.max.y.min(top + shown.max);
        ui.set_clip_rect(clip);
        let above = focused(ui.ctx());
        let result = content(ui);
        let rows = rows_of(ui, heights.max);
        // What was drawn before the list is not in it.
        let control = focused(ui.ctx()).filter(|w| above.is_none() && w.layer_id == ui.layer_id());
        let now = Drawn {
            rows: rows.iter().map(|r| Rangef::new(r.min - top, r.max - top)).collect(),
            focused: control.map(|w| w.id),
        };
        if let Some(w) = control.filter(|w| last.focused != Some(w.id)) {
            // The row that just got the keyboard comes into view.
            let around = rows.into_iter().filter(|r| r.contains(w.rect.center().y));
            if let Some(row) = around.max_by(|a, b| a.span().total_cmp(&b.span())) {
                ui.scroll_to_rect(Rect::from_x_y_ranges(ui.min_rect().x_range(), row), None);
            }
        }
        if !same(&last.rows, &now.rows) {
            ui.ctx().request_repaint();
        }
        ui.data_mut(|d| d.insert_temp(key, now));
        result
    });
    let inside = out.inner_rect;
    // The bar takes no room, but the whole height does, also when the panel must still grow for it.
    let mut used = wide.min_rect();
    used.max.x = used.max.x.min(ui.max_rect().right());
    ui.advance_cursor_after_rect(used);
    if out.content_size.y - out.state.clamped_offset().y > inside.height() + NEAR {
        let edge = line(ui.ctx(), border::NORMAL, theme::BORDER);
        ui.painter().hline(inside.x_range(), inside.bottom() - edge.width / 2.0, edge);
    }
    out.inner
}

/// Row of a list as wide as the list. The caller draws the content.
pub fn row(ui: &mut Ui, height: f32, on: bool, name: impl Fn() -> String, blocked: Blocked<'_>) -> Response {
    let r = place(ui, vec2(ui.available_width(), height), blocked);
    if ui.is_rect_visible(r.rect) {
        let mut s = State::of(ui, &r, on);
        // Also over a button in the row.
        s.hovered |= ui.rect_contains_pointer(r.rect);
        Look::of(Kind::Row, s).paint(ui.painter(), r.rect);
    }
    r.widget_info(|| WidgetInfo::selected(Role::ListBoxOption, r.enabled(), on, name()));
    explain(ui, r, "", blocked)
}

#[cfg(test)]
mod tests {
    use eframe::egui;

    use super::*;

    #[test]
    fn a_row_is_shown_whole_or_not_at_all() {
        let rows = [Rangef::new(0.0, 28.0), Rangef::new(36.0, 80.0), Rangef::new(88.0, 116.0)];
        let shown = |min, max| {
            let r = whole_rows(&rows, Rangef::new(min, max));
            (r.min, r.max)
        };
        assert_eq!(shown(0.0, 116.0), (0.0, 116.0));
        assert_eq!(shown(0.0, 100.0), (0.0, 88.0), "the last row does not fit");
        assert_eq!(shown(10.0, 110.0), (28.0, 88.0), "neither does the first");
        assert_eq!(shown(30.0, 84.0), (30.0, 84.0), "edges between rows");
        assert_eq!(shown(0.2, 115.8), (0.2, 115.8), "less than a pixel is not a cut");
        assert_eq!(shown(40.0, 70.0), (40.0, 70.0), "a row taller than the list");
    }

    #[test]
    fn rows_that_change_get_another_frame() {
        let ctx = egui::Context::default();
        // Whether the window would draw again by itself after a frame with rows of this height.
        let again = |height: f32| {
            let draw = |ui: &mut Ui| {
                scroll(ui, "list", Rangef::new(0.0, 100.0), |ui| {
                    (0..9).for_each(|_| drop(place(ui, vec2(50.0, height), None)));
                });
            };
            let mut out = ctx.run_ui(egui::RawInput::default(), draw);
            out.textures_delta.clear();
            out.viewport_output[&egui::ViewportId::ROOT].repaint_delay.is_zero()
        };
        // The scroll bar appears first.
        for _ in 0..60 {
            again(20.0);
        }
        assert!(!again(20.0), "nothing changes");
        assert!(again(30.0), "the last row that fits is known only now");
        for _ in 0..3 {
            again(30.0);
        }
        assert!(!again(30.0));
    }
}
