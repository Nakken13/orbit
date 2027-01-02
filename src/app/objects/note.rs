//! Plain text and sticky notes.

use eframe::egui::text::LayoutJob;
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{Color32, Event, Id, Margin, Painter, Rect, Ui, pos2};

use super::zoomed::{line, paragraph, plain};
use super::{Editor, Face};
use crate::app::App;
use crate::app::controls::{Entry, accents, submenu, text_area};
use crate::geometry::Point;
use crate::objects::{Content, MAX_TEXT, Note, Object, Text, TextSize};
use crate::theme::{self, radius, size, space};

pub(super) const TOO_LONG: &str = "The text of one object is at most 64 KB";

/// World size of a new note.
const NOTE: (f64, f64) = (240.0, 160.0);
/// Color of the paper of a new note.
const PAPER: u8 = 2;

/// Letters have a smallest size on screen. Below this one they would be so much larger than their place
/// that a frame holds too little of its text.
const LEGIBLE: f32 = 6.5;
/// Narrowest frame on screen whose first line says something.
const LINE: f32 = 72.0;
/// Narrowest block on screen with a title.
const TITLE: f32 = 28.0;

/// How much of a note shows, from near to far.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Level {
    Full,
    FirstLine,
    /// A block in the color of the note, with a title when there is room.
    Block,
}

pub(super) fn level(size: TextSize, width: f32, zoom: f32) -> Level {
    if points(size).points() * zoom >= LEGIBLE {
        Level::Full
    } else if width >= LINE {
        Level::FirstLine
    } else {
        Level::Block
    }
}

pub(super) fn points(size: TextSize) -> size::Size {
    match size {
        TextSize::Small => size::BODY,
        TextSize::Medium => size::TITLE,
        TextSize::Large => size::LARGEST,
    }
}

/// Color of the paper, `bare` without an accent. From afar it stands for the object.
pub(super) fn tint(accent: Option<u8>, bare: Color32, near: bool) -> Color32 {
    let strength = if near { theme::NOTE_TINT } else { theme::NOTE_BLOCK };
    match accent.and_then(|a| theme::ACCENTS.get(usize::from(a))) {
        Some(a) => theme::RAISED.blend(theme::alpha(*a, strength)),
        None if near => bare,
        None => theme::HOVER,
    }
}

/// A title on one line of its own: at the top of `inner`, or in its middle. Nothing when it has no room.
pub(super) fn title(p: &Painter, inner: Rect, top: bool, title: &str) {
    let font = theme::ui_font(size::CAPTION);
    let row = font.size + space::XS;
    if inner.height() < row || inner.width() < TITLE {
        return;
    }
    let y = if top { inner.top() + row / 2.0 } else { inner.center().y };
    // More than fit, even of the narrowest letters. In large steps, so that the text stays the same during
    // most of a zoom.
    let most = (inner.width() as usize).next_power_of_two() * 5 / 8;
    let title = title.char_indices().nth(most).map_or(title, |(end, _)| &title[..end]);
    line(p, pos2(inner.left(), y), title, font, theme::TEXT, inner.width());
}

pub(super) fn sheet(p: &Painter, r: Rect, zoom: f32, color: Color32) {
    p.rect_filled(r, radius::zoomed(radius::PANEL, zoom), color);
}

impl Face for Note {
    fn paint(&self, p: &Painter, r: Rect, zoom: f32) {
        let level = level(self.size, r.width(), zoom);
        let near = level != Level::Block;
        // Plain text lies on the canvas itself.
        sheet(p, r, zoom, tint(self.accent, theme::CANVAS, near));
        let inner = r.shrink(space::S * zoom);
        if level == Level::Full && paragraph(p, &self.text, points(self.size), zoom, inner) {
            return;
        }
        title(p, r.shrink(space::XS), near, self.title());
    }

    fn editable(&self) -> bool {
        true
    }

    fn editor(&self) -> Option<Box<dyn Editor>> {
        let note = self.clone();
        let make = move |text| Content::Text(Note { text, ..note.clone() });
        let paper = tint(self.accent, theme::CANVAS, true);
        Some(Draft::of(&self.text, paper, points(self.size), Box::new(make)))
    }
}

/// A text that is written in as it is.
pub(super) struct Draft {
    text: String,
    /// The last one that was not too long.
    kept: Text,
    paper: Color32,
    letters: size::Size,
    layout: fn(&str, size::Size, f32) -> LayoutJob,
    /// Shown while nothing is written.
    hint: &'static str,
    /// The content that holds this text.
    make: Box<dyn Fn(Text) -> Content>,
    /// A paste was refused, and nobody has been told yet.
    refused: bool,
}

impl Draft {
    pub(super) fn of(
        text: &Text,
        paper: Color32,
        letters: size::Size,
        make: Box<dyn Fn(Text) -> Content>,
    ) -> Box<Self> {
        let (kept, text) = (text.clone(), text.as_str().to_owned());
        Box::new(Self { text, kept, paper, letters, layout: plain, hint: "", make, refused: false })
    }

    /// With other letters than those of a note, and words to show while it is empty.
    pub(super) fn with(
        mut self: Box<Self>,
        layout: fn(&str, size::Size, f32) -> LayoutJob,
        hint: &'static str,
    ) -> Box<Self> {
        (self.layout, self.hint) = (layout, hint);
        self
    }
}

/// Windows ends a line with two characters, and the first would stay as a letter that cannot be seen.
pub(super) fn plain_breaks(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

impl Editor for Draft {
    fn show(&mut self, ui: &mut Ui, id: Id, r: Rect, zoom: f32) -> Result<Option<Content>, &'static str> {
        sheet(ui.painter(), r, zoom, self.paper);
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
        let letters = size::zoomed(self.letters, zoom);
        let margin = Margin::same((space::S * zoom).round() as i8);
        let area = text_area(ui, id, r, &mut self.text, letters, margin, false, self.layout);
        if self.text.is_empty() && !self.hint.is_empty() {
            let (left, top) = (f32::from(margin.left), f32::from(margin.top));
            let at = pos2(r.left() + left, r.top() + top + letters.points() * 0.7);
            let font = theme::ui_font(letters);
            line(ui.painter(), at, self.hint, font, theme::SECONDARY, r.width() - 2.0 * left);
        }
        if area.response.changed() {
            let Some(text) = Text::new(&self.text) else {
                self.text = self.kept.as_str().to_owned();
                if let Some(caret) = before {
                    caret.store(ui.ctx(), id);
                }
                return Err(TOO_LONG);
            };
            self.kept = text.clone();
            return Ok(Some((self.make)(text)));
        }
        if std::mem::take(&mut self.refused) { Err(TOO_LONG) } else { Ok(None) }
    }
}

/// Color and size of the kinds that hold a text.
fn look(content: &mut Content) -> Option<(&mut Option<u8>, &mut TextSize)> {
    match content {
        Content::Text(note) => Some((&mut note.accent, &mut note.size)),
        Content::Checklist(list) => Some((&mut list.accent, &mut list.size)),
        Content::Document(_) | Content::Snippet(_) | Content::Link(_) => None,
        Content::Board(_) | Content::Unknown(_) => None,
    }
}

impl App {
    /// An empty note at a free place near `at`, ready to be written.
    pub(in crate::app) fn create_note(&mut self, at: Point) {
        self.write_new(Some(PAPER), at);
    }

    /// The same without paper.
    pub(in crate::app) fn create_text(&mut self, at: Point) {
        self.write_new(None, at);
    }

    fn write_new(&mut self, accent: Option<u8>, at: Point) {
        let Some(id) = self.place_text("", accent, at) else { return };
        self.begin_edit(&id);
    }

    /// `None` when the text is too long for one object.
    fn place_text(&mut self, text: &str, accent: Option<u8>, at: Point) -> Option<String> {
        let note = Note { accent, ..Text::new(text)?.into() };
        Some(self.place_new(Content::Text(note), NOTE, at))
    }

    /// Adds an object of this size at a free place near `at`.
    pub(super) fn place_new(&mut self, content: Content, size: (f64, f64), at: Point) -> String {
        let o = Object::new(content, self.doc.current().free_slot(size, at));
        let id = o.id.clone();
        self.add_objects(vec![o]);
        id
    }

    /// Makes a note of a text from the clipboard, near `at`. It is selected and not edited: a shortcut
    /// that is pressed next is for the canvas.
    pub(in crate::app) fn paste_note(&mut self, text: &str, at: Point) {
        let Some(id) = self.place_text(&plain_breaks(text), Some(PAPER), at) else {
            self.error(TOO_LONG);
            return;
        };
        self.reveal(&id);
        self.select_copies(vec![id]);
    }

    /// Color, size and form of a note or a checklist, or of all that are selected with it.
    pub(in crate::app) fn note_menu(&mut self, ui: &mut Ui, id: &str) {
        let Some(mut content) = self.doc.current().object(id).map(|o| o.content.clone()) else { return };
        let Some((accent, size)) = look(&mut content).map(|(accent, size)| (*accent, *size)) else { return };
        submenu(ui, "Color", |ui| {
            if let Some(new) = accents(ui, accent, ["Color", "No color"]) {
                self.restyle(id, |accent, _| *accent = new);
            }
        });
        submenu(ui, "Text size", |ui| {
            for (s, label) in TextSize::ALL {
                if Entry::new(label).chosen(size == s).show(ui).clicked() {
                    self.restyle(id, |_, size| *size = s);
                }
            }
        });
        let other = match content {
            Content::Text(_) => "Turn into a checklist",
            _ => "Turn into a note",
        };
        if Entry::new(other).show(ui).clicked() {
            self.convert(id);
        }
    }

    fn restyle(&mut self, id: &str, change: impl Fn(&mut Option<u8>, &mut TextSize)) {
        let chosen = self.held_with(id);
        let objects = self.doc.current().objects.iter().filter(|o| chosen.contains_key(&o.id));
        let changed = objects.filter_map(|o| {
            let mut new = o.content.clone();
            let (accent, size) = look(&mut new)?;
            change(accent, size);
            (new != o.content).then(|| (o.id.clone(), new))
        });
        let changed = changed.collect();
        self.set_contents(changed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_shows_less_from_further_away() {
        let at = |size, zoom: f32| level(size, 240.0 * zoom, zoom);
        assert_eq!(at(TextSize::Small, 0.5), Level::Full);
        assert_eq!(at(TextSize::Small, 0.4), Level::FirstLine);
        assert_eq!(at(TextSize::Small, 0.2), Level::Block);
        assert_eq!(at(TextSize::Large, 0.4), Level::Full, "large letters can be read from further away");
    }
}
