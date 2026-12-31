//! Plain text and sticky notes.

use std::collections::HashMap;
use std::time::Duration;

use eframe::egui::epaint::Vertex;
use eframe::egui::{Color32, Context, Event, Galley, Id, Mesh, Painter, Pos2, Rect, Ui, Vec2, pos2, vec2};

use super::{Editor, Face};
use crate::app::App;
use crate::app::controls::{Entry, submenu, swatch, text_area};
use crate::app::widgets;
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
        if level == Level::Full {
            let inner = r.shrink(space::S * zoom);
            let (laid_at, place) = laid_out_for(p.ctx(), &self.text, zoom, inner.size());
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
        let title = beginning(self.title(), 1.0, inner.width() / font.size);
        widgets::text(p, pos2(inner.left(), y), title, font, theme::TEXT, inner.width());
    }

    fn editor(&self) -> Option<Box<dyn Editor>> {
        Some(Box::new(Draft { text: self.text.as_str().to_owned(), kept: self.clone() }))
    }
}

/// The letters of a text as they were drawn for another size. egui can scale a text too, but copies all
/// that it knows about each letter: three times slower for hundreds of notes.
fn scaled(ctx: &Context, text: &Galley, at: Pos2, scale: f32) -> Mesh {
    let [w, h] = ctx.fonts(|f| f.font_image_resolution());
    let texel = vec2(1.0 / w as f32, 1.0 / h as f32);
    let mut all = Mesh::default();
    all.reserve_vertices(text.num_vertices);
    all.reserve_triangles(text.num_indices / 3);
    for row in &text.rows {
        let (letters, first) = (&row.row.visuals.mesh, all.vertices.len() as u32);
        all.indices.extend(letters.indices.iter().map(|i| first + i));
        all.vertices.extend(letters.vertices.iter().map(|v| Vertex {
            pos: at + (row.pos.to_vec2() + v.pos.to_vec2()) * scale,
            uv: (v.uv.to_vec2() * texel).to_pos2(),
            color: v.color,
        }));
    }
    all
}

/// The zoom that all texts are laid out for, and the size there of the frame of `text`, now `size` large. The
/// zoom follows `zoom` once that has come to rest: laying out hundreds of notes at every step would take
/// longer than a frame.
fn laid_out_for(ctx: &Context, text: &Text, zoom: f32, size: Vec2) -> (f32, Vec2) {
    /// Seconds without a change.
    const REST: f64 = 0.09;
    /// Further apart, letters are too blurred and lines too different.
    const NEAR: std::ops::Range<f32> = 0.5..2.0;
    /// Frames lie on whole pixels. Their size changes by one when they move, and their size at another
    /// zoom is known only this well.
    const PIXELS: (f32, f32) = (1.0, 3.0);
    #[derive(Clone)]
    struct Laid {
        at: f32,
        last: f32,
        since: f64,
        /// Sizes in use at that zoom, by the address of the text. Copies share their text.
        sizes: HashMap<usize, Vec<Vec2>>,
    }
    let now = ctx.input(|i| i.time);
    let (at, size) = ctx.data_mut(|d| {
        let new = || Laid { at: zoom, last: zoom, since: now, sizes: HashMap::new() };
        let laid = d.get_temp_mut_or_insert_with(Id::unique("zoom of the notes"), new);
        if laid.last != zoom {
            (laid.last, laid.since) = (zoom, now);
        }
        if laid.at != zoom && (now - laid.since >= REST || !NEAR.contains(&(zoom / laid.at))) {
            laid.at = zoom;
            laid.sizes.clear();
        }
        let size = size * (laid.at / zoom);
        let most = if laid.at == zoom { PIXELS.0 } else { PIXELS.1 };
        let sizes = laid.sizes.entry(text.as_str().as_ptr() as usize).or_default();
        let off = |s: &Vec2| (*s - size).abs().max_elem();
        let known = sizes.iter().copied().min_by(|a, b| off(a).total_cmp(&off(b))).filter(|s| off(s) <= most);
        if known.is_none() {
            sizes.push(size);
        }
        (laid.at, known.unwrap_or(size))
    });
    if at != zoom {
        ctx.request_repaint_after(Duration::from_secs_f64(REST));
    }
    (at, size)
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
    kept: Note,
}

impl Editor for Draft {
    fn show(&mut self, ui: &mut Ui, id: Id, r: Rect, zoom: f32) -> Result<Option<Content>, &'static str> {
        sheet(ui.painter(), r, zoom, paper(self.kept.accent, theme::NOTE_TINT));
        // Laying out megabytes only to refuse them would stop the window.
        let fits = |e: &Event| !matches!(e, Event::Paste(t) if t.len() > MAX_TEXT);
        let refused = ui.input_mut(|i| {
            let all = i.events.len();
            i.events.retain(fits);
            i.events.len() < all
        });
        let font = theme::ui_font(size::zoomed(points(self.kept.size), zoom));
        if text_area(ui, id, r, &mut self.text, font, space::S * zoom) {
            let Some(text) = Text::new(&self.text) else {
                self.text = self.kept.text.as_str().to_owned();
                return Err(TOO_LONG);
            };
            self.kept.text = text;
            return Ok(Some(Content::Text(self.kept.clone())));
        }
        if refused { Err(TOO_LONG) } else { Ok(None) }
    }
}

impl App {
    /// Color and size of a note, or of all that are selected with it.
    pub(in crate::app) fn note_menu(&mut self, ui: &mut Ui, id: &str) {
        let Some(Content::Text(note)) = self.doc.current().object(id).map(|o| &o.content) else { return };
        let (accent, size) = (note.accent, note.size);
        submenu(ui, "Color", |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (i, c) in (0..).zip(theme::ACCENTS) {
                    if swatch(ui, c, accent == Some(i), &format!("Color {}", i + 1)).clicked() {
                        self.restyle(id, |n| n.accent = Some(i));
                    }
                }
            });
            if Entry::new("No color").chosen(accent.is_none()).show(ui).clicked() {
                self.restyle(id, |n| n.accent = None);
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
