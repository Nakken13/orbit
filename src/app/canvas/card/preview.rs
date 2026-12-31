//! Excerpts of terminals drawn too small to be used. One cache holds all of them, within a limit.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::emath::GuiRounding;
use eframe::egui::epaint::Vertex;
use eframe::egui::{Context, Mesh, Painter, Pos2, Rect, Shape, Vec2, vec2};

use super::content::Scroll;
use super::header::COMPACT;
use crate::app::App;
use crate::geometry::Detail;
use crate::model::Session;
use crate::terminal::Terminal;
use crate::terminal::render::{CursorLook, Geometry, Glyphs, Spec, build, cell_size, excerpt};
use crate::theme::{motion, size, space};

/// Bytes for all excerpts, from `PERFORMANCE_PLAN.md`.
const LIMIT: usize = 16 * 1024 * 1024;
/// Shortest time between two excerpts of a terminal that keeps printing.
pub(super) const PACE: Duration = Duration::from_millis(250);
/// Bytes of a character: two copies of its corners, and a part for backgrounds and lines.
const SIGN: usize = 2 * (4 * size_of::<Vertex>() + 6 * size_of::<u32>()) * 5 / 4;

/// Of a preview on this part of the screen: all that is under its header.
pub(super) fn body(r: Rect) -> Rect {
    super::body(r, COMPACT.min(r.height()))
}

/// Where the first letter of an excerpt goes, on a whole pixel.
pub(super) fn origin(r: Rect, ppp: f32) -> Pos2 {
    (body(r).min + Vec2::splat(space::S)).round_to_pixels(ppp)
}

impl App {
    /// The last useful rows of a terminal, in the size of a caption or in its own when that is larger. Returns
    /// its place in the history.
    pub(super) fn paint_excerpt(&mut self, p: &Painter, s: &Session, r: Rect) -> Scroll {
        // Only the border of the card reaches into the window.
        if !p.clip_rect().is_positive() {
            return Scroll::default();
        }
        let shown = self.live.values().filter(|l| l.detail == Some(Detail::Preview)).count();
        let live = &self.live[&s.id];
        let term = live.term.as_ref().expect("it has a terminal");
        let (grid, ppp) = (term.size(), p.ctx().pixels_per_point());
        // One that comes into view during a flight is made as it will be at the end.
        let zoom = self.heading().zoom;
        let card = Rect::from_min_size(r.min, vec2((s.rect.w * zoom) as f32, (s.rect.h * zoom) as f32));
        let room = body(card).shrink(space::S);
        let cell = cell_size(size::CAPTION.points(), self.ratio).max(self.cell * zoom as f32);
        let cols = ((room.width() / cell.x).ceil() as usize).clamp(1, grid.cols.into());
        let rows = ((room.height() / cell.y) as usize).clamp(1, grid.rows.into());
        let moving = self.camera_flying();
        let previews = &mut self.canvas.previews;
        let spec = Spec::new(cell, self.ratio, ppp, rows, cols, CursorLook::None);
        let glyphs = &mut self.glyphs;
        let (mesh, scroll) =
            previews.get(live.run, origin(r, ppp), spec, moving, shown, term, glyphs, &self.ctx);
        p.add(Shape::Mesh(mesh));
        scroll
    }

    /// Excerpts made so far, and bytes of those kept.
    #[doc(hidden)]
    pub fn preview_work(&self) -> (u64, usize) {
        (self.canvas.previews.made, self.canvas.previews.bytes())
    }
}

/// By the run of the terminal: another start has another content.
pub struct Previews {
    kept: HashMap<u64, Kept>,
    limit: usize,
    /// Counts the drawings, to know which excerpt was drawn the longest ago.
    drawn: u64,
    /// Excerpts made so far.
    made: u64,
}

struct Kept {
    geometry: Geometry,
    /// Kept too, so that a terminal is locked only when its excerpt is made.
    scroll: Scroll,
    epoch: u64,
    spec: Spec,
    generation: u64,
    made: Instant,
    drawn: u64,
    /// When the terminal itself took its place.
    left: Option<Instant>,
}

impl Default for Previews {
    fn default() -> Self {
        Self { kept: HashMap::new(), limit: LIMIT, drawn: 0, made: 0 }
    }
}

impl Previews {
    fn bytes(&self) -> usize {
        self.kept.values().map(|k| k.geometry.bytes()).sum()
    }

    /// Characters of each excerpt when all `shown` ones must fit in the cache together. Without this limit,
    /// each frame would make again those that did not.
    fn share(&self, shown: usize) -> usize {
        self.limit / shown.max(1) / SIGN
    }

    /// Made again when the terminal has printed, but not more often than [`PACE`] allows. While the camera is
    /// `moving` it keeps its size: others would be seen for one frame, and the text would jump at each.
    #[allow(clippy::too_many_arguments)]
    fn get(
        &mut self,
        run: u64,
        origin: Pos2,
        mut spec: Spec,
        moving: bool,
        shown: usize,
        term: &Terminal,
        glyphs: &mut Glyphs,
        ctx: &Context,
    ) -> (Arc<Mesh>, Scroll) {
        self.drawn += 1;
        let (generation, epoch) = (term.generation(), glyphs.epoch());
        let kept = self.kept.get_mut(&run).filter(|k| (k.epoch, k.spec.ppp) == (epoch, spec.ppp));
        if moving && let Some(k) = &kept {
            spec = k.spec;
        }
        if let Some(k) = kept.filter(|k| k.spec == spec) {
            let wait = PACE.saturating_sub(k.made.elapsed());
            let changed = k.generation != generation;
            if !changed || !wait.is_zero() {
                if changed {
                    ctx.request_repaint_after(wait);
                }
                (k.drawn, k.left) = (self.drawn, None);
                return (k.geometry.at(origin, 1.0), k.scroll);
            }
        }
        let share = self.share(shown);
        let (mesh, scroll) = term.with(|t| {
            let lines = excerpt(t.grid(), spec.rows, spec.cols, share);
            (build(t, lines, &spec, glyphs, ctx), Scroll::of(t))
        });
        self.made += 1;
        let mut geometry = Geometry::new(mesh);
        let mesh = geometry.at(origin, 1.0);
        let made = Instant::now();
        let drawn = self.drawn;
        self.keep(run, Kept { geometry, scroll, epoch, spec, generation, made, drawn, left: None });
        (mesh, scroll)
    }

    fn keep(&mut self, run: u64, new: Kept) {
        self.kept.remove(&run);
        let Some(room) = self.limit.checked_sub(new.geometry.bytes()) else { return };
        while self.bytes() > room {
            let Some(oldest) = self.kept.iter().min_by_key(|(_, k)| k.drawn).map(|(run, _)| *run) else {
                break;
            };
            self.kept.remove(&oldest);
        }
        self.kept.insert(run, new);
    }

    /// Forgets terminals that are gone. Hidden ones may come back, so theirs stay while there is room.
    pub fn retain(&mut self, runs: impl Fn(u64) -> bool) {
        self.kept.retain(|run, _| runs(*run));
    }

    /// The terminal itself is drawn from now on, and its excerpt fades out.
    pub fn leave(&mut self, run: u64) {
        if let Some(k) = self.kept.get_mut(&run) {
            k.left = Some(Instant::now());
        }
    }

    /// The excerpt that a terminal has just replaced, and how far the change is, from 0 to 1.
    pub fn leaving(&mut self, run: u64, origin: Pos2, epoch: u64) -> Option<(Arc<Mesh>, f32)> {
        let k = self.kept.get_mut(&run)?;
        let part = motion::progress(k.left?.elapsed(), motion::PANEL, false);
        if part >= 1.0 || k.epoch != epoch {
            k.left = None;
            return None;
        }
        Some((k.geometry.at(origin, 1.0), part))
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Color32, Rect, pos2, vec2};

    use super::*;
    use crate::terminal::render::CursorLook;

    /// An excerpt of this many cells, all with a sign.
    fn kept(cells: usize, drawn: u64) -> Kept {
        let mut mesh = Mesh::default();
        for _ in 0..cells {
            mesh.add_colored_rect(Rect::from_min_size(pos2(0.0, 0.0), vec2(6.0, 13.0)), Color32::WHITE);
        }
        let spec = Spec::new(vec2(6.0, 13.0), 0.586, 1.0, 1, cells, CursorLook::None);
        let made = Instant::now();
        Kept {
            geometry: Geometry::new(mesh),
            scroll: Scroll::default(),
            epoch: 0,
            spec,
            generation: 0,
            made,
            drawn,
            left: None,
        }
    }

    fn runs(p: &Previews) -> Vec<u64> {
        let mut runs: Vec<u64> = p.kept.keys().copied().collect();
        runs.sort_unstable();
        runs
    }

    #[test]
    fn the_limit_holds_and_the_excerpt_drawn_the_longest_ago_goes_first() {
        let mut p = Previews { limit: 1024 * 1024, ..Default::default() };
        for run in 0..20 {
            p.keep(run, kept(1000, run));
            assert!(p.bytes() <= p.limit, "{} bytes after {run}", p.bytes());
        }
        assert_eq!(runs(&p), [15, 16, 17, 18, 19], "200 KB each");
        p.kept.get_mut(&15).unwrap().drawn = 20;
        p.keep(20, kept(1000, 21));
        assert_eq!(runs(&p), [15, 17, 18, 19, 20]);
        p.keep(20, kept(2000, 22));
        assert_eq!(runs(&p), [15, 18, 19, 20], "the one before does not count, so only one leaves");
        p.keep(21, kept(10_000, 23));
        assert_eq!(runs(&p), [15, 18, 19, 20], "larger than the limit: not kept, and nothing leaves for it");
        p.retain(|run| run != 19);
        assert_eq!(runs(&p), [15, 18, 20]);
    }

    #[test]
    fn excerpts_on_screen_together_fit_in_the_cache() {
        let mut p = Previews::default();
        for shown in [1, 20, 100] {
            for run in 0..shown {
                p.keep(run as u64, kept(p.share(shown), run as u64));
            }
            assert_eq!(p.kept.len(), shown);
            p.retain(|_| false);
        }
        assert!(p.share(20) > 80 * 38, "a full window of text for each of 20");
    }
}
