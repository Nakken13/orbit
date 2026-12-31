//! Plain text.

use eframe::egui::{Id, Painter, Rect, Ui};

use super::{Editor, Face};
use crate::app::controls::text_area;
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
        let words = beginning(self.as_str(), inner.height() / font.size, inner.width() / font.size);
        let words = p.layout(words.to_owned(), font, theme::TEXT, inner.width());
        p.with_clip_rect(inner.intersect(p.clip_rect())).galley(inner.min, words, theme::TEXT);
    }

    fn editor(&self) -> Option<Box<dyn Editor>> {
        Some(Box::new(Draft { text: self.as_str().to_owned(), kept: self.clone() }))
    }
}

/// At least what shows in a frame, whose height and width are given in sizes of the font: the rest of a
/// long text would be laid out for nothing, again at each step of a zoom.
fn beginning(text: &str, rows: f32, width: f32) -> &str {
    /// More than fit side by side, even of the narrowest letters.
    const LETTERS: f32 = 8.0;
    let rows = rows.ceil().max(1.0) as usize;
    let most = rows * (width * LETTERS).ceil().max(1.0) as usize;
    let mut lines = 0;
    let end = text.char_indices().enumerate().find_map(|(n, (at, c))| {
        lines += usize::from(c == '\n');
        if n == most { Some(at) } else { (lines == rows).then(|| at + c.len_utf8()) }
    });
    &text[..end.unwrap_or(text.len())]
}

struct Draft {
    text: String,
    /// The last one that was not too long.
    kept: Text,
}

impl Editor for Draft {
    fn show(&mut self, ui: &mut Ui, id: Id, r: Rect, zoom: f32) -> Result<Option<Content>, &'static str> {
        let font = theme::ui_font(size::zoomed(size::BODY, zoom));
        if !text_area(ui, id, r, &mut self.text, font, space::S * zoom) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_may_show_is_laid_out() {
        assert_eq!(beginning("a\nb\nc\nd", 2.0, 10.0), "a\nb\n");
        assert_eq!(beginning("a\nb", 9.0, 10.0), "a\nb");
        let long = "é".repeat(5000);
        let cut = beginning(&long, 3.0, 10.0);
        assert!(cut.chars().count() >= 3 * 40 && cut.len() < 1000, "{} characters", cut.chars().count());
    }
}
