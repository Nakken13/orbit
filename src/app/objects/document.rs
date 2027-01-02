//! Markdown documents as pages. Only the blocks in view are laid out, and a file is read and parsed on a
//! thread of its own.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    Context, CursorIcon, FontId, Galley, Id, Painter, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2,
};

use super::checklist::paint_box;
use super::note::{Draft, Level, level, sheet, title};
use super::{Editor, Face};
use crate::app::controls::Entry;
use crate::app::widgets;
use crate::app::{App, Msg};
use crate::geometry::Point;
use crate::markdown::{Block, Kind, Mark, Span, parse};
use crate::objects::{Content, Document, Object, Text, TextSize, read};
use crate::theme::{self, border, radius, size, space};

/// World size of a new one.
const NEW: (f64, f64) = (360.0, 420.0);
/// World units of one turn of the wheel.
const TURN: f32 = 48.0;
/// Of a level of a list or a quote, and of the place of a mark, in world units.
const STEP: f32 = 16.0;

type Slot = Arc<OnceLock<Result<Arc<[Block]>, &'static str>>>;

/// What has been parsed and where each page is. Lives in the memory of egui: none of it is saved.
#[derive(Clone, Default)]
struct Pages {
    pass: u64,
    /// By the address of the text, which is kept so that no other text can get that address.
    own: HashMap<u64, (u64, Text, Slot)>,
    files: HashMap<u64, (u64, Slot)>,
    /// The first block in view, and how much of it is above the view, in world units.
    scrolls: HashMap<u64, (usize, f32)>,
}

fn key(doc: &Document) -> u64 {
    match doc {
        Document::Own { text } => text.as_str().as_ptr() as u64,
        Document::File { file } => {
            let mut h = DefaultHasher::new();
            file.hash(&mut h);
            h.finish()
        }
    }
}

fn pages<T>(ctx: &Context, f: impl FnOnce(&mut Pages) -> T) -> T {
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<Pages>(Id::unique("pages of documents"))))
}

/// The blocks of a document. `None` while its file is read, which asks for a frame when it is done.
fn blocks(ctx: &Context, doc: &Document) -> Option<Result<Arc<[Block]>, &'static str>> {
    let (pass, key) = (ctx.cumulative_pass_nr(), key(doc));
    let (slot, new) = pages(ctx, |all| {
        if all.pass != pass {
            // What no frame draws any more is forgotten, and read again when it comes back.
            all.own.retain(|_, (seen, ..)| *seen + 1 >= pass);
            all.files.retain(|_, (seen, _)| *seen + 1 >= pass);
            all.pass = pass;
        }
        let mut new = false;
        let (seen, slot) = match doc {
            Document::Own { text } => {
                let (seen, _, slot) = all.own.entry(key).or_insert_with(|| {
                    new = true;
                    (pass, text.clone(), Slot::default())
                });
                (seen, slot)
            }
            Document::File { .. } => {
                let (seen, slot) = all.files.entry(key).or_insert_with(|| {
                    new = true;
                    (pass, Slot::default())
                });
                (seen, slot)
            }
        };
        *seen = pass;
        (slot.clone(), new)
    });
    match doc {
        // At most 64 KB: parsed at once.
        Document::Own { text } => Some(slot.get_or_init(|| Ok(parse(text.as_str()).into())).clone()),
        Document::File { file } => {
            if new {
                load(ctx.clone(), file.clone(), slot.clone());
            }
            slot.get().cloned()
        }
    }
}

fn load(ctx: Context, file: PathBuf, slot: Slot) {
    std::thread::spawn(move || {
        let _ = slot.set(read(&file).map(|text| parse(&text).into()));
        ctx.request_repaint();
    });
}

/// Words of one block, and where they start in it.
struct Words {
    at: Vec2,
    galley: Arc<Galley>,
    /// Which letters lead where.
    links: Vec<(Range<usize>, Arc<str>)>,
}

/// One block, laid out for one width.
struct Piece {
    height: f32,
    /// Where its words and its background begin.
    indent: f32,
    gap: f32,
    words: Vec<Words>,
    mark: Option<(Vec2, Mark)>,
}

fn words(p: &Painter, spans: &[Span], font: &dyn Fn(bool) -> FontId, width: f32, at: Vec2) -> Words {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let (mut links, mut count) = (Vec::new(), 0);
    for s in spans {
        let mut f = TextFormat::simple(font(s.bold), theme::TEXT);
        f.italics = s.italic;
        if s.code {
            f.font_id = theme::mono(f.font_id.size);
            f.background = theme::HOVER;
        }
        if s.struck {
            f.strikethrough = widgets::line(p.ctx(), border::NORMAL, theme::SECONDARY);
        }
        let end = count + s.text.chars().count();
        if let Some(url) = &s.link {
            f.underline = widgets::line(p.ctx(), border::NORMAL, theme::TEXT);
            links.push((count..end, url.clone()));
        }
        count = end;
        job.append(&s.text, 0.0, f);
    }
    Words { at, galley: p.layout_job(job), links }
}

fn lay(p: &Painter, b: &Block, width: f32, zoom: f32) -> Piece {
    let letters = match b.kind {
        Kind::Heading(1) => size::LARGEST,
        Kind::Heading(2) => size::TITLE,
        _ => size::BODY,
    };
    let letters = size::zoomed(letters, zoom);
    let heading = matches!(b.kind, Kind::Heading(_) | Kind::Row { head: true });
    let code = b.kind == Kind::Code;
    let font = move |bold: bool| {
        if code {
            theme::mono(letters.points())
        } else if bold || heading {
            theme::semibold(letters)
        } else {
            theme::ui_font(letters)
        }
    };
    let item = matches!(b.kind, Kind::Item(_));
    let indent = (f32::from(b.depth) + f32::from(b.quote) + f32::from(u8::from(item))) * STEP * zoom;
    let indent = indent.min(width / 2.0);
    let room = (width - indent).max(1.0);
    let gap = if b.joined { 0.0 } else { space::S * zoom };
    let top = gap + if code { space::XS * zoom } else { 0.0 };
    let words: Vec<Words> = match b.kind {
        Kind::Rule => Vec::new(),
        Kind::Row { .. } => {
            let cells = b.cells();
            let column = room / cells.len().max(1) as f32;
            let cell = |(i, spans): (usize, &Vec<Span>)| {
                let at = vec2(indent + column * i as f32, top);
                words(p, spans, &font, (column - space::S * zoom).max(1.0), at)
            };
            cells.iter().enumerate().map(cell).collect()
        }
        _ => {
            let inner = if code { (room - 2.0 * space::S * zoom).max(1.0) } else { room };
            let left = if code { indent + space::S * zoom } else { indent };
            vec![words(p, &b.spans, &font, inner, vec2(left, top))]
        }
    };
    let tall = words.iter().map(|w| w.galley.size().y).fold(0.0, f32::max);
    let after = if code { space::XS * zoom } else { 0.0 };
    let height = (top + tall + after).max(gap + space::S * zoom);
    let mark = match b.kind {
        // A cut item has its mark once.
        Kind::Item(mark) if !b.joined => Some((vec2(indent - STEP * zoom, gap), mark)),
        _ => None,
    };
    Piece { height, indent, gap, words, mark }
}

fn draw(p: &Painter, b: &Block, piece: &Piece, origin: Pos2, width: f32, zoom: f32) {
    let line = |color| widgets::line(p.ctx(), border::NORMAL, color);
    // The words of an item start one step further, after its mark.
    let item = if matches!(b.kind, Kind::Item(_)) { STEP * zoom } else { 0.0 };
    let (indent, gap) = ((piece.indent - item).max(0.0), piece.gap);
    for level in 0..b.quote {
        let x = origin.x + f32::from(level) * STEP * zoom + space::XS * zoom;
        p.vline(x, origin.y..=origin.y + piece.height, line(theme::SECONDARY));
    }
    let whole = Rect::from_min_size(origin + vec2(indent, gap), vec2(width - indent, piece.height - gap));
    match b.kind {
        Kind::Code => {
            p.rect_filled(whole, radius::zoomed(radius::MARK, zoom), theme::CANVAS);
        }
        Kind::Rule => {
            p.hline(whole.x_range(), whole.center().y, line(theme::BORDER_HOVER));
        }
        Kind::Row { .. } => {
            p.hline(whole.x_range(), whole.bottom(), line(theme::BORDER));
        }
        _ => {}
    }
    for w in &piece.words {
        p.galley(origin + w.at, w.galley.clone(), theme::TEXT);
    }
    let Some((at, mark)) = piece.mark else { return };
    let letters = size::zoomed(size::BODY, zoom);
    let row = piece.words.first().and_then(|w| w.galley.rows.first()).map_or(0.0, |r| r.rect().height());
    let at = origin + at;
    let middle = pos2(at.x, at.y + row / 2.0);
    let text = |t: String| {
        let galley = widgets::whole(p, &t, theme::ui_font(letters), theme::TEXT);
        widgets::put(p, middle, galley);
    };
    match mark {
        Mark::Bullet => text("•".into()),
        Mark::Number(n) => text(format!("{n}.")),
        Mark::Task(done) => {
            let side = Vec2::splat(letters.points() * 0.9);
            let r = Rect::from_min_size(middle - vec2(0.0, side.y / 2.0), side);
            paint_box(p, r, done, false);
        }
    }
}

/// The blocks that show in `r`, with the place of each. Brings the scroll of the page back inside it.
fn visible(p: &Painter, doc: &Document, all: &[Block], r: Rect, zoom: f32) -> Vec<(usize, Pos2, Piece)> {
    let Some(last) = all.len().checked_sub(1) else { return Vec::new() };
    let key = key(doc);
    let (mut first, mut above) = pages(p.ctx(), |a| a.scrolls.get(&key).copied().unwrap_or_default());
    let height = |i: usize| lay(p, &all[i], r.width(), zoom).height / zoom;
    first = first.min(last);
    let mut again = true;
    let shown = loop {
        while above < 0.0 && first > 0 {
            first -= 1;
            above += height(first);
        }
        above = above.max(0.0);
        while first < last {
            let h = height(first);
            if above < h {
                break;
            }
            above -= h;
            first += 1;
        }
        let mut y = r.top() - above * zoom;
        let mut shown = Vec::new();
        for (i, b) in all.iter().enumerate().skip(first) {
            if y >= r.bottom() {
                break;
            }
            let piece = lay(p, b, r.width(), zoom);
            let next = y + piece.height;
            shown.push((i, pos2(r.left(), y), piece));
            y = next;
        }
        // Room left below the end: the page goes back down, as far as its beginning.
        let room = r.bottom() - y;
        if std::mem::take(&mut again) && room > 0.5 && (first, above) != (0, 0.0) {
            above -= room / zoom;
            continue;
        }
        break shown;
    };
    pages(p.ctx(), |a| a.scrolls.insert(key, (first, above)));
    shown
}

fn inside(r: Rect, zoom: f32) -> Rect {
    r.shrink(space::M * zoom)
}

/// Whether the letters of a page are large enough to be drawn.
fn readable(zoom: f32) -> bool {
    level(TextSize::Small, 0.0, zoom) == Level::Full
}

impl Face for Document {
    fn min_size(&self) -> (f64, f64) {
        (160.0, 100.0)
    }

    fn paint(&self, p: &Painter, r: Rect, zoom: f32) {
        sheet(p, r, zoom, theme::RAISED);
        let full = readable(zoom);
        let page = full.then(|| blocks(p.ctx(), self));
        let note = match &page {
            Some(Some(Ok(all))) => {
                let inner = inside(r, zoom);
                let clip = p.with_clip_rect(inner.intersect(p.clip_rect()));
                for (i, at, piece) in visible(&clip, self, all, inner, zoom) {
                    draw(&clip, &all[i], &piece, at, inner.width(), zoom);
                }
                return;
            }
            Some(Some(Err(why))) => why,
            Some(None) => "Reading…",
            None => self.title(),
        };
        let far = level(TextSize::Small, r.width(), zoom) == Level::Block;
        title(p, r.shrink(space::XS), !far, note);
    }

    fn editable(&self) -> bool {
        matches!(self, Self::Own { .. })
    }

    fn editor(&self) -> Option<Box<dyn Editor>> {
        let Self::Own { text } = self else { return None };
        let make = |text| Content::Document(Self::Own { text });
        Some(Draft::of(text, theme::RAISED, size::BODY, Box::new(make)))
    }
}

impl App {
    /// An empty one at a free place near `at`, ready to be written.
    pub(in crate::app) fn create_document(&mut self, at: Point) {
        let Some(text) = Text::new("") else { return };
        let id = self.place_new(Content::Document(Document::Own { text }), NEW, at);
        self.begin_edit(&id);
    }

    /// Asks for a file, and makes a document of it near `at`.
    pub(in crate::app) fn pick_document(&mut self, at: Point) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new().add_filter("Markdown or text", &["md", "markdown", "txt"]);
            if let Some(file) = dialog.pick_file() {
                let _ = tx.send(Msg::Document(file, at));
                ctx.request_repaint();
            }
        });
    }

    pub(in crate::app) fn link_document(&mut self, file: PathBuf, at: Point) {
        let id = self.place_new(Content::Document(Document::File { file }), NEW, at);
        self.select_only(&id);
        self.reveal(&id);
    }

    /// A linked file is read when it comes into view: this reads it again while it stays there.
    pub(in crate::app) fn document_menu(&mut self, ui: &mut Ui, id: &str) {
        let Some(Content::Document(doc @ Document::File { .. })) =
            self.doc.current().object(id).map(|o| &o.content)
        else {
            return;
        };
        let key = key(doc);
        if Entry::new("Reload the file").show(ui).clicked() {
            pages(&self.ctx, |a| a.files.remove(&key));
            self.ctx.request_repaint();
        }
    }

    /// Scrolls a selected document. The wheel moves the canvas over any other.
    pub(in crate::app) fn scroll_document(&mut self, id: &str, notches: f32) -> bool {
        if notches == 0.0 || !self.selected().iter().any(|s| s == id) {
            return false;
        }
        let Some(Content::Document(doc)) = self.doc.current().object(id).map(|o| &o.content) else {
            return false;
        };
        if !readable(self.doc.current().camera.zoom as f32) {
            return false;
        }
        let key = key(doc);
        pages(&self.ctx, |a| a.scrolls.entry(key).or_default().1 -= notches * TURN);
        self.ctx.request_repaint();
        true
    }

    /// Shows where a link of a document leads, and opens it on Ctrl+click.
    pub(in crate::app) fn link_pointed(&mut self, ui: &Ui, o: &Object, r: Rect, zoom: f32) {
        let Content::Document(doc) = &o.content else { return };
        let Some(pointer) = ui.input(|i| i.pointer.latest_pos()) else { return };
        // Nothing is laid out again for a pointer that is on no words.
        let inner = inside(r, zoom);
        if !readable(zoom) || !inner.contains(pointer) {
            return;
        }
        let Some(Ok(all)) = blocks(ui.ctx(), doc) else { return };
        let p = ui.painter().with_clip_rect(inner.intersect(ui.clip_rect()));
        let found = visible(&p, doc, &all, inner, zoom)
            .into_iter()
            .find_map(|(_, at, piece)| piece.words.iter().find_map(|w| link_at(w, at + w.at, pointer)));
        let Some((area, url)) = found else { return };
        // Without Ctrl the press is for the object: selecting and moving it.
        if !ui.input(|i| i.modifiers.command) {
            ui.interact(area, ui.scope_id().with((&o.id, "link")), Sense::hover()).on_hover_text(&*url);
            return;
        }
        self.canvas.buttons.push(area);
        let press = ui.interact(area, ui.scope_id().with((&o.id, "link")), Sense::CLICK);
        let press = press.on_hover_cursor(CursorIcon::PointingHand);
        if press.on_hover_text(&*url).clicked() {
            self.open_web(&url);
        }
    }

    pub(in crate::app) fn open_web(&mut self, url: &str) {
        let safe = crate::platform::shell::is_safe_url(url);
        if !safe {
            self.error("Only web links can be opened");
        } else if let Some(opened) = &mut self.test_links {
            opened.push(url.to_owned());
        } else if !crate::platform::shell::open_url(url) {
            self.error("The link could not be opened");
        }
    }
}

/// The part of a link under the pointer, on one row, and where it leads.
fn link_at(words: &Words, origin: Pos2, pointer: Pos2) -> Option<(Rect, Arc<str>)> {
    let mut before = 0;
    for row in &words.galley.rows {
        let letters = &row.row.glyphs;
        let top = origin + row.pos.to_vec2();
        for (range, url) in &words.links {
            let from = range.start.saturating_sub(before).min(letters.len());
            let to = range.end.saturating_sub(before).min(letters.len());
            let Some((first, last)) = letters[from..to].first().zip(letters[from..to].last()) else {
                continue;
            };
            let ends = (first.pos.x, last.pos.x + last.advance_width);
            let area =
                Rect::from_min_max(pos2(top.x + ends.0, top.y), pos2(top.x + ends.1, top.y + row.row.size.y));
            if area.contains(pointer) {
                return Some((area, url.clone()));
            }
        }
        before += letters.len() + usize::from(row.ends_with_newline);
    }
    None
}
