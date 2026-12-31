//! Notices: what has just happened, and problems, which stay until they are dismissed.

use std::sync::Arc;
use std::time::Duration;

use alacritty_terminal::grid::Dimensions;
use eframe::egui::text::LayoutJob;
use eframe::egui::{
    self, Align, Area, Color32, Context, Galley, Id, LayerId, Layout, Order, Painter, Rect, Sense, UiBuilder,
    Vec2, pos2, vec2,
};

use crate::app::controls::{Button, icon_button};
use crate::app::widgets::panel;
use crate::app::{App, HEADER, PAD};
use crate::geometry::{self, Detail};
use crate::icons::{self, Icon};
use crate::theme::{self, bar, icon, size, space};

/// How many are in view at once.
const MOST: usize = 3;
/// Seconds that a passing notice stays.
const LIFE: f64 = 5.0;
/// Where long words wrap.
const WIDEST: f32 = 480.0;
/// Rows of text in one notice. Git writes a line for each file it cannot create.
const ROWS: usize = 6;

type Remedy = Box<dyn FnOnce(&mut App)>;

pub(in crate::app) struct Notice {
    error: bool,
    words: String,
    remedy: Option<(&'static str, Remedy)>,
    times: usize,
    /// Second at which it goes. Set when it is first drawn: before that, the clock of a window that
    /// rested tells an old time.
    until: Option<f64>,
    /// Tells its buttons from those of the others.
    number: u64,
}

impl Notice {
    /// Goes by itself.
    pub fn info(words: impl Into<String>) -> Self {
        Self { error: false, words: words.into(), remedy: None, times: 1, until: None, number: 0 }
    }

    /// Stays until it is dismissed.
    pub fn error(words: impl Into<String>) -> Self {
        Self { error: true, ..Self::info(words) }
    }

    /// Adds a button, the only one beside Dismiss. It also dismisses the notice. The words must tell what
    /// it is about: identical notices become one, with the newest button only.
    pub fn offer(self, label: &'static str, remedy: impl FnOnce(&mut App) + 'static) -> Self {
        Self { remedy: Some((label, Box::new(remedy))), ..self }
    }
}

#[derive(Default)]
pub(in crate::app) struct Notices {
    /// From the oldest. Only errors wait for room.
    list: Vec<Notice>,
    /// Under the top bars, because the cursor of the active terminal was in the usual place.
    at_top: bool,
    /// The pointer or the keyboard is on one of them, and none goes.
    held: bool,
    /// Second of the last frame.
    drawn: f64,
    added: u64,
}

/// A notice with its place in the bar still to be chosen.
struct Row {
    words: Arc<Galley>,
    times: Option<Arc<Galley>>,
    size: Vec2,
}

/// Where the notices go in this frame.
struct Place {
    rect: Rect,
    at_top: bool,
    shown: usize,
}

impl Notices {
    fn add(&mut self, new: Notice) {
        self.added += 1;
        let new = Notice { number: self.added, ..new };
        let waiting = self.list.len().saturating_sub(MOST);
        match self.list.iter().position(|n| n.error == new.error && n.words == new.words) {
            Some(i) => {
                let old = &self.list[i];
                let new = Notice { times: old.times + 1, number: old.number, ..new };
                if i < waiting {
                    self.list.remove(i);
                    self.list.push(new);
                } else {
                    self.list[i] = new;
                }
            }
            None => self.list.push(new),
        }
        if self.list.len() > MOST
            && let Some(i) = self.list[..self.list.len() - 1].iter().position(|n| !n.error)
        {
            self.list.remove(i);
        }
    }

    /// Takes away those whose time is over. Returns the seconds until the next one goes.
    fn pass(&mut self, now: f64) -> Option<f64> {
        let pause = if self.held { now - self.drawn } else { 0.0 };
        self.drawn = now;
        for n in self.list.iter_mut().filter(|n| !n.error) {
            n.until = Some(n.until.map_or(now + LIFE, |t| t + pause));
        }
        self.list.retain(|n| n.until.is_none_or(|t| t > now));
        self.list.iter().filter_map(|n| n.until).map(|t| t - now).min_by(f64::total_cmp)
    }

    fn measure(n: &Notice, p: &Painter, room: f32) -> Row {
        let times = (n.error && n.times > 1).then(|| {
            p.layout_no_wrap(format!("{} times", n.times), theme::ui_font(size::SMALL), theme::SECONDARY)
        });
        let button = n.remedy.as_ref().map(|(label, _)| action(label).measure(p).x);
        let beside: f32 = 2.0 * icon::HIT
            + space::S
            + times.iter().map(|g| g.size().x + space::S).sum::<f32>()
            + button.map_or(0.0, |w| w + space::XS);
        let wrap = WIDEST.min(room - beside);
        let mut words = LayoutJob::simple(n.words.clone(), theme::ui_font(size::BODY), theme::TEXT, wrap);
        words.wrap.max_rows = ROWS;
        let words = p.layout_job(words);
        let size = vec2(beside + words.size().x, icon::HIT.max(words.size().y + 2.0 * space::XS));
        Row { words, times, size }
    }

    /// The usual place, or the other one when something of `taken` is there. Fewer notices when
    /// neither has the room, and the usual place when even one has none: that one is in the window.
    /// `rows` starts with the newest.
    fn place(&self, window: Rect, top: f32, taken: &[Rect], rows: &[Row], margin: Vec2) -> Place {
        let at = |shown: usize, at_top: bool| {
            let rows = &rows[..shown];
            let more = if self.list.len() > shown { MORE + space::XS } else { 0.0 };
            let height = rows.iter().map(|r| r.size.y).sum::<f32>() + (shown - 1) as f32 * space::XS + more;
            let width = rows.iter().map(|r| r.size.x).fold(0.0, f32::max);
            let size = vec2(width, height) + margin;
            let bottom = window.bottom() - bar::EDGE - bar::HEIGHT - space::M;
            let y = if at_top { top } else { bottom - size.y };
            let rect = Rect::from_min_size(pos2((window.center().x - size.x / 2.0).round(), y), size);
            Place { rect, at_top, shown }
        };
        let good = |p: &Place| {
            window.contains_rect(p.rect) && !taken.iter().any(|t| t.intersects(p.rect.expand(space::XS)))
        };
        let mut all = (1..=rows.len()).rev().flat_map(|n| [at(n, self.at_top), at(n, !self.at_top)]);
        all.find(good).unwrap_or_else(|| at(1, false))
    }

    /// Returns what the user chose to do about one of them.
    fn show(&mut self, ctx: &Context, top: f32, taken: &[Rect]) -> Option<Remedy> {
        let left = self.pass(ctx.input(|i| i.time));
        if self.list.is_empty() {
            (self.at_top, self.held) = (false, false);
            return None;
        }
        let window = ctx.content_rect();
        let frame = panel(ctx);
        let margin = frame.total_margin().sum();
        let p = ctx.layer_painter(LayerId::background());
        let room = window.width() - 2.0 * bar::EDGE - margin.x;
        let newest = self.list.iter().rev().take(MOST);
        let rows: Vec<Row> = newest.map(|n| Self::measure(n, &p, room)).collect();
        let place = self.place(window, top, taken, &rows, margin);
        self.at_top = place.at_top;

        let more = self.list.len() - place.shown;
        let mut held = false;
        let mut answer = None;
        let area = Area::new(Id::unique("notices")).order(Order::Middle).fade_in(false).constrain(false);
        area.fixed_pos(place.rect.min).show(ctx, |ui| {
            let inner = frame.show(ui, |ui| {
                let width = place.rect.width() - margin.x;
                ui.spacing_mut().item_spacing = Vec2::splat(space::XS);
                // The newest is the farthest from the edge, so that it moves none of the others. `None`
                // is the line about those without room.
                let mut order: Vec<_> =
                    (0..place.shown).map(Some).chain((more > 0).then_some(None)).collect();
                if place.at_top {
                    order.reverse();
                }
                for k in order {
                    let Some(k) = k else {
                        let (r, _) = ui.allocate_exact_size(vec2(width, MORE), Sense::hover());
                        let words = format!("{more} more");
                        let font = theme::ui_font(size::SMALL);
                        let at = r.left_center() + vec2(icon::HIT, 0.0);
                        ui.painter().text(at, egui::Align2::LEFT_CENTER, words, font, theme::MUTED);
                        continue;
                    };
                    let i = self.list.len() - 1 - k;
                    let (pressed, focused) = row(ui, &self.list[i], &rows[k], width);
                    held |= focused;
                    answer = pressed.map(|p| (i, p)).or(answer);
                }
            });
            held |= inner.response.contains_pointer();
        });
        self.held = held;
        if let Some(left) = left.filter(|_| !held) {
            ctx.request_repaint_after(Duration::from_secs_f64(left + 0.01));
        }
        let (i, pressed) = answer?;
        let gone = self.list.remove(i);
        ctx.request_repaint();
        gone.remedy.filter(|_| pressed == Pressed::Remedy).map(|(_, f)| f)
    }
}

/// Height of the line that counts the errors without room.
const MORE: f32 = 18.0;

#[derive(Clone, Copy, PartialEq)]
enum Pressed {
    Dismiss,
    Remedy,
}

fn action(label: &str) -> Button<'_> {
    Button::new(label).at_least(vec2(0.0, icon::HIT))
}

/// Returns the button that was pressed, and whether one has the keyboard.
fn row(ui: &mut egui::Ui, n: &Notice, row: &Row, width: f32) -> (Option<Pressed>, bool) {
    let (r, _) = ui.allocate_exact_size(vec2(width, row.size.y), Sense::hover());
    let (sign, color) = if n.error { (Icon::Alert, theme::ERROR) } else { (Icon::Check, theme::SECONDARY) };
    let at = pos2(r.left() + icon::HIT / 2.0, r.center().y);
    icons::draw(ui.painter(), sign, Rect::from_center_size(at, Vec2::splat(icon::BAR)), color);
    let words = Rect::from_min_size(
        pos2(r.left() + icon::HIT, r.center().y - row.words.size().y / 2.0),
        row.words.size(),
    );
    // The terminal keeps the keyboard: Ctrl+C would interrupt it instead of copying a selection.
    // The rest of a cut text would open over the window, whatever its length.
    let label = egui::Label::new(row.words.clone()).selectable(false).show_tooltip_when_elided(false);
    ui.put(words, label);

    let layout = Layout::right_to_left(Align::Center);
    let ui = &mut ui.new_child(UiBuilder::new().id_salt(n.number).max_rect(r).layout(layout));
    let mut pressed = None;
    let dismiss = icon_button(ui, Icon::Close, "Dismiss");
    if dismiss.clicked() {
        pressed = Some(Pressed::Dismiss);
    }
    let mut focused = dismiss.has_focus();
    if let Some((label, _)) = &n.remedy {
        let remedy = action(label).show(ui);
        if remedy.clicked() {
            pressed = Some(Pressed::Remedy);
        }
        focused |= remedy.has_focus();
    }
    if let Some(times) = &row.times {
        let right = ui.cursor().right() - space::XS;
        let at = pos2(right - times.size().x, r.center().y - times.size().y / 2.0);
        ui.painter().galley(at, times.clone(), Color32::PLACEHOLDER);
    }
    (pressed, focused)
}

impl App {
    #[doc(hidden)]
    pub fn info(&mut self, words: impl Into<String>) {
        self.notify(Notice::info(words));
    }

    #[doc(hidden)]
    pub fn error(&mut self, words: impl Into<String>) {
        self.notify(Notice::error(words));
    }

    pub(in crate::app) fn notify(&mut self, n: Notice) {
        self.notices.add(n);
    }

    /// Words of all notices, from the oldest.
    #[doc(hidden)]
    pub fn notices(&self) -> Vec<String> {
        self.notices.list.iter().map(|n| n.words.clone()).collect()
    }

    /// For the gallery, which shows a scene several times in the same window.
    #[doc(hidden)]
    pub fn dismiss_all(&mut self) {
        self.notices = Notices::default();
    }

    pub(super) fn notice_bar(&mut self, ctx: &Context) {
        // Reading it locks the terminal.
        let line = if self.notices.list.is_empty() { None } else { self.cursor_line() };
        // Under what is open there.
        let open = [("queue", self.queue_open), ("find", self.find.is_some())];
        let open = open.into_iter().filter(|(_, open)| *open);
        let bottoms =
            open.filter_map(|(id, _)| ctx.memory(|m| m.area_rect(Id::unique(id)))).map(|r| r.bottom());
        let top = bottoms.fold(bar::EDGE + bar::HEIGHT, f32::max) + space::M;
        // The toolbar may have moved off that line, to where the notices usually are.
        let toolbar = ctx.memory(|m| m.area_rect(Id::unique("toolbar")));
        let taken: Vec<Rect> = line.into_iter().chain(toolbar).collect();
        if let Some(remedy) = self.notices.show(ctx, top, &taken) {
            remedy(self);
        }
    }

    /// On screen, where the user types: no notice may cover it.
    pub(super) fn cursor_line(&self) -> Option<Rect> {
        let id = self.active.as_ref()?;
        let live = self.live.get(id).filter(|l| l.running() && l.detail == Some(Detail::Interactive))?;
        let r = self.doc.current().session(id)?.rect;
        // The text may be scrolled so far back that the line is out of view.
        let line = live.term.as_ref()?.with(|t| {
            let grid = t.grid();
            let line = grid.cursor.point.line.0 + grid.display_offset() as i32;
            (line < grid.screen_lines() as i32).then_some(f64::from(line))
        })?;
        let y = r.y + HEADER + PAD + line * f64::from(self.cell.y);
        Some(self.screen_rect(geometry::Rect::new(r.x + PAD, y, r.w - 2.0 * PAD, self.cell.y.into())))
    }
}
