//! Text while the zoom changes. Laying out hundreds of texts takes longer than a frame, so the letters of
//! the last layout are scaled, and a few texts at a time are laid out again.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::epaint::Vertex;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{Color32, Context, FontId, Galley, Id, Mesh, Painter, Pos2, Rect, Vec2, pos2, vec2};

use crate::app::widgets::{self, whole};
use crate::objects::Text;
use crate::theme;
use crate::theme::size::{self, Size};

/// Seconds without a change after which the zoom has come to rest.
const REST: f64 = 0.09;
/// Most texts that are laid out in one frame. The others wait, or stay scaled a little longer.
const MOST: usize = 60;
/// Letters have a smallest and a largest size, which scaling does not know. This far from the size they
/// would have at rest, as a ratio, they do not wait for it.
const OFF: f32 = 0.1;

/// The last layout of a text in one frame.
#[derive(Clone)]
struct Laid {
    zoom: f32,
    size: Vec2,
    pass: u64,
}

#[derive(Clone)]
struct Texts {
    zoom: f32,
    since: f64,
    pass: u64,
    /// How many may still be laid out in this frame.
    left: usize,
    /// By address and size of the letters. Copies share their text, in frames that may differ.
    laid: HashMap<(usize, u32), Vec<Laid>>,
}

/// Draws in `r` as much of `text` as fits, in letters that are `letters` large at zoom 1. False when the
/// text has to wait for a later frame, which is asked for: something shorter goes in its place.
pub(super) fn paragraph(p: &Painter, text: &Text, letters: Size, zoom: f32, r: Rect) -> bool {
    let Some((words, scale)) = laid_out(p, text, letters, zoom, r, plain) else { return false };
    put(p, words, r, scale);
    true
}

pub(super) fn plain(text: &str, letters: Size, width: f32) -> LayoutJob {
    LayoutJob::simple(text.to_owned(), theme::ui_font(letters), theme::TEXT, width)
}

/// A text whose first line is a title, in letters of this size.
pub(super) fn titled(text: &str, letters: Size, width: f32) -> LayoutJob {
    let (title, rest) = text.split_at(text.find('\n').map_or(text.len(), |at| at + 1));
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    // Also when it is empty: a text without a part has no row for the caret.
    job.append(title, 0.0, TextFormat::simple(theme::semibold(letters), theme::TEXT));
    if !rest.is_empty() {
        job.append(rest, 0.0, TextFormat::simple(theme::ui_font(letters), theme::TEXT));
    }
    job
}

/// What shows in `r` of a text, and how much larger it has to be drawn. None when it has to wait.
pub(super) fn laid_out(
    p: &Painter,
    text: &Text,
    letters: Size,
    zoom: f32,
    r: Rect,
    job: impl Fn(&str, Size, f32) -> LayoutJob,
) -> Option<(Arc<Galley>, f32)> {
    let (laid_at, place) = layout_for(p.ctx(), text, letters, zoom, r.size())?;
    let size = size::zoomed(letters, laid_at);
    let words = beginning(text.as_str(), place.y / size.points(), place.x / size.points());
    Some((p.layout_job(job(words, size, place.x)), zoom / laid_at))
}

pub(super) fn put(p: &Painter, words: Arc<Galley>, r: Rect, scale: f32) {
    let p = p.with_clip_rect(r.intersect(p.clip_rect()));
    if scale == 1.0 {
        p.galley(r.min, words, theme::TEXT);
    } else {
        p.add(scaled(p.ctx(), &words, r, scale));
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

/// The zoom to lay out `text` for, and the size there of its place, which is `size` large at `zoom`. None
/// when the text has to wait for a later frame, which is asked for.
fn layout_for(ctx: &Context, text: &Text, letters: Size, zoom: f32, size: Vec2) -> Option<(f32, Vec2)> {
    let (now, pass) = (ctx.input(|i| i.time), ctx.cumulative_pass_nr());
    let font = |zoom| size::zoomed(letters, zoom).points();
    let key = (text.as_str().as_ptr() as usize, letters.points().to_bits());
    let (laid, resting) = ctx.data_mut(|d| {
        let new = || Texts { zoom, since: now, pass, left: MOST, laid: HashMap::new() };
        let all = d.get_temp_mut_or_insert_with(Id::unique("texts of the canvas"), new);
        if all.pass != pass {
            // What the frame before this one did not draw is gone, from the cache of egui too.
            all.laid.retain(|_, l| {
                l.retain(|l| l.pass + 1 == pass);
                !l.is_empty()
            });
            (all.pass, all.left) = (pass, MOST);
        }
        if all.zoom != zoom {
            (all.zoom, all.since) = (zoom, now);
        }
        let resting = now - all.since >= REST;
        let same = all.laid.entry(key).or_default();
        // Frames lie on whole pixels, so a size is known to one pixel, at both zooms.
        let off = |l: &Laid| (l.size * (zoom / l.zoom) - size).abs().max_elem();
        let near = |l: &&mut Laid| off(l) <= if l.zoom == zoom { 1.0 } else { 1.0 + zoom / l.zoom };
        let known = same.iter_mut().filter(near).min_by(|a, b| off(a).total_cmp(&off(b)));
        let Some(l) = known else {
            let new = (all.left > 0).then_some(Laid { zoom, size, pass });
            all.left -= usize::from(new.is_some());
            same.extend(new.clone());
            return (new, resting);
        };
        l.pass = pass;
        let ratio = font(l.zoom) * (zoom / l.zoom) / font(zoom);
        if l.zoom != zoom && all.left > 0 && (resting || (ratio - 1.0).abs() > OFF) {
            all.left -= 1;
            (l.zoom, l.size) = (zoom, size);
        }
        (Some(l.clone()), resting)
    });
    let Some(laid) = laid else {
        ctx.request_repaint();
        return None;
    };
    if laid.zoom != zoom {
        ctx.request_repaint_after(if resting { Duration::ZERO } else { Duration::from_secs_f64(REST) });
    }
    Some((laid.zoom, laid.size))
}

/// The letters that show in `r` of a text drawn for another size. egui can scale a text too, but copies all
/// that it knows about each letter: three times slower for hundreds of notes.
fn scaled(ctx: &Context, text: &Galley, r: Rect, scale: f32) -> Mesh {
    let [w, h] = ctx.fonts(|f| f.font_image_resolution());
    let texel = vec2(1.0 / w as f32, 1.0 / h as f32);
    let shown = text.rows.partition_point(|row| row.pos.y * scale < r.height());
    let mut all = Mesh::default();
    for row in &text.rows[..shown] {
        let (letters, first) = (&row.row.visuals.mesh, all.vertices.len() as u32);
        all.indices.extend(letters.indices.iter().map(|i| first + i));
        all.vertices.extend(letters.vertices.iter().map(|v| Vertex {
            pos: r.min + (row.pos.to_vec2() + v.pos.to_vec2()) * scale,
            uv: (v.uv.to_vec2() * texel).to_pos2(),
            color: v.color,
        }));
    }
    all
}

/// A single line, vertically centred at `left`, that ends with an ellipsis at `width`. Laid out once,
/// whatever the width: only what shows of it changes.
pub(super) fn line(p: &Painter, left: Pos2, text: &str, font: FontId, color: Color32, width: f32) {
    let all = whole(p, text, font.clone(), color);
    if all.size().x <= width {
        widgets::put(p, left, all);
        return;
    }
    let dots = whole(p, "…", font, color);
    let room = width - dots.size().x;
    let letters = all.rows.iter().flat_map(|r| &r.row.glyphs);
    let fit = letters.map(|g| (g.chr, g.pos.x + g.advance_width)).take_while(|(_, end)| *end <= room);
    let end = fit.filter(|(c, _)| !c.is_whitespace()).last().map_or(0.0, |(_, end)| end);
    let mut shown = p.clip_rect();
    shown.max.x = shown.max.x.min(left.x + end);
    widgets::put(&p.with_clip_rect(shown), left, all);
    widgets::put(p, pos2(left.x + end, left.y), dots);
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
