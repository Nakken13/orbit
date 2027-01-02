//! Code snippets: fixed letters, the name of the language, and a button that copies.

use eframe::egui::text::LayoutJob;
use eframe::egui::{Painter, Rect, Ui, pos2};

use super::note::{Draft, Level, level, sheet, title};
use super::zoomed::{laid_out, line, put};
use super::{Editor, Face, corner, full};
use crate::app::App;
use crate::app::controls::{Button, Entry, submenu};
use crate::geometry::Point;
use crate::icons::Icon;
use crate::objects::{Content, Object, Snippet, Text, TextSize};
use crate::theme::size::{self, Size};
use crate::theme::{self, space};

/// World size of a new one.
const NEW: (f64, f64) = (360.0, 220.0);
/// World height of the row that names the language.
const HEAD: f32 = 20.0;

fn mono(text: &str, letters: Size, width: f32) -> LayoutJob {
    LayoutJob::simple(text.to_owned(), theme::mono(letters.points()), theme::TEXT, width)
}

impl Face for Snippet {
    fn min_size(&self) -> (f64, f64) {
        (160.0, 80.0)
    }

    fn paint(&self, p: &Painter, r: Rect, zoom: f32) {
        sheet(p, r, zoom, theme::CANVAS);
        if full(r, zoom) {
            let inner = r.shrink(space::S * zoom);
            let head = HEAD * zoom;
            let font = theme::ui_font(size::zoomed(size::CAPTION, zoom));
            let at = pos2(inner.left(), inner.top() + head / 2.0);
            line(p, at, &self.language, font, theme::SECONDARY, inner.width());
            let code = inner.with_min_y((inner.top() + head).min(inner.bottom()));
            if let Some((words, scale)) = laid_out(p, &self.code, size::BODY, zoom, code, mono) {
                put(p, words, code, scale);
                return;
            }
        }
        title(p, r.shrink(space::XS), level(TextSize::Small, r.width(), zoom) != Level::Block, self.title());
    }

    fn editable(&self) -> bool {
        true
    }

    fn editor(&self) -> Option<Box<dyn Editor>> {
        let language = self.language.clone();
        let make = move |code| Content::Snippet(Snippet { code, language: language.clone() });
        Some(Draft::of(&self.code, theme::CANVAS, size::BODY, Box::new(make)).with(mono, ""))
    }
}

impl App {
    /// An empty one at a free place near `at`, ready to be written.
    pub(in crate::app) fn create_snippet(&mut self, at: Point) {
        let Some(code) = Text::new("") else { return };
        let snippet = Snippet { code, language: String::new() };
        let id = self.place_new(Content::Snippet(snippet), NEW, at);
        self.begin_edit(&id);
    }

    pub(super) fn snippet_pointed(&mut self, ui: &mut Ui, o: &Object, r: Rect, zoom: f32) {
        let Content::Snippet(snippet) = &o.content else { return };
        if full(r, zoom) && corner(ui, self, r, 0, Button::icon(Icon::Copy, "Copy code")) {
            self.set_clipboard(snippet.code.as_str().to_owned());
        }
    }

    pub(in crate::app) fn snippet_menu(&mut self, ui: &mut Ui, id: &str) {
        let Some(Content::Snippet(snippet)) = self.doc.current().object(id).map(|o| o.content.clone()) else {
            return;
        };
        if Entry::new("Copy code").show(ui).clicked() {
            self.set_clipboard(snippet.code.as_str().to_owned());
        }
        submenu(ui, "Language", |ui| {
            let all = [("", "None")].into_iter().chain(Snippet::LANGUAGES.map(|l| (l, l)));
            for (language, label) in all {
                if Entry::new(label).chosen(snippet.language == language).show(ui).clicked() {
                    let new = Snippet { language: language.to_owned(), ..snippet.clone() };
                    self.set_contents(vec![(id.to_owned(), Content::Snippet(new))]);
                }
            }
        });
    }
}
