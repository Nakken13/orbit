//! Plain text and sticky notes.

use eframe::egui::text_edit::TextEditState;
use eframe::egui::{Color32, Event, Id, Painter, Rect, Ui, pos2};

use super::zoomed::{layout_for, line, scaled};
use super::{Editor, Face};
use crate::app::App;
use crate::app::controls::{Entry, accents, submenu, text_area};
use crate::objects::{Content, MAX_TEXT, Note, Text, TextSize};
use crate::theme::{self, radius, size, space};

pub(in crate::app) const TOO_LONG: &str = "The text of one object is at most 64 KB";

/// Letters have a smallest size on screen. Below this one they would be so much larger than their place
/// that a frame holds too little of its text.
const LEGIBLE: f32 = 6.5;
/// Narrowest frame on screen whose first line says something.
const LINE: f32 = 72.0;
/// Narrowest block on screen with a title.
const TITLE: f32 = 28.0;

/// How much of a note shows, from near to far.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Level {
    Full,
    FirstLine,
    /// A block in the color of the note, with a title when there is room.
    Block,
}

fn level(size: TextSize, width: f32, zoom: f32) -> Level {
    if points(size).points() * zoom >= LEGIBLE {
        Level::Full
    } else if width >= LINE {
        Level::FirstLine
    } else {
        Level::Block
    }
}

fn points(size: TextSize) -> size::Size {
    match size {
        TextSize::Small => size::BODY,
        TextSize::Medium => size::TITLE,
        TextSize::Large => size::LARGEST,
    }
}

/// Plain text lies on the canvas itself.
fn paper(accent: Option<u8>, strength: f32) -> Color32 {
    let accent = accent.and_then(|a| theme::ACCENTS.get(usize::from(a)));
    accent.map_or(theme::CANVAS, |a| theme::RAISED.blend(theme::alpha(*a, strength)))
}

fn sheet(p: &Painter, r: Rect, zoom: f32, color: Color32) {
    p.rect_filled(r, radius::zoomed(radius::PANEL, zoom), color);
}

impl Face for Note {
    fn paint(&self, p: &Painter, r: Rect, zoom: f32) {
        let level = level(self.size, r.width(), zoom);
        let near = level != Level::Block;
        let color = match self.accent {
            None if !near => theme::HOVER,
            accent => paper(accent, if near { theme::NOTE_TINT } else { theme::NOTE_BLOCK }),
        };
        sheet(p, r, zoom, color);
        let inner = r.shrink(space::S * zoom);
        if level == Level::Full
            && let Some((laid_at, place)) =
                layout_for(p.ctx(), &self.text, points(self.size), zoom, inner.size())
        {
            let scale = zoom / laid_at;
            let font = theme::ui_font(size::zoomed(points(self.size), laid_at));
            let words = beginning(self.text.as_str(), place.y / font.size, place.x / font.size);
            let words = p.layout(words.to_owned(), font, theme::TEXT, place.x);
            let p = p.with_clip_rect(inner.intersect(p.clip_rect()));
            if scale == 1.0 {
                p.galley(inner.min, words, theme::TEXT);
            } else {
                p.add(scaled(p.ctx(), &words, inner.min, scale));
            }
            return;
        }
        let (inner, font) = (r.shrink(space::XS), theme::ui_font(size::CAPTION));
        let row = font.size + space::XS;
        if inner.height() < row || inner.width() < TITLE {
            return;
        }
        let y = if near { inner.top() + row / 2.0 } else { inner.center().y };
        // More than fit, even of the narrowest letters. In large steps, so that the text stays the same during
        // most of a zoom.
        let most = (inner.width() as usize).next_power_of_two() * 5 / 8;
        let title = self.title();
        let title = title.char_indices().nth(most).map_or(title, |(end, _)| &title[..end]);
        line(p, pos2(inner.left(), y), title, font, theme::TEXT, inner.width());
    }

    fn editor(&self) -> Option<Box<dyn Editor>> {
        Some(Box::new(Draft { text: self.text.as_str().to_owned(), kept: self.clone(), refused: false }))
    }
}

/// At least what shows in a frame, whose height and width are given in sizes of the font: the rest of a
/// long text would be laid out for nothing.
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
    kept: Note,
    /// A paste was refused, and nobody has been told yet.
    refused: bool,
}

/// Windows ends a line with two characters, and the first would stay as a letter that cannot be seen.
pub(super) fn plain_breaks(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

impl Editor for Draft {
    fn show(&mut self, ui: &mut Ui, id: Id, r: Rect, zoom: f32) -> Result<Option<Content>, &'static str> {
        sheet(ui.painter(), r, zoom, paper(self.kept.accent, theme::NOTE_TINT));
        ui.input_mut(|i| {
            i.events.retain_mut(|e| {
                let Event::Paste(t) = e else { return true };
                *t = plain_breaks(t);
                // Laying out megabytes only to refuse them would stop the window.
                self.refused |= t.len() > MAX_TEXT;
                t.len() <= MAX_TEXT
            });
        });
        let before = TextEditState::load(ui.ctx(), id);
        let font = theme::ui_font(size::zoomed(points(self.kept.size), zoom));
        if text_area(ui, id, r, &mut self.text, font, space::S * zoom) {
            let Some(text) = Text::new(&self.text) else {
                self.text = self.kept.text.as_str().to_owned();
                if let Some(caret) = before {
                    caret.store(ui.ctx(), id);
                }
                return Err(TOO_LONG);
            };
            self.kept.text = text;
            return Ok(Some(Content::Text(self.kept.clone())));
        }
        if std::mem::take(&mut self.refused) { Err(TOO_LONG) } else { Ok(None) }
    }
}

impl App {
    /// Color and size of a note, or of all that are selected with it.
    pub(in crate::app) fn note_menu(&mut self, ui: &mut Ui, id: &str) {
        let Some(Content::Text(note)) = self.doc.current().object(id).map(|o| &o.content) else { return };
        let (accent, size) = (note.accent, note.size);
        submenu(ui, "Color", |ui| {
            if let Some(new) = accents(ui, accent, ["Color", "No color"]) {
                self.restyle(id, |n| n.accent = new);
            }
        });
        submenu(ui, "Text size", |ui| {
            for (s, label) in TextSize::ALL {
                if Entry::new(label).chosen(size == s).show(ui).clicked() {
                    self.restyle(id, |n| n.size = s);
                }
            }
        });
    }

    fn restyle(&mut self, id: &str, change: impl Fn(&mut Note)) {
        let chosen = self.held_with(id);
        self.edit_layout(|w| {
            for o in w.objects.iter_mut().filter(|o| chosen.contains_key(&o.id)) {
                let Content::Text(old) = &o.content else { continue };
                let mut new = old.clone();
                change(&mut new);
                if new != *old {
                    o.set_content(Content::Text(new));
                }
            }
        });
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

    #[test]
    fn a_note_shows_less_from_further_away() {
        let at = |size, zoom: f32| level(size, 240.0 * zoom, zoom);
        assert_eq!(at(TextSize::Small, 0.5), Level::Full);
        assert_eq!(at(TextSize::Small, 0.4), Level::FirstLine);
        assert_eq!(at(TextSize::Small, 0.2), Level::Block);
        assert_eq!(at(TextSize::Large, 0.4), Level::Full, "large letters can be read from further away");
    }
}
