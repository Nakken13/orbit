//! Turns emulator cells into a single textured mesh per terminal.
//!
//! Glyphs come from egui's shared atlas, so all terminals use one texture. Each glyph is rasterized
//! for its exact on-screen size and drawn 1:1, which keeps text sharp at every zoom level.

use std::collections::HashMap;
use std::sync::Arc;

use alacritty_terminal::grid::{Dimensions, Grid};
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::search::Match;
use alacritty_terminal::term::{Term, TermMode, cell::Cell};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Rgb};
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{Color32, Context, FontFamily, FontId, Mesh, Pos2, Rect, Vec2, pos2, vec2};

use super::palette::Palette;
use crate::theme;

/// Ratio of advance width to font size of the terminal font, measured once.
pub fn advance_ratio(ctx: &Context) -> f32 {
    let id = FontId::monospace(100.0);
    ctx.fonts_mut(|f| f.glyph_width(&id, 'M')).max(1.0) / 100.0
}

/// Logical cell size at 100 % zoom. Whole points, so common display scales give whole pixels.
pub fn cell_size(font_size: f32, ratio: f32) -> Vec2 {
    let w = (font_size * ratio).round().max(4.0);
    vec2(w, (w / ratio * 1.25).round())
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    c: char,
    bold: bool,
    /// Font size in half physical pixels.
    size: u16,
    /// Horizontal subpixel offset in quarter pixels.
    bin: u8,
}

#[derive(Clone, Copy)]
struct Quad {
    offset: Vec2,
    size: Vec2,
    uv: Rect,
    advance: f32,
    colored: bool,
}

/// Glyph positions in the shared atlas, valid for one atlas `epoch`.
pub struct Glyphs {
    simple: HashMap<Key, Option<Quad>>,
    clusters: HashMap<(String, Key), Vec<Quad>>,
    atlas: [usize; 2],
    fill: f32,
    /// Sizes are kept in points, so they are only right at this scale.
    ppp: f32,
    epoch: u64,
}

impl Default for Glyphs {
    fn default() -> Self {
        Self {
            simple: HashMap::new(),
            clusters: HashMap::new(),
            atlas: [1, 1],
            fill: 0.0,
            ppp: 1.0,
            epoch: 0,
        }
    }
}

const MAX_CACHED: usize = 6000;
/// Combining characters drawn per cell; programs can attach any number.
const MAX_COMBINING: usize = 8;

impl Glyphs {
    /// Drops positions that egui invalidated by growing or clearing its atlas, and those of another
    /// display scale.
    pub fn begin_frame(&mut self, ctx: &Context) {
        let (atlas, fill) = ctx.fonts(|f| (f.font_image_resolution(), f.font_atlas_fill_ratio()));
        let ppp = ctx.pixels_per_point();
        if atlas != self.atlas || fill + 1e-4 < self.fill || ppp != self.ppp {
            self.simple.clear();
            self.clusters.clear();
            self.epoch += 1;
        }
        (self.atlas, self.fill, self.ppp) = (atlas, fill, ppp);
    }

    /// Positions stay valid when forgotten, so this is safe in the middle of a frame.
    fn make_room(&mut self) {
        if self.simple.len() + self.clusters.len() >= MAX_CACHED {
            self.simple.clear();
            self.clusters.clear();
        }
    }

    /// True when the atlas grew while meshes were built, making this frame's coordinates stale.
    pub fn atlas_changed(&self, ctx: &Context) -> bool {
        ctx.fonts(|f| f.font_image_resolution()) != self.atlas
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    fn layout(&self, ctx: &Context, text: &str, key: Key) -> Vec<Quad> {
        let ppp = ctx.pixels_per_point();
        let family = if key.bold { FontFamily::Name(theme::MONO_BOLD.into()) } else { FontFamily::Monospace };
        let mut job = LayoutJob::default();
        job.append(
            text,
            f32::from(key.bin) * 0.25 / ppp,
            TextFormat::simple(FontId::new(f32::from(key.size) * 0.5 / ppp, family), Color32::WHITE),
        );
        let galley = ctx.fonts_mut(|f| f.layout_job(job));
        let [w, h] = self.atlas.map(|v| v as f32);
        galley
            .rows
            .first()
            .map(|row| {
                row.row
                    .glyphs
                    .iter()
                    .filter(|g| !g.uv_rect.is_nothing())
                    .map(|g| {
                        let uv = g.uv_rect;
                        Quad {
                            // Relative to the vertical middle of the row, so any font centres.
                            offset: vec2(g.pos.x + uv.offset.x, g.pos.y + uv.offset.y - row.row.size.y / 2.0),
                            size: uv.size,
                            uv: Rect::from_min_max(
                                pos2(f32::from(uv.min[0]) / w, f32::from(uv.min[1]) / h),
                                pos2(f32::from(uv.max[0]) / w, f32::from(uv.max[1]) / h),
                            ),
                            advance: g.advance_width,
                            colored: g.is_color,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn get(&mut self, ctx: &Context, key: Key) -> Option<Quad> {
        if let Some(q) = self.simple.get(&key) {
            return *q;
        }
        let q = self.layout(ctx, key.c.encode_utf8(&mut [0; 4]), key).first().copied();
        self.make_room();
        self.simple.insert(key, q);
        q
    }

    fn cluster(&mut self, ctx: &Context, cell: &Cell, extra: &[char], key: Key) -> Vec<Quad> {
        let text: String = std::iter::once(cell.c).chain(extra.iter().copied().take(MAX_COMBINING)).collect();
        if let Some(q) = self.clusters.get(&(text.clone(), key)) {
            return q.clone();
        }
        let q = self.layout(ctx, &text, key);
        self.make_room();
        self.clusters.insert((text, key), q.clone());
        q
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorLook {
    None,
    Hollow,
    Solid,
}

/// What to draw. Doubles as the cache key together with content generation and atlas epoch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spec {
    pub cell: Vec2,
    /// Font size in half physical pixels.
    pub font: u16,
    pub ppp: f32,
    /// Most lines and columns.
    pub rows: usize,
    pub cols: usize,
    pub cursor: CursorLook,
}

impl Spec {
    /// Rounds the font down so that a glyph never exceeds its cell.
    pub fn new(cell: Vec2, ratio: f32, ppp: f32, rows: usize, cols: usize, cursor: CursorLook) -> Self {
        let font = ((cell.x / ratio * ppp * 2.0) + 0.05).floor().max(4.0) as u16;
        Self { cell, font, ppp, rows, cols, cursor }
    }
}

fn color(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

/// Viewport lines of an excerpt, from top to bottom: the last ones that say something in their first `cols`
/// columns, with fewer than `signs` characters in all. When those of the whole screen fit with what is between
/// them, nothing is left out.
pub fn excerpt(grid: &Grid<Cell>, rows: usize, cols: usize, signs: usize) -> Vec<usize> {
    let offset = grid.display_offset() as i32;
    let cols = Column(cols.min(grid.columns()));
    let mut left = signs;
    let useful = (0..grid.screen_lines()).rev().filter(|&row| {
        let cells = &grid[Line(row as i32 - offset)][..cols];
        left = left.saturating_sub(cells.iter().filter(|c| is_drawn(c)).count());
        left > 0 && says_something(cells)
    });
    let mut lines: Vec<usize> = useful.collect();
    lines.reverse();
    match (lines.first(), lines.last()) {
        (Some(&first), Some(&last)) if last - first < rows => (first..=last).collect(),
        _ => lines.split_off(lines.len().saturating_sub(rows)),
    }
}

fn is_drawn(cell: &Cell) -> bool {
    cell.c != '\0' && !cell.c.is_whitespace() && !cell.flags.contains(Flags::HIDDEN)
}

/// False for an empty row, a part of a frame, and a prompt where nothing is typed.
fn says_something(cells: &[Cell]) -> bool {
    let mut signs = cells.iter().filter(|c| is_drawn(c) && !('\u{2500}'..='\u{257f}').contains(&c.c));
    match (signs.next(), signs.next()) {
        (None, _) => false,
        (Some(only), None) => !matches!(only.c, '>' | '❯' | '›' | '$' | '%' | '#'),
        _ => true,
    }
}

/// Builds the mesh of these viewport lines, one under the other, with its origin at the top-left cell
/// corner. The caller places it on a whole physical pixel.
pub fn build<T>(
    term: &Term<T>,
    lines: impl IntoIterator<Item = usize>,
    spec: &Spec,
    glyphs: &mut Glyphs,
    ctx: &Context,
) -> Mesh {
    build_marked(term, lines, &[], spec, glyphs, ctx)
}

/// [`build`] with the matches of a search, in the order of the grid. `lines` must go down the screen.
pub fn build_marked<T>(
    term: &Term<T>,
    lines: impl IntoIterator<Item = usize>,
    marks: &[Match],
    spec: &Spec,
    glyphs: &mut Glyphs,
    ctx: &Context,
) -> Mesh {
    let palette = Palette::default();
    let grid = term.grid();
    let overrides = term.colors();
    let offset = grid.display_offset() as i32;
    let selection = term.selection.as_ref().and_then(|s| s.to_range(term));
    let ppp = spec.ppp;
    let px = |v: f32| (v * ppp).round() / ppp;
    let cw = spec.cell.x;
    let ch = spec.cell.y;
    let whole = ((cw * ppp) - (cw * ppp).round()).abs() < 0.01;
    let hair = (ppp.round().max(1.0)) / ppp;

    let mut back = Mesh::default();
    let mut front = Mesh::default();
    let cursor_point = grid.cursor.point;
    let cursor_shape = if term.mode().contains(TermMode::SHOW_CURSOR) {
        term.cursor_style().shape
    } else {
        CursorShape::Hidden
    };
    let cols = spec.cols.min(grid.columns());
    // The first match that does not end above the cell being drawn.
    let mut next_mark = 0;

    for (row, line) in lines.into_iter().filter(|&l| l < grid.screen_lines()).enumerate() {
        let line = Line(line as i32 - offset);
        let cells = &grid[line];
        let (y0, y1) = (px(row as f32 * ch), px((row + 1) as f32 * ch));
        let mut run: Option<(usize, Color32)> = None;
        // Tint of the match of the cell on the left, for the second half of a wide character.
        let mut left = None;
        for col in 0..=cols {
            let mut bg = None;
            if col < cols {
                let cell = &cells[Column(col)];
                let point = Point::new(line, Column(col));
                let selected = selection.is_some_and(|s| s.contains(point));
                let flags = cell.flags;
                let bold = flags.contains(Flags::BOLD);
                let mut fg = palette.resolve(cell.fg, overrides, bold, flags.contains(Flags::DIM));
                let mut back_color = palette.resolve(cell.bg, overrides, false, false);
                let mut filled = cell.bg != Color::Named(NamedColor::Background);
                if flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut fg, &mut back_color);
                    filled = true;
                }
                let mut fg = color(fg);
                if filled {
                    bg = Some(color(back_color));
                }
                while marks.get(next_mark).is_some_and(|m| *m.end() < point) {
                    next_mark += 1;
                }
                let mut mark = marks
                    .get(next_mark)
                    .filter(|m| m.contains(&point))
                    .map(|_| if selected { theme::MATCH_CURRENT } else { theme::MATCH });
                if flags.contains(Flags::WIDE_CHAR_SPACER) {
                    mark = mark.or(left);
                }
                left = mark;
                if let Some(tint) = mark {
                    bg = Some(tint);
                } else if selected {
                    bg = Some(theme::SELECTION);
                }
                let wide = flags.contains(Flags::WIDE_CHAR);
                let x0 = col as f32 * cw;
                let span = if wide { 2.0 } else { 1.0 };
                if spec.cursor != CursorLook::None && point == cursor_point {
                    let area = Rect::from_min_max(pos2(px(x0), y0), pos2(px(x0 + cw * span), y1));
                    let tint = color(palette.cursor);
                    match (spec.cursor, cursor_shape) {
                        (_, CursorShape::Hidden) => {}
                        (CursorLook::Hollow, _) | (_, CursorShape::HollowBlock) => {
                            outline(&mut front, area, hair, theme::MUTED);
                        }
                        (_, CursorShape::Beam) => {
                            let w = (hair * 2.0).min(area.width());
                            front.add_colored_rect(
                                Rect::from_min_size(area.min, vec2(w, area.height())),
                                tint,
                            );
                        }
                        (_, CursorShape::Underline) => {
                            let h = hair * 2.0;
                            front.add_colored_rect(
                                Rect::from_min_max(pos2(area.min.x, area.max.y - h), area.max),
                                tint,
                            );
                        }
                        _ => {
                            front.add_colored_rect(area, tint);
                            fg = color(palette.background);
                        }
                    }
                }
                let blank = matches!(cell.c, ' ' | '\0' | '\t')
                    || flags.intersects(
                        Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER | Flags::HIDDEN,
                    );
                if !blank {
                    let area = Rect::from_min_max(pos2(px(x0), y0), pos2(px(x0 + cw * span), y1));
                    if !box_glyph(&mut front, cell.c, area, fg, hair, ppp) {
                        let origin = x0 * ppp;
                        let bin = if whole { 0 } else { ((origin - origin.floor()) * 4.0) as u8 };
                        let key = Key { c: cell.c, bold, size: spec.font, bin };
                        let at = pos2(if whole { px(x0) } else { origin.floor() / ppp }, (y0 + y1) / 2.0);
                        let italic = flags.contains(Flags::ITALIC);
                        match cell.zerowidth() {
                            None => {
                                if let Some(q) = glyphs.get(ctx, key) {
                                    glyph(&mut front, q, at, cw * span, wide, italic, fg, ppp);
                                }
                            }
                            Some(extra) => {
                                for q in glyphs.cluster(ctx, cell, extra, key) {
                                    glyph(&mut front, q, at, cw * span, wide, italic, fg, ppp);
                                }
                            }
                        }
                    }
                }
                if flags.intersects(Flags::ALL_UNDERLINES) || cell.hyperlink().is_some() {
                    let tint = cell
                        .underline_color()
                        .map_or(fg, |c| color(palette.resolve(c, overrides, false, false)));
                    let y = y1 - hair * 2.0;
                    let (a, b) = (px(x0), px(x0 + cw));
                    front.add_colored_rect(Rect::from_min_max(pos2(a, y), pos2(b, y + hair)), tint);
                    if flags.contains(Flags::DOUBLE_UNDERLINE) {
                        let y = y - hair * 2.0;
                        front.add_colored_rect(Rect::from_min_max(pos2(a, y), pos2(b, y + hair)), tint);
                    }
                }
                if flags.contains(Flags::STRIKEOUT) {
                    let y = px((y0 + y1) / 2.0);
                    front.add_colored_rect(
                        Rect::from_min_max(pos2(px(x0), y), pos2(px(x0 + cw), y + hair)),
                        fg,
                    );
                }
            }
            if run.map(|r| r.1) != bg {
                if let Some((start, c)) = run {
                    back.add_colored_rect(
                        Rect::from_min_max(pos2(px(start as f32 * cw), y0), pos2(px(col as f32 * cw), y1)),
                        c,
                    );
                }
                run = bg.map(|c| (col, c));
            }
        }
    }
    back.append(front);
    back.vertices.shrink_to_fit();
    back.indices.shrink_to_fit();
    back
}

#[allow(clippy::too_many_arguments)]
fn glyph(mesh: &mut Mesh, q: Quad, at: Pos2, room: f32, wide: bool, italic: bool, fg: Color32, ppp: f32) {
    let mut scale = 1.0;
    // Fallback fonts can be wider than the cell grid allows.
    if q.advance > room * 1.15 && q.size.x > room {
        scale = room / q.size.x;
    }
    let shift = if wide { ((room - q.advance * scale) / 2.0).max(0.0) } else { 0.0 };
    let min = at + q.offset * scale + vec2(shift, 0.0);
    let min = pos2((min.x * ppp).round() / ppp, (min.y * ppp).round() / ppp);
    let rect = Rect::from_min_size(min, q.size * scale);
    let first = mesh.vertices.len();
    mesh.add_rect_with_uv(rect, q.uv, if q.colored { Color32::WHITE } else { fg });
    if italic {
        // Synthetic slant around the baseline.
        for v in &mut mesh.vertices[first..] {
            v.pos.x += (at.y - v.pos.y) * 0.2;
        }
    }
}

fn outline(mesh: &mut Mesh, r: Rect, w: f32, c: Color32) {
    for side in [
        Rect::from_min_max(r.min, pos2(r.max.x, r.min.y + w)),
        Rect::from_min_max(pos2(r.min.x, r.max.y - w), r.max),
        Rect::from_min_max(r.min, pos2(r.min.x + w, r.max.y)),
        Rect::from_min_max(pos2(r.max.x - w, r.min.y), r.max),
    ] {
        mesh.add_colored_rect(side, c);
    }
}

/// Line weights towards left, right, up and down: 0 none, 1 light, 2 heavy.
fn box_arms(c: char) -> Option<[u8; 4]> {
    Some(match c {
        '─' => [1, 1, 0, 0],
        '━' => [2, 2, 0, 0],
        '│' => [0, 0, 1, 1],
        '┃' => [0, 0, 2, 2],
        '┌' => [0, 1, 0, 1],
        '┐' => [1, 0, 0, 1],
        '└' => [0, 1, 1, 0],
        '┘' => [1, 0, 1, 0],
        '├' => [0, 1, 1, 1],
        '┤' => [1, 0, 1, 1],
        '┬' => [1, 1, 0, 1],
        '┴' => [1, 1, 1, 0],
        '┼' => [1, 1, 1, 1],
        '┏' => [0, 2, 0, 2],
        '┓' => [2, 0, 0, 2],
        '┗' => [0, 2, 2, 0],
        '┛' => [2, 0, 2, 0],
        '┣' => [0, 2, 2, 2],
        '┫' => [2, 0, 2, 2],
        '┳' => [2, 2, 0, 2],
        '┻' => [2, 2, 2, 0],
        '╋' => [2, 2, 2, 2],
        '╴' => [1, 0, 0, 0],
        '╵' => [0, 0, 1, 0],
        '╶' => [0, 1, 0, 0],
        '╷' => [0, 0, 0, 1],
        '╸' => [2, 0, 0, 0],
        '╹' => [0, 0, 2, 0],
        '╺' => [0, 2, 0, 0],
        '╻' => [0, 0, 0, 2],
        _ => return None,
    })
}

/// Draws box-drawing and block elements as geometry so they join without gaps at any zoom.
fn box_glyph(mesh: &mut Mesh, c: char, r: Rect, fg: Color32, hair: f32, ppp: f32) -> bool {
    if !('\u{2500}'..='\u{259f}').contains(&c) {
        return false;
    }
    let snap = |v: f32| (v * ppp).round() / ppp;
    let light = snap((r.width() / 8.0).max(hair)).max(hair);
    let part = |x0: f32, y0: f32, x1: f32, y1: f32| {
        Rect::from_min_max(
            pos2(snap(r.min.x + r.width() * x0), snap(r.min.y + r.height() * y0)),
            pos2(snap(r.min.x + r.width() * x1), snap(r.min.y + r.height() * y1)),
        )
    };
    if let Some(arms) = box_arms(c) {
        let thick = |w: u8| light * f32::from(w);
        let (vx, hy) = (snap(r.center().x - light / 2.0), snap(r.center().y - light / 2.0));
        let bar = |w: u8, start: f32| {
            let t = thick(w);
            let a = snap(start + light / 2.0 - t / 2.0);
            (a, a + t)
        };
        let joint_x = bar(arms[2].max(arms[3]).max(1), vx);
        let joint_y = bar(arms[0].max(arms[1]).max(1), hy);
        for (i, &w) in arms.iter().enumerate().filter(|(_, w)| **w > 0) {
            let rect = match i {
                0 | 1 => {
                    let (y0, y1) = bar(w, hy);
                    if i == 0 {
                        Rect::from_min_max(pos2(r.min.x, y0), pos2(joint_x.1, y1))
                    } else {
                        Rect::from_min_max(pos2(joint_x.0, y0), pos2(r.max.x, y1))
                    }
                }
                _ => {
                    let (x0, x1) = bar(w, vx);
                    if i == 2 {
                        Rect::from_min_max(pos2(x0, r.min.y), pos2(x1, joint_y.1))
                    } else {
                        Rect::from_min_max(pos2(x0, joint_y.0), pos2(x1, r.max.y))
                    }
                }
            };
            mesh.add_colored_rect(rect, fg);
        }
        return true;
    }
    match c {
        '╭' | '╮' | '╯' | '╰' => {
            let (cx, cy) = (
                snap(r.center().x - light / 2.0) + light / 2.0,
                snap(r.center().y - light / 2.0) + light / 2.0,
            );
            let (sx, sy) = match c {
                '╭' => (1.0, 1.0),
                '╮' => (-1.0, 1.0),
                '╯' => (-1.0, -1.0),
                _ => (1.0, -1.0),
            };
            let edge_x = if sx > 0.0 { r.max.x } else { r.min.x };
            let edge_y = if sy > 0.0 { r.max.y } else { r.min.y };
            let radius = (edge_x - cx).abs().min((edge_y - cy).abs());
            let center = pos2(cx + sx * radius, cy + sy * radius);
            const STEPS: usize = 8;
            let ring = |i: usize, d: f32| {
                let a = std::f32::consts::FRAC_PI_2 * i as f32 / STEPS as f32;
                pos2(center.x - sx * (radius + d) * a.cos(), center.y - sy * (radius + d) * a.sin())
            };
            let base = mesh.vertices.len() as u32;
            for i in 0..=STEPS {
                mesh.colored_vertex(ring(i, light / 2.0), fg);
                mesh.colored_vertex(ring(i, -light / 2.0), fg);
            }
            for i in 0..STEPS as u32 {
                mesh.add_triangle(base + 2 * i, base + 2 * i + 1, base + 2 * i + 2);
                mesh.add_triangle(base + 2 * i + 1, base + 2 * i + 2, base + 2 * i + 3);
            }
            let half = light / 2.0;
            mesh.add_colored_rect(Rect::from_two_pos(pos2(cx - half, center.y), pos2(cx + half, edge_y)), fg);
        }
        '▀' => mesh.add_colored_rect(part(0.0, 0.0, 1.0, 0.5), fg),
        '▁'..='█' => {
            let n = (c as u32 - 0x2580) as f32 / 8.0;
            mesh.add_colored_rect(part(0.0, 1.0 - n, 1.0, 1.0), fg);
        }
        '▉'..='▏' => {
            let n = (0x2590 - c as u32) as f32 / 8.0;
            mesh.add_colored_rect(part(0.0, 0.0, n, 1.0), fg);
        }
        '▐' => mesh.add_colored_rect(part(0.5, 0.0, 1.0, 1.0), fg),
        '░' => mesh.add_colored_rect(r, fg.gamma_multiply(0.25)),
        '▒' => mesh.add_colored_rect(r, fg.gamma_multiply(0.5)),
        '▓' => mesh.add_colored_rect(r, fg.gamma_multiply(0.75)),
        '▔' => mesh.add_colored_rect(part(0.0, 0.0, 1.0, 0.125), fg),
        '▕' => mesh.add_colored_rect(part(0.875, 0.0, 1.0, 1.0), fg),
        '▖'..='▟' => {
            // Quadrants: upper-left, upper-right, lower-left, lower-right.
            const Q: [u8; 10] =
                [0b0010, 0b0001, 0b1000, 0b1011, 0b1001, 0b1110, 0b1101, 0b0100, 0b0110, 0b0111];
            let bits = Q[(c as u32 - 0x2596) as usize];
            for (bit, x, y) in [(8, 0.0, 0.0), (4, 0.5, 0.0), (2, 0.0, 0.5), (1, 0.5, 0.5)] {
                if bits & bit != 0 {
                    mesh.add_colored_rect(part(x, y, x + 0.5, y + 0.5), fg);
                }
            }
        }
        _ => return false,
    }
    true
}

/// A mesh built by [`build`], and its copy where it was last drawn.
#[derive(Default)]
pub struct Geometry {
    local: Mesh,
    placed: Option<(Pos2, f32, Arc<Mesh>)>,
}

impl Geometry {
    pub fn new(local: Mesh) -> Self {
        Self { local, placed: None }
    }

    /// Memory of both copies, whether or not the second one was made.
    pub fn bytes(&self) -> usize {
        2 * self.local.bytes_used()
    }

    pub fn at(&mut self, origin: Pos2, scale: f32) -> Arc<Mesh> {
        if let Some((at, s, mesh)) = &self.placed
            && *at == origin
            && *s == scale
        {
            return mesh.clone();
        }
        let mut mesh = self.local.clone();
        for v in &mut mesh.vertices {
            v.pos = origin + v.pos.to_vec2() * scale;
        }
        let mesh = Arc::new(mesh);
        self.placed = Some((origin, scale, mesh.clone()));
        mesh
    }
}

/// Mesh of one terminal, rebuilt only when something it depends on changed.
#[derive(Default)]
pub struct MeshCache {
    key: Option<(u64, u64, Spec)>,
    geometry: Geometry,
    pub rebuilds: u64,
}

impl MeshCache {
    /// While the camera is `moving`, the previous geometry is scaled instead of rasterizing text
    /// for sizes that are visible for a single frame.
    #[allow(clippy::too_many_arguments)]
    pub fn get(
        &mut self,
        origin: Pos2,
        generation: u64,
        mut spec: Spec,
        moving: bool,
        glyphs: &mut Glyphs,
        ctx: &Context,
        term: &super::Terminal,
    ) -> Arc<Mesh> {
        let mut scale = 1.0;
        if moving && let Some((_, _, old)) = self.key {
            let ratio = spec.cell.x / old.cell.x;
            if (0.5..2.0).contains(&ratio) && old.ppp == spec.ppp {
                scale = ratio;
                (spec.cell, spec.font) = (old.cell, old.font);
            }
        }
        let key = (generation, glyphs.epoch(), spec);
        if self.key != Some(key) {
            let mesh = term.with(|t| build_marked(t, 0..spec.rows, &term.marked(t), &spec, glyphs, ctx));
            self.geometry = Geometry::new(mesh);
            self.key = Some(key);
            self.rebuilds += 1;
        }
        self.geometry.at(origin, scale)
    }

    /// Releases geometry of a terminal that is no longer drawn.
    pub fn clear(&mut self) {
        *self = Self { rebuilds: self.rebuilds, ..Self::default() };
    }
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::grid::Scroll;
    use alacritty_terminal::index::Side;
    use alacritty_terminal::selection::{Selection, SelectionType};
    use alacritty_terminal::term::{Config, Term};
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

    use super::*;
    use crate::terminal::GridSize;

    /// The same physical size at another scale has another size in points.
    #[test]
    fn glyphs_follow_the_display_scale() {
        let ctx = Context::default();
        ctx.set_fonts(theme::fonts(None));
        let key = Key { c: 'M', bold: false, size: 28, bin: 0 };
        let mut kept = Glyphs::default();
        for ppp in [1.5, 1.0, 1.25] {
            ctx.set_pixels_per_point(ppp);
            let frame = |glyphs: &mut Glyphs| {
                let mut quad = None;
                let mut output = ctx.run_ui(eframe::egui::RawInput::default(), |ui| {
                    glyphs.begin_frame(ui.ctx());
                    quad = glyphs.get(ui.ctx(), key);
                });
                output.textures_delta.clear();
                quad.unwrap().size
            };
            assert_eq!(frame(&mut kept), frame(&mut Glyphs::default()), "at {ppp}");
        }
    }

    #[test]
    fn matches_are_marked_and_the_selected_one_stands_out() {
        let ctx = Context::default();
        ctx.set_fonts(theme::fonts(None));
        let config = Config { scrolling_history: 10, ..Config::default() };
        let mut t = Term::new(config, &GridSize { cols: 20, rows: 2 }, VoidListener);
        Processor::<StdSyncHandler>::new().advance(&mut t, "漢 ab".as_bytes());
        let at = |col| Point::new(Line(0), Column(col));
        t.selection = Some(Selection::new(SelectionType::Simple, at(3), Side::Left));
        t.selection.as_mut().unwrap().update(at(4), Side::Right);
        let cell = cell_size(14.0, 0.586);
        let spec = Spec::new(cell, 0.586, 1.0, 2, 20, CursorLook::None);
        let mut mesh = Mesh::default();
        let mut output = ctx.run_ui(eframe::egui::RawInput::default(), |ui| {
            let mut glyphs = Glyphs::default();
            glyphs.begin_frame(ui.ctx());
            let marks = [at(0)..=at(0), at(3)..=at(4)];
            mesh = build_marked(&t, 0..2, &marks, &spec, &mut glyphs, ui.ctx());
        });
        output.textures_delta.clear();
        let reach =
            |color| mesh.vertices.iter().filter(|v| v.color == color).map(|v| v.pos.x).reduce(f32::max);
        assert_eq!(reach(theme::MATCH), Some(2.0 * cell.x), "both halves of a wide character");
        assert_eq!(reach(theme::MATCH_CURRENT), Some(5.0 * cell.x));
        assert_eq!(reach(theme::SELECTION), None);
    }

    #[test]
    fn cells_are_whole_points() {
        let c = cell_size(14.0, 0.586);
        assert_eq!((c.x, c.x.fract(), c.y.fract()), (8.0, 0.0, 0.0));
    }

    #[test]
    fn font_never_exceeds_the_cell() {
        for zoom in 1..300 {
            let cell = cell_size(14.0, 0.586) * (zoom as f32 / 100.0);
            let s = Spec::new(cell, 0.586, 1.25, 10, 10, CursorLook::None);
            if s.font > 4 {
                assert!(f32::from(s.font) * 0.5 / 1.25 * 0.586 <= cell.x + 0.05);
            }
        }
    }

    #[test]
    fn box_drawing_fills_edge_to_edge() {
        let r = Rect::from_min_max(pos2(0.0, 0.0), pos2(8.0, 17.0));
        for c in "─│┌┐└┘├┤┬┴┼━┃╭╮╯╰█▀▄▌▐░▖▟".chars() {
            let mut m = Mesh::default();
            assert!(box_glyph(&mut m, c, r, Color32::WHITE, 1.0, 1.0), "{c}");
            let b = m.calc_bounds();
            assert!(!m.is_empty() && r.expand(0.01).contains_rect(b), "{c} {b:?}");
        }
        let mut m = Mesh::default();
        box_glyph(&mut m, '─', r, Color32::WHITE, 1.0, 1.0);
        let b = m.calc_bounds();
        assert_eq!((b.min.x, b.max.x), (0.0, 8.0));
        assert!(!box_glyph(&mut m, 'a', r, Color32::WHITE, 1.0, 1.0));
    }

    /// A grid of 12 columns with this text, and as many empty rows under it.
    fn grid(rows: usize, lines: &[&str]) -> Term<VoidListener> {
        let size = GridSize { cols: 12, rows: rows as u16 };
        let mut term = Term::new(Config::default(), &size, VoidListener);
        Processor::<StdSyncHandler>::new().advance(&mut term, lines.join("\r\n").as_bytes());
        term
    }

    #[test]
    fn an_excerpt_has_the_last_rows_that_say_something() {
        let answer = [
            "one",
            "",
            "two",
            "",
            "three",
            "",
            "╭──────────╮",
            "│ >\u{a0}       │",
            "╰──────────╯",
            "  ? help",
        ];
        for (rows, lines, room, want) in [
            // Everything fits, so nothing is left out but the empty end.
            (14, &answer[..], 10, (0..10).collect()),
            (14, &answer[..9], 5, (0..5).collect::<Vec<_>>()),
            (14, &["", "", "a", "", "b"], 3, vec![2, 3, 4]),
            // Room for less: gaps, frames and a prompt without a text go first.
            (14, &answer[..], 4, vec![0, 2, 4, 9]),
            (14, &answer[..], 9, vec![0, 2, 4, 9]),
            (14, &answer[..], 2, vec![4, 9]),
            (14, &answer[..], 1, vec![9]),
            // Text that is only signs still says something.
            (6, &["if a {", "}", "", "---", "█████░░░", "❯"], 3, vec![1, 3, 4]),
            (6, &["", "漢字", "", "é"], 2, vec![1, 3]),
            (6, &["$", "", ">"], 4, vec![]),
            (6, &[], 4, vec![]),
        ] {
            assert_eq!(excerpt(grid(rows, lines).grid(), room, 12, 1000), want, "{lines:?} in {room}");
        }
    }

    #[test]
    fn an_excerpt_ignores_what_its_right_edge_cuts() {
        let term = grid(4, &["left", "       right", "both   both", ""]);
        assert_eq!(excerpt(term.grid(), 2, 6, 1000), [0, 2]);
        assert_eq!(excerpt(term.grid(), 2, 12, 1000), [1, 2]);
        assert_eq!(excerpt(term.grid(), 2, 500, 1000), [1, 2]);
    }

    #[test]
    fn an_excerpt_follows_the_view_of_the_history_and_of_a_full_screen_program() {
        let mut term = grid(3, &["1", "2", "3", "4", "5", "6"]);
        term.scroll_display(Scroll::Delta(2));
        assert_eq!(excerpt(term.grid(), 2, 12, 1000), [1, 2]);
        let last = |t: &Term<VoidListener>| t.grid()[Line(2 - t.grid().display_offset() as i32)][Column(0)].c;
        assert_eq!(last(&term), '4');
        let term = grid(4, &["shell", "\x1b[?1049h\x1b[Hfile", "~", "\x1b[4;1Hstatus"]);
        assert_eq!(excerpt(term.grid(), 2, 12, 1000), [1, 3]);
    }

    #[test]
    fn an_excerpt_stops_at_its_number_of_characters() {
        let term = grid(6, &["aaaa", "", "bbbb", "", "cccc"]);
        let of = |signs| excerpt(term.grid(), 6, 12, signs);
        assert_eq!(of(13), [0, 1, 2, 3, 4]);
        assert_eq!(of(12), [2, 3, 4]);
        assert_eq!(of(5), [4]);
        assert!(of(4).is_empty());
    }
}
