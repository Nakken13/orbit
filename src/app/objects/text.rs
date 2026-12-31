//! Plain text.

use eframe::egui::{Frame, Id, Margin, Painter, Rect, ScrollArea, TextEdit, Ui, UiBuilder};

use super::{Editor, Face};
use crate::objects::{Content, Text};
use crate::theme::{self, size, space};

/// Letters have a smallest size: further out, they would no longer fit in the frame.
const LEGIBLE: f32 = 0.5;

impl Face for Text {
    fn paint(&self, p: &Painter, r: Rect, zoom: f32) {
        if zoom < LEGIBLE {
            return;
        }
        let inner = r.shrink(space::S * zoom);
        let font = theme::ui_font(size::zoomed(size::BODY, zoom));
        let words = p.layout(self.as_str().to_owned(), font, theme::TEXT, inner.width());
        p.with_clip_rect(inner.intersect(p.clip_rect())).galley(inner.min, words, theme::TEXT);
    }

    fn editor(&self) -> Option<Box<dyn Editor>> {
        Some(Box::new(Draft { text: self.as_str().to_owned(), kept: self.clone() }))
    }
}

struct Draft {
    text: String,
    /// The last one that was not too long.
    kept: Text,
}

impl Editor for Draft {
    fn show(&mut self, ui: &mut Ui, id: Id, r: Rect, zoom: f32) -> Result<Option<Content>, &'static str> {
        let mut inside = ui.new_child(UiBuilder::new().max_rect(r));
        inside.shrink_clip_rect(r);
        let field = TextEdit::multiline(&mut self.text)
            .id(id)
            .font(theme::ui_font(size::zoomed(size::BODY, zoom)))
            .frame(Frame::NONE.inner_margin(Margin::same((space::S * zoom).round() as i8)))
            .desired_width(r.width())
            .min_size(r.size());
        let edited = ScrollArea::vertical().id_salt(id).show(&mut inside, |ui| ui.add(field).changed());
        if !edited.inner {
            return Ok(None);
        }
        let Some(text) = Text::new(&self.text) else {
            self.text = self.kept.as_str().to_owned();
            return Err("The text of one object is at most 64 KB");
        };
        self.kept = text.clone();
        Ok(Some(Content::Text { text }))
    }
}
