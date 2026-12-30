//! Progress of a launch: one line under the name of the workspace, which opens to a list. The same line
//! offers to start the terminals of a template.

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    self, Align, Align2, Color32, Context, Galley, Key, Layout, Modifiers, Painter, Rangef, Rect, Response,
    Ui, UiBuilder, Vec2, pos2, vec2,
};

use crate::app::chrome::floating;
use crate::app::controls::{Button, by_key, field, icon_button, option, row, scroll, segmented};
use crate::app::status::count;
use crate::app::widgets::{panel, text};
use crate::app::{App, CliState};
use crate::icons::{self, Icon};
use crate::launch::State;
use crate::model::{Kind, Session};
use crate::theme::{self, bar, icon, size, space};

const TOP: f32 = bar::EDGE + bar::HEIGHT + 10.0;
const WIDTH: f32 = 400.0;
const TALLEST: f32 = 480.0;
/// Kept free under the list, for the notices and the bar below them.
const BELOW: f32 = 140.0;
/// Under this width the attention queue needs the place of the line.
const TWO_PANELS: f64 = 852.0;

enum Act {
    Toggle,
    Dismiss,
    StartAll,
    CancelAll,
    Cancel(String),
    Retry(String),
    Go(String),
}

struct Line {
    icon: Icon,
    color: Color32,
    words: String,
    /// In a narrow window.
    short: String,
    button: Option<(&'static str, String, Act)>,
    dismiss: bool,
    /// Seconds until it goes away by itself.
    life: Option<f32>,
}

impl Line {
    fn over(icon: Icon, color: Color32, n: usize, words: &str, short: &str, life: Option<f32>) -> Self {
        let (words, short) = (format!("{n} {words}"), format!("{n} {short}"));
        Self { icon, color, words, short, button: None, dismiss: true, life }
    }

    /// Nothing for a single terminal that does what it should: its card says enough.
    fn progress(states: &[&State]) -> Option<Self> {
        let of = |f: fn(&State) -> bool| states.iter().filter(|s| f(s)).count();
        let queued = of(State::can_cancel);
        let starting = of(|s| *s == State::Starting);
        let started = of(|s| *s == State::Started);
        let failed = of(|s| matches!(s, State::Failed(_)));
        let cancelled = of(|s| *s == State::Cancelled);
        if states.len() < 2 && failed == 0 {
            return None;
        }
        if queued + starting > 0 {
            let words = format!("{started} of {}", states.len() - cancelled);
            let (icon, color) =
                if failed > 0 { (Icon::Alert, theme::ERROR) } else { (Icon::Clock, theme::SECONDARY) };
            let tip = format!("{} will not start. The others keep running", count(queued, "queued terminal"));
            return Some(Self {
                icon,
                color,
                words: format!("{words} started"),
                short: words,
                button: (queued > 0).then_some(("Cancel", tip, Act::CancelAll)),
                dismiss: false,
                life: None,
            });
        }
        Some(if failed > 0 {
            Self::over(Icon::Alert, theme::ERROR, failed, "could not start", "failed", None)
        } else if cancelled > 0 {
            Self::over(Icon::Stopped, theme::SECONDARY, cancelled, "cancelled", "cancelled", Some(9.0))
        } else {
            let line = Self::over(Icon::Check, theme::SECONDARY, started, "started", "started", Some(2.5));
            Self { dismiss: false, ..line }
        })
    }

    fn offer(n: usize, together: usize) -> Self {
        let tip = format!("Starts {together} at a time");
        Self {
            button: Some(("Start all", tip, Act::StartAll)),
            short: n.to_string(),
            ..Self::over(Icon::Stopped, theme::SECONDARY, n, "not started", "", None)
        }
    }
}

struct Row {
    id: String,
    name: String,
    icon: Icon,
    color: Color32,
    word: String,
    /// Below the name, on this many lines at most.
    detail: Option<(String, usize)>,
    button: Option<(Icon, &'static str, Act)>,
}

impl Row {
    fn new(s: &Session, state: &State) -> Self {
        let id = || s.id.clone();
        let cancel = |id| Some((Icon::Close, "Cancel", Act::Cancel(id)));
        let (icon, word, button) = match state {
            // "Waiting" would read as waiting for the user.
            State::Waiting | State::Checking => (Icon::Stopped, "Queued", cancel(id())),
            State::Starting => (Icon::Clock, "Starting", None),
            State::Started => (Icon::Check, "Started", None),
            State::Failed(_) => (Icon::Alert, "", Some((Icon::Restart, "Try again", Act::Retry(id())))),
            State::Cancelled => {
                (Icon::Stopped, "Cancelled", Some((Icon::Restart, "Start", Act::Retry(id()))))
            }
        };
        let detail = if let State::Failed(why) = state { Some((why.clone(), 2)) } else { None };
        let color = if detail.is_some() { theme::ERROR } else { theme::SECONDARY };
        Self { id: id(), name: s.name.clone(), icon, color, word: word.into(), detail, button }
    }

    /// With its command in full: it is about to run.
    fn offered(s: &Session) -> Self {
        let command = match &s.kind {
            Kind::Custom { program, args } => {
                Some(std::iter::once(program).chain(args).cloned().collect::<Vec<_>>().join(" "))
            }
            _ => s.startup.clone(),
        };
        let word = if let Kind::Custom { .. } = s.kind { "Program" } else { s.kind.label() };
        Self {
            id: s.id.clone(),
            name: s.name.clone(),
            icon: Icon::Stopped,
            color: theme::SECONDARY,
            word: word.into(),
            detail: command.filter(|c| !c.trim().is_empty()).map(|c| (c, usize::MAX)),
            button: None,
        }
    }

    fn describe(&self) -> String {
        let more = self.detail.as_ref().map_or(self.word.as_str(), |d| d.0.as_str());
        format!("{}: {more}", self.name)
    }
}

fn wrapped(p: &Painter, text: &str, width: f32, lines: usize) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.to_owned(), theme::ui_font(size::SMALL), theme::SECONDARY, width);
    job.wrap = TextWrapping { max_width: width, max_rows: lines, ..Default::default() };
    p.layout_job(job)
}

/// Pressed once: the second click of a double click would undo the first.
fn pressed(r: &Response) -> bool {
    r.clicked() && !r.double_clicked()
}

impl App {
    /// Offers to start these sessions of the current workspace, which have just been added.
    pub(in crate::app) fn offer_launch(&mut self, ids: Vec<String>) {
        self.launch.offer = ids;
    }

    pub(in crate::app) fn launch_bar(&mut self, ctx: &Context) {
        let w = self.doc.current();
        let offer: Vec<String> = std::mem::take(&mut self.launch.offer);
        let offer: Vec<String> =
            offer.into_iter().filter(|i| w.session(i).is_some() && !self.has_program(i)).collect();
        self.launch.offer = offer;
        self.launch.open &= !self.queue_open;
        self.launch.shown = false;
        let states: Vec<&State> = self.launch.queue.entries().map(|e| e.1).collect();
        let line = if self.launch.offers() {
            Some(Line::offer(self.launch.offer.len(), self.settings.blocks.launch.places()))
        } else {
            Line::progress(&states)
        };
        let Some(line) = line else {
            self.launch.open = false;
            return;
        };
        if self.queue_open && self.view.w < TWO_PANELS {
            return;
        }
        self.launch.shown = true;
        let mut act = None;
        let life = line.life;
        let (words, mut area) = self.launch_line(ctx, line, &mut act);
        if self.launch.open {
            area = area.union(self.launch_list(ctx, &mut act));
            let escape = |i: &mut egui::InputState| i.consume_key(Modifiers::NONE, Key::Escape);
            if self.dialog.is_none() && ctx.input_mut(escape) {
                act = Some((Act::Toggle, false));
            }
        }
        if let Some((act, by_key)) = act {
            // What was pressed may be gone in the next frame, and the keyboard with it.
            if by_key {
                words.request_focus();
            }
            self.launch_act(act);
        }
        self.launch_expiry(ctx, life, area);
    }

    fn launch_line(&self, ctx: &Context, line: Line, act: &mut Option<(Act, bool)>) -> (Response, Rect) {
        let shown = floating("launch", Align2::LEFT_TOP, vec2(bar::EDGE, TOP)).show(ctx, |ui| {
            let content = |ui: &mut Ui| {
                ui.spacing_mut().item_spacing.x = space::XS;
                let label = if self.view.w < 1100.0 { &line.short } else { &line.words };
                let what = if self.launch.open { "hide" } else { "show" };
                let tip = format!("{}. Click to {what} the terminals", line.words);
                let words = Button::labeled(line.icon, line.color, label, &tip).on(self.launch.open).show(ui);
                if words.clicked() {
                    *act = Some((Act::Toggle, false));
                }
                if let Some((label, tip, what)) = line.button {
                    let r = Button::new(label).tip(&tip).at_least(vec2(0.0, icon::HIT)).show(ui);
                    if pressed(&r) {
                        *act = Some((what, by_key(&r)));
                    }
                }
                if line.dismiss && icon_button(ui, Icon::Close, "Dismiss").clicked() {
                    *act = Some((Act::Dismiss, false));
                }
                words
            };
            panel(ui.ctx()).show(ui, |ui| ui.horizontal(content).inner).inner
        });
        (shown.inner, shown.response.rect)
    }

    fn launch_list(&self, ctx: &Context, act: &mut Option<(Act, bool)>) -> Rect {
        let session = |id: &str| self.doc.locate(id).map(|(_, s)| s);
        let rows: Vec<Row> = if self.launch.offers() {
            self.launch.offer.iter().filter_map(|id| Some(Row::offered(session(id)?))).collect()
        } else {
            let mut all: Vec<_> = self.launch.queue.entries().collect();
            all.sort_by_key(|e| !matches!(e.1, State::Failed(_)));
            all.into_iter().filter_map(|(id, state)| Some(Row::new(session(id)?, state))).collect()
        };
        let at = vec2(bar::EDGE, TOP + bar::HEIGHT + space::XS);
        let shown = floating("launch-list", Align2::LEFT_TOP, at).show(ctx, |ui| {
            panel(ui.ctx()).inner_margin(space::S).show(ui, |ui| {
                ui.set_width(WIDTH);
                let room = ui.ctx().content_rect().bottom() - ui.cursor().top() - BELOW;
                scroll(ui, "launch", Rangef::new(0.0, room.clamp(icon::HIT, TALLEST)), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for r in rows {
                        launch_row(ui, r, act);
                    }
                });
            });
        });
        shown.response.rect
    }

    fn launch_act(&mut self, act: Act) {
        match act {
            Act::Toggle => {
                self.launch.open = !self.launch.open;
                self.queue_open &= !self.launch.open;
            }
            Act::Dismiss if self.launch.offers() => self.launch.offer.clear(),
            Act::Dismiss => self.launch.queue.clear(),
            Act::StartAll => {
                let ids = std::mem::take(&mut self.launch.offer);
                self.start_several(ids);
            }
            Act::CancelAll => self.launch.queue.cancel_all(),
            Act::Cancel(id) => self.launch.queue.cancel(&id),
            Act::Retry(id) => {
                let claude = self.doc.locate(&id).is_some_and(|(_, s)| s.kind.is_claude());
                if claude && matches!(self.cli, CliState::Missing) {
                    self.find_cli();
                }
                self.launch.queue.retry(&id);
            }
            Act::Go(id) => {
                self.launch.open = false;
                self.focus_session(&id);
            }
        }
        self.ctx.request_repaint();
    }

    /// Removes a launch that is over, unless the user is on it.
    fn launch_expiry(&mut self, ctx: &Context, life: Option<f32>, area: Rect) {
        let Some(life) = life else {
            self.launch.over = None;
            return;
        };
        let pointer = ctx.pointer_latest_pos().is_some_and(|p| area.contains(p));
        let focused = ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id));
        if pointer || focused.is_some_and(|r| area.contains_rect(r.rect)) {
            self.launch.over = Some(Instant::now());
            return;
        }
        let left = life - self.launch.over.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
        if left > 0.0 {
            ctx.request_repaint_after(Duration::from_secs_f32(left + 0.01));
        } else {
            self.launch.queue.clear();
            self.launch.over = None;
            ctx.request_repaint();
        }
    }

    pub(in crate::app) fn launch_block(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        let many = "Each Claude session is a separate process. Many at once can slow this computer.";
        let many = if s.reopen_sessions { many } else { "" };
        option(ui, &mut s.reopen_sessions, "Start every terminal when Orbit opens", many, None);
        let l = &mut s.blocks.launch;
        field(ui, "Start together", |ui| {
            segmented(ui, &mut l.together, &[(1, "1"), (2, "2"), (4, "4"), (8, "8")], None);
            ui.label(egui::RichText::new("then wait up to").color(theme::SECONDARY));
            let seconds = [(2, "2 s"), (5, "5 s"), (10, "10 s"), (30, "30 s")];
            segmented(ui, &mut l.patience_s, &seconds, None);
        });
    }
}

fn launch_row(ui: &mut Ui, r: Row, act: &mut Option<(Act, bool)>) {
    let before = space::S + icon::BAR + space::S;
    let slot = icon::HIT + space::XS;
    let width = ui.available_width() - before - slot;
    let detail = r.detail.as_ref().map(|(t, lines)| wrapped(ui.painter(), t, width, *lines));
    let height = icon::HIT + detail.as_ref().map_or(0.0, |g| g.size().y + space::XS);
    let place = row(ui, height, false, || r.describe(), None);
    let cut = detail.as_ref().is_some_and(|g| g.elided);
    let place = if cut { place.on_hover_text(r.describe()) } else { place };
    if place.clicked() {
        *act = Some((Act::Go(r.id), false));
    }
    let rect = place.rect;
    if ui.is_rect_visible(rect) {
        let p = ui.painter().clone();
        let y = rect.top() + icon::HIT / 2.0;
        let at = pos2(rect.left() + space::S + icon::BAR / 2.0, y);
        icons::draw(&p, r.icon, Rect::from_center_size(at, Vec2::splat(icon::BAR)), r.color);
        let end = rect.right() - if r.button.is_some() { slot } else { space::S };
        let small = theme::ui_font(size::SMALL);
        let word = p.text(pos2(end, y), Align2::RIGHT_CENTER, &r.word, small, theme::SECONDARY);
        let left = rect.left() + before;
        let room = word.left() - left - space::S;
        text(&p, pos2(left, y), &r.name, theme::ui_font(size::BODY), theme::TEXT, room);
        if let Some(g) = detail {
            p.galley(pos2(left, rect.top() + icon::HIT - 2.0), g, theme::SECONDARY);
        }
    }
    if let Some((icon, tip, what)) = r.button {
        let corner = Rect::from_min_size(pos2(rect.right() - icon::HIT, rect.top()), Vec2::splat(icon::HIT));
        let builder = UiBuilder::new().max_rect(corner).layout(Layout::right_to_left(Align::Center));
        let button = icon_button(&mut ui.new_child(builder), icon, tip);
        if pressed(&button) {
            *act = Some((what, by_key(&button)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_says_what_matters_most() {
        use State::{Cancelled, Checking, Started, Starting, Waiting};
        let failed = || State::Failed("no".into());
        let words = |states: &[State]| {
            Line::progress(&states.iter().collect::<Vec<_>>())
                .map(|l| (l.words, l.button.is_some(), l.dismiss, l.life.is_some()))
        };
        let line = |t: &str, button, dismiss, leaves| Some((t.to_owned(), button, dismiss, leaves));
        assert_eq!(words(&[]), None);
        assert_eq!(
            words(&[Started, Starting, Checking, Waiting]),
            line("1 of 4 started", true, false, false)
        );
        assert_eq!(words(&[Started, Starting, Cancelled]), line("1 of 2 started", false, false, false));
        assert_eq!(words(&[failed(), Started, Cancelled]), line("1 could not start", false, true, false));
        assert_eq!(words(&[Started, Cancelled, Cancelled]), line("2 cancelled", false, true, true));
        assert_eq!(words(&[Started, Started]), line("2 started", false, false, true));
        for quiet in [Waiting, Starting, Started, Cancelled] {
            assert_eq!(words(&[quiet]), None);
        }
        assert_eq!(words(&[failed()]), line("1 could not start", false, true, false));
    }
}
