//! Text fields and dropdowns.

use eframe::egui::text::LayoutJob;
use eframe::egui::text_edit::TextEditOutput;
use eframe::egui::{
    Align2, Color32, FontId, Frame, Id, Margin, Painter, Popup, Rect, Response, Role, ScrollArea, Sense,
    StrokeKind, TextBuffer, TextEdit, TextStyle, Ui, UiBuilder, Vec2, WidgetInfo, vec2,
};

use super::{Blocked, Button, Kind, Look, State, explain, menu};
use crate::app::widgets::{line, measure};
use crate::theme::size::Size;
use crate::theme::{self, border, icon, radius, size, space};

/// Between the border and the text.
const MARGIN: Vec2 = vec2(space::S, 6.0);

pub struct Field<'a> {
    value: &'a mut String,
    hint: &'a str,
    width: f32,
    lines: usize,
    path: bool,
    blocked: Blocked<'a>,
}

impl<'a> Field<'a> {
    pub fn new(value: &'a mut String) -> Self {
        Self { value, hint: "", width: f32::INFINITY, lines: 1, path: false, blocked: None }
    }

    pub fn hint(self, hint: &'a str) -> Self {
        Self { hint, ..self }
    }

    /// With the border. All the room there is, unless this is called.
    pub fn width(self, width: f32) -> Self {
        Self { width, ..self }
    }

    /// Enter adds a line.
    pub fn lines(self, lines: usize) -> Self {
        Self { lines, ..self }
    }

    /// The end matters most: when there is no room it is shown until the field is edited, and the
    /// whole text is in the tooltip.
    pub fn path(self) -> Self {
        Self { path: true, ..self }
    }

    pub fn blocked(self, blocked: Blocked<'a>) -> Self {
        Self { blocked, ..self }
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let edit = if self.lines > 1 {
            TextEdit::multiline(self.value).desired_rows(self.lines)
        } else {
            TextEdit::singleline(self.value)
        };
        let mut edit = edit.hint_text(self.hint).desired_width(self.width).margin(MARGIN);
        if self.blocked.is_some() {
            edit = edit.text_color(theme::MUTED).background_color(Color32::TRANSPARENT);
        }
        // egui numbers controls by their place and keeps the state of a text field under that number. A
        // button in the same place of another dialog would pass for a text field.
        let id = ui.next_auto_id().with("field");
        ui.skip_ahead_auto_ids(1);
        let r = ui.add_enabled(self.blocked.is_none(), edit.id(id));
        let look = Look::of(Kind::Field, State::of(ui, &r, false));
        let p = ui.painter();
        // Over the border of egui, which does not know the pointer and the ring apart.
        let edge = line(ui.ctx(), border::NORMAL, look.edge);
        p.rect_stroke(r.rect, radius::CONTROL, edge, StrokeKind::Inside);
        let mut cut = false;
        if self.path && !r.has_focus() {
            let inside = r.rect.shrink2(MARGIN);
            let font = theme::ui_font(size::BODY);
            if let Some(end) = end_of(p, self.value, &font, inside.width()) {
                cut = true;
                p.rect_filled(r.rect.shrink(edge.width), radius::CONTROL, look.fill);
                p.text(inside.right_center(), Align2::RIGHT_CENTER, end, font, look.ink);
            }
        }
        let tip = if cut { self.value.as_str() } else { "" };
        explain(ui, r, tip, self.blocked)
    }
}

/// The longest end of a text that fits after an ellipsis, or nothing when all of it fits.
fn end_of(p: &Painter, all: &str, font: &FontId, width: f32) -> Option<String> {
    let g = p.layout_no_wrap(all.to_owned(), font.clone(), Color32::WHITE);
    if g.size().x <= width {
        return None;
    }
    let from = g.size().x - (width - measure(p, "…", font.clone()));
    // One glyph for each character.
    let first = g.rows.first()?.glyphs.iter().position(|g| g.pos.x >= from)?;
    Some(std::iter::once('…').chain(all.chars().skip(first)).collect())
}

/// Writes in the frame `r` of a canvas object, over what it shows when it is not edited, in letters that
/// `layout` lays out. Scrolls when the text is longer, and `follow` brings the caret into view after a change
/// from elsewhere.
#[allow(clippy::too_many_arguments)]
pub fn text_area(
    ui: &mut Ui,
    id: Id,
    r: Rect,
    value: &mut String,
    font: Size,
    margin: Margin,
    follow: bool,
    layout: impl Fn(&str, Size, f32) -> LayoutJob,
) -> TextEditOutput {
    let mut inside = ui.new_child(UiBuilder::new().max_rect(r));
    inside.shrink_clip_rect(r);
    let mut layouter = |ui: &Ui, text: &dyn TextBuffer, width: f32| {
        let job = layout(text.as_str(), font, width);
        ui.fonts_mut(|f| f.layout_job(job))
    };
    // egui ignores `margin` beside a frame.
    let edit = TextEdit::multiline(value)
        .id(id)
        .font(theme::ui_font(font))
        .layouter(&mut layouter)
        .frame(Frame::NONE.inner_margin(margin))
        .desired_width(r.width())
        .min_size(r.size());
    let show = |ui: &mut Ui| {
        let out = edit.show(ui);
        if let Some(caret) = out.cursor_range.filter(|_| follow) {
            let place = out.galley.pos_from_cursor(caret.primary).translate(out.galley_pos.to_vec2());
            ui.scroll_to_rect(place, None);
        }
        out
    };
    ScrollArea::vertical().id_salt(id).show(&mut inside, show).inner
}

/// A field for a text of any length in fixed letters, `rows` lines high, that scrolls inside its border.
pub fn long_field(ui: &mut Ui, id: Id, value: &mut String, rows: usize) -> Response {
    let height = rows as f32 * ui.text_style_height(&TextStyle::Monospace) + 2.0 * space::S;
    let (outside, _) = ui.allocate_exact_size(vec2(ui.available_width(), height.ceil()), Sense::hover());
    ui.painter().rect_filled(outside, radius::CONTROL, theme::CANVAS);
    let edit = TextEdit::multiline(value)
        .id(id)
        .font(TextStyle::Monospace)
        .frame(Frame::NONE.inner_margin(space::S))
        .desired_width(outside.width())
        .desired_rows(rows);
    let mut inside = ui.new_child(UiBuilder::new().max_rect(outside));
    let r = ScrollArea::vertical().id_salt(id).show(&mut inside, |ui| ui.add(edit)).inner;
    let look = Look::of(Kind::Field, State::of(ui, &r, false));
    let edge = line(ui.ctx(), border::NORMAL, look.edge);
    ui.painter().rect_stroke(outside, radius::CONTROL, edge, StrokeKind::Inside);
    r
}

/// Opens a list of entries as wide as itself.
pub fn dropdown(
    ui: &mut Ui,
    shown: &str,
    width: f32,
    blocked: Blocked<'_>,
    content: impl FnOnce(&mut Ui),
) -> Response {
    // Same as the identity of the button that comes next.
    let open = Popup::is_id_open(ui.ctx(), ui.next_auto_id().with("popup"));
    let r = Button::dropdown(shown, open).at_least(vec2(width, icon::HIT)).blocked(blocked).show(ui);
    r.widget_info(|| {
        let mut info = WidgetInfo::new(Role::ComboBox);
        info.enabled = r.enabled();
        info.current_text_value = Some(shown.to_owned());
        info
    });
    menu(&r, |ui| {
        ui.set_min_width(r.rect.width() - 2.0 * space::XS);
        content(ui);
    });
    r
}
